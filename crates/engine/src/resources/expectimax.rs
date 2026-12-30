//! A bounded two-reset expectimax. The chosen PC still has to be proved by
//! the host. Here only hard-drop TWO-line resets on empty fields are scored.
//! The one true hidden queue is never supplied. At the next empty field the
//! host will know six pieces, so a five-lock search can choose which reserve
//! to retain. Maximise *after* that reveal, never after the following cycle.
use super::{Bag, PcStep, Piece};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Expectation {
    pub outcomes: u32,
    pub hits: u32,
    /// Exact E[PC2 + PC2 * PC3] in units of 1/(7!)². Not a win rate.
    pub units: u32,
    /// Mean continuation code conditional on PC2. Jstris180 data only.
    pub next_boundary_milli: Option<u32>,
}

const SCALE: u32 = 5040;
const ROW: u32 = (1 << 10) - 1;
const TYPES: [Piece; 7] = [
    Piece::I,
    Piece::O,
    Piece::T,
    Piece::S,
    Piece::Z,
    Piece::J,
    Piece::L,
];

// Table[reserve, next 5] is the mask of all possible final reserves.
// Empty Hold normalises to the current piece as reserve and the other
// five as queue. Never treating this identity as a playable command is
// important: the real Hold cost and inputs belong to the game.
fn index(cards: &[Piece]) -> usize {
    cards.iter().fold(0, |n, &p| 7 * n + p as usize)
}

fn choices() -> &'static [u8] {
    static MAP: OnceLock<Vec<u8>> = OnceLock::new();
    MAP.get_or_init(|| {
        let mut shapes: [Vec<u32>; 7] = Default::default();
        for p in TYPES {
            for shape in aotaka_core::srs::shapes(p) {
                let min_x = shape.iter().map(|c| c.0).min().unwrap();
                let min_y = shape.iter().map(|c| c.1).min().unwrap();
                let width = shape.iter().map(|c| c.0 - min_x + 1).max().unwrap();
                let height = shape.iter().map(|c| c.1 - min_y + 1).max().unwrap();
                for y in 0..=2 - height {
                    for x in 0..=10 - width {
                        let mask = shape.iter().fold(0, |m, (u, v)| {
                            m | 1 << (x + u - min_x + 10 * (y + v - min_y))
                        });
                        if !shapes[p as usize].contains(&mask) {
                            shapes[p as usize].push(mask);
                        }
                    }
                }
            }
        }
        let mut mask = vec![0; 7usize.pow(6)];
        let mut seen = std::collections::HashSet::new();
        visit(&shapes, &mut mask, &mut seen, 0, &mut Vec::new());
        mask
    })
}

// Reverse a five-piece play order. Each step either played the next queue
// piece or played the previous reserve and stored the queue piece.
fn reverse(played: &[Piece], keep: Piece, left: Piece, input: &mut [Piece; 6], table: &mut [u8]) {
    if let Some((&p, prefix)) = played.split_last() {
        input[played.len()] = p;
        reverse(prefix, keep, left, input, table);
        if p != left {
            input[played.len()] = left;
            reverse(prefix, keep, p, input, table);
        }
    } else {
        input[0] = left;
        table[index(input)] |= 1 << keep as u8;
    }
}

fn visit(
    shapes: &[Vec<u32>; 7],
    table: &mut [u8],
    seen: &mut std::collections::HashSet<(usize, u32)>,
    field: u32,
    order: &mut Vec<Piece>,
) {
    let key = (7usize.pow(order.len() as u32) + index(order), field);
    if !seen.insert(key) {
        return;
    }
    if order.len() == 5 {
        for p in TYPES {
            reverse(order, p, p, &mut [Piece::I; 6], table);
        }
        return;
    }
    // Keep original two-row coordinates even after a clear. A bottom
    // hole under a roof cannot be filled by a later straight drop.
    for piece in TYPES {
        for &tile in &shapes[piece as usize] {
            if field & tile != 0 {
                continue;
            }
            let next = field | tile;
            if (next >> 10) & !(next & ROW) != 0 {
                continue;
            }
            order.push(piece);
            visit(shapes, table, seen, next, order);
            order.pop();
        }
    }
}

fn enumerate(
    q: &mut Vec<Piece>,
    bag: Bag,
    cancel: &AtomicBool,
    f: &mut impl FnMut(&[Piece], Bag) -> Option<()>,
) -> Option<()> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    if q.len() == 6 {
        return f(q, bag);
    }
    for p in bag.draws() {
        let mut next = bag;
        next.reveal(p);
        q.push(p);
        enumerate(q, next, cancel, f)?;
        q.pop();
    }
    Some(())
}

#[derive(Default)]
pub(super) struct Future {
    // Distinct PC layouts often have the same residual reserve and bag.
    cache: std::collections::HashMap<(Piece, Option<Piece>, u8), (u32, u32)>,
    with_table: bool,
}
impl Future {
    fn tail(
        &mut self,
        keep: Piece,
        known: Option<Piece>,
        bag: Bag,
        cancel: &AtomicBool,
    ) -> Option<(u32, u32)> {
        let key = (
            keep,
            known,
            bag.draws().fold(0u8, |a, p| a | 1 << (p as u8)),
        );
        if let Some(&entry) = self.cache.get(&key) {
            return Some(entry);
        }
        let mut q = vec![keep];
        q.extend(known);
        let (mut n, mut hits) = (0, 0);
        enumerate(&mut q, bag, cancel, &mut |cards, _| {
            n += 1;
            hits += u32::from(choices()[index(cards)] != 0);
            Some(())
        })?;
        // P(b,k) or b! P(7,k-b) equally likely completions, k<=6.
        debug_assert_eq!(SCALE % n, 0);
        let value = if self.with_table {
            super::boundary::evaluate(Some(keep), &q[1..], bag)?.mean_q12_milli
        } else {
            0
        };
        let entry = (SCALE * hits / n, value);
        self.cache.insert(key, entry);
        Some(entry)
    }

    pub(super) fn evaluate(
        &mut self,
        held: Option<Piece>,
        visible: &[Piece],
        bag: Bag,
        cancel: &AtomicBool,
    ) -> Option<Expectation> {
        if bag == Bag::default() || visible.len() > 6 {
            return None;
        }
        let (mut outcomes, mut hits, mut units, mut sum) = (0, 0, 0, 0u64);
        enumerate(&mut visible.to_vec(), bag, cancel, &mut |q, rest| {
            outcomes += 1;
            let (i, known) = match held {
                Some(p) => (p as usize * 7usize.pow(5) + index(&q[..5]), Some(q[5])),
                None => (index(q), None),
            };
            let mask = choices()[i];
            if mask != 0 {
                let mut best = (0, 0);
                for keep in TYPES {
                    if mask & (1 << (keep as u8)) != 0 {
                        best = best.max(self.tail(keep, known, rest, cancel)?);
                    }
                }
                hits += 1;
                units += SCALE + best.0;
                sum += u64::from(best.1);
            }
            Some(())
        })?;
        debug_assert_eq!(SCALE % outcomes, 0);
        Some(Expectation {
            outcomes,
            hits,
            units: units * (SCALE / outcomes),
            next_boundary_milli: (self.with_table && hits != 0)
                .then(|| (sum / u64::from(hits)) as u32),
        })
    }
}

pub(super) fn rank(
    routes: &mut [Vec<PcStep>],
    visible: &[Piece],
    bag: Bag,
    use_table: bool,
    cancel: &AtomicBool,
) {
    let after = super::known_bag(visible, bag);
    let mut future = Future {
        with_table: use_table && super::ZXCL_SHA256.is_some(),
        ..Default::default()
    };
    let mut scored = vec![];
    for r in routes.iter() {
        let last = r.last().unwrap();
        let key = (last.held, last.cursor);
        if scored.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let Some(value) = future.evaluate(last.held, &visible[last.cursor..], after, cancel) else {
            return;
        };
        scored.push((key, value));
    }
    for route in routes.iter_mut() {
        let last = route.last().unwrap();
        let key = (last.held, last.cursor);
        let value = scored.iter().find(|(k, _)| *k == key).unwrap().1;
        route[0].reset.as_mut().unwrap().expectation = Some(value);
    }
    routes.sort_by_key(|r| {
        let value = r[0].reset.unwrap().expectation.unwrap();
        std::cmp::Reverse((value.units, value.next_boundary_milli))
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Board;
    use Piece::*;

    #[test]
    fn two_line_reserves_match_independent_pcf_hard_drop_witnesses() {
        // Includes repeats across bags and both fresh and occupied Hold.
        for n in (0..7usize.pow(6)).step_by(211) {
            let mut q = [I; 6];
            let mut index = n;
            for p in q.iter_mut().rev() {
                *p = TYPES[index % 7];
                index /= 7;
            }
            let bits = choices()[n];
            for (held, visible) in [(Some(q[0]), &q[1..]), (None, &q[..])] {
                let board = Board::default();
                let (pieces, field) = super::super::rectangle(&board, held, visible, 5).unwrap();
                let answer = super::super::first_hard_drop(&board, held, visible, &pieces, field);
                assert_eq!(bits != 0, answer.is_some(), "{q:?} {held:?}");
                if let Some(pc) = answer {
                    let keep = pc[4].held.unwrap_or(q[5]);
                    assert_ne!(bits & (1 << (keep as u8)), 0, "{q:?} retained {keep:?}");
                }
            }
        }
    }
    #[test]
    fn all_completions_or_no_projection() {
        let cancel = AtomicBool::new(false);
        let mut future = Future::default();
        let q = [L, J, T, O, L, J];
        let bag = Bag::remaining(&[I, T, S, Z]);
        let visible = future.evaluate(None, &q, bag, &cancel).unwrap();
        assert_eq!((visible.hits, visible.outcomes), (1, 1));
        let known = future.evaluate(Some(L), &q[1..], bag, &cancel).unwrap();
        assert_eq!((known.hits, known.outcomes), (4, 4));
        let q6 = Bag::FULL;
        let across = future.evaluate(Some(J), &[], q6, &cancel).unwrap();
        assert_eq!(across.outcomes, 5040);
        assert_eq!(
            across.hits, 0,
            "fresh full bag cannot supply both J and L pairs"
        );
        assert!(across.units >= SCALE * across.hits && across.units <= 2 * SCALE * across.hits);
        let from_four = future
            .evaluate(Some(J), &q[..2], Bag::FULL, &cancel)
            .unwrap();
        assert_eq!(from_four.outcomes, 840);
        assert!(from_four.hits > 0 && from_four.hits < from_four.outcomes);
        let mut n = 0;
        let mut sum = 0;
        for p in Bag::FULL.draws() {
            let mut after = Bag::FULL;
            after.reveal(p);
            let sub = future
                .evaluate(Some(J), &[L, J, p], after, &cancel)
                .unwrap();
            n += sub.hits;
            sum += sub.units;
        }
        assert_eq!(n, from_four.hits);
        assert_eq!(sum, from_four.units * 7);
        assert!(future.evaluate(None, &q, Bag::default(), &cancel).is_none());
        cancel.store(true, Ordering::Relaxed);
        assert!(future.evaluate(None, &q, bag, &cancel).is_none());
    }
    #[test]
    fn future_can_only_reorder_unchanged_witnesses() {
        let board = Board([3, 0, 1, 1, 1, 1, 0, 3, 0, 3]);
        let q = [L, J, O, T, I, J];
        let end = Bag::remaining(&[I, O, T, S, Z, L]);
        let base = super::super::PcRequest::new(&board, Some(J), &q, end, 5, 16, true).jstris180();
        let plain = base.resolve(None);
        let req = base.clone().expectimax(true);
        let ranked = req.resolve(None);
        assert!(ranked.len() > 1);
        assert_eq!(ranked.len(), plain.len());
        for r in &ranked {
            assert!(
                plain
                    .iter()
                    .any(|p| p.iter().map(|s| s.hint).eq(r.iter().map(|s| s.hint)))
            );
        }
        let values: Vec<_> = ranked
            .iter()
            .map(|r| r[0].reset.unwrap().expectation.unwrap())
            .collect();
        assert!(values.windows(2).all(|v| v[0].units >= v[1].units));
        assert_eq!(
            values[0].next_boundary_milli.is_some(),
            super::super::ZXCL_SHA256.is_some() && values[0].hits != 0
        );
        assert_eq!(req.resolve(req.launch(2)), ranked);
        if let Some(task) = req.launch(2) {
            assert!(task.take(&base).is_none());
        }
    }
}
