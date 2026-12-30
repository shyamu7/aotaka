use super::*;
use crate::{
    Duel, Packet,
    Piece::*,
    battle::{Observation, Opponent},
    configured::{self, SeatState},
    planner::{Pace, Selection},
};
use aotaka_engine::policy::{Mode, Rules, Visibility};

fn profile(season: Season) -> (Policy, Position) {
    let mut p = configured::defaults(
        "native",
        match season {
            Season::S1 => Rules::TetrioS1,
            Season::S2 => Rules::TetrioS2,
        },
    )
    .unwrap();
    p.strategy.campaign.enabled = true;
    p.tactics.opening = Mode::Off;
    p.tactics.pc = Mode::Off;
    p.search.width = 8;
    p.search.depth = 2;
    (
        p,
        Position {
            duel: Duel::for_season(season),
            ..Position::default()
        },
    )
}

fn play(p: &Policy, pos: &mut Position, piece: Piece, path: &str, prior: Option<&Track>) -> Track {
    let mut cfg = Search {
        frame_budget: 96,
        ..Search::default()
    };
    configured::bind(p, &mut cfg).unwrap();
    let c = Control::new(pos, p, cfg, Selection::Base, None);
    let before = pos.clone();
    let t = pos.play_path(&[piece], false, path, cfg).unwrap();
    *c.track(
        prior,
        &before,
        pos,
        &t,
        &[],
        Step {
            ply: 0,
            opening: false,
        },
    )
    .unwrap()
}

#[test]
fn surge_uses_real_release_credit_and_the_activation_frame() {
    for season in [Season::S1, Season::S2] {
        for frame in [18, 19] {
            let (p, mut pos) = profile(season);
            pos.field.board.0 = [1, 1, 1, 0, 0, 0, 0, 1, 1, 3];
            pos.frame = frame;
            let player = &mut pos.duel.players[0];
            player.b2b = Some(4);
            player.queue.push_back(Packet {
                frame: 0,
                index: 0,
                lines: 8,
            });
            let track = play(&p, &mut pos, I, "H", None);
            let result = track.plan.report();
            assert_eq!(
                track.mature,
                if season == Season::S1 || frame == 19 {
                    8
                } else {
                    0
                }
            );
            if season == Season::S2 {
                assert_eq!(result["released"], 4);
                assert_eq!(result["cancelled"], 8);
                assert_eq!(track.chain_delta, 8);
                assert_eq!(pos.duel.pending()[0], 0);
            } else {
                assert_eq!(result["released"], 0);
                assert_eq!(track.chain_delta, 0);
                assert_eq!(pos.duel.pending()[0], 8);
            }
        }
    }
}

#[test]
fn same_executed_l_spin_only_sets_up_all_mini_in_s2() {
    for season in [Season::S1, Season::S2] {
        let (p, mut pos) = profile(season);
        pos.frame = 427;
        pos.field.board.0 = [3, 0, 21, 29, 31, 31, 31, 15, 7, 15];
        let track = play(
            &p,
            &mut pos,
            L,
            &format!("CLLLLSF{}FCH", ".".repeat(48)),
            None,
        );
        assert_eq!(track.setup, season == Season::S2);
        assert_eq!(
            track.plan.report()["pattern"],
            if season == Season::S2 {
                "all_mini"
            } else {
                "none"
            }
        );
    }
}

#[test]
fn only_legal_consecutive_well_clears_extend_a_channel() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.tactics.four_wide = Mode::Auto;
        pos.field.board.0 = [15, 15, 15, 0, 0, 0, 0, 15, 15, 15];
        let mut t = play(&p, &mut pos, I, "H", None);
        assert_eq!(t.well.unwrap().left, 3);
        assert_eq!(t.well.unwrap().clears, 1);
        t = play(&p, &mut pos, I, "H", Some(&t));
        assert_eq!(t.well.unwrap().clears, 2);
        assert_eq!(t.plan.age, 2);
        p.tactics.four_wide = Mode::Off;
        assert!(play(&p, &mut pos, I, "H", Some(&t)).well.is_none());
    }
}

fn decide(
    p: &Policy,
    pos: &Position,
    q: &[Piece],
    s: &mut SeatState,
    workers: usize,
) -> (Decision, Value) {
    let mut cfg = Search {
        workers,
        ..Default::default()
    };
    let mode = configured::bind(p, &mut cfg).unwrap();
    let (d, _, work) = configured::decide_with_state(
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
        s,
    );
    (d, work)
}

#[test]
fn only_confirmed_first_step_can_cross_a_lock() {
    for season in [Season::S1, Season::S2] {
        let (mut p, root) = profile(season);
        p.visibility = Visibility::Meter;
        for scenario in [
            "confirmed",
            "unconfirmed",
            "input_changed",
            "field_changed",
            "incoming_changed",
            "supply_changed",
            "chain_changed",
            "policy_changed",
        ] {
            let mut p = p.clone();
            let mut s = SeatState::default();
            let mut pos = root.clone();
            let mut q = [I, O, T, S, Z, L, J, L];
            let (d, _) = decide(&p, &pos, &q[..6], &mut s, 1);
            let info = d.policy_report();
            let first = &info["campaign"]["first"];
            assert_eq!(info["campaign"]["resume"], "fresh");
            let mut cfg = Search::default();
            configured::bind(&p, &mut cfg).unwrap();
            let m = d.input.unwrap();
            let t = pos.play_path(&q[..6], m.hold, &m.path, cfg).unwrap();
            if scenario != "unconfirmed" {
                s.campaign.confirm(
                    pos.locks(),
                    Some((m.hold ^ (scenario == "input_changed"), &m.path)),
                );
            }
            match scenario {
                "field_changed" => pos.field.board.0[0] |= 1 << 6,
                "incoming_changed" => pos.duel.players[0].queue.push_back(Packet {
                    frame: pos.frame,
                    index: 0,
                    lines: 2,
                }),
                "supply_changed" => q.swap(t.consumed, t.consumed + 1),
                "chain_changed" => pos.duel.players[0].b2b = Some(2),
                "policy_changed" => p.strategy.campaign.power += 1,
                _ => {}
            }
            let (d, _) = decide(&p, &pos, &q[t.consumed..t.consumed + 6], &mut s, 1);
            let info = d.policy_report();
            assert_eq!(info["campaign"]["resume"], scenario);
            assert_eq!(
                info["campaign"]["first"]["from"],
                if scenario == "confirmed" {
                    first["kind"].clone()
                } else {
                    json!("none")
                }
            );
        }
    }
}

#[test]
fn widening_and_workers_preserve_ordered_plans_and_never_spend_an_extra_parent() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.visibility = Visibility::Own;
        p.search.initial_width = 2;
        p.search.max_expansions = 15;
        let q = [I, T, J, Z, O, S];
        let (a, budget) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        pos.duel.players[0].queue.push_back(Packet {
            frame: 0,
            index: 0,
            lines: 12,
        });
        let (b, other) = decide(&p, &pos, &q, &mut SeatState::default(), 2);
        let info = a.policy_report();
        let c = &info["campaign"];
        assert_eq!(info, b.policy_report());
        assert_eq!(budget, other);
        assert!(budget["expansions"].as_u64().unwrap() <= 15);
        assert_eq!(c["line"].as_array().unwrap().len(), a.depth);
        assert_eq!(c["first"], c["line"][0]);
        assert!(!c["alternatives"].as_array().unwrap().is_empty());
        assert_eq!(c["witness"].as_array().unwrap().len(), a.depth);
        assert_eq!(
            c["alternative_routes"].as_array().unwrap().len(),
            c["alternatives"].as_array().unwrap().len()
        );
        p.strategy.campaign.enabled = false;
        assert!(
            decide(&p, &pos, &q, &mut SeatState::default(), 2)
                .0
                .policy_report()
                .get("campaign")
                .is_none()
        );
    }
}

#[test]
fn real_duels_confirm_each_seat_independently_and_replay_from_inputs() {
    for season in [Season::S1, Season::S2] {
        let (p, _) = profile(season);
        let log =
            configured::play(42, 160, &[p.clone(), p], [Pace::new(3.75).unwrap(); 2], 2).unwrap();
        let d = log["decisions"].as_array().unwrap();
        for (i, x) in d.iter().enumerate() {
            assert_eq!(
                x["policy"]["campaign"]["resume"],
                if i < 2 { "fresh" } else { "confirmed" }
            );
        }
        crate::record::verify(&log).unwrap();
    }
}

#[test]
fn reset_coverage_requires_a_replayed_pc_and_permission_for_dpc() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.offline = true;
        p.tactics.pc = Mode::Force;
        p.pc.allow_continuation = true;
        p.strategy.pc_chain = true;
        pos.hold = Some(O);
        pos.field.board.0[..8].fill(15);
        let q = [I, O, J, S, Z, T];
        let (d, _) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        let r = d.policy_report();
        assert_eq!(r["pc_hint"]["locks"], 2);
        assert!(r["pc_reset"]["two_line_total"].is_number(), "{r}");
        assert_eq!(r["pc_reset"]["dpc_total"], 0);
        assert_eq!(r["plan"]["pc_at"], 2);
        assert_eq!(r["campaign"]["line"].as_array().unwrap().len(), 2);
        p.search.max_expansions = 16;
        let (limited, _) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        assert!(limited.policy_report()["pc_reset"].is_null());
        p.search.max_expansions = 0;
        p.pc.allow_continuation = false;
        let (d, _) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        assert!(d.policy_report()["pc_reset"].is_null());
    }
}

#[test]
fn mirrored_lookup_keeps_the_authorized_opening_and_local_execution() {
    for season in [Season::S1, Season::S2] {
        let (mut p, pos) = profile(season);
        p.offline = true;
        p.tactics.opening = Mode::Force;
        p.strategy.book_mirror = true;
        p.strategy.book_depth = 3;
        p.opening.allowed = Some(vec!["cc-bt-loop".to_owned()]);
        let q = [I, O, T, J, L, S];
        let (d, _) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        let report = d.policy_report();
        assert_eq!(report["opening"], "cc-bt-loop");
        assert!(!report["campaign"]["witness"].as_array().unwrap().is_empty());
        p.tactics.opening = Mode::Off;
        let (d, _) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        assert!(d.policy_report()["opening"].is_null());
    }
}

#[test]
fn ren_cut_uses_an_executable_hold_sibling_and_changes_rank_before_pruning() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.tactics.combo = Mode::Auto;
        p.strategy.campaign.ren_cut = 23;
        pos.field.board.0 = [1, 1, 1, 0, 0, 0, 0, 1, 1, 3];
        pos.duel.players[0].combo = Some(3);
        let mut cfg = Search::default();
        let mode = configured::bind(&p, &mut cfg).unwrap();
        let family = |hold, opt: &Policy| {
            let mut pos = pos.clone();
            pos.hold = Some(hold);
            let c = Control::new(&pos, opt, cfg, mode, None);
            let node = Node {
                pos,
                cursor: 0,
                score: 0,
                basis: Default::default(),
                gain: 0,
                on_route: false,
                turns: vec![],
                track: None,
                evidence: 0,
            };
            let children = node.expand(&[O, Z], cfg, &opening::Route::default(), Some(&c), None);
            assert_eq!(
                children.iter().any(|n| n.turns.last.landing.lock.lines > 0),
                hold == I
            );
            let child = children.iter().find(|n| !n.turns.last.hold).unwrap();
            (child.score, child.track.as_ref().unwrap().plan.report())
        };
        let (scored, row) = family(I, &p);
        assert_eq!(row["can_continue"], true);
        assert_eq!(row["ren_cost"], 69);
        assert_eq!(family(T, &p).1["ren_cost"], 0);
        p.strategy.campaign.ren_cut = 0;
        assert_eq!(family(I, &p).0 - scored, 69);
    }
}

#[test]
fn s2_distinguishes_short_unconverted_clears_from_confirmed_finishers() {
    let result = |season, combo, b2b| {
        let (mut p, mut pos) = profile(season);
        p.tactics.combo = Mode::Auto;
        pos.field.board.0 = [1, 1, 1, 0, 0, 0, 0, 1, 1, 3];
        pos.duel.players[0].combo = Some(combo);
        pos.duel.players[0].b2b = b2b;
        play(&p, &mut pos, I, "H", None)
    };
    let low = result(Season::S2, 0, None);
    assert_eq!(low.finish_kind, "low_ren");
    assert!(low.finish_value < 0);
    assert_eq!(result(Season::S2, 4, None).finish_kind, "long_or_defensive");
    assert_ne!(result(Season::S2, 0, Some(4)).finish_kind, "high_surge");
    let high = result(Season::S2, 0, Some(5));
    assert_eq!(high.finish_kind, "high_surge");
    assert!(high.finish_value > 0 && high.chain_delta >= 5);
    assert_eq!(result(Season::S1, 0, Some(5)).finish_kind, "ordinary");
}

#[test]
fn exclusive_pc_suppresses_marginal_bonuses_without_changing_judge_damage() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.tactics.pc = Mode::Auto;
        p.tactics.combo = Mode::Auto;
        p.strategy.pc_exclusive = true;
        pos.field.board.0 = [1, 1, 1, 0, 0, 0, 0, 1, 1, 1];
        pos.duel.players[0].combo = Some(4);
        pos.duel.players[0].b2b = Some(5);
        let first = play(&p, &mut pos.clone(), I, "H", None);
        assert_eq!(first.plan.kind, Kind::Pc);
        assert_eq!(first.finish_value, 0);
        assert_eq!(first.defend, 0);
        p.strategy.campaign.chain = 99;
        let second = play(&p, &mut pos.clone(), I, "H", None);
        assert_eq!(first.plan.gain, second.plan.gain);
        p.strategy.pc_exclusive = false;
        let other = play(&p, &mut pos, I, "H", None);
        assert!(other.plan.gain > second.plan.gain);
        assert_eq!(first.plan.report()["sent"], other.plan.report()["sent"]);
    }
}

#[test]
fn phase_permissions_change_inside_a_single_search_and_apply_to_pc_hint() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.tactics.four_wide = Mode::Auto;
        p.tactics.opening = Mode::Auto;
        p.four_wide.allow_midgame = false;
        pos.duel.players[0].locks = 13;
        pos.field.board.0 = [15, 15, 15, 0, 0, 0, 0, 15, 15, 15];
        let cfg = Search::default();
        let c = Control::new(&pos, &p, cfg, Selection::Base, None);
        assert!(c.active(&pos).four_wide.enabled() && c.active(&pos).opening.enabled());
        pos.play_path(&[I], false, "H", cfg).unwrap();
        assert!(!c.active(&pos).four_wide.enabled() && !c.active(&pos).opening.enabled());
        let before = pos.clone();
        let t = pos.play_path(&[I], false, "H", cfg).unwrap();
        let follow = c
            .track(
                None,
                &before,
                &pos,
                &t,
                &[],
                Step {
                    ply: 1,
                    opening: true,
                },
            )
            .unwrap();
        assert!(follow.well.is_none());
        assert_ne!(follow.plan.kind, Kind::Opening);

        let (mut p, mut pos) = profile(season);
        p.tactics.pc = Mode::Auto;
        p.pc.allow_midgame = false;
        p.strategy.pc_chain = true;
        p.pc.allow_continuation = true;
        pos.hold = Some(O);
        pos.field.board.0[..8].fill(15);
        let q = [I, O, J, S, Z, T];
        pos.duel.players[0].locks = 9;
        let limited = decide(&p, &pos, &q, &mut SeatState::default(), 2).0;
        assert!(limited.policy_report()["pc_hint"].is_null());
        p.pc.allow_midgame = true;
        let one = decide(&p, &pos, &q, &mut SeatState::default(), 1).0;
        let two = decide(&p, &pos, &q, &mut SeatState::default(), 2).0;
        assert_eq!(one.policy_report()["pc_hint"]["locks"], 2);
        let mut a = one.policy_report();
        let mut b = two.policy_report();
        assert_eq!(
            a.as_object_mut().unwrap().remove("pc_parallel"),
            Some(json!(false))
        );
        let launched = b.as_object_mut().unwrap().remove("pc_parallel");
        assert_eq!(launched, Some(json!(cfg!(not(target_arch = "wasm32")))));
        assert_eq!(a, b);
        p.strategy.pc_overlap = true;
        p.strategy.pc_expectimax = true;
        let (one, w1) = decide(&p, &pos, &q, &mut SeatState::default(), 1);
        let (two, w2) = decide(&p, &pos, &q, &mut SeatState::default(), 2);
        assert_eq!(w1["expansions"], w2["expansions"]);
        assert_eq!(w1["root_reuses"], w2["root_reuses"]);
        assert_eq!(one.policy_report()["pc_overlap"], false);
        assert_eq!(
            two.policy_report()["pc_overlap"],
            cfg!(not(target_arch = "wasm32"))
        );
        assert_eq!(
            one.policy_report()["pc_hint"],
            two.policy_report()["pc_hint"]
        );
        assert_eq!(
            one.policy_report()["pc_reset"],
            two.policy_report()["pc_reset"]
        );
        assert_eq!(one.policy_report()["plan"], two.policy_report()["plan"]);
        p.search.max_expansions = 1;
        let (limited, _) = decide(&p, &pos, &q, &mut SeatState::default(), 2);
        assert_eq!(limited.policy_report()["pc_overlap"], false);
    }
}

#[test]
fn four_wide_evidence_and_selected_plan_share_non_default_danger() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.tactics.four_wide = Mode::Auto;
        pos.field.board.0 = [31, 31, 31, 0, 0, 0, 0, 31, 31, 31];
        let cfg = Search::default();
        let before = pos.clone();
        let t = pos.play_path(&[I], false, "H", cfg).unwrap();
        for danger in [4, 5] {
            p.strategy.campaign.danger = danger;
            let c = Control::new(&before, &p, cfg, Selection::Base, None);
            let w = c
                .track(
                    None,
                    &before,
                    &pos,
                    &t,
                    &[],
                    Step {
                        ply: 0,
                        opening: false,
                    },
                )
                .unwrap();
            assert_eq!(w.well.is_some(), danger > 4);
            let evidence = c.evidence(&before, &pos, &t, false, &mut 0);
            assert_eq!(
                evidence & super::super::bit(aotaka_engine::policy::Tactic::FourWide) != 0,
                danger > 4
            );
        }
    }
}

#[test]
fn book_prefix_is_rechecked_with_real_hold_clock_and_landing_cells() {
    use super::super::{BookPaths, Hint};
    let hint = |t: &Turn| {
        let mut cells = t.landing.cells;
        cells.sort_unstable();
        Hint {
            piece: t.piece,
            hold: t.hold,
            cells,
            source: "cc-bt-loop",
            locks: 1,
            pc: false,
        }
    };
    for season in [Season::S1, Season::S2] {
        let (mut p, pos) = profile(season);
        p.tactics.opening = Mode::Auto;
        let mut cfg = Search::default();
        let mode = configured::bind(&p, &mut cfg).unwrap();
        let control = Control::new(&pos, &p, cfg, mode, None);
        let mut projected = pos.clone();
        let q = [I, O, T, Z, L, J];
        let first = projected.play_path(&q, true, "H", cfg).unwrap();
        let board = projected.field.board;
        let second = projected
            .play_path(&q[first.consumed..], false, "LLLH", cfg)
            .unwrap();
        let mut paths = BookPaths::default();
        let root = hint(&first);
        let goal = hint(&second);
        assert!(paths.reachable(&control, &pos, cfg, &[root], &board, &goal, &q));
        assert!(!paths.reachable(
            &control,
            &pos,
            cfg,
            &[root],
            &board,
            &goal,
            &[I, T, O, Z, L, J]
        ));
        assert!(!paths.reachable(&control, &pos, cfg, &[root], &pos.field.board, &goal, &q));
        let slow = Search {
            frame_budget: 1,
            ..cfg
        };
        let mut paths = BookPaths::default();
        assert!(paths.reachable(&control, &pos, slow, &[], &pos.field.board, &root, &q));
        assert!(!paths.reachable(&control, &pos, slow, &[root], &board, &goal, &q));
    }
}

#[test]
fn ten_lock_prior_is_not_a_proven_pc() {
    for season in [Season::S1, Season::S2] {
        let (mut p, pos) = profile(season);
        p.tactics.pc = Mode::Auto;
        p.strategy.pc_chain = true;
        p.strategy.pc_four_line = true;
        p.strategy.pc_overlap = true;
        p.pc.allow_opening = true;
        p.pc.allow_continuation = true;
        p.pc.allow_midgame = true;
        let q = [I, L, O, S, Z, T];
        let a = decide(&p, &pos, &q, &mut SeatState::default(), 1)
            .0
            .policy_report();
        let b = decide(&p, &pos, &q, &mut SeatState::default(), 2)
            .0
            .policy_report();
        assert_eq!(a["four_line"]["selected"], true);
        assert_eq!(a["four_line"]["locks"], 10);
        assert_eq!(a["four_line"]["outcomes"], 840);
        assert_eq!(a["four_line"], b["four_line"]);
        assert_eq!(a["line"], b["line"]);
        assert!(a["pc_hint"].is_null());
        assert!(!a["selected"].as_array().unwrap().contains(&json!("pc")));
        p.search.max_expansions = 1;
        assert!(
            decide(&p, &pos, &q, &mut SeatState::default(), 2)
                .0
                .policy_report()["four_line"]
                .is_null()
        );
    }
}

#[test]
fn ten_lock_pc_replans_and_replays_from_six_visible_draws() {
    use aotaka_engine::resources::PcRequest;
    let queue = [
        I, L, O, S, Z, T, J, I, T, J, L, O, S, Z, I, O, T, J, L, S, Z,
    ];
    for season in [Season::S1, Season::S2] {
        let (policy, mut pos) = profile(season);
        let mut cfg = Search {
            frame_budget: 96,
            ..Default::default()
        };
        configured::bind(&policy, &mut cfg).unwrap();
        let (mut cursor, mut lines, mut swaps) = (0, 0, 0);
        for ply in 0..10 {
            let q = &queue[cursor..cursor + 6];
            let req = PcRequest::new(
                &pos.field.board,
                pos.hold,
                q,
                pos.bag_after_preview(q),
                6,
                8,
                true,
            )
            .four_line(true, 12);
            let (routes, plans) = req.advice(None);
            let hint = routes
                .first()
                .map(|r| r[0].hint)
                .or_else(|| plans.first().map(|p| p.first))
                .unwrap();
            assert_eq!(hint.locks, 10 - ply);
            let mut input = None;
            pos.successors(q, cfg, |_, turn| {
                if matches(&hint, &turn) {
                    input = Some(turn.landing.path)
                }
            });
            let t = pos.play_path(q, hint.hold, &input.unwrap(), cfg).unwrap();
            assert!(matches(&hint, &t));
            swaps += usize::from(hint.hold);
            lines += t.landing.lock.lines;
            cursor += t.consumed;
            assert_eq!(t.landing.lock.perfect_clear, ply == 9);
        }
        assert_eq!((swaps, lines, pos.hold), (3, 4, Some(I)));
    }
}
