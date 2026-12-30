//! Small, public candidate sets. Replay and path legality live in each adapter.
use aotaka_engine::{
    Board,
    decision::{Candidate, Enemy, Line, Observation, Read, Safety, Settings, Tracker, pick},
};
use serde_json::Value;

fn on() -> Settings {
    Settings {
        adaptive: true,
        ..Default::default()
    }
}
fn row(root: usize) -> Candidate {
    Candidate {
        root,
        ..Default::default()
    }
}
fn evaluate(s: &Settings, read: &Read, cs: &[Candidate]) -> Value {
    let result = pick(s, read, cs).unwrap();
    let t = &result.trace["adaptive"];
    let rows = t["rows"].as_array().unwrap();
    assert!(rows.len() <= 4);
    assert_eq!(rows[0]["rank"], 0);
    assert_eq!(rows.iter().filter(|r| r["selected"] == true).count(), 1);
    for r in rows {
        let sum = [
            "score", "bonus", "position", "offense", "relief", "tempo", "horizon", "reserve",
            "scouting",
        ]
        .iter()
        .map(|&k| r[k].as_i64().unwrap())
        .sum::<i64>();
        assert_eq!(sum, r["total"]);
        assert_eq!(r["selected"], r["rank"] == result.index);
        if r["selected"] == true {
            assert!(r["veto"].is_null());
        }
    }
    t.clone()
}

#[test]
fn public_cadence_and_repeated_frames_do_not_invent_samples() {
    let mut tracker = Tracker::default();
    let s = on();
    let mut e = Enemy {
        locks: Some(1),
        at_ms: Some(500),
        ..Default::default()
    };
    let mut observe = |enemy| {
        let read = tracker.observe(
            &s,
            &Observation {
                enemy,
                ..Default::default()
            },
        );
        evaluate(&s, &read, &[row(0)])["enemy"].clone()
    };
    let p = observe(Some(e));
    assert_eq!(p["samples"], 1);
    assert!(p["pps_milli"].is_null());
    e.pending = 18;
    let same = observe(Some(e));
    assert_eq!(same["samples"], 1);
    assert!(same["exposure"].as_i64() > p["exposure"].as_i64());
    e.pending = 0;
    e.locks = Some(2);
    e.at_ms = Some(750);
    let second = observe(Some(e));
    assert_eq!(second["pps_milli"], 4000);
    assert_eq!(second["style"], "fast");
    e.locks = Some(5);
    e.at_ms = Some(1750);
    let third = observe(Some(e));
    assert_eq!(third["samples"], 3);
    assert_eq!(third["pps_milli"], 3750);
    assert_eq!(third["confidence"], 300);
    e.locks = Some(1);
    assert_eq!(observe(Some(e))["samples"], 1);
    assert!(observe(None).is_null());
    e.locks = None;
    assert!(observe(Some(e))["pps_milli"].is_null());
}

#[test]
fn exposure_creates_a_finish_window_but_an_immediate_threat_overrides_it() {
    let s = on();
    let mut o = Observation::default();
    let mut a = row(0);
    a.score = 30;
    let mut b = Candidate {
        sent: 4,
        raw: 4,
        ..row(1)
    };
    let mut tracker = Tracker::default();
    let plain = tracker.observe(&s, &o);
    assert_eq!(pick(&s, &plain, &[a, b]).unwrap().index, 0);
    o.enemy = Some(Enemy {
        board: Board([(1 << 18) - 1; 10]),
        ..Default::default()
    });
    let exposed = tracker.observe(&s, &o);
    let t = evaluate(&s, &exposed, &[a, b]);
    assert_eq!(t["mode"], "finish");
    assert_eq!(t["rows"][1]["selected"], true);
    let hidden = Settings { scouting: 0, ..s };
    let read = tracker.observe(&hidden, &o);
    assert!(evaluate(&hidden, &read, &[a, b])["enemy"].is_null());
    assert_eq!(pick(&hidden, &read, &[a, b]).unwrap().index, 0);
    a.line.due = 15;
    b.line.due = 15;
    a.cancelled = 4;
    a.raw = 4;
    b.line.future_sent = 24;
    b.line.depth = 3;
    let t = evaluate(&s, &exposed, &[a, b]);
    assert_eq!(t["mode"], "survival");
    assert_eq!(t["rows"][0]["selected"], true);
    assert_eq!(t["rows"][1]["horizon"], 0);
}

#[test]
fn defense_and_well_response_are_visible_and_weak_observations_do_not_force_defense() {
    let s = on();
    let mut tracker = Tracker::default();
    let mut e = Enemy {
        charge: Some(6),
        b2b: true,
        ren: 3,
        ..Default::default()
    };
    for i in 0..5 {
        e.locks = Some(i);
        let read = tracker.observe(
            &s,
            &Observation {
                enemy: Some(e),
                ..Default::default()
            },
        );
        let t = evaluate(&s, &read, &[row(0)]);
        if i == 0 {
            assert_eq!(t["mode"], "build");
        }
        if i == 4 {
            assert_eq!(t["mode"], "defend");
        }
    }
    e.board = Board([15, 15, 15, 1, 1, 1, 0, 15, 15, 15]);
    e.locks = Some(5);
    let read = tracker.observe(
        &s,
        &Observation {
            enemy: Some(e),
            ..Default::default()
        },
    );
    assert_eq!(evaluate(&s, &read, &[row(0)])["mode"], "rush");
}

#[test]
fn harder_safety_constraints_cannot_be_bought_by_a_book_or_higher_score() {
    let s = Settings {
        safety: Safety::Center,
        solvency: true,
        topout: true,
        book_first: true,
        ..on()
    };
    let r = Read::default();
    let a = Candidate {
        forced: true,
        opening: true,
        score: 10000,
        topout: true,
        solvency: Some(-3),
        ..row(0)
    };
    let b = Candidate {
        topout: false,
        root: 1,
        ..a
    };
    let c = Candidate {
        solvency: Some(1),
        root: 2,
        pending: 21,
        ..b
    };
    let d = Candidate {
        solvency: Some(1),
        ..row(3)
    };
    let p = pick(&s, &r, &[a, b, c, d]).unwrap();
    assert_eq!(p.index, 3);
    assert_eq!(p.trace["eligible"], 1);
    let t = evaluate(&s, &r, &[a, b, c, d]);
    assert_eq!(t["reason"], "topout");
    assert_eq!(t["rows"][1]["root"], 3);
    let forced = Candidate { forced: true, ..d };
    let other = Candidate {
        opening: true,
        score: 2000,
        sent: 10,
        ..row(1)
    };
    assert_eq!(
        evaluate(&on(), &r, &[forced, other])["rows"][1]["veto"],
        "forced"
    );
    let risk = Candidate {
        tail_risk: 1,
        ..other
    };
    assert_eq!(evaluate(&on(), &r, &[d, risk])["rows"][1]["veto"], "risk");
    assert_eq!(
        evaluate(
            &on(),
            &r,
            &[
                row(0),
                Candidate {
                    score: 99,
                    ..row(1)
                }
            ]
        )["rows"][1]["veto"],
        "priority"
    );
}

#[test]
fn immediate_attack_chain_credit_and_terminal_shape_remain_separate() {
    let r = Read::default();
    let s = on();
    let line = Line {
        depth: 3,
        future_sent: 6,
        bank: 6,
        slots: 2,
        ren: 4,
        ren_delta: 2,
        chain_delta: 5,
        ..Default::default()
    };
    let a = Candidate {
        sent: 5,
        raw: 8,
        cancelled: 3,
        line,
        ..row(0)
    };
    let mut b = Candidate { root: 1, ..a };
    b.line.exclusive = true;
    b.pc = true;
    b.line.ren_delta = 0;
    b.line.chain_delta = 0;
    let t = evaluate(&s, &r, &[a, b]);
    let rows = &t["rows"];
    for k in ["offense", "relief", "horizon"] {
        assert_eq!(rows[0][k], rows[1][k]);
    }
    assert_eq!(rows[0]["offense"], 25);
    assert_eq!(rows[0]["horizon"], 18);
    assert_eq!(rows[1]["reserve"], 0);
    assert!(rows[0]["reserve"].as_i64().unwrap() > 0);
    let mut hole = a;
    hole.board.0[2] = 8;
    let mut bad_tail = a;
    bad_tail.line.tail = Some(hole.board);
    assert_eq!(pick(&s, &r, &[hole, bad_tail, a]).unwrap().index, 2);
    let mut all = vec![a; 8];
    all[7].sent = 20;
    let t = evaluate(&s, &r, &all);
    assert_eq!(t["rows"][1]["rank"], 7);
    assert_eq!(pick(&s, &r, &all).unwrap().trace["action_changed"], false);
}
