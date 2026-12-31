//! Explicit policies use the same Jstris judge and lock projection as the
//! legacy bots. A bound seat never delegates back to an unconfigured strategy.
use crate::{Board, Cadence, Input, Observation, Weights, arena, search};
use aotaka_engine::policy::{Policy, Rules, Visibility};
use aotaka_engine::turn::{Confirmation, Proposal};
use serde_json::{Value, json};

/// These are the explicit seats' permissions, independent of legacy styles.
pub fn ruleset() -> Value {
    json!({
        "rules":Rules::Jstris,
        "motion":{"clock":"milliseconds","rotation":"jstris","allow_180":false},
        "spin":"t_only",
        "perfect_clear":{"mode":"replace","lines":crate::rules::PERFECT_CLEAR},
        "surge_threshold":null,
        "garbage":{"delay":crate::rules::GARBAGE_DELAY_MS,"rise_cap":null,
            "cross_cancel":false,"opening_boost_locks":0}
    })
}

pub const FAMILIES: &[&str] = &[
    "book_tsd",
    "fast",
    "tki",
    "single",
    "mko",
    "late",
    "pco",
    "pco_i",
    "honey_tuck",
    "honey",
    "stray",
    "tpc",
    "dpc",
];

pub fn validate(policy: &Policy) -> Result<(), String> {
    policy.validate()?;
    if policy.rules != Rules::Jstris || policy.base != "native" {
        return Err("Jstris 配置模式仅支持 jstris / native".into());
    }
    if cfg!(feature = "attack") {
        return Err("Jstris 配置模式需要标准构建，不支持 attack".into());
    }
    if !(1..=256).contains(&policy.search.width) || !(1..=6).contains(&policy.search.depth) {
        return Err("Jstris search.width 需为 1–256，search.depth 需为 1–6".into());
    }
    if cfg!(target_arch = "wasm32") && policy.search.budget_us != 0 {
        return Err("Jstris WASM 不支持墙钟预算，请将 search.budget_us 设为 0".into());
    }
    if let Some(names) = &policy.opening.allowed {
        for name in names {
            if !FAMILIES.contains(&name.as_str())
                && !aotaka_engine::resources::FAMILIES.contains(&name.as_str())
            {
                return Err(format!("Jstris opening.allowed 中的定式未知或重复 {name}"));
            }
        }
    }
    Ok(())
}

pub fn play(
    seed: u64,
    policies: &[Policy; 2],
    weights: [Weights; 2],
    periods: [Cadence; 2],
) -> Result<(arena::Report, Value), String> {
    play_with_workers(seed, policies, weights, periods, 1)
}

/// Offline play shares the second lane among PC, DAG and between-lock work. A seat serving
/// TBP or WASM never inherits this permission.
pub fn play_with_workers(
    seed: u64,
    policies: &[Policy; 2],
    weights: [Weights; 2],
    periods: [Cadence; 2],
    workers: usize,
) -> Result<(arena::Report, Value), String> {
    play_with_motion(seed, policies, weights, periods, workers, false)
}

/// Native offline seats can opt into Jstris 180° together. The match clock
/// owns rotation permissions for the controllers, the judge and replay.
pub fn play_with_motion(
    seed: u64,
    policies: &[Policy; 2],
    weights: [Weights; 2],
    periods: [Cadence; 2],
    workers: usize,
    allow_180: bool,
) -> Result<(arena::Report, Value), String> {
    if !(1..=2).contains(&workers)
        || ((workers > 1 || allow_180)
            && (cfg!(target_arch = "wasm32") || policies.iter().any(|p| !p.offline)))
    {
        return Err("Jstris 只允许本地离线双席对战使用第二个 PC 线程或 180° 旋转".into());
    }
    for p in policies {
        validate(p)?;
    }
    let mut seats = std::array::from_fn(|i| {
        let mut seat = Seat::new(policies[i].clone(), weights[i]);
        seat.progress.pc_workers = workers;
        seat
    });
    let report = arena::configured_match(seed, periods, &mut seats, allow_180)?;
    let [a, b] = seats;
    Ok((report, json!({"left":a.events, "right":b.events})))
}

/// A local, explicitly selected executable. Both sides get only their own
/// board, Hold, visible queue and inferable bag, with a shared game clock.
pub fn duel(
    seed: u64,
    policy: Policy,
    weights: Weights,
    period: Cadence,
    path: &str,
    window_ms: Option<u64>,
) -> Result<(arena::Report, Value), String> {
    if policy.offline {
        return Err("TBP/Worker 不允许离线策略".into());
    }
    duel_at(seed, policy, weights, period, path, window_ms, 1)
}

/// Keep supplies tied to the original seats, including the garbage RNG.
pub fn duel_at(
    seed: u64,
    policy: Policy,
    weights: Weights,
    period: Cadence,
    path: &str,
    window_ms: Option<u64>,
    rival: usize,
) -> Result<(arena::Report, Value), String> {
    let executable = std::path::Path::new(path);
    if !executable.is_absolute() || !executable.is_file() {
        return Err("对手必须是可信本地 TBP 程序的绝对路径".into());
    }
    if policy.visibility != Visibility::Own {
        return Err("外部对手模式仅支持 own 可见性".into());
    }
    let local = match rival {
        0 => 1,
        1 => 0,
        _ => return Err("invalid rival seat".into()),
    };
    validate(&policy)?;
    let mut seat = Seat::new(policy, weights);
    let (report, name, resets) =
        arena::configured_duel(seed, period, &mut seat, local, path, window_ms)?;
    Ok((
        report,
        json!({(["left","right"][local]):seat.events,"rival":{"name":name,"resync":resets,
            "start_window_ms":window_ms.unwrap_or(30),"play_window_ms":window_ms.unwrap_or(3)}}),
    ))
}

pub fn serve(policy: Policy, weights: Weights, period: Cadence) -> Result<(), String> {
    crate::tbp::serve_configured(Seat::protocol(policy, weights)?, period)
}

#[derive(Clone, Default)]
pub(crate) struct Progress {
    pub pc_workers: usize,
    pub partition: Option<(usize, usize)>,
    pub campaign: Option<search::configured::Continuation>,
    pub tracker: aotaka_engine::decision::Tracker,
    pub after_pc: bool,
    pub pc_tail: Option<aotaka_engine::strategy::Carry>,
    pub locks: usize,
    pub opening: bool,
    pub phase_known: bool,
    pub continuation: bool,
    carry_start: Option<usize>,
    pub family: Option<&'static str>,
    pub wide: Option<u8>,
}

pub(crate) struct Seat {
    pub policy: Policy,
    weights: Weights,
    progress: Progress,
    explorer: search::configured::Explorer,
    pending: Option<search::configured::Choice>,
    interval: aotaka_engine::debug::Interval,
    // Only for the currently pending proposal. Full equality after projecting
    // permissions includes bag, rotation system, packet times and both clocks.
    pending_view: Option<(Observation, u64, bool)>,
    events: Vec<Value>,
}

impl Seat {
    fn new(policy: Policy, weights: Weights) -> Self {
        Self {
            policy,
            weights,
            explorer: Default::default(),
            progress: Progress {
                opening: true,
                phase_known: true,
                ..Default::default()
            },
            pending: None,
            interval: Default::default(),
            pending_view: None,
            events: Vec::new(),
        }
    }

    pub fn protocol(policy: Policy, weights: Weights) -> Result<Self, String> {
        validate(&policy)?;
        if policy.offline {
            return Err("TBP/Worker 不允许离线策略".into());
        }
        Ok(Self::new(policy, weights))
    }

    pub(crate) fn partitioned(&self) -> bool {
        self.progress.partition.is_some()
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn is_replica(&self) -> bool {
        self.progress.partition.is_some_and(|(_, count)| count > 1)
    }

    #[cfg(target_arch = "wasm32")]
    pub(crate) fn partition(&mut self, lane: usize, count: usize) {
        self.progress.partition = Some((lane, count));
    }

    pub fn restart(&mut self, board: Option<&Board>, fresh: bool, lock_index: Option<usize>) {
        let empty = board.is_some_and(|b| b == &Board::default());
        let opening = empty && lock_index.map_or(fresh, |n| n == 0);
        let continuation = empty && lock_index.is_some_and(|n| n > 0);
        self.interval = Default::default();
        self.progress = Progress {
            pc_workers: self.progress.pc_workers,
            partition: self.progress.partition,
            opening,
            continuation,
            carry_start: lock_index.filter(|n| continuation && n % 7 == 6),
            phase_known: opening || lock_index.is_some(),
            locks: lock_index.unwrap_or_default(),
            ..Default::default()
        };
        self.explorer.reset();
        self.invalidate();
    }

    // A change to the current observation invalidates the recommendation,
    // never the history of actual locks.
    pub fn invalidate(&mut self) {
        self.pending = None;
        self.pending_view = None;
    }

    // One possible last reveal. Never clone live search workers or grant
    // the candidate an observation that the actual seat cannot inspect.
    pub(crate) fn preview(
        &self,
        obs: Observation,
        garbage: u64,
        meter: bool,
        min_depth: usize,
    ) -> Option<Self> {
        let mut trial = Self::new(self.policy.clone(), self.weights);
        trial.progress = self.progress.clone();
        trial.progress.pc_workers = 1;
        trial.interval = self.interval.clone();
        trial.decide(obs, garbage, meter).ok()?;
        let choice = trial.pending.as_mut()?;
        if choice.expired || choice.depth < min_depth {
            return None;
        }
        choice.trace["preview_cache"] = json!({"matched":true,"min_depth":min_depth});
        // Keep just the proposal and its full projected view, not a graph per draw.
        trial.explorer.reset();
        Some(trial)
    }

    pub(crate) fn covers(&self, mut obs: Observation, garbage: u64, meter: bool) -> bool {
        let known = self.project(&mut obs, meter);
        self.has_proposal(&obs, garbage, known)
    }

    fn has_proposal(&self, obs: &Observation, garbage: u64, meter: bool) -> bool {
        self.pending_view
            .as_ref()
            .is_some_and(|(view, rows, m)| view == obs && *rows == garbage && *m == meter)
    }

    fn project(&self, obs: &mut Observation, meter_known: bool) -> bool {
        let binding = self.policy.binding();
        if !binding.meter || (self.policy.decision.adaptive && !meter_known) {
            obs.me.packets.clear();
            obs.me.delayed.clear();
        }
        if !binding.opponent {
            obs.opponent = None;
            obs.opponent_offset_ms = None;
        } else if self.policy.decision.adaptive || self.policy.decision.conditioning != 0 {
            // Keep direct callers on the same public surface as arena/TBP.
            // Apply this before exploration, threat detection and cache keys.
            obs.opponent = obs.opponent.take().map(crate::View::public_opponent);
        }
        meter_known && binding.meter
    }

    pub(crate) fn prepare(&mut self, mut obs: Observation, garbage: u64, meter: bool) {
        let meter = self.project(&mut obs, meter);
        // A revision may change without changing any permitted input. Compare
        // to the proposal, which may have used a suggest-only meter.
        if self.has_proposal(&obs, garbage, meter) {
            return;
        }
        self.invalidate();
        #[cfg(not(target_arch = "wasm32"))]
        if self.policy.exploration.background {
            self.explorer
                .submit(&self.policy, &self.weights, obs, garbage, meter);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cancel(&mut self) {
        self.explorer.reset();
    }

    #[cfg(all(test, not(target_arch = "wasm32"), not(feature = "attack")))]
    pub(crate) fn background_ready(&self) -> bool {
        self.explorer.ready()
    }

    pub(crate) fn reserved(&self) -> usize {
        self.explorer.reserved()
    }
    pub(crate) fn decide_sharing(
        &mut self,
        obs: Observation,
        garbage: u64,
        reserved: usize,
    ) -> Result<Input, String> {
        let workers = self.progress.pc_workers;
        self.progress.pc_workers = workers.saturating_sub(reserved).max(1);
        let choice = self.decide(obs, garbage, true);
        self.progress.pc_workers = workers;
        choice
    }
    pub fn decide(
        &mut self,
        mut obs: Observation,
        garbage: u64,
        meter_known: bool,
    ) -> Result<Input, String> {
        // Count expanded parents across both searches. Expert work is separate.
        let workers = self.progress.pc_workers.max(1);
        let unit = if self.policy.exploration.enabled() {
            "search_parents"
        } else {
            "beam_parents"
        };
        let meter_known = self.project(&mut obs, meter_known);
        if let Some(choice) = &self.pending
            && self.has_proposal(&obs, garbage, meter_known)
        {
            // Preserve byte-for-byte idempotence on identical suggestions.
            // Publish the hit with the next new proposal or confirmation.
            self.interval.sample(unit, workers, 0, None, true);
            return Ok(choice.input.clone());
        }
        self.invalidate();
        self.explorer.pause();
        let start = (!cfg!(target_arch = "wasm32")).then(std::time::Instant::now);
        let mut choice = search::configured::choose(
            &self.policy,
            &self.weights,
            &self.progress,
            &obs,
            garbage,
            meter_known,
            &mut self.explorer,
        )?;
        // Published work includes completed pondering. The foreground clock
        // alone cannot give a meaningful expansion rate for those parents.
        let elapsed = start.map(|t| t.elapsed().as_micros() as u64);
        let elapsed = if self.policy.exploration.background
            && choice.trace["exploration"]["background"] == "ready"
        {
            choice.trace["exploration"]["foreground_us"] = json!(elapsed);
            None
        } else {
            elapsed
        };
        choice.trace["interval"] =
            self.interval
                .sample(unit, workers, choice.expansions, elapsed, false);
        let me = &obs.me;
        let incoming = meter_known.then(|| {
            u64::from(me.due())
                + me.delayed
                    .iter()
                    .map(|&(lines, _)| u64::from(lines))
                    .sum::<u64>()
        });
        let request = self.policy.binding().request(
            self.progress.locks as u64 + 1,
            &me.board,
            &me.queue,
            me.held,
            incoming,
            obs.opponent.is_some(),
        );
        let input = choice.input.clone();
        choice.trace["turn"] = json!(Proposal {
            request,
            source: choice.source,
            command: Some(input.command()),
            depth: choice.depth,
            expired: choice.expired,
        });
        if self.policy.exploration.ponder && self.policy.offline {
            let command = choice.canonical.clone().unwrap_or_else(|| input.command());
            self.explorer.ponder(
                &command,
                self.progress.pc_workers,
                &mut choice.trace["exploration"],
            );
        }
        self.pending_view = Some((obs, garbage, meter_known));
        self.pending = Some(choice);
        Ok(input)
    }

    pub fn matches(&self, input: &str) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|p| p.canonical.as_deref() == Some(input) || p.input.command() == input)
    }
    pub fn trace(&self) -> Option<&Value> {
        self.pending.as_ref().map(|p| &p.trace)
    }

    // Only an actual lock advances the opening or starts another PC cycle.
    // A different frontend move cannot inherit the previous proposal.
    pub fn confirm(&mut self, matched: bool, pc: bool, rise: u32) -> Option<Value> {
        let p = &mut self.progress;
        let mut choice = self.pending.take();
        if self.policy.exploration.enabled() {
            if let Some(c) = choice.as_ref().filter(|_| matched && rise == 0) {
                if let Some(cmd) = &c.canonical {
                    self.explorer.confirm(cmd)
                } else {
                    self.explorer.confirm(&c.input.command())
                }
            } else {
                self.explorer.reset();
            }
        }
        self.pending_view = None;
        p.locks += 1;
        // Commit at most one public observation per actual lock. A confirmed
        // PC is a judge fact even if the host chose a different command.
        p.after_pc = pc && rise == 0;
        p.tracker = choice
            .as_mut()
            .and_then(|c| c.tracker.take())
            .unwrap_or_default();
        let carried = choice.as_ref().filter(|_| matched && rise == 0 && !pc);
        p.campaign = carried.and_then(|c| c.campaign.clone());
        p.pc_tail = carried.and_then(|c| c.pc_tail.clone());
        let previous = p.family;
        p.family = carried.and_then(|c| c.family);
        p.wide = carried.and_then(|c| c.wide);
        p.opening &= matched
            && (previous.is_none() || p.family.is_some())
            && !pc
            && rise == 0
            && p.locks < 14
            && (p.family.is_some() || p.wide.is_some() || p.locks < 10);
        // A carry into a full bag can spend up to 15 locks on DPC. Phase
        // cannot depend on whether the seat opted into the tactic.
        if pc || rise != 0 {
            p.carry_start =
                (pc && rise == 0 && p.phase_known && p.locks % 7 == 6).then_some(p.locks);
        } else if p.carry_start.is_some_and(|n| p.locks - n >= 15) {
            p.carry_start = None;
        }
        p.continuation =
            (pc && rise == 0) || p.carry_start.is_some() || (p.continuation && p.family.is_some());
        let interval = std::mem::take(&mut self.interval);
        choice.map(|mut c| {
            if let Some(report) = c.trace.get_mut("campaign") {
                report["confirmation"] = json!(if !matched {
                    "mismatch"
                } else if rise != 0 {
                    "rise"
                } else if pc {
                    "pc_reset"
                } else if p.campaign.is_some() {
                    "carried"
                } else {
                    "closed"
                });
            }
            c.trace["interval"] = interval.report();
            c.trace
        })
    }

    pub fn record(&mut self, time: u32, actual: &Input, locked: &arena::Lock) {
        let matched = self.pending.as_ref().is_some_and(|c| &c.input == actual);
        if let Some(mut trace) = self.confirm(matched, locked.pc, locked.rise) {
            trace["confirmation"] = json!(Confirmation::Locked {
                matched,
                event: self.events.len()
            });
            trace["action"] = json!(actual.command());
            trace["time_ms"] = json!(time);
            trace["lock"] = json!(self.progress.locks);
            trace["confirmed"] = json!({"raw":locked.raw,"sent":locked.sent,"rise":locked.rise,
                "lines":locked.lines,"dug":locked.dug,"pc":locked.pc,"combo":locked.combo});
            self.events.push(trace);
        }
    }
}
#[cfg(all(test, not(feature = "attack")))]
mod tests;
