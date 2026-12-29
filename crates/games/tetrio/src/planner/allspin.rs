//! Reserve at most one beam slot for a recoverable non-T setup.
//! The probe never modifies a node's gain, score or actual game state.
use super::{Child, Piece, Position, Search, evaluate};
use crate::{Board, Spin};

fn holes(b: Board) -> u32 {
    b.0.iter()
        .map(|c| 64 - c.leading_zeros() - c.count_ones())
        .sum()
}

fn continuation(n: &Child<'_>, q: &[Piece], before: Board, cfg: Search) -> Option<i64> {
    let setup = &n.turns.last;
    let rest = &q[n.cursor..];
    let field = n.pos.field;
    if setup.landing.lock.lines != 0
        || !setup.outcome.risen.is_empty()
        || rest.is_empty()
        || !setup
            .landing
            .cells
            .iter()
            .any(|&(x, y)| y > 0 && (field.board.0[x as usize] >> (y - 1)) & 1 == 0)
    {
        return None;
    }
    let mut best = None;
    for hold in [false, true] {
        if hold && n.pos.hold == Some(rest[0]) {
            continue;
        }
        let Some(draw) = n.pos.draw(rest, hold) else {
            continue;
        };
        if !field.covers_spin(draw.piece, before, setup.landing.cells) {
            continue;
        }
        // Geometry alone cannot certify the last rotation, kick or lock frame.
        for m in n.pos.moves(draw.piece, hold, cfg) {
            if m.lock.lines == 0
                || m.lock.spin() == Spin::None
                || m.cells
                    .iter()
                    .any(|&(x, y)| before.0[x as usize] & (2_u64 << y) != 0)
                || (m.lock.garbage_lines == 0 && holes(m.after.board) > holes(before))
            {
                continue;
            }
            let Some((pos, turn)) = n.pos.resolve(draw, m, cfg) else {
                continue;
            };
            let next = &rest[draw.consumed..];
            if !next.is_empty() && !pos.valid_start(next, cfg) {
                continue;
            }
            let value = n.gain + turn.gain(n.pos.frame) + evaluate(&pos, &turn.outcome, cfg.policy);
            best = best.max(Some(value));
        }
    }
    best
}

pub(super) fn protect(root: &Position, q: &[Piece], nodes: &mut [Child<'_>], cfg: Search) -> usize {
    if cfg.width < 2
        || nodes.len() <= cfg.width
        || root.incoming().next().is_some()
        || root.field.board.0.iter().any(|&c| c >= 1 << 12)
    {
        return 1;
    }
    let mut best = None;
    for (i, n) in nodes.iter().enumerate() {
        if cfg.expired() {
            return 1;
        }
        // No actual or speculative garbage can rise from an empty queue.
        let before = n
            .turns
            .prefix
            .last()
            .map_or(root.field.board, |t| t.landing.after.board);
        if let Some(value) = continuation(n, q, before, cfg)
            && best.is_none_or(|(v, _)| value > v)
        {
            best = Some((value, i));
        }
    }
    if let Some((_, i)) = best
        && i > 0
    {
        nodes[1..=i].rotate_right(1);
        return 2;
    }
    1
}
