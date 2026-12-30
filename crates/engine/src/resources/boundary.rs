//! Optional Jstris180 boundary ordering, ZXCL a4964a36 values.rs. The table
//! uses hold / remaining-bag / least-significant-first base-seven queue.
//! Compute ordinal ranks directly, without constructing an in-memory index
//! of 1,120,140 states. No route is obtained from this table.
use super::{Bag, Board, MAX_PC_ROUTES, PcStep, Piece, known_bag};

const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/boundary.bin"));
const PER_HOLD: usize = 160_020;
const fn permutations(n: usize, k: usize) -> usize {
    let mut x = 1;
    let mut i = 0;
    while i < k {
        x *= n - i;
        i += 1;
    }
    x
}
const OFFSETS: [usize; 128] = {
    let mut result = [0; 128];
    let mut mask = 1usize;
    let mut offset = 0;
    while mask < 128 {
        result[mask] = offset;
        let split = mask.count_ones() as usize - 1;
        offset += permutations(7, split) * permutations(6 - split, 6 - split);
        mask += 1;
    }
    assert!(offset == PER_HOLD);
    result
};
fn digit(p: Piece) -> usize {
    match p {
        Piece::I => 0,
        Piece::J => 1,
        Piece::L => 2,
        Piece::O => 3,
        Piece::S => 4,
        Piece::T => 5,
        Piece::Z => 6,
    }
}
fn ordinal(h: Piece, q: &[Piece; 6], after: Bag) -> Option<usize> {
    let bag = after.draws().fold(0usize, |mask, p| mask | (1 << digit(p)));
    let split = (bag.count_ones() as usize).checked_sub(1)?;
    let mut offset = digit(h) * PER_HOLD + OFFSETS[bag];
    // Higher queue digits sort first. The right portion is a permutation
    // of exactly the pieces missing from the current bag. The left portion
    // can be any ordered sample from the previous bag.
    for (slice, mut mask, weight) in [
        (&q[split..], 127 ^ bag, permutations(7, split)),
        (&q[..split], 127, 1),
    ] {
        for (left, &p) in slice.iter().enumerate().rev() {
            let bit = 1usize << digit(p);
            if mask & bit == 0 {
                return None;
            }
            mask ^= bit;
            let smaller = (mask & (bit - 1)).count_ones() as usize;
            offset += smaller * permutations(mask.count_ones() as usize, left) * weight;
        }
    }
    Some(offset)
}
fn quantized(ordinal: usize) -> Option<u32> {
    let start = ordinal / 2 * 3;
    let pair = DATA.get(start..start + 3)?;
    let word = u32::from_le_bytes([pair[0], pair[1], pair[2], 0]);
    Some((word >> (ordinal % 2 * 12)) & 4095)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Boundary {
    /// Equal-probability completions under the currently inferred bag.
    pub states: u32,
    /// Mean code multiplied by 1000. Affine scaling preserves rank.
    /// This is a continuation value, not a percentage or attack.
    pub mean_q12_milli: u32,
}

pub(super) fn evaluate(held: Option<Piece>, visible: &[Piece], after: Bag) -> Option<Boundary> {
    if super::ZXCL_SHA256.is_none() || after == Bag::default() {
        return None;
    }
    // At a clean reset with empty Hold the active piece is the reserve
    // option and the next queue piece is the alternative. This identity
    // is for boundary valuation only, never for synthesizing commands.
    let (held, q) = if let Some(h) = held {
        (h, visible)
    } else {
        (*visible.first()?, &visible[1..])
    };
    if q.len() > 6 {
        return None;
    }
    let mut queue = [Piece::I; 6];
    queue[..q.len()].copy_from_slice(q);
    fn sum(h: Piece, queue: &mut [Piece; 6], i: usize, after: Bag) -> Option<(u64, u32)> {
        if i == queue.len() {
            return Some((u64::from(quantized(ordinal(h, queue, after)?)?), 1));
        }
        let mut total = (0, 0);
        for p in after.draws() {
            queue[i] = p;
            let mut next = after;
            next.reveal(p);
            let (value, count) = sum(h, queue, i + 1, next)?;
            total.0 += value;
            total.1 += count;
        }
        Some(total)
    }
    let (total, states) = sum(held, &mut queue, q.len(), after)?;
    let n = u64::from(states);
    Some(Boundary {
        states,
        mean_q12_milli: ((total * 1000 + n / 2) / n) as u32,
    })
}

/// Jstris180 only. Rank already completed PC witnesses before local path
/// validation. Require full boundary coverage for all compared candidates.
/// Unknown supply or absent optional data preserves the local ordering.
pub fn jstris_chain_pc_routes(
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
        &std::sync::atomic::AtomicBool::new(false),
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
    cancel: &std::sync::atomic::AtomicBool,
) -> Vec<Vec<PcStep>> {
    let after = known_bag(visible, after);
    if super::ZXCL_SHA256.is_none() || limit == 0 || after == Bag::default() {
        return super::chain::solve(board, held, visible, after, depth, limit, allow_dpc, cancel);
    }
    let mut routes = super::chain::solve(
        board,
        held,
        visible,
        after,
        depth,
        MAX_PC_ROUTES,
        allow_dpc,
        cancel,
    );
    let mut scores = vec![];
    for path in &routes {
        let step = path.last().unwrap();
        let key = (step.held, step.cursor);
        if scores.iter().any(|(k, _)| *k == key) {
            continue;
        }
        let Some(value) = evaluate(step.held, &visible[step.cursor..], after) else {
            routes.truncate(limit);
            return routes;
        };
        scores.push((key, value));
    }
    for path in &mut routes {
        let last = path.last().unwrap();
        let key = (last.held, last.cursor);
        let value = scores.iter().find(|(k, _)| *k == key).unwrap().1;
        path[0].reset.as_mut().unwrap().boundary = Some(value);
    }
    routes.sort_by_key(|r| std::cmp::Reverse(r[0].reset.unwrap().boundary.unwrap().mean_q12_milli));
    routes.truncate(limit);
    routes
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;
    #[test]
    fn ordered_keys_match_independently_sorted_state_groups() {
        // Explicitly enumerated (mask, queue-as-base-7) groups in the
        // external order IJLOSTZ, including an across-bag repeat.
        for (mask, q, index) in [
            (1, [Z, T, S, L, J, O], 240),
            (3, [I, S, L, Z, T, O], 1720),
            (61, [J, I, T, S, Z, J], 63260),
            (64, [T, S, O, J, I, L], 68820),
            (110, [J, I, T, S, S, I], 125132),
            (127, [T, S, J, I, O, L], 156660),
        ] {
            let bag = Bag::remaining(
                &Bag::FULL
                    .draws()
                    .filter(|&p| mask & (1 << digit(p)) != 0)
                    .collect::<Vec<_>>(),
            );
            assert_eq!(ordinal(I, &q, bag), Some(index));
            assert_eq!(ordinal(T, &q, bag), Some(index + 5 * PER_HOLD));
        }
        assert_eq!(ordinal(I, &[Z; 6], Bag::FULL), None);
        assert_eq!(ordinal(I, &[Z; 6], Bag::default()), None);
    }

    #[test]
    fn local_table_is_optional_and_never_supplies_a_move() {
        let board = Board([3, 0, 1, 1, 1, 1, 0, 3, 0, 3]);
        let q = [L, J, O, T, I, J];
        let end = Bag::remaining(&[I, O, T, S, Z, L]);
        let plain = super::super::chain_pc_routes(&board, Some(J), &q, end, 5, 16, true);
        let ranked = jstris_chain_pc_routes(&board, Some(J), &q, end, 5, 16, true);
        assert!(!ranked.is_empty());
        assert_eq!(plain.len(), ranked.len());
        assert!(ranked.iter().all(|candidate| plain.iter().any(|p| {
            p.iter()
                .map(|s| s.hint)
                .eq(candidate.iter().map(|s| s.hint))
        })));
        assert!(evaluate(Some(I), &q, Bag::default()).is_none());
        if super::super::ZXCL_SHA256.is_none() {
            assert_eq!(ranked, plain);
            return;
        }
        assert_eq!(
            evaluate(Some(I), &[], Bag::FULL),
            Some(Boundary {
                states: 5040,
                mean_q12_milli: 4084258
            })
        );
        let score = |p: &Vec<PcStep>| p[0].reset.unwrap().boundary.unwrap().mean_q12_milli;
        assert!(ranked.windows(2).all(|w| score(&w[0]) >= score(&w[1])));
        assert!(score(&ranked[0]) > score(ranked.last().unwrap()));
        assert_eq!(
            jstris_chain_pc_routes(&board, Some(J), &q, end, 5, 1, true),
            ranked[..1]
        );
    }
}
