use std::time::Instant;
use tetrisbot::{
    Board,
    Piece::{self, *},
    Spin,
    games::tetrio::{
        Duel, Lock, Rotation,
        battle::Opponent,
        planner::{Pace, Policy, Position, Search, Selection},
    },
};

fn quad() -> Lock {
    Lock {
        lines: 4,
        ..Default::default()
    }
}

#[test]
fn roof_bonus_requires_a_visible_t_a_low_root_and_an_empty_queue() {
    use std::collections::BTreeMap;
    use tetrisbot::games::tetrio::planner::{SearchObserver, Turn};
    #[derive(Default)]
    struct Root(BTreeMap<String, i64>);
    impl SearchObserver for Root {
        fn begin(&mut self) {
            self.0.clear();
        }
        fn candidate(&mut self, prefix: &[Turn], t: &Turn, score: i64, kept: bool) {
            if prefix.is_empty() && !kept {
                self.0
                    .insert(format!("{}{}", t.hold, t.landing.path), score);
            }
        }
        fn chosen(&mut self, _: &[Turn]) {}
    }
    let scores = |p: &Position, q: &[Piece], style| {
        let mut records = Root::default();
        let d = p.decide_observed(q, config(), style, None, Some(&mut records));
        assert!(!d.fallback && !records.0.is_empty());
        records.0
    };
    let mut p = Position {
        hold: Some(O),
        ..Position::default()
    };
    p.field.board = Board([3, 3, 3, 3, 0, 1, 3, 3, 3, 3]);
    let q = [O, J, S, Z, I, T];
    let hidden = [O, J, S, Z, I, J, T];
    let base = scores(&p, &q, Selection::Horizon);
    let roof = scores(&p, &q, Selection::Roof);
    assert_eq!(scores(&p, &q, Selection::AllSpin), roof);
    assert_eq!(
        scores(&p, &hidden, Selection::AllSpin),
        scores(&p, &hidden[..6], Selection::Horizon)
    );
    assert_eq!(
        base.keys().collect::<Vec<_>>(),
        roof.keys().collect::<Vec<_>>()
    );
    assert!(base.iter().any(|(k, v)| roof[k] > *v));
    assert_eq!(
        scores(&p, &hidden, Selection::Roof),
        scores(&p, &hidden, Selection::Horizon)
    );
    let mut high = p.clone();
    high.field.board.0[0] = (1 << 13) - 1;
    assert_eq!(
        scores(&high, &q, Selection::AllSpin),
        scores(&high, &q, Selection::Horizon)
    );
    assert_eq!(
        scores(&high, &q, Selection::Roof),
        scores(&high, &q, Selection::Horizon)
    );
    attack(&mut p, 1);
    assert_eq!(
        scores(&p, &q, Selection::AllSpin),
        scores(&p, &q, Selection::Horizon)
    );
    assert_eq!(
        scores(&p, &q, Selection::Roof),
        scores(&p, &q, Selection::Horizon)
    );
}
fn charged(n: u32) -> Position {
    let mut p = Position {
        hold: Some(I),
        ..Position::default()
    };
    p.field.board = Board([31, 31, 31, 15, 0, 15, 31, 31, 31, 31]);
    p.field.garbage = 15;
    for i in 0..=n {
        p.frame += 1;
        p.duel
            .step(
                p.frame,
                [
                    Some(Lock {
                        lines: 1,
                        rotation: Some(Rotation {
                            piece: J,
                            immobile: true,
                            t_spin: Spin::None,
                        }),
                        ..Default::default()
                    }),
                    (i > 0).then_some(Lock {
                        lines: 2,
                        ..Default::default()
                    }),
                ],
            )
            .unwrap();
        p.frame += 1;
        p.duel.step(p.frame, [Some(Lock::default()); 2]).unwrap();
    }
    assert_eq!(p.duel.pending(), [0, 0]);
    p
}

fn attack(p: &mut Position, lines: u64) {
    for _ in 0..lines {
        p.frame += 1;
        p.duel
            .step(
                p.frame,
                [
                    None,
                    Some(Lock {
                        lines: 2,
                        ..Lock::default()
                    }),
                ],
            )
            .unwrap();
        p.frame += 1;
        p.duel.step(p.frame, [None, Some(Lock::default())]).unwrap();
    }
    assert_eq!(p.duel.pending()[0], lines);
}
fn config() -> Search {
    Search {
        width: 6,
        depth: 1,
        workers: 1,
        policy: Policy::Free,
        pace: Pace::new(2.7).unwrap(),
        ..Default::default()
    }
}

#[test]
fn a_shorter_hold_route_can_make_the_average_deadline() {
    // 1419179825 P1 ply 3, before any opposing interaction.
    let mut p = Position {
        hold: Some(S),
        frame: 10,
        ..Default::default()
    };
    p.field.board = Board([1, 1, 1, 1, 0, 0, 1, 3, 1, 0]);
    for f in [5, 10] {
        p.duel.step(f, [Some(Lock::default()), None]).unwrap();
    }
    let q = [O, Z, L, J, J, O];
    for rate in ["avg:14.5", "raw", "3.7"] {
        let cfg = Search {
            width: 4,
            depth: 2,
            pace: rate.parse().unwrap(),
            ..config()
        };
        let base = p.decide(&q, cfg, Selection::Base, None);
        let fast = p.decide(&q, cfg, Selection::Swift, None);
        assert_eq!((fast.expanded, &fast.kept), (base.expanded, &base.kept));
        if rate == "avg:14.5" {
            let b = base.input.unwrap();
            let a = fast.input.unwrap();
            assert!(b.hold && a.hold);
            assert_eq!(
                p.clone().play_path(&q, b.hold, &b.path, cfg).unwrap().frame,
                17
            );
            assert_eq!(
                p.clone().play_path(&q, a.hold, &a.path, cfg).unwrap().frame,
                13
            );
            assert_eq!(fast.selected, 1);
        } else {
            assert_eq!(fast.input, base.input);
            assert_eq!(fast.selected, 0);
        }
    }
}

#[test]
fn high_quiet_shelter_rescues_a_clear_but_skips_a_false_positive() {
    // Samples 3283388079-1 ply 464 and 3324524207-1 ply 1068.
    for (cols, garbage, held, q, frame, pps, rerank) in [
        (
            [
                262143, 262143, 524224, 262143, 131071, 231423, 522303, 524287, 262143, 163839,
            ],
            131071,
            I,
            [J, S, O, T, Z, L],
            13890,
            2.,
            true,
        ),
        (
            [
                4194302, 425855, 1048559, 508159, 1048575, 2097151, 4194303, 4194303, 2097137,
                638879,
            ],
            524287,
            O,
            [Z, J, T, T, L, J],
            12804,
            5.,
            false,
        ),
    ] {
        let mut p = Position {
            hold: Some(held),
            frame,
            ..Position::default()
        };
        p.field.board = Board(cols);
        p.field.garbage = garbage;
        for f in 1..=frame / (60. / pps) as u32 {
            p.duel.step(f, [Some(Lock::default()), None]).unwrap();
        }
        let cfg = Search {
            width: 8,
            depth: 3,
            pace: Pace::new(pps).unwrap(),
            ..config()
        };
        let base = p.decide(&q, cfg, Selection::Base, None);
        let pick = p.decide(&q, cfg, Selection::Shelter, None);
        assert_eq!(base.expanded, pick.expanded);
        assert_eq!(base.alternatives[0].first.landing.lock.lines, 0);
        assert_eq!(pick.input != base.input, rerank);
        if rerank {
            let m = pick.input.unwrap();
            let actual = p.clone().play_path(&q, m.hold, &m.path, cfg).unwrap();
            assert_eq!(actual.landing.lock.lines, 1);
            assert_eq!(actual, pick.alternatives[pick.selected].first);
        }
        attack(&mut p, 1);
        let base = p.decide(&q, cfg, Selection::Base, None);
        assert_eq!(
            p.decide(&q, cfg, Selection::Shelter, None).input,
            base.input
        );
    }
}

#[test]
fn horizon_trades_width_for_depth_only_with_visible_pressure() {
    let mut p = Position {
        hold: Some(S),
        ..Position::default()
    };
    p.field.board = Board([0, 0, 0, 0, 0x1ffff, 0, 0, 0, 0, 0]);
    let q = [I, J, Z, O, T, L, S];
    let config = |pps| Search {
        width: 8,
        depth: 3,
        pace: Pace::new(pps).unwrap(),
        ..config()
    };
    let quiet = p.decide(&q, config(2.7), Selection::Horizon, None);
    assert_eq!(
        quiet.input,
        p.decide(&q, config(2.7), Selection::Base, None).input
    );
    assert_eq!((quiet.planned_width, quiet.planned_depth), (8, 3));
    for (height, depth) in [(15, 3), (16, 5), (17, 5)] {
        p.field.board.0[4] = (1 << height) - 1;
        let earlier = p.decide(&q, config(3.137), Selection::EarlyHorizon, None);
        assert_eq!(earlier.planned_depth, depth);
        assert_eq!(earlier.planned_width * (depth - 1), 16);
    }
    attack(&mut p, 1);
    // The packet is one frame old. Two 10-PPS targets don't reach maturity.
    let fast = p.decide(&q, config(10.), Selection::Horizon, None);
    assert_eq!((fast.planned_width, fast.planned_depth), (8, 3));
    let slow = p.decide(&q, config(3.7), Selection::Horizon, None);
    assert_eq!((slow.planned_width, slow.planned_depth), (4, 5));
    assert_eq!(slow.planned_width * (slow.planned_depth - 1), 8 * 2);
    let mut hidden = q;
    hidden[6] = J;
    let parallel = p.decide(
        &hidden,
        Search {
            workers: 3,
            ..config(3.7)
        },
        Selection::Horizon,
        None,
    );
    assert_eq!(parallel.input, slow.input);
    assert_eq!(parallel.kept, slow.kept);
    assert_eq!(parallel.expanded, slow.expanded);
    let same = p.decide(&q, config(3.7), Selection::EarlyHorizon, None);
    assert_eq!(same.input, slow.input);
    assert_eq!(same.kept, slow.kept);
    p.hold = None;
    let limited = p.decide(&q, config(3.7), Selection::Horizon, None);
    assert_eq!((limited.planned_width, limited.planned_depth), (5, 4));
    let single = p.decide(
        &q,
        Search {
            width: 1,
            depth: 2,
            ..config(2.)
        },
        Selection::Horizon,
        None,
    );
    assert_eq!((single.planned_width, single.planned_depth), (1, 2));
}

#[test]
fn release_bank_and_dig_all_survive_pruning_and_replay() {
    let mut p = charged(8);
    let cfg = config();
    for incoming in [0, 8] {
        if incoming > 0 {
            attack(&mut p, incoming);
            p.frame += 21;
        }
        let q = [L, O, T];
        for mode in [Selection::Release, Selection::Bank, Selection::Dig] {
            let d = p.decide(&q, cfg, mode, None);
            assert_eq!(d.release_by_lines.iter().sum::<usize>(), d.generated[2]);
            assert_eq!(
                d.retained_release_by_lines.iter().sum::<usize>(),
                d.kept.last().unwrap()[2]
            );
            assert!(d.release_by_lines[0] > 0);
            assert!(
                d.kept[0].iter().all(|&n| n > 0),
                "{:?} {:?}",
                d.generated,
                d.kept
            );
            let m = d.input.unwrap();
            let t = p.clone().play_path(&q, m.hold, &m.path, cfg).unwrap();
            assert_eq!(t, d.alternatives[d.selected].first);
            if mode == Selection::Release {
                assert_eq!(t.outcome.raw, [3, 3, 2]);
                assert_eq!(t.outcome.cancelled, incoming);
                assert_eq!(t.outcome.sent.iter().sum::<u64>(), 8 - incoming);
            } else {
                assert_eq!(t.piece, I);
                assert_eq!(t.landing.lock.garbage_lines, 4);
                assert_eq!(t.outcome.charge(), 9);
                assert_eq!(t.outcome.raw, [6]);
                assert_eq!(t.outcome.cancelled, incoming.min(6));
            }
        }
    }
}

#[test]
fn release_coverage_distinguishes_ordinary_singles_doubles_and_triples() {
    for lines in 1..=3 {
        let mut p = charged(8);
        p.hold = Some(O);
        p.field.garbage = 0;
        p.field.board = Board([(1 << lines) - 1; 10]);
        p.field.board.0[4] = 0;
        let d = p.decide(&[I], config(), Selection::Release, None);
        assert!(d.release_by_lines[lines - 1] > 0);
        assert!(d.retained_release_by_lines[lines - 1] > 0);
        let chosen = &d.alternatives[d.selected].first;
        assert_eq!(usize::from(chosen.landing.lock.lines), lines);
        assert_eq!(chosen.outcome.released, 8);
    }
}

#[test]
fn observed_single_packets_account_for_cancelled_and_sent_reserve() {
    for (charge, packets) in [(14, [5, 5, 4]), (8, [3, 3, 2])] {
        let mut p = charged(charge);
        if charge == 14 {
            attack(&mut p, 14);
        }
        let out = p
            .duel
            .step(
                p.frame + 1,
                [
                    Some(Lock {
                        lines: 1,
                        ..Default::default()
                    }),
                    None,
                ],
            )
            .unwrap()[0]
            .take()
            .unwrap();
        assert_eq!(out.raw, packets);
        assert_eq!(out.released, u64::from(charge));
        if charge == 14 {
            assert_eq!(out.cancelled, 14);
            assert!(out.sent.is_empty());
        } else {
            assert_eq!(out.sent, packets);
        }
    }
}

#[test]
fn no_opponent_and_unknown_bags_have_explicit_fallbacks() {
    let p = charged(8);
    let q = [L, S, I, Z, O, T, J];
    let cfg = Search {
        depth: 3,
        ..config()
    };
    let base = p.plan(&q, cfg).unwrap();
    let blind = p.decide(&q, cfg, Selection::Timing, None);
    let hidden = p.decide(&q, cfg, Selection::Cadence, None);
    assert_eq!(hidden.input, blind.input);
    assert_eq!(hidden.reply_frames, None);
    assert_eq!(
        blind.input.as_ref().unwrap().path,
        base.turns[0].landing.path
    );
    let opponent = Opponent {
        b2b: Some(12),
        locks: 19,
        last_interval: 21,
        last_frame: p.frame,
        ..Opponent::default()
    };
    let a = p.decide(&q, cfg, Selection::Timing, Some(opponent));
    let fallback = p.decide(&q, cfg, Selection::Cadence, Some(opponent));
    assert_eq!(a.input, fallback.input);
    assert_eq!(a.reply_frames, Some([p.frame + 21, p.frame + 42]));
    assert_eq!(a.reply_frames, fallback.reply_frames);
    assert!(!fallback.cadence_fitted);
    let estimate = Some([p.frame + 20, p.frame + 41]);
    let fitted = p.decide(
        &q,
        cfg,
        Selection::Cadence,
        Some(Opponent {
            estimated_locks: estimate,
            ..opponent
        }),
    );
    assert!(fitted.cadence_fitted);
    assert_eq!(fitted.reply_frames, estimate);
    assert_eq!(fitted.kept, a.kept);
    let mut other = q;
    other[6] = Piece::I;
    let b = p.decide(
        &other,
        Search { workers: 3, ..cfg },
        Selection::Timing,
        Some(opponent),
    );
    assert_eq!(a.input, b.input);
    let projections = |d: &tetrisbot::games::tetrio::planner::Decision| {
        d.alternatives
            .iter()
            .map(|c| (c.score, c.pressure))
            .collect::<Vec<_>>()
    };
    assert_eq!(projections(&a), projections(&b));
    assert_eq!(projections(&a), projections(&fallback));
    assert_eq!(a.kept, b.kept);
    assert_eq!(a.kept.len(), 3);
}

#[test]
fn expired_budget_still_returns_a_real_input() {
    let mut p = Position::default();
    let cfg = Search {
        deadline: Some(Instant::now()),
        ..config()
    };
    let d = p.decide(&[T, I], cfg, Selection::Timing, Some(Opponent::default()));
    assert!(d.expired && d.fallback && d.depth == 0);
    let m = d.input.unwrap();
    let turn = p.play_path(&[T, I], m.hold, &m.path, cfg).unwrap();
    assert_eq!(turn.frame, 23);
}

#[test]
fn five_against_three_has_one_net_packet() {
    let mut duel = Duel::default();
    let out = duel.step(1, [Some(quad()), Some(quad())]).unwrap();
    assert_eq!(out[0].as_ref().unwrap().crossed, 4);
    duel.step(2, [Some(Lock::default()); 2]).unwrap();
    let out = duel
        .step(
            3,
            [
                Some(quad()),
                Some(Lock {
                    lines: 1,
                    rotation: Some(Rotation {
                        piece: T,
                        immobile: true,
                        t_spin: Spin::Full,
                    }),
                    ..Lock::default()
                }),
            ],
        )
        .unwrap();
    assert_eq!(out[0].as_ref().unwrap().raw, [5]);
    assert_eq!(out[1].as_ref().unwrap().raw, [3]);
    for o in out.iter().flatten() {
        assert_eq!(o.crossed, 3);
    }
    assert_eq!(duel.pending(), [0, 2]);
}
