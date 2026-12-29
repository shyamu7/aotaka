use super::Child;
use crate::{Board, Piece};

// Necessary conditions for a shallow PC in the remaining visible locks.
// Full columns split the empty cells into independent strips. Clearing
// complete rows cannot join those strips within this height budget.
fn pc_candidate(board: Board, remaining: usize) -> bool {
    let area = board.0.iter().map(|c| c.count_ones()).sum::<u32>();
    if area == 0 || area >= 40 {
        return false;
    }
    (1..=remaining).any(|n| {
        let cells = area + 4 * n as u32;
        if !cells.is_multiple_of(10) || cells > 40 {
            return false;
        }
        let rows = cells / 10;
        let mut open = 0u32;
        for c in board.0 {
            if c >> rows != 0 {
                return false;
            }
            let gaps = rows - c.count_ones();
            if gaps == 0 && !open.is_multiple_of(4) {
                return false;
            }
            open += gaps;
        }
        true
    })
}

// Keep a bounded set of alternatives in the same deterministic worker pool.
// No synthetic attack for either objective. They must win on actual outcomes.
pub(super) fn prune(nodes: &mut Vec<Child<'_>>, width: usize, left: usize, protected: usize) {
    if left == 0 || nodes.len() <= width {
        nodes.truncate(width);
        return;
    }
    let available = width.saturating_sub(protected);
    let mut pc = (width / 4).min(8).min(available);
    let mut ren = (width / 8).min(3).min(available - pc);
    let core = width - pc - ren;
    let mut seen = std::collections::HashSet::new();
    let mut extra = vec![];
    for (i, n) in nodes.iter().enumerate().skip(core) {
        if pc == 0 && ren == 0 {
            break;
        }
        let combo = n.pos.duel.players[0].combo;
        let keep_ren = ren > 0 && combo.is_some();
        let keep_pc = pc > 0 && pc_candidate(n.pos.field.board, left);
        if !(keep_pc || keep_ren) || !seen.insert((n.pos.field.board, n.pos.hold, n.cursor, combo))
        {
            continue;
        }
        if keep_pc {
            pc -= 1;
        } else {
            ren -= 1;
        }
        extra.push(i);
    }
    let mut general = width - extra.len();
    let mut index = 0;
    nodes.retain(|_| {
        let keep = if extra.contains(&index) {
            true
        } else if general > 0 {
            general -= 1;
            true
        } else {
            false
        };
        index += 1;
        keep
    });
}

// Value usable I wells and T roofs near the surface, only with a visible
// matching piece. These are frontier hints; timed_moves decides reachability.
pub(super) fn potential(board: Board, hold: Option<Piece>, q: &[Piece], pending: u64) -> i64 {
    let h = board.0.map(|c| 64 - c.leading_zeros());
    let top = *h.iter().max().unwrap();
    if top + pending.min(20) as u32 >= 15 {
        return 0;
    }
    let visible = |piece| hold == Some(piece) || q.contains(&piece);
    let mut best = 0;
    if visible(Piece::I) {
        for (x, &y) in h.iter().enumerate() {
            let filled = board
                .0
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != x)
                .fold(!0, |mask, (_, c)| mask & c);
            best = best.max([0, 0, 24, 58, 120][(filled >> y).trailing_ones().min(4) as usize]);
        }
    }
    if visible(Piece::T) {
        for x in 1..9 {
            let y = h[x];
            let l = h[x - 1].saturating_sub(y);
            let r = h[x + 1].saturating_sub(y);
            if l.min(r) != 1 {
                continue;
            }
            let roof = l.max(r) >= 3 && (board.0[if l > r { x - 1 } else { x + 1 }] >> y) & 7 == 5;
            if !roof && l.max(r) > 2 {
                continue;
            }
            let gaps = board
                .0
                .iter()
                .enumerate()
                .filter(|(i, _)| i.abs_diff(x) > 1)
                .map(|(_, c)| 2 - ((c >> y) & 3).count_ones())
                .sum::<u32>();
            if gaps <= 3 {
                best = best.max(if roof {
                    190 - 40 * i64::from(gaps)
                } else {
                    65 - 15 * i64::from(gaps)
                });
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pc_needs_the_right_area_and_connected_strips() {
        let two = Board([3, 3, 3, 3, 3, 3, 0, 0, 0, 0]);
        assert!(!pc_candidate(two, 1));
        assert!(pc_candidate(two, 2));
        assert!(!pc_candidate(Board([0, 3, 3, 3, 3, 3, 3, 0, 0, 0]), 2));
    }
}
