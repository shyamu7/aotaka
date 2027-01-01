//! Beam search with a timed route at EVERY depth. Only a finished layer can
//! replace the current answer. No RNG, supply, replay or opponent access here.
use super::{Action, Block, Event, Mode, Motion, Phase, Position, motion::Routes};
use crate::Board;
use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Policy {
    Safe,
    Target,
    /// Target plus PoochyBot valley and clear preferences at 20G.
    Poochy,
    /// Experimental SHIRASE well-aware rising-row score.
    Race,
    /// Experimental SHIRASE penalty for multiple deep shafts after a rise.
    AvoidDoubleWell,
    /// Experimental low-stack SHIRASE path cost, with Target or Race rise scoring.
    Sprint,
    SprintRace,
    /// SHIRASE only. Build a right well and reserve I for four lines.
    #[default]
    Quad,
    /// SHIRASE only. Prefer clearing two or more rows at once.
    MultiClear,
    /// SHIRASE only. Choose the objective from the current observation.
    Adaptive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goal {
    Safe,
    Shirase,
    Race,
    AvoidDoubleWell,
    Sprint,
    SprintRace,
    Quad,
    MultiClear,
    TiMaster,
}

mod shirase;
impl Goal {
    fn select(s: &Position, policy: Policy, visible: &[Block]) -> Self {
        if policy == Policy::Safe {
            return Self::Safe;
        }
        if s.mode == Mode::TiMaster {
            return Self::TiMaster;
        }
        let playing = s.phase == Phase::Playing;
        match policy {
            Policy::Quad if playing => Self::Quad,
            Policy::MultiClear if playing => Self::MultiClear,
            Policy::Adaptive if playing => Self::adaptive(s, visible),
            Policy::Sprint if s.sprint_window() => Self::Sprint,
            Policy::SprintRace if s.sprint_window() => Self::SprintRace,
            Policy::Race | Policy::SprintRace => Self::Race,
            Policy::AvoidDoubleWell => Self::AvoidDoubleWell,
            _ => Self::Shirase,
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
    /// Maximum expanded candidates, including the root. Zero disables a limit.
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
            policy: Policy::default(),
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
        let threatened = s.phase == Phase::Big || danger(s);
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
    if !searchable(state, visible, cfg)? {
        return Ok(None);
    }
    let start = Instant::now();
    search_with_clock(state, visible, cfg, continuation, || {
        cfg.budget_us > 0 && start.elapsed().as_micros() >= cfg.budget_us as u128
    })
}

fn searchable(state: &Position, visible: &[Block], cfg: Config) -> Result<bool, String> {
    cfg.validate()?;
    state.check_visible(visible)?;
    Ok(!state.phase.terminal() && !state.expires_before_spawn())
}

/// Caller owns both the search budget and the absolute send clock.
pub(super) fn suggest_until(
    state: &Position,
    visible: &[Block],
    cfg: Config,
    stop: impl Fn() -> bool,
) -> Result<Option<Suggestion>, String> {
    if !searchable(state, visible, cfg)? {
        return Ok(None);
    }
    search_with_clock(state, visible, cfg, None, stop)
}

fn equivalent(a: &Node, b: &Node) -> bool {
    a.offset == b.offset && a.state == b.state && a.gain == b.gain
}

fn search_with_clock(
    state: &Position,
    visible: &[Block],
    cfg: Config,
    continuation: Option<(&Action, super::motion::Continuing)>,
    timed_out: impl Fn() -> bool,
) -> Result<Option<Suggestion>, String> {
    let cfg = cfg.for_position(state);
    let goal = Goal::select(state, cfg.policy, visible);

    let mut routes = if cfg.policy == Policy::Poochy && state.controls.is_some() {
        Routes::with_partial_charge()
    } else {
        Routes::default()
    };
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
        .min((visible.len() - usize::from(state.hold.is_none())).max(1));
    let mut best = None;
    let mut nodes = 0;
    let mut truncated = false;
    for depth in 1..=horizon {
        next.clear();

        let mut budget = layer_budget(&mut nodes, cfg.nodes, &timed_out);
        for node in &beam {
            if !expand_node(
                node,
                (visible, goal, cfg.policy),
                continuation.filter(|_| depth == 1),
                (depth == 1).then_some(&mut actions),
                (&mut routes, &mut next),
                &mut budget,
            ) {
                truncated = true;
                break;
            }
        }
        // Never promote an over-budget deeper layer.
        // A partial Ti root may still contain a replayable fallback.
        truncated |= timed_out();
        if truncated || depth == horizon || next.is_empty() {
            best = final_layer(&next, depth, truncated)?.or(best);
            break;
        }
        select_beam(&mut beam, &mut next, cfg.width);
        best = Some((beam[0].root, depth));
        if beam[0].state.phase == Phase::Complete {
            break;
        }
    }
    let Some((root, depth)) = best else {
        return Ok(None);
    };
    let (action, event) = checked_action(state, visible, cfg, actions.swap_remove(root))?;
    Ok(Some(Suggestion {
        action,
        event,
        depth,
        nodes,
        truncated,
    }))
}

fn final_layer(
    next: &[Node],
    depth: usize,
    truncated: bool,
) -> Result<Option<(usize, usize)>, String> {
    if truncated && depth > 1 {
        return Ok(None);
    }
    // Keep the first tie, as in the sorted beam.
    let winner = next.iter().min_by_key(|n| std::cmp::Reverse(n.score));
    if truncated && winner.is_none() {
        return Err("Ti search budget exhausted before first candidate".into());
    }
    Ok(winner.map(|n| (n.root, depth)))
}

// Probe before and during a route batch, then charge one node per settlement.
fn layer_budget<'a>(
    nodes: &'a mut usize,
    limit: usize,
    timed_out: &'a impl Fn() -> bool,
) -> impl FnMut(bool) -> bool + 'a {
    move |consume| {
        let exhausted = limit > 0 && *nodes >= limit;
        if exhausted || timed_out() {
            return false;
        }
        *nodes += usize::from(consume);
        true
    }
}

fn checked_action(
    state: &Position,
    visible: &[Block],
    cfg: Config,
    (mut action, mut event): (Action, Event),
) -> Result<(Action, Event), String> {
    if cfg.policy != Policy::Safe && state.phase == Phase::Big {
        // 1300 has already fixed the racing time. Survival is the only
        // remaining objective. Wait on the selected route up to natural lock.
        let wait = (state.physics().speed.lock as u32).saturating_sub(event.lock.active as u32);
        delay_lock(state, visible, &mut action, &mut event, wait);
    }
    if cfg.policy != Policy::Safe && state.mode == Mode::TiMaster {
        pace(state, visible, &mut action, &mut event);
    }
    let (_, checked) = state.play(visible, &action)?;
    if checked != event {
        return Err("search and input replay disagree".into());
    }
    Ok((action, event))
}

fn select_beam(beam: &mut Vec<Node>, next: &mut Vec<Node>, width: usize) {
    next.sort_by_key(|n| std::cmp::Reverse(n.score));
    // Symmetric rotations or a redundant swap must not consume all the beam.
    beam.clear();
    for n in next.drain(..) {
        if beam.iter().any(|q| equivalent(q, &n)) {
            continue;
        }
        beam.push(n);
        if beam.len() == width {
            break;
        }
    }
}

// False indicates interruption. Completed children remain available for fallback.
fn expand_node(
    node: &Node,
    (visible, goal, policy): (&[Block], Goal, Policy),
    resumed: Option<(&Action, super::motion::Continuing)>,
    mut roots: Option<&mut Vec<(Action, Event)>>,
    (routes, next): (&mut Routes, &mut Vec<Node>),
    budget: &mut impl FnMut(bool) -> bool,
) -> bool {
    let s = &node.state;
    if s.expires_before_spawn() {
        let mut end = node.clone();
        end.state.expire();
        end.score = end.gain + evaluate(&end.state, goal);
        next.push(end);
        return true;
    }
    if s.phase.terminal() {
        next.push(node.clone());
        return true;
    }
    let queue = &visible[node.offset..];

    for hold in [false, true] {
        if resumed.is_some_and(|(prefix, _)| prefix.hold != hold) {
            continue;
        }
        if !budget(false) {
            return false;
        }
        let Some(choice) = s.choose(queue, hold) else {
            continue;
        };
        if resumed.is_none() && hold && s.hold == Some(queue[0]) {
            continue;
        }
        let motion = Motion::new(&s.board, choice.block, s.physics());
        if !motion.enumerate_from(routes, resumed.map(|(_, from)| from), || budget(false)) {
            return false;
        }
        for (i, mut lock) in routes.iter().enumerate() {
            if !budget(true) {
                return false;
            }

            if let Some((prefix, _)) = resumed {
                lock.active += prefix.path.inputs.len() as u16;
            }
            let (after, ev) = s.settle(choice, lock);
            let root = roots.as_deref_mut().map_or_else(
                || node.root,
                |actions| {
                    let mut path = routes.path(i);
                    if let Some((prefix, _)) = resumed {
                        path.inputs.splice(0..0, prefix.path.inputs.iter().copied());
                    }
                    actions.push((Action { hold, path }, ev));
                    actions.len() - 1
                },
            );
            let gain = node.gain + reward(s, &after, &ev, goal, policy);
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

    true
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
    for extra in [wait, wait / 2, 1] {
        if extra == 0 {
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

fn path_cost(goal: Goal, phase: Phase, event: &Event, entry: u8) -> i32 {
    let active = i32::from(event.lock.active);
    if matches!(goal, Goal::Sprint | Goal::SprintRace) && phase == Phase::Playing {
        // Charge the enumerated path and the entry delay it causes.
        return active * 3 + 9 * (active + i32::from(entry));
    }
    active * 3
}

/// Avoid spending a clean low-gravity stack on small clears. One quad can
/// advance six levels, so keep the original tradeoff near x70 and x99.
fn master_clear_bonus(s: &Position, lines: u8) -> i32 {
    let base = [0, -180, -170, -135, 410][lines as usize];
    if lines == 0
        || s.phase != Phase::Playing
        || s.physics().speed.gravity >= 256
        || matches!(s.level % 100, 64..=69 | 93..=99)
        || s.board.0.iter().any(|&col| col >> 10 != 0)
    {
        return base;
    }
    base + [0, -240, -200, -150, 120][lines as usize]
}

fn reward(s: &Position, after: &Position, e: &Event, goal: Goal, policy: Policy) -> i32 {
    let mut score = goal.clear_reward(s, e.lines);
    if goal != Goal::Safe {
        score -= path_cost(goal, s.phase, e, after.entry);
        if s.level % 100 == 99 && after.level > s.level {
            score += 120;
        }
        if matches!(s.level, 500..=999) && e.raised {
            score += match goal {
                Goal::Race | Goal::SprintRace | Goal::Quad | Goal::MultiClear => {
                    crate::ti_policy::rise_adjustment(s, after, e)
                }
                Goal::AvoidDoubleWell if crate::ti_policy::multiple_shafts(&after.board) => {
                    -70 - 196
                }
                _ => -70,
            };
        }
        if goal == Goal::TiMaster {
            score += master_clear_bonus(s, e.lines);
        }
        if after.ti.cools > s.ti.cools {
            score += 500;
        }
    }
    if policy == Policy::Poochy {
        score += crate::poochy::adjustment(s, after, e);
    }
    score
}

fn evaluate(s: &Position, goal: Goal) -> i32 {
    match s.phase {
        Phase::TopOut | Phase::Torikan => return -1_000_000,
        Phase::Complete => return 1_000_000,
        _ => {}
    }
    let big = s.phase == Phase::Big;
    let mut score = surface(&s.board, big);
    if big {
        score += 50_000;
    }
    if goal != Goal::Safe && s.hold.is_some_and(|b| b.piece == crate::Piece::I) {
        score += 23;
    }
    if goal == Goal::TiMaster || (goal == Goal::Quad && !big && !danger(s)) {
        score += well(&s.board);
        if s.hold.is_some_and(|b| b.piece == crate::Piece::I) {
            score += 94;
        }
    }
    score
}

fn danger(s: &Position) -> bool {
    let center = 64 - s.board.0[3..7].iter().max().unwrap().leading_zeros();
    center >= 13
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
    fn master_quad_preference_respects_speed_height_and_checkpoints() {
        let mut s = Position::new(Mode::TiMaster, Style::Ars, 63);
        let original = [0, -180, -170, -135, 410];
        let bonuses = |s: &Position| [0, 1, 2, 3, 4].map(|n| master_clear_bonus(s, n));
        let low = bonuses(&s);
        assert_eq!(low[0], 0);
        assert!((1..4).all(|n| low[n] < original[n]));
        assert!(low[4] > original[4]);
        for level in [64, 69, 93, 99, 251, 500] {
            s.level = level;
            assert_eq!(bonuses(&s), original);
        }
        s.level = 151;
        assert_eq!(bonuses(&s), low);
        s.ti.cools = 1;
        assert_eq!(bonuses(&s), original);
        s.level = 150;
        assert_eq!(bonuses(&s), low);
        s.board.0[0] = (1 << 11) - 1;
        assert_eq!(bonuses(&s), original);
    }

    #[test]
    fn double_well_candidate_preserves_i_before_the_rise() {
        use crate::{Controls, Piece};
        // Public board at turn 645 of development trace 731058 (ARS).
        let mut state = Position::new(Mode::Shirase, Style::Ars, 909);
        state.board = Board([0, 1, 0, 0, 1, 1, 1, 1, 1, 0]);
        state.hold = Some(Piece::Z.into());
        state.controls = Some(Controls::default());
        state.entry = 8;
        state.rise = 6;
        let visible = [Piece::I, Piece::Z, Piece::S, Piece::L].map(Block::from);
        for (policy, hold) in [(Policy::Target, false), (Policy::AvoidDoubleWell, true)] {
            let cfg = Config {
                policy,
                ..Config::adaptive()
            };
            let choice = suggest(&state, &visible, cfg).unwrap().unwrap();
            assert_eq!(choice.action.hold, hold);
            assert_eq!(
                state.play(&visible, &choice.action).unwrap().1,
                choice.event
            );
        }
    }

    #[test]
    fn double_well_policy_keeps_master_goal() {
        for style in [Style::Ars, Style::Srs] {
            let state = Position::new(Mode::TiMaster, style, 550);
            assert_eq!(
                Goal::select(&state, Policy::AvoidDoubleWell, &[]),
                Goal::TiMaster
            );
        }
    }

    #[test]
    fn ti_beam_preserves_timing_and_progress() {
        let a = Node {
            state: Position::new(Mode::TiMaster, Style::Ars, 100),
            offset: 1,
            root: 0,
            gain: 0,
            score: 0,
        };
        let mut b = a.clone();
        b.root = 1;
        assert!(equivalent(&a, &b));
        b.state.ti.previous = Some(1200);
        assert!(!equivalent(&a, &b));
        b.state.ti.previous = None;
        b.state.frames += 6;
        assert!(!equivalent(&a, &b));
        b.state.frames -= 6;
        b.gain += 1;
        assert!(!equivalent(&a, &b));
    }

    #[test]
    fn ti_root_node_limit_returns_replayable_candidate() {
        let visible = [
            crate::Piece::T.into(),
            crate::Piece::I.into(),
            crate::Piece::O.into(),
        ];
        for mode in [Mode::Shirase, Mode::TiMaster] {
            let s = Position::new(mode, Style::Ars, 0);
            let cfg = Config {
                nodes: 1,
                ..Config::default()
            };
            let plan = suggest(&s, &visible, cfg).unwrap().unwrap();
            assert_eq!((plan.nodes, plan.depth, plan.truncated), (1, 1, true));
            assert_eq!(s.play(&visible, &plan.action).unwrap().1, plan.event);
        }
    }

    #[test]
    fn interrupted_second_layer_keeps_complete_first_layer() {
        let s = Position::new(Mode::Shirase, Style::Ars, 0);
        let visible = [
            crate::Piece::T.into(),
            crate::Piece::I.into(),
            crate::Piece::O.into(),
        ];
        let first = suggest(
            &s,
            &visible,
            Config {
                depth: 1,
                ..Config::default()
            },
        )
        .unwrap()
        .unwrap();
        let cfg = Config {
            nodes: first.nodes + 1,
            ..Config::default()
        };
        let plan = suggest(&s, &visible, cfg).unwrap().unwrap();
        assert_eq!(
            (plan.nodes, plan.depth, plan.truncated),
            (cfg.nodes, 1, true)
        );
        assert_eq!(plan.action, first.action);
    }

    #[test]
    fn ti_timeout_distinguishes_empty_and_partial_root() {
        let s = Position::new(Mode::Shirase, Style::Srs, 0);
        let visible = [crate::Piece::T.into()];
        let run = |allowed| {
            let checks = std::cell::Cell::new(0);
            search_with_clock(&s, &visible, Config::default(), None, || {
                checks.set(checks.get() + 1);
                checks.get() > allowed
            })
        };
        assert!(run(1).unwrap_err().contains("budget exhausted"));
        // Allow the batch and exactly one settlement, independent of BFS size.
        let motion = Motion::new(&s.board, visible[0], s.physics());
        let mut probes = 0;
        assert!(motion.enumerate_from(&mut Routes::default(), None, || {
            probes += 1;
            true
        }));
        assert!(probes > 2);
        assert!(run(3).unwrap_err().contains("budget exhausted"));
        let plan = run(1 + probes + 1).unwrap().unwrap();
        assert_eq!(s.play(&visible, &plan.action).unwrap().1, plan.event);
        assert_eq!((plan.nodes, plan.depth, plan.truncated), (1, 1, true));
    }

    #[test]
    fn clock_interrupt_in_next_batch_keeps_settled_root_or_complete_layer() {
        let s = Position::new(Mode::Shirase, Style::Ars, 0);
        let visible = [
            crate::Piece::T.into(),
            crate::Piece::I.into(),
            crate::Piece::O.into(),
        ];
        for count in [1, visible.len()] {
            let checks = std::cell::Cell::new(0);
            let first = search_with_clock(
                &s,
                &visible[..count],
                Config {
                    depth: 1,
                    ..Config::default()
                },
                None,
                || {
                    checks.set(checks.get() + 1);
                    false
                },
            )
            .unwrap()
            .unwrap();
            // Single-piece search probes an unavailable hold and the layer end.
            // Full preview finishes layer one and starts the next parent instead.
            let before_batch = checks.get() - if count == 1 { 2 } else { 0 };
            checks.set(0);
            let plan = search_with_clock(&s, &visible, Config::default(), None, || {
                checks.set(checks.get() + 1);
                checks.get() > before_batch + 2
            })
            .unwrap()
            .unwrap();
            assert_eq!(
                plan,
                Suggestion {
                    truncated: true,
                    ..first
                }
            );
            assert_eq!(s.play(&visible, &plan.action).unwrap().1, plan.event);
        }
    }
}
