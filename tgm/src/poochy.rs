//! Adapted from PoochyBot.java (4de098d), calcValleys and thinkMain.
//! See licenses/NullpoMino.txt. Scores use Aotaka units and bounded penalties.
use crate::{Board, Event, Phase, Position};

fn valleys(board: &Board) -> [i32; 3] {
    // Nullpo measures from the ceiling. The right edge is the reserved well.
    let d = board.0.map(|col| col.leading_zeros() as i32);
    let edge = d[0] - d[1];
    let mut needs = [edge.max(0) / 3, 0, 2 * i32::from(edge % 4 == 2)];
    for w in d.windows(3) {
        let (left, center, right) = (w[0], w[1], w[2]);
        let depth = center - left.max(right);
        needs[0] += depth.max(0) / 3;
        if left == right {
            match left - center {
                2 => {
                    needs[0] += 1;
                    needs[1] -= 1;
                    needs[2] -= 1;
                }
                1 => {
                    needs[1] += 1;
                    needs[2] += 1;
                }
                _ => {}
            }
        }
        if depth % 4 == 2 {
            let bias = (left - right).signum();
            needs[1] += 1 + bias;
            needs[2] += 1 - bias;
        }
    }
    needs
}

fn pressure(board: &Board) -> i32 {
    let [i, j, l] = valleys(board);
    let cost = |n: i32| if n > 0 { 1 << n.min(5) } else { 0 };
    let side = |n: i32| {
        if n > 3 {
            4 * cost(n / 2) + n % 2
        } else {
            n.max(0)
        }
    };
    20 * cost(i) + 4 * (side(j) + side(l))
}

fn clear_bonus(height: u32, lines: u8) -> i32 {
    // Preserve relative rewards within each band, normalized to a four-line bonus.
    let (weights, unit) = match height {
        16.. => (
            [0, 500_000, 1_000_000, 30_000_000, 100_000_000],
            100_000_000,
        ),
        12.. => ([0, 50_000, 100_000, 300_000, 1_000_000], 1_000_000),
        _ => ([0, 10, 50, 1_000, 100_000], 100_000),
    };
    ((weights[lines as usize] as i64 * 200 + unit / 2) / unit) as i32
}

pub(crate) fn adjustment(before: &Position, after: &Position, event: &Event) -> i32 {
    if before.phase != Phase::Playing
        || after.phase != Phase::Playing
        || before.physics().speed.gravity < 5120
    {
        return 0;
    }
    let height = 64
        - before
            .board
            .0
            .iter()
            .copied()
            .max()
            .unwrap_or_default()
            .leading_zeros();
    let bonus = clear_bonus(height, event.lines);
    if event.lines == 4 || after.board == Board::default() {
        return bonus;
    }
    bonus + pressure(&before.board) - pressure(&after.board)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reserved_well_and_asymmetric_valleys() {
        let mut field = Board([15; 10]);
        field.0[9] = 0;
        assert_eq!(valleys(&field), [0, 0, 0]);
        field.0[3] = 0;
        assert_eq!(valleys(&field), [1, 0, 0]);
        field.0[3] = 1;
        field.0[2] = 7;
        assert_eq!(valleys(&field), [0, 2, 0]);
        field.0.swap(2, 4);
        assert_eq!(valleys(&field), [0, 0, 2]);
    }
    #[test]
    fn rewards_track_headroom() {
        assert_eq!([11, 12, 16].map(|h| clear_bonus(h, 3)), [2, 60, 60]);
        assert_eq!([11, 12, 16].map(|h| clear_bonus(h, 4)), [200; 3]);
    }
}
