//! Project a visible Jstris lock. No evaluation weights, future holes or hidden draws.
use super::{Board, Piece, Spin, State, moves};
use crate::rules::Attack;
use tetrisbot_engine::preview;

pub(super) struct Outcome {
    pub after: State,
    pub rows: u64,
    pub attack: Attack,
    pub cancelled: u32,
    pub rise: u32,
}

pub(super) fn lock(
    mut s: State,
    cells: &[(u8, u8); 4],
    spin: Spin,
    deferred: u32,
    risen: u8,
) -> Outcome {
    let rows = s.board.lock_rows(cells);
    let lines = rows.count_ones() as u8;
    let attack = s
        .chain
        .score(lines, spin, risen == 0 && s.board == Board::default());
    let cancelled = u32::from(attack.total()).min(s.pending);
    s.pending -= cancelled;
    // A clear blocks insertion. Only packets still pending can be cancelled later.
    let rise = if lines == 0 {
        s.pending.saturating_sub(deferred)
    } else {
        0
    };
    s.pending -= rise;
    Outcome {
        after: s,
        rows,
        attack,
        cancelled,
        rise,
    }
}

pub(super) fn choices(
    s: State,
    queue: &[Piece],
) -> impl Iterator<Item = (bool, State, Piece, bool)> {
    let visible = &queue[s.cursor..];
    [false, true].into_iter().filter_map(move |hold| {
        let draw = preview::draw(visible, s.held, hold)?;
        if hold && draw.piece == visible[0] {
            return None;
        }
        let after = State {
            cursor: s.cursor + draw.consumed,
            held: draw.stored,
            ..s
        };
        let has_t = after.held == Some(Piece::T) || queue[after.cursor..].contains(&Piece::T);
        Some((hold, after, draw.piece, has_t))
    })
}

// On a synchronous lock, all previously queued packets are due. A clear
// blocks insertion. For <=20 lines the unknown holes are below spawn height.
// Beyond 20 the spawn row itself has at most one empty cell.
pub(super) fn blocked_after_rise(state: &State, due: u32, next: Option<Piece>) -> bool {
    let rise = if state.chain.streak == 0 { due } else { 0 };
    blocked_at_height(state, rise, next)
}

pub(super) fn blocked_at_height(state: &State, rise: u32, next: Option<Piece>) -> bool {
    if rise > 20 {
        return true;
    }
    if rise == 0 {
        return state.board.0[3..7].iter().any(|v| v >> 20 != 0)
            && next.is_some_and(|p| !moves::can_spawn(&state.board, p));
    }
    raised_surface(&state.board, rise)
        .is_none_or(|shifted| next.is_some_and(|p| !moves::can_spawn(&shifted, p)))
}

// Unknown holes cannot be used as future landing sites. Treat inserted
// rows as the floor for movement only. Scoring still uses surface-relative
// coordinates so the artificial floor can never count as cleared rows.
pub(super) fn raised_surface(board: &Board, rise: u32) -> Option<Board> {
    if rise > 20 || board.0.iter().any(|v| v >> (40 - rise) != 0) {
        return None;
    }
    let floor = (1u64 << rise) - 1;
    Some(Board(board.0.map(|col| (col << rise) | floor)))
}
