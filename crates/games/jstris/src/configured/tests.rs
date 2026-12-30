use super::*;
use crate::{Chain, Piece::*, View, moves};
use aotaka_engine::policy::{Mode, Tactic};

fn policy() -> Policy {
    let mut p = Policy::new(Rules::Jstris);
    p.offline = true;
    p.search.depth = 1;
    p.tactics.opening = Mode::Off;
    p
}

fn sample(board: Board) -> Observation {
    Observation {
        me: View {
            board,
            rotations: Default::default(),
            queue: [I, L, O, S, Z, T],
            held: None,
            chain: Chain::default(),
            bag: Default::default(),
            packets: vec![],
            cadence: 500u32.into(),
            delayed: vec![],
        },
        opponent: None,
        opponent_offset_ms: None,
    }
}

fn quad() -> Board {
    Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0])
}

fn run(p: &Policy, obs: Observation, garbage: u64) -> Value {
    validate(p).unwrap();
    let mut seat = Seat::new(p.clone(), Weights::default());
    let action = seat.decide(obs.clone(), garbage, true).unwrap();
    let piece = if action.hold {
        obs.me.held.unwrap_or(obs.me.queue[1])
    } else {
        obs.me.queue[0]
    };
    assert!(moves::replay(&obs.me.board, piece, &action.path).is_some());
    seat.trace().unwrap().clone()
}

#[test]
fn configured_natural_pc_and_visible_meter() {
    let mut p = policy();
    p.tactics.pc = Mode::Off;
    let mut obs = sample(quad());
    obs.me.delayed.push((3, 200));
    let off = run(&p, obs.clone(), 0);
    assert_eq!(off["pc_route"], 0);
    assert_eq!(off["projection"]["raw"], 10);
    assert_eq!(off["projection"]["sent"], 7);
    assert_eq!(off["projection"]["cancelled"], 3);
    let dig = run(&p, obs.clone(), 0b1010);
    let plan = &dig["plan"];
    assert_eq!(plan["available"], 1);
    assert_eq!(plan["target"], 1);
    assert_eq!(plan["steps"][0]["dig"], 2);
    for key in ["raw", "sent", "cancelled", "rise"] {
        assert_eq!(plan["steps"][0][key], dig["projection"][key]);
    }
    assert_ne!(off["selected"], json!(["pc"]));
    p.tactics.pc = Mode::Force;
    let forced = run(&p, obs.clone(), 0);
    assert_eq!(forced["force_met"], true);
    assert_eq!(forced["pc_route"], 1);
    p.pc.allow_opening = false;
    let suppressed = run(&p, obs, 0);
    assert_eq!(suppressed["pc_route"], 0);
    assert_eq!(suppressed["reason"], "no_safe_proof");
}

#[test]
fn configured_pcf_carries_two_locks_and_falls_back_for_timed_search() {
    let mut p = policy();
    p.tactics.pc = Mode::Force;
    p.search.depth = 2;
    let mut obs = sample(Board([15, 15, 15, 15, 15, 15, 15, 15, 0, 0]));
    obs.me.held = Some(O);
    obs.me.queue = [I, O, J, S, Z, T];
    let route = run(&p, obs.clone(), 0);
    assert_eq!(route["plan"]["source"], "pc");
    assert_eq!(route["plan"]["pc_at"], 2);
    assert_eq!(
        route["plan"]["steps"][1]["board"],
        json!(Board::default().0)
    );
    assert_eq!(route["pc_hint"]["locks"], 2);
    assert_eq!(route["pc_route"], 2);
    assert_eq!(route["pc_hint"]["selected"], true);
    assert_eq!(route["force_met"], true);
    p.search.budget_us = 1_000_000;
    let timed = run(&p, obs, 0);
    assert!(timed["pc_hint"].is_null());
    assert_eq!(timed["pc_route"], 2);
    assert_eq!(timed["force_met"], true);
}

#[test]
fn configured_continuation_is_confirmed_not_suggested() {
    let mut p = policy();
    p.tactics.pc = Mode::Force;
    let mut seat = Seat::new(p, Weights::default());
    for _ in 0..2 {
        seat.decide(sample(quad()), 0, true).unwrap();
        assert_eq!(seat.trace().unwrap()["pc_enabled"], true);
    }
    seat.confirm(true, true, 0);
    seat.decide(sample(Board::default()), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_enabled"], false);
    seat.confirm(true, false, 0);
    seat.decide(sample(quad()), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_enabled"], true);
    seat.restart(Some(&Board::default()), false, Some(20));
    seat.confirm(true, false, 0);
    seat.decide(sample(quad()), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_phase"], "continuation");
    assert_eq!(seat.trace().unwrap()["pc_enabled"], false);
    seat.confirm(true, false, 1);
    seat.decide(sample(quad()), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_phase"], "midgame");
}

#[test]
fn actual_move_cannot_inherit_another_suggestions_opening() {
    let mut p = policy();
    p.tactics.opening = Mode::Force;
    p.opening.allowed = Some(vec!["book_tsd".into()]);
    let mut seat = Seat::new(p, Weights::default());
    let offered = seat.decide(sample(Board::default()), 0, true).unwrap();
    assert_eq!(offered.command(), "PH");
    assert_eq!(seat.trace().unwrap()["opening"], "book_tsd");
    let actual = Input::decode("SH".into()).unwrap();
    seat.record(500, &actual, &arena::Lock::default());
    let note = &seat.events[0];
    assert_eq!(note["action"], "SH");
    assert_eq!(note["turn"]["command"], "PH");
    assert_eq!(note["confirmation"]["matched"], false);
    assert!(seat.trace().is_none());
    assert_eq!(seat.progress.locks, 1);
    assert!(seat.progress.family.is_none() && !seat.progress.opening);
}

#[test]
fn configured_opening_filter_and_pressure() {
    let mut p = policy();
    p.tactics.opening = Mode::Force;
    p.opening.allowed = Some(vec!["book_tsd".into()]);
    let mut obs = sample(Board::default());
    let book = run(&p, obs.clone(), 0);
    assert_eq!(book["opening"], "book_tsd");
    assert_eq!(book["action"], "PH");
    assert_eq!(book["plan"]["source"], "book");
    assert_eq!(book["force_met"], true);
    obs.me.delayed.push((1, 750));
    let blocked = run(&p, obs, 0);
    assert_eq!(blocked["force_met"], false);
    assert_eq!(blocked["opening_proposal"], Value::Null);
    p.opening.allowed = Some(vec!["unknown".into()]);
    assert!(validate(&p).is_err());
}

#[test]
fn configured_dig_combo_spin_evidence() {
    let mut p = policy();
    p.tactics.pc = Mode::Off;
    let mut obs = sample(quad());
    obs.me.chain.streak = 1;
    p.tactics.combo = Mode::Force;
    assert_eq!(run(&p, obs.clone(), 0)["force_met"], true);
    p.tactics.combo = Mode::Off;
    p.tactics.dig = Mode::Force;
    assert_eq!(run(&p, obs.clone(), 0)["force_met"], false);
    let dug = run(&p, obs, 1);
    assert_eq!(dug["force_met"], true);
    assert!(
        !dug["selected"]
            .as_array()
            .unwrap()
            .contains(&json!("combo"))
    );
    assert_eq!(search::configured::remaining_garbage(0b1101, 0b0101), 0b10);
    let mut board = Board::default();
    for step in include_str!("../../../../../profiles/lab/openers.txt")
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .take(5)
    {
        let piece = aotaka_protocol_tbp::piece(&json!(&step[..1])).unwrap();
        let land = moves::replay(&board, piece, &step[1..]).unwrap();
        board.lock(&land);
    }
    let mut obs = sample(board);
    obs.me.held = Some(T);
    p.tactics.dig = Mode::Off;
    p.tactics.tspin = Mode::Force;
    assert_eq!(run(&p, obs.clone(), 0)["force_met"], true);
    p.tactics.tspin = Mode::Off;
    assert!(
        !run(&p, obs, 0)["proposed"]
            .as_array()
            .unwrap()
            .contains(&json!(Tactic::Tspin))
    );
}

#[test]
fn configured_well_requires_allowed_window_and_legal_clear() {
    let mut p = policy();
    p.tactics.four_wide = Mode::Force;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]));
    let hit = run(&p, obs.clone(), 0);
    assert_eq!(hit["well"], 3);
    assert_eq!(hit["well_clears"], 1);
    assert_eq!(hit["force_met"], true);
    p.four_wide.allow_center = false;
    p.four_wide.allow_side = true;
    assert_eq!(run(&p, obs.clone(), 0)["force_met"], false);
    obs.me.board = Board([0, 0, 0, 0, 15, 15, 15, 15, 15, 15]);
    assert_eq!(run(&p, obs, 0)["well"], 0);
    let build = run(&p, sample(Board::default()), 0);
    assert!(
        build["proposed"]
            .as_array()
            .unwrap()
            .contains(&json!("four_wide"))
    );
    assert_eq!(build["force_met"], false);
}

#[test]
fn configured_actual_match_records_only_locks_and_replays() {
    let a = policy();
    let mut b = a.clone();
    b.tactics.opening = Mode::Force;
    b.search.depth = 2;
    b.visibility = Visibility::Both;
    b.opponent.enabled = true;
    let (report, trace) = play(
        23,
        &[a, b],
        [Weights::default(); 2],
        [Cadence::from(60000u32), Cadence::from(90000u32)],
    )
    .unwrap();
    let result = arena::verify(&report.log, None).unwrap();
    assert_eq!(result.summary, report.summary);
    assert_ne!(
        trace["left"].as_array().unwrap().len(),
        trace["right"].as_array().unwrap().len()
    );
    assert_eq!(trace["left"][0]["depth"], 1);
    assert_eq!(trace["right"][0]["depth"], 2);
    assert_eq!(trace["left"][0]["opponent_seen"], false);
    assert_eq!(trace["right"][0]["opponent_seen"], true);
    for side in ["left", "right"] {
        for row in trace[side].as_array().unwrap() {
            for name in ["raw", "sent", "rise"] {
                assert_eq!(row["projection"][name], row["confirmed"][name]);
            }
        }
    }
}

#[test]
fn configured_hints_respect_local_reachability_and_permissions() {
    let mut p = policy();
    p.tactics.opening = Mode::Force;
    p.opening.allowed = Some(vec![
        "cc-pc-spin-okey".into(),
        "cc-mko".into(),
        "book_tsd".into(),
    ]);
    let mut obs = sample(Board::default());
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[J]);
    let hit = run(&p, obs.clone(), 0);
    assert_eq!(hit["opening"], "cc-pc-spin-okey");
    assert!(hit["action"].as_str().unwrap().starts_with('S'));
    p.pc.allow_opening = false;
    let fallback = run(&p, obs.clone(), 0);
    assert_eq!(fallback["opening"], "cc-mko");
    p.opening.allowed = Some(vec!["book_tsd".into(), "cc-mko".into()]);
    assert_eq!(run(&p, obs.clone(), 0)["opening"], "book_tsd");
    p.opening.allowed = Some(vec!["cc-dpc".into()]);
    p.pc.allow_continuation = true;
    assert_eq!(run(&p, obs.clone(), 0)["opening"], Value::Null);
    let mut seat = Seat::new(p.clone(), Weights::default());
    seat.progress.locks = 19;
    seat.confirm(true, true, 0);
    obs.me.held = Some(I);
    seat.decide(obs, 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["opening"], "cc-dpc");
    p.tactics.opening = Mode::Off;
    let obs = sample(quad());
    assert_eq!(run(&p, obs.clone(), 0)["pc_hint"], Value::Null);
    p.pc.allow_opening = true;
    let solved = run(&p, obs.clone(), 0);
    assert_eq!(solved["pc_hint"]["source"], "pcf");
    assert_eq!(solved["pc_hint"]["selected"], true);
    p.tactics.pc = Mode::Off;
    assert_eq!(run(&p, obs, 0)["pc_hint"], Value::Null);
}

#[test]
fn configured_opening_cutoff_independent_of_failed_setup() {
    let mut p = policy();
    p.pc.allow_midgame = false;
    let mut seat = Seat::new(p, Weights::default());
    for _ in 0..10 {
        seat.decide(sample(quad()), 0, true).unwrap();
        assert_eq!(seat.trace().unwrap()["pc_enabled"], true);
        seat.confirm(false, false, 1);
    }
    seat.decide(sample(quad()), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_enabled"], false);
}

#[test]
fn configured_four_wide_construction_and_continuation() {
    let mut p = policy();
    p.tactics.four_wide = Mode::Force;
    p.four_wide.allow_center = false;
    p.four_wide.allow_side = true;
    p.tactics.pc = Mode::Off;
    p.search.depth = 3;
    p.search.width = 64;
    let mut obs = sample(Board::default());
    obs.me.queue = [L, J, I, S, T, Z];
    let built = run(&p, obs, 0);
    assert_eq!(built["force_met"], true, "{built}");
    assert_eq!(built["well_clears"], 1, "{built}");
    assert_eq!(built["well_builds"], 2);
    p.search.depth = 2;
    let mut obs = sample(Board([0, 0, 0, 0, 15, 15, 15, 15, 15, 15]));
    obs.me.queue = [I, I, L, O, T, Z];
    let continued = run(&p, obs, 0);
    assert_eq!(continued["well_clears"], 2, "{continued}");
    assert_eq!(continued["well"], 0);
}

#[test]
fn configured_masked_meter_phase_and_deadline_reserve() {
    let mut p = policy();
    p.visibility = Visibility::Own;
    p.tactics.dig = Mode::Prefer;
    p.pc.allow_opening = false;
    let mut obs = sample(quad());
    obs.me.packets = vec![3];
    obs.me.delayed = vec![(2, 1000)];
    obs.opponent = Some(obs.me.clone());
    obs.opponent_offset_ms = Some(0);
    let hidden = run(&p, obs.clone(), 1);
    assert!(hidden["turn"]["incoming"].is_null());
    assert_eq!(hidden["turn"]["opponent_seen"], false);
    assert_eq!(hidden["due"], 0);
    assert_eq!(hidden["delayed"], 0);
    assert_eq!(hidden["projection"]["cancelled"], 0);
    assert_eq!(hidden["meter_known"], false);
    assert_eq!(hidden["opponent_seen"], false);
    let mut seat = Seat::new(p.clone(), Weights::default());
    seat.restart(Some(&obs.me.board), false, None);
    seat.decide(obs.clone(), 1, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_phase"], "unknown");
    assert_eq!(seat.trace().unwrap()["pc_enabled"], false);
    seat.restart(Some(&obs.me.board), false, Some(10));
    seat.decide(obs.clone(), 1, true).unwrap();
    assert_eq!(seat.trace().unwrap()["pc_phase"], "midgame");
    assert_eq!(seat.trace().unwrap()["pc_enabled"], true);
    p.search.budget_us = 1;
    p.search.width = 256;
    p.search.depth = 6;
    let reserve = run(&p, obs, 1);
    assert_eq!(reserve["turn"]["expired"], true);
    assert_eq!(reserve["turn"]["binding"]["search"]["budget_us"], 1);
    assert_eq!(reserve["truncated"], true);
    assert!(reserve["depth"].as_u64().unwrap() >= 1);
    assert_eq!(reserve["projection"]["raw"], 10);
    assert_ne!(reserve["action"], "PH");
    if reserve["reason"] == "deadline_reserve" {
        assert_eq!(reserve["proposed"], json!([]));
        assert_eq!(reserve["retained"], json!([]));
    }
    assert!(reserve["elapsed_us"].as_u64().unwrap() >= 1);
    assert_eq!(reserve["action"], reserve["ordinary"]);
}

#[test]
fn grounded_tuck_and_protocol_witness_confirm_the_same_target() {
    let mut seat = Seat::new(policy(), Weights::default());
    let mut obs = sample(Board([3, 1, 3, 0, 2, 0, 3, 1, 3, 3]));
    obs.me.queue = [J, L, O, S, Z, T];
    obs.me.held = Some(J);
    let actual = seat.decide(obs.clone(), 0, true).unwrap();
    let note = seat.trace().unwrap();
    assert!(note["shortest_action"].is_string(), "{note}");
    let canonical = note["shortest_action"].as_str().unwrap();
    assert_ne!(actual.command(), canonical);
    assert!(seat.matches(canonical) && seat.matches(&actual.command()));
    assert_eq!(note["turn"]["command"], actual.command());
    assert_eq!(note["action"], actual.command());
    let a = moves::replay(&obs.me.board, J, &actual.path).unwrap();
    let b = moves::replay(&obs.me.board, J, &canonical[1..]).unwrap();
    assert_eq!((a.cells, a.spin), (b.cells, b.spin));
}

#[test]
fn parent_quota_keeps_a_complete_layer_and_does_not_expire_the_clock() {
    let mut p = policy();
    p.search.width = 3;
    p.search.depth = 3;
    p.tactics.pc = Mode::Off;
    let obs = sample(Board::default());
    for (limit, charged, depth) in [(1, 1, 1), (3, 1, 1), (4, 4, 2), (6, 4, 2), (7, 7, 3)] {
        p.search.max_expansions = limit;
        let note = run(&p, obs.clone(), 0);
        let work = &note["work"];
        assert_eq!(work["expansions"], charged);
        assert_eq!(work["max_expansions"], limit);
        assert_eq!(work["exhausted"], depth < 3);
        assert_eq!(
            work["stop"],
            if depth < 3 {
                "max_expansions"
            } else {
                "complete"
            }
        );
        assert_eq!(note["depth"], depth);
        assert_eq!(note["plan"]["steps"].as_array().unwrap().len(), depth);
        assert_eq!(note["turn"]["expired"], false);
        assert_eq!(note["truncated"], depth < 3);
        assert!(note["compared_roots"].as_u64().unwrap() > 1);
        let mut fixed = p.clone();
        fixed.search.max_expansions = 0;
        fixed.search.depth = depth;
        let ordinary = run(&fixed, obs.clone(), 0);
        for field in ["action", "value", "safety", "nodes", "completed_paths"] {
            assert_eq!(note[field], ordinary[field], "{limit}: {field}");
        }
    }
}

#[test]
fn wider_partial_pass_keeps_the_deeper_plan_and_reuses_the_root() {
    let obs = sample(Board::default());
    let mut p = policy();
    p.search.width = 3;
    p.search.depth = 3;
    p.search.initial_width = 1;
    // One shared root, two parents per unit of width across the next layers.
    for (limit, charged, passes, width) in
        [(5, 5, 2, 1), (10, 10, 3, 2), (13, 13, 3, 3), (0, 13, 3, 3)]
    {
        p.search.max_expansions = limit;
        let note = run(&p, obs.clone(), 0);
        let work = &note["work"];
        assert_eq!(work["expansions"], charged);
        assert_eq!(work["passes"], passes);
        assert_eq!(work["root_reuses"], passes - 1);
        assert_eq!(work["width"], width);
        assert_eq!(work["exhausted"], width < 3);
        assert_eq!(note["depth"], 3);
        let mut fixed = p.clone();
        fixed.search.initial_width = 0;
        fixed.search.max_expansions = 0;
        fixed.search.width = width;
        let expected = run(&fixed, obs.clone(), 0);
        for field in [
            "action",
            "ordinary",
            "value",
            "projection",
            "selected",
            "proposed",
            "retained",
            "compared",
            "compared_roots",
        ] {
            assert_eq!(note[field], expected[field], "{limit}: {field}");
        }
    }
}

#[test]
fn only_reuse_the_pending_answer_for_the_same_public_observation() {
    let mut p = policy();
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    let mut seat = Seat::new(p, Weights::default());
    let mut obs = sample(Board::default());
    obs.opponent = Some(obs.me.clone());
    obs.me.delayed.push((3, 42));
    // A marker on the stored trace proves the response came from the same
    // completed search, without changing the protocol on repeated suggests.
    let check = |seat: &mut Seat, obs: &Observation, garbage, meter, reuse| {
        seat.decide(obs.clone(), garbage, meter).unwrap();
        let trace = &mut seat.pending.as_mut().unwrap().trace;
        assert_eq!(trace.get("marker").is_some(), reuse);
        trace["marker"] = json!(true);
    };
    check(&mut seat, &obs, 0, true, false);
    check(&mut seat, &obs, 0, true, true);
    obs.me.delayed[0].1 += 1;
    check(&mut seat, &obs, 0, true, false);
    obs.opponent_offset_ms = Some(1);
    check(&mut seat, &obs, 0, true, false);
    obs.opponent.as_mut().unwrap().held = Some(I);
    check(&mut seat, &obs, 0, true, false);
    obs.me.bag = crate::supply::Bag::FULL;
    check(&mut seat, &obs, 0, true, false);
    obs.me.cadence = 400u32.into();
    check(&mut seat, &obs, 0, true, false);
    check(&mut seat, &obs, 0, false, false);
    check(&mut seat, &obs, 1, false, false);
    check(&mut seat, &obs, 1, false, true);
    seat.confirm(false, false, 0);
    check(&mut seat, &obs, 1, false, false);
    seat.invalidate();
    check(&mut seat, &obs, 1, false, false);
    seat.restart(Some(&obs.me.board), true, Some(0));
    check(&mut seat, &obs, 1, false, false);
}

#[test]
fn scoring_redirects_the_selected_input_and_only_values_the_current_surface() {
    let mut p = policy();
    p.tactics.pc = Mode::Off;
    p.tactics.tspin = Mode::Off;
    let empty = sample(Board::default());
    let plain = run(&p, empty.clone(), 0);
    assert!(plain.get("evaluation").is_none());
    p.scoring.columns = [-100; 10];
    p.scoring.columns[9] = 100;
    let changed = run(&p, empty.clone(), 0);
    assert_ne!(plain["action"], changed["action"]);
    let path = changed["action"]
        .as_str()
        .unwrap()
        .strip_prefix('P')
        .unwrap();
    let actual = moves::replay(&empty.me.board, I, path).unwrap();
    assert_eq!(actual.cells, [(9, 0), (9, 1), (9, 2), (9, 3)]);
    let e = &changed["evaluation"];
    assert_eq!(e["delta"]["columns"], 400);
    assert_eq!(e["delta"], e["root_delta"]);
    assert_eq!(e["reward"], 0);
    assert_eq!(e["position"], changed["value"]);

    // A constant bonus on every possible well never changes a ranking.
    // Even after three locks the entire difference must still be exactly 27.
    p.search.depth = 3;
    p.search.initial_width = 2;
    p.scoring.columns = [0; 10];
    let base = run(&p, empty.clone(), 0);
    p.scoring.well = [27; 10];
    let extra = run(&p, empty, 0);
    assert_eq!(extra["depth"], 3);
    assert_eq!(extra["action"], base["action"]);
    assert_eq!(
        extra["value"].as_i64().unwrap() - base["value"].as_i64().unwrap(),
        27
    );
    let e = &extra["evaluation"];
    assert_eq!(e["score"], extra["value"]);
    assert_eq!(
        e["score"].as_i64().unwrap(),
        e["reward"].as_i64().unwrap() + e["position"].as_i64().unwrap()
    );
}

#[test]
fn scoring_uses_net_pressure_and_only_permitted_observations() {
    let mut p = policy();
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    let mut obs = sample(quad());
    obs.me.packets.push(3);
    let mut enemy = sample(Board::default()).me;
    enemy.board.0[4] = (1 << 8) - 1;
    enemy.delayed.push((2, 100));
    obs.opponent = Some(enemy);
    let base = run(&p, obs.clone(), 0);
    p.scoring.counter_cancel = 10;
    p.scoring.rush_sent = 20;
    let pressured = run(&p, obs.clone(), 0);
    assert_eq!(
        pressured["projection"],
        json!({"raw":10,"cancelled":3,"sent":7,"rise":0})
    );
    let e = &pressured["evaluation"];
    assert_eq!(e["delta"]["counter_cancel"], 30);
    assert_eq!(e["delta"]["rush_sent"], 70);
    assert_eq!(
        pressured["value"].as_i64().unwrap() - base["value"].as_i64().unwrap(),
        100
    );

    p.opponent.enabled = false;
    let meter = run(&p, obs.clone(), 0);
    assert_eq!(meter["evaluation"]["delta"]["counter_cancel"], 30);
    assert_eq!(meter["evaluation"]["delta"]["rush_sent"], 0);
    p.visibility = Visibility::Own;
    let hidden = run(&p, obs, 0);
    assert_eq!(hidden["evaluation"]["delta"]["counter_cancel"], 0);
    assert_eq!(hidden["evaluation"]["delta"]["rush_sent"], 0);
}

#[test]
fn scoring_wait_uses_only_available_draws_and_never_charges_a_quad() {
    // Deliberately reward building height so that the best candidate waits.
    let mut p = policy();
    p.scoring.columns = [100; 10];
    p.scoring.tetris_wait_height = 4;
    p.scoring.tetris_wait = -12;
    let mut obs = sample(quad());
    obs.me.queue = [O, I, L, S, Z, T];
    let waiting = run(&p, obs.clone(), 0);
    assert_eq!(waiting["projection"]["raw"], 0);
    let spent_i = waiting["action"].as_str().unwrap().starts_with('S');
    assert_eq!(
        waiting["evaluation"]["delta"]["tetris_wait"],
        if spent_i { -24 } else { -12 }
    );
    obs.me.held = Some(L);
    let inaccessible = run(&p, obs, 0);
    assert_eq!(inaccessible["evaluation"]["delta"]["tetris_wait"], 0);
    p.scoring.columns = [0; 10];
    let cleared = run(&p, sample(quad()), 0);
    assert_eq!(cleared["projection"]["raw"], 10);
    assert_eq!(cleared["evaluation"]["delta"]["tetris_wait"], 0);
}

#[test]
fn scoring_jeopardy_charges_the_original_hold_path_only_once() {
    let mut p = policy();
    p.search.depth = 2;
    p.tactics.pc = Mode::Off;
    p.tactics.tspin = Mode::Off;
    p.scoring.jeopardy = -10;
    let mut obs = sample(Board([65535, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
    obs.me.queue = [O, I, L, S, Z, T];
    // Only the I from an empty Hold can empty the four-row well.
    obs.me.board.0[1..9].fill(15);
    let note = run(&p, obs, 0);
    let e = &note["evaluation"];
    let path = note["shortest_action"]
        .as_str()
        .unwrap_or_else(|| note["action"].as_str().unwrap());
    assert!(path.starts_with('S'), "{note}");
    assert_eq!(e["root_inputs"], path.len());
    assert_eq!(e["depth"], 2);
    assert_eq!(e["delta"]["jeopardy"], 0);
    assert_eq!(e["root_delta"]["jeopardy"], -2 * (path.len() as i32));
}

#[test]
fn configured_multi_pc_rejudges_the_route_and_obeys_the_meter() {
    use aotaka_engine::strategy::PcOrder;
    let mut p = policy();
    p.search.depth = 3;
    p.tactics.pc = Mode::Force;
    let mut obs = sample(Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]));
    obs.me.queue = [O, I, I, J, L, S];
    for order in [PcOrder::Fastest, PcOrder::Attack] {
        p.strategy.pc_order = order;
        let v = run(&p, obs.clone(), 0);
        let stats = &v["strategy"]["pc"];
        assert!(stats["legal"].as_u64().unwrap() >= 2, "{stats}");
        assert!(stats["cost"].as_u64().unwrap() >= 3);
        assert_eq!(stats["raw"], 10);
        assert_eq!(v["pc_hint"]["locks"], 3);
        assert_eq!(v["force_met"], true);
    }
    obs.me.packets.push(2);
    assert!(run(&p, obs, 0)["strategy"]["pc"].is_null());
}

#[test]
fn configured_ranked_book_selects_the_verified_geometry() {
    let mut p = policy();
    p.strategy.book_depth = 3;
    p.tactics.opening = Mode::Force;
    p.opening.allowed = Some(vec!["cc-bt-loop".into()]);
    let mut obs = sample(Board::default());
    obs.me.queue = [I, O, T, J, L, S];
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[Z]);
    let ranked = aotaka_engine::resources::ranked_opening_hints(
        &obs.me.board,
        None,
        &obs.me.queue,
        obs.me.bag,
        p.opening.allowed.as_deref(),
        &[],
        3,
    );
    let decision = run(&p, obs, 0);
    assert_eq!(decision["opening"], "cc-bt-loop");
    let action = decision["action"].as_str().unwrap();
    assert_eq!(action.starts_with('S'), ranked[0].hold);
    let actual = moves::replay(&Board::default(), ranked[0].piece, &action[1..]).unwrap();
    assert_eq!(actual.cells, ranked[0].cells);
}

#[test]
fn pc_suffix_needs_a_confirmed_unchanged_position() {
    let mut p = policy();
    p.tactics.pc = Mode::Force;
    p.strategy.pc_reuse = true;
    p.search.depth = 2;
    let mut obs = sample(Board([15, 15, 15, 15, 15, 15, 15, 15, 0, 0]));
    obs.me.held = Some(O);
    obs.me.queue = [I, O, J, S, Z, T];
    let mut s = Seat::new(p, Weights::default());
    let m = s.decide(obs.clone(), 0, true).unwrap();
    assert!(m.hold && s.progress.pc_tail.is_none());
    s.confirm(false, false, 0);
    assert!(s.progress.pc_tail.is_none());
    let m = s.decide(obs.clone(), 0, true).unwrap();
    s.confirm(true, false, 0);
    assert!(s.progress.pc_tail.is_some());
    let path = moves::replay(&obs.me.board, O, &m.path).unwrap();
    obs.me.board.lock_cells(&path.cells);
    obs.me.held = Some(I);
    obs.me.queue = [O, J, S, Z, T, L];
    let mut wrong = obs.clone();
    wrong.me.queue.swap(2, 3);
    s.decide(wrong, 0, true).unwrap();
    assert_eq!(s.trace().unwrap()["strategy"]["pc_reused"], false);
    s.decide(obs.clone(), 0, true).unwrap();
    assert_eq!(s.trace().unwrap()["strategy"]["pc_reused"], true);
    assert_eq!(s.trace().unwrap()["pc_route"], 1);
    s.restart(Some(&obs.me.board), false, Some(2));
    assert!(s.progress.pc_tail.is_none());
}

#[test]
fn decision_book_reselects_the_scored_legal_command() {
    let mut p = policy();
    p.tactics.opening = Mode::Auto;
    p.opening.allowed = Some(vec!["book_tsd".into()]);
    p.scoring.columns = [-100; 10];
    p.scoring.columns[9] = 100;
    let obs = sample(Board::default());
    let plain = run(&p, obs.clone(), 0);
    assert!(plain.get("decision").is_none());
    p.decision.book_first = true;
    let book = run(&p, obs, 0);
    assert_ne!(plain["action"], book["action"]);
    assert_eq!(book["action"], "PH");
    assert_eq!(book["opening"], "book_tsd");
    assert_eq!(book["decision"]["reason"], "book");
    assert_eq!(book["decision"]["original"]["score"], plain["value"]);
    assert_eq!(book["decision"]["chosen"]["score"], book["value"]);
    assert_eq!(book["evaluation"]["score"], book["value"]);
}

#[test]
fn decision_visits_belong_to_the_published_pass() {
    let mut p = policy();
    p.decision.safety = aotaka_engine::decision::Safety::Visits;
    p.search.width = 3;
    p.search.depth = 3;
    p.search.initial_width = 1;
    for (limit, width) in [(5, 1), (10, 2), (13, 3)] {
        p.search.max_expansions = limit;
        let note = run(&p, sample(Board::default()), 0);
        assert_eq!(note["work"]["width"], width);
        assert!(note["decision"]["chosen"]["visits"].as_u64().unwrap() > 1);
        let mut fixed = p.clone();
        fixed.search.width = width;
        fixed.search.initial_width = 0;
        fixed.search.max_expansions = 0;
        let direct = run(&fixed, sample(Board::default()), 0);
        assert_eq!(note["decision"], direct["decision"]);
        assert_eq!(note["action"], direct["action"]);
    }
}

#[test]
fn decision_commits_one_vote_per_enemy_lock_and_resets_on_restart() {
    let mut p = policy();
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    p.tactics.four_wide = Mode::Auto;
    p.decision.wide_response = true;
    p.decision.confirmations = 2;
    p.decision.belief = 20;
    let mut obs = sample(Board::default());
    let mut enemy = obs.me.clone();
    enemy.cadence.advance();
    enemy.chain.streak = 6;
    obs.opponent = Some(enemy);
    obs.opponent_offset_ms = Some(0);
    let mut seat = Seat::new(p.clone(), Weights::default());
    let read = |seat: &mut Seat, obs: &Observation| {
        seat.decide(obs.clone(), 0, true).unwrap();
        seat.trace().unwrap()["decision"].clone()
    };
    let first = read(&mut seat, &obs);
    assert_eq!(first["model"]["streak"], 1);
    assert_eq!(first, read(&mut seat, &obs));
    obs.me.cadence = 400u32.into();
    assert_eq!(first, read(&mut seat, &obs));
    seat.confirm(true, false, 0);
    let same = read(&mut seat, &obs);
    assert_eq!(same["model"]["reason"], "same_lock");
    assert_eq!(same["model"]["streak"], 1);
    obs.opponent.as_mut().unwrap().cadence.advance();
    let counter = read(&mut seat, &obs);
    assert_eq!(counter["model"]["mode"], "counter");
    assert_eq!(counter["suppressed_wide"], true);
    seat.confirm(true, false, 0);
    seat.restart(Some(&Board::default()), true, Some(0));
    assert_eq!(read(&mut seat, &obs), first);
    p.opponent.enabled = false;
    let hidden = run(&p, obs, 0);
    assert_eq!(hidden["decision"]["model"]["reason"], "no_enemy");
    assert!(hidden["decision"]["model"]["attack_posterior"].is_null());
}

#[test]
fn decision_respects_actual_pc_and_counts_only_due_rows_for_center() {
    let mut p = policy();
    p.tactics.four_wide = Mode::Auto;
    p.four_wide.allow_midgame = true;
    p.tactics.pc = Mode::Force;
    p.decision.after_pc = aotaka_engine::decision::AfterPc::Seed;
    p.decision.safety = aotaka_engine::decision::Safety::Center;
    let mut obs = sample(quad());
    obs.me.packets.push(3);
    obs.me.delayed.push((4, 500));
    let note = run(&p, obs, 0);
    let d = &note["decision"];
    assert_eq!(d["incoming"], 3);
    assert_eq!(d["chosen"]["forced"], true);
    assert_eq!(d["chosen"]["spike"], 3);
    assert_eq!(d["chosen"]["cancelled"], 7);
    assert_eq!(d["chosen"]["pending"], 0);
    assert_eq!(d["chosen"]["center"], 0);
    let mut seat = Seat::new(p, Weights::default());
    let empty = sample(Board::default());
    seat.decide(sample(quad()), 0, true).unwrap();
    seat.confirm(false, false, 0);
    seat.decide(empty.clone(), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["decision"]["model"]["mode"], "normal");
    seat.confirm(false, true, 0);
    seat.decide(empty.clone(), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["decision"]["model"]["mode"], "seed");
    seat.restart(Some(&empty.me.board), false, Some(2));
    seat.decide(empty, 0, true).unwrap();
    assert_eq!(seat.trace().unwrap()["decision"]["model"]["mode"], "normal");
}

#[test]
fn decision_relative_clock_alone_does_not_freeze_the_enemy_read() {
    let mut p = policy();
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    p.decision.wide_response = true;
    p.decision.confirmations = 2;
    let mut obs = sample(Board::default());
    let mut enemy = obs.me.clone();
    enemy.chain.streak = 6;
    obs.opponent = Some(enemy);
    obs.opponent_offset_ms = Some(0);
    let mut seat = Seat::new(p, Weights::default());
    seat.decide(obs.clone(), 0, true).unwrap();
    seat.confirm(true, false, 0);
    obs.opponent.as_mut().unwrap().chain.streak += 1;
    seat.decide(obs, 0, true).unwrap();
    assert_eq!(
        seat.trace().unwrap()["decision"]["model"]["mode"],
        "counter"
    );
}

#[test]
fn decision_center_uses_first_lock_rise_once() {
    let mut p = policy();
    p.decision.safety = aotaka_engine::decision::Safety::Center;
    p.scoring.columns = [-100; 10];
    p.scoring.columns[3] = 100;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 0, 0, 0]));
    obs.me.queue = [I, O, L, S, Z, T];
    obs.me.packets.push(18);
    let note = run(&p, obs, 0);
    let d = &note["decision"];
    assert_eq!(d["reason"], "center", "{d}");
    assert_eq!(d["original"]["center"], 22);
    assert_eq!(d["original"]["rise"], 18);
    assert_eq!(d["original"]["pending"], 0);
    assert!(d["chosen"]["center"].as_u64().unwrap() <= 20);
}

#[test]
fn plan_follows_one_visible_path_above_unknown_garbage() {
    let mut p = policy();
    p.visibility = Visibility::Meter;
    p.tactics.pc = Mode::Off;
    p.search.depth = 4;
    p.search.initial_width = 2;
    p.search.width = 7;
    let mut obs = sample(Board::default());
    obs.me.packets.push(3);
    let trace = run(&p, obs.clone(), 0);
    let plan = &trace["plan"];
    assert_eq!(plan["source"], "ordinary");
    assert_eq!(plan["available"], 0);
    let steps = plan["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(steps[0]["rise"], 3);
    let mut board = obs.me.board;
    let mut queue = obs.me.queue.into_iter();
    let mut held = None;
    let mut offset = 0u8;
    for (i, step) in steps.iter().enumerate() {
        let current = queue.next().unwrap();
        let hold = step["hold"].as_bool().unwrap();
        let piece = if hold {
            held.replace(current)
                .unwrap_or_else(|| queue.next().unwrap())
        } else {
            current
        };
        assert_eq!(step["piece"], format!("{piece:?}"));
        let cells = serde_json::from_value::<[(u8, u8); 4]>(step["cells"].clone()).unwrap();
        if i == 0 {
            let command = trace["action"].as_str().unwrap();
            assert_eq!(hold, command.starts_with('S'));
            assert_eq!(
                moves::replay(&board, piece, &command[1..]).unwrap().cells,
                cells
            );
        }
        let physical = Board(board.0.map(|col| (col << offset) | ((1u64 << offset) - 1)));
        assert!(
            moves::generate(&physical, piece)
                .iter()
                .any(|mv| mv.cells == cells
                    && step["spin"] == format!("{:?}", mv.spin).to_ascii_lowercase())
        );
        let lines = board.lock_cells(&cells.map(|(x, y)| (x, y - offset)));
        assert_eq!(step["lines"], lines);
        assert_eq!(step["board"], json!(board.0));
        offset += step["rise"].as_u64().unwrap() as u8;
        assert_eq!(step["virtual_rise"], offset);
    }
}

#[test]
fn search_interval_counts_replacements_until_lock_or_restart() {
    let mut p = policy();
    p.visibility = Visibility::Meter;
    let mut seat = Seat::new(p, Weights::default());
    let mut obs = sample(Board::default());
    seat.decide(obs.clone(), 0, true).unwrap();
    let first = seat.trace().unwrap().clone();
    seat.decide(obs.clone(), 0, true).unwrap();
    assert_eq!(seat.trace().unwrap(), &first);
    seat.invalidate();
    obs.me.packets.push(2);
    seat.decide(obs.clone(), 0, true).unwrap();
    let next = seat.trace().unwrap();
    let sum = first["work"]["expansions"].as_u64().unwrap()
        + next["work"]["expansions"].as_u64().unwrap();
    let interval = &next["interval"];
    assert_eq!(interval["unit"], "beam_parents");
    assert_eq!(interval["workers"], 1);
    assert_eq!(interval["samples"], 2);
    assert_eq!(interval["cache_hits"], 1);
    assert_eq!(interval["work"], sum);
    #[cfg(not(target_arch = "wasm32"))]
    assert!(interval["elapsed_us"].is_u64());
    seat.decide(obs.clone(), 0, true).unwrap();
    let actual = seat.confirm(false, false, 0).unwrap();
    assert_eq!(actual["interval"]["work"], sum);
    assert_eq!(actual["interval"]["cache_hits"], 2);
    for _ in 0..2 {
        seat.decide(obs.clone(), 0, true).unwrap();
        let note = seat.trace().unwrap();
        assert_eq!(note["interval"]["samples"], 1);
        assert_eq!(note["interval"]["work"], note["work"]["expansions"]);
        assert_eq!(note["interval"]["cache_hits"], 0);
        seat.restart(Some(&obs.me.board), true, Some(0));
    }
}

#[test]
fn training_keeps_gain_with_its_scored_continuation() {
    let mut p = policy();
    p.search.depth = 3;
    p.search.width = 3;
    p.training_trace = true;
    p.scoring.well = [27; 10];
    let trace = run(&p, sample(quad()), 0);
    let report = &trace["training"];
    let candidates = report["candidates"].as_array().unwrap();
    let selected = &candidates[report["selected"].as_u64().unwrap() as usize];
    assert_eq!(selected["input"], trace["action"]);
    assert_eq!(selected["score"], trace["value"]);
    assert_eq!(selected["gain"], trace["evaluation"]["reward"]);
    assert_eq!(selected["position"], trace["evaluation"]["position"]);
    assert!(candidates.iter().any(|c| c["score"].is_null()));
    for c in candidates {
        assert_eq!(c["hold"], c["input"].as_str().unwrap().starts_with('S'));
        if let Some(score) = c["score"].as_i64() {
            assert_eq!(
                score,
                c["gain"].as_i64().unwrap() + c["position"].as_i64().unwrap()
            );
        } else {
            assert!(c["gain"].is_null() && c["position"].is_null());
        }
    }
}

#[test]
fn exploration_shares_work_and_publishes_a_single_legal_witness() {
    use aotaka_engine::exploration::Algorithm;
    let mut p = policy();
    p.exploration.algorithm = Algorithm::Graph;
    p.exploration.horizon = 3;
    p.training_trace = true;
    p.search.max_expansions = 64;
    let mut changed = false;
    for seed in 0..12 {
        let supply = crate::supply::Supply::new(seed);
        let mut obs = sample(Board::default());
        obs.me.queue = supply.visible();
        obs.me.bag = supply.bag;
        let trace = run(&p, obs.clone(), 0);
        let exploration = &trace["exploration"];
        let charged = exploration["expansions"].as_u64().unwrap();
        assert!(charged > 0 && charged <= 19);
        assert_eq!(trace["work"]["expansions"], charged + 1);
        if exploration["applied"] == true {
            assert_ne!(trace["action"], trace["ordinary"]);
            assert_eq!(
                exploration["command"],
                trace["shortest_action"]
                    .as_str()
                    .unwrap_or_else(|| trace["action"].as_str().unwrap())
            );
            let training = &trace["training"];
            assert_eq!(
                training["candidates"][training["selected"].as_u64().unwrap() as usize]["input"],
                trace["action"]
            );
            let input = Input::decode(trace["action"].as_str().unwrap().into()).unwrap();
            let mv = moves::replay(
                &obs.me.board,
                obs.me.queue[usize::from(input.hold)],
                &input.path,
            )
            .unwrap();
            assert_eq!(trace["plan"]["steps"][0]["cells"], json!(mv.cells));
            changed = true;
            break;
        }
    }
    assert!(changed);
    p.search.max_expansions = 1;
    let trace = run(&p, sample(quad()), 0);
    assert_eq!(trace["work"]["expansions"], 1);
    assert_eq!(trace["exploration"]["expansions"], 0);
    assert_eq!(trace["exploration"]["applied"], false);
    assert_eq!(trace["projection"]["raw"], 10);
}

#[test]
fn exploration_promotes_only_an_actual_matching_lock() {
    use aotaka_engine::exploration::Algorithm;
    let mut p = policy();
    p.exploration.algorithm = Algorithm::Graph;
    p.exploration.horizon = 2;
    p.exploration.width = 64;
    p.exploration.expansions = 80;
    p.exploration.capacity = 8192;
    let replay = |matched: bool, restart: bool, delay: u32| {
        let mut supply = crate::supply::Supply::new(5);
        let mut obs = sample(Board::default());
        obs.me.queue = supply.visible();
        obs.me.bag = supply.bag;
        obs.me.delayed = vec![(2, 800)];
        let mut seat = Seat::new(p.clone(), Weights::default());
        let action = seat.decide(obs.clone(), 0, true).unwrap();
        let piece = supply.take(action.hold);
        let mv = moves::replay(&obs.me.board, piece, &action.path).unwrap();
        obs.me.board.judge(&mv).unwrap();
        obs.me.queue = supply.visible();
        obs.me.held = supply.held;
        obs.me.bag = supply.bag;
        obs.me.cadence.advance();
        obs.me.delayed = vec![(2, delay)];
        seat.confirm(matched, false, 0);
        if restart {
            seat.restart(Some(&obs.me.board), false, None);
        }
        seat.decide(obs, 0, true).unwrap();
        seat.trace().unwrap()["exploration"].clone()
    };
    let report = replay(true, false, 300);
    assert_eq!(report["compatible"], true, "{report}");
    assert_eq!(report["rerooted"], true, "{report}");
    assert!(report["hits"].as_u64().unwrap() > 0);
    assert_eq!(replay(false, false, 300)["compatible"], false);
    assert_eq!(replay(true, true, 300)["compatible"], false);
    assert_eq!(replay(true, false, 301)["compatible"], false);
}

#[test]
fn campaign_wide_uses_same_well_and_confirms_only_the_first_lock() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.tactics.pc = Mode::Off;
    p.tactics.four_wide = Mode::Force;
    p.search.depth = 2;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]));
    obs.me.queue = [I, I, I, I, L, J];
    let mut s = Seat::new(p, Weights::default());
    let input = s.decide(obs.clone(), 0, true).unwrap();
    assert!(!input.hold);
    let initial = s.trace().unwrap();
    let campaign = &initial["campaign"];
    assert_eq!(initial["well_clears"], 2, "{initial}");
    assert_eq!(campaign["resumed"], false);
    assert_eq!(campaign["line"].as_array().unwrap().len(), 2);
    assert_eq!(campaign["line"][0], campaign["first"]);
    assert_eq!(campaign["ren_coverage"]["well"], 3);
    assert_eq!(campaign["ren_coverage"]["hits"], 1);
    assert_eq!(campaign["ren_coverage"]["in_well"], 1);
    assert!(s.progress.campaign.is_none());
    let confirmed = s.confirm(true, false, 0).unwrap();
    assert_eq!(confirmed["campaign"]["confirmation"], "carried");
    let placed = moves::replay(&obs.me.board, I, &input.path).unwrap();
    assert_eq!(obs.me.board.judge(&placed), Ok(1));
    obs.me.chain.score(1, placed.spin, false);
    obs.me.queue = [I, I, I, L, J, Z];
    obs.me.cadence.advance();
    for cause in [
        "preview",
        "board",
        "hold_or_chain",
        "meter",
        "rotations",
        "cadence",
    ] {
        let mut bad = obs.clone();
        match cause {
            "preview" => bad.me.queue.swap(2, 3),
            "board" => bad.me.board.0[1] |= 8,
            "hold_or_chain" => bad.me.held = Some(T),
            "cadence" => bad.me.cadence = 250u32.into(),
            "meter" => bad.me.delayed.push((3, 150)),
            _ => bad.me.rotations = moves::Rotations::Jstris180,
        }
        s.decide(bad, 0, true).unwrap();
        let c = &s.trace().unwrap()["campaign"];
        assert_eq!(c["reset"], cause, "{c}");
        assert_eq!(c["resumed"], false);
    }
    s.decide(obs.clone(), 0, true).unwrap();
    let c = &s.trace().unwrap()["campaign"];
    assert_eq!(c["resumed"], true, "{c}");
    assert_eq!(c["followed"], 1);
    s.confirm(false, false, 0);
    assert!(s.progress.campaign.is_none());
    s.decide(obs.clone(), 0, true).unwrap();
    s.confirm(true, false, 2);
    assert!(s.progress.campaign.is_none());
    s.decide(obs.clone(), 0, true).unwrap();
    s.confirm(true, false, 0);
    assert!(s.progress.campaign.is_some());
    s.restart(Some(&obs.me.board), false, Some(2));
    assert!(s.progress.campaign.is_none());
}

#[test]
fn campaign_exposes_only_judged_attack_and_dig_on_the_selected_line() {
    let mut p = policy();
    p.tactics.dig = Mode::Force;
    p.tactics.pc = Mode::Off;
    let mut obs = sample(quad());
    obs.me.packets = vec![3];
    let plain = run(&p, obs.clone(), 0b1011);
    assert!(plain.get("campaign").is_none());
    p.strategy.campaign.enabled = true;
    let v = run(&p, obs.clone(), 0b1011);
    let c = &v["campaign"];
    assert_eq!(c["dug"], 3);
    assert_eq!(c["sent"], 7);
    assert_eq!(c["cancelled"], 3);
    assert_eq!(c["full_spins"], 0);
    assert_eq!(v["plan"]["steps"][0]["dig"], c["dug"]);
    p.search.max_expansions = 1;
    p.search.depth = 3;
    let v = run(&p, obs, 0b1011);
    assert_eq!(v["work"]["expansions"], 1);
    assert!(v["campaign"]["ren_coverage"].is_null());
    assert_eq!(v["campaign"]["line"].as_array().unwrap().len(), 1);
}

#[test]
fn campaign_real_spins_need_a_path_and_an_available_t() {
    let mut p = policy();
    p.tactics.pc = Mode::Off;
    p.tactics.tspin = Mode::Force;
    p.strategy.campaign.enabled = true;
    let mut obs = sample(Board([15, 15, 15, 23, 0, 7, 15, 15, 15, 15]));
    obs.me.queue = [T, I, J, S, Z, L];
    for _ in 0..2 {
        let note = run(&p, obs.clone(), 0);
        assert_eq!(note["campaign"]["full_spins"], 1, "{note}");
        let path = note["action"].as_str().unwrap();
        let mv = moves::replay(&obs.me.board, T, &path[1..]).unwrap();
        assert_eq!(mv.spin, crate::Spin::Full);
        let mut board = obs.me.board;
        assert_eq!(board.judge(&mv), Ok(2));
        obs.me.board.0.reverse();
    }
    obs.me.queue = [O, L, I, S, Z, J];
    let miss = run(&p, obs, 0);
    assert_eq!(miss["campaign"]["full_spins"], 0);
    assert_eq!(miss["force_met"], false);
}

#[test]
fn campaign_resources_obey_phase_and_parent_quota() {
    let mut p = policy();
    p.tactics.pc = Mode::Force;
    p.pc.allow_continuation = true;
    p.strategy.pc_chain = true;
    p.strategy.book_mirror = true;
    p.search.depth = 3;
    let mut obs = sample(Board([3, 3, 3, 3, 0, 0, 0, 0, 0, 0]));
    obs.me.queue = [O, I, I, J, L, S];
    let checked = run(&p, obs.clone(), 0);
    assert_eq!(checked["resources"]["pc_chain"], true);
    assert!(checked["resources"]["pc_reset"].is_object(), "{checked}");
    assert!(checked["strategy"]["pc"]["legal"].as_u64().unwrap() > 0);
    assert_eq!(checked["force_met"], true, "{checked}");
    assert_eq!(checked["resources"]["book_mirror"], false);
    p.pc.allow_continuation = false;
    assert_eq!(run(&p, obs.clone(), 0)["resources"]["pc_chain"], false);
    p.pc.allow_continuation = true;
    p.search.max_expansions = 1;
    let capped = run(&p, obs, 0);
    assert_eq!(capped["resources"]["unbounded"], false);
    assert_eq!(capped["resources"]["pc_chain"], false);
}

#[test]
fn campaign_donation_continues_through_a_real_double_and_quad() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.search.depth = 4;
    p.search.width = 48;
    p.tactics.pc = Mode::Off;
    p.tactics.tspin = Mode::Force;
    let mut obs = sample(Board([63, 63, 63, 31, 31, 31, 15, 0, 15, 63]));
    obs.me.queue = [S, J, T, I, L, O];
    let selected = run(&p, obs.clone(), 0);
    let steps = selected["plan"]["steps"].as_array().unwrap();
    let line = selected["campaign"]["line"].as_array().unwrap();
    assert_eq!(line.len(), 4);
    assert_eq!(line.len(), steps.len());
    let mut cursor = 0;
    let mut state = obs.me;
    let mut total = 0;
    for (step, event) in steps.iter().zip(line) {
        let draw = aotaka_engine::preview::draw(
            &state.queue[cursor..],
            state.held,
            step["hold"].as_bool().unwrap(),
        )
        .unwrap();
        let mv = moves::generate(&state.board, draw.piece)
            .into_iter()
            .find(|m| {
                json!(m.cells) == step["cells"]
                    && format!("{:?}", m.spin).to_ascii_lowercase() == step["spin"]
            })
            .unwrap();
        cursor += draw.consumed;
        state.held = draw.stored;
        let n = state.board.judge(&mv).unwrap();
        assert_eq!(step["lines"], n);
        let raw = state
            .chain
            .score(n, mv.spin, state.board == Board::default())
            .total();
        assert_eq!(event["raw"], raw);
        assert_eq!(event["sent"], raw);
        total += raw;
    }
    assert_eq!(selected["campaign"]["sent"], total);
    assert_eq!(selected["campaign"]["full_spins"], 1, "{steps:?}");
    assert_eq!(steps[2]["lines"], 2, "{steps:?}");
    assert_eq!(steps[3]["lines"], 4);
    assert!(
        !selected["campaign"]["alternatives"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    for alt in selected["campaign"]["alternatives"].as_array().unwrap() {
        assert_ne!(alt["action"], selected["action"]);
        assert_eq!(alt["line"].as_array().unwrap().len(), 4);
        let action = alt["action"].as_str().unwrap();
        assert!(
            moves::replay(
                &Board([63, 63, 63, 31, 31, 31, 15, 0, 15, 63]),
                if action.starts_with('S') { J } else { S },
                &action[1..]
            )
            .is_some()
        );
    }
}

#[test]
fn campaign_ren_estimates_one_missing_reveal_only() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.search.depth = 5;
    p.search.width = 32;
    p.tactics.pc = Mode::Off;
    p.tactics.combo = Mode::Force;
    p.tactics.four_wide = Mode::Auto;
    let mut obs = sample(Board([255, 255, 255, 0, 0, 0, 0, 255, 255, 255]));
    obs.me.queue = [I, T, S, J, L, Z];
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[I, O]);
    let note = run(&p, obs, 0);
    let r = &note["campaign"]["ren_coverage"];
    assert_eq!(r["known"], false, "{note}");
    assert_eq!(r["possible"], 2);
    assert!(r["hits"].as_u64().unwrap() <= 2);
}

#[test]
fn campaign_pc_chain_tracks_forced_seventh_into_a_full_bag() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.strategy.pc_chain = true;
    p.pc.allow_continuation = true;
    p.tactics.pc = Mode::Force;
    p.search.depth = 2;
    let mut obs = sample(Board([3, 3, 3, 3, 1, 1, 1, 1, 0, 0]));
    obs.me.queue = [O, I, J, L, S, Z];
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[T]);
    let tr = run(&p, obs.clone(), 0);
    assert_eq!(tr["resources"]["pc_reset"]["two_line_total"], 7, "{tr}");
    assert_eq!(tr["plan"]["steps"][1]["pc"], true);
    assert_eq!(tr["plan"]["steps"].as_array().unwrap().len(), 2);
    obs.me.bag = Default::default();
    assert_eq!(
        run(&p, obs.clone(), 0)["resources"]["pc_reset"]["two_line_total"],
        0
    );
    p.pc.allow_midgame = false;
    let mut seat = Seat::new(p, Weights::default());
    seat.restart(Some(&obs.me.board), false, Some(9));
    seat.decide(obs, 0, true).unwrap();
    let tr = seat.trace().unwrap();
    assert_eq!(tr["pc_route"], 0, "{tr}");
    assert_eq!(tr["force_met"], false);
    assert_ne!(tr["campaign"]["line"][1]["kind"], "pc");
}

#[test]
fn campaign_wide_threshold_and_ply_apply_to_proof_and_plan() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.tactics.pc = Mode::Off;
    p.tactics.four_wide = Mode::Force;
    p.search.depth = 2;
    let mut obs = sample(Board([255, 255, 255, 0, 0, 0, 0, 255, 255, 255]));
    obs.me.queue = [I, I, I, I, L, J];
    p.strategy.campaign.danger = 6;
    let low = run(&p, obs.clone(), 0);
    assert_eq!(low["force_met"], false, "{low}");
    assert!(low["campaign"]["first"]["channel"].is_null());
    p.strategy.campaign.danger = 9;
    let active = run(&p, obs.clone(), 0);
    assert_eq!(active["well_clears"], 2);
    assert!(
        active["campaign"]["ren_coverage"]["score"]
            .as_i64()
            .unwrap()
            > 0
    );
    let mut seat = Seat::new(p, Weights::default());
    seat.restart(Some(&obs.me.board), false, Some(9));
    seat.decide(obs, 0, true).unwrap();
    let tr = seat.trace().unwrap();
    assert_eq!(tr["well_clears"], 1, "{tr}");
    assert!(tr["campaign"]["line"][1]["channel"].is_null());
}

#[test]
fn campaign_siblings_compare_hold_and_no_legal_clear_before_penalizing_a_cut() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.tactics.pc = Mode::Off;
    p.strategy.campaign.ren_cut = 11;
    let mut obs = sample(Board::default());
    obs.me.chain.streak = 4;
    obs.me.queue = [O, L, S, Z, J, T];
    obs.me.held = Some(I);
    let empty = run(&p, obs.clone(), 0);
    assert_eq!(empty["campaign"]["first"]["can_continue"], false, "{empty}");
    assert_eq!(empty["campaign"]["first"]["ren_cost"], 0);
    obs.me.board = quad();
    let available = run(&p, obs, 0);
    assert!(available["action"].as_str().unwrap().starts_with('S'));
    let alts = available["campaign"]["alternatives"].as_array().unwrap();
    assert!(
        alts.iter()
            .any(|a| a["can_continue"] == true && a["ren_cost"] == 33),
        "{available}"
    );
}

#[test]
fn campaign_compound_spins_are_verified_before_scoring_the_next_lock() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.tactics.pc = Mode::Off;
    p.tactics.tspin = Mode::Force;
    p.search.width = 32;
    for cols in [
        [31, 31, 21, 0, 5, 15, 15, 15, 15, 15],
        [7, 4, 16, 31, 31, 31, 31, 31, 31, 31],
        [31, 31, 29, 16, 5, 7, 31, 31, 31, 31],
        [63, 63, 63, 33, 10, 15, 63, 63, 63, 63],
    ] {
        let mut obs = sample(Board(cols));
        obs.me.queue = [T, T, L, I, Z, O];
        for _ in 0..2 {
            p.search.depth = 1;
            let hint = run(&p, obs.clone(), 0);
            assert_eq!(hint["campaign"]["next"]["spin_lines"], 2, "{hint}");
            assert_eq!(hint["campaign"]["full_spins"], 1);
            p.search.depth = 2;
            let tr = run(&p, obs.clone(), 0);
            assert_eq!(tr["campaign"]["full_spins"], 2, "{tr}");
            let mut b = obs.me.board;
            for step in tr["plan"]["steps"].as_array().unwrap() {
                let m = moves::generate(&b, T)
                    .into_iter()
                    .find(|m| m.spin == crate::Spin::Full && json!(m.cells) == step["cells"])
                    .unwrap();
                assert_eq!(moves::replay(&b, T, &m.path), Some(m.clone()));
                let n = b.judge(&m).unwrap();
                assert!(n >= 2);
                assert_eq!(step["lines"], n);
            }
            obs.me.board.0.reverse();
        }
    }
}

#[test]
fn campaign_pc_exclusion_preserves_judged_attack_and_suppresses_chain_terms() {
    let mut p = policy();
    p.tactics.pc = Mode::Force;
    p.strategy.campaign.enabled = true;
    let mut obs = sample(quad());
    obs.me.chain = Chain {
        streak: 3,
        b2b: true,
    };
    let paired = run(&p, obs.clone(), 0);
    p.strategy.pc_exclusive = true;
    let exclusive = run(&p, obs, 0);
    assert_eq!(paired["projection"], exclusive["projection"]);
    let a = &paired["campaign"]["first"];
    let b = &exclusive["campaign"]["first"];
    assert_eq!(b["pc"], true);
    assert_eq!(b["exclusive"], true);
    assert!(a["gain"].as_i64().unwrap() > b["gain"].as_i64().unwrap());
    assert!(exclusive["campaign"]["next"].is_null());
}

#[test]
fn campaign_next_lock_weighs_real_relief_without_adding_it_to_actual_attack() {
    let mut p = policy();
    p.tactics.pc = Mode::Off;
    p.tactics.dig = Mode::Force;
    p.strategy.campaign.enabled = true;
    p.strategy.campaign.chain = 0;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]));
    obs.me.queue = [I, I, I, I, L, J];
    let tr = run(&p, obs.clone(), 0b1111);
    assert_eq!(tr["campaign"]["dug"], 1);
    assert_eq!(tr["campaign"]["next"]["relief"], 1);
    assert_eq!(tr["campaign"]["next"]["score"], p.strategy.campaign.defense);
    let actual = tr["projection"].clone();
    p.search.max_expansions = 1;
    let capped = run(&p, obs, 0b1111);
    assert_eq!(capped["work"]["expansions"], 1);
    assert_eq!(actual, capped["projection"]);
    assert!(capped["campaign"]["next"].is_null());
    assert_eq!(
        tr["value"].as_i64().unwrap() - capped["value"].as_i64().unwrap(),
        i64::from(p.strategy.campaign.defense)
    );
}

#[test]
fn campaign_parallel_pc_preserves_selected_input_and_confirmed_path() {
    let mut p = policy();
    p.strategy.campaign.enabled = true;
    p.tactics.pc = Mode::Force;
    p.strategy.pc_chain = true;
    p.pc.allow_continuation = true;
    p.search.depth = 2;
    let mut obs = sample(Board([3, 3, 3, 3, 1, 1, 1, 1, 0, 0]));
    obs.me.queue = [O, I, J, L, S, Z];
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[T]);
    let confirmed = |p: &Policy, obs: &Observation, workers| {
        let mut s = Seat::new(p.clone(), Weights::default());
        s.progress.pc_workers = workers;
        let a = s.decide(obs.clone(), 0, true).unwrap();
        let chosen = obs.me.queue[usize::from(a.hold)];
        let m = moves::replay(&obs.me.board, chosen, &a.path).unwrap();
        let mut board = obs.me.board;
        board.judge(&m).unwrap();
        s.confirm(true, board == Board::default(), 0).unwrap()
    };
    for rotation in [moves::Rotations::Quarter, moves::Rotations::Jstris180] {
        obs.me.rotations = rotation;
        let serial = confirmed(&p, &obs, 1);
        let parallel = confirmed(&p, &obs, 2);
        assert_eq!(serial["resources"]["pc_parallel"], false);
        assert_eq!(parallel["resources"]["pc_parallel"], true);
        assert_eq!(
            serial["resources"]["pc_reset"],
            parallel["resources"]["pc_reset"]
        );
        for key in ["action", "campaign", "plan", "value", "selected"] {
            assert_eq!(serial[key], parallel[key], "{key}");
        }
    }
    p.strategy.pc_overlap = true;
    p.strategy.pc_expectimax = true;
    let one = confirmed(&p, &obs, 1);
    let two = confirmed(&p, &obs, 2);
    assert_eq!(one["pc_overlap"], false);
    assert_eq!(two["pc_overlap"], true);
    assert_eq!(one["action"], two["action"]);
    assert_eq!(one["resources"]["pc_reset"], two["resources"]["pc_reset"]);
    assert!(
        two["resources"]["pc_reset"]["expectation"]["outcomes"]
            .as_u64()
            .unwrap()
            > 0
    );
    let mut delayed = obs.clone();
    delayed.me.delayed.push((3, 200));
    assert_eq!(confirmed(&p, &delayed, 2)["pc_overlap"], false);
    p.search.max_expansions = 1;
    assert_eq!(confirmed(&p, &obs, 2)["resources"]["pc_parallel"], false);
    p.search.max_expansions = 0;
    let periods = [Cadence::from(15000u32); 2];
    let weights = [Weights::default(); 2];
    let ps = [p.clone(), p.clone()];
    let (serial, _) = play(42, &ps, weights, periods).unwrap();
    let (parallel, _) = play_with_workers(42, &ps, weights, periods, 2).unwrap();
    assert_eq!(serial.log, parallel.log);
    assert!(play_with_workers(42, &ps, weights, periods, 3).is_err());
    let (serial, _) = play_with_motion(42, &ps, weights, periods, 1, true).unwrap();
    let (parallel, _) = play_with_motion(42, &ps, weights, periods, 2, true).unwrap();
    assert_eq!(serial.log, parallel.log);
    assert!(serial.log.lines().next().unwrap().ends_with(" 0 3"));
    assert!(serial.log.starts_with("tm-local-v4 "));
    assert!(serial.log.contains('F'));
    assert!(arena::verify(&serial.log.replacen(" 0 3\n", " 0 1\n", 1), None).is_err());
    assert_eq!(
        arena::verify(&serial.log, None).unwrap().summary,
        serial.summary
    );
    p.offline = false;
    assert!(play_with_motion(42, &[ps[0].clone(), p.clone()], weights, periods, 1, true).is_err());
    assert!(play_with_workers(42, &[p.clone(), p], weights, periods, 2).is_err());
}

fn adaptive_row(trace: &Value) -> &Value {
    let rows = trace["decision"]["adaptive"]["rows"].as_array().unwrap();
    let mut selected = rows.iter().filter(|r| r["selected"] == true);
    let row = selected.next().unwrap();
    assert!(selected.next().is_none());
    assert_eq!(row["root"], trace["decision"]["chosen"]["root"]);
    assert_eq!(row["input"], trace["action"]);
    assert_eq!(row["depth"], trace["depth"]);
    assert_eq!(row["score"], trace["value"]);
    row
}

#[test]
fn adaptive_uses_judged_deltas_before_any_tactical_weight() {
    let mut p = policy();
    p.decision.adaptive = true;
    p.strategy.campaign.enabled = true;
    p.strategy.pc_exclusive = true;
    p.tactics.dig = Mode::Force;
    let mut obs = sample(quad());
    obs.me.chain = Chain {
        streak: 3,
        b2b: true,
    };
    obs.me.packets.push(3);
    obs.me.delayed.push((4, 500));
    for pc in [false, true] {
        obs.me.board.0[0] = if pc { 15 } else { 31 };
        let trace = run(&p, obs.clone(), 0b1011);
        let row = adaptive_row(&trace);
        assert_eq!(row["kind"], trace["campaign"]["first"]["kind"]);
        assert_eq!(row["due"], 3);
        assert_eq!(row["dug"], 3);
        assert_eq!(row["exclusive"], pc);
        // Actual PC replaces the ordinary four lines and both increments.
        assert_eq!(row["ren_delta"], i32::from(!pc));
        assert_eq!(row["chain_delta"], i32::from(!pc));
        assert_eq!(row["ren"], 4);
        assert_eq!(row["bank"], 1);
        assert_eq!(row["released"], 0);
        assert_eq!(trace["projection"]["raw"], if pc { 10 } else { 6 });
        assert_eq!(trace["projection"]["cancelled"], if pc { 7 } else { 6 });
        assert_eq!(trace["decision"]["chosen"]["pending"], 0);
        assert_eq!(trace["projection"]["sent"], if pc { 3 } else { 0 });
    }
}

#[test]
fn adaptive_future_belongs_to_one_completed_branch_and_stops_at_three() {
    let mut p = policy();
    p.search.depth = 4;
    p.search.width = 12;
    p.search.initial_width = 2;
    p.training_trace = true;
    p.tactics.pc = Mode::Off;
    p.tactics.dig = Mode::Force;
    p.strategy.campaign.enabled = true;
    p.decision.adaptive = true;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 15, 15, 15]));
    obs.me.queue = [I, I, I, I, L, J];
    obs.me.chain.streak = 2;
    obs.me.delayed.push((2, 1500));
    let note = run(&p, obs.clone(), 15);
    let row = adaptive_row(&note);
    let steps = note["plan"]["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 4);
    assert_eq!(row["kind"], note["campaign"]["first"]["kind"]);
    assert_eq!(row["slots"], note["campaign"]["first"]["potential"]);
    assert_eq!(row["inputs"], note["evaluation"]["root_inputs"]);
    assert_eq!(row["timing_ms"], 0);
    let training = &note["training"];
    let selected = &training["candidates"][training["selected"].as_u64().unwrap() as usize];
    assert_eq!(selected["input"], note["action"]);
    assert_eq!(selected["score"], row["score"]);
    for k in ["sent", "cancelled"] {
        assert_eq!(note["projection"][k], steps[0][k]);
        let sum = steps[1][k].as_u64().unwrap() + steps[2][k].as_u64().unwrap();
        assert_eq!(row[format!("future_{k}")], sum);
    }
    assert!(steps[3]["sent"].as_u64().unwrap() > 0);
    p.search.max_expansions = 1;
    let short = run(&p, obs, 15);
    let r = adaptive_row(&short);
    assert_eq!(r["depth"], 1);
    assert_eq!(r["future_sent"], 0);
    assert_eq!(r["future_cancelled"], 0);
    assert_eq!(short["work"]["expansions"], 1);
}

#[test]
fn adaptive_no_observation_means_no_meter_enemy_or_cache_leak() {
    let mut p = policy();
    p.decision.adaptive = true;
    p.visibility = Visibility::Meter;
    let mut seat = Seat::new(p.clone(), Weights::default());
    let empty = sample(Board::default());
    let mut unknown = empty.clone();
    unknown.me.packets = vec![19];
    unknown.me.delayed = vec![(8, 50)];
    unknown.opponent = Some(sample(quad()).me);
    unknown.opponent_offset_ms = Some(0);
    let chosen = seat.decide(unknown.clone(), 0, false).unwrap();
    let note = seat.trace().unwrap().clone();
    assert!(note["decision"]["adaptive"]["enemy"].is_null());
    assert_eq!(adaptive_row(&note)["due"], 0);
    assert_eq!(note["projection"]["rise"], 0);
    assert_eq!(chosen, seat.decide(empty, 0, false).unwrap());
    assert_eq!(&note, seat.trace().unwrap());
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    let mut seat = Seat::new(p, Weights::default());
    let first = seat.decide(unknown.clone(), 0, false).unwrap();
    let trace = seat.trace().unwrap().clone();
    assert!(trace["decision"]["adaptive"]["enemy"].is_object());
    let other = unknown.opponent.as_mut().unwrap();
    other.board.0[3] |= 1 << 32;
    other.bag = aotaka_core::supply::Bag::remaining(&[T]);
    assert_eq!(first, seat.decide(unknown, 0, false).unwrap());
    assert_eq!(&trace, seat.trace().unwrap());
}

#[test]
fn adaptive_samples_only_committed_public_enemy_locks() {
    let mut p = policy();
    p.decision.adaptive = true;
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    let mut seat = Seat::new(p, Weights::default());
    let mut obs = sample(Board::default());
    let mut enemy = obs.me.clone();
    enemy.cadence = 250u32.into();
    enemy.cadence.advance();
    obs.opponent = Some(enemy);
    obs.opponent_offset_ms = Some(20);
    let read = |seat: &mut Seat, obs: &Observation| {
        seat.decide(obs.clone(), 0, true).unwrap();
        seat.trace().unwrap()["decision"]["adaptive"]["enemy"].clone()
    };
    let first = read(&mut seat, &obs);
    assert_eq!(first["samples"], 1);
    assert!(first["pps_milli"].is_null());
    let mut trial = obs.clone();
    trial.opponent.as_mut().unwrap().cadence.advance();
    // A stale speculative update may be replaced before confirmation.
    assert_eq!(read(&mut seat, &trial)["samples"], 1);
    assert_eq!(read(&mut seat, &obs), first);
    seat.confirm(true, false, 0);
    assert_eq!(read(&mut seat, &obs), first);
    trial.me.cadence = 550u32.into();
    trial.opponent_offset_ms = Some(0);
    let next = read(&mut seat, &trial);
    assert_eq!(next["samples"], 2);
    assert_eq!(next["pps_milli"], 4000);
    seat.confirm(true, false, 0);
    trial.opponent_offset_ms = None;
    trial.opponent.as_mut().unwrap().chain.streak = 3;
    let relative = read(&mut seat, &trial);
    assert!(relative["pps_milli"].is_null());
    seat.restart(Some(&Board::default()), true, Some(0));
    assert_eq!(read(&mut seat, &obs), first);
}

#[test]
fn adaptive_protects_the_center_and_keeps_a_checked_search_witness() {
    let mut p = policy();
    p.scoring.columns = [-100; 10];
    p.scoring.columns[3] = 100;
    let mut obs = sample(Board([15, 15, 15, 0, 0, 0, 0, 0, 0, 0]));
    obs.me.queue = [I, O, L, S, Z, T];
    obs.me.packets.push(18);
    let plain = run(&p, obs.clone(), 0);
    p.decision.adaptive = true;
    p.decision.safety = aotaka_engine::decision::Safety::Center;
    p.training_trace = true;
    let trace = run(&p, obs.clone(), 0);
    let d = &trace["decision"];
    assert_eq!(d["original"]["center"], 22);
    assert_eq!(d["original"]["score"], plain["value"]);
    assert_eq!(d["action_changed"], true);
    assert_ne!(trace["action"], plain["action"]);
    assert!(d["chosen"]["center"].as_u64().unwrap() <= 20);
    assert_eq!(adaptive_row(&trace)["due"], 18);
    let training = &trace["training"];
    let row = &training["candidates"][training["selected"].as_u64().unwrap() as usize];
    assert_eq!(row["input"], trace["action"]);
    assert_eq!(row["score"], trace["value"]);
    assert_eq!(trace["work"]["expansions"], 1);
    p.exploration.algorithm = aotaka_engine::exploration::Algorithm::Graph;
    p.search.max_expansions = 30;
    let assisted = run(&p, obs.clone(), 0);
    let cost = assisted["exploration"]["expansions"].as_u64().unwrap();
    assert!(cost > 0 && cost < 30);
    assert_eq!(assisted["work"]["expansions"], cost + 1);
    assert!(assisted["decision"]["chosen"]["center"].as_u64().unwrap() <= 20);
    let input = Input::decode(assisted["action"].as_str().unwrap().into()).unwrap();
    let mv = moves::replay(
        &obs.me.board,
        obs.me.queue[usize::from(input.hold)],
        &input.path,
    )
    .unwrap();
    assert_eq!(assisted["plan"]["steps"][0]["cells"], json!(mv.cells));
    assert_eq!(adaptive_row(&assisted)["due"], 18);
}

#[test]
fn adaptive_tempo_changes_the_legal_input_without_a_safety_veto() {
    let mut p = policy();
    p.scoring.columns[0] = 8;
    let obs = sample(Board::default());
    let plain = run(&p, obs.clone(), 0);
    p.decision.adaptive = true;
    p.decision.tempo = 100;
    let note = run(&p, obs.clone(), 0);
    let adaptive = &note["decision"]["adaptive"];
    let selected = adaptive_row(&note);
    assert_eq!(adaptive["reason"], "score", "{adaptive}");
    assert_eq!(adaptive["origin"], "ordinary");
    assert_eq!(adaptive["rows"][0]["input"], plain["action"]);
    assert_ne!(plain["action"], note["action"]);
    assert!(selected["inputs"].as_u64() < adaptive["rows"][0]["inputs"].as_u64());
    assert!(selected["total"].as_i64() > adaptive["rows"][0]["total"].as_i64());
    p.decision.tempo = 0;
    p.decision.position = 0;
    p.decision.reserve = 0;
    p.decision.relief = 0;
    let stable = run(&p, obs, 0);
    assert_eq!(stable["action"], plain["action"]);
}

#[test]
fn adaptive_duel_replays_the_selected_commands_with_two_public_clocks() {
    let mut p = policy();
    p.search.depth = 2;
    p.decision.adaptive = true;
    p.decision.tempo = 100;
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    p.strategy.campaign.enabled = true;
    let mut other = p.clone();
    other.opponent.enabled = false;
    other.visibility = Visibility::Own;
    let (report, log) = play_with_motion(
        42,
        &[p, other],
        [Weights::default(); 2],
        [Cadence::from(6500), Cadence::from(7200)],
        1,
        true,
    )
    .unwrap();
    assert_eq!(
        arena::verify(&report.log, None).unwrap().summary,
        report.summary
    );
    let mut changes = 0;
    let mut hidden_cancel = false;
    for side in ["left", "right"] {
        let notes = log[side].as_array().unwrap();
        assert!(notes.len() > 3);
        for note in notes {
            let row = adaptive_row(note);
            assert_eq!(note["confirmation"]["matched"], true);
            assert_eq!(row["sent"], note["projection"]["sent"]);
            if side == "left" {
                assert_eq!(row["sent"], note["confirmed"]["sent"]);
            } else {
                // Own visibility cannot predict cancellations by hidden packets.
                assert_eq!(row["due"], 0);
                assert_eq!(row["cancelled"], 0);
                assert_eq!(row["sent"], row["raw"]);
                assert!(note["confirmed"]["sent"].as_u64() <= row["sent"].as_u64());
                hidden_cancel |= row["sent"] != note["confirmed"]["sent"];
            }
            assert_eq!(row["raw"], note["confirmed"]["raw"]);
            assert_eq!(row["dug"], note["confirmed"]["dug"]);
            assert_eq!(row["kind"], note["campaign"]["first"]["kind"]);
            assert_eq!(
                note["decision"]["adaptive"]["enemy"].is_null(),
                side == "right"
            );
            changes += usize::from(note["decision"]["action_changed"] == true);
        }
    }
    assert!(changes > 0);
    assert!(hidden_cancel);
}

#[test]
fn adaptive_respects_disabled_tactics_without_rewriting_the_judge() {
    let mut p = policy();
    p.decision.adaptive = true;
    p.tactics.combo = Mode::Off;
    p.tactics.dig = Mode::Off;
    p.tactics.tspin = Mode::Off;
    p.tactics.four_wide = Mode::Off;
    let mut obs = sample(Board([15, 15, 15, 23, 0, 7, 15, 15, 15, 15]));
    obs.me.queue = [T, I, J, S, Z, T];
    obs.me.chain = Chain {
        streak: 3,
        b2b: true,
    };
    for enabled in [false, true] {
        p.strategy.campaign.enabled = enabled;
        let note = run(&p, obs.clone(), 0b1111);
        let row = adaptive_row(&note);
        for key in ["ren", "ren_delta", "dug", "spin", "slots"] {
            assert_eq!(row[key], 0);
        }
        assert_eq!(note["plan"]["steps"][0]["spin"], "full");
        assert_eq!(note["plan"]["steps"][0]["dig"], 2);
        assert_eq!(row["raw"], 6);
        assert_eq!(row["chain_delta"], 1);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ponder_offline_jstris_publication_lends_only_the_spare_lane() {
    let mut p = policy();
    p.exploration.algorithm = aotaka_engine::exploration::Algorithm::Dag;
    p.exploration.persistent = true;
    p.exploration.ponder = true;
    p.exploration.ponder_expansions = 16;
    p.exploration.expansions = 8;
    p.exploration.capacity = 8192;
    let mut supply = crate::supply::Supply::new(5);
    let mut obs = sample(Board::default());
    obs.me.queue = supply.visible();
    obs.me.bag = supply.bag;
    let mut seat = Seat::new(p, Weights::default());
    seat.progress.pc_workers = 2;
    let action = seat.decide(obs.clone(), 0, true).unwrap();
    let report = seat.trace().unwrap();
    assert_eq!(report["interval"]["workers"], 2);
    let trace = &report["exploration"]["ponder"];
    assert_eq!(trace["status"], "started");
    assert_eq!(trace["workers"], 1);
    let piece = supply.take(action.hold);
    let mv = moves::replay(&obs.me.board, piece, &action.path).unwrap();
    obs.me.board.judge(&mv).unwrap();
    obs.me.queue = supply.visible();
    obs.me.held = supply.held;
    obs.me.bag = supply.bag;
    obs.me.cadence.advance();
    seat.confirm(true, false, 0);
    let start = std::time::Instant::now();
    while seat.reserved() != 0 {
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now();
    }
    seat.decide_sharing(obs, 0, 1).unwrap();
    let report = seat.trace().unwrap();
    assert_eq!(report["interval"]["workers"], 1);
    let trace = &report["exploration"]["ponder"];
    assert_eq!(trace["previous"]["reused"], true, "{trace}");
    assert_eq!(trace["status"], "single_worker");
}

#[test]
fn conditional_scores_reach_jstris_before_arbitration() {
    let mut p = policy();
    p.search.depth = 2;
    p.search.width = 12;
    p.visibility = aotaka_engine::policy::Visibility::Both;
    p.opponent.enabled = true;
    p.decision.conditioning = 10;
    let mut obs = sample(quad());
    let hidden = run(&p, obs.clone(), 0);
    assert_eq!(hidden["decision"]["conditioning"]["active"], false);
    obs.opponent = Some(sample(Board::default()).me);
    let shown = run(&p, obs.clone(), 0);
    let d = &shown["decision"]["conditioning"];
    assert_eq!(d["active"], true);
    let rows = d["rows"].as_array().unwrap();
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
    obs.opponent.as_mut().unwrap().board = quad();
    let changed = run(&p, obs, 0);
    assert_ne!(d["signals"], changed["decision"]["conditioning"]["signals"]);
}

#[test]
fn ten_lock_prior_is_not_a_proven_pc() {
    let mut p = policy();
    p.tactics.pc = Mode::Auto;
    p.strategy.pc_chain = true;
    p.strategy.pc_four_line = true;
    p.strategy.pc_overlap = true;
    p.pc.allow_opening = true;
    p.pc.allow_continuation = true;
    p.pc.allow_midgame = true;
    let mut obs = sample(Board::default());
    obs.me.bag = aotaka_core::supply::Bag::remaining(&[J]);
    let trace = run(&p, obs.clone(), 0);
    let plan = &trace["resources"]["four_line"];
    assert_eq!(plan["selected"], true);
    assert_eq!(plan["locks"], 10);
    assert_eq!(plan["outcomes"], 840);
    assert!(trace["pc_hint"].is_null());
    assert!(!trace["selected"].as_array().unwrap().contains(&json!("pc")));
    p.search.max_expansions = 1;
    assert!(run(&p, obs, 0)["resources"]["four_line"].is_null());
}

#[test]
fn ten_lock_pc_replans_and_replays_from_six_visible_draws() {
    use aotaka_core::supply::Bag;
    use aotaka_engine::{preview, resources::PcRequest};
    let queue = [
        I, L, O, S, Z, T, J, I, T, J, L, O, S, Z, I, O, T, J, L, S, Z,
    ];
    let mut board = Board::default();
    let (mut cursor, mut lines, mut swaps) = (0, 0, 0);
    let mut hold = None;
    for ply in 0..10 {
        let q = &queue[cursor..cursor + 6];
        let end = cursor + 6;
        let mut bag = Bag::FULL;
        for &piece in &queue[..end] {
            bag.reveal(piece);
        }
        let req = PcRequest::new(&board, hold, q, bag, 6, 8, true).four_line(true, 12);
        let (routes, plans) = req.advice(None);
        let hint = routes
            .first()
            .map(|r| r[0].hint)
            .or_else(|| plans.first().map(|p| p.first))
            .unwrap();
        assert_eq!(hint.locks, 10 - ply);
        let draw = preview::draw(q, hold, hint.hold).unwrap();
        assert_eq!(draw.piece, hint.piece);
        let m = moves::generate(&board, hint.piece)
            .into_iter()
            .find(|m| m.cells == hint.cells)
            .unwrap();
        let landing = moves::replay(&board, hint.piece, &m.path).unwrap();
        assert_eq!(landing.cells, hint.cells);
        swaps += usize::from(hint.hold);
        lines += board.lock(&landing);
        hold = draw.stored;
        cursor += draw.consumed;
        assert_eq!(board == Board::default(), ply == 9);
    }
    assert_eq!((swaps, lines, hold), (3, 4, Some(I)));
}

#[test]
fn continuous_public_position() {
    let mut p = policy();
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    p.exploration.algorithm = aotaka_engine::exploration::Algorithm::Dag;
    p.exploration.persistent = true;
    p.exploration.ponder = true;
    p.strategy.pc_chain = true;
    p.strategy.pc_four_line = true;
    p.pc.allow_continuation = true;
    p.pc.allow_opening = true;
    p.tactics.pc = Mode::Auto;
    p.decision.conditioning = 10;
    let mut weights = Weights::default();
    let mut workers = 2;
    if let Ok(text) = std::env::var("AOTAKA_FIXTURE_JSTRIS") {
        let cfg: Value = serde_json::from_str(&text).unwrap();
        p = serde_json::from_value(cfg["left"].clone()).unwrap();
        weights = Weights::parse(&cfg["assets"]["left"]["weights"].to_string()).unwrap();
        workers = cfg["limits"]["workers"].as_u64().unwrap() as usize;
    }
    validate(&p).unwrap();
    for height in [4, 12] {
        let mut obs = sample(Board::default());
        obs.me.bag = aotaka_core::supply::Bag::remaining(&[J]);
        let mut columns = [(1 << height) - 1; 10];
        columns[9] = 0;
        obs.opponent = Some(sample(Board(columns)).me);
        let mut seat = Seat::new(p.clone(), weights);
        seat.progress.pc_workers = workers;
        let input = seat.decide(obs.clone(), 0, true).unwrap();
        let piece = obs.me.queue[usize::from(input.hold)];
        let landing = moves::replay(&obs.me.board, piece, &input.path).unwrap();
        obs.me.board.judge(&landing).unwrap();
        let trace = seat.trace().unwrap();
        assert_eq!(trace["decision"]["conditioning"]["active"], true);
        assert_eq!(trace["resources"]["four_line"]["locks"], 10);
        assert_eq!(trace["exploration"]["ponder"]["status"], "started");
        println!(
            "fixture {}",
            json!({"game":"jstris","height":height,"trace":trace})
        );
    }
}
