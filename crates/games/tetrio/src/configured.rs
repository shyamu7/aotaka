//! Explicit local seats. The same validated configuration drives play, projected
//! settlements and replay. A legacy style is expanded only when building defaults.
use crate::{
    battle::Observation,
    planner::{
        Decision, Pace, Policy as Evaluation, Projection, Search, SearchObserver, Selection,
    },
    record::{self, Settings, settings::strategy},
};
use aotaka_engine::policy::{Holes, Mode, Policy, Response, Rules, Visibility};
use aotaka_engine::turn::{Request, widths};
use serde_json::{Value, json};

/// Describes the local configured match, not an external room or legacy replay.
pub fn ruleset(season: crate::Season) -> Value {
    use crate::{Season, attack::S2, s1};
    let handling = Search::default().handling;
    let one = season == Season::S1;
    json!({
        "rules":if one {Rules::TetrioS1} else {Rules::TetrioS2},
        "motion":{"clock":"frames_60hz","rotation":"srs_plus","allow_180":handling.allow_180,
            "lock_delay":handling.lock_delay,"reset_limit":handling.reset_limit,
            "fixed_gravity_milli":one.then_some(s1::GRAVITY)},
        "spin":if one {"t_only"}else{"all_mini_plus"},
        "perfect_clear":{"mode":"add","lines":if one {s1::PERFECT_CLEAR}else{u64::from(S2.perfect_clear)}},
        "surge_threshold":(!one).then_some(S2.surge_threshold),
        "garbage":{"delay":crate::Assumptions::default().garbage_delay(season),
            "rise_cap":season.rise_cap(),"cross_cancel":!one,
            "opening_boost_locks":if one {0}else{crate::OPENER_LOCKS}}
    })
}

/// Stable family names, in the order of the planner's existing shape catalogue.
pub const OPENINGS: [&str; 8] = [
    "first-tsd",
    "first-tss",
    "first-triple",
    "second-tsd-1",
    "second-tsd-2",
    "second-tst-1",
    "second-tst-2",
    "second-tst-3",
];

fn parse(base: &str, rules: Rules) -> Result<(Evaluation, Selection, Projection), String> {
    if rules == Rules::Jstris {
        return Err("not a TETR.IO policy".into());
    }
    let (evaluation, mode, holes) = strategy(if base == "native" { "tactical" } else { base })?;
    if rules == Rules::TetrioS1
        && (holes != Projection::Frame || matches!(mode, Selection::Timing | Selection::Cadence))
    {
        return Err(format!("{base} requires S2 timing or hole forecasts"));
    }
    if rules == Rules::TetrioS1
        && (evaluation == Evaluation::Surge
            || matches!(
                mode,
                Selection::Lanes | Selection::Bank | Selection::Release | Selection::AllSpin
            ))
    {
        return Err(format!("{base} requires S2 Surge or non-T spin rules"));
    }
    Ok((evaluation, mode, holes))
}

/// Resolve a legacy style once, before overriding individual policy fields.
pub fn defaults(base: &str, rules: Rules) -> Result<Policy, String> {
    let (evaluation, mode, holes) = parse(base, rules)?;
    let mut p = Policy::new(rules);
    p.base = base.into();
    let tactical = matches!(
        evaluation,
        Evaluation::Free | Evaluation::Tactical | Evaluation::Triple
    );
    let state = |active| if active { Mode::Auto } else { Mode::Off };
    p.tactics.pc = state(tactical);
    p.tactics.combo = state(tactical);
    p.tactics.tspin = state(tactical || matches!(mode, Selection::Roof | Selection::AllSpin));
    p.tactics.opening = state(matches!(
        evaluation,
        Evaluation::Tactical | Evaluation::Triple
    ));
    p.tactics.four_wide = Mode::Off;
    p.tactics.dig = state(
        base == "native"
            || matches!(
                mode,
                Selection::Lanes
                    | Selection::Bank
                    | Selection::Release
                    | Selection::Dig
                    | Selection::Timing
                    | Selection::Cadence
            ),
    );
    p.pc.allow_opening = true;
    p.pc.allow_midgame = true;
    p.pc.allow_continuation = base != "native";
    p.opponent.response = match mode {
        Selection::Timing => Response::Timing,
        Selection::Cadence => Response::Cadence,
        _ => Response::Off,
    };
    if p.opponent.response != Response::Off {
        p.visibility = Visibility::Both;
        p.opponent.enabled = true;
    }
    p.forecast.holes = match holes {
        Projection::Frame => Holes::Frame,
        Projection::Sample => Holes::Sample,
        Projection::Median => Holes::Median,
    };
    p.forecast.revealed_first =
        rules == Rules::TetrioS1 || base == "native" || holes != Projection::Frame;
    Ok(p)
}

pub fn validate(p: &Policy) -> Result<(), String> {
    validate_record(p)?;
    for name in p.opening.allowed.iter().flatten() {
        if !OPENINGS.contains(&name.as_str())
            && !aotaka_engine::resources::FAMILIES.contains(&name.as_str())
        {
            return Err(format!("unknown TETR.IO opener {name}"));
        }
    }
    Ok(())
}

// Playback consumes only recorded inputs. Optional opener IDs are annotations,
// even on a machine where the corresponding library is unavailable.
pub(crate) fn validate_record(p: &Policy) -> Result<(), String> {
    p.validate()?;
    parse(&p.base, p.rules)?;
    if !(1..=256).contains(&p.search.width)
        || !(1..=6).contains(&p.search.depth)
        || p.search.budget_us > u64::from(u32::MAX)
    {
        return Err("TETR.IO expects width 1..256, depth 1..6, budget_us fitting u32".into());
    }
    for name in p.opening.allowed.iter().flatten() {
        if name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
        {
            return Err("invalid TETR.IO opener identifier".into());
        }
    }
    Ok(())
}

pub(crate) fn bind(p: &Policy, c: &mut Search) -> Result<Selection, String> {
    let (evaluation, mode, _) = parse(&p.base, p.rules)?;
    c.policy = evaluation;
    c.projection = match p.forecast.holes {
        Holes::Frame => Projection::Frame,
        Holes::Sample => Projection::Sample,
        Holes::Median => Projection::Median,
    };
    c.revealed_first = Some(p.forecast.revealed_first);
    c.width = p.search.width;
    c.depth = p.search.depth;
    if p.rules == Rules::TetrioS1 {
        // Explicit local input clock: fixed 0.02 G, 60 Hz, shared SRS+
        // reachability and 30-frame lock delay. No S2 gravity ramp.
        c.handling.fixed_gravity = Some(crate::s1::GRAVITY);
    }
    Ok(match mode {
        Selection::Timing | Selection::Cadence => Selection::Base, // bound separately
        Selection::Dig if !p.tactics.dig.enabled() => Selection::Base,
        _ => mode,
    })
}

pub fn play(
    seed: u32,
    limit: u32,
    policies: &[Policy; 2],
    pace: [Pace; 2],
    workers: usize,
) -> Result<Value, String> {
    play_against(seed, limit, policies, pace, workers, None)
}

pub fn play_against(
    seed: u32,
    limit: u32,
    policies: &[Policy; 2],
    pace: [Pace; 2],
    workers: usize,
    rival: Option<(usize, &str)>,
) -> Result<Value, String> {
    let mut styles = policies.each_ref().map(|p| p.base.as_str());
    if let Some((index, _)) = rival {
        if policies
            .iter()
            .any(|p| p.visibility == aotaka_engine::policy::Visibility::Own)
            || policies[0].binding().opponent != policies[1].binding().opponent
            || policies[0].search.budget_us != policies[1].search.budget_us
        {
            return Err("TETR.IO TBP 需要 meter 或 both、相同的对手观测权限和时间预算".into());
        }
        *styles.get_mut(index).ok_or("invalid rival seat")? = "tbp";
    }
    if pace[0].phase() != 0 {
        return Err("only seat two can have a phase offset".into());
    }
    let header = json!({
        "seed":seed,"limit":limit,"workers":workers,
        "styles":styles,"policies":policies,
        "width":policies[0].search.width,"depth":policies[0].search.depth,
        "budget_us":policies[0].search.budget_us,
        "blind":policies.iter().all(|p| !p.binding().opponent),
        "pps":pace.map(Pace::pps),"average":pace.map(Pace::is_average),
        "phase_frames":pace[1].phase(),
    });
    let mut settings = Settings::read(&header)?;
    // Recording is intentionally absent from the serialized policies.
    if let Some(seats) = &mut settings.policies {
        for (seat, p) in seats.iter_mut().zip(policies) {
            seat.training_trace = p.training_trace;
        }
    }
    record::play(&settings, rival.map(|(_, path)| path), None)
}

#[cfg(test)]
fn decide<'a>(
    p: &'a Policy,
    obs: Observation<'_>,
    cfg: Search,
    mode: Selection,
    observer: Option<&mut record::Routes>,
) -> (Decision, Request<'a>, Value) {
    decide_with_state(p, obs, cfg, mode, observer, &mut SeatState::default())
}

/// One seat within a single match. Only completed public position changes
/// reach this tracker. A widening retry must not confirm an observation twice.
#[derive(Default)]
pub(crate) struct SeatState {
    tail: Option<aotaka_engine::strategy::Carry>,
    tracker: aotaka_engine::decision::Tracker,
    // Retrying the same own lock replaces its sample, even if another
    // opponent observation arrives while a suggestion is outstanding.
    checkpoint: Option<(u64, aotaka_engine::decision::Tracker)>,
    pub(crate) campaign: crate::planner::CampaignSession,
    pub(crate) explorer: crate::planner::exploration::Explorer,
}
impl SeatState {
    pub(crate) fn observe(
        &mut self,
        p: &Policy,
        obs: Observation<'_>,
    ) -> Option<aotaka_engine::decision::Read> {
        use aotaka_engine::decision::{Enemy, Observation as Snapshot};
        if p.decision.is_default() {
            self.checkpoint = None;
            self.tracker = Default::default();
            return None;
        }
        let pos = obs.position;
        let streak = |combo: Option<u32>| combo.map_or(0, |n| n.saturating_add(1));
        let adaptive = p.decision.adaptive;
        let visible = p.binding().opponent;
        if adaptive && visible {
            match self.checkpoint.as_ref() {
                Some((lock, prior)) if *lock == pos.locks() => self.tracker = prior.clone(),
                _ => {
                    if self
                        .checkpoint
                        .as_ref()
                        .is_some_and(|(lock, _)| *lock > pos.locks())
                    {
                        self.tracker = Default::default();
                    }
                    self.checkpoint = Some((pos.locks(), self.tracker.clone()));
                }
            }
        } else {
            self.checkpoint = None;
        }
        let enemy = visible.then(|| {
            let e = obs.opponent;
            Enemy {
                board: e.board,
                pending: e.pending,
                b2b: e.b2b.is_some(),
                ren: streak(e.combo),
                held: None,
                visible_t: None,
                locks: Some(e.locks),
                // Clock of the last publicly completed enemy lock, not a
                // forecast and not the arrival time of our observation.
                at_ms: (adaptive && e.locks > 0 && e.last_frame != 0 && e.last_frame <= pos.frame)
                    .then(|| u64::from(e.last_frame) * 1000 / 60),
                charge: (adaptive && pos.duel.season() == crate::Season::S2)
                    .then(|| crate::attack::charge(e.b2b)),
            }
        });
        let wide = (p.tactics.four_wide.enabled()
            && p.tactics.combo.enabled()
            && (pos.locks() < 14 || p.four_wide.allow_midgame))
            .then_some(p.four_wide);
        Some(self.tracker.observe(
            &p.decision,
            &Snapshot {
                own: pos.field.board,
                ren: streak(pos.duel.players[0].combo),
                after_pc: pos.locks() > 0
                    && pos.last_clear
                    && pos.field.board == crate::Board::default(),
                enemy,
                wide,
            },
        ))
    }
}

pub(crate) fn decide_with_state<'a>(
    p: &'a Policy,
    obs: Observation<'_>,
    cfg: Search,
    mode: Selection,
    mut observer: Option<&mut record::Routes>,
    state: &mut SeatState,
) -> (Decision, Request<'a>, Value) {
    let mut binding = p.binding();
    // A replay probe can narrow or widen its search independently of the file.
    binding.search.width = cfg.width;
    binding.search.initial_width = binding.search.initial_width.min(cfg.width);
    binding.search.depth = cfg.depth;
    let opponent = binding.opponent.then_some(obs.opponent);
    let mut view = obs.position.clone();
    if !binding.meter {
        // No packet data enters this estimate. The match judge retains its
        // complete meter and still applies all actual garbage after the move.
        view.duel.players[0].queue.clear();
        view.revealed = None;
    }
    let search = binding.search;
    let mut work = crate::planner::MainWork::new(
        search.max_expansions,
        search.initial_width > 0 && search.initial_width < search.width,
    );
    state.explorer.pause();
    let reserved = if p.strategy.pc_reuse && state.tail.is_some() {
        0
    } else {
        work.reserve_pc(&view, obs.visible, cfg, p)
    };
    let exploration = p.exploration.enabled().then(|| {
        state.explorer.condition = crate::planner::condition(p, opponent);
        let available = cfg.workers - reserved;
        let overlap = p.exploration.background && available >= 2 && !cfg!(target_arch = "wasm32");
        let mut propose = || {
            state.explorer.propose(
                p,
                &view,
                obs.visible,
                Search {
                    workers: available - usize::from(overlap),
                    ..cfg
                },
                mode,
            )
        };
        let mut advice = if overlap {
            std::thread::scope(|scope| {
                let task = scope.spawn(propose);
                work.prime_root(&view, obs.visible, cfg);
                task.join().expect("DAG exploration")
            })
        } else {
            propose()
        };
        if p.exploration.background {
            advice.report["background"] = json!(if overlap {
                "root_overlap"
            } else {
                "pc_reserved"
            });
        }
        // The exploration share reserves at least one parent for the beam.
        assert!(work.budget.admit(advice.expansions as usize));
        work.proposal = advice.command;
        (advice.expansions, advice.report)
    });
    work.campaign = state.campaign.resume(p, &view, obs.visible, cfg);
    // A matching board alone cannot certify the input, cadence, or queue.
    work.pc_tail = state.tail.take().filter(|_| work.campaign.confirmed());
    work.read = state.observe(p, obs);
    // KasugAI 15b8bae, crates/bot/src/main.rs:365. Never overwrite a
    // deeper completed snapshot with a wider but interrupted prefix.
    let mut best: Option<Decision> = None;
    let mut passes = 0;
    let mut expanded = 0;
    for width in widths(search) {
        if best.is_some() && cfg.expired() {
            break;
        }
        let mut trace = observer.as_ref().map(|_| record::Routes::default());
        let d = view.decide_bound(
            obs.visible,
            Search { width, ..cfg },
            mode,
            opponent,
            trace.as_mut().map(|r| r as &mut dyn SearchObserver),
            Some((p, &mut work)),
        );
        passes += 1;
        expanded += d.expanded;
        let rank = |choice: &Decision| (choice.depth, !choice.fallback, choice.planned_width);
        if best.as_ref().is_none_or(|prev| rank(&d) > rank(prev)) {
            best = Some(d);
            if let (Some(target), Some(current)) = (observer.as_deref_mut(), trace) {
                *target = current;
            }
        }
        if work.budget.exhausted() {
            break;
        }
    }
    let mut decision = best.expect("every valid width schedule contains one pass");
    decision.expired |= cfg.expired();
    let mut report = work.budget.report();
    if let Some((spent, mut advice)) = exploration {
        report["exploration_expansions"] = json!(spent);
        state
            .explorer
            .publish(view.locks() + 1, decision.input.as_ref());
        state.explorer.ponder(cfg.workers, &mut advice);
        decision.set_exploration(advice);
    }
    state.tail = decision.pc_tail();
    state.campaign.publish(&mut decision);
    report["passes"] = json!(passes);
    report["width"] = json!(decision.planned_width);
    report["root_reuses"] = json!(work.root_reuses);
    report["generated_children"] = json!(expanded);
    report["stop"] = json!(if work.budget.exhausted() {
        "max_expansions"
    } else if decision.expired {
        "deadline"
    } else if decision.input.is_none() {
        "no_move"
    } else if decision.fallback {
        "fallback"
    } else {
        "complete"
    });
    let incoming = binding
        .meter
        .then(|| view.incoming().map(|packet| packet.lines).sum());
    let request = binding.request(
        view.locks() + 1,
        &view.field.board,
        obs.visible,
        view.hold,
        incoming,
        opponent.is_some(),
    );
    (decision, request, report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Piece::*, Season, Spin, battle::Opponent, planner::Position};

    fn inspect(p: &Policy, pos: &Position, q: &[crate::Piece]) -> Decision {
        validate(p).unwrap();
        let mut cfg = Search {
            workers: 1,
            ..Default::default()
        };
        let mode = bind(p, &mut cfg).unwrap();
        decide(
            p,
            Observation {
                side: 0,
                position: pos,
                visible: q,
                opponent: Opponent::default(),
            },
            cfg,
            mode,
            None,
        )
        .0
    }

    #[test]
    fn tracker_reads_each_public_lock_once_even_with_width_retries() {
        let mut p = defaults("immediate", Rules::TetrioS2).unwrap();
        p.search.initial_width = 2;
        p.search.width = 6;
        p.search.depth = 1;
        p.visibility = Visibility::Both;
        p.opponent.enabled = true;
        p.decision.wide_response = true;
        p.decision.confirmations = 2;
        p.decision.belief = 10;
        let mut cfg = Search::default();
        let mode = bind(&p, &mut cfg).unwrap();
        let mut state = SeatState::default();
        let mut read = |p: &Policy, locks| {
            let obs = Observation {
                side: 0,
                position: &Position::default(),
                visible: &[O, I, S, T, J, L],
                opponent: Opponent {
                    board: crate::Board([127, 127, 127, 0, 0, 0, 0, 127, 127, 127]),
                    locks,
                    ..Default::default()
                },
            };
            let (d, _, work) = decide_with_state(p, obs, cfg, mode, None, &mut state);
            assert!(work["passes"].as_u64().unwrap() > 1);
            d.decision_report().unwrap()["model"].clone()
        };
        let first = read(&p, 1);
        assert_eq!(first["streak"], 1, "{first}");
        assert_eq!(first["mode"], "normal");
        let same = read(&p, 1);
        assert_eq!(same["attack_posterior"], first["attack_posterior"]);
        assert_eq!(same["mode"], "normal");
        assert_eq!(read(&p, 2)["mode"], "rush");
        p.visibility = Visibility::Own;
        let hidden = read(&p, 3);
        assert!(hidden["attack_posterior"].is_null());
        assert!(hidden["theirs"].is_null());
        assert_eq!(hidden["mode"], "normal");
    }

    #[test]
    fn probes_and_forks_restore_each_seats_public_observation_history() {
        for rules in [Rules::TetrioS1, Rules::TetrioS2] {
            let mut left = defaults("immediate", rules).unwrap();
            left.search.width = 6;
            left.search.depth = 1;
            left.visibility = Visibility::Own;
            let mut right = left.clone();
            right.visibility = Visibility::Both;
            right.opponent.enabled = true;
            right.decision.belief = 12;
            let log = play(42, 135, &[left, right], [Pace::new(3.0).unwrap(); 2], 1).unwrap();
            let decisions = &log["decisions"];
            assert!(decisions[0].get("decision").is_none());
            let record = record::verify(&log).unwrap();
            let probe = record.probe(7, 6, None, None, false).unwrap();
            let fork = record.fork(3, "same", None, None, None, None).unwrap();
            record::verify(&fork).unwrap();
            let expected = &decisions[7]["decision"];
            assert!(expected["model"]["attack_posterior"].is_number());
            assert_ne!(
                expected["model"]["attack_posterior"],
                decisions[1]["decision"]["model"]["attack_posterior"]
            );
            assert_eq!(&probe["decision"], expected);
            assert_eq!(&fork["decisions"][7]["decision"], expected);
        }
    }

    #[test]
    fn seed_requires_an_executed_pc() {
        let mut p = defaults("immediate", Rules::TetrioS2).unwrap();
        p.search.depth = 1;
        p.tactics.pc = Mode::Force;
        p.offline = true;
        p.tactics.combo = Mode::Auto;
        p.tactics.four_wide = Mode::Auto;
        p.decision.after_pc = aotaka_engine::decision::AfterPc::Seed;
        let mut pos = Position::default();
        let q = [I, O, T, J, L, S];
        assert_eq!(
            inspect(&p, &pos, &q).decision_report().unwrap()["model"]["mode"],
            "normal"
        );
        pos.field.board.0[..6].fill(1);
        let d = inspect(&p, &pos, &q);
        assert_eq!(d.decision_report().unwrap()["model"]["mode"], "normal");
        let i = d.input.unwrap();
        assert!(
            pos.play_path(&q, i.hold, &i.path, Search::default())
                .unwrap()
                .landing
                .lock
                .perfect_clear
        );
        assert_eq!(
            inspect(&p, &pos, &q).decision_report().unwrap()["model"]["mode"],
            "seed"
        );
    }

    #[test]
    fn book_priority_selects_a_reachable_line() {
        let mut p = defaults("immediate", Rules::TetrioS2).unwrap();
        p.tactics.opening = Mode::Auto;
        p.opening.allowed = Some(vec!["first-triple".into()]);
        p.decision.book_first = true;
        let q = [J, T, L, Z, I, S];
        let mut pos = Position::default();
        let d = inspect(&p, &pos, &q);
        assert_eq!(d.policy_report()["opening"], "first-triple");
        assert_eq!(d.policy_report()["plan"]["source"], "book");
        assert_eq!(d.decision_report().unwrap()["chosen"]["opening"], true);
        let i = d.input.unwrap();
        assert!(
            pos.play_path(&q, i.hold, &i.path, Search::default())
                .is_some()
        );
    }

    #[test]
    fn column_adjustment_changes_the_play_and_only_the_last_terrain_is_counted() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut p = defaults("immediate", rules).unwrap();
            let pos = Position {
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            let q = [O, I, T, J, L, Z];
            assert!(inspect(&p, &pos, &q).evaluation_report().is_none());
            for x in [0usize, 9] {
                p.scoring.columns = [0; 10];
                p.scoring.columns[x] = 100;
                let d = inspect(&p, &pos, &q);
                let chosen = &d.alternatives[d.selected];
                assert!(
                    chosen
                        .first
                        .landing
                        .cells
                        .iter()
                        .any(|&(col, _)| col as usize == x)
                );
                let report = d.evaluation_report().unwrap();
                assert_eq!(report["time_unit"], "frames");
                assert_eq!(report["reward"], chosen.gain);
                assert_eq!(report["score"], chosen.score);
                let mut cfg = Search::default();
                bind(&p, &mut cfg).unwrap();
                let mut after = pos.clone();
                let mut cursor = 0;
                for part in d.policy_report()["line"].as_array().unwrap() {
                    let t = after
                        .play_path(
                            &q[cursor..],
                            part[0].as_bool().unwrap(),
                            part[1].as_str().unwrap(),
                            cfg,
                        )
                        .unwrap();
                    cursor += t.consumed;
                }
                assert_eq!(d.depth, 2);
                assert_eq!(chosen.gain, -2 * i64::from(after.frame));
                let board = &after.field.board;
                let h = aotaka_engine::features::heights(board);
                let shape = aotaka_engine::features::Surface::measure(board, &h, None);
                let extra = 100 * h[x];
                let base = 38 * shape.holes + 4 * shape.roughness + 6 * shape.peak;
                assert_eq!(report["delta"]["columns"], extra);
                assert_eq!(report["position"], extra - base);
                assert_eq!(chosen.score, chosen.gain + i64::from(extra - base));
            }
        }
    }

    #[test]
    fn each_predicted_lock_replays_and_the_training_target_uses_the_selected_branch() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut p = defaults("native", rules).unwrap();
            p.training_trace = true;
            p.search.depth = 3;
            p.search.width = 8;
            let mut pos = Position {
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            let q = [O, I, T, J, L, Z];
            let d = inspect(&p, &pos, &q);
            let line = d.policy_report();
            let steps = line["plan"]["steps"].as_array().unwrap();
            assert_eq!(steps.len(), 3);
            let mut cfg = Search::default();
            bind(&p, &mut cfg).unwrap();
            let mut cursor = 0;
            for step in steps {
                let input = step["input"].as_str().unwrap();
                let t = pos
                    .play_path(&q[cursor..], input.starts_with('S'), &input[1..], cfg)
                    .unwrap();
                cursor += t.consumed;
                assert_eq!(step["piece"], format!("{:?}", t.piece));
                assert_eq!(step["hold"], t.hold);
                assert_eq!(step["cells"], json!(t.landing.cells));
                assert_eq!(step["frame"], t.frame);
                assert_eq!(step["lines"], t.landing.lock.lines);
                assert_eq!(step["sent"], t.outcome.sent.iter().sum::<u64>());
                assert_eq!(
                    step["rise"],
                    t.outcome.risen.iter().map(|p| p.lines).sum::<u64>()
                );
                assert_eq!(step["pc"], t.landing.lock.perfect_clear);
            }
            let training = d.training_report(false).unwrap();
            let candidates = training["candidates"].as_array().unwrap();
            let chosen = &candidates[training["selected"].as_u64().unwrap() as usize];
            assert_eq!(chosen["input"], steps[0]["input"]);
            assert_eq!(chosen["gain"], d.alternatives[d.selected].gain);
            for c in candidates {
                assert_eq!(
                    c["score"].as_i64(),
                    c["position"]
                        .as_i64()
                        .zip(c["gain"].as_i64())
                        .map(|(v, g)| v + g)
                );
            }
        }
    }

    #[test]
    fn configured_records_only_publish_the_selected_seats_complete_leaf() {
        for season in [Rules::TetrioS1, Rules::TetrioS2] {
            let mut left = defaults("immediate", season).unwrap();
            let right = left.clone();
            left.scoring.covered_depth = -2;
            left.search.initial_width = 2;
            left.search.max_expansions = 3;
            let log = play(42, 60, &[left, right], [Pace::new(3.0).unwrap(); 2], 1).unwrap();
            let a = &log["decisions"][0];
            let selected = a["selected"].as_u64().unwrap() as usize;
            assert_eq!(
                a["evaluation"]["score"],
                a["alternatives"][selected]["score"]
            );
            assert!(a["evaluation"]["reward"].is_i64());
            assert!(log["decisions"][1].get("evaluation").is_none());
            let replay = record::verify(&log).unwrap();
            let probe = replay.probe(0, 6, None, None, true).unwrap();
            assert_eq!(probe["evaluation"], a["evaluation"]);
        }
    }

    #[test]
    fn widening_retains_the_deeper_pass_and_its_route_evidence() {
        for season in [Rules::TetrioS1, Rules::TetrioS2] {
            let mut left = defaults("native", season).unwrap();
            left.search.width = 5;
            left.search.initial_width = 2;
            left.search.depth = 2;
            // Width 2 costs 1 + 2 parents. The next root is cached, but
            // one remaining expansion cannot admit the width 4 layer.
            left.search.max_expansions = 4;
            let mut right = left.clone();
            right.search.max_expansions = 1;
            let paces = [Pace::new(3.0).unwrap(); 2];
            let log = play(42, 60, &[left, right], paces, 2).unwrap();
            let replay = record::verify(&log).unwrap();
            for (a, d) in log["actions"]
                .as_array()
                .unwrap()
                .iter()
                .zip(log["decisions"].as_array().unwrap())
            {
                let left = a["side"] == 0;
                let w = &d["work"];
                assert_eq!(w["width"], 2);
                assert_eq!(w["passes"], if left { 2 } else { 1 });
                assert_eq!(w["expansions"], if left { 3 } else { 1 });
                let interval = &d["interval"];
                assert_eq!(interval["unit"], "beam_parents");
                assert_eq!(interval["workers"], 2);
                assert_eq!(interval["samples"], 1);
                assert_eq!(interval["work"], w["expansions"]);
                assert_eq!(interval["elapsed_us"], d["us"]);
                let steps = d["policy"]["plan"]["steps"].as_array().unwrap();
                assert_eq!(steps.len() as u64, d["depth"].as_u64().unwrap());
                assert_eq!(steps[0]["input"], a["input"]);
                assert_eq!(w["root_reuses"], if left { 1 } else { 0 });
                assert_eq!(w["exhausted"], true);
                assert_eq!(w["stop"], "max_expansions");
                assert_eq!(d["depth"], if left { 2 } else { 1 });
                assert_eq!(d["expired"], false);
                assert_eq!(a["input"], d["turn"]["command"]);
            }
            let probe = |width| replay.probe(0, width, None, None, true).unwrap();
            let wider = probe(5);
            let narrow = probe(2);
            assert_eq!(wider["routes"], narrow["routes"]);
            assert_eq!(wider["policy"], narrow["policy"]);
            assert_eq!(wider["input"], log["actions"][0]["input"]);
            assert_eq!(wider["routes"]["chosen"][0]["input"], wider["input"]);
            assert_eq!(narrow["work"]["stop"], "complete");
            assert_eq!(probe(1)["turn"]["binding"]["search"]["initial_width"], 1);
        }
    }

    #[test]
    fn cached_root_and_ordered_batches_match_fixed_width_across_workers() {
        let pos = Position::default();
        let visible = [T, J, I, L, O, S];
        let run = |initial_width, workers, limit| {
            let mut p = defaults("native", Rules::TetrioS2).unwrap();
            p.search.width = 35;
            p.search.initial_width = initial_width;
            p.search.depth = 2;
            p.search.max_expansions = limit;
            let mut cfg = Search {
                workers,
                ..Default::default()
            };
            let mode = bind(&p, &mut cfg).unwrap();
            let mut trace = record::Routes::default();
            let (d, _, work) = decide(
                &p,
                Observation {
                    side: 0,
                    position: &pos,
                    visible: &visible,
                    opponent: Opponent::default(),
                },
                cfg,
                mode,
                Some(&mut trace),
            );
            assert_eq!(work["stop"], "complete");
            assert_eq!(work["expansions"], limit);
            assert_eq!(work["width"], 35);
            assert_eq!(work["root_reuses"], if initial_width == 0 { 0 } else { 2 });
            (d.input, d.expanded, trace.report())
        };
        let fixed = run(0, 1, 36);
        let widened = run(10, 4, 66);
        assert_eq!(fixed, widened);
    }

    #[test]
    fn each_season_replays_actual_commands_with_independent_seats() {
        for season in [Rules::TetrioS1, Rules::TetrioS2] {
            let mut left = defaults("immediate", season).unwrap();
            left.search.width = 4;
            left.search.depth = 1;
            left.visibility = Visibility::Own;
            let mut right = defaults("free", season).unwrap();
            right.search.width = 6;
            right.search.depth = 2;
            right.visibility = Visibility::Both;
            right.opponent.enabled = true;
            let paces = [Pace::new(3.0).unwrap(), Pace::new(4.0).unwrap()];
            let log = play(42, 180, &[left, right], paces, 1).unwrap();
            assert_eq!(log["format"], "tetrio-local-v3");
            assert_eq!(log["settings"]["rules"], json!(season));
            assert_eq!(log["decisions"][0]["planned_width"], 4);
            assert_eq!(log["decisions"][1]["planned_width"], 6);
            assert_eq!(log["decisions"][0]["policy"]["meter_known"], false);
            assert!(log["actions"][0]["opponent"].is_null());
            assert!(log["actions"][0]["incoming"].is_null());
            assert!(log["actions"][1]["opponent"].is_object());
            assert!(log["actions"][1]["incoming"].is_array());
            assert_eq!(log["decisions"][0]["turn"]["incoming"], Value::Null);
            assert_eq!(log["decisions"][1]["turn"]["incoming"], 0);
            assert_eq!(log["decisions"][0]["turn"]["opponent_seen"], false);
            assert_eq!(log["decisions"][1]["turn"]["opponent_seen"], true);
            let record = record::verify(&log).unwrap();
            let short = record.fork(0, "same", Some(1), None, None, None).unwrap();
            assert_eq!(short["events"], json!([]));
            for item in short["decisions"].as_array().unwrap() {
                assert_eq!(item["confirmation"], json!({"state":"pending"}));
            }
            record::verify(&short).unwrap();
            let fork = record.fork(0, "same", Some(90), None, None, None).unwrap();
            record::verify(&fork).unwrap();
            assert!(record::timeline(&log, None).is_ok());
            let mut bad = log.clone();
            bad["events"][0]["lines"] = json!(9);
            assert!(record::verify(&bad).is_err());
            let mut bad = log;
            bad["settings"]["rules"] = json!("invalid");
            assert!(record::verify(&bad).is_err());
        }
    }

    #[test]
    fn opening_order_includes_reachable_routes_and_respects_off() {
        let mut p = defaults("immediate", Rules::TetrioS2).unwrap();
        let q = [J, T, L, Z, I, S];
        let pos = Position::default();
        p.tactics.opening = Mode::Force;
        p.offline = true;
        p.opening.allowed = Some(vec!["first-triple".to_owned()]);
        let d = inspect(&p, &pos, &q);
        let report = d.policy_report();
        assert_eq!(report["opening"], "first-triple");
        assert_eq!(report["reason"], "force");
        let input = d.input.unwrap();
        assert!(
            pos.clone()
                .play_path(&q, input.hold, &input.path, Search::default())
                .is_some()
        );
        p.tactics.opening = Mode::Off;
        let off = inspect(&p, &pos, &q).policy_report();
        assert!(off["opening"].is_null());
        p.opening.allowed = Some(vec!["bad-id".into()]);
        assert!(validate(&p).is_err());
    }

    #[test]
    fn pc_requires_a_clear_and_a_permitted_phase() {
        let mut p = defaults("immediate", Rules::TetrioS1).unwrap();
        p.offline = true;
        p.tactics.pc = Mode::Force;
        p.search.depth = 1;
        let mut pos = Position {
            duel: crate::Duel::for_season(Season::S1),
            ..Default::default()
        };
        for col in &mut pos.field.board.0[..6] {
            *col = 1;
        }
        let q = [I, O, T, J, L, S];
        let report = inspect(&p, &pos, &q).policy_report();
        assert_eq!(report["selected"], json!(["pc"]));
        assert_eq!(report["pc_hint"]["source"], "pcf");
        assert_eq!(report["pc_hint"]["reachable"], true);
        pos.duel.players[0].locks = 10;
        p.pc.allow_midgame = false;
        let blocked = inspect(&p, &pos, &q).policy_report();
        assert_eq!(blocked["eligible"]["pc"], "off");
        pos.field.board = crate::Board::default();
        p.pc.allow_continuation = false;
        assert_eq!(
            inspect(&p, &pos, &q).policy_report()["pc_phase"],
            "continuation"
        );
        p.pc.allow_continuation = true;
        let report = inspect(&p, &pos, &q).policy_report();
        assert_eq!(report["reason"], "no_safe_forced_line");
        assert_eq!(report["selected"], json!([]));
    }

    #[test]
    fn both_seasons_verify_multi_pc_and_ranked_book() {
        use aotaka_engine::strategy::PcOrder;
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut pos = Position {
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            pos.field.board.0[..4].fill(3);
            let mut p = defaults("native", rules).unwrap();
            p.offline = true;
            p.tactics.pc = Mode::Force;
            p.tactics.opening = Mode::Off;
            p.search.depth = 3;
            for order in [PcOrder::Attack, PcOrder::Fastest] {
                p.strategy.pc_order = order;
                let d = inspect(&p, &pos, &[O, I, I, J, L, S]);
                let extra = &d.evaluation_report().unwrap()["strategy"]["pc"];
                assert!(extra["legal"].as_u64().unwrap() >= 2, "{extra}");
                assert!(extra["cost"].as_u64().unwrap() >= 3);
                assert!(extra["raw"].as_u64().unwrap() >= 5);
                assert_eq!(d.policy_report()["pc_hint"]["locks"], 3);
                let plan = &d.policy_report()["plan"];
                assert_eq!(plan["source"], "pc");
                assert_eq!(plan["pc_at"], 3);
                assert_eq!(plan["steps"][2]["pc"], true);
                assert!(
                    d.policy_report()["selected"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|s| s == "pc")
                );
            }
            p.tactics.pc = Mode::Auto;
            p.tactics.opening = Mode::Force;
            p.opening.allowed = Some(vec!["cc-bt-loop".into()]);
            p.strategy.book_depth = 3;
            pos.field.board = crate::Board::default();
            let q = [I, O, T, J, L, S];
            let ranked = aotaka_engine::resources::ranked_opening_hints(
                &pos.field.board,
                None,
                &q,
                pos.bag_after_preview(&q),
                p.opening.allowed.as_deref(),
                &[],
                3,
            );
            let d = inspect(&p, &pos, &q);
            assert_eq!(d.policy_report()["opening"], "cc-bt-loop");
            let first = &d.alternatives[d.selected].first;
            let mut cells = first.landing.cells;
            cells.sort_unstable();
            assert_eq!((first.hold, cells), (ranked[0].hold, ranked[0].cells));
        }
    }

    #[test]
    fn both_seasons_revalidate_a_pcf_suffix_on_the_next_frame() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut p = defaults("native", rules).unwrap();
            p.offline = true;
            p.tactics.pc = Mode::Force;
            p.tactics.opening = Mode::Off;
            p.strategy.pc_reuse = true;
            p.search.depth = 2;
            let mut pos = Position {
                hold: Some(O),
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            pos.field.board.0[..8].fill(15);
            let q = [I, O, J, S, Z, T];
            let mut cfg = Search::default();
            let mode = bind(&p, &mut cfg).unwrap();
            for enabled in [false, true] {
                p.strategy.campaign.enabled = enabled;
                for case in [
                    "confirmed",
                    "wrong_preview",
                    "mismatch",
                    "missing",
                    "cadence",
                    "policy",
                ] {
                    let mut state = SeatState::default();
                    let mut pos = pos.clone();
                    let o = Observation {
                        position: &pos,
                        side: 0,
                        visible: &q,
                        opponent: Opponent::default(),
                    };
                    let (d, _, _) = decide_with_state(&p, o, cfg, mode, None, &mut state);
                    assert!(d.pc_tail().is_some());
                    let m = d.input.unwrap();
                    pos.play_path(&q, m.hold, &m.path, cfg).unwrap();
                    if case != "missing" {
                        state
                            .campaign
                            .confirm(pos.locks(), Some((m.hold ^ (case == "mismatch"), &m.path)));
                    }
                    let mut q = [O, J, S, Z, T, L];
                    if case == "wrong_preview" {
                        q.swap(2, 3);
                    }
                    let mut cfg = cfg;
                    if case == "cadence" {
                        cfg.pace = Pace::new(2.0).unwrap();
                    }
                    let mut p = p.clone();
                    if case == "policy" {
                        p.strategy.pc_order = aotaka_engine::strategy::PcOrder::Fastest;
                    }
                    let reused = case == "confirmed";
                    let o = Observation {
                        position: &pos,
                        side: 0,
                        visible: &q,
                        opponent: Opponent::default(),
                    };
                    let (result, _, _) = decide_with_state(&p, o, cfg, mode, None, &mut state);
                    assert_eq!(
                        result.evaluation_report().unwrap()["strategy"]["pc_reused"],
                        reused
                    );
                    let m = result.input.unwrap();
                    assert!(
                        pos.clone()
                            .play_path(&q, m.hold, &m.path, cfg)
                            .unwrap()
                            .landing
                            .lock
                            .perfect_clear
                    );
                }
            }
        }
    }

    #[test]
    fn both_seasons_replay_every_pcf_lock_after_a_double_and_hold() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut p = defaults("native", rules).unwrap();
            p.offline = true;
            p.tactics.pc = Mode::Force;
            p.tactics.opening = Mode::Off;
            p.search.depth = 2;
            let mut pos = Position {
                hold: Some(O),
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            pos.field.board.0[..8].fill(15);
            let q = [I, O, J, S, Z, T];
            let report = inspect(&p, &pos, &q).policy_report();
            assert_eq!(report["pc_hint"]["locks"], 2);
            assert_eq!(report["pc_hint"]["matched"], 2, "{report}");
            assert_eq!(report["pc_hint"]["selected"], true);
            let mut cursor = 0;
            let turns = report["line"].as_array().unwrap();
            assert_eq!(turns.len(), 2);
            for (i, turn) in turns.iter().enumerate() {
                let hold = turn[0].as_bool().unwrap();
                let input = turn[1].as_str().unwrap();
                let t = pos
                    .play_path(&q[cursor..], hold, input, Search::default())
                    .unwrap();
                assert_eq!(hold, i == 0);
                assert_eq!(t.landing.lock.lines, 2);
                assert_eq!(t.landing.lock.perfect_clear, i == 1);
                cursor += t.consumed;
            }
            assert_eq!(pos.field.board.0, [0; 10]);
        }
    }

    #[test]
    fn imported_pc_book_is_gated_and_uses_a_timed_landing() {
        let q = [I, O, T, J, L, S];
        let mut pos = Position::default();
        let mut p = defaults("native", Rules::TetrioS2).unwrap();
        p.opening.allowed = Some(vec!["cc-dpc".into()]);
        p.offline = true;
        p.tactics.opening = Mode::Force;
        p.pc.allow_continuation = true;
        assert!(inspect(&p, &pos, &q).policy_report()["opening_proposal"].is_null());
        pos.duel.players[0].locks = 19;
        pos.hold = Some(I);
        let pc = crate::Lock {
            lines: 4,
            perfect_clear: true,
            ..Default::default()
        };
        pos.duel.step(1, [Some(pc), None]).unwrap();
        pos.frame = 1;
        p.pc.allow_continuation = false;
        assert!(inspect(&p, &pos, &q).policy_report()["opening_proposal"].is_null());
        p.pc.allow_continuation = true;
        let d = inspect(&p, &pos, &q);
        let report = d.policy_report();
        assert_eq!(report["opening"], "cc-dpc");
        assert_eq!(report["reason"], "force");
        let input = d.input.unwrap();
        let t = pos
            .clone()
            .play_path(&q, input.hold, &input.path, Search::default())
            .unwrap();
        assert!(!t.landing.lock.perfect_clear);
        assert!(
            !report["selected"]
                .as_array()
                .unwrap()
                .contains(&json!("pc"))
        );
        p.tactics.pc = Mode::Off;
        let blocked = inspect(&p, &pos, &q).policy_report();
        assert!(blocked["opening"].is_null());
        assert_eq!(blocked["reason"], "no_safe_forced_line");
        pos.duel.step(2, [Some(t.landing.lock), None]).unwrap();
        pos.frame = 2;
        pos.field = t.landing.after;
        p.tactics.pc = Mode::Auto;
        p.pc.allow_continuation = false;
        p.pc.allow_midgame = true;
        let next = inspect(&p, &pos, &q).policy_report();
        assert_eq!(next["pc_phase"], "continuation");
        assert_eq!(next["eligible"]["pc"], "off");
        assert!(next["pc_hint"].is_null());
        p.pc.allow_continuation = true;
        p.pc.allow_midgame = false;
        assert_eq!(
            inspect(&p, &pos, &q).policy_report()["eligible"]["pc"],
            "auto"
        );
        for frame in 3..=16 {
            pos.duel
                .step(frame, [Some(crate::Lock::default()), None])
                .unwrap();
        }
        assert_eq!(pos.duel.players[0].dpc_start, None);
    }

    #[test]
    fn four_wide_uses_a_real_clear_not_just_the_width() {
        let mut pos = Position::default();
        pos.field.board.0 = [15, 15, 15, 0, 0, 0, 0, 15, 15, 15];
        let mut p = defaults("free", Rules::TetrioS2).unwrap();
        p.offline = true;
        p.search.depth = 1;
        p.tactics.four_wide = Mode::Force;
        let q = [I, O, T, J, L, S];
        let d = inspect(&p, &pos, &q);
        assert_eq!(d.policy_report()["selected"], json!(["four_wide"]));
        let input = d.input.unwrap();
        let cleared = pos
            .clone()
            .play_path(&q, input.hold, &input.path, Search::default())
            .unwrap();
        assert_eq!(cleared.landing.lock.lines, 1);
        assert!(
            cleared
                .landing
                .cells
                .iter()
                .all(|&(x, _)| (3..7).contains(&x))
        );
        p.four_wide.allow_side = true;
        p.four_wide.allow_center = false;
        let blocked = inspect(&p, &pos, &q).policy_report();
        assert_eq!(blocked["reason"], "no_safe_forced_line");
    }

    #[test]
    fn enemy_permission_and_deadline_are_distinct() {
        let mut p = defaults("free:cadence", Rules::TetrioS2).unwrap();
        p.scoring.rush_sent = 8;
        let pos = Position::default();
        let q = [I, O, T, J, L, S];
        let d = inspect(&p, &pos, &q);
        assert!(d.reply_frames.is_some());
        assert_eq!(d.policy_report()["enemy_known"], true);
        let mut invalid = p.clone();
        invalid.visibility = Visibility::Meter;
        assert!(validate(&invalid).is_err());
        let mut cfg = Search {
            deadline: Some(std::time::Instant::now()),
            ..Default::default()
        };
        let mode = bind(&p, &mut cfg).unwrap();
        let (d, _, work) = decide(
            &p,
            Observation {
                side: 0,
                position: &pos,
                visible: &q,
                opponent: Opponent::default(),
            },
            cfg,
            mode,
            None,
        );
        assert_eq!(work["stop"], "deadline");
        assert_eq!(work["expansions"], 0);
        assert!(d.expired && d.fallback && d.depth == 0);
        assert!(d.evaluation_report().is_none());
        assert_eq!(d.input.as_ref().unwrap().path, "H");
        assert_eq!(d.policy_report()["reason"], "no_completed_layer");
    }

    #[test]
    fn no_policy_can_change_the_judges_t_spin_or_borrow_the_other_season() {
        let mut p = defaults("native", Rules::TetrioS1).unwrap();
        assert!(defaults("surge", Rules::TetrioS1).is_err());
        assert!(defaults("tactical:allspin", Rules::TetrioS1).is_err());
        assert!(defaults("native", Rules::Jstris).is_err());
        p.tactics.tspin = Mode::Force;
        assert!(validate(&p).is_err());
        p.tactics.tspin = Mode::Off;
        let other = defaults("native", Rules::TetrioS2).unwrap();
        assert!(play(42, 120, &[p, other], [Pace::default(); 2], 1).is_err());
        let lock = crate::Lock {
            lines: 2,
            rotation: Some(crate::Rotation {
                piece: T,
                immobile: true,
                t_spin: Spin::Full,
            }),
            ..Default::default()
        };
        for s in [Season::S1, Season::S2] {
            let out = crate::Duel::for_season(s)
                .step(1, [Some(lock), None])
                .unwrap();
            assert_eq!(out[0].as_ref().unwrap().raw, [4]);
        }
    }
}

#[cfg(test)]
#[test]
fn conditional_scores_reach_both_seasons_before_arbitration() {
    use crate::{Duel, Piece::*, Season, battle::Opponent, planner::Position};
    for (season, rules) in [(Season::S1, Rules::TetrioS1), (Season::S2, Rules::TetrioS2)] {
        let pos = Position {
            duel: Duel::for_season(season),
            ..Default::default()
        };
        let mut p = defaults("immediate", rules).unwrap();
        p.search.width = 8;
        p.search.depth = 2;
        p.decision.conditioning = 10;
        let inspect = |p: &Policy| {
            let mut cfg = Search {
                workers: 1,
                ..Default::default()
            };
            let mode = bind(p, &mut cfg).unwrap();
            let obs = Observation {
                side: 0,
                position: &pos,
                visible: &[I, T, L, J, S, O],
                opponent: Opponent::default(),
            };
            let d = decide(p, obs, cfg, mode, None).0;
            assert!(d.input.is_some());
            d.decision_report().unwrap()["conditioning"].clone()
        };
        p.opponent.enabled = false;
        assert_eq!(inspect(&p)["active"], false);
        p.opponent.enabled = true;
        p.visibility = Visibility::Both;
        let shown = inspect(&p);
        assert_eq!(shown["active"], true);
        let rows = shown["rows"].as_array().unwrap();
        assert!(rows.iter().any(|r| r["delta"] != 0));
        for row in rows {
            let sum: i64 = row["basis"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap())
                .sum();
            assert_eq!(row["score"], row["base"].as_i64().unwrap() + sum / 100);
        }
    }
}

#[cfg(test)]
#[test]
fn continuous_public_position() {
    use crate::{Piece::*, Season, battle::Opponent, planner::Position};
    for (game, rules, season) in [
        ("s1", Rules::TetrioS1, Season::S1),
        ("s2", Rules::TetrioS2, Season::S2),
    ] {
        let mut p = defaults("native", rules).unwrap();
        p.offline = true;
        p.visibility = Visibility::Both;
        p.opponent.enabled = true;
        p.exploration.algorithm = aotaka_engine::exploration::Algorithm::Dag;
        p.exploration.persistent = true;
        p.exploration.ponder = true;
        p.exploration.background = true;
        p.strategy.pc_chain = true;
        p.strategy.pc_four_line = true;
        p.pc.allow_continuation = true;
        p.pc.allow_opening = true;
        p.tactics.pc = Mode::Auto;
        p.decision.conditioning = 10;
        let mut workers = 4;
        if let Ok(text) = std::env::var(format!("AOTAKA_FIXTURE_{}", game.to_uppercase())) {
            let cfg: Value = serde_json::from_str(&text).unwrap();
            p = serde_json::from_value(cfg["left"].clone()).unwrap();
            workers = cfg["limits"]["workers"].as_u64().unwrap() as usize;
        }
        validate(&p).unwrap();
        for height in [4, 12] {
            let mut cfg = Search {
                workers,
                ..Default::default()
            };
            let mode = bind(&p, &mut cfg).unwrap();
            let pos = Position {
                duel: crate::Duel::for_season(season),
                ..Default::default()
            };
            let mut columns = [(1 << height) - 1; 10];
            columns[9] = 0;
            let obs = Observation {
                side: 0,
                position: &pos,
                visible: &[I, L, O, S, Z, T],
                opponent: Opponent {
                    board: crate::Board(columns),
                    locks: 12,
                    ..Default::default()
                },
            };
            let (decision, _, _) =
                decide_with_state(&p, obs, cfg, mode, None, &mut SeatState::default());
            assert!(decision.input.is_some());
            let mut trace = decision.policy_report();
            trace["decision"] = decision.decision_report().unwrap().clone();
            assert_eq!(trace["decision"]["conditioning"]["active"], true);
            assert_eq!(trace["four_line"]["locks"], 10);
            assert_eq!(trace["exploration"]["ponder"]["status"], "started");
            println!(
                "fixture {}",
                json!({"game":game,"height":height,"trace":trace})
            );
        }
    }
}
