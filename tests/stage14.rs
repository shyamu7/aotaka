use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(messages: &[Value]) -> Vec<Value> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_aotaka"))
        .arg("execute")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for m in messages {
        writeln!(input, "{m}").unwrap();
    }
    drop(input);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    let replies: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(replies.len(), messages.len());
    replies
}

#[test]
fn one_key_per_ack_with_recovery_and_late_replies() {
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        let board = [0u64; 10];
        let target = json!({"cells":[[3,0],[4,0],[5,0],[4,1]],"spin":"none"});
        let start = json!({"type":"begin","rules":rules,"piece":"T","board":board,"target":target});
        let observed = json!({"type":"replan","revision":1,"rules":rules,"piece":"T",
            "board":[0,1,1,1,1,1,1,1,1,1],"prefix":"L"});
        let r = run(&[
            start.clone(),
            observed.clone(),
            json!({"type":"ack","revision":1,"key":"H"}),
            json!({"type":"ack","revision":2,"key":"L"}),
            json!({"type":"ack","revision":2,"key":"R"}),
            json!({"type":"ack","revision":3,"key":"H"}),
            start,
            json!({"type":"replan","revision":5,"rules":rules,"piece":"T","prefix":"H","board":board}),
            json!({"type":"ack","revision":6,"key":"H"}),
            json!({"rules":rules,"piece":"T","board":board,"prefix":"LLL","max_nodes":1,"target":target}),
        ]);
        assert_eq!(r[0]["key"], "H");
        assert_eq!(r[1]["key"], "R", "{r:?}");
        assert_eq!(r[1]["reason"], "rise");
        for i in [2, 3, 7, 8] {
            assert!(r[i]["error"].is_string(), "{r:?}");
        }
        assert_eq!(r[4]["key"], "H");
        assert_eq!(r[5]["status"], "await_lock");
        assert_eq!(r[8]["error"], "no active route");
        assert_eq!(r[9]["verified"], true);
        assert_eq!(r[9]["path"], "H");
        assert_eq!(r[9]["matched"], false);
    }
}

#[test]
fn hold_requires_visible_draw_and_ack() {
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        let board = [0u64; 10];
        let r = run(&[
            json!({"rules":rules,"piece":"T","board":board,"swap":true}),
            json!({"rules":rules,"queue":["T","I"],"board":board,"swap":true,"allow_hold":false}),
            json!({"rules":rules,"queue":["T"],"next_piece":"Z","board":board}),
            json!({"type":"begin","rules":rules,"queue":["T","I"],"board":board,"swap":true}),
            json!({"type":"ack","revision":1,"key":"hold","piece":"T","hold":"I"}),
            json!({"type":"ack","revision":1,"key":"hold","piece":"I","hold":"T"}),
            json!({"type":"cancel","revision":2}),
            json!({"type":"ack","revision":3,"key":"H"}),
        ]);
        for i in [0, 1, 2, 4, 7] {
            assert!(r[i]["error"].is_string(), "{r:?}");
        }
        assert_eq!(r[3]["key"], "hold");
        assert_eq!(r[3]["piece"], "I");
        assert_eq!(r[5]["key"], "H");
        assert_eq!(r[6]["status"], "cancelled");
    }
}

#[test]
fn seasons_preserve_different_same_frame_settlements() {
    use aotaka::games::tetrio::{Duel, Lock, Season};
    let quad = Some(Lock {
        lines: 4,
        ..Default::default()
    });
    for season in [Season::S1, Season::S2] {
        let mut d = Duel::for_season(season);
        let a = d.step(1, [quad, quad]).unwrap().map(Option::unwrap);
        let cross = if season == Season::S1 { 0 } else { 4 };
        for out in &a {
            assert_eq!(out.raw, [4]);
            assert_eq!(out.crossed, cross);
            assert_eq!(out.cancelled, 0);
        }
        assert!(d.step(1, [quad, None]).is_err());
        assert_eq!(d.pending(), [4 - cross; 2]);
        let b = d.step(2, [Some(Lock::default()), None]).unwrap();
        assert_eq!(
            b[0].as_ref()
                .unwrap()
                .risen
                .iter()
                .map(|p| p.lines)
                .sum::<u64>(),
            4 - cross
        );
        assert_eq!(d.pending(), [0, 4 - cross]);
    }
}

#[test]
fn season_speeds_diverge_after_the_ramp_and_invalid_fields_fail_closed() {
    let mut v = json!({"piece":"T","board":[0,0,0,0,0,0,0,0,0,0],"prefix":"L","start_frame":20000,"max_nodes":1});
    v["rules"] = json!("tetrio-s1");
    let mut s2 = v.clone();
    s2["rules"] = json!("tetrio-s2");
    let mut bad = v.clone();
    bad["rules"] = json!("jstris");
    bad["board"] = json!([1, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    let r = run(&[v, s2, bad]);
    assert_eq!(r[0]["pose"]["fall"], 5_880_000);
    assert_eq!(r[0]["pose"]["y"], 21);
    assert_eq!(r[1]["pose"]["y"], 20);
    assert!(r[2]["error"].is_string());
}
