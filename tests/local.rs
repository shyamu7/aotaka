use tetrisbot::{
    arena::{Match, MatchConfig, Seat, Visibility, battle, verify},
    engine::{Arena, Bot, Decision, Diagnostics, Observation as _},
    games::jstris::{Budget, Greedy, Input, Jstris, Observation},
};

#[test]
fn deterministic_and_corruption_detected() {
    let a = battle(42, 0).unwrap();
    let mut bots = [Greedy, Greedy];
    let mut live = Match::new(
        42,
        MatchConfig::default(),
        bots.each_mut().map(|bot| Seat::new(bot, Budget::Policy)),
    )
    .unwrap();
    let mut replay = Match::replay(&a.log, Some(500)).unwrap();
    while live.step().unwrap().is_some() {
        assert!(replay.step().unwrap().is_some());
        let (x, y) = (live.snapshot(), replay.snapshot());
        assert_eq!((x.time_ms, x.boards, x.sent), (y.time_ms, y.boards, y.sent));
    }
    assert!(replay.step().unwrap().is_none());
    assert_eq!(live.result().unwrap().log, a.log);
    assert!(a.log.contains("rise="));
    assert!(a.log.contains("held=Some"));
    assert!(a.log.contains("dead=true"));
    let checked = replay.finish().unwrap();
    assert_eq!(checked.log, a.log);
    assert!(checked.frame.unwrap().contains("t=500ms"));
    let bad = a.log.replacen("500 ", "500 X", 1);
    assert!(verify(&bad, None).err().unwrap().contains("500ms"));
    for bad in [
        a.log.replacen("rise=0", "rise=9", 1),
        a.log.lines().take(5).collect::<Vec<_>>().join("\n"),
        format!("{}oops", a.log),
    ] {
        assert!(verify(&bad, None).is_err());
    }
}

#[test]
fn seats_only_see_permitted_information_and_illegal_input_stops_play() {
    struct Probe(bool);
    impl Bot<Jstris> for Probe {
        fn name(&self) -> &str {
            "probe"
        }
        fn decide(&mut self, view: Observation, _: Budget) -> Result<Decision<Jstris>, String> {
            assert_eq!(view.visible().len(), 6);
            assert_eq!(view.opponent.is_some(), self.0);
            assert_eq!(view.opponent_offset_ms, self.0.then_some(375));
            Ok(Decision {
                plan: Some(Input {
                    hold: false,
                    path: if self.0 { "FH" } else { "H" }.into(),
                }),
                diagnostics: Diagnostics::default(),
                analysis: (),
            })
        }
    }
    let (mut a, mut b) = (Probe(false), Probe(true));
    let mut second = Seat::new(&mut b, Budget::Policy);
    second.visibility = Visibility::Both;
    let mut game = Match::new(
        3,
        MatchConfig {
            phase_ms: 125,
            ..Default::default()
        },
        [Seat::new(&mut a, Budget::Policy), second],
    )
    .unwrap();
    game.step().unwrap();
    assert_eq!(game.snapshot().locks, [1, 0]);
    assert!(game.step().is_err());
    assert!(game.step().is_err());
    assert!(game.result().is_none());
    assert_eq!(game.snapshot().locks, [1, 0]);
}

#[test]
fn a_rejected_second_path_does_not_commit_the_first_lock() {
    let original = battle(2, 0).unwrap();
    let first = original.log.lines().nth(1).unwrap();
    let mut fields = first.split_whitespace().take(3);
    let bad = format!(
        "{}\n{} {} PZ",
        original.log.lines().next().unwrap(),
        fields.next().unwrap(),
        fields.next().unwrap()
    );
    let mut replay = Match::replay(&bad, None).unwrap();
    let before = replay.snapshot();
    assert!(replay.step().is_err());
    let after = replay.snapshot();
    assert_eq!(after.locks, before.locks);
    assert_eq!(after.boards, before.boards);
}

#[test]
fn offset_clocks_and_bad_input() {
    assert!(battle(42, 500).is_err());
    for log in [
        "",
        "tm-local-v1 9 30\n500 🦀 -",
        "tm-local-v1 9 0\n500 P🦀 -",
        "unknown 1 2",
    ] {
        assert!(verify(log, None).is_err());
    }
    let game = battle(7, 125).unwrap();
    let mut times = game.log.lines().skip(1);
    assert!(times.next().unwrap().contains(" - |"));
    assert!(times.next().unwrap().starts_with("625 - "));
    let watch = tetrisbot::arena::watch(&game.log).unwrap();
    assert_eq!(watch["phase_ms"], 125);
    assert!(watch["period"].is_null());
    assert_eq!(watch["times"][2], 625);
    assert!(watch["frames"][1][1]["move"].is_null());
    let check = verify(&game.log, Some(624)).unwrap();
    assert_eq!(check.summary, game.summary);
    assert!(check.frame.unwrap().contains("t=500ms"));
}

#[test]
#[ignore = "release smoke test across timing offsets"]
fn replay_100_matches() {
    let mut cancellations = 0;
    let mut games = 0;
    for seed in 0..25 {
        for phase in [0, 125, 250, 499] {
            let report = battle(seed, phase).unwrap();
            let checked = verify(&report.log, None).unwrap();
            assert_eq!(report.log, checked.log);
            games += 1;
            cancellations += report
                .log
                .split_whitespace()
                .filter(|s| s.starts_with("cancel=") && *s != "cancel=0")
                .count();
        }
    }
    println!("{games} replays, {cancellations} cancellation events");
    assert!(cancellations > 0);
}

#[test]
fn tbp_forfeit_is_not_a_topout() {
    let log = "tm-local-v1 1 0\n500 forfeit P2\nend winner=P1 reason=P2-forfeit time=500ms | P1 locks=0 attack=0 sent=0 | P2 locks=0 attack=0 sent=0\n";
    assert_eq!(verify(log, None).unwrap().log, log);
    assert!(verify(&log.replace("500 forfeit", "600 forfeit"), None).is_err());
}

#[test]
#[ignore = "spawn release TBP subprocess"]
fn subprocess_duel() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_tetrisbot"))
        .args(["duel", "self", "42"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{:?}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("winner="));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("P2=Tetrisbot") && !stderr.contains("resync=0"));
}

#[test]
#[ignore = "paired full-depth self-play"]
fn swapped_profiles_and_supplies_swap_the_trace() {
    use tetrisbot::{Weights, arena::selfplay};
    let baseline = Weights::default();
    let mut json = baseline.json();
    json["combo"] = 225.into();
    let variant = Weights::parse(&json.to_string()).unwrap();
    let a = selfplay(53, [baseline, variant]).unwrap();
    let b = selfplay(53 ^ 0xd1b54a32d192ed03, [variant, baseline]).unwrap();
    for report in [&a, &b] {
        assert_eq!(verify(&report.log, None).unwrap().log, report.log);
    }
    assert_eq!(a.log.lines().count(), b.log.lines().count());
    for (x, y) in a.log.lines().zip(b.log.lines()).skip(1) {
        let x: Vec<_> = x.split(" | ").collect();
        let y: Vec<_> = y.split(" | ").collect();
        assert_eq!(&x[1][3..], &y[2][3..]);
        assert_eq!(&x[2][3..], &y[1][3..]);
    }
}

#[test]
fn defence_drills_require_verified_normal_losses() {
    use tetrisbot::arena::diagnose;
    let game = battle(42, 0).unwrap();
    assert!(diagnose(&game.log, 0).is_err());
    assert!(diagnose(&game.log.replacen("send=0", "send=1", 1), 3).is_err());
    assert!(diagnose(&battle(42, 100).unwrap().log, 3).is_err());
    let result = diagnose(&game.log, 3).unwrap();
    assert_eq!(result["seed"], 42);
    for (w, n) in result["windows"]
        .as_array()
        .unwrap()
        .iter()
        .zip([1, 5, 10, 20])
    {
        assert_eq!(w["back"], n);
        assert_eq!(w["original"].as_array().unwrap().len(), n);
        for m in ["blind", "meter", "bag", "rescue", "tactics"] {
            let count = w[m]["actions"].as_array().unwrap().len();
            assert!((1..=n).contains(&count));
            if w[m]["alive"] == true {
                assert_eq!(count, n);
            }
        }
    }
    assert_eq!(result["windows"].as_array().unwrap().len(), 4);
}

#[test]
fn custom_match_clock_survives_replay_and_watch() {
    use tetrisbot::arena::{duel_at, watch};
    for period in [2000, 500, 308, 200] {
        let report = duel_at(42, 1, 1, None, Default::default(), period).unwrap();
        let log = &report.log;
        assert!(log.starts_with(if period == 500 {
            "tm-local-v1 "
        } else {
            "tm-local-v2 "
        }));
        assert_eq!(verify(log, None).unwrap().log, *log);
        assert_eq!(watch(log).unwrap()["period"], period);
        for (i, line) in log
            .lines()
            .skip(1)
            .take_while(|line| !line.starts_with("end "))
            .enumerate()
        {
            assert_eq!(
                line.split_whitespace()
                    .next()
                    .unwrap()
                    .parse::<u32>()
                    .unwrap(),
                (i as u32 + 1) * period
            );
        }
        if period != 500 {
            assert!(
                verify(
                    &log.replacen(&format!(" 0 {period}\n"), " 0 501\n", 1),
                    None
                )
                .is_err()
            );
        }
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn single_probe_keeps_half_turn_permission_when_testing_a_skip() {
    use tetrisbot::{
        Weights,
        arena::{self, Style},
    };
    let styles = [Style::Spin180, Style::Spin];
    let game = arena::lab_at(625200, styles, [Weights::default(); 2], 60000).unwrap();
    let report = arena::rematches(&game.log, styles, "singles", 5, 0, None).unwrap();
    assert_eq!(report["strategies"], serde_json::json!(["skip"]));
    assert!(arena::rematches(&game.log, [Style::Spin; 2], "singles", 5, 0, None).is_err());
}

#[test]
fn one_action_branch_preserves_simultaneous_play_and_checks_half_turn_permissions() {
    use tetrisbot::{
        Weights,
        arena::{self, Style},
    };
    let styles = [Style::Fixed; 2];
    let game = arena::lab_at(625200, styles, [Weights::default(); 2], 60000).unwrap();
    let before = arena::watch(&game.log).unwrap();
    assert_eq!(before["frames"][0][0]["queue"][0], "S");
    let after = arena::change_one(&game.log, styles, 1, "PFH").unwrap();
    let header = "tm-local-v4 625200 60000 60000 0 1";
    assert_eq!(after.log.lines().next(), Some(header));
    assert_eq!(verify(&after.log, None).unwrap().log, after.log);
    let m = arena::watch(&after.log).unwrap();
    assert_eq!(m["frames"][1][1]["move"], before["frames"][1][1]["move"]);
    let first = &m["frames"][1][0]["move"];
    assert_eq!(first["action"], "PFH");
    assert_eq!(first["quarter_same_cells"], true);
    assert_eq!(first["requires_180"], false);
    let counts = &arena::rotation_windows(&after.log).unwrap()["sides"][0]["totals"];
    assert_eq!(counts["used_half"], 1);
    assert_eq!(counts["required"], 0);
    for quarter_only in [false, true] {
        let observed = arena::pc_windows(&after.log, quarter_only).unwrap();
        assert_eq!(observed["half_turns"], 1);
        assert_eq!(observed["observed_half_turns"], u8::from(!quarter_only));
        let p1 = arena::response_windows(&after.log, 1, quarter_only).unwrap();
        let p2 = arena::response_windows(&after.log, 2, quarter_only).unwrap();
        assert_eq!(p1["enemy_180"], false);
        assert_eq!(p2["enemy_180"], !quarter_only);
        assert_eq!(p2["observer"], 2);
        assert_eq!(p2["quarter_only"], quarter_only);
    }
    for invalid in [0, 3] {
        assert!(arena::response_windows(&after.log, invalid, false).is_err());
    }
    for mask in ["0", "2", "4", "01", "-1", "1 2"] {
        let bad = after.log.replacen(
            header,
            &format!("tm-local-v4 625200 60000 60000 0 {mask}"),
            1,
        );
        assert!(verify(&bad, None).is_err());
    }
    let old_header = game.log.lines().next().unwrap();
    let old = after.log.replacen(header, old_header, 1);
    assert!(verify(&old, None).err().unwrap().contains("180°"));
    assert!(arena::pc_windows(&old, true).is_err());
    assert!(arena::response_windows(&old, 2, true).is_err());
    let both = after
        .log
        .replacen(header, "tm-local-v4 625200 60000 60000 0 3", 1);
    assert_eq!(verify(&both, None).unwrap().log, both);
    // Even a replay without an F in the sampled window still has a
    // declared input set. Original styles must match both seats.
    for mask in [1, 2, 3] {
        let tagged = game.log.replacen(
            old_header,
            &format!("tm-local-v4 625200 60000 60000 0 {mask}"),
            1,
        );
        verify(&tagged, None).unwrap();
        let error = arena::rematches(&tagged, styles, "wide", 1, 0, Some(1)).unwrap_err();
        assert!(error.contains("旋转选项"));
    }
    for (turn, action) in [
        (0, "PFH"),
        (4, "PFH"),
        (1, "PFH PH"),
        (1, "PF"),
        (1, "P🦀H"),
    ] {
        assert!(arena::change_one(&game.log, styles, turn, action).is_err());
    }
    assert!(arena::change_one(&after.log, styles, 1, "PH").is_err());
    let other = arena::change_one(&game.log, styles, 1, "PLH").unwrap();
    assert!(arena::change_one(&other.log, styles, 1, "PFH").is_err());
}

#[test]
fn two_fractional_clocks_roundtrip_waits_and_absolute_time() {
    use tetrisbot::{
        Cadence, Weights,
        arena::{self, Style},
    };
    let game = arena::lab_with_clock(
        777,
        [Style::Fixed; 2],
        [Weights::default(); 2],
        [
            Cadence::from_pps(0.07).unwrap(),
            Cadence::from_pps(0.15).unwrap(),
        ],
        None,
    )
    .unwrap();
    let header = game.log.lines().next().unwrap();
    assert_eq!(header, "tm-local-v3 777 14285.714286 6666.666667");
    assert_eq!(verify(&game.log, Some(19000)).unwrap().log, game.log);
    let m = arena::watch(&game.log).unwrap();
    assert!(m["period"].is_null());
    assert_eq!(m["times"][1], 6667);
    assert_eq!(m["times"][2], 13333);
    assert_eq!(m["times"][3], 14286);
    assert_eq!(m["times"][4], 20000);
    assert!(m["frames"][2][0]["move"].is_null());
    assert!(m["frames"][3][1]["move"].is_null());
    assert_eq!(m["frames"][3][1]["locks"], 2);
    assert_eq!(m["frames"][3][0]["locks"], 1);
    let obs = arena::pc_windows(&game.log, false).unwrap();
    assert_eq!(obs["observed_half_turns"], 0);
    assert_eq!(obs["sides"][0]["windows"], 9);
    assert_eq!(obs["sides"][1]["windows"], 24);
    for (seat, ours, theirs) in [(1, 12, 27), (2, 27, 12)] {
        let review = arena::response_windows(&game.log, seat, false).unwrap();
        assert_eq!(review["our_locks"], ours);
        assert_eq!(review["enemy_locks"], theirs);
        assert_eq!(review["periods"], obs["periods"]);
        assert_eq!(review["enemy_180"], false);
    }
    assert!(arena::forecast_errors(&game.log).is_err());
    for broken in [
        game.log.replacen("6667 - ", "6667 PH ", 1),
        game.log.replacen("13333 - ", "13334 - ", 1),
        game.log.replacen(header, "tm-local-v3 777 NaN 1", 1),
        game.log.replacen(header, "tm-local-v3 777 0 1", 1),
        game.log.replacen(header, "tm-local-v3 777 1 180001", 1),
        game.log.replacen(header, "tm-local-v3 777 200 200", 1),
        game.log
            .replacen(game.log.lines().nth(1).unwrap(), "6667 forfeit P2", 1),
    ] {
        assert!(verify(&broken, None).is_err());
    }
}

#[test]
fn equal_fractional_clocks_work_in_synchronous_tools() {
    use tetrisbot::{
        Cadence, Weights,
        arena::{self, Style},
    };
    let rates = [Cadence::from_pps(0.07).unwrap(); 2];
    let styles = [Style::Fixed; 2];
    let weights = [Weights::default(); 2];
    let game = arena::lab_with_clock(44, styles, weights, rates, None).unwrap();
    assert!(
        game.log
            .starts_with("tm-local-v3 44 14285.714286 14285.714286\n")
    );
    assert_eq!(verify(&game.log, None).unwrap().log, game.log);
    assert!(arena::forecast_errors(&game.log).is_ok());
    assert_eq!(
        arena::app_windows(&game.log, 3, styles, Some(2)).unwrap()["locks"],
        12
    );
    assert!(arena::lab_with_clock(44, styles, weights, rates, Some(14286)).is_err());
    assert!(arena::lab_with_clock(44, styles, weights, rates, Some(0)).is_err());
}

#[test]
fn fractional_greedy_clock_retains_a_custom_phase() {
    use tetrisbot::{
        Cadence,
        arena::{battle_with_clock, watch},
    };
    let rates = [
        Cadence::from_pps(3.25).unwrap(),
        Cadence::from_pps(0.75).unwrap(),
    ];
    let game = battle_with_clock(754, rates, 780).unwrap();
    assert!(
        game.log
            .starts_with("tm-local-v3 754 307.692308 1333.333333 780\n")
    );
    assert_eq!(game.log, verify(&game.log, None).unwrap().log);
    let m = watch(&game.log).unwrap();
    assert_eq!(m["phase_ms"], 780);
    assert_eq!(m["times"][7], 2113);
    assert!(m["frames"][7][1]["move"].is_object());
    assert!(battle_with_clock(754, rates, 1333).is_err());
}
