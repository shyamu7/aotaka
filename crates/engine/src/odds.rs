//! One public bag reveal at a short PC frontier. The estimated hit rate is
//! conditional on the observation and PCF's bounded geometry, not evidence
//! that the move is executable or that a PC has been found in visible play.
use crate::{
    Board, Piece,
    features::peak,
    preview,
    resources::{Hint, MAX_PC_ROUTES, pc_routes},
};
use aotaka_core::supply::Bag;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Odds {
    pub first: Hint,
    pub solved: usize,
    pub total: usize,
}

/// Aggregate the same playable first piece, Hold and cells across every
/// possible *next* reveal. A failed reveal contributes zero, and many suffix
/// orders under one reveal count as only one hit. Recompute after a reveal.
pub fn next(
    board: &Board,
    held: Option<Piece>,
    visible: &[Piece],
    after: Bag,
    depth: usize,
) -> Vec<Odds> {
    let height = peak(board) as usize;
    if !(1..=6).contains(&height) || !(1..=4).contains(&visible.len()) {
        return Vec::new();
    }
    let cells = board
        .0
        .iter()
        .map(|c| c.count_ones() as usize)
        .sum::<usize>();
    let Some(n) = (height..=6)
        .map(|h| h * 10 - cells)
        .find(|area| area % 4 == 0)
        .map(|area| area / 4)
    else {
        return Vec::new();
    };

    // PCF consumes at most n+1 pieces (including a nonempty Hold). An empty
    // Hold can trade a preview for the reserve. Never borrow a second reveal.
    if !(2..=depth.min(4)).contains(&n)
        || n > visible.len() + 1
        || n < visible.len() + usize::from(held.is_some())
    {
        return Vec::new();
    }
    let draws: Vec<_> = after.draws().collect();
    if draws.len() < 2 || Bag::after_preview(visible, &draws) != after {
        return Vec::new();
    }
    if n == visible.len() && !pc_routes(board, held, visible, n, MAX_PC_ROUTES).is_empty() {
        // A complete visible route takes precedence over speculative Hold.
        return Vec::new();
    }

    let mut odds: Vec<Odds> = Vec::new();
    let mut queue = visible.to_vec();
    for &p in &draws {
        queue.push(p);
        let mut seen = Vec::new();
        for route in pc_routes(board, held, &queue, n, MAX_PC_ROUTES) {
            let mut first = route[0].hint;
            // A first Hold with one known piece and an empty reserve would
            // select a piece from this hypothetical reveal before it exists.
            if preview::draw(visible, held, first.hold).is_none_or(|d| d.piece != first.piece) {
                continue;
            }
            first.source = "pcf-odds";
            first.pc = false;
            if seen.contains(&first) {
                continue;
            }
            seen.push(first);
            if let Some(item) = odds.iter_mut().find(|o| o.first == first) {
                item.solved += 1;
            } else {
                odds.push(Odds {
                    first,
                    solved: 1,
                    total: draws.len(),
                });
            }
        }
        queue.pop();
    }
    odds.sort_by_key(|o| std::cmp::Reverse(o.solved));
    odds
}

/// A frontier prior only. A later lock replaces this estimate entirely.
pub fn value(
    odds: &[Odds],
    hold: bool,
    piece: Piece,
    mut cells: [(u8, u8); 4],
    weight: i32,
) -> i32 {
    if odds.is_empty() {
        return 0;
    }
    cells.sort_unstable();
    odds.iter()
        .find(|o| o.first.piece == piece && o.first.hold == hold && o.first.cells == cells)
        .map_or(0, |o| weight * o.solved as i32 / o.total as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    const FIELD: Board = Board([0, 0, 3, 3, 3, 3, 1, 1, 1, 1]);

    #[test]
    fn a_reveal_is_counted_once_and_failures_stay_in_the_denominator() {
        let after = Bag::remaining(&[I, S, Z]);
        for (held, visible) in [(None, &[O][..]), (None, &[O, T]), (Some(O), &[T])] {
            let results = next(&FIELD, held, visible, after, 2);
            assert_eq!(results.len(), 1);
            let o = results[0];
            assert_eq!((o.first.piece, o.first.hold), (O, held.is_some()));
            assert_eq!(o.first.cells, [(0, 0), (0, 1), (1, 0), (1, 1)]);
            assert_eq!((o.solved, o.total), (1, 3));
            assert!(!o.first.pc);
        }
        // The revealed I now belongs to the visible proof path.
        assert!(next(&FIELD, None, &[O, I], Bag::remaining(&[S, Z]), 2).is_empty());
    }

    #[test]
    fn reject_unknown_inconsistent_forced_and_out_of_reach_draws() {
        for after in [
            Bag::default(),
            Bag::remaining(&[O, I]),
            Bag::remaining(&[I]),
        ] {
            assert!(next(&FIELD, None, &[O], after, 2).is_empty());
        }
        assert!(next(&FIELD, None, &[O], Bag::FULL, 1).is_empty());
        assert!(next(&FIELD, None, &[T, S, Z], Bag::FULL, 3).is_empty());
        assert!(next(&Board::default(), None, &[O], Bag::FULL, 4).is_empty());
        assert!(
            next(
                &Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]),
                None,
                &[O],
                Bag::FULL,
                3
            )
            .is_empty()
        );
    }

    #[test]
    fn prefer_the_same_first_across_more_reveals_not_more_permutations() {
        let board = Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]);
        let ranked = next(&board, Some(J), &[I, O], Bag::FULL, 3);
        assert_eq!((ranked[0].solved, ranked[0].total), (2, 7));
        assert_eq!(ranked[0].first.piece, J);
        assert!(ranked[0].first.hold);
        assert!(ranked.iter().skip(1).any(|o| o.solved == 1));
        assert!(
            ranked
                .windows(2)
                .all(|pair| pair[0].solved >= pair[1].solved)
        );

        let roots = next(&board, Some(O), &[I, O], Bag::FULL, 3);
        let raw = pc_routes(&board, Some(O), &[I, O, O], 3, MAX_PC_ROUTES);
        // Each O at the bottom has two possible orders for the remaining
        // two O placements. Only one reveal supplies both of these pieces.
        let opening = roots
            .iter()
            .find(|o| o.first.piece == O && o.first.cells[0].0 == 6)
            .unwrap();
        assert_eq!(
            raw.iter()
                .filter(|r| r[0].hint.cells == opening.first.cells)
                .count(),
            2
        );
        assert_eq!((opening.solved, opening.total), (1, 7));
    }
}
