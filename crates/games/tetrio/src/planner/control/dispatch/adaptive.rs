use super::*;
use crate::{
    Duel, Packet,
    Piece::*,
    Season,
    battle::{Observation, Opponent},
    configured::{self, SeatState},
    planner::{Pace, Selection, opening},
    record,
};
use aotaka_engine::policy::{Policy, Rules, Visibility};

const Q: [crate::Piece; 6] = [I, O, J, S, L, T];

fn profile(season: Season) -> (Policy, Position) {
    let rules = match season {
        Season::S1 => Rules::TetrioS1,
        Season::S2 => Rules::TetrioS2,
    };
    let mut p = configured::defaults("native", rules).unwrap();
    p.strategy.campaign.enabled = true;
    p.tactics.opening = Mode::Off;
    p.tactics.pc = Mode::Off;
    p.decision.adaptive = true;
    p.visibility = Visibility::Meter;
    p.search.depth = 3;
    p.search.width = 8;
    (
        p,
        Position {
            duel: Duel::for_season(season),
            ..Default::default()
        },
    )
}

fn choose(
    p: &Policy,
    root: &Position,
    enemy: Opponent,
    state: &mut SeatState,
    workers: usize,
) -> Decision {
    configured::validate(p).unwrap();
    let mut cfg = Search {
        workers,
        ..Default::default()
    };
    let mode = configured::bind(p, &mut cfg).unwrap();
    let obs = Observation {
        side: 0,
        position: root,
        visible: &Q,
        opponent: enemy,
    };
    configured::decide_with_state(p, obs, cfg, mode, None, state).0
}

fn selected(d: &Decision) -> &Value {
    d.decision_report().unwrap()["adaptive"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["selected"] == true)
        .unwrap()
}

fn root_node(pos: &Position) -> Node {
    Node {
        pos: pos.clone(),
        track: None,
        cursor: 0,
        basis: Default::default(),
        gain: 0,
        on_route: false,
        evidence: 0,
        score: 0,
        turns: vec![],
    }
}

#[test]
fn same_frame_surge_credit_and_due_are_season_specific() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        pos.field.board.0 = [1, 1, 1, 0, 0, 0, 0, 1, 1, 3];
        pos.duel.players[0].b2b = Some(4);
        pos.duel.players[0].queue.push_back(Packet {
            frame: 0,
            index: 0,
            lines: 8,
        });
        let mut cfg = Search::default();
        for enabled in [false, true] {
            p.strategy.campaign.enabled = enabled;
            for frame in [18, 19] {
                pos.frame = frame;
                let mode = configured::bind(&p, &mut cfg).unwrap();
                let mut c = Control::new(&pos, &p, cfg, mode, None);
                c.begin(Some(Read::default()));
                let node = root_node(&pos);
                let children = node.expand(&Q, cfg, &opening::Route::default(), Some(&c), None);
                c.record(&children, &pos, &Q);
                let edge = children
                    .into_iter()
                    .find(|n| !n.first().hold && n.first().landing.path == "H")
                    .unwrap()
                    .into_node();
                let f = c.facts(&pos, &edge, cfg, [0; 3]).unwrap();
                let s2 = season == Season::S2;
                assert_eq!(f.line.due, if s2 && frame == 18 { 0 } else { 8 });
                assert_eq!(f.line.inputs, 1);
                assert_eq!(f.line.timing_ms, 16);
                assert_eq!(f.line.released, if s2 { 4 } else { 0 });
                assert_eq!(f.line.chain_delta, if s2 { 8 } else { 0 });
                assert_eq!(f.cancelled, if s2 { 8 } else { 0 });
                assert_eq!(f.line.bank, 0);
                assert_eq!(f.line.tail, Some(edge.pos.field.board));
                assert_eq!(f.line.depth, 1);
            }
        }
    }
}

#[test]
fn no_reconstruction_or_sibling_mix_after_widening_and_planning() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.search.initial_width = 2;
        p.search.depth = 4;
        pos.field.board.0 = [7, 7, 7, 0, 0, 0, 0, 7, 7, 15];
        pos.duel.players[0].combo = Some(2);
        pos.duel.players[0].queue.push_back(Packet {
            frame: 0,
            index: 0,
            lines: 2,
        });
        let d = choose(&p, &pos, Opponent::default(), &mut SeatState::default(), 1);
        let other = choose(&p, &pos, Opponent::default(), &mut SeatState::default(), 2);
        assert_eq!(d.decision_report(), other.decision_report());
        let proof = &d.control.as_ref().unwrap().proof;
        let row = selected(&d);
        assert_eq!(proof.len(), 4);
        assert_eq!(row["depth"], 4);
        assert_eq!(
            row["input"],
            record::command(proof[0].hold, &proof[0].landing.path)
        );
        assert_eq!(
            row["future_sent"],
            proof[1..3]
                .iter()
                .flat_map(|t| t.outcome.sent.iter())
                .sum::<u64>()
        );
        assert_eq!(
            row["future_cancelled"],
            proof[1..3].iter().map(|t| t.outcome.cancelled).sum::<u64>()
        );
        assert_eq!(row["released"], proof[0].outcome.released);
        let result = &proof[0].outcome;
        assert_eq!(
            row["bank"],
            match season {
                Season::S1 => u32::from(result.b2b.is_some()),
                Season::S2 => result.charge(),
            }
        );
        assert_eq!(d.alternatives[d.selected].first, proof[0]);
        let mut cfg = Search::default();
        configured::bind(&p, &mut cfg).unwrap();
        let mut cursor = 0;
        for t in proof {
            let replay = pos
                .play_path(&Q[cursor..], t.hold, &t.landing.path, cfg)
                .unwrap();
            assert_eq!(&replay, t);
            cursor += t.consumed;
        }
    }
}

#[test]
fn hostile_metadata_cannot_change_private_or_meter_only_decisions() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        pos.frame = 120;
        let enemy = Opponent {
            locks: 12,
            last_frame: 110,
            pending: 18,
            combo: Some(8),
            b2b: Some(10),
            board: crate::Board([0xF_FFFF; 10]),
            ..Default::default()
        };
        for visibility in [Visibility::Own, Visibility::Meter] {
            p.visibility = visibility;
            let mut other = pos.clone();
            if visibility == Visibility::Own {
                other.duel.players[0].queue.push_back(Packet {
                    frame: 0,
                    index: 0,
                    lines: 15,
                });
            }
            let a = choose(&p, &pos, Opponent::default(), &mut SeatState::default(), 1);
            let b = choose(&p, &other, enemy, &mut SeatState::default(), 1);
            assert_eq!(a.input, b.input);
            assert_eq!(a.decision_report(), b.decision_report());
            assert!(a.decision_report().unwrap()["adaptive"]["enemy"].is_null());
        }
    }
}

#[test]
fn a_new_suggestion_for_the_same_own_lock_replaces_its_sample() {
    for season in [Season::S1, Season::S2] {
        let (mut p, mut pos) = profile(season);
        p.opponent.enabled = true;
        p.visibility = Visibility::Both;
        p.search.initial_width = 2;
        p.search.depth = 1;
        let mut state = SeatState::default();
        let mut sample = |pos: &Position, locks, frame| {
            let e = Opponent {
                locks,
                last_frame: frame,
                b2b: Some(4),
                ..Default::default()
            };
            choose(&p, pos, e, &mut state, 1).decision_report().unwrap()["adaptive"]["enemy"]
                .clone()
        };
        pos.frame = 100;
        assert_eq!(sample(&pos, 1, 30)["samples"], 1);
        let replaced = sample(&pos, 2, 60);
        assert_eq!(replaced["samples"], 1);
        assert!(replaced["pps_milli"].is_null());
        pos.duel.players[0].locks += 1;
        pos.frame += 20;
        let next = sample(&pos, 3, 90);
        assert_eq!(next["samples"], 2);
        assert_eq!(next["pps_milli"], 2000);
        assert_eq!(
            next["charge"],
            if season == Season::S2 {
                Value::from(4)
            } else {
                Value::Null
            }
        );
    }
}

#[test]
fn imminent_overflow_vetoes_even_a_matching_exploration_proposal() {
    let (mut p, mut pos) = profile(Season::S2);
    p.decision.solvency = true;
    p.decision.topout = true;
    pos.frame = 99;
    pos.field.board.0[0] = (1 << 12) - 1;
    pos.duel.players[0].queue.push_back(Packet {
        frame: 0,
        index: 0,
        lines: 8,
    });
    let mut cfg = Search::default();
    configured::bind(&p, &mut cfg).unwrap();
    let mut c = Control::new(&pos, &p, cfg, Selection::Base, None);
    c.begin(Some(Read::default()));
    let root = root_node(&pos);
    let children = root.expand(&Q, cfg, &opening::Route::default(), Some(&c), None);
    c.record(&children, &pos, &Q);
    let mut beam: Vec<_> = children
        .into_iter()
        .filter(|n| !n.first().hold)
        .map(Child::into_node)
        .collect();
    // Preserve generated inputs, give the safe horizontal and risky vertical
    // I identical ordinary scores to isolate the exploration override.
    beam.sort_by_key(|n| peak(&n.pos.field.board));
    let risky = beam.pop().unwrap();
    assert!(peak(&risky.pos.field.board) > 20);
    beam.truncate(1);
    let proposal = record::command(false, &risky.turns[0].landing.path);
    beam.push(risky);
    for n in &mut beam {
        n.score = 0;
    }
    let mut d = Decision {
        control: Some(c),
        ..Default::default()
    };
    let i = d.choose(&pos, &beam, cfg, Some(&proposal));
    let report = d.decision_report().unwrap();
    assert_eq!(report["adaptive"]["origin"], "exploration", "{report}");
    assert_eq!(report["adaptive"]["reason"], "topout");
    assert_eq!(report["action_changed"], true);
    assert_eq!(i, 0);
    let t = &beam[i].turns[0];
    assert_ne!(selected(&d)["input"], proposal);
    assert_eq!(d.alternatives[d.selected].first, *t);
    assert_eq!(
        pos.play_path(&Q, t.hold, &t.landing.path, cfg).as_ref(),
        Some(t)
    );
    assert_eq!(peak(&pos.field.board), 20);
}

#[test]
fn actual_duels_replay_and_restore_scouting_from_public_locks() {
    for season in [Season::S1, Season::S2] {
        let (mut p, _) = profile(season);
        p.visibility = Visibility::Both;
        p.opponent.enabled = true;
        p.strategy.campaign.enabled = false;
        let log =
            configured::play(42, 240, &[p.clone(), p], [Pace::new(3.0).unwrap(); 2], 1).unwrap();
        let game = record::verify(&log).unwrap();
        let mut changed = 0;
        for d in log["decisions"].as_array().unwrap() {
            let trace = &d["decision"];
            let rows = trace["adaptive"]["rows"].as_array().unwrap();
            let chosen = rows.iter().find(|row| row["selected"] == true).unwrap();
            assert_eq!(chosen["input"], d["turn"]["command"]);
            assert_eq!(d["confirmation"]["matched"], true);
            if trace["action_changed"] == true {
                assert_ne!(chosen["input"], rows[0]["input"]);
                changed += 1;
            }
        }
        assert!(changed > 0);
        let probe = game.probe(7, 8, None, None, false).unwrap();
        let fork = game.fork(3, "same", None, None, None, None).unwrap();
        record::verify(&fork).unwrap();
        let expected = &log["decisions"][7]["decision"];
        // Thirds of a second alternate between 333 and 334 public ms.
        let speed = expected["adaptive"]["enemy"]["pps_milli"].as_u64().unwrap();
        assert!((2994..=3004).contains(&speed));
        assert_eq!(&probe["decision"], expected);
        assert_eq!(&fork["decisions"][7]["decision"], expected);
    }
}

#[test]
fn confirmed_counter_veto_survives_phase_refresh_but_force_is_preserved() {
    let (mut p, pos) = profile(Season::S2);
    p.visibility = Visibility::Both;
    p.opponent.enabled = true;
    p.decision.wide_response = true;
    p.decision.confirmations = 1;
    p.decision.ren_gap = 3;
    let e = Opponent {
        combo: Some(5),
        locks: 6,
        ..Default::default()
    };
    for wide in [Mode::Auto, Mode::Force] {
        p.tactics.four_wide = wide;
        p.offline = true;
        let d = choose(&p, &pos, e, &mut SeatState::default(), 1);
        assert_eq!(d.decision_report().unwrap()["model"]["mode"], "counter");
        let c = d.control.unwrap();
        let expected = if wide == Mode::Force {
            Mode::Force
        } else {
            Mode::Off
        };
        assert_eq!(c.tactics.four_wide, expected);
        assert_eq!(c.active(&pos).four_wide, expected);
    }
}

#[test]
fn one_parent_cannot_invent_a_future_and_keeps_training_on_the_executed_action() {
    for season in [Season::S1, Season::S2] {
        let (mut p, pos) = profile(season);
        p.search.max_expansions = 1;
        p.training_trace = true;
        let d = choose(&p, &pos, Opponent::default(), &mut SeatState::default(), 2);
        let row = selected(&d);
        assert_eq!(d.depth, 1);
        assert_eq!(row["depth"], 1);
        assert_eq!(row["future_sent"], 0);
        assert_eq!(row["future_cancelled"], 0);
        let trace = d.training_report(true).unwrap();
        let sample = &trace["candidates"][trace["selected"].as_u64().unwrap() as usize];
        assert_eq!(sample["input"], row["input"]);
        assert_eq!(sample["score"], d.alternatives[d.selected].score);
        assert_eq!(sample["gain"], d.alternatives[d.selected].gain);
    }
}

#[test]
fn first_quad_establishes_a_link_while_only_s2_can_bank_surge() {
    for season in [Season::S1, Season::S2] {
        let (p, mut pos) = profile(season);
        pos.field.board.0 = [31, 15, 15, 15, 15, 0, 15, 15, 15, 15];
        let mut cfg = Search::default();
        let mode = configured::bind(&p, &mut cfg).unwrap();
        for prior in [None, Some(3)] {
            pos.duel.players[0].b2b = prior;
            let mut c = Control::new(&pos, &p, cfg, mode, None);
            c.begin(Some(Read::default()));
            let root = root_node(&pos);
            let children = root.expand(&Q, cfg, &opening::Route::default(), Some(&c), None);
            c.record(&children, &pos, &Q);
            let quad = children
                .into_iter()
                .find(|n| n.first().landing.lock.lines == 4)
                .unwrap()
                .into_node();
            let facts = c.facts(&pos, &quad, cfg, [0; 3]).unwrap();
            assert_eq!(facts.line.ren, 1);
            assert_eq!(facts.line.ren_delta, 0);
            assert_eq!(facts.line.released, 0);
            assert_eq!(
                facts.line.bank,
                match season {
                    Season::S1 => 1,
                    Season::S2 if prior.is_none() => 0,
                    Season::S2 => 4,
                }
            );
        }
    }
}
