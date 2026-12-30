//! Geometric T-slot potential only. The caller picks either the real field
//! (Nana) or the compacted preview (CC2 / s2-bot-lab) for terrain features.
//! No route, spin or attack is certified here. See docs/stage12/12.6.
use crate::{Board, Piece};
use aotaka_core::supply::Bag;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Projection {
    /// Compacted after each virtual double. A partial slot leaves it intact.
    pub board: Board,
    /// Slots seen, including a final incomplete slot.
    pub fills: u32,
    /// Sum of hypothetical clear sizes, including a possible final single.
    pub lines: u32,
    pub doubles: u32,
}

/// Count each remaining visible T once, including one in Hold. The caller
/// passes the suffix after the candidate lock and any Hold consumption.
pub fn project(
    board: &Board,
    held: Option<Piece>,
    remaining: &[Piece],
    limit: usize,
) -> Projection {
    let supply =
        usize::from(held == Some(Piece::T)) + remaining.iter().filter(|&&p| p == Piece::T).count();
    cutouts(board, limit.min(supply))
}

/// Optional CC2 supply estimate. Rewind the publicly inferred bag AFTER
/// the preview to the candidate lock. A near-empty bag gives a future
/// opportunity, never a playable piece. Fall back on inconsistent resync.
pub fn project_bag(
    board: &Board,
    held: Option<Piece>,
    remaining: &[Piece],
    after: Bag,
    limit: usize,
) -> Projection {
    let mut mask = after.draws().fold(0u8, |m, p| m | (1 << p as u8));
    if mask == 0 {
        return project(board, held, remaining, limit);
    }
    for &piece in remaining.iter().rev() {
        if mask == 0x7f {
            mask = 0;
        }
        let bit = 1 << piece as u8;
        if mask & bit != 0 {
            return project(board, held, remaining, limit);
        }
        mask |= bit;
    }
    let supply = usize::from(held == Some(Piece::T))
        + usize::from(mask & (1 << Piece::T as u8) != 0)
        + usize::from(mask.count_ones() <= 3);
    cutouts(board, limit.min(supply))
}

// A downward T enters from the exposed shoulder at height y. Its stem
// extends to y-1. The roof on the far side must form the pattern 101.
// Prefer an exposed left shoulder, then a right one, each left to right.
fn slot(board: &Board) -> Option<(u8, u8)> {
    let mut right = None;
    for (i, c) in board.0.windows(3).enumerate() {
        let y = u64::BITS - c[0].min(c[2]).leading_zeros();
        if !(1..39).contains(&y) || c[1] >> (y - 1) != 0 || c[0].max(c[2]) >> (y - 1) & 7 != 5 {
            continue;
        }
        let center = (i as u8 + 1, y as u8);
        if c[0] < c[2] {
            return Some(center);
        }
        right.get_or_insert(center);
    }
    right
}

fn cutouts(board: &Board, limit: usize) -> Projection {
    let mut out = Projection {
        board: *board,
        fills: 0,
        lines: 0,
        doubles: 0,
    };
    for _ in 0..limit.min(3) {
        let Some((x, y)) = slot(&out.board) else {
            break;
        };
        let mut next = out.board;
        let rows = next.lock_rows(&[(x - 1, y), (x, y), (x + 1, y), (x, y - 1)]);
        // A settled field has no pre-filled lines. Never claim credit for
        // an unrelated complete row on malformed input.
        if rows & !(3 << (y - 1)) != 0 {
            break;
        }
        out.fills += 1;
        let lines = rows.count_ones();
        out.lines += lines;
        if lines < 2 {
            break;
        }
        out.doubles += 1;
        out.board = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use Piece::*;

    fn stack() -> Board {
        // Clearing the top double reveals a left-edge slot, which in turn
        // exposes the one at the right edge.
        Board([55, 51, 119, 31, 15, 95, 63, 61, 60, 125])
    }

    #[test]
    fn visible_supply_caps_sequential_doubles_and_never_consumes_the_field() {
        let b = stack();
        let q = [I, S, T, Z, O, J, L, T];
        let none = project(&b, None, &q[..2], 3);
        assert_eq!((none.fills, none.board), (0, b));
        let one = project(&b, Some(T), &q[..2], 3);
        assert_eq!((one.fills, one.doubles, one.lines), (1, 1, 2));
        let two = project(&b, Some(T), &q, 2);
        assert_eq!(two, project(&b, None, &q, 3));
        assert_eq!(two.doubles, 2);
        let three = project(&b, Some(T), &q, 3);
        assert_eq!((three.fills, three.doubles, three.lines), (3, 3, 6));
        assert_eq!(three.board, Board([0, 0, 1, 0, 0, 1, 0, 0, 0, 1]));
        assert_eq!(b, stack());
        assert_eq!(project(&b, Some(T), &q, 0), none);
    }

    #[test]
    fn partial_slots_count_once_but_do_not_change_terrain() {
        for missing in [1, 3] {
            let mut b = Board([1, 0, 5, 3, 3, 3, 3, 3, 3, 3]);
            b.0[9] &= !missing;
            for _ in 0..2 {
                let p = project(&b, Some(T), &[T], 2);
                assert_eq!(
                    (p.fills, p.lines, p.doubles, p.board),
                    (1, u32::from(missing == 1), 0, b)
                );
                b.0.reverse();
            }
        }
    }

    #[test]
    fn bag_rewind_handles_boundary_and_missing_or_inconsistent_observations() {
        let b = stack();
        let tail = Bag::remaining(&[I, S, Z, O, L, J]);
        // Rewinding T crosses the boundary. The preceding bag contains
        // only J, so only the short-bag estimate and Hold contribute.
        assert_eq!(project_bag(&b, Some(T), &[J, T], tail, 3).fills, 2);
        assert_eq!(project_bag(&b, Some(T), &[T, J], Bag::FULL, 3).fills, 3);
        assert_eq!(project_bag(&b, None, &[I], Bag::default(), 3).fills, 0);
        assert_eq!(project_bag(&b, None, &[I], tail, 3).fills, 0);
        assert_eq!(
            project_bag(&b, None, &[], Bag::remaining(&[I, S, Z, O]), 3).fills,
            0
        );
    }

    #[test]
    fn partial_cutout_cannot_overwrite_a_committed_double() {
        let mut b = stack();
        b.0[6] &= !(1 << 3);
        let one = project(&b, Some(T), &[], 3);
        let both = project(&b, Some(T), &[T], 3);
        assert_eq!((both.fills, both.lines, both.doubles), (2, 3, 1));
        assert_eq!(both.board, one.board);
        assert_ne!(both.board, b);
    }

    #[test]
    fn mirrored_and_highest_slots_match_cell_judge() {
        for shift in [0, 37] {
            let mut b = Board([1, 0, 5, 3, 3, 3, 3, 3, 3, 3].map(|c| c << shift));
            for x in [1, 8] {
                let mut expected = b;
                let y = shift + 1;
                let cells = [(x - 1, y), (x, y), (x + 1, y), (x, y - 1)];
                let landing = aotaka_core::Landing {
                    cells,
                    spin: crate::Spin::None,
                    path: String::new(),
                };
                assert_eq!(expected.judge(&landing), Ok(2));
                assert_eq!(project(&b, None, &[T], 2).board, expected);
                b.0.reverse();
            }
        }
    }

    #[test]
    fn blocked_or_out_of_bounds_shapes_are_ignored() {
        for b in [
            Board::default(),
            Board([u64::MAX; 10]),
            Board([1, 1, 5, 3, 3, 3, 3, 3, 3, 3]),
            Board([1, 0, 7, 3, 3, 3, 3, 3, 3, 3]),
            Board([1 << 38, 0, 5 << 38, 0, 0, 0, 0, 0, 0, 0]),
        ] {
            assert_eq!(project(&b, Some(T), &[], 3).fills, 0);
        }
    }
}
