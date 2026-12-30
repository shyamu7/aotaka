//! Rank a bounded set of PCF witnesses by the supply left at a real empty
//! board. Projected reveals never participate in the current lock sequence.
use super::{Bag, Board, MAX_PC_ROUTES, PcStep, Piece, cancellable};
use std::{
    cmp::Reverse,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Reset {
    pub two_line_hits: usize,
    pub two_line_total: usize,
    pub dpc_hits: usize,
    pub dpc_total: usize,
    pub next_pc_ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boundary: Option<super::Boundary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expectation: Option<super::Expectation>,
}

impl Reset {
    fn key(self) -> (usize, usize) {
        // Each missing draw is uniform over the remaining bag. For <=3
        // reveals every nonzero denominator divides 840 (including 1x7).
        let portion = |n: usize, d: usize| n * 840 / d.max(1);
        (
            portion(self.two_line_hits, self.two_line_total),
            portion(self.dpc_hits, self.dpc_total),
        )
    }
}

/// Count all equally likely suffixes or none. A missing bag is not a fresh bag.
fn coverage(
    queue: &[Piece],
    after: Bag,
    need: usize,
    mut check: impl FnMut(&[Piece], Bag) -> bool,
) -> (usize, usize) {
    let missing = need.saturating_sub(queue.len());
    let mut hits = 0;
    let mut total = 0;
    let mut visit = |q: &[Piece], rest: Bag| {
        hits += usize::from(check(q, rest));
        total += 1;
        Some(())
    };
    if missing == 3 {
        for p in after.draws() {
            let mut bag = after;
            bag.reveal(p);
            let mut q = queue.to_vec();
            q.push(p);
            if super::suffixes(&q, bag, 2, &mut visit).is_none() {
                return (0, 0);
            }
        }
        (hits, total)
    } else {
        super::suffixes(queue, after, missing, visit).map_or((0, 0), |()| (hits, total))
    }
}

pub(super) fn evaluate(
    held: Option<Piece>,
    queue: &[Piece],
    after: Bag,
    allow_dpc: bool,
    cancel: &AtomicBool,
) -> Reset {
    let reserve = usize::from(held.is_some());
    let known = queue.len() >= 6 - reserve;
    // Match the two kinds of Hold fairly: five pieces for the two-line
    // rectangle plus one potential reserve, counted only once.
    let (two_line_hits, two_line_total) = coverage(queue, after, 6 - reserve, |q, _| {
        !cancel.load(Ordering::Relaxed) && super::prefetch::evaluate(held, q, known)
    });
    // Two successive, visible-hand-compatible DPC book edges. Sections from
    // other families (including an ordinary opener) cannot be used here.
    let (dpc_hits, dpc_total) = if allow_dpc && after != Bag::default() {
        coverage(queue, after, 3 - reserve, |q, rest| {
            super::ranking::starts_dpc(held, q, rest)
        })
    } else {
        (0, 0)
    };
    Reset {
        two_line_hits,
        two_line_total,
        dpc_hits,
        dpc_total,
        next_pc_ready: known && two_line_hits > 0,
        boundary: None,
        expectation: None,
    }
}

/// Local eligibility and replay remain mandatory. The returned routes end
/// at the first PC. No suggested action from the next cycle escapes here.
pub fn chain_pc_routes(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    depth: usize,
    limit: usize,
    allow_dpc: bool,
) -> Vec<Vec<PcStep>> {
    solve(
        board,
        held,
        visible,
        after,
        depth,
        limit,
        allow_dpc,
        &AtomicBool::new(false),
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn solve(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    depth: usize,
    limit: usize,
    allow_dpc: bool,
    cancel: &AtomicBool,
) -> Vec<Vec<PcStep>> {
    if limit == 0 {
        return vec![];
    }
    let mut routes = cancellable(board, held, visible, depth, MAX_PC_ROUTES, cancel);
    if routes.is_empty() {
        return routes;
    }
    let after = super::known_bag(visible, after);
    // Distinct tilings often reach the same reset. Cache only within this
    // query: the exposed queue and the bag are invariant across its routes.
    let mut cache = vec![];
    for route in &mut routes {
        if cancel.load(Ordering::Relaxed) {
            return vec![];
        }
        let last = route.last().unwrap();
        let key = (last.held, last.cursor);
        let reset = if let Some((_, found)) = cache.iter().find(|(k, _)| *k == key) {
            *found
        } else {
            let value = evaluate(last.held, &visible[last.cursor..], after, allow_dpc, cancel);
            cache.push((key, value));
            value
        };
        route[0].reset = Some(reset);
    }
    routes.sort_by_key(|route| Reverse(route[0].reset.unwrap().key()));
    routes.truncate(limit);
    routes
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    #[test]
    fn count_draws_without_replacement_and_across_boundaries() {
        let out = coverage(&[J, L], Bag::remaining(&[I]), 4, |q, _| {
            assert_eq!(q[2], I);
            q[3] == I
        });
        assert_eq!(out, (1, 7));
        assert_eq!(coverage(&[], Bag::FULL, 2, |q, _| q[0] == q[1]), (0, 42));
        assert_eq!(coverage(&[], Bag::default(), 1, |_, _| true), (0, 0));
        assert_eq!(coverage(&[], Bag::FULL, 3, |_, _| true), (210, 210));
    }

    #[test]
    fn never_borrow_a_future_piece_to_complete_the_current_pc() {
        let b = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        assert!(chain_pc_routes(&b, None, &[O], Bag::remaining(&[I]), 1, 8, true).is_empty());
        let q = [I, L, J, T, O, L];
        let after = Bag::remaining(&[I, S, Z, J]);
        let r = chain_pc_routes(&b, None, &q, after, 1, 8, true);
        assert_eq!(r[0].len(), 1);
        let reset = r[0][0].reset.unwrap();
        assert_eq!(reset.two_line_total, 4);
        assert!(reset.two_line_hits > 0);
        assert_eq!(r[0][0].cursor, 1);
        let unknown = chain_pc_routes(&b, None, &q, Bag::default(), 1, 1, true);
        assert_eq!(unknown[0][0].reset, Some(Reset::default()));
        let contradictory = chain_pc_routes(&b, None, &q, Bag::remaining(&[L]), 1, 1, true);
        assert_eq!(contradictory, unknown);
    }

    #[test]
    fn expanded_horizon_and_visible_hold_are_independent_of_legacy_pcf() {
        let q = [L, J, T, O, L, J];
        let end = Bag::remaining(&[I, T, S, Z]);
        let empty = Board::default();
        assert!(super::super::pc_routes(&empty, None, &q, 5, 8).is_empty());
        assert!(chain_pc_routes(&empty, None, &q, end, 4, 8, true).is_empty());
        assert!(chain_pc_routes(&empty, None, &q, end, 5, 0, true).is_empty());
        let two = chain_pc_routes(&empty, None, &q, end, 5, 8, true);
        assert_eq!(two[0].len(), 5);
        assert_eq!(two[0][4].board, empty);
        let board = Board([3, 0, 0, 1, 0, 0, 0, 1, 0, 3]);
        let q = [L, J, O, Z, S, S];
        let end = Bag::remaining(&[I, O, T, Z, J, L]);
        let three = chain_pc_routes(&board, Some(J), &q, end, 6, 8, true);
        assert!(!three.is_empty());
        for route in three {
            assert_eq!(route.len(), 6);
            let mut state = board;
            let mut held = Some(J);
            let mut cursor = 0;
            for (i, s) in route.iter().enumerate() {
                let d = crate::preview::draw(&q[cursor..], held, s.hint.hold).unwrap();
                assert_eq!(d.piece, s.hint.piece);
                cursor += d.consumed;
                held = d.stored;
                state.lock_cells(&s.hint.cells);
                assert_eq!((cursor, held, state), (s.cursor, s.held, s.board));
                assert_eq!(s.reset.is_some(), i == 0);
            }
            assert_eq!(state, empty);
        }
        let high = Board([63, 63, 63, 63, 63, 63, 63, 63, 0, 0]);
        let six = chain_pc_routes(&high, None, &[O, O, O], Bag::default(), 3, 8, false);
        assert_eq!(six[0][2].board, empty);
    }

    #[test]
    fn dpc_ranks_the_reserve_only_when_the_family_is_permitted() {
        let board = Board([3, 0, 1, 1, 1, 1, 0, 3, 0, 3]);
        let q = [L, J, O, T, I, J];
        let end = Bag::remaining(&[I, O, T, S, Z, L]);
        let route = |allowed| chain_pc_routes(&board, Some(J), &q, end, 5, 8, allowed);
        let plain = route(false);
        assert!(plain.iter().all(|r| r[0].reset.unwrap().dpc_total == 0));
        let ranked = route(true);
        assert_eq!(ranked[0][4].held, Some(T));
        assert_ne!(ranked[0][4].held, plain[0][4].held);
        let first = ranked[0][0].reset.unwrap();
        assert_eq!((first.dpc_hits, first.dpc_total), (6, 6));
        assert!(ranked.iter().any(|r| r[0].reset.unwrap().dpc_hits < 6));
        let cold = evaluate(Some(I), &[], Bag::FULL, true, &AtomicBool::new(false));
        assert_eq!((cold.dpc_hits, cold.dpc_total), (22, 42));
    }
}
