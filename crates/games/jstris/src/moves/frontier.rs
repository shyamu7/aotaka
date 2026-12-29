//! Bit-parallel placement enumeration. At each (orientation, x) we propagate
//! sets of anchor heights. No allocation or reconstruction of action paths.
use super::*;

// Flatten the collision masks in rotation-major order. Anchor x=-1 is legal
// for the vertical I, so each rotation uses eleven slots (x + 1).
const WIDTH: usize = 11;
const SLOTS: usize = 4 * WIDTH;
const START: usize = (SPAWN.x + 1) as usize;
const SPAWN_BIT: u64 = 1 << SPAWN.y;

#[inline]
fn shifted(bits: u64, dy: i8) -> u64 {
    if dy >= 0 { bits << dy } else { bits >> -dy }
}

#[inline]
fn descend(mut reached: u64, mut open: u64) -> u64 {
    // Repeated squaring of the contiguous downward path.
    for n in [1, 2, 4, 8, 16, 32] {
        reached |= (reached >> n) & open;
        open &= open >> n;
    }
    reached
}

/// Equivalent lock set to generate(), for internal plies only.
pub(crate) fn for_each_lock(board: &Board, piece: Piece, emit: impl FnMut([(u8, u8); 4], Spin)) {
    Rotations::Quarter.for_each_lock(board, piece, emit);
}

/// Adding an input preserves every old path. Both enumerators emit each
/// (cells, spin) just once, so an increase in size proves a new outcome.
pub(crate) fn half_adds_lock(board: &Board, piece: Piece) -> bool {
    let count = |policy: Rotations| {
        let mut n = 0;
        policy.for_each_lock(board, piece, |_, _| n += 1);
        n
    };
    piece != Piece::O && count(Rotations::Jstris180) > count(Rotations::Quarter)
}

impl Rotations {
    pub(crate) fn for_each_lock(
        self,
        board: &Board,
        piece: Piece,
        emit: impl FnMut([(u8, u8); 4], Spin),
    ) {
        enumerate(self, board, piece, None, emit);
    }

    /// Only constrain the landing. A spin may need an approach or kick
    /// above the target rectangle, so never cap the propagation masks.
    pub(crate) fn for_each_lock_below(
        self,
        board: &Board,
        piece: Piece,
        rows: u32,
        emit: impl FnMut([(u8, u8); 4], Spin),
    ) {
        debug_assert!(rows <= 40);
        enumerate(self, board, piece, Some(rows), emit);
    }
}

fn enumerate(
    rotations: Rotations,
    board: &Board,
    piece: Piece,
    ceiling: Option<u32>,
    mut emit: impl FnMut([(u8, u8); 4], Spin),
) {
    let forms = shapes(piece);
    let legal = masks(board, &forms);
    let fit = legal.as_flattened();
    if fit[START] & SPAWN_BIT == 0 {
        return;
    }
    let size = if piece == Piece::O { WIDTH } else { SLOTS };
    let mut caps = [u64::MAX; 4];
    if let Some(rows) = ceiling {
        let mut any = false;
        for (r, form) in forms.iter().enumerate() {
            // South I has its anchor one row above its highest cell.
            let top = form.iter().map(|&(_, y)| y).max().unwrap();
            caps[r] = (1u64 << (rows as i32 - i32::from(top)).max(0)) - 1;
            any |= legal[r].iter().any(|&valid| valid & caps[r] != 0);
        }
        if !any {
            return;
        }
    }
    let mut reached = [0u64; SLOTS];
    let mut dirty = 0u64;
    if board.0.iter().all(|&c| c >> (SPAWN.y - 2) == 0) {
        // Even the vertical I fits above all obstacles at the spawn height.
        // All rotations at x=4 and subsequent sideways shifts are legal.
        if piece != Piece::T && board.0.iter().all(|c| c & (c + 1) == 0) {
            // Without holes, every resting pose lies on a direct drop
            // below spawn. T still needs the last-action information.
            reached.copy_from_slice(fit);
        } else {
            for i in 0..size {
                if fit[i] & SPAWN_BIT != 0 {
                    reached[i] = SPAWN_BIT;
                    dirty |= 1 << i;
                }
            }
        }
    } else {
        reached[START] = SPAWN_BIT;
        dirty = 1 << START;
    }

    // A grounded T may be reachable with multiple different last actions.
    let mut plain = [0u64; SLOTS];
    plain[START] = SPAWN_BIT; // A grounded spawn can hard-drop without rotating.
    let mut turned = [0u64; SLOTS];
    let mut fifth = [0u64; SLOTS];
    let kicks = if piece == Piece::I { &I_KICKS } else { &JLSTZ };
    while dirty != 0 {
        let i = dirty.trailing_zeros() as usize;
        dirty &= dirty - 1;
        let r = i / WIDTH;
        let x = (i % WIDTH) as i8;
        let ys = descend(reached[i], fit[i]);
        reached[i] = ys;
        let mut add = |j: usize, bits: u64| {
            if bits & !reached[j] != 0 {
                reached[j] |= bits;
                dirty |= 1 << j;
            }
        };
        for dx in [-1, 1] {
            if (0..WIDTH as i8).contains(&(x + dx)) {
                let j = (i as i8 + dx) as usize;
                let bits = ys & fit[j];
                if piece == Piece::T {
                    plain[j] |= bits;
                }
                add(j, bits);
            }
        }
        if piece == Piece::O {
            continue;
        }
        if rotations == Rotations::Jstris180 {
            let opposite = (r ^ 2) * WIDTH;
            let j = opposite + x as usize;
            let direct = ys & fit[j];
            add(j, direct);
            if piece == Piece::T {
                turned[j] |= direct;
            }
            // Resolve priority per source height, not per destination. Neither
            // test can qualify for the quarter-turn fifth-kick exception.
            let (dx, dy) = HALF_KICK[r];
            let nx = x + dx;
            if (0..WIDTH as i8).contains(&nx) {
                let j = opposite + nx as usize;
                let kicked = shifted(ys & !direct, dy) & fit[j];
                add(j, kicked);
                if piece == Piece::T {
                    turned[j] |= kicked;
                }
            }
        }
        for cw in [true, false] {
            let nr = (r + if cw { 1 } else { 3 }) % 4;
            let sign = if cw { 1 } else { -1 };
            let mut remaining = ys;
            for (k, &(dx, dy)) in kicks[if cw { r } else { nr }].iter().enumerate() {
                let nx = x + sign * dx;
                if !(0..WIDTH as i8).contains(&nx) {
                    continue;
                }
                let j = nr * WIDTH + nx as usize;
                let dy = dy * sign;
                let bits = shifted(remaining, dy) & fit[j];
                if piece == Piece::T {
                    if k == 4 {
                        fifth[j] |= bits;
                    } else {
                        turned[j] |= bits;
                    }
                }
                add(j, bits);
                // Only the first successful SRS kick applies per source height.
                remaining &= !shifted(bits, -dy);
                if remaining == 0 {
                    break;
                }
            }
        }
    }

    for i in 0..size {
        let r = i / WIDTH;
        let x = (i % WIDTH) as i8 - 1;
        let mut locks = reached[i] & !(fit[i] << 1) & caps[r];
        // I, S and Z have two equivalent pairs of rotations, with their
        // anchors offset by one row (south) or one column (west).
        if matches!(piece, Piece::I | Piece::S | Piece::Z) {
            if r == 2 {
                locks &= !(reached[i - 2 * WIDTH] << 1);
            }
            if r == 3 && x >= 0 {
                locks &= !reached[i - 2 * WIDTH - 1];
            }
        }
        while locks != 0 {
            let y = locks.trailing_zeros() as i8;
            let bit = 1 << y;
            locks &= locks - 1;
            let p = Pose { x, y, r };
            let squares = cells(&forms, p);
            if piece != Piece::T {
                emit(squares, Spin::None);
                continue;
            }
            let normal = (plain[i] | (reached[i] >> 1)) & bit != 0;
            let spin = if (turned[i] | fifth[i]) & bit != 0 {
                classify(board, piece, p, 1)
            } else {
                Spin::None
            };
            if normal || spin == Spin::None {
                emit(squares, Spin::None);
            }
            if spin == Spin::Full || (spin == Spin::Mini && fifth[i] & bit != 0) {
                emit(squares, Spin::Full);
            }
            if spin == Spin::Mini && turned[i] & bit != 0 {
                emit(squares, Spin::Mini);
            }
        }
    }
}
