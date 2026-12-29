//! Beam search with a timed route at EVERY depth. Only a finished layer can
//! replace the current answer. No RNG, supply, replay or opponent access here.
use super::{Action, Block, Event, Mode, Motion, Phase, Position, motion::Routes};
use crate::Board;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Policy {
    Safe,
    #[default]
    Target,
}

/// Pick the scoring scale once per observation. A hypothetical child cannot
/// earn a better score by avoiding 1300 or by freezing one more mino.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    Safe,
    Shirase,
    TiMaster,
    AeMedals,
    AeFlat,
    AeChannel,
    Shiranui,
    ShiranuiDig,
}

impl Goal {
    fn select(s: &Position, policy: Policy) -> Self {
        if policy == Policy::Safe {
            return Self::Safe;
        }
        match s.mode {
            Mode::Shirase => Self::Shirase,
            Mode::TiMaster => Self::TiMaster,
            // Fewer kicks make a buried gap harder to reopen in TGM Type.
            // Reserve space for the visible meter before the centre is blocked.
            Mode::Shiranui if s.style == super::Style::Ars && pressure(s) >= 10 => {
                Self::ShiranuiDig
            }
            Mode::Shiranui => Self::Shiranui,
            // Begin flattening before the freeze clock starts. The goal
            // changes on the next observation, never inside a beam.
            Mode::AeMaster if s.phase == Phase::Playing && s.level < 1280 => Self::AeMedals,
            Mode::AeMaster if ice_count(s) >= SHELF => Self::AeChannel,
            Mode::AeMaster => Self::AeFlat,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub width: usize,
    pub depth: usize,
    /// Treat the configured width/depth as ceilings, reserving them for risk.
    pub adaptive: bool,
    /// Limits are checked after the mandatory one-ply fallback. Zero disables a limit.
    pub nodes: usize,
    pub budget_us: u64,
    pub policy: Policy,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            width: 8,
            depth: 3,
            adaptive: false,
            nodes: 0,
            budget_us: 0,
            policy: Policy::Target,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Suggestion {
    pub action: Action,
    pub event: Event,
    pub depth: usize,
    pub nodes: usize,
    pub truncated: bool,
}

#[derive(Clone)]
struct Node {
    state: Position,
    offset: usize,
    root: usize,
    gain: i32,
    score: i32,
}

impl Config {
    pub fn adaptive() -> Self {
        Self {
            width: 12,
            depth: 5,
            adaptive: true,
            ..Self::default()
        }
    }

    fn for_position(mut self, s: &Position) -> Self {
        if !self.adaptive {
            return self;
        }
        let threatened = s.phase == Phase::Big
            || danger(s)
            || s.master_ice()
                && (s.ae.ice != Board::default()
                    || s.ae
                        .pending
                        .iter()
                        .any(|b| b.at.saturating_sub(s.frames) < 56));
        if !threatened {
            self.width = self.width.min(8);
            self.depth = self.depth.min(3);
        }
        self
    }

    pub fn validate(&self) -> Result<(), String> {
        if !(1..=128).contains(&self.width) || !(1..=7).contains(&self.depth) {
            return Err("width must be 1..128 and depth 1..7".into());
        }
        Ok(())
    }
}

pub fn suggest(
    state: &Position,
    visible: &[Block],
    cfg: Config,
) -> Result<Option<Suggestion>, String> {
    search(state, visible, cfg, None)
}

pub(super) fn search(
    state: &Position,
    visible: &[Block],
    cfg: Config,
    continuation: Option<(&Action, super::motion::Continuing)>,
) -> Result<Option<Suggestion>, String> {
    cfg.validate()?;
    state.check_visible(visible)?;
    if state.phase.terminal() || state.expires_before_spawn() {
        return Ok(None);
    }
    let start = Instant::now();
    let cfg = cfg.for_position(state);
    let goal = Goal::select(state, cfg.policy);
    let expired = |n| {
        cfg.nodes > 0 && n >= cfg.nodes
            || cfg.budget_us > 0 && start.elapsed().as_micros() >= cfg.budget_us as u128
    };
    let mut routes = Routes::default();
    let mut actions = Vec::with_capacity(64);
    let mut beam = vec![Node {
        state: state.clone(),
        offset: 0,
        root: 0,
        gain: 0,
        score: 0,
    }];
    let mut next = Vec::new();
    // Empty hold may spend one more visible piece. Compare equal lock horizons.
    let horizon = cfg
        .depth
        .min((visible.len() - usize::from(!state.no_hold && state.hold.is_none())).max(1));
    let mut best = None;
    let mut nodes = 0;
    let mut truncated = false;
    'layer: for depth in 1..=horizon {
        next.clear();
        for node in &beam {
            let s = &node.state;
            if s.expires_before_spawn() {
                let mut end = node.clone();
                end.state.expire();
                end.score = end.gain + evaluate(&end.state, goal);
                next.push(end);
                continue;
            }
            if s.phase.terminal() {
                next.push(node.clone());
                continue;
            }
            let queue = &visible[node.offset..];
            let resumed = continuation.filter(|_| depth == 1);
            for hold in [false, true] {
                if resumed.is_some_and(|(prefix, _)| prefix.hold != hold) {
                    continue;
                }
                if depth > 1 && expired(nodes) {
                    truncated = true;
                    break 'layer;
                }
                let Some(choice) = s.choose(queue, hold) else {
                    continue;
                };
                if resumed.is_none() && hold && s.hold == Some(queue[0]) {
                    continue;
                }
                let motion = Motion::new(&s.board, choice.block, s.physics());
                motion.enumerate_from(&mut routes, resumed.map(|(_, from)| from));
                for (i, mut lock) in routes.iter().enumerate() {
                    if depth > 1 && cfg.nodes > 0 && nodes >= cfg.nodes {
                        truncated = true;
                        break 'layer;
                    }
                    nodes += 1;
                    if let Some((prefix, _)) = resumed {
                        lock.active += prefix.path.inputs.len() as u16;
                    }
                    let (after, ev) = s.settle(choice, lock);
                    let root = if depth == 1 {
                        let mut path = routes.path(i);
                        if let Some((prefix, _)) = resumed {
                            path.inputs.splice(0..0, prefix.path.inputs.iter().copied());
                        }
                        actions.push((
                            Action {
                                hold,
                                pre_hold_irs: None,
                                path,
                            },
                            ev,
                        ));
                        actions.len() - 1
                    } else {
                        node.root
                    };
                    let gain = node.gain + reward(s, &after, &ev, goal);
                    let score = gain + evaluate(&after, goal);
                    next.push(Node {
                        state: after,
                        root,
                        offset: node.offset + choice.consumed as usize,
                        gain,
                        score,
                    });
                }
            }
        }
        if next.is_empty() {
            break;
        }
        // A final batch of candidates can itself run past the clock. It must
        // not supplant an earlier in-budget layer. A one-ply answer is mandatory.
        if depth > 1 && cfg.budget_us > 0 && start.elapsed().as_micros() >= cfg.budget_us as u128 {
            truncated = true;
            break;
        }
        // The last layer needs a single winner. min_by_key keeps the first tie,
        // matching the stable order used when building a beam.
        if depth == horizon {
            let winner = next
                .iter()
                .min_by_key(|n| std::cmp::Reverse(n.score))
                .unwrap();
            best = Some((winner.root, depth));
            break;
        }
        next.sort_by_key(|n| std::cmp::Reverse(n.score));
        // Symmetric rotations or a redundant swap must not consume all the beam.
        beam.clear();
        for n in next.drain(..) {
            if beam.iter().any(|q| {
                q.offset == n.offset
                    && q.state.board == n.state.board
                    && q.state.hold == n.state.hold
                    && q.state.phase == n.state.phase
            }) {
                continue;
            }
            beam.push(n);
            if beam.len() == cfg.width {
                break;
            }
        }
        best = Some((beam[0].root, depth));
        if beam[0].state.phase == Phase::Complete {
            break;
        }
    }
    let Some((root, depth)) = best else {
        return Ok(None);
    };
    let (mut action, mut event) = actions.swap_remove(root);
    if cfg.policy == Policy::Target && state.phase == Phase::Big {
        // 1300 has already fixed the racing time. Survival is the only
        // remaining objective. Wait on the selected route up to natural lock.
        let wait = (state.physics().speed.lock as u32).saturating_sub(event.lock.active as u32);
        delay_lock(state, visible, &mut action, &mut event, wait);
    }
    if cfg.policy == Policy::Target && state.mode == Mode::TiMaster {
        pace(state, visible, &mut action, &mut event);
    }
    if goal == Goal::AeFlat {
        delay_lock(
            state,
            visible,
            &mut action,
            &mut event,
            rewind_margin(state),
        );
    }
    let (_, checked) = state.play(visible, &action)?;
    if checked != event {
        return Err("search and input replay disagree".into());
    }
    Ok(Some(Suggestion {
        action,
        event,
        depth,
        nodes,
        truncated,
    }))
}

/// A nearly full frozen row scores repeatedly but thaws on rewind. The new
/// sequence must then cover the same distance without that advantage. Keep
/// the first pass within reach, only while comfortably ahead of the cutoff.
fn rewind_margin(s: &Position) -> u32 {
    if s.phase != Phase::Playing
        || s.ae.practice
        || s.level < 1770
        || s.ae.medals.freeze_frames() < 180
        || s.frames + 8 * u32::from(2600 - s.level) + 300 >= 435 * 60
    {
        return 0;
    }
    if s.ae.ice == Board::default() {
        return 2;
    }
    let bottom = s.ae.ice.0.iter().filter(|&&col| col & 1 == 1).count();
    if bottom >= 7 && s.board.0.iter().all(|&col| col < 64) {
        return 5;
    }
    0
}

/// An unusually fast x70 makes the *next* COOL harder. Spread a small amount
/// of slack across locks. Never change the chosen cells, spin, or clock by fiat.
fn pace(s: &Position, visible: &[Block], action: &mut Action, event: &mut Event) {
    const SPLITS: [u32; 8] = [1820, 1760, 1700, 1400, 760, 565, 550, 540];
    if s.level >= 800 || s.level % 100 >= 70 || s.phase != Phase::Playing {
        return;
    }
    let section = (s.level / 100) as usize;
    // A quad can skip the final six levels before x70, leaving no locks
    // on which to catch up to the intended pace. With sampled controls
    // reserve one relative COOL interval across the opening section.
    let reserve = if s.controls.is_some() && section == 0 {
        120
    } else {
        0
    };
    let target = (SPLITS[section] + reserve).min(s.ti.previous.map_or(u32::MAX, |t| t + 45));
    let progress = (s.level % 100 + 1 + [0, 1, 2, 4, 6][event.lines as usize]).min(70) as u32;
    let elapsed = s.frames - s.section_start + s.entry as u32 + event.lock.active as u32;
    let wait = (target * progress / 70).saturating_sub(elapsed).min(10);
    delay_lock(s, visible, action, event, wait);
}

fn delay_lock(s: &Position, visible: &[Block], action: &mut Action, event: &mut Event, wait: u32) {
    if wait == 0 {
        return;
    }
    let mut delayed = action.clone();
    let last = delayed.path.inputs.pop().unwrap();
    let lock_at = s.frames + s.entry as u32 + event.lock.active as u32;
    for extra in [wait, wait / 2, 1] {
        if extra == 0
            || s.ae
                .pending
                .iter()
                .any(|p| lock_at < p.at && p.at <= lock_at + extra)
        {
            continue;
        }
        delayed.path.inputs.resize(
            action.path.inputs.len() - 1 + extra as usize,
            Default::default(),
        );
        delayed.path.inputs.push(last);
        if let Ok((_, tested)) = s.play(visible, &delayed)
            && tested.lock.cells == event.lock.cells
            && tested.lock.spin == event.lock.spin
        {
            *event = tested;
            *action = delayed;
            return;
        }
        delayed.path.inputs.pop();
    }
}

fn reward(s: &Position, after: &Position, e: &Event, goal: Goal) -> i32 {
    if matches!(goal, Goal::Shiranui | Goal::ShiranuiDig) {
        return versus(s, after, e, goal == Goal::ShiranuiDig);
    }
    let mut score = [0, 24, 54, 96, 196][e.lines as usize];
    if goal != Goal::Safe {
        score -= e.lock.active as i32 * 3;
        if s.level % 100 == 99 && after.level > s.level {
            score += 120;
        }
        if matches!(s.level, 500..=999) && e.raised {
            score -= 70;
        }
        if matches!(goal, Goal::TiMaster | Goal::AeMedals) {
            score += [0, -180, -170, -135, 410][e.lines as usize];
            score += i32::from(e.pikii) * 67;
            score += 110 * i32::from(after.ae.medals.ac > s.ae.medals.ac);
        }
        if after.ti.cools > s.ti.cools {
            score += 500;
        }
        if matches!(goal, Goal::AeFlat | Goal::AeChannel) {
            // Every separate clear earns the medal bonus. Preserve the board
            // before the freeze deadline rather than spending ten locks per quad.
            score += i32::from(after.level - s.level) * 32;
            score -= i32::from(e.lock.active) * 4;
            if goal == Goal::AeChannel {
                score += i32::from(e.partial) * 105;
                if e.partial > 0 {
                    score += 155;
                }
                if e.lines > 0 && e.partial == 0 && s.board.0[8] < 64 {
                    score -= 430;
                }
            } else if e.shaved && s.ae.ice != Board::default() {
                score += 540;
            }
        }
    }
    score
}

fn evaluate(s: &Position, goal: Goal) -> i32 {
    match s.phase {
        Phase::TopOut | Phase::Torikan => return -1_000_000,
        Phase::Complete if s.ae.rewind_level.is_some() => return -500_000,
        Phase::Complete | Phase::Rounds | Phase::Rewind => return 1_000_000,
        _ => {}
    }
    let big = s.phase == Phase::Big;
    let mut score = surface(&s.board, big);
    if goal == Goal::ShiranuiDig {
        score -= (pressure(s) as i32 - 7).max(0) * 65;
    }
    if big {
        score += 50_000;
    }
    if goal != Goal::Safe && s.hold.is_some_and(|b| b.piece == crate::Piece::I) {
        score += 23;
    }
    if matches!(goal, Goal::TiMaster | Goal::AeMedals) || goal == Goal::Shiranui && !danger(s) {
        let mut thawed = s.board;
        super::position::remove(&mut thawed, s.ae.paid);
        score += well(&thawed);
        if s.hold.is_some_and(|b| b.piece == crate::Piece::I) {
            score += 94;
        }
    }
    if goal == Goal::AeChannel {
        return channel(s);
    }
    if goal == Goal::AeFlat {
        // A mino that froze must never be cheaper than one just about to.
        score -= ice_count(s) * 220;
        score -= s.board.0.iter().map(|c| c.count_ones() as i32).sum::<i32>() * 12;
        // A deep well is useful for medals, but keeps the oldest row live
        // for too long once the per-mino clock starts.
        let low = s.board.0.iter().min().unwrap().leading_zeros() as i32;
        let high = s.board.0.iter().max().unwrap().leading_zeros() as i32;
        score -= (low - high - 2).max(0) * 85;
        for group in &s.ae.pending {
            let slack = group.at.saturating_sub(s.frames);
            if slack < 95 {
                let live = group.cells.iter().filter(|&&i| i != 255).count() as i32;
                score -= live * (95 - slack as i32) * 2;
            }
        }
    }
    score
}

fn danger(s: &Position) -> bool {
    let center = 64 - s.board.0[3..7].iter().max().unwrap().leading_zeros();
    center + s.vs.pending as u32 >= 13
}

fn pressure(s: &Position) -> u32 {
    64 - s.board.0.iter().max().unwrap().leading_zeros() + u32::from(s.vs.pending)
}

/// As in the arena tempo heuristic, value cancellation separately from sent
/// attack. Only the visible meter is available, never the next garbage hole.
fn versus(s: &Position, after: &Position, e: &Event, dig: bool) -> i32 {
    let cancel = (s.vs.pending - after.vs.pending) as i32;
    let sent = e.attack as i32 - cancel;
    let urgent = dig || danger(s);
    let mut v = sent * if dig { 60 } else { 182 } + cancel * if urgent { 300 } else { 210 };
    v -= e.lock.active as i32 * 6;
    if e.lines == 0 {
        if urgent && s.vs.pending != 0 {
            if pressure(after) > 21 {
                return -100_000;
            }
            v -= 350;
        }
    } else {
        // A clear costs 30 extra frames. Save low-value singles for REN or
        // pressure. Preserve a B2B sequence while there's room to build.
        v += if urgent {
            140 + e.lines as i32 * 48
        } else {
            -234
        };
        if !urgent && s.vs.b2b && !after.vs.b2b {
            v -= 124;
        }
        v += after.vs.combo.min(8) as i32 * 23;
    }
    v
}

const SHELF: i32 = 38;

fn ice_count(s: &Position) -> i32 {
    s.ae.ice.0.iter().map(|c| c.count_ones() as i32).sum()
}

/// Greentea's 1–2–3 opening. Keep the rightmost column open for I, then
/// two rows for O and two more for J/L/T. Ice can support repeat clears.
fn channel(s: &Position) -> i32 {
    // Allow short-lived overhangs in the right channel. Once ice, count them
    // as structural holes. Directly supported cells can rebuild the shelves.
    let mut board = s.board;
    let mut residual = 0;
    let mut stable = s.ae.ice.0;
    for (st, col) in stable[7..9].iter_mut().zip(&board.0[7..9]) {
        *st |= (1 << col.trailing_ones()) - 1;
    }
    for batch in &s.ae.pending {
        for i in batch.cells {
            if i == 255 || i % 10 < 7 {
                continue;
            }
            let x = i as usize % 10;
            let bit = 1 << (i / 10);
            if stable[x] & bit != 0 {
                continue;
            }
            board.0[x] &= !bit;
            let left = batch.at.saturating_sub(s.frames);
            residual += 220 + (80 - left.min(80) as i32) * 8;
        }
    }
    let h = board.0.map(|c| 64 - c.leading_zeros() as i32);
    let mut score = surface(&board, false) - residual;
    let base = board.0[..7].iter().fold(u64::MAX, |a, &b| a & b);
    let single = base & board.0[7] & board.0[8] & !board.0[9];
    let two = base & board.0[7] & !(board.0[8] | board.0[9]);
    let three = base & !(board.0[7] | board.0[8] | board.0[9]);
    score += single.count_ones().min(8) as i32 * 148;
    score += two.count_ones().min(2) as i32 * 90 + three.count_ones().min(2) as i32 * 60;
    score -= (h[6] - h[7] - 2).abs() * 75 + (h[7] - h[8] - 2).abs() * 120;
    score -= h[9] * 190;
    score -= h.iter().map(|&v| (v - 11).max(0) * 75).sum::<i32>();
    score
}

fn well(board: &Board) -> i32 {
    let h = board.0.map(|col| 64 - col.leading_zeros() as i32);
    let ready = (board.0[..9].iter().fold(u64::MAX, |a, &b| a & b) & !board.0[9]).trailing_ones();
    let risk = (*h.iter().max().unwrap() - 9).max(0);
    let value = ready.min(4) as i32 * 45 - h[9].min(3) * 107;
    value * (7 - risk).max(0) / 7
}

/// Penalize covered cells and inaccessible valleys. At 20G a low spawn
/// corridor between tall shoulders can strand every subsequent piece.
fn surface(board: &Board, big: bool) -> i32 {
    let width = if big { 5 } else { 10 };
    let mut heights = [0i32; 10];
    let mut cost = 0;
    for (x, h) in heights[..width].iter_mut().enumerate() {
        let col = board.0[x << usize::from(big)];
        let height = 64 - col.leading_zeros() as i32;
        *h = height >> usize::from(big);
        let holes = height - col.count_ones() as i32;
        cost += holes * 350 + *h * 6;
        if holes > 0 {
            let buried = height - 1 - col.trailing_ones() as i32;
            cost += buried * 48;
        }
    }
    let h = &heights[..width];
    let top = *h.iter().max().unwrap();
    let danger = (top - if big { 4 } else { 10 }).max(0);
    cost += top * 15 + danger * danger * 17;
    for (x, w) in h.windows(2).enumerate() {
        let d = w[1] - w[0];
        let edge = x + 2 == width && d < 0;
        cost += if edge && !big {
            (-d - 4).max(0) * 7
        } else {
            d.abs() * 10 + (d.abs() - 2).max(0) * 24
        };
        if x < width / 2 - 1 {
            cost += (-d).max(0) * 18;
        }
        if x >= width / 2 {
            cost += d.max(0) * 18;
        }
    }
    for w in h.windows(3) {
        let pit = (w[0].min(w[2]) - w[1] - 1).max(0);
        cost += pit * 57;
    }
    -cost
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Style;

    #[test]
    fn freezing_one_more_mino_cannot_buy_a_staircase_score_jump() {
        let mut s = Position::new(Mode::AeMaster, Style::Srs, 1350);
        s.ae.medals.quads = 50;
        s.ae.medals.pikii = 50;
        s.board = Board([31, 31, 31, 31, 31, 31, 31, 7, 0, 0]);
        s.ae.ice = s.board;
        s.ae.ice.0[7] = 3;
        let goal = Goal::select(&s, Policy::Target);
        assert_eq!(goal, Goal::AeFlat);
        let before = evaluate(&s, goal);
        s.ae.ice = s.board;
        assert_eq!(Goal::select(&s, Policy::Target), Goal::AeChannel);
        let after = evaluate(&s, goal);
        assert_eq!(after, before - 220);
    }
}
