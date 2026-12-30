//! Action records include unfinished inputs at a frame cutoff. Only actions,
//! observations, settlements and the summary are replay evidence. Timing and
//! candidate diagnostics are annotations, not part of the physical proof.
mod recover;
pub use recover::recover;
mod routes;
pub(crate) mod settings;
mod timeline;
use crate::{
    Packet,
    battle::{self, Event, Input, Match, Observation, Stop},
    planner::{Decision, Turn},
    rival::Rival,
    solo::bags,
};
use aotaka_engine::{
    Bot,
    turn::{Confirmation, Proposal, Source},
};
pub(crate) use routes::{Routes, plan_step};
use serde_json::{Value, json};
pub use settings::Settings;
use std::time::{Duration, Instant};
pub use timeline::timeline;

const S1_FORMAT: &str = "s1-local-v1";
const CONFIGURED: &str = "tetrio-local-v3";
const LEGACY: &str = "s2-local-v1";
const FORMAT: &str = "s2-local-v2";
struct Fork<'a> {
    pub log: &'a Value,
    pub index: usize,
    pub action: &'a str,
    pub frame: u32,
}

fn prefix(hold: bool) -> char {
    if hold { 'S' } else { 'P' }
}
pub(crate) fn command(hold: bool, path: &str) -> String {
    format!("{}{path}", prefix(hold))
}
pub(crate) fn matches_command(command: &str, hold: bool, path: &str) -> bool {
    command.strip_prefix(prefix(hold)) == Some(path)
}
fn decode(code: &str) -> Result<Input, String> {
    let hold = match code.as_bytes().first() {
        Some(b'S') => true,
        Some(b'P') => false,
        _ => return Err("expected a P or S command".into()),
    };
    Ok(Input {
        hold,
        path: code[1..].into(),
    })
}
fn packets<'a>(ps: impl Iterator<Item = &'a Packet>) -> Vec<[u64; 3]> {
    ps.map(|p| [u64::from(p.frame), u64::from(p.index), p.lines])
        .collect()
}
fn action(o: &Observation<'_>, input: Option<&Input>, cfg: &Settings) -> Value {
    let p = o.position;
    let e = o.opponent;
    let opponent = (!cfg.blind_at(o.side)).then(|| {
        json!({"board":e.board.0,"b2b":e.b2b,"combo":e.combo,"pending":e.pending,
        "locks":e.locks,"frame":e.last_frame,"interval":e.last_interval})
    });
    json!({"side":o.side,"start":p.frame,"ply":p.locks()+1,
        "visible":o.visible.iter().map(|p|format!("{p:?}")).collect::<String>(),
        "held":p.hold.map(|p|format!("{p:?}")),"board":p.field.board.0,"garbage":p.field.garbage,
        "b2b":p.b2b(),"incoming":cfg.meter_at(o.side).then(|| packets(p.incoming())),"opponent":opponent,
        "input":input.map(|m|command(m.hold,&m.path))})
}

fn event(e: &Event) -> Value {
    let t = &e.turn;
    let l = &t.landing.lock;
    let out = &t.outcome;
    json!({"frame":t.frame,"side":e.side,"piece":format!("{:?}",t.piece),
        "input":command(t.hold,&t.landing.path),"cells":t.landing.cells,
        "spin":format!("{:?}",l.spin()),"lines":l.lines,"dig":l.garbage_lines,"pc":l.perfect_clear,
        "b2b":out.b2b,"combo":out.combo,"raw":out.raw,"extra":out.extra_cancelled,
        "cancelled":out.cancelled,"crossed":out.crossed,"sent":out.sent,
        "risen":packets(out.risen.iter()),"released":out.released,
        "board":e.field.board.0,"garbage":e.field.garbage})
}

fn outcome(game: &Match) -> &'static str {
    match game.stopped {
        [Some(Stop::Limit), Some(Stop::Limit)] => "limit",
        [Some(Stop::NoPlan), _] | [_, Some(Stop::NoPlan)] => "no_plan",
        [Some(_), Some(_)] => "double_ko",
        [Some(_), None] => "p2",
        [None, Some(_)] => "p1",
        _ => unreachable!(),
    }
}

fn summary(game: &Match, cfg: &Settings) -> Value {
    let sides = [0, 1].map(|i| {
        let turns: Vec<&Turn> = game
            .events
            .iter()
            .filter(|e| e.side == i)
            .map(|e| &e.turn)
            .collect();
        let sum = |f: fn(&Turn) -> u64| turns.iter().map(|t| f(t)).sum::<u64>();
        let pace = cfg.configs[i].pace;
        let (mut early, mut late, mut forced) = (0, 0, 0);
        let (mut lag, mut max_lag, mut recoveries) = (0, 0, 0);
        let mut last = 0;
        for (n, t) in turns.iter().enumerate() {
            if let Some(target) = pace.target(n as u64, last) {
                early += usize::from(t.frame < target);
                late += usize::from(t.frame > target);
                recoveries += usize::from(lag > 0 && t.frame <= target);
                lag = t.frame.saturating_sub(target);
                max_lag = max_lag.max(lag);
            }
            forced += usize::from(!t.landing.path.ends_with('H'));
            last = t.frame;
        }
        let actual = 60.0 * turns.len() as f64 / f64::from(game.frame.max(1));
        let mut side = json!({
            "style": cfg.names[i], "locks": turns.len(),
            "stop": game.stopped[i].map(|s| format!("{s:?}")),
            "target_pps": pace.pps(), "pps": (actual * 1_000_000.0).round() / 1_000_000.0,
            "early": early, "late": late, "forced": forced,
            "raw": sum(|t| t.outcome.raw.iter().sum()),
            "sent": sum(|t| t.outcome.sent.iter().sum()),
            "cancelled": sum(|t| t.outcome.cancelled),
            "extra": sum(|t| t.outcome.extra_cancelled),
            "crossed": sum(|t| t.outcome.crossed),
            "released": sum(|t| t.outcome.released),
            "risen": sum(|t| t.outcome.risen.iter().map(|p|p.lines).sum()),
            "unspent": turns.last().map_or(0, |t| t.outcome.charge())
        });
        if pace.is_average() {
            side["recoveries"] = json!(recoveries);
            side["max_lag"] = json!(max_lag);
        }
        side
    });
    json!({"seed":cfg.seed,"frames":game.frame,"result":outcome(game),"sides":sides})
}

fn decide(
    cfg: &Settings,
    obs: &Observation<'_>,
    routes: bool,
    reserved: usize,
    state: &mut crate::configured::SeatState,
) -> Result<(Option<Input>, Value), String> {
    let i = obs.side;
    let mut search = cfg.configs[i];
    search.workers = search.workers.saturating_sub(reserved).max(1);
    let mut trace = routes.then(Routes::default);
    let start = Instant::now();
    if let Some(p) = &cfg.policies {
        search.deadline = p[i].search.deadline(start)?;
        let (mut result, request, work) = crate::configured::decide_with_state(
            &p[i],
            *obs,
            search,
            cfg.modes[i],
            trace.as_mut(),
            state,
        );
        let micros = start.elapsed().as_micros() as u64;
        let mut info = diagnostics(&result, micros);
        // Both seasons issue exactly one suggestion at spawn and wait
        // for its lock. Include every width pass, not just the winner.
        info["interval"] = aotaka_engine::debug::Interval::default().sample(
            if p[i].exploration.enabled() {
                "search_parents"
            } else {
                "beam_parents"
            },
            search.workers,
            work["expansions"].as_u64().unwrap(),
            Some(micros),
            false,
        );
        info["policy"] = result.policy_report();
        if let Some(trace) = result.training_report(work["exhausted"] == true) {
            info["policy"]["training"] = trace;
        }
        if let Some(trace) = result.decision_report() {
            info["decision"] = trace.clone();
        }
        info["work"] = work;
        if let Some(evaluation) = result.evaluation_report() {
            info["evaluation"] = evaluation.clone();
        }
        let source = match (&result.input, result.depth, result.fallback) {
            (None, _, _) => Source::NoPlan,
            (_, 0, _) => Source::HardDrop,
            (_, _, true) => Source::ReducedSearch,
            _ => Source::Search,
        };
        info["turn"] = json!(Proposal {
            request,
            command: result.input.as_ref().map(|m| command(m.hold, &m.path)),
            source,
            expired: result.expired,
            depth: result.depth,
        });
        if let Some(trace) = trace {
            info["routes"] = trace.report()
        }
        return Ok((result.input.take(), info));
    }
    if cfg.budget > 0 {
        search.deadline = Some(start + Duration::from_micros(cfg.budget));
    }
    let (mut bot, budget) = search.split(cfg.modes[i], cfg.blind);
    let decision = if let Some(observer) = trace.as_mut() {
        bot.inspect(*obs, budget, Some(observer))?
    } else {
        bot.decide(*obs, budget)?
    };
    let micros = start.elapsed().as_micros() as u64;
    let mut info = diagnostics(&decision.analysis, micros);
    if let Some(trace) = trace {
        info["routes"] = trace.report();
    }
    Ok((decision.plan, info))
}

fn diagnostics(d: &Decision, micros: u64) -> Value {
    let alternatives: Vec<_> = d
        .alternatives
        .iter()
        .map(|a| {
            let t = &a.first;
            json!({
                "input": command(t.hold, &t.landing.path), "score": a.score, "gain": a.gain,
                "center": t.landing.after.board.0[3..=6].iter().map(|c| 64 - c.leading_zeros()).max(),
                "pressure": a.pressure, "released": t.outcome.released, "charge": t.outcome.charge(),
                "dig": t.landing.lock.garbage_lines, "lines": t.landing.lock.lines,
                "sent": t.outcome.sent.iter().sum::<u64>(), "cancelled": t.outcome.cancelled,
            })
        })
        .collect();
    json!({
        "us": micros, "expired": d.expired, "fallback": d.fallback, "depth": d.depth,
        "planned_width": d.planned_width, "planned_depth": d.planned_depth,
        "expanded": d.expanded, "generated": d.generated, "kept": d.kept,
        "release_by_lines": d.release_by_lines,
        "retained_release_by_lines": d.retained_release_by_lines,
        "reply_frames": d.reply_frames, "cadence_fitted": d.cadence_fitted,
        "selected": d.selected, "alternatives": alternatives,
    })
}

pub fn play(cfg: &Settings, path: Option<&str>, root: Option<&str>) -> Result<Value, String> {
    record(cfg, None, path, root)
}

fn record(
    cfg: &Settings,
    fork: Option<Fork<'_>>,
    path: Option<&str>,
    root: Option<&str>,
) -> Result<Value, String> {
    cfg.check_resources()?;
    if root.is_some() && path.is_none() {
        return Err("--rival-root requires --rival".into());
    }
    let mut rival = match (cfg.names.iter().position(|s| s == "tbp"), path) {
        (None, None) => None,
        (None, Some(_)) => return Err("--rival requires one tbp seat".into()),
        (Some(_), None) => {
            return Err("a live tbp seat requires an explicit --rival for this command".into());
        }
        (Some(i), Some(path)) => {
            if cfg.names[1 - i] == "tbp" {
                return Err("expected only one tbp seat".into());
            }
            Some(Rival::launch_for_season(
                path,
                root,
                cfg.configs[i],
                cfg.budget,
                cfg.blind,
                cfg.season(),
            )?)
        }
    };
    let mut actions = vec![];
    let mut diagnostics = vec![];
    let mut turn_ids = vec![];
    let mut states = [
        crate::configured::SeatState::default(),
        crate::configured::SeatState::default(),
    ];
    let mut replaced = false;
    let game = battle::simulate_season(
        cfg.season(),
        cfg.seed,
        cfg.limit,
        cfg.configs,
        cfg.future,
        |o, last| {
            states[o.side].explorer.confirm(o.position.locks(), last);
            states[o.side].campaign.confirm(o.position.locks(), last);
            let index = actions.len();
            let (input, detail) = if let Some(f) = &fork
                && o.position.frame <= f.frame
            {
                // Both decisions at the branch frame precede both new locks.
                // Preserve the other seat and any already-in-flight move.
                let original = read_action(f.log, index, &o, cfg)?;
                // Recreate only public observation history at the fork.
                if let Some(p) = &cfg.policies {
                    states[o.side].observe(&p[o.side], o);
                }
                if index == f.index && f.action != "same" {
                    replaced = true;
                    (Some(decode(f.action)?), Value::Null)
                } else {
                    replaced |= index == f.index;
                    (original, f.log["decisions"][index].clone())
                }
            } else if cfg.names[o.side] == "tbp" {
                rival
                    .as_mut()
                    .ok_or("missing TBP engine")?
                    .choose(&o)
                    .map_err(|e| {
                        format!(
                            "P{} ply {} frame {}: {e}",
                            o.side + 1,
                            o.position.locks() + 1,
                            o.position.frame
                        )
                    })?
            } else {
                decide(
                    cfg,
                    &o,
                    false,
                    states[1 - o.side].explorer.reserved(),
                    &mut states[o.side],
                )?
            };
            if cfg.policies.is_some() {
                turn_ids.push((o.side, o.position.locks() as usize));
            }
            actions.push(action(&o, input.as_ref(), cfg));
            diagnostics.push(detail);
            Ok(input)
        },
    )?;
    if fork.is_some() && !replaced {
        return Err("branch decision was not reached".into());
    }
    if cfg.policies.is_some() {
        confirm_turns(&turn_ids, &mut diagnostics, &game.events);
    }
    let events: Vec<_> = game.events.iter().map(event).collect();
    let first_bag = bags(cfg.seed, 7)
        .iter()
        .map(|p| format!("{p:?}"))
        .collect::<String>();
    let format = if cfg.policies.is_some() {
        CONFIGURED
    } else if cfg.season() == crate::Season::S1 {
        S1_FORMAT
    } else if cfg.configs[0].handling.legacy_fall {
        LEGACY
    } else {
        FORMAT
    };
    Ok(
        json!({"format":format,"settings":cfg.header(),"first_bag":first_bag,
        "actions":actions,"events":events,"summary":summary(&game,cfg),"decisions":diagnostics,
        "branch":fork.map(|f|json!({"index":f.index,"input":f.action,"frame":f.frame}))}),
    )
}

// Actions are ordered by decision frame, events by lock frame. A fork may
// reuse old suggestions but must never reuse their old settlement links.
fn confirm_turns(ids: &[(usize, usize)], details: &mut [Value], events: &[Event]) {
    let mut by_side = [Vec::new(), Vec::new()];
    for (index, event) in events.iter().enumerate() {
        by_side[event.side].push((index, &event.turn));
    }
    for (&(side, prior_locks), detail) in ids.iter().zip(details) {
        // Replaced actions have null details. Pre-contract records have no turn.
        if !detail["turn"].is_object() {
            continue;
        }
        let actual = by_side[side]
            .get(prior_locks)
            .map(|(index, t)| (command(t.hold, &t.landing.path), *index));
        let confirmation = Confirmation::resolve(
            detail["turn"]["command"].as_str(),
            actual.as_ref().map(|(cmd, index)| (cmd.as_str(), *index)),
        );
        detail["confirmation"] = json!(confirmation);
    }
}

fn read_action(
    log: &Value,
    index: usize,
    o: &Observation<'_>,
    cfg: &Settings,
) -> Result<Option<Input>, String> {
    let a = &log["actions"][index];
    let input = if a["input"].is_null() {
        None
    } else {
        Some(decode(a["input"].as_str().ok_or("invalid command")?)?)
    };
    if action(o, input.as_ref(), cfg) != *a {
        return Err(format!(
            "action {index} inconsistent at frame {}",
            o.position.frame
        ));
    }
    Ok(input)
}

/// The verifier consumes only recorded commands and the rule configuration.
/// It cannot infer why a player returned no plan or verify measured latency.
pub fn verify(log: &Value) -> Result<Replay<'_>, String> {
    let settings = verify_with(log, |_, _, _| Ok(()))?;
    Ok(Replay { log, settings })
}

/// Validated recording. Only explicit inspection or a fork may start a search.
pub struct Replay<'a> {
    log: &'a Value,
    settings: Settings,
}

fn verify_with(
    log: &Value,
    mut inspect: impl FnMut(&Settings, &Observation<'_>, Option<&Input>) -> Result<(), String>,
) -> Result<Settings, String> {
    if log["format"] != S1_FORMAT
        && log["format"] != FORMAT
        && log["format"] != LEGACY
        && log["format"] != CONFIGURED
    {
        return Err("unknown TETR.IO replay version".into());
    }
    let mut cfg = Settings::for_replay(&log["settings"])?;
    if cfg.policies.is_none() && (log["format"] == S1_FORMAT) != (cfg.season() == crate::Season::S1)
    {
        return Err("recording format disagrees with season".into());
    }
    if (log["format"] == CONFIGURED) != cfg.policies.is_some() {
        return Err("seat configuration does not match replay version".into());
    }
    for c in &mut cfg.configs {
        c.handling.legacy_fall = log["format"] == LEGACY;
    }
    if cfg.header() != log["settings"] {
        return Err("invalid TETR.IO header".into());
    }
    let mut count = 0;
    let game = battle::simulate_season(
        cfg.season(),
        cfg.seed,
        cfg.limit,
        cfg.configs,
        cfg.future,
        |o, _| {
            let m = read_action(log, count, &o, &cfg)?;
            inspect(&cfg, &o, m.as_ref())?;
            count += 1;
            Ok(m)
        },
    )?;
    if log["actions"].as_array().map(Vec::len) != Some(count) {
        return Err("unexpected action count".into());
    }
    // Check local consistency only. Proving the original input of a
    // "same" fork additionally requires comparing its parent record.
    let branch = &log["branch"];
    if !branch.is_null() || cfg.future.is_some() {
        let index = branch["index"]
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&i| i < count)
            .ok_or("invalid branch index")?;
        let a = &log["actions"][index];
        let input = branch["input"].as_str().ok_or("invalid branch input")?;
        if (input != "same" && input != a["input"])
            || branch["frame"] != a["start"]
            || cfg.future.is_some_and(|f| f.frame != branch["frame"])
        {
            return Err("branch does not match recorded action".into());
        }
    }
    for (i, e) in game.events.iter().enumerate() {
        if event(e) != log["events"][i] {
            return Err(format!(
                "settlement {i} inconsistent at frame {}",
                e.turn.frame
            ));
        }
    }
    if log["events"].as_array().map(Vec::len) != Some(game.events.len()) {
        return Err("unexpected event count".into());
    }
    if summary(&game, &cfg) != log["summary"] {
        return Err("summary mismatch".into());
    }
    if log["first_bag"]
        != bags(cfg.seed, 7)
            .iter()
            .map(|p| format!("{p:?}"))
            .collect::<String>()
    {
        return Err("first bag mismatch".into());
    }
    Ok(cfg)
}

impl Replay<'_> {
    pub fn fork(
        &self,
        index: usize,
        action: &str,
        window: Option<u32>,
        future: Option<u32>,
        path: Option<&str>,
        root: Option<&str>,
    ) -> Result<Value, String> {
        let mut cfg = self.settings.clone();
        if cfg.future.is_some() {
            return Err("fork the original record to resample again".into());
        }
        let frame = self.log["actions"][index]["start"]
            .as_u64()
            .ok_or("unknown decision")? as u32;
        if let Some(n) = window {
            if n == 0 {
                return Err("the fork window must be positive".into());
            }
            cfg.limit = cfg.limit.min(frame.saturating_add(n));
        }
        cfg.future = future.map(|seed| crate::battle::Future { frame, seed });
        record(
            &cfg,
            Some(Fork {
                log: self.log,
                index,
                action,
                frame,
            }),
            path,
            root,
        )
    }

    pub fn probe(
        &self,
        index: usize,
        width: usize,
        depth: Option<usize>,
        style: Option<&str>,
        routes: bool,
    ) -> Result<Value, String> {
        if !(1..=256).contains(&width) || depth.is_some_and(|d| !(1..=6).contains(&d)) {
            return Err("invalid TETR.IO probe budget".into());
        }
        let log = self.log;
        let cfg = &self.settings;
        cfg.check_resources()?;
        let mut wider = cfg.clone();
        wider.budget = 0;
        if let Some(seats) = &mut wider.policies {
            if style.is_some() {
                return Err("configured probe keeps the recorded seat policy".into());
            }
            for p in seats {
                p.search.budget_us = 0;
            }
        }
        let mut n = 0;
        let mut result = None;
        let mut states = [
            crate::configured::SeatState::default(),
            crate::configured::SeatState::default(),
        ];
        battle::simulate_season(
            cfg.season(),
            cfg.seed,
            cfg.limit,
            cfg.configs,
            cfg.future,
            |o, _| {
                let original = read_action(log, n, &o, cfg)?;
                if index == n {
                    wider.configs[o.side].width = width;
                    if let Some(depth) = depth {
                        wider.configs[o.side].depth = depth;
                    }
                    if let Some(name) = style {
                        if cfg.season() == crate::Season::S1 {
                            crate::configured::defaults(
                                name,
                                aotaka_engine::policy::Rules::TetrioS1,
                            )?;
                        }
                        let c = &mut wider.configs[o.side];
                        (c.policy, wider.modes[o.side], c.projection) = settings::strategy(name)?;
                    } else if cfg.names[o.side] == "tbp" {
                        return Err("probe needs an explicit local strategy for a tbp seat".into());
                    }
                    let (m, mut info) = decide(
                        &wider,
                        &o,
                        routes,
                        states[1 - o.side].explorer.reserved(),
                        &mut states[o.side],
                    )?;
                    info["input"] = json!(m.map(|i| command(i.hold, &i.path)));
                    result = Some(info);
                } else if index > n
                    && let Some(p) = &cfg.policies
                {
                    states[o.side].observe(&p[o.side], o);
                }
                n += 1;
                Ok(original)
            },
        )?;
        let mut result = result.ok_or("unknown decision")?;
        if routes {
            // Join only after the decision. A cutoff may leave this input in
            // flight. A probe with different settings may select another move.
            let a = &log["actions"][index];
            let ply = a["ply"].as_u64().ok_or("missing ply")? as usize;
            let event = log["events"]
                .as_array()
                .ok_or("missing events")?
                .iter()
                .filter(|e| e["side"] == a["side"])
                .nth(ply - 1);
            result["routes"]["recorded_lock"] = json!(event);
            result["routes"]["format"] = log["format"].clone();
        }
        Ok(result)
    }
}
