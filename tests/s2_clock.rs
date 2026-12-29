use tetrisbot::{
    Board, Piece,
    games::tetrio::{
        Lock,
        battle::{Input, Stop, conduct, play},
        movement::{Field, physics::Handling},
        planner::{Pace, Policy, Position, Search, Selection},
        solo::bags,
    },
};

fn paced(pps: f64) -> Search {
    Search {
        width: 3,
        depth: 2,
        workers: 1,
        pace: Pace::new(pps).unwrap(),
        ..Search::default()
    }
}

#[test]
fn expired_battle_search_still_drops_at_the_requested_rate() {
    let cfg = Search {
        deadline: Some(std::time::Instant::now()),
        ..paced(2.0)
    };
    let game = play(42, 120, [cfg; 2]).unwrap();
    assert_eq!(game.stopped, [Some(Stop::Limit); 2]);
    assert_eq!(game.events.len(), 8);
    for (i, e) in game.events.iter().enumerate() {
        assert_eq!(e.turn.frame as usize, 30 * (i / 2 + 1));
        assert_eq!(e.turn.landing.path, ".".repeat(29) + "H");
    }
}

#[test]
fn fractional_intervals_never_drift_or_wrap() {
    for pps in [0.1, 0.5, 1.25, 2.0, 2.7, 3.137, 5.0, 7.73, 33.15, 60.0] {
        let pace = paced(pps).pace;
        let mut total = 0;
        for n in 0..10800 {
            total += pace.interval(n);
            let target = (n + 1) as f64 * 60.0 / pps;
            assert!((total as f64 - target).abs() < 1.00000001);
        }
    }
    assert_eq!(paced(1000.).pace.interval(1), 1);
    assert_eq!(paced(1e-300).pace.interval(30), 108001);
    assert_eq!(Pace::default().interval(42), 0);
    for s in ["NaN", "inf", "0", "-1", "", "raw,", "3,2,1", "4,NaN"] {
        assert!(Pace::pair(s).is_err(), "{s}");
    }
}

#[test]
fn average_targets_follow_the_original_start_not_late_moves() {
    let [rate, fixed] = Pace::pair("avg:11.375,11.375").unwrap();
    let rate = rate.with_phase(7).unwrap();
    assert!(rate.is_average() && !fixed.is_average());
    for n in 0..10_000 {
        let goal = ((n + 1) * 480u64).div_ceil(91) as u32 + 7;
        for start in [0, goal - 1, goal, goal + 10] {
            assert_eq!(rate.target(n, start), Some(goal));
            assert_eq!(
                rate.interval_at(n, start),
                goal.saturating_sub(start).max(1)
            );
            assert_eq!(fixed.interval_at(n, start), fixed.interval(n));
        }
    }
    let [slow, fast] = Pace::pair("avg:5e-324,avg:1e308").unwrap();
    assert_eq!(slow.interval_at(30, 108000), 108001);
    assert_eq!(fast.interval_at(0, 0), 1);
    assert_eq!(fast.interval_at(44, 124), 1);
    assert_eq!(fast.target(44, 124), Some(45));
    for v in [
        "avg:",
        "avg:raw",
        "avg:0",
        "avg:inf",
        "avg:avg:2",
        "avg:NaN",
    ] {
        assert!(Pace::pair(v).is_err(), "{v}");
    }
}

#[test]
fn average_recovery_respects_hold_and_minimum_inputs() {
    let mut cfg = paced(12.);
    cfg.pace = cfg.pace.with_average().unwrap();
    let q = bags(42, 12);
    let mut p = Position::default();
    let a = p.play_path(&q, false, "......H", cfg).unwrap();
    assert_eq!(a.frame, 7);
    // Hold takes one of three remaining frames before the second deadline.
    assert!(p.play_path(&q[1..], true, "H", cfg).is_none());
    assert!(
        p.clone()
            .play_path(&q[1..], true, ".H", paced(12.))
            .is_none()
    );
    let b = p.play_path(&q[1..], true, ".H", cfg).unwrap();
    assert_eq!(b.frame, 10);
    assert!(p.play_path(&q[3..], false, "...H", cfg).is_none());
    assert_eq!(
        p.play_path(&q[3..], false, "..........H", cfg)
            .unwrap()
            .frame,
        21
    );
    // Already past F20. The budget fallback must still consume an input.
    let expired = Search {
        deadline: Some(std::time::Instant::now()),
        ..cfg
    };
    let fallback = p.decide(&q[4..], expired, Default::default(), None);
    assert!(fallback.expired && fallback.fallback);
    let input = fallback.input.unwrap();
    assert_eq!((input.hold, input.path.as_str()), (false, "H"));
    assert_eq!(p.play_path(&q[4..], false, "H", cfg).unwrap().frame, 22);
    assert_eq!(cfg.pace.interval_at(p.locks(), p.frame), 3);
}

#[test]
fn decimal_boundaries_match_an_integer_reference() {
    for milli in [1u64, 9, 423, 563, 570, 700, 1400, 2700, 3700, 29125, 59999] {
        let pace = Pace::new(milli as f64 / 1000.).unwrap();
        let mut total = 0;
        for n in 0..108_000 {
            total += u64::from(pace.interval(n));
            assert_eq!(total, ((n + 1) * 60_000).div_ceil(milli), "{milli} {n}");
        }
    }
    assert_eq!(Pace::new(59.99999999999999).unwrap().interval(0), 2);
}

#[test]
fn each_seat_keeps_its_clock_including_hold_and_pending_inputs() {
    let cfg = [paced(2.7), paced(4.25)];
    let mut moves = vec![];
    let game = conduct(101, 600, cfg, |o| {
        assert_eq!(o.visible.len(), 6);
        let plan = o.position.plan(o.visible, cfg[o.side]).unwrap();
        let input = Input::from(&plan.turns[0]);
        moves.push((o.side, o.position.frame, input.clone()));
        Ok(Some(input))
    })
    .unwrap();
    assert_eq!(game.stopped, [Some(Stop::Limit); 2]);
    assert!(game.events.iter().any(|e| e.turn.hold));
    for (i, rate) in [2.7, 4.25].into_iter().enumerate() {
        let mut n = 0;
        for e in game.events.iter().filter(|e| e.side == i) {
            n += 1;
            assert_eq!(e.turn.frame, (f64::from(n * 60) / rate).ceil() as u32);
        }
        assert_eq!(n, (rate * 10.0).floor() as u32);
    }
    assert!(moves.len() > game.events.len());
    let mut stream = moves.into_iter();
    let replay = conduct(101, 600, cfg, |o| {
        let (side, frame, input) = stream.next().unwrap();
        assert_eq!((side, frame), (o.side, o.position.frame));
        Ok(Some(input))
    })
    .unwrap();
    assert_eq!(replay, game);
    assert!(stream.next().is_none());
}

#[test]
fn steady_play_uses_real_inputs_to_delay_a_lock_only_if_needed() {
    let cfg = Search {
        handling: Handling {
            fixed_gravity: Some(20_000),
            ..Handling::default()
        },
        ..paced(0.7)
    };
    let p = Position::default();
    let q = [Piece::O; 6];
    let choose = |cfg, mode| p.decide(&q, cfg, mode, None).input.unwrap();
    let ordinary = choose(cfg, Selection::Base);
    let adjusted = choose(cfg, Selection::Steady);
    assert!(!ordinary.path.ends_with('H'));
    assert!(adjusted.path.ends_with('H'));
    assert_eq!(
        p.clone()
            .play_path(&q, adjusted.hold, &adjusted.path, cfg)
            .unwrap()
            .frame,
        86
    );
    for pace in [Pace::default(), Pace::new(3.137).unwrap()] {
        let fast = Search { pace, ..cfg };
        assert_eq!(
            choose(fast, Selection::Steady),
            choose(fast, Selection::Base)
        );
    }
}

#[test]
fn late_actions_and_forced_locks_are_not_retimed() {
    let cfg = paced(120.);
    let game = play(42, 120, [cfg; 2]).unwrap();
    assert!(game.events.iter().any(|e| e.turn.landing.frames > 1));
    let cfg = Search {
        handling: Handling {
            fixed_gravity: Some(20000),
            lock_delay: 3,
            ..Default::default()
        },
        ..paced(0.5)
    };
    let game = play(42, 60, [cfg; 2]).unwrap();
    assert!(
        game.events
            .iter()
            .all(|e| !e.turn.landing.path.ends_with('H'))
    );
    assert!(game.events.len() > 4);
    let early = conduct(42, 120, [paced(0.5); 2], |_| {
        Ok(Some(Input {
            hold: false,
            path: "H".into(),
        }))
    });
    assert!(early.is_err());
}

#[test]
fn phase_of_arrival_changes_rise_on_a_non_clear() {
    let mut p = Position::default();
    p.duel
        .step(
            0,
            [
                None,
                Some(Lock {
                    lines: 4,
                    perfect_clear: true,
                    ..Default::default()
                }),
            ],
        )
        .unwrap();
    let visible = [Piece::O; 6];
    let first = p.plan(&visible, paced(2.)).unwrap();
    let fast = p.plan(&visible, paced(5.)).unwrap();
    let rows = |t: &tetrisbot::games::tetrio::planner::Turn| {
        t.outcome.risen.iter().map(|p| p.lines).sum::<u64>()
    };
    assert_eq!((rows(&first.turns[0]), rows(&first.turns[1])), (8, 1));
    assert_eq!((rows(&fast.turns[0]), rows(&fast.turns[1])), (0, 8));
    assert_eq!(first.after.field.garbage, 511);
    assert_eq!(fast.after.field.garbage, 255);
}

#[test]
fn very_slow_wait_and_opening_paths_replay_through_gravity() {
    let q = bags(101, 32);
    for rate in [0.5, 1.37, 2.0, 3.37, 5., 20.] {
        let mut position = Position::default();
        let mut cursor = 0;
        let cfg = Search {
            policy: Policy::Tactical,
            ..paced(rate)
        };
        for _ in 0..14 {
            let v = &q[cursor..cursor + 6];
            let plan = position.plan(v, cfg).unwrap();
            for t in &plan.turns[..1] {
                let actual = position.play_path(v, t.hold, &t.landing.path, cfg).unwrap();
                assert_eq!(actual, *t);
                cursor += actual.consumed;
            }
        }
        if rate <= 5.0 {
            assert_eq!(position.frame, (840.0 / rate).ceil() as u32);
        }
    }
}

#[test]
fn both_players_only_see_completed_locks() {
    let cfg = paced(2.);
    let first = play(321, 30, [cfg; 2]).unwrap();
    let mut calls = 0;
    conduct(321, 60, [cfg; 2], |o| {
        let expected = if calls < 2 {
            Board::default()
        } else {
            first.events[1 - o.side].field.board
        };
        assert_eq!(o.opponent.board, expected);
        assert_eq!(o.position.duel.pending()[1], 0);
        calls += 1;
        Ok(Some(Input::from(
            &o.position.plan(o.visible, cfg).unwrap().turns[0],
        )))
    })
    .unwrap();
    assert_eq!(calls, 4);
    let mut p = Position {
        field: Field {
            board: Board([0; 10]),
            garbage: 0,
        },
        ..Default::default()
    };
    assert!(p.play_path(&[Piece::I], false, "...H", cfg).is_none());
}
