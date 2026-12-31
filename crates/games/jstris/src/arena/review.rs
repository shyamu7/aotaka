//! Replay labels stay on the arena side. The predictor sees the same
//! truncated observation it would have seen at the original lock.
use super::*;
use crate::search::threat::{self, Alert};
use serde_json::{Value, json};

fn recorded(log: &str) -> Result<(u64, Clock, std::str::Lines<'_>), String> {
    verify(log, None)?;
    if log.contains(" forfeit ") {
        return Err("不分析弃权局".into());
    }
    let mut lines = log.lines();
    let (seed, clock) = Clock::parse(lines.next().ok_or("缺失回放头")?)?;
    Ok((seed, clock, lines))
}

pub(super) fn synchronized(log: &str) -> Result<(u64, Clock, std::str::Lines<'_>), String> {
    let record = recorded(log)?;
    if !record.1.synchronous() {
        return Err("要求同步完整对战".into());
    }
    Ok(record)
}

pub(super) fn recorded_actions(line: &str) -> [&str; 2] {
    let mut fields = line.split_whitespace().skip(1);
    // Already parsed and checked by verify().
    [fields.next().unwrap(), fields.next().unwrap()]
}

struct Note {
    at: u32,
    alert: Alert,
    pc: bool,
    rise: u32,
    risen_hole: Option<usize>,
    sent: u8,
    elapsed: u64,
    conditional: Option<threat::Conditional>,
    conditional_ns: u64,
    multi: bool,
}

fn observed_view(player: &Player, quarter_only: bool) -> View {
    let mut view = player.opponent_view();
    if quarter_only {
        view.rotations = moves::Rotations::Quarter;
    }
    view
}

/// Observe after each lock, then score on that player's next three locks.
/// Explicit wait events never fill a window. Include every positive, even a
/// PC absent from the screen, so misses cannot disappear from the report.
/// The quarter-only control restricts the observer, never replay validation.
pub fn pc_windows(log: &str, quarter_only: bool) -> Result<Value, String> {
    let (seed, clock, events) = recorded(log)?;
    let observed = if quarter_only { 0 } else { clock.half_turns };
    let mut players = clock.players(seed)?;
    let mut notes = [vec![], vec![]];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let now = players[0].next.min(players[1].next);
        let actions = recorded_actions(line);
        let locks = advance(&mut players, now, actions)?;
        for i in 0..2 {
            if actions[i] == "-" {
                continue;
            }
            let view = observed_view(&players[i], quarter_only);
            let start = (!cfg!(target_arch = "wasm32")).then(std::time::Instant::now);
            let alert = threat::scan(&view, true, None);
            let elapsed = start.map_or(0, |t| t.elapsed().as_nanos() as u64);
            let multi = alert.rise_possible && view.packets.len() + view.delayed.len() > 1;
            let conditional = if alert.rise_possible && !multi && !alert.clipped {
                threat::rising_pc(&view)
            } else {
                None
            };
            let conditional_ns = start.map_or(0, |t| t.elapsed().as_nanos() as u64) - elapsed;
            // Label *already risen* garbage for offline validation. An
            // insertion with different holes is not a one-packet witness.
            let rise = locks[i].rise;
            let risen_hole = (1..=8)
                .contains(&rise)
                .then(|| {
                    let mask = (1 << rise) - 1;
                    view.board.0.iter().position(|c| c & mask == 0)
                })
                .flatten();
            notes[i].push(Note {
                at: now,
                alert,
                pc: locks[i].pc,
                rise,
                risen_hole,
                sent: locks[i].sent,
                elapsed,
                conditional_ns,
                multi,
                conditional,
            });
        }
    }
    let sides = notes.map(|rows| {
        let mut events = vec![];
        let mut unknown = 0;
        let mut guard = 0;
        let mut scan_ns = 0;
        let mut checked_ns = 0;
        let mut conditional_ns = 0;
        let mut multi = 0;
        for (i, frame) in rows.windows(4).enumerate() {
            let alert = frame[0].alert;
            let next = &frame[1..];
            let truth = next.iter().position(|n| n.pc).map(|t| t + 1);
            let geometry = alert.clipped || alert.target.is_some();
            unknown += usize::from(alert.clipped);
            guard += usize::from(geometry || alert.rise_possible);
            scan_ns += frame[0].elapsed;
            conditional_ns += frame[0].conditional_ns;
            multi += usize::from(frame[0].multi);
            if alert.checked {
                checked_ns += frame[0].elapsed;
            }
            if geometry || truth.is_some() || frame[0].conditional.is_some() {
                let risen_hole = truth.and_then(|k| {
                    let mut risen = next[..k].iter().filter(|n| n.rise != 0);
                    let hole = risen.next()?.risen_hole?;
                    risen.next().is_none().then_some(hole)
                });
                let lead = |k: usize| next[k - 1].at - frame[0].at;
                let conditional = frame[0].conditional.as_ref().map(|c| {
                    json!({"target":c.lock,"rise":c.rise,"lead_ms":lead(c.lock),
                        "holes":c.holes,"same_prefix_holes":c.same_prefix_holes,"nodes":c.nodes})
                });
                events.push(json!({
                    "after": i+1, "at_ms":frame[0].at, "signal":alert.report(),
                    "scan_ns":frame[0].elapsed,
                    "lead_ms":alert.target.map(lead),"actual_lead_ms":truth.map(lead),
                    "actual":truth, "sent":truth.map(|k| next[k-1].sent),
                    "conditional":conditional,
                    "rise_lines":truth.map(|k|next[..k].iter().map(|n|n.rise).sum::<u32>()),
                    "risen_hole":risen_hole,
                    "prior_rise":truth.is_some_and(|k| next[..k].iter().any(|n| n.rise>0)),
                }));
            }
        }
        json!({"locks":rows.len(), "windows":rows.len().saturating_sub(3),
            "pcs":rows.iter().filter(|n| n.pc).count(), "unknown":unknown,
            "conservative":guard, "scan_ns":scan_ns, "checked_ns":checked_ns,
            "conditional_ns":conditional_ns,"multi_pending":multi,"events":events})
    });
    Ok(
        json!({"seed":seed,"periods":clock.periods_ms(),"phase_ms":clock.phase,
              "half_turns":clock.half_turns,"observed_half_turns":observed,"sides":sides}),
    )
}

mod branch;
mod position;
pub use position::tbp_position;
mod pressure;
pub use pressure::pressure_windows;
pub(super) mod rotations;
pub use rotations::rotation_windows;
mod singles;
pub use singles::single_windows;

fn actionable(me: &Player, enemy: &Player, quarter_only: bool) -> Option<(usize, u8)> {
    let other = observed_view(enemy, quarter_only);
    let clock = threat::Schedule::new(me.cadence, other.cadence, Some(enemy.next - me.next));
    clock.actionable(Some(threat::scan(&other, true, None)))
}

/// Unlike pc_windows, observe just before *our* turn. A new packet between
/// enemy locks can invalidate a warning. Multiple warnings can also refer to
/// one attack. Keep the two event streams separate until post-game analysis.
/// The observer is 1 for P1 and 2 for P2. Keep both clocks and streams in
/// replay order even when P2 is observing P1.
pub fn response_windows(log: &str, observer: usize, quarter_only: bool) -> Result<Value, String> {
    if !(1..=2).contains(&observer) {
        return Err("观察席只能为 1 或 2".into());
    }
    let me = observer - 1;
    let enemy = 1 - me;
    let (seed, clock, events) = recorded(log)?;
    let mut pair = clock.players(seed)?;
    let mut warnings = vec![];
    let mut pcs = vec![];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let now = pair[0].next.min(pair[1].next);
        if pair[me].next == now
            && let Some((k, net)) = actionable(&pair[me], &pair[enemy], quarter_only)
        {
            warnings.push(json!({"turn":pair[me].locks + 1, "now":now, "k":k,
                "enemy_turn":pair[enemy].locks + k as u32, "net":net}));
        }
        let locks = advance(&mut pair, now, recorded_actions(line))?;
        if locks[enemy].pc {
            pcs.push(
                json!({"enemy_turn":pair[enemy].locks, "now":now, "sent":locks[enemy].sent,
                "ours_at_receipt":pair[me].locks}),
            );
        }
    }
    Ok(
        json!({"seed":seed, "periods":clock.periods_ms(), "phase_ms":clock.phase,
        "mode":"responses", "warnings":warnings, "pcs":pcs,
        "observer":observer, "quarter_only":quarter_only,
        "enemy_180":!quarter_only && clock.rotations(enemy) == moves::Rotations::Jstris180,
        "our_locks":pair[me].locks, "dead":pair[me].dead,"enemy_locks":pair[enemy].locks}),
    )
}

fn height(b: &Board) -> u32 {
    b.0.iter().map(|c| 64 - c.leading_zeros()).max().unwrap()
}

fn ready_double(v: &View, rotations: moves::Rotations) -> bool {
    let t = crate::Piece::T;
    let ready = v.queue[0] == t || v.held.unwrap_or(v.queue[1]) == t;
    let two = v.queue.iter().filter(|&&p| p == t).count() + usize::from(v.held == Some(t)) >= 2;
    ready
        && two
        && rotations.generate(&v.board, t).iter().any(|m| {
            let mut board = v.board;
            m.spin == crate::Spin::Full && board.lock(m) == 2
        })
}

fn visible(v: View) -> Value {
    json!({"cols":v.board.0, "queue":format!("{:?}",v.queue), "hold":v.held.map(|h|format!("{h:?}")),
        "streak":v.chain.streak, "b2b":v.chain.b2b, "period":v.cadence.millis(),
        "lock_index":v.cadence.locks()+1,
        "due":v.packets, "delayed":v.delayed,
        "bag":v.bag.draws().map(|p|format!("{p:?}")).collect::<String>()})
}

fn first_lock(first: &Lock) -> Value {
    json!({"lines":first.lines,"dry":first.dry_single(),"dug":first.dug,"spin":first.spin.map(|s|format!("{s:?}")),
           "sent":first.sent,"attack":first.raw,"rise":first.rise})
}

fn decide(pair: &[Player; 2], style: Style, probe: &str) -> Result<(String, Value), String> {
    let mut p = Planner::new(style, Default::default());
    p.turns = pair[0].locks as usize;
    p.width_override = (probe == "wide").then_some(192);
    p.avoid_dry_root = probe == "skip";
    p.trace = Some(vec![]);
    let start = (!cfg!(target_arch = "wasm32")).then(std::time::Instant::now);
    let action = p.choose_at(
        pair[0].view(true),
        Some(pair[1].opponent_view()),
        Some(pair[1].next - pair[0].next),
        None,
    )?;
    let elapsed = start.map(|t| t.elapsed().as_micros());
    let first = pair[0].clone().lock(pair[0].next, &action)?;
    let details = json!({"action":action,"width":p.width_sum,"nodes":p.info.0,"depth":p.info.1,
      "first":first_lock(&first),
      "setup":p.setup, "route":p.route.report(),"enemy":p.last_threat,"alert":p.alert_report(),
      "instrumented_us":elapsed,"trace":p.trace});
    Ok((action, details))
}

struct Case<'a> {
    seed: u64,
    probe_first_t: bool,
    flips: Option<rotations::Probe>,
    pair: [Player; 2],
    actions: [&'a str; 2],
    kind: &'static str,
    rank: u32,
    frame: usize,
}

impl Case<'_> {
    fn run(
        &self,
        styles: [Style; 2],
        options: &[(&str, Style)],
        span: u32,
        samples: u32,
        frames: &[&str],
        availability: &mut std::collections::BTreeMap<String, usize>,
    ) -> Result<Option<Value>, String> {
        let (original, base) = decide(&self.pair, styles[0], "original")?;
        // A trace from another build, budget or policy is not a matched
        // denominator. Fail closed rather than relabelling it as a control.
        if original != self.actions[0] {
            return Err(format!(
                "第 {} 手与指定的基准策略不符",
                self.pair[0].locks + 1
            ));
        }
        // The other seat may also lock now. Its action is fixed in every
        // fork, so check its provenance even for a one-lock or terminal case.
        if self.pair[1].next == self.pair[0].next {
            let [me, enemy] = &self.pair;
            let mut opponent = Planner::new(styles[1], Default::default());
            opponent.turns = enemy.locks as usize;
            if opponent.choose_at(enemy.view(true), Some(me.opponent_view()), Some(0), None)?
                != self.actions[1]
            {
                return Err(format!("第 {} 手同步的 P2 与指定策略不符", enemy.locks + 1));
            }
        }
        let mut choices = vec![("original", original, base)];
        if options.is_empty() {
            let data = &choices[0].2;
            let leaf = data["trace"].as_array().and_then(|l| l.last());
            if let Some(leaf) = leaf.filter(|_| self.probe_first_t) {
                if let Some(action) = leaf["first_t_double"]["action"].as_str() {
                    *availability.entry("first_t_double".into()).or_default() += 1;
                    let mut detail = leaf["first_t_double"].clone();
                    detail["instrumented_us"] = data["instrumented_us"].clone();
                    choices.push(("first_t_double", action.to_owned(), detail));
                }
            } else if let Some(leaf) = leaf {
                let known = leaf["doubles"].as_object().unwrap();
                for key in known.keys() {
                    *availability.entry(key.clone()).or_default() += 1;
                }
                if known.contains_key("now") && known.contains_key("wait") {
                    *availability.entry("both".into()).or_default() += 1;
                }
                if known.contains_key("now") && known.contains_key("wait_two") {
                    *availability.entry("both_two".into()).or_default() += 1;
                }
                let mut plans = vec![];
                for key in ["now", "wait", "wait_two"] {
                    if let Some(plan) = known.get(key) {
                        let mut detail = plan.clone();
                        detail["instrumented_us"] = data["instrumented_us"].clone();
                        plans.push((key, plan["action"].as_str().unwrap().to_string(), detail));
                    }
                }
                choices.extend(plans);
            } else {
                *availability.entry("bypass".into()).or_default() += 1;
            }
        }
        for &(name, style) in options {
            if let Some(action) = name.strip_prefix("input=") {
                // Unlike a new strategy, this is a single fixed intervention.
                // No extra rotations or hidden future are supplied to the player.
                let mut me = self.pair[0].clone();
                if action.contains('F') && me.rotations == moves::Rotations::Quarter {
                    return Err("该席位没有半转权限".into());
                }
                let lock = me.lock(me.next, action)?;
                let detail = json!({"action":action,"forced":true,"first":first_lock(&lock)});
                choices.push(("input", action.to_owned(), detail));
            } else {
                let (action, detail) = decide(&self.pair, style, name)?;
                choices.push((name, action, detail));
            }
        }
        if let Some(f) = &self.flips {
            for (name, action, detail) in &f.alternatives {
                *availability.entry(name.clone()).or_default() += 1;
                choices.push((name, action.clone(), detail.clone()));
            }
        }
        if choices.iter().all(|c| c.1 == self.actions[0]) {
            return Ok(None);
        }
        for (_, action, detail) in choices.iter_mut().skip(1) {
            if action != self.actions[0]
                && rotations::same_placement(&self.pair[0], self.actions[0], action)
            {
                detail["same_as_original"] = json!(true);
            }
        }
        let mut runs = vec![];
        for j in 0..=samples {
            let pair = branch::alternate(&self.pair, self.seed, j);
            let mut results = serde_json::Map::new();
            let mut actions = std::collections::HashMap::new();
            for (name, a, _) in &choices {
                let report = if let Some(previous) = actions.get(a) {
                    Value::clone(previous)
                } else {
                    let r = branch::simulate(pair.clone(), [a, self.actions[1]], styles, span)?;
                    if *name == "original" && j == 0 {
                        // Validate the entire reopened prefix only after both
                        // planners have finished. No future action is an input.
                        for (i, entry) in r["trace"].as_array().unwrap().iter().enumerate() {
                            let Some(line) = frames.get(self.frame + i) else {
                                return Err("复算超出原局".into());
                            };
                            let mut words = line.split_whitespace();
                            let t = words.next().unwrap().parse::<u32>().unwrap();
                            let expected = json!([t, words.next().unwrap(), words.next().unwrap()]);
                            if *entry != expected {
                                return Err(format!(
                                    "第 {} 手对照分支在 {}ms 与回放不一致",
                                    self.pair[0].locks + 1,
                                    t
                                ));
                            }
                        }
                    }
                    actions.insert(a, r.clone());
                    r
                };
                results.insert((*name).to_owned(), report);
            }
            runs.push(results);
        }
        let [me, enemy] = &self.pair;
        let info: serde_json::Map<_, _> = choices
            .into_iter()
            .map(|(name, _, v)| (name.to_string(), v))
            .collect();
        Ok(Some(
            json!({"kind":self.kind, "turn":me.locks+1,"now":me.next,
            "offset":enemy.next-me.next,"me":visible(me.view(true)),
            "opponent":visible(enemy.opponent_view()),"choices":info,"runs":runs}),
        ))
    }
}

/// On PC probes, examine every actionable alert. On wider-search probes,
/// take two high-exposure samples per stratum before computing alternatives.
/// Each output includes both wins and harms. Only live positions are sampled.
pub fn rematches(
    log: &str,
    styles: [Style; 2],
    mode: &str,
    span: u32,
    samples: u32,
    turn: Option<u32>,
) -> Result<Value, String> {
    if !(1..=360).contains(&span) || samples > 32 || turn == Some(0) {
        return Err("复盘窗口 1–360 手，额外样本 0–32，手数从 1 开始".into());
    }
    let options = match mode {
        "alerts" => vec![
            ("rush", Style::PcRush),
            ("guard", Style::PcGuard),
            ("forecast", Style::PcForecast),
        ],
        "doubles" | "t-singles" | "t-setup" => vec![],
        "flips" if styles[0] == Style::Spin => vec![("spin-180", Style::Spin180)],
        "flips" if styles[0] == Style::Spin180 => vec![("spin", Style::Spin)],
        "flips" => return Err("180° 落点实验须以 spin 或 spin-180 为 P1 基线".into()),
        "singles" if styles[0] == Style::Spin => vec![
            ("skip", styles[0]),
            ("clean", Style::SpinClean),
            ("ren", Style::SpinRen),
            ("flow", Style::SpinFlow),
        ],
        // In a half-turn game, comparing against the quarter-only
        // scoring variants would change the action set as well.
        "singles" if styles[0].rotations() == crate::moves::Rotations::Jstris180 => {
            vec![("skip", styles[0])]
        }
        "singles" => return Err("单消实验须以 spin 或 spin-180 系列为 P1 基线".into()),
        "original" => return Err("original 为保留的对照名称".into()),
        "wide" => vec![("wide", styles[0])],
        name if name.starts_with("input=") => {
            if turn.is_none() {
                return Err("单步换招必须指定 P1 的手数".into());
            }
            vec![(name, styles[0])]
        }
        name => vec![(name, name.parse()?)],
    };
    let (seed, clock, events) = recorded(log)?;
    clock.check_styles(styles)?;
    let mut pair = clock.players(seed)?;
    let mut selected = std::collections::BTreeMap::<_, Vec<Case>>::new();
    let frames = events
        .take_while(|l| !l.starts_with("end "))
        .collect::<Vec<_>>();
    let probe_first_t = matches!(mode, "t-singles" | "t-setup");
    let single_labels = (mode == "singles" || probe_first_t)
        .then(|| singles::strata(pair.clone(), &frames, mode))
        .transpose()?;
    for (frame, &line) in frames.iter().enumerate() {
        let now = pair[0].next.min(pair[1].next);
        let actions = recorded_actions(line);
        if pair[0].next == now && turn.is_none_or(|t| t == pair[0].locks + 1) {
            let me = &pair[0];
            let v = me.view(true);
            let pending = me.meter.pending();
            let peak = height(&v.board);
            let risk = peak + pending;
            let flips = if mode == "flips" {
                rotations::clear_probe(me)?
            } else {
                None
            };
            let kind = if mode == "flips" {
                flips.as_ref().map(|f| f.kind)
            } else if probe_first_t
                && v.held != Some(crate::Piece::T)
                && !v.queue.contains(&crate::Piece::T)
            {
                None
            } else if let Some(labels) = &single_labels {
                labels.get(&(me.locks + 1)).copied()
            } else if mode == "alerts" {
                actionable(&pair[0], &pair[1], false).map(|_| "pc")
            } else if mode == "doubles" {
                ready_double(&v, clock.rotations(0)).then_some(if risk >= 13 {
                    "high"
                } else if pending > 0 {
                    "packet"
                } else {
                    "clear"
                })
            } else if v.chain.streak >= 3 {
                Some("combo")
            } else if peak >= 12 {
                Some("high")
            } else if pending >= 4 {
                Some("packet")
            } else if pending > 0 {
                Some("small")
            } else {
                Some("other")
            };
            if let Some(kind) = kind {
                let all = probe_first_t
                    || matches!(mode, "alerts" | "doubles" | "flips")
                    || mode == "singles" && matches!(kind, "quiet" | "other");
                let limit = if mode == "singles" { 1 } else { 2 };
                let keep = selected.entry(kind).or_default();
                let rank = risk * 100 + v.chain.streak.min(99);
                if all || keep.len() < limit || rank > keep.last().unwrap().rank {
                    keep.push(Case {
                        seed,
                        probe_first_t,
                        flips,
                        pair: pair.clone(),
                        actions,
                        kind,
                        rank,
                        frame,
                    });
                    if !all {
                        keep.sort_by_key(|s| std::cmp::Reverse(s.rank));
                        keep.truncate(limit);
                    }
                }
            }
        }
        advance(&mut pair, now, actions)?;
    }
    if turn.is_some_and(|t| t > pair[0].locks) {
        return Err("指定落块超出对局".into());
    }
    let mut cases = vec![];
    let mut availability = std::collections::BTreeMap::new();
    let mut counts = serde_json::Map::new();
    for (kind, subset) in selected {
        counts.insert(kind.to_string(), json!(subset.len()));
        for item in subset {
            if let Some(case) =
                item.run(styles, &options, span, samples, &frames, &mut availability)?
            {
                cases.push(case);
            }
        }
    }
    let strategies: Vec<_> = match mode {
        "doubles" => vec!["now", "wait", "wait_two"],
        "flips" => vec![options[0].0, "flip"],
        "t-singles" | "t-setup" => vec!["first_t_double"],
        name if name.starts_with("input=") => vec!["input"],
        _ => options.iter().map(|o| o.0).collect(),
    };
    Ok(
        json!({"seed":seed,"periods":clock.periods_ms(),"phase_ms":clock.phase,
          "styles":styles.map(|s|format!("{s:?}")), "sampling":"supply-v2",
          "mode":mode,"span":span,"extra_samples":samples,"checked":counts,"cases":cases,
          "available":availability,"strategies":strategies}),
    )
}

#[cfg(test)]
pub(super) mod tests;
