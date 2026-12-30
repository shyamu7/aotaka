use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

struct Session(PathBuf);

impl Session {
    fn new(name: &str) -> Self {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("s2-{}-{name}-{nonce}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_aotaka"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn reject(&self, args: &[&str]) {
        let out = self.run(args);
        assert!(!out.status.success() && !out.stderr.is_empty(), "{args:?}");
    }
    fn log(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn record(&self) -> Value {
        let summary = self.ok(&[
            "--pps",
            "2.7,4.25",
            "s2-duel",
            "free:timing@sample",
            "tactical",
            "198426783",
            "319",
            "game",
            "--width",
            "6",
            "--depth",
            "3",
        ]);
        assert_eq!(self.ok(&["s2-replay", "game"]), summary);
        self.log("game")
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn external_engine_requires_explicit_live_selection() {
    let s = Session::new("external");
    s.reject(&["s2-duel", "tbp", "free", "1", "90"]);
    s.reject(&["s2-duel", "free", "free", "1", "90", "--rival", "self"]);
    s.reject(&["s2-duel", "free", "free", "1", "90", "--rival-root", "/"]);
    s.reject(&["s2-duel", "tbp", "tbp", "1", "90", "--rival", "self"]);
    s.reject(&[
        "s2-duel",
        "tbp",
        "free",
        "1",
        "90",
        "--rival",
        "self",
        "--pps",
        "3.7",
        "--budget-us",
        "6000",
    ]);
    // Treat any executable-shaped field inside the record as untrusted data.
    let mut log = s.record();
    log["settings"]["styles"][0] = json!("tbp");
    log["settings"]["rival"] = json!("/this/program/does/not/exist");
    log["summary"]["sides"][0]["style"] = json!("tbp");
    fs::write(s.0.join("unknown-field"), serde_json::to_vec(&log).unwrap()).unwrap();
    s.reject(&["s2-replay", "unknown-field"]);
    log["settings"].as_object_mut().unwrap().remove("rival");
    fs::write(s.0.join("captured"), serde_json::to_vec(&log).unwrap()).unwrap();
    assert_eq!(s.ok(&["s2-replay", "captured"]), log["summary"]);
    s.reject(&["s2-fork", "captured", "0", "same", "new"]);
    s.reject(&["s2-probe", "captured", "0", "8"]);
    let probe = s.ok(&["s2-probe", "captured", "0", "8", "free:allspin"]);
    assert!(probe["input"].is_string());
    assert!(!s.0.join("new").exists());
}

#[cfg(unix)]
#[test]
fn s2_child_gets_visible_state_and_replay_requires_no_process() {
    use std::os::unix::fs::PermissionsExt;
    let s = Session::new("rival");
    let fixture = s.0.join("test-bot");
    fs::write(
        &fixture,
        r#"#!/usr/bin/env python3
import json,sys
from pathlib import Path
assert sys.argv[1:]==['--root',str(Path(__file__).parent)]
def reply(**obj): print(json.dumps(obj),flush=True)
reply(type='info',name='fixture',version='0')
for line in sys.stdin:
    msg=json.loads(line)
    t=msg['type']
    if t=='rules':
        assert msg['ruleset']=='tetra-league-s2'
        assert msg['randomizer']=='seven_bag'
        assert msg['profile']=={'think_ms':4,'pps':3.75}
        reply(type='ready')
    elif t=='start':
        assert len(msg['queue'])==6 and 'opponents' not in msg
        assert msg['randomizer']['type']=='seven_bag'
        assert set(msg['randomizer']['bag_state'])==set('IOTSZJL')-set(msg['queue'])
        assert msg['board']==[] and msg['frame']==16 and msg['incoming']==[]
        p=msg['queue'][0]
    elif t=='suggest':
        reply(type='suggestion',moves=[
            dict(hold=False,spin='none',location=dict(type=p,orientation='north',x=4,y=8)),
            dict(hold=False,spin='none',location=dict(type=p,orientation='north',x=4,y=0))
        ],move_info={'nodes':17,'depth':1,'kill':True})
    elif t=='quit': break
"#,
    )
    .unwrap();
    fs::set_permissions(&fixture, fs::Permissions::from_mode(0o700)).unwrap();
    let args = [
        "s2-duel",
        "tbp",
        "free",
        "42",
        "16",
        "log",
        "--blind",
        "--pps",
        "3.75",
        "--budget-us",
        "4000",
        "--rival",
        fixture.to_str().unwrap(),
        "--rival-root",
        s.0.to_str().unwrap(),
    ];
    let summary = s.ok(&args);
    let log = s.log("log");
    assert_eq!(log["decisions"][0]["external"], true);
    assert_eq!(log["decisions"][0]["expanded"], 17);
    let info = &log["decisions"][0];
    assert_eq!(info["selected_rank"], 1);
    assert_eq!(info["candidate_count"], 2);
    assert_eq!(info["rejected"], json!(["no timed route"]));
    assert!(info["kill"].is_null());
    assert!(!log.to_string().contains(fixture.to_str().unwrap()));
    assert!(!log.to_string().contains(s.0.to_str().unwrap()));
    fs::rename(&fixture, s.0.join("disabled")).unwrap();
    assert_eq!(s.ok(&["s2-replay", "log"]), summary);
}

#[test]
fn average_pacing_replays_forks_and_keeps_other_seat_independent() {
    let s = Session::new("average");
    let summary = s.ok(&[
        "--pps",
        "raw,avg:11.5",
        "--phase-frames",
        "7",
        "s2-duel",
        "free",
        "free:horizon",
        "42",
        "1100",
        "game",
        "--width",
        "3",
        "--depth",
        "2",
    ]);
    assert_eq!(s.ok(&["s2-replay", "game"]), summary);
    let mut log = s.log("game");
    assert_eq!(log["settings"]["average"], json!([false, true]));
    assert_eq!(log["settings"]["pps"], json!([null, 11.5]));
    assert!(summary["sides"][0].get("recoveries").is_none());
    let mut last_lag = 0;
    let (mut max_lag, mut late, mut recovered) = (0, 0, 0);
    for (j, e) in log["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["side"] == 1)
        .enumerate()
    {
        let due = ((j as u64 + 1) * 120).div_ceil(23) + 7;
        let at = e["frame"].as_u64().unwrap();
        assert!(at >= due);
        late += u64::from(at > due);
        recovered += u64::from(at == due && last_lag > 0);
        last_lag = at - due;
        max_lag = max_lag.max(last_lag);
    }
    let p = &summary["sides"][1];
    assert!(recovered > 0);
    assert_eq!(p["recoveries"], recovered);
    assert_eq!(p["late"], late);
    assert_eq!(p["max_lag"], max_lag);
    assert_eq!(s.ok(&["s2-fork", "game", "9", "same", "fork"]), summary);
    assert_eq!(s.ok(&["s2-watch", "fork", "fork.html"]), summary);
    for invalid in [
        json!([true, false]),
        json!([false]),
        json!([false, 1]),
        json!(null),
    ] {
        log["settings"]["average"] = invalid;
        fs::write(s.0.join("bad"), log.to_string()).unwrap();
        s.reject(&["s2-replay", "bad"]);
    }
    log["settings"].as_object_mut().unwrap().remove("average");
    fs::write(s.0.join("bad"), log.to_string()).unwrap();
    s.reject(&["s2-replay", "bad"]);
}

#[test]
fn replay_probe_and_fork_use_the_recorded_kick_clock() {
    let s = Session::new("kick-clock");
    s.ok(&[
        "--pps", "raw", "s2-duel", "free", "free", "6", "6", "start", "--width", "2", "--depth",
        "1",
    ]);
    let mut start = s.log("start");
    assert_eq!(start["format"], "s2-local-v2");
    assert_eq!(
        start["actions"][0]["visible"]
            .as_str()
            .unwrap()
            .chars()
            .next(),
        Some('T')
    );
    // Both engines accept the initial commands. The same forced T route
    // goes to a different column after the first nonzero kick.
    for (version, x) in [("s2-local-v1", 3), ("s2-local-v2", 4)] {
        start["format"] = json!(version);
        fs::write(s.0.join("source"), start.to_string()).unwrap();
        let summary = s.ok(&["s2-fork", "source", "0", "PSCARCH", version]);
        let mut branch = s.log(version);
        assert_eq!(branch["format"], version);
        assert_eq!(s.ok(&["s2-replay", version]), summary);
        let view = format!("{version}.html");
        s.ok(&["s2-watch", version, &view]);
        let data = viewer_data(&fs::read_to_string(s.0.join(view)).unwrap());
        assert_eq!(data["format"], version);
        let routes = &s.ok(&["s2-probe", version, "0", "2", "--routes"])["routes"];
        assert_eq!(routes["format"], version);
        assert_eq!(routes["recorded_lock"]["cells"][0], json!([x, 0]));
        branch["format"] = json!(if x == 3 { "s2-local-v2" } else { "s2-local-v1" });
        fs::write(s.0.join("wrong"), branch.to_string()).unwrap();
        s.reject(&["s2-replay", "wrong"]);
    }
}

#[test]
fn actions_in_flight_are_part_of_the_evidence() {
    let s = Session::new("integrity");
    let log = s.record();
    let actions = log["actions"].as_array().unwrap();
    assert_eq!(actions.len(), log["events"].as_array().unwrap().len() + 2);
    for (pointer, value) in [
        ("/format", json!("s2-local-v3")),
        ("/first_bag", json!("")),
        ("/settings/future", json!([320, 91])),
        ("/actions/0/board/7", json!(1)),
        ("/actions/1/input", json!("PH")),
        ("/actions/2/visible", json!("IIIIII")),
        ("/events/1/frame", json!(1)),
        ("/events/1/board/3", json!(999)),
        ("/events/1/risen", json!([[1, 0, 1]])),
        ("/summary/sides/0/locks", json!(0)),
    ] {
        let mut bad = log.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        fs::write(s.0.join("bad"), bad.to_string()).unwrap();
        s.reject(&["s2-replay", "bad"]);
    }
    for key in ["actions", "events"] {
        let mut bad = log.clone();
        let item = bad[key].as_array_mut().unwrap().pop().unwrap();
        fs::write(s.0.join("bad"), bad.to_string()).unwrap();
        s.reject(&["s2-replay", "bad"]);
        bad[key]
            .as_array_mut()
            .unwrap()
            .extend([item.clone(), item]);
        fs::write(s.0.join("bad"), bad.to_string()).unwrap();
        s.reject(&["s2-replay", "bad"]);
    }
    s.reject(&["s2-watch", "bad", "bad.html"]);
    assert!(!s.0.join("bad.html").exists());
}

#[test]
fn parallel_games_choose_the_same_inputs_and_ordered_alternatives() {
    let s = Session::new("parallel");
    let play = |n| {
        s.ok(&[
            "--threads",
            n,
            "--pps",
            "1.775,5.03",
            "s2-duel",
            "free:timing@sample",
            "triple",
            "101",
            "600",
            n,
            "--width",
            "8",
            "--depth",
            "3",
        ]);
        let mut log = s.log(n);
        assert_eq!(s.ok(&["s2-replay", n]), log["summary"]);
        for row in log["decisions"].as_array_mut().unwrap() {
            row.as_object_mut().unwrap().remove("us");
        }
        log["settings"].as_object_mut().unwrap().remove("workers");
        log
    };
    let serial = play("1");
    assert_eq!(serial, play("3"));
    assert_eq!(serial, play("8"));
}

#[test]
fn route_observer_does_not_change_play_or_predict_real_cancellation() {
    let s = Session::new("routes");
    let log = s.record();
    let mut plain = s.ok(&["s2-probe", "game", "1", "8", "free", "--depth", "3"]);
    let mut details = s.ok(&[
        "s2-probe", "game", "1", "8", "free", "--routes", "--depth", "3",
    ]);
    assert!(plain.get("routes").is_none());
    let routes = details.as_object_mut().unwrap().remove("routes").unwrap();
    for p in [&mut plain, &mut details] {
        p.as_object_mut().unwrap().remove("us");
    }
    assert_eq!(plain, details);
    assert_eq!(routes["attempts"], 1);
    assert_eq!(routes["chosen"][0]["input"], plain["input"]);
    assert_eq!(routes["chosen"].as_array().unwrap().len(), 3);
    let layers = routes["layers"].as_array().unwrap();
    assert_eq!(layers.len(), 3);
    for layer in &layers[1..] {
        for stage in ["generated", "kept"] {
            let branches = layer[stage]["by_first"].as_object().unwrap();
            let count: u64 = branches
                .values()
                .map(|s| s["count"].as_u64().unwrap())
                .sum();
            assert_eq!(layer[stage]["total"], count);
            assert!(branches[plain["input"].as_str().unwrap()]["best_score"].is_i64());
        }
    }
    for (list, stage) in [("root", "generated"), ("kept_root", "kept")] {
        let candidates = routes[list].as_array().unwrap();
        assert_eq!(layers[0][stage]["total"], candidates.len());
        assert!(candidates.iter().any(|t| t["input"] == plain["input"]));
    }
    assert_eq!(
        routes["recorded_lock"],
        *log["events"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["side"] == log["actions"][1]["side"])
            .unwrap()
    );
    let last = (log["actions"].as_array().unwrap().len() - 1).to_string();
    let cut = s.ok(&["s2-probe", "game", &last, "8", "--routes"]);
    assert!(cut["routes"]["recorded_lock"].is_null());
}

#[test]
fn same_move_and_resampled_branches_preserve_both_observations() {
    let s = Session::new("exchange");
    let log = s.record();
    let probe = s.ok(&["s2-probe", "game", "1", "18"]);
    assert!(probe["depth"].as_u64().unwrap() >= 1);
    let other = s.ok(&["s2-probe", "game", "1", "8", "free:horizon"]);
    assert_eq!(other["planned_width"], 8);
    let short = s.ok(&["s2-probe", "game", "1", "8", "free", "--depth", "2"]);
    assert_eq!(short["depth"], 2);
    assert_eq!(other["planned_depth"], 3);
    for invalid in ["0", "7", "0.5"] {
        s.reject(&["s2-probe", "game", "1", "8", "--depth", invalid]);
    }
    s.reject(&["s2-probe", "game", "1", "8", "missing"]);
    assert_eq!(
        s.ok(&["s2-fork", "game", "1", "same", "control"]),
        log["summary"]
    );
    let control = s.log("control");
    for k in ["actions", "events", "summary"] {
        assert_eq!(control[k], log[k]);
    }
    s.ok(&["s2-fork", "game", "1", "same", "sample", "--future", "23"]);
    let sample = s.log("sample");
    assert_eq!(s.ok(&["s2-replay", "sample"]), sample["summary"]);
    for i in [0, 1] {
        assert_eq!(log["actions"][i], sample["actions"][i]);
    }
    assert!(
        sample["actions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(log["actions"].as_array().unwrap())
            .any(|(a, b)| a["visible"] != b["visible"])
    );
    let replacement = if log["actions"][1]["input"] == "P..............H" {
        "PL.............H"
    } else {
        "P..............H"
    };
    s.ok(&[
        "s2-fork",
        "game",
        "1",
        replacement,
        "branch",
        "--window",
        "30",
    ]);
    let branch = s.log("branch");
    assert_eq!(branch["actions"][0], log["actions"][0]);
    assert_eq!(branch["actions"][1]["input"], replacement);
    assert_eq!(branch["summary"]["frames"], 30);
    assert_eq!(s.ok(&["s2-replay", "branch"]), branch["summary"]);
    s.ok(&["s2-fork", "game", "1", "same", "ref", "--window", "30"]);
    let reference = s.log("ref");
    assert_eq!(
        s.ok(&["s2-watch", "ref", "branch", "compare.html"]),
        json!([reference["summary"], branch["summary"]])
    );
    let pair = viewer_data(&fs::read_to_string(s.0.join("compare.html")).unwrap());
    assert_eq!(pair["format"], "s2-local-v2");
    let mut v1 = branch.clone();
    v1["format"] = json!("s2-local-v1");
    fs::write(s.0.join("legacy"), v1.to_string()).unwrap();
    s.ok(&["s2-replay", "legacy"]);
    s.reject(&["s2-watch", "ref", "legacy", "mixed.html"]);
    assert_eq!(pair["events"], reference["events"]);
    assert_eq!(pair["alternate"]["events"], branch["events"]);
    s.reject(&["s2-watch", "control", "branch", "different-limits"]);
    s.reject(&["s2-watch", "branch", "ref", "reversed"]);
    s.reject(&["s2-watch", "game", "branch", "not-forked"]);
    let mut unchanged = reference.clone();
    unchanged["branch"]["input"] = reference["actions"][1]["input"].clone();
    fs::write(s.0.join("same-input"), unchanged.to_string()).unwrap();
    s.reject(&["s2-watch", "ref", "same-input", "unchanged"]);
    // Force a different simultaneous choice by the other seat. Both logs
    // still pass replay, but they no longer isolate a single intervention.
    let first = if branch["actions"][0]["input"] == "P......................H" {
        "PL.....................H"
    } else {
        "P......................H"
    };
    s.ok(&["s2-fork", "branch", "0", first, "two-edits"]);
    let mut both = s.log("two-edits");
    both["branch"] = branch["branch"].clone();
    fs::write(s.0.join("both"), both.to_string()).unwrap();
    assert_eq!(s.ok(&["s2-replay", "both"]), both["summary"]);
    s.reject(&["s2-watch", "ref", "both", "mismatch.html"]);
    assert!(!s.0.join("mismatch.html").exists());
    for (name, same) in [("sample", true), ("branch", false)] {
        let output = format!("{name}.html");
        s.ok(&["s2-watch", name, &output]);
        let data = viewer_data(&fs::read_to_string(s.0.join(output)).unwrap());
        assert_eq!(
            data["branch"],
            json!({"side":1,"ply":1,"frame":0,"same":same})
        );
    }
    for (source, pointer, value) in [
        (&branch, "/branch/frame", json!(7)),
        (&branch, "/branch/index", json!(9999)),
        (&branch, "/branch/input", json!("PH")),
        (&sample, "/branch", Value::Null),
    ] {
        let mut bad = source.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        fs::write(s.0.join("bad-branch"), bad.to_string()).unwrap();
        s.reject(&["s2-replay", "bad-branch"]);
    }
    s.reject(&["s2-fork", "game", "1", "PH", "bad"]);
    s.reject(&["s2-fork", "sample", "2", "same", "bad"]);
    s.reject(&["s2-fork", "game", "1", "same", "game"]);
    assert_eq!(s.log("game"), log);
}

fn viewer_data(html: &str) -> Value {
    serde_json::from_str(
        html.split_once("id=\"data\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0,
    )
    .unwrap()
}

#[test]
fn capped_waits_do_not_appear_as_exact_target_frames() {
    let s = Session::new("slow");
    let summary = s.ok(&[
        "--pps",
        "5e-324,avg:2e-8",
        "--phase-frames",
        "7",
        "s2-duel",
        "free",
        "free",
        "101",
        "2340",
        "slow",
        "--width",
        "1",
        "--depth",
        "1",
    ]);
    assert_eq!(s.ok(&["s2-watch", "slow", "slow.html"]), summary);
    let view = viewer_data(&fs::read_to_string(s.0.join("slow.html")).unwrap());
    for i in 0..2 {
        assert!(summary["sides"][i]["forced"].as_u64().unwrap() >= 2);
        assert_eq!(summary["sides"][i]["early"], summary["sides"][i]["locks"]);
    }
    for action in view["moves"].as_array().unwrap() {
        assert_eq!(action["beyond_limit"], true);
        assert!(action["target"].is_null());
    }
}

#[test]
fn untrusted_annotations_never_enter_the_view_as_markup() {
    let s = Session::new("watch");
    let mut log = s.record();
    log["decisions"][0] = json!({"us":"</script><script>bad_marker</script>"});
    log["decisions"][3]["reply_frames"] = json!(["bad_marker", 44]);
    fs::write(s.0.join("notes"), log.to_string()).unwrap();
    assert_eq!(s.ok(&["s2-watch", "notes", "watch.html"]), log["summary"]);
    let html = fs::read_to_string(s.0.join("watch.html")).unwrap();
    assert!(!html.contains("bad_marker") && !html.contains("__REPLAY__"));
    let data = viewer_data(&html);
    assert!(data["branch"].is_null());
    assert_eq!(data["events"], log["events"]);
    assert!(data["moves"][3]["prediction"].is_null());
    assert!(
        data["moves"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["prediction"]["at"].is_u64())
    );
    for (a, m) in log["actions"]
        .as_array()
        .unwrap()
        .iter()
        .zip(data["moves"].as_array().unwrap())
    {
        let code = a["input"].as_str().unwrap();
        if let Some(rot) = m["rotation"].as_array() {
            let key = rot[0].as_str().unwrap();
            assert!(matches!(key, "A" | "C" | "F") && code[1..].contains(key));
            assert_eq!(rot[1].as_array().unwrap().len(), 2);
        }
        assert_eq!(
            m["frames"].as_array().unwrap().len(),
            code.len() - usize::from(code.starts_with('P'))
        );
    }
    s.reject(&["s2-watch", "game", "watch.html"]);
}

#[test]
fn forecasts_cannot_distinguish_two_private_rates_with_the_same_history() {
    let s = Session::new("cadence");
    let mut decisions = vec![];
    let mut locks = vec![];
    for rates in ["3.7,3.7", "3.7,3.71"] {
        s.ok(&[
            "--pps",
            rates,
            "s2-duel",
            "free:cadence",
            "free",
            "101",
            "99",
            rates,
            "--width",
            "4",
            "--depth",
            "2",
        ]);
        let log = s.log(rates);
        assert_eq!(s.ok(&["s2-replay", rates]), log["summary"]);
        let index = log["actions"]
            .as_array()
            .unwrap()
            .iter()
            .position(|a| a["side"] == 0 && a["start"] == 65)
            .unwrap();
        let mut d = log["decisions"][index].clone();
        assert_eq!(d["cadence_fitted"], true);
        d.as_object_mut().unwrap().remove("us");
        decisions.push((log["actions"][index].clone(), d));
        locks.push(
            log["events"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|e| e["side"] == 1)
                .map(|e| e["frame"].as_u64().unwrap())
                .take(5)
                .collect::<Vec<_>>(),
        );
    }
    assert_eq!(locks[0], [17, 33, 49, 65, 82]);
    assert_eq!(locks[1], [17, 33, 49, 65, 81]);
    assert_eq!(decisions[0], decisions[1]);
}

#[test]
fn phase_is_a_one_off_real_wait_for_the_second_seat() {
    let s = Session::new("phase");
    let summary = s.ok(&[
        "--blind",
        "--phase-frames",
        "7",
        "--pps",
        "3.7",
        "s2-duel",
        "free",
        "free",
        "11",
        "160",
        "staggered",
        "--width",
        "4",
        "--depth",
        "2",
    ]);
    let log = s.log("staggered");
    assert_eq!(summary, s.ok(&["s2-replay", "staggered"]));
    assert_eq!(log["settings"]["phase_frames"], 7);
    for seat in [0, 1] {
        let turns = log["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["side"] == seat);
        let mut previous = 0;
        for (i, e) in turns.enumerate() {
            let frame = ((i + 1) * 600).div_ceil(37) + seat * 7;
            assert_eq!(e["frame"], frame);
            let code = e["input"].as_str().unwrap();
            assert_eq!(
                code.len() - usize::from(code.starts_with('P')),
                frame - previous
            );
            previous = frame;
        }
        assert_eq!(summary["sides"][seat]["late"], 0);
        assert_eq!(summary["sides"][seat]["early"], 0);
    }
    s.reject(&["s2-duel", "free", "free", "1", "30", "--phase-frames", "7"]);
    s.reject(&[
        "s2-duel",
        "free",
        "free",
        "1",
        "30",
        "--pps",
        "3,raw",
        "--phase-frames",
        "7",
    ]);
}

#[test]
fn a_first_target_delay_does_not_adjust_an_already_slow_path() {
    let s = Session::new("phase-late");
    let summary = s.ok(&[
        "--pps",
        "60",
        "--phase-frames",
        "1",
        "s2-duel",
        "free",
        "free",
        "4",
        "2",
        "fast",
        "--width",
        "1",
        "--depth",
        "1",
    ]);
    let log = s.log("fast");
    assert_eq!(log["events"][0]["frame"], 2);
    assert_eq!(log["events"][1]["frame"], 2);
    assert_eq!(summary["sides"][0]["late"], 1);
    assert_eq!(summary["sides"][1]["late"], 0);
    assert_eq!(s.ok(&["s2-replay", "fast"]), summary);
}

#[test]
fn rates_roundtrip_without_a_preset_or_silent_fallback() {
    let s = Session::new("rates");
    for (n, rate) in [
        "6.9481580189139684",
        "0.7",
        "1e-7",
        "5e-324",
        "1.7976931348623157e308",
        "raw",
        "0.5,raw",
        "3.7,60.5",
    ]
    .into_iter()
    .enumerate()
    {
        let file = n.to_string();
        let summary = s.ok(&[
            "s2-duel",
            "free",
            "free:shelter",
            "72",
            "99",
            &file,
            "--pps",
            rate,
            "--width",
            "1",
            "--depth",
            "1",
            "--blind",
        ]);
        assert_eq!(summary, s.ok(&["s2-replay", &file]));
        let log = s.log(&file);
        assert!(log["actions"][0]["opponent"].is_null());
        let target = rate.split(',').next().unwrap().parse::<f64>().ok();
        assert_eq!(summary["sides"][0]["target_pps"].as_f64(), target);
    }
    for rate in ["0", "NaN", "inf", "-0.1", "1,0", "1,", "raw,raw,raw"] {
        s.reject(&["--pps", rate, "s2-duel", "free", "free", "1", "30"]);
    }
    s.reject(&[
        "--pps", "3", "s2-duel", "free", "free", "1", "30", "--pps", "2",
    ]);
    s.reject(&["s2-duel", "free", "free", "1", "30", "--threads", "0"]);
    s.reject(&["s2-duel", "free", "free", "1", "30", "--depth", "7"]);
    s.reject(&["s2-duel", "free", "free", "1", "30", "--width", "0"]);
}

#[test]
fn plain_s1_records_bind_clock_and_season() {
    let s = Session::new("s1-clock");
    let summary = s.ok(&[
        "--pps",
        "3.75",
        "s1-duel",
        "immediate",
        "free",
        "42",
        "240",
        "record.json",
        "--depth",
        "1",
        "--blind",
    ]);
    let mut log = s.log("record.json");
    assert_eq!(log["format"], "s1-local-v1");
    assert_eq!(log["settings"]["rules"], "tetrio-s1");
    assert_eq!(s.ok(&["s1-replay", "record.json"]), summary);
    s.reject(&["s2-replay", "record.json"]);
    s.reject(&["s1-duel", "surge", "immediate", "42", "12"]);
    s.reject(&["s1-probe", "record.json", "0", "3", "tactical:allspin"]);
    let result = s.ok(&[
        "s1-probe",
        "record.json",
        "0",
        "3",
        "immediate",
        "--depth",
        "1",
    ]);
    assert!(result["input"].is_string());
    log["settings"]["rules"] = json!("tetrio-s2");
    fs::write(s.0.join("swapped.json"), log.to_string()).unwrap();
    s.reject(&["s2-replay", "swapped.json"]);
}

#[cfg(unix)]
#[test]
fn both_seasons_replay_a_checked_external_input_without_the_process() {
    use std::os::unix::fs::PermissionsExt;
    let s = Session::new("external-s1-s2");
    let rival = s.0.join("rival");
    fs::write(
        &rival,
        include_bytes!("../crates/protocol-tbp/tests/fixtures/rival.py"),
    )
    .unwrap();
    fs::set_permissions(&rival, fs::Permissions::from_mode(0o700)).unwrap();
    for season in ["s1", "s2"] {
        let file = format!("{season}.json");
        s.ok(&[
            "--pps",
            "3.75",
            &format!("{season}-duel"),
            "tbp",
            "immediate",
            "42",
            "16",
            &file,
            "--budget-us",
            "4000",
            "--blind",
            "--rival",
            rival.to_str().unwrap(),
        ]);
        let log = s.log(&file);
        let decision = &log["decisions"][0];
        assert_eq!(decision["selected_rank"], 1);
        assert_eq!(decision["candidate_audit"]["accepted"], json!([1]));
        assert!(!log.to_string().contains("never-log-external-payload"));
    }
    fs::remove_file(rival).unwrap();
    for season in ["s1", "s2"] {
        let file = format!("{season}.json");
        assert_eq!(
            s.ok(&[&format!("{season}-replay"), &file]),
            s.log(&file)["summary"]
        );
    }
}

#[cfg(unix)]
#[test]
fn configured_probe_replaces_only_external_seats_with_local_strategies() -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let s = Session::new("configured-probe");
    let rival = s.0.join("rival");
    fs::write(
        &rival,
        include_bytes!("../crates/protocol-tbp/tests/fixtures/rival.py"),
    )?;
    fs::set_permissions(&rival, fs::Permissions::from_mode(0o700))?;
    for season in ["s1", "s2"] {
        let template = format!(
            "{}/config/matches/{season}-pool.toml",
            env!("CARGO_MANIFEST_DIR")
        );
        let probe = format!("{season}-probe");
        for (side, seat) in ["left", "right"].into_iter().enumerate() {
            let file = format!("{season}-{seat}.json");
            s.ok(&[
                "play",
                "--match-config",
                &template,
                "--seed",
                "42",
                "--out",
                &file,
                "--pps",
                "3.75",
                "--frames",
                "16",
                "--rival",
                &rival.to_string_lossy(),
                "--rival-seat",
                seat,
            ]);
            let index = side.to_string();
            let other = (1 - side).to_string();
            s.reject(&[&probe, &file, &index, "4"]);
            s.reject(&[&probe, &file, &other, "4", "free"]);
            s.reject(&[&probe, &file, &index, "4", "tbp"]);
            let local = s.ok(&[&probe, &file, &other, "4"]);
            let log = s.log(&file);
            assert_eq!(
                local["turn"]["binding"]["base"],
                log["settings"]["policies"][1 - side]["base"]
            );
            let result = s.ok(&[
                &probe, &file, &index, "4", "free", "--depth", "1", "--routes",
            ]);
            assert!(result["input"].is_string());
            let binding = &result["turn"]["binding"];
            assert_eq!(binding["base"], "free");
            assert_eq!(binding["search"]["width"], 4);
            assert_eq!(binding["search"]["depth"], 1);
            assert_eq!(binding["search"]["budget_us"], 0);
            if season == "s1" {
                s.reject(&[&probe, &file, &index, "4", "surge"]);
            }
            assert_eq!(s.log(&file), log);
        }
    }
    Ok(())
}
