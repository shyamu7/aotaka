//! Policy scores and terrain projections. These never mutate the simulated lock.
use super::{ATTACK, Board, Piece, Spin, State, Weights, heights, moves, simulation, spin};
use aotaka_engine::features;

// Project one open T cavity on a copy. The center and entry side must be
// clear all the way up. Only the real move generator can award an attack.
pub(super) fn cavity(board: &Board, heights: &[i32; 10]) -> Option<(Board, u8)> {
    open_slot(board, heights, false)
}

// A T can bridge a vertical well. The two side corners support the arms,
// so the square below the stem need not be filled.
pub(super) fn open_slot(board: &Board, heights: &[i32; 10], bridges: bool) -> Option<(Board, u8)> {
    let mut best = None;
    for x in 1..9 {
        let floor = if bridges {
            heights[x - 1].min(heights[x + 1]) - 1
        } else {
            heights[x]
        };
        if floor < heights[x] {
            continue;
        }
        let (l, r) = (heights[x - 1], heights[x + 1]);
        let roof = if l == floor + 1 && r >= floor + 3 {
            x + 1
        } else if r == floor + 1 && l >= floor + 3 {
            x - 1
        } else {
            continue;
        };
        if (board.0[roof] >> floor) & 7 != 5 {
            continue;
        }
        let (x, y) = (x as u8, floor as u8 + 1);
        let mut projected = *board;
        let n = projected.lock_cells(&[(x - 1, y), (x, y), (x + 1, y), (x, y - 1)]);
        if n == 2 {
            return Some((projected, n));
        }
        if best.is_none_or(|(_, old)| n > old) {
            best = Some((projected, n));
        }
    }
    best
}

// A T double needs a one-cell notch with room for a roof on one side.
// Reward nearly complete rows only. A deep well is better left for an I.
pub(super) fn shelf(h: &[i32; 10], board: &Board, peak: i32) -> i32 {
    if peak >= 11 {
        return 0;
    }
    let mut best = 0;
    for x in 1..9 {
        let y = h[x];
        let left = h[x - 1] - y;
        let right = h[x + 1] - y;
        if left.min(right) != 1 || left.max(right) > 2 {
            continue;
        }
        let mut missing = 0;
        for (i, c) in board.0.iter().enumerate() {
            if i.abs_diff(x) > 1 {
                missing += 2 - ((c >> y) & 3).count_ones();
                if missing > 3 {
                    break;
                }
            }
        }
        best = best.max(match missing {
            0 => 100,
            1 => 76,
            2 => 48,
            3 => 25,
            _ => 0,
        });
    }
    best
}

// A vertical T under a roof can kick into a triple. The column pattern is
// just a cheap filter. Check reachable rotations before projecting a clear.
pub(super) fn triple(board: &Board, rotations: moves::Rotations) -> Option<Board> {
    // A covered vertical channel must have at least four empty cells and
    // an adjacent one-cell gap for the side arm of the T.
    let possible = board.0.iter().enumerate().any(|(x, &col)| {
        let open = !(col | (col >> 1) | (col >> 2) | (col >> 3));
        if open & (col >> 4) == 0 {
            return false;
        }
        let arm = |c: u64| c & !(c >> 1) & (c >> 2);
        (x > 0 && arm(board.0[x - 1]) != 0) || (x < 9 && arm(board.0[x + 1]) != 0)
    });
    if !possible {
        return None;
    }
    // A triple needs three vertically aligned vacancies with exactly one
    // extra vacancy on the middle row. Stop early on unrelated buried holes.
    let mut single = 0u64;
    let mut none = u64::MAX;
    let mut double = 0u64;
    let mut vertical = 0u64;
    for &c in &board.0 {
        double = (double & c) | (single & !c);
        single = (single & c) | (none & !c);
        none &= c;
        vertical |= !(c | (c >> 1) | (c >> 2));
    }
    if single & (double >> 1) & (single >> 2) & vertical == 0 {
        return None;
    }
    let mut projected = None;
    rotations.for_each_lock(board, Piece::T, |cells, spin| {
        if spin == Spin::Full && projected.is_none() {
            let mut after = *board;
            if after.lock_cells(&cells) == 3 {
                projected = Some(after);
            }
        }
    });
    projected
}

// A bottom row with one gap is a potential downstack entry, even when
// the protocol does not label garbage. Only score the real board.
pub(super) fn buried_entry(board: &Board) -> i32 {
    let mut gap = None;
    for &col in &board.0 {
        if col & 1 == 0 {
            if gap.is_some() {
                return 0;
            }
            gap = Some(col);
        }
    }
    gap.map_or(0, |c| c.count_ones().min(6) as i32)
}

// Find the top entry of a contiguous stack of single-gap rows. At a
// switch, blocks in the upper packet are unavoidable cover for the lower
// gap. Count only additional cover above the packet.
pub(super) fn entry_cost(board: &Board) -> i32 {
    let mut missing = 0u64;
    let mut multiple = 0u64;
    for &col in &board.0 {
        multiple |= missing & !col;
        missing |= !col;
    }
    let rows = (missing & !multiple).trailing_ones().min(40);
    if rows < 2 {
        return 40 * buried_entry(board);
    }
    let mut mask = (1u64 << rows) - 1;
    let mut cost = 0;
    for weight in [50, 25] {
        let top = 63 - mask.leading_zeros();
        let col = *board.0.iter().find(|&&c| c & (1 << top) == 0).unwrap();
        cost += weight * (col >> rows).count_ones().min(6) as i32;
        mask &= col;
        if mask == 0 {
            break;
        }
    }
    cost
}

// Legacy evaluation projects slots even with no visible T. In Spin, each
// projected cutout must be backed by a distinct T in Hold or the known tail.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub(super) enum Slots {
    Legacy(bool),
    Known(u8, moves::Rotations),
}

impl Slots {
    pub(super) fn rotations(self) -> moves::Rotations {
        match self {
            Self::Legacy(_) => moves::Rotations::Quarter,
            Self::Known(_, rotations) => rotations,
        }
    }

    pub(super) fn new(
        focus: Option<moves::Rotations>,
        has_t: bool,
        after: &State,
        queue: &[Piece],
    ) -> Self {
        let Some(rotations) = focus else {
            return Self::Legacy(has_t);
        };
        let held = u8::from(after.held == Some(Piece::T));
        let visible = queue[after.cursor..]
            .iter()
            .filter(|&&p| p == Piece::T)
            .count() as u8;
        Self::Known(held + visible, rotations)
    }
}

pub(super) fn evaluate(s: &State, has_t: bool, w: &Weights) -> i32 {
    terrain(s, Slots::Legacy(has_t), w)
}

// The relative columns omit the unknown bottom holes. Include a rise
// in the headroom needed for a donation. At low height a fresh packet
// may still be a useful well. Only charge its top-out cost near spawn.
pub(super) fn edge_terrain(
    before: &State,
    after: &State,
    slots: Slots,
    rise: u8,
    rows: u64,
    w: &Weights,
) -> i32 {
    let raised = if matches!(slots, Slots::Known(..)) {
        u32::from(rise)
            + if rows == 0 {
                before.pending - after.pending
            } else {
                0
            }
    } else {
        0
    };
    terrain_at(after, slots, w, raised as i32)
}

pub(super) fn terrain(s: &State, slots: Slots, w: &Weights) -> i32 {
    terrain_at(s, slots, w, 0)
}

pub(super) fn terrain_at(s: &State, slots: Slots, w: &Weights, raised: i32) -> i32 {
    terrain_for(s, slots, w, raised, true, true)
}

pub(super) fn terrain_for(
    s: &State,
    slots: Slots,
    w: &Weights,
    raised: i32,
    tspin: bool,
    combo: bool,
) -> i32 {
    let (has_t, mut left) = match slots {
        Slots::Legacy(t) => (t, 3),
        Slots::Known(n, _) => (n > 0, n),
    };
    let mut h = heights(&s.board);
    let original_peak = *h.iter().max().unwrap();
    let bridges = matches!(slots, Slots::Known(..))
        && original_peak + raised + s.pending.min(40) as i32 <= 10;
    let mut board = s.board;
    let mut value = if ATTACK {
        0
    } else {
        -40 * buried_entry(&s.board) - entry_cost(&s.board) / 2
    };
    if tspin
        && !ATTACK
        && has_t
        && let Some(after) = triple(&board, slots.rotations())
    {
        board = after;
        h = heights(&board);
        value += 530;
        left -= 1;
    }
    if tspin
        && left > 0
        && let Some((projected, n)) = open_slot(&board, &h, bridges)
    {
        let weights = if matches!(slots, Slots::Known(..)) {
            [135, 320, 620]
        } else {
            match (ATTACK, has_t) {
                (true, true) => [110, 182, 335],
                (true, false) => [45, 125, 190],
                (false, true) => [95, 210, 360],
                (false, false) => [36, 128, 255],
            }
        };
        value += weights[n as usize];
        if bridges && n == 2 {
            // Cover is temporary only if the projected clear actually opens
            // a previously buried shaft. Never award lines for this estimate.
            value += 40 * spin::reopened(&board, &projected);
        }
        if n == 2 || (n == 1 && has_t) {
            board = projected;
            h = heights(&board);
            if !ATTACK
                && left >= 2
                && let Some((_, 2)) = open_slot(&board, &h, bridges)
            {
                value += 160;
            }
        }
    }
    let peak = if matches!(slots, Slots::Known(..)) && !bridges {
        original_peak
    } else {
        *h.iter().max().unwrap()
    };
    let build = match slots {
        Slots::Known(..) => board == s.board,
        Slots::Legacy(_) => value == 0,
    };
    if tspin && has_t && build {
        let flat = shelf(&h, &board, peak);
        value += if bridges {
            flat.max(spin::setup(&h, &board))
        } else {
            flat
        };
    }
    if tspin && bridges && !has_t {
        // A useful shelf outlives the preview. Preserve its option value
        // without removing any cells or projecting an unavailable T.
        value += if let Some((_, n)) = open_slot(&board, &h, true) {
            (n as i32 + 1) * 156
        } else {
            spin::setup(&h, &board) * 13 / 10
        };
    }
    if !ATTACK && s.chain.b2b {
        value += 10 * (14 - peak).clamp(0, 10);
    }
    let well = (0..10).min_by_key(|&x| h[x]).unwrap();
    let surface = features::Surface::measure(&board, &h, Some(well));
    value -= w.holes * surface.holes + w.rough * surface.roughness + 7 * surface.squared_roughness;
    // Count horizontal transitions with solid walls relative to an empty field.
    let mut last = u64::MAX;
    for &c in &board.0 {
        value -= 4 * (c ^ last).count_ones() as i32;
        last = c;
        // A contiguous column of low ones has nothing covering a hole.
        if c & c.wrapping_add(1) != 0 {
            let cover = (c >> c.trailing_ones()).count_ones() as i32;
            value -= w.cover * cover.min(8);
        }
    }
    value += 4 * (last.count_ones() as i32 + u64::BITS as i32);
    let depth = features::well_depth(&board, well, h[well] as u32).min(4) as i32;
    if matches!(slots, Slots::Known(..)) {
        value += spin::access(&board, &h, well);
        if bridges && h[well] <= 1 && depth > 0 {
            value += match well {
                3 | 6 => 75,
                0 | 2 | 7 | 9 => 60,
                _ => 0,
            };
        }
        if bridges && depth >= 3 && s.held == Some(Piece::I) {
            value += 100;
        }
    }
    let risk = peak + s.pending.min(40) as i32;
    value
        + w.well * depth
        + 60 * i32::from(s.chain.b2b)
        + i32::from(combo) * (if ATTACK { 12 } else { 48 }) * s.chain.streak.min(6) as i32
        - w.height * peak
        - w.danger * (risk - 10).max(0)
        - 370 * (risk + raised - 15).max(0)
}

pub(super) fn safety_margin(board: &Board, pending: u32) -> i32 {
    if ATTACK {
        return 0;
    }
    let peak = features::peak(board);
    (14 - peak - pending.min(40) as i32).clamp(0, 6)
}

pub(super) fn reward(
    before: &State,
    result: &simulation::Outcome,
    piece: Piece,
    spin: Spin,
    w: &Weights,
    deferred: u32,
    risen: u8,
) -> i32 {
    let s = &result.after;
    let a = &result.attack;
    let lines = result.rows.count_ones() as u8;
    let cancelled = result.cancelled;
    // Fade efficiency bonuses as the spawn area becomes crowded. A hard
    // height cutoff used to make spending a T suddenly cheap after a rise.
    let space = safety_margin(
        &before.board,
        before
            .pending
            .saturating_sub(deferred)
            .saturating_add(u32::from(risen)),
    );
    let streak = before.chain.streak;
    let had_b2b = before.chain.b2b;
    let mut reward = if a.pc {
        if ATTACK { 1100 } else { 1800 }
    } else {
        let base = match (lines, spin) {
            (0, _) => 0,
            (1, Spin::Full) => 140,
            (2, Spin::Full) => w.double_spin,
            (3, Spin::Full) => 630,
            (4, _) => w.quad,
            _ => -165 + 36 * lines as i32,
        };
        // Consecutive attacks reduce the time available to downstack.
        let burst = if s.chain.streak >= 2 {
            23 * i32::from(a.base)
        } else {
            0
        };
        base + if ATTACK { burst } else { 0 } + w.b2b * a.chain as i32 + w.combo * a.combo as i32
    };
    if piece == Piece::T && (lines == 0 || spin != Spin::Full) && !a.pc {
        reward -= w.wasted_t;
    }
    if space > 0 && !a.pc {
        let mut bonus = match (lines, spin) {
            (0, _) => 0,
            (1, Spin::Full) => 80,
            (2, Spin::Full) => 465,
            (3, Spin::Full) => 455,
            (4, _) => -135,
            _ => -170,
        } + 100 * i32::from(a.chain);
        if piece == Piece::T && (lines == 0 || spin != Spin::Full) {
            bonus -= 195;
        }
        if had_b2b && !s.chain.b2b {
            bonus -= 115;
        }
        reward += bonus * space / 6;
    }
    if !ATTACK && !a.pc && lines > 0 {
        // Blend the tactical preferences with actual sent + cancelled lines.
        // At high REN a single can send as much as a quad.
        let actual = 165 * i32::from(a.total());
        let share = (30 + 11 * streak.saturating_sub(1).min(7) as i32).min(100);
        reward = (reward * (100 - share) + actual * share) / 100;
    }
    if space > 0 && !a.pc && streak >= 2 {
        // Value pressure delivered before the combo breaks.
        reward += 6 * space * (i32::from(a.total()) - cancelled as i32).min(5);
    }
    reward += 40 * cancelled as i32;
    if result.rise > 0 {
        let risk = result.rise.min(40) as i32;
        let center = *heights(&s.board)[3..7].iter().max().unwrap();
        reward -= risk * 50 + 400 * (center + risk - 17).max(0);
    }
    reward
}
