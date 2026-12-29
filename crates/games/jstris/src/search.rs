//! Deterministic beam search over the observable queue only.
use crate::{Board, Piece, Spin, Weights, moves, rules::Chain};
use std::{cmp::Reverse, collections::HashSet};

mod book;
mod cache;
mod graph;
mod nnue;
pub(crate) mod tree;

pub(crate) mod live;
mod rescue;
mod setups;
mod spin;
mod value;

fn thread_count() -> usize {
    #[cfg(not(target_arch = "wasm32"))]
    if rayon::current_thread_index().is_some() {
        return rayon::current_num_threads();
    }
    1
}

#[derive(Default)]
struct Extra<'a> {
    draws: &'a [Piece],
    planner: Option<&'a mut live::Planner>,
}
mod pc;
#[cfg(test)]
mod survival;
mod tactics;
mod tempo;
pub(crate) mod threat;

const ATTACK: bool = cfg!(feature = "attack");

#[derive(Clone, Copy)]
pub struct Config {
    pub width: usize,
    pub depth: usize,
    pub weights: Weights,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            weights: Weights::default(),
            width: 24,
            depth: if ATTACK { 5 } else { 6 },
        }
    }
}

pub(crate) struct Decision {
    pub action: String,
    pub nodes: usize,
    pub depth: usize,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct State {
    board: Board,
    held: Option<Piece>,
    cursor: usize,
    chain: Chain,
    pending: u32,
}

#[derive(Clone, Copy)]
struct Node {
    route: tactics::Route,
    state: State,
    first: usize,
    reward: i32,
    score: i32,
    inputs: usize,
}

// Project one open T cavity on a copy. The center and entry side must be
// clear all the way up. Only the real move generator can award an attack.
fn cavity(board: &Board, heights: &[i32; 10]) -> Option<(Board, u8)> {
    open_slot(board, heights, false)
}

// A T can bridge a vertical well. The two side corners support the arms,
// so the square below the stem need not be filled.
fn open_slot(board: &Board, heights: &[i32; 10], bridges: bool) -> Option<(Board, u8)> {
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

fn heights(board: &Board) -> [i32; 10] {
    board.0.map(|v| 64 - v.leading_zeros() as i32)
}

// A T double needs a one-cell notch with room for a roof on one side.
// Reward nearly complete rows only. A deep well is better left for an I.
fn shelf(h: &[i32; 10], board: &Board, peak: i32) -> i32 {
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
fn triple(board: &Board, rotations: moves::Rotations) -> Option<Board> {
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
fn buried_entry(board: &Board) -> i32 {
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
fn entry_cost(board: &Board) -> i32 {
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
enum Slots {
    Legacy(bool),
    Known(u8, moves::Rotations),
}

impl Slots {
    fn rotations(self) -> moves::Rotations {
        match self {
            Self::Legacy(_) => moves::Rotations::Quarter,
            Self::Known(_, rotations) => rotations,
        }
    }

    fn new(focus: Option<moves::Rotations>, has_t: bool, after: &State, queue: &[Piece]) -> Self {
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

fn evaluate(s: &State, has_t: bool, w: &Weights) -> i32 {
    terrain(s, Slots::Legacy(has_t), w)
}

// The relative columns omit the unknown bottom holes. Include a rise
// in the headroom needed for a donation. At low height a fresh packet
// may still be a useful well. Only charge its top-out cost near spawn.
fn edge_terrain(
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

fn terrain(s: &State, slots: Slots, w: &Weights) -> i32 {
    terrain_at(s, slots, w, 0)
}

fn terrain_at(s: &State, slots: Slots, w: &Weights, raised: i32) -> i32 {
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
    if !ATTACK
        && has_t
        && let Some(after) = triple(&board, slots.rotations())
    {
        board = after;
        h = heights(&board);
        value += 530;
        left -= 1;
    }
    if left > 0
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
    if has_t && build {
        let flat = shelf(&h, &board, peak);
        value += if bridges {
            flat.max(spin::setup(&h, &board))
        } else {
            flat
        };
    }
    if bridges && !has_t {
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
    let mut filled = u64::MAX;
    let mut prev = None;
    // Count horizontal transitions with solid walls relative to an empty field.
    let mut last = u64::MAX;
    for (x, &c) in board.0.iter().enumerate() {
        value -= 4 * (c ^ last).count_ones() as i32;
        last = c;
        let holes = h[x] - c.count_ones() as i32;
        if holes != 0 {
            let cover = (c >> c.trailing_ones()).count_ones() as i32;
            value -= w.holes * holes + w.cover * cover.min(8);
        }
        if x != well {
            filled &= c;
            if let Some(old) = prev {
                let diff: i32 = h[x] - old;
                value -= w.rough * diff.abs() + 7 * diff * diff;
            }
            prev = Some(h[x]);
        }
    }
    value += 4 * (last.count_ones() as i32 + u64::BITS as i32);
    let depth = (filled >> h[well]).trailing_ones().min(4) as i32;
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
        + (if ATTACK { 12 } else { 48 }) * s.chain.streak.min(6) as i32
        - w.height * peak
        - w.danger * (risk - 10).max(0)
        - 370 * (risk + raised - 15).max(0)
}

fn safety_margin(board: &Board, pending: u32) -> i32 {
    if ATTACK {
        return 0;
    }
    let peak = 64 - board.0.iter().copied().max().unwrap().leading_zeros() as i32;
    (14 - peak - pending.min(40) as i32).clamp(0, 6)
}

fn advance(s: State, piece: Piece, cells: &[(u8, u8); 4], spin: Spin, w: &Weights) -> (State, i32) {
    let (state, gain, _) = transition(s, piece, cells, spin, w);
    (state, gain)
}
fn transition(
    s: State,
    piece: Piece,
    cells: &[(u8, u8); 4],
    spin: Spin,
    w: &Weights,
) -> (State, i32, i32) {
    let (after, gain, sent, _) = transition_at(s, piece, cells, spin, w, 0, 0);
    (after, gain, sent)
}

fn transition_at(
    mut s: State,
    piece: Piece,
    cells: &[(u8, u8); 4],
    spin: Spin,
    w: &Weights,
    deferred: u32,
    risen: u8,
) -> (State, i32, i32, u64) {
    // Fade efficiency bonuses as the spawn area becomes crowded. A hard
    // height cutoff used to make spending a T suddenly cheap after a rise.
    let space = safety_margin(
        &s.board,
        s.pending
            .saturating_sub(deferred)
            .saturating_add(u32::from(risen)),
    );
    let streak = s.chain.streak;
    let had_b2b = s.chain.b2b;
    let rows = s.board.lock_rows(cells);
    let lines = rows.count_ones() as u8;
    let a = s
        .chain
        .score(lines, spin, risen == 0 && s.board == Board::default());
    let cancelled = (a.total() as u32).min(s.pending);
    s.pending -= cancelled;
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
    // Once garbage rises, later plies cannot cancel it. No hidden holes.
    if lines == 0 && s.pending > deferred {
        let risk = (s.pending - deferred).min(40) as i32;
        let center = *heights(&s.board)[3..7].iter().max().unwrap();
        reward -= risk * 50 + 400 * (center + risk - 17).max(0);
        s.pending = deferred;
    }
    (s, reward, i32::from(a.total()) - cancelled as i32, rows)
}

// On a synchronous lock, all previously queued packets are due. A clear
// blocks insertion. For <=20 lines the unknown holes are below spawn height.
// Beyond 20 the spawn row itself has at most one empty cell.
fn blocked_after_rise(state: &State, due: u32, next: Option<Piece>) -> bool {
    let rise = if state.chain.streak == 0 { due } else { 0 };
    blocked_at_height(state, rise, next)
}

fn blocked_at_height(state: &State, rise: u32, next: Option<Piece>) -> bool {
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
fn raised_surface(board: &Board, rise: u32) -> Option<Board> {
    if rise > 20 || board.0.iter().any(|v| v >> (40 - rise) != 0) {
        return None;
    }
    let floor = (1u64 << rise) - 1;
    Some(Board(board.0.map(|col| (col << rise) | floor)))
}

const TOP_OUT: i32 = -1_000_000;

impl Node {
    fn rank(&self) -> (Reverse<i32>, usize, usize) {
        (Reverse(self.score), self.inputs, self.first)
    }
    // The position cache omits unknown garbage holes. After an insertion,
    // an identical surface still has a different spawn height and PC status.
    fn beam_key(self, spin_focus: bool) -> (State, u8) {
        (self.state, if spin_focus { self.route.risen } else { 0 })
    }
}

// Partition small indices, not the full board records. Keep looking past
// duplicate states until the beam is full or there are no more candidates.
fn prune(candidates: &[Node], beam: &mut Vec<Node>, width: usize, spin_focus: bool) {
    let mut indices: Vec<_> = (0..candidates.len()).collect();
    let mut seen = HashSet::with_capacity(width);
    beam.clear();
    let key = |&i: &usize| (candidates[i].rank(), i);
    let mut rest = &mut indices[..];
    while !rest.is_empty() {
        let n = (width * 2).min(rest.len());
        if n < rest.len() {
            rest.select_nth_unstable_by_key(n, key);
        }
        let (top, tail) = rest.split_at_mut(n);
        top.sort_unstable_by_key(key);
        for &i in top.iter() {
            let c = candidates[i];
            if c.score == TOP_OUT {
                return;
            }
            if seen.insert(c.beam_key(spin_focus)) {
                beam.push(c);
                if beam.len() == width {
                    return;
                }
            }
        }
        rest = tail;
    }
}

// A reveal permits a new placement or a hold, never a change to the prefix.
fn replies(
    node: &Node,
    draw: Piece,
    next_t: bool,
    focus: Option<moves::Rotations>,
    w: &Weights,
    nodes: &mut usize,
    mut emit: impl FnMut(Node),
) {
    let s = node.state;
    if !moves::can_spawn(&s.board, draw) {
        return;
    }
    for swap in [false, true] {
        let mut after = s;
        let piece = if swap {
            let Some(p) = after.held.replace(draw) else {
                continue;
            };
            if p == draw {
                continue;
            }
            p
        } else {
            draw
        };
        after.cursor += 1;
        let held_t = after.held == Some(Piece::T);
        let slots = if let Some(rotations) = focus {
            Slots::Known(u8::from(held_t) + u8::from(next_t), rotations)
        } else {
            Slots::Legacy(held_t || next_t)
        };
        slots
            .rotations()
            .for_each_lock(&s.board, piece, |cells, spin| {
                *nodes += 1;
                let (state, gain) = advance(after, piece, &cells, spin, w);
                let reward = node.reward + gain * (100 - s.cursor as i32 * w.discount) / 100;
                let score = reward + terrain(&state, slots, w);
                emit(Node {
                    state,
                    reward,
                    score,
                    ..*node
                });
            });
    }
}

fn best_reply(
    node: &Node,
    draw: Piece,
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let mut best = TOP_OUT;
    replies(node, draw, false, focus, w, nodes, |n| {
        best = best.max(n.score)
    });
    best
}

fn expected_score(
    node: &Node,
    draws: &[Piece],
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let sum: i32 = draws
        .iter()
        .map(|&draw| best_reply(node, draw, w, nodes, focus))
        .sum();
    sum / draws.len() as i32
}

// The last two draws are correlated. After the first reveal the remaining
// piece is certain. Compare the two orders with equal probability.
fn forecast(
    node: &Node,
    draws: &[Piece],
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let &[a, b] = draws else {
        return expected_score(node, draws, w, nodes, focus);
    };
    let mut sum = 0;
    for (draw, last) in [(a, b), (b, a)] {
        let mut best = None::<Node>;
        let mut second = None::<Node>;
        replies(node, draw, last == Piece::T, focus, w, nodes, |n| {
            if !moves::can_spawn(&n.state.board, last) {
                return;
            }
            if best.is_none_or(|x| n.score > x.score) {
                second = best.replace(n);
            } else if second.is_none_or(|x| n.score > x.score) {
                second = Some(n);
            }
        });
        let score = best
            .into_iter()
            .chain(second)
            .map(|n| best_reply(&n, last, w, nodes, focus))
            .max()
            .unwrap_or(TOP_OUT);
        sum += score;
    }
    sum / 2
}

pub(crate) fn with_bag(
    bag: crate::supply::Bag,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
) -> Option<Decision> {
    search_bag(bag, board, queue, held, chain, pending, config, None)
}

#[allow(clippy::too_many_arguments)]
fn search_bag(
    bag: crate::supply::Bag,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    mut config: Config,
    planner: Option<&mut live::Planner>,
) -> Option<Decision> {
    let extended = planner.is_some();
    // Plain TBP and legacy duels use a transient graph in a worker pool.
    // Match their original forecast policy and preserve the caller's weights.
    let mut temporary;
    let planner = if !extended && thread_count() > 1 {
        temporary = live::Planner::new(live::Style::Fixed, config.weights);
        Some(&mut temporary)
    } else {
        planner
    };
    let mut known = [Piece::I; 7];
    let mut draws = [Piece::I; 7];
    let mut count = 0;
    let mut visible = queue;
    if !ATTACK && config.depth == 6 && queue.len() == 6 {
        if let Some(last) = bag.forced() {
            known[..6].copy_from_slice(queue);
            known[6] = last;
            visible = &known;
            config.depth += 1;
        } else if held.is_some() && (!extended || pending == 0) && safety_margin(board, pending) > 0
        {
            // Every path consumes exactly six visible pieces. An empty reserve
            // makes the first hidden piece path-dependent, so skip speculation.
            for p in bag.draws() {
                draws[count] = p;
                count += 1;
            }
            // No declared bag on some guest hosts. A uniform prior does
            // not expose a hidden piece or establish a bag boundary.
            if count == 0 && planner.as_ref().is_some_and(|p| p.partition.is_some()) {
                use Piece::*;
                draws = [I, O, T, J, L, S, Z];
                count = draws.len();
            }
            if !extended && count > 3 {
                count = 0;
            }
        }
    }
    search(
        board,
        visible,
        held,
        chain,
        pending,
        config,
        Extra {
            draws: &draws[..count],
            planner,
        },
    )
}

#[cfg(test)]
pub(crate) fn suggest(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
) -> Option<Decision> {
    search(board, queue, held, chain, pending, config, Extra::default())
}

fn choices(s: State, queue: &[Piece]) -> impl Iterator<Item = (bool, State, Piece, bool)> {
    let current = queue[s.cursor];
    let swapped = s.held.or_else(|| queue.get(s.cursor + 1).copied());
    [(false, Some(current)), (true, swapped)]
        .into_iter()
        .filter_map(move |(hold, piece)| {
            let piece = piece?;
            if hold && piece == current {
                return None;
            }
            let mut after = s;
            after.cursor += 1 + usize::from(hold && s.held.is_none());
            if hold {
                after.held = Some(current);
            }
            let has_t = after.held == Some(Piece::T) || queue[after.cursor..].contains(&Piece::T);
            Some((hold, after, piece, has_t))
        })
}

fn search(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
    mut extra: Extra,
) -> Option<Decision> {
    if !moves::can_spawn(board, *queue.first()?) {
        return None;
    }
    // Keep lock counts equal when an empty hold consumes one extra preview.
    let horizon = config.depth.min(
        queue
            .len()
            .saturating_sub(usize::from(held.is_none()))
            .max(1),
    );
    let initial = State {
        board: *board,
        held,
        chain,
        pending,
        cursor: 0,
    };
    let mut nodes = 0;
    if !ATTACK {
        let specialized = extra
            .planner
            .as_ref()
            .is_some_and(|p| matches!(p.style, live::Style::Tempo | live::Style::Pc));
        if specialized {
            if let Some(limits) = extra.planner.as_mut()?.pc_limits.take()
                && let Some(_left) = pc::first_target(board, horizon)
            {
                let mut solve =
                    || pc::bounded(board, queue, held, horizon, &mut nodes, Some(limits));
                // One-lock finishes cost less than scheduling two tasks.
                #[cfg(not(target_arch = "wasm32"))]
                if _left > 1 && thread_count() > 1 {
                    let (backup, pc) = rayon::join(
                        || beam_search(initial, queue, config, horizon, 0, &mut extra),
                        solve,
                    );
                    extra.planner.as_mut()?.pc_selected = pc.is_some();
                    let total = nodes + backup.as_ref().map_or(0, |d| d.nodes);
                    return pc.or(backup).map(|d| Decision { nodes: total, ..d });
                }
                if let Some(pc) = solve() {
                    extra.planner.as_mut()?.pc_selected = true;
                    return Some(pc);
                }
            }
        } else if extra.planner.as_ref().is_none_or(|p| !p.style.spin())
            && chain.streak < 4
            && pending == 0
            && let Some(pc) = pc::find(board, queue, held, horizon, &mut nodes)
        {
            return Some(pc);
        }
    }
    beam_search(initial, queue, config, horizon, nodes, &mut extra)
}

// Eight unique final boards may all descend from the same first move.
// Keep the best surviving leaf per missing non-single root and charge
// only for forecasting those alternatives, without a second beam search.
fn missing_roots(next: &[Node], beam: &[Node], actions: usize) -> Vec<Node> {
    let mut best = vec![None::<Node>; actions];
    for &n in next {
        if n.score != TOP_OUT
            && !n.route.dry_root
            && best[n.first].is_none_or(|old| n.rank() < old.rank())
        {
            best[n.first] = Some(n);
        }
    }
    for n in beam {
        best[n.first] = None;
    }
    let mut roots: Vec<_> = best.into_iter().flatten().collect();
    roots.sort_unstable_by_key(Node::rank);
    roots.truncate(3);
    roots
}

fn beam_search(
    initial: State,
    queue: &[Piece],
    config: Config,
    horizon: usize,
    mut nodes: usize,
    extra: &mut Extra,
) -> Option<Decision> {
    let draws = extra.draws;
    let pending = initial.pending;
    let tempo = extra
        .planner
        .as_ref()
        .is_some_and(|p| p.style == live::Style::Tempo);
    let coach = extra
        .planner
        .as_ref()
        .is_some_and(|p| p.style == live::Style::Coach);
    let explain = extra.planner.as_ref().is_some_and(|p| p.trace.is_some());
    let protect = !ATTACK
        && extra
            .planner
            .as_ref()
            .is_some_and(|p| p.style == live::Style::Chain);
    let bank = extra.planner.as_ref().is_some_and(|p| p.bank);
    let style = extra.planner.as_ref().map(|p| p.style);
    let focus = style
        .filter(|s| !ATTACK && s.spin())
        .map(live::Style::rotations);
    let spin_focus = focus.is_some();
    let avoid_dry_root = extra.planner.as_ref().is_some_and(|p| p.avoid_dry_root);
    let packet = extra.planner.as_ref().map(|p| p.packet).unwrap_or_default();
    let discount = config.weights.discount + if spin_focus { 3 } else { 0 };
    let app = extra.planner.as_ref().is_some_and(|p| {
        p.style.efficiency()
            && tactics::app_window(&initial.board, pending, initial.chain.streak, p.last_threat)
    });
    let dynamic = coach || extra.planner.as_ref().is_some_and(|p| p.style.dynamic());
    let threat = extra.planner.as_ref().map_or([0; 3], |p| p.last_threat);
    let response = extra
        .planner
        .as_ref()
        .map(|p| p.response)
        .unwrap_or_default();
    let schedule = extra
        .planner
        .as_ref()
        .map(|p| p.schedule)
        .unwrap_or_default();
    let mut witness = Vec::new();
    if dynamic
        && !ATTACK
        && let Some(planner) = extra.planner.as_mut()
    {
        if let Some(limits) = planner.pc_limits.take() {
            pc::with_route(
                &initial.board,
                queue,
                initial.held,
                horizon,
                &mut nodes,
                Some(limits),
                &mut witness,
            );
            if spin_focus {
                planner.pc_witness.clone_from(&witness);
            }
        } else if spin_focus {
            // The next pass widens this same root. Keep its proven prefix
            // without running the bounded solver again.
            witness.clone_from(&planner.pc_witness);
        }
    }
    let proposal = extra
        .planner
        .as_ref()
        .map(|p| p.proposal.clone())
        .unwrap_or_default();
    let mut beam = vec![Node {
        route: if dynamic {
            tactics::Route::start(&initial.board, style == Some(live::Style::Spin180Dig))
        } else {
            Default::default()
        },
        state: initial,
        first: 0,
        reward: 0,
        inputs: 0,
        score: 0,
    }];
    let mut actions = Vec::new();
    let partition = extra.planner.as_ref().and_then(|p| p.partition);
    let mut root_index = 0;
    let mut decision = None;
    let mut next = Vec::with_capacity(config.width * 60);
    for ply in 0..horizon {
        let window = schedule.window(ply);
        next.clear();
        let mut best = None;
        let mut best_route = tactics::Route::default();
        let deferred = extra.planner.as_mut().map_or(0, |p| {
            p.graph.deferred = p.deferred[ply];
            p.graph.deferred
        });
        let pressure = extra.planner.as_ref().map_or(0, |p| p.pressure);
        let neural = if ply + 1 == horizon {
            extra.planner.as_ref().map_or(0, |p| p.neural())
        } else {
            0
        };
        #[cfg(not(target_arch = "wasm32"))]
        if ply > 0
            && let Some(p) = extra.planner.as_mut()
            && p.threads > 1
            && (p.expired()
                || !p
                    .graph
                    .prepare(&beam, queue, &config.weights, neural, p.deadline, focus))
        {
            return decision;
        }
        for parent in &beam {
            if ply > 0 && extra.planner.as_ref().is_some_and(|p| p.expired()) {
                return decision;
            }
            let s = parent.state;
            for (hold, after, piece, has_t) in choices(s, queue) {
                // The previous lock checked the current spawn. Swapping can
                // put a wider piece into a blocked column after that rise.
                if spin_focus
                    && hold
                    && parent.route.risen > 0
                    && blocked_at_height(&s, u32::from(parent.route.risen), Some(piece))
                {
                    continue;
                }
                let slots = Slots::new(focus, has_t, &after, queue);
                let mut visit = |state: State,
                                 gain: i32,
                                 terrain: i32,
                                 sent: i32,
                                 rows: u64,
                                 spin: Spin,
                                 first,
                                 inputs| {
                    nodes += 1;

                    let (state, gain, sent) = if protect {
                        parent
                            .route
                            .correct_clear(&s, state, gain, sent, rows, spin)
                    } else {
                        (state, gain, sent)
                    };
                    // Prefer a realized attack to a similar one far in the preview.
                    let gain = if tempo {
                        gain + tempo::credit(&s, &state, sent, deferred, pressure)
                    } else {
                        gain
                    };
                    let mut route = parent.route;
                    let (extra_gain, position) = if dynamic {
                        route.step(
                            &s,
                            &state,
                            tactics::Edge {
                                weights: &config.weights,
                                ply,
                                rows,
                                piece,
                                sent,
                                queue,
                                deferred,
                                pressure,
                                threat,
                                window,
                                response,
                                spin,
                                protect,
                                spin_focus,
                                style,
                                packet,
                                target: witness.get(ply),
                                hint: proposal.get(ply),
                            },
                        )
                    } else {
                        (0, 0)
                    };
                    let gain = if app {
                        gain + tactics::efficiency(&s, &state, piece, rows, sent)
                    } else {
                        gain
                    };
                    let gain = if bank
                        && !(protect && route.protected())
                        && !(spin_focus && route.has_pc())
                    {
                        gain - tactics::cancel_cost(&s, &state, rows)
                            * if spin_focus { 3 } else { 2 }
                            / 2
                    } else {
                        gain
                    };
                    // Restricted passes prefer a surviving alternative
                    // over a dry single, retaining it if every other move dies.
                    let gain = if avoid_dry_root
                        && ply == 0
                        && rows.count_ones() == 1
                        && spin == Spin::None
                        && sent == 0
                        && state.pending == s.pending
                    {
                        gain - 100_000
                    } else {
                        gain
                    };
                    let reward =
                        parent.reward + (gain + extra_gain) * (100 - ply as i32 * discount) / 100;
                    let next_piece = queue.get(state.cursor).copied();
                    let dead = if spin_focus {
                        blocked_at_height(&state, u32::from(route.risen), next_piece)
                    } else {
                        blocked_after_rise(&state, s.pending.saturating_sub(deferred), next_piece)
                    };
                    let reward = reward
                        + pressure
                            * sent.min(6)
                            * (if s.chain.streak > 0 { 2 } else { 1 })
                            * (6 - ply.min(6) as i32)
                            / 6;
                    let score = if dead {
                        TOP_OUT
                    } else {
                        reward
                            + terrain
                            + position
                            + if ply == 0 && neural == 2 {
                                nnue::Acc::new(state).eval()
                            } else if ply == 0 && neural == 1 {
                                value::value(&state)
                            } else {
                                0
                            }
                    };
                    let child = Node {
                        route,
                        state,
                        first,
                        reward,
                        score,
                        inputs,
                    };
                    let rank = child.rank();
                    if best.is_none_or(|b| rank < b) {
                        best = Some(rank);
                        best_route = route;
                    }
                    if coach || explain || ply + 1 < horizon || !draws.is_empty() {
                        next.push(child);
                    }
                };
                if ply == 0 {
                    for mv in slots.rotations().generate(&s.board, piece) {
                        let index = root_index;
                        root_index += 1;
                        if partition.is_some_and(|(lane, count)| index % count != lane) {
                            continue;
                        }
                        actions.push(format!("{}{}", if hold { 'S' } else { 'P' }, mv.path));
                        let (state, gain, sent, rows) = transition_at(
                            after,
                            piece,
                            &mv.cells,
                            mv.spin,
                            &config.weights,
                            deferred,
                            0,
                        );
                        visit(
                            state,
                            gain,
                            edge_terrain(&s, &state, slots, 0, rows, &config.weights),
                            sent,
                            rows,
                            mv.spin,
                            actions.len() - 1,
                            mv.path.len() + usize::from(hold),
                        );
                    }
                } else {
                    if let Some(planner) = extra.planner.as_mut() {
                        planner.graph.expand(
                            after,
                            piece,
                            graph::Surface::new(slots, parent.route.risen),
                            &config.weights,
                            neural,
                            |state, gain, terrain, sent, rows, spin| {
                                visit(
                                    state,
                                    gain,
                                    terrain,
                                    sent,
                                    rows,
                                    spin,
                                    parent.first,
                                    parent.inputs,
                                )
                            },
                        );
                        continue;
                    }
                    cache::expand(
                        after,
                        piece,
                        has_t,
                        &config.weights,
                        |state, gain, terrain| {
                            visit(
                                state,
                                gain,
                                terrain,
                                0,
                                0,
                                Spin::None,
                                parent.first,
                                parent.inputs,
                            )
                        },
                    );
                }
            }
        }
        if ply == 0
            && pending > 0
            && let Some(p) = extra.planner.as_mut()
            && p.style == live::Style::Rescue
        {
            p.roots.clear();
            p.roots.extend(
                next.iter()
                    .filter(|n| n.score != TOP_OUT)
                    .map(|n| (*n, actions[n.first].clone())),
            );
        }
        let Some((Reverse(score), _, first)) = best else {
            break;
        };
        // A forced loss on a deeper ply must not override a surviving prefix.
        if score == TOP_OUT && decision.is_some() {
            break;
        }
        let mut comparison = (score * 2, 0);
        let mut check = None;
        let first = if ply + 1 == horizon && !draws.is_empty() && score != TOP_OUT {
            let finalists = if partition.is_some() { 32 } else { 8 };
            prune(&next, &mut beam, config.width.min(finalists), spin_focus);
            // A missing reply invalidates the whole forecast, not just one move.
            let evaluate_reply = |node: &Node| {
                if extra.planner.as_ref().is_some_and(|p| p.expired()) {
                    return None;
                }
                let mut count = 0;
                let expected = forecast(node, draws, &config.weights, &mut count, focus);
                Some((
                    (
                        Reverse(node.score + expected),
                        node.rank(),
                        node.first,
                        node.route,
                    ),
                    count,
                ))
            };
            let sequential = || beam.iter().map(evaluate_reply).collect::<Option<Vec<_>>>();
            #[cfg(not(target_arch = "wasm32"))]
            let ranked = if beam.len() >= 3 && extra.planner.as_ref().is_some_and(|p| p.threads > 1)
            {
                use rayon::prelude::*;
                beam.par_iter()
                    .map(evaluate_reply)
                    .collect::<Option<Vec<_>>>()
            } else {
                sequential()
            };
            #[cfg(target_arch = "wasm32")]
            let ranked = sequential();
            let mut selected = ranked
                .as_ref()
                .and_then(|rows| {
                    rows.iter()
                        .copied()
                        .map(|(k, n)| {
                            nodes += n;
                            k
                        })
                        .min_by_key(|k| (k.0, k.1, k.2))
                })
                .map_or(first, |(Reverse(value), _, index, route)| {
                    comparison = (value, if draws.len() == 2 { 2 } else { 1 });
                    best_route = route;
                    index
                });
            if matches!(style, Some(live::Style::SpinCheck | live::Style::SpinTie))
                && !avoid_dry_root
                && partition.is_none()
                && pending == 0
                && initial.board.0.iter().all(|c| *c < 1 << 12)
                && comparison.1 > 0
                && best_route.recheck()
                && !extra.planner.as_ref().unwrap().expired()
            {
                let roots = missing_roots(&next, &beam, actions.len());
                let mut evaluated = Vec::new();
                for n in &roots {
                    let Some((key, count)) = evaluate_reply(n) else {
                        break;
                    };
                    nodes += count;
                    evaluated.push(key);
                }
                let complete = evaluated.len() == roots.len();
                let tie = style == Some(live::Style::SpinTie);
                let p = extra.planner.as_mut().unwrap();
                p.rescored += usize::from(!evaluated.is_empty());
                if tie {
                    // Include existing finalists. Changing the tie preference
                    // must not reward an alternative merely for missing the cut.
                    evaluated.extend(ranked.iter().flatten().map(|(key, _)| *key));
                    evaluated.retain(|key| key.3.keeps_pressure(best_route));
                }
                if complete
                    && !p.expired()
                    && let Some((Reverse(value), _, index, route)) =
                        evaluated.into_iter().min_by_key(|k| (k.0, k.1, k.2))
                {
                    let replace = value >= comparison.0 + if tie { -100 } else { 250 };
                    if explain {
                        check = Some(serde_json::json!({"original":actions[selected],
                            "comparison":comparison,"alternate":actions[index],
                            "alternative_score":[value,comparison.1],"chosen":replace,
                            "additional_roots":roots.len()}));
                    }
                    if replace {
                        p.switched += 1;
                        comparison.0 = value;
                        best_route = route;
                        selected = index;
                    }
                }
            }
            selected
        } else {
            first
        };
        if dynamic && let Some(p) = extra.planner.as_mut() {
            p.route = best_route;
            if partition.is_some()
                || matches!(p.style, live::Style::SpinCheck | live::Style::SpinTie)
            {
                p.comparison = Some(comparison);
            }
            if coach || explain {
                p.roots.clear();
                let mut top = vec![None::<Node>; actions.len()];
                for n in &next {
                    if n.score != TOP_OUT && top[n.first].is_none_or(|old| n.rank() < old.rank()) {
                        top[n.first] = Some(*n);
                    }
                }
                p.roots.extend(
                    top.into_iter()
                        .flatten()
                        .map(|n| (n, actions[n.first].clone())),
                );
                p.roots.sort_by_key(|(n, _)| n.rank());
                if let Some(trace) = p.trace.as_mut() {
                    let leaders = p
                        .roots
                        .iter()
                        .take(4)
                        .map(|(n, a)| {
                            serde_json::json!({
                                "move": a, "score":n.score, "reward":n.reward,
                                "position":n.score - n.reward, "route":n.route.report()
                            })
                        })
                        .collect::<Vec<_>>();
                    // Diagnostics only. Report the best surviving immediate,
                    // delayed and double-T branches on the very same beam.
                    let mut plans = serde_json::Map::new();
                    // The first T on the route must do the double. A later
                    // T cannot justify spending this one on another single.
                    let first_t_double = next
                        .iter()
                        .filter(|n| {
                            n.score != TOP_OUT && n.route.risen == 0 && n.route.first_t_double()
                        })
                        .min_by_key(|n| n.rank())
                        .map(|n| {
                            serde_json::json!({"action":actions[n.first],
                            "score":n.score,"reward":n.reward,"route":n.route.report()})
                        });
                    for (key, delayed, two) in [
                        ("now", false, false),
                        ("wait", true, false),
                        ("now_two", false, true),
                        ("wait_two", true, true),
                    ] {
                        if let Some(n) = next
                            .iter()
                            .filter(|n| {
                                let [a, b] = n.route.doubles;
                                n.score != TOP_OUT
                                    && a != 0
                                    && (a > 1) == delayed
                                    && (!two || b != 0)
                                    && n.route.risen == 0
                            })
                            .min_by_key(|n| n.rank())
                        {
                            plans.insert(
                                key.into(),
                                serde_json::json!({"action":actions[n.first],
                                "score":n.score,"reward":n.reward,"route":n.route.report()}),
                            );
                        }
                    }
                    trace.push(serde_json::json!({
                        "ply":ply+1,"paths":next.len(),"topouts":next.iter().filter(|n| n.score == TOP_OUT).count(),
                        "roots":p.roots.len(), "best":actions[first], "leaders":leaders,
                        "comparison":comparison,"chosen_route":best_route.report(),
                        "first_t_double":first_t_double,
                        "doubles":plans
                    }));
                    if let Some(info) = check {
                        trace.last_mut().unwrap()["single_check"] = info;
                    }
                }
            }
        }
        decision = Some(Decision {
            action: actions[first].clone(),
            nodes,
            depth: ply + 1,
        });
        if score == TOP_OUT || ply + 1 == horizon {
            break;
        }
        prune(&next, &mut beam, config.width, spin_focus);
        if dynamic {
            tactics::reserve(&next, &mut beam, &config.weights, spin_focus);
        }
    }
    decision
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Piece::*, Spin};

    #[test]
    fn shelf_requires_an_accessible_notch_and_low_stack() {
        let mut b = Board([3, 3, 3, 1, 0, 1, 3, 3, 3, 3]);
        let score = |b: &Board| {
            let h = heights(b);
            shelf(&h, b, *h.iter().max().unwrap())
        };
        assert_eq!(score(&b), 100);
        b.0[0] = 1;
        assert_eq!(score(&b), 76);
        b.0.reverse();
        assert_eq!(score(&b), 76);
        b.0[0] = 2047;
        assert_eq!(score(&b), 0);
        let well = Board([15, 15, 15, 15, 0, 15, 15, 15, 15, 15]);
        assert_eq!(score(&well), 0);
    }

    #[test]
    fn consecutive_quads_get_timing_credit_without_changing_attack() {
        let b = Board([31, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        let run = |streak| {
            advance(
                State {
                    board: b,
                    held: None,
                    cursor: 1,
                    chain: Chain { streak, b2b: false },
                    pending: 5,
                },
                I,
                &[(9, 0), (9, 1), (9, 2), (9, 3)],
                Spin::None,
                &Weights::default(),
            )
        };
        let (single, a) = run(0);
        let (chained, b) = run(1);
        assert_eq!(single.pending, 1);
        assert_eq!(chained.pending, 1);
        assert_eq!(single.board, chained.board);
        assert_eq!(b - a, if ATTACK { 92 } else { 0 });
    }

    #[test]
    fn projected_double_matches_a_real_spin_from_either_side() {
        let mut board = Board([3, 3, 3, 5, 0, 1, 3, 3, 3, 3]);
        for _ in 0..2 {
            let (predicted, lines) = cavity(&board, &heights(&board)).unwrap();
            assert_eq!(lines, 2);
            let legal = moves::generate(&board, T).into_iter().any(|mv| {
                let mut copy = board;
                mv.spin == Spin::Full && copy.judge(&mv) == Ok(2) && copy == predicted
            });
            assert!(legal);
            board.0.reverse();
        }
        board.0[4] = 1 << 4; // Block the entry above the slot.
        assert!(cavity(&board, &heights(&board)).is_none());
    }

    #[test]
    fn a_rise_can_block_the_reserve_but_leave_the_current_spawn_open() {
        let s = State {
            board: Board([1, 1, 3, 65535, 0, 0, 0, 0, 0, 0]),
            held: Some(I),
            chain: Chain::default(),
            pending: 0,
            cursor: 1,
        };
        assert!(moves::can_spawn(&s.board, I));
        let mut real = Board(s.board.0.map(|column| column << 5));
        for col in &mut real.0[..9] {
            *col |= 31;
        }
        for p in [O, I] {
            assert_eq!(
                blocked_at_height(&s, 5, Some(p)),
                !moves::can_spawn(&real, p)
            );
        }
        assert!(!blocked_at_height(&s, 5, Some(O)));
        assert!(blocked_at_height(&s, 5, Some(I)));
    }

    #[test]
    fn prune_skips_duplicate_paths_and_top_outs() {
        let candidate = Node {
            route: Default::default(),
            state: State {
                board: Board::default(),
                held: None,
                cursor: 1,
                chain: Chain::default(),
                pending: 0,
            },
            first: 0,
            reward: 0,
            score: 20,
            inputs: 3,
        };
        let mut candidates = vec![candidate; 10];
        candidates[8].score = 10;
        candidates[8].state.held = Some(I);
        candidates[9].score = TOP_OUT;
        candidates[9].state.held = Some(T);
        candidates[3].first = 1;
        candidates[3].inputs = 1;
        let mut kept = vec![];
        candidates[4].route.risen = 4;
        prune(&candidates, &mut kept, 3, true);
        assert_eq!(kept.len(), 3);
        assert_eq!((kept[0].route.risen, kept[1].route.risen), (0, 4));
        prune(&candidates, &mut kept, 3, false);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].first, 1);
        assert_eq!(kept[1].state.held, Some(I));
    }

    #[test]
    fn full_preview_depth_respects_hold_consumption() {
        let q = [I, O, T, S, Z, J];
        let run = |held| {
            suggest(
                &Board::default(),
                &q,
                held,
                Chain::default(),
                0,
                Config {
                    width: 6,
                    depth: 6,
                    ..Config::default()
                },
            )
            .unwrap()
            .depth
        };
        assert_eq!(run(None), 5);
        assert_eq!(run(Some(L)), 6);
    }

    #[test]
    fn setup_then_hold_t_double() {
        // Regression from a local duel. With T in reserve, Z makes the ledge.
        let mut b = Board([7, 7, 7, 7, 5, 0, 1, 1, 3, 3]);
        let plan = suggest(
            &b,
            &[Z, I, Z, O, J, T],
            Some(T),
            Chain::default(),
            0,
            Config::default(),
        )
        .unwrap();
        assert_eq!(plan.depth, Config::default().depth);
        assert!(plan.nodes > 100 && plan.action.starts_with('P'));
        let ledge = moves::replay(&b, Z, &plan.action[1..]).unwrap();
        assert_eq!(b.judge(&ledge), Ok(0));
        let reply = suggest(
            &b,
            &[I, Z, O, J, T, L],
            Some(T),
            Chain::default(),
            4,
            Config::default(),
        )
        .unwrap();
        assert!(reply.action.starts_with('S'));
        let mv = moves::replay(&b, T, &reply.action[1..]).unwrap();
        assert_eq!(mv.spin, Spin::Full);
        assert_eq!(b.judge(&mv), Ok(2));
    }

    #[test]
    fn no_hidden_queue_and_empty_hold() {
        let mut b = Board([15; 10]);
        b.0[9] = 0;
        let run = |q: &[Piece]| suggest(&b, q, None, Chain::default(), 0, Config::default());
        assert!(run(&[]).is_none());
        assert_eq!(run(&[O]).unwrap().depth, 1);
        let choice = run(&[O, I]).unwrap();
        assert_eq!(choice.depth, 1);
        assert!(choice.action.starts_with('S'));
        assert_eq!(choice.action, run(&[O, I]).unwrap().action);
        let lock = moves::replay(&b, I, &choice.action[1..]).unwrap();
        assert_eq!(b.judge(&lock), Ok(4));
    }
}

#[cfg(test)]
mod triples {
    use super::*;
    #[test]
    fn kick_triple() {
        let mut b = Board([7, 7, 7, 7, 16, 5, 7, 7, 7, 7]);
        for _ in 0..2 {
            let projected = triple(&b, moves::Rotations::Quarter).unwrap();
            assert!(moves::generate(&b, Piece::T).into_iter().any(|mv| {
                let mut test = b;
                mv.spin == Spin::Full && test.judge(&mv) == Ok(3) && test == projected
            }));
            b.0.reverse();
        }
    }
}

#[cfg(all(test, not(feature = "attack")))]
mod tactic_tests {
    use super::*;
    use crate::{Piece::*, supply::Bag};
    #[test]
    fn known_last_piece_adds_one_ply_only_at_default_depth() {
        let mut b = Board::default();
        b.0[0] = 31;
        let depth = |bag, held, depth| {
            with_bag(
                bag,
                &b,
                &[S, Z, I, O, J, L],
                held,
                Chain::default(),
                0,
                Config {
                    depth,
                    width: 3,
                    ..Config::default()
                },
            )
            .unwrap()
            .depth
        };
        assert_eq!(depth(Bag::default(), Some(O), 6), 6);
        assert_eq!(depth(Bag::remaining(&[T, I]), Some(O), 6), 6);
        assert_eq!(depth(Bag::remaining(&[T]), Some(O), 6), 7);
        assert_eq!(depth(Bag::remaining(&[T]), None, 6), 6);
        assert_eq!(depth(Bag::remaining(&[T]), Some(O), 4), 4);
    }

    #[test]
    fn buried_entry_distinguishes_open_covered_and_split_rows() {
        let mut b = Board([7; 10]);
        b.0[5] = 0;
        assert_eq!(buried_entry(&b), 0);
        b.0[5] = 0b10100;
        assert_eq!(buried_entry(&b), 2);
        b.0[2] = 0;
        assert_eq!(buried_entry(&b), 0);
    }

    #[test]
    fn late_combo_single_beats_setup_credit() {
        let mut board = Board([1; 10]);
        board.0[9] = 0;
        let single = |streak| {
            advance(
                State {
                    board,
                    held: None,
                    cursor: 1,
                    chain: Chain { streak, b2b: false },
                    pending: 0,
                },
                I,
                &[(9, 0), (9, 1), (9, 2), (9, 3)],
                Spin::None,
                &Weights::default(),
            )
            .1
        };
        assert!(single(0) < 0);
        assert!(single(9) > 500);
        assert!(single(12) > single(9));
    }
}

#[cfg(all(test, not(feature = "attack")))]
mod planning {
    use super::*;
    use crate::{Piece::*, supply::Bag};

    #[test]
    fn switch_counts_only_extra_cover() {
        let mut b = Board([15; 10]);
        b.0[0] = 12; // bottom two gaps
        b.0[9] = 3; // upper two gaps
        assert_eq!(entry_cost(&b), 0);
        b.0[0] |= 16;
        let lower = entry_cost(&b);
        assert!(lower > 0);
        b.0[0] = 12;
        b.0[9] |= 16;
        assert!(entry_cost(&b) > lower);
        b.0.reverse();
        assert!(entry_cost(&b) > lower);
    }

    #[test]
    fn reveal_averages_replies_without_committing_to_a_draw() {
        let n = Node {
            route: Default::default(),
            state: State {
                board: Board::default(),
                held: Some(O),
                cursor: 6,
                chain: Chain::default(),
                pending: 0,
            },
            first: 0,
            reward: 10,
            score: 0,
            inputs: 0,
        };
        let mut nodes = 0;
        let mut run =
            |draws: &[Piece]| expected_score(&n, draws, &Weights::default(), &mut nodes, None);
        let a = run(&[I]);
        let b = run(&[T]);
        assert_eq!(run(&[I, T]), (a + b) / 2);
        assert_eq!(run(&[T, I]), (a + b) / 2);
        assert!(nodes > 0);
        let mut deep = 0;
        let ab = forecast(&n, &[I, T], &Weights::default(), &mut deep, None);
        let mut reverse = 0;
        assert_eq!(
            ab,
            forecast(&n, &[T, I], &Weights::default(), &mut reverse, None)
        );
        assert_eq!(deep, reverse);
        let mut shallow = 0;
        expected_score(&n, &[I, T], &Weights::default(), &mut shallow, None);
        assert!(deep > shallow);
    }

    #[test]
    fn rerank_only_when_queue_reaches_bag_boundary() {
        let mut b = Board::default();
        b.0[0] = 31;
        let run = |pieces: &[Piece], held| {
            with_bag(
                Bag::remaining(pieces),
                &b,
                &[I, Z, O, J, S, L],
                held,
                Chain::default(),
                0,
                Config {
                    width: 4,
                    ..Config::default()
                },
            )
            .unwrap()
        };
        let known = run(&[I, T], Some(O));
        assert_eq!(known.depth, 6);
        assert!(known.nodes > run(&[], Some(O)).nodes);
        assert_eq!(known.action, run(&[T, I], Some(O)).action);
        assert!(run(&[I, T, J], Some(O)).nodes > run(&[], Some(O)).nodes);
        assert_eq!(run(&[I, T, J, S], Some(O)).nodes, run(&[], Some(O)).nodes);
        assert_eq!(run(&[I, T], None).nodes, run(&[], None).nodes);
    }
}
