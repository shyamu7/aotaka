#![cfg(not(target_arch = "wasm32"))]

use serde_json::{Value, json};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn command(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_tetrisbot"));
    cmd.arg("tgm").args(args);
    cmd
}

fn json_command(args: &[&str], input: Value) -> Value {
    let mut child = command(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if !input.is_null() {
        writeln!(child.stdin.take().unwrap(), "{input}").unwrap();
    }
    let r = child.wait_with_output().unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    serde_json::from_slice(&r.stdout).unwrap()
}

#[test]
fn suggest_and_judge_share_a_sparse_observation() {
    let mut data = json!({"position":{"level":99,"board":[15,15,15,15,15,0,15,15,15,15]},
                        "visible":[{"piece":"O"},{"piece":"I"}]});
    let plan = json_command(&["suggest", "shirase", "--style", "ars"], data.clone());
    assert_eq!(plan["event"]["lines"], 4);
    data["action"] = plan["action"].clone();
    let out = json_command(&["judge", "shirase", "--style", "ars"], data);
    assert_eq!(out["event"], plan["event"]);
    assert_eq!(out["position"]["level"], 106);
}

#[test]
fn a_precomputed_route_requires_a_confirmed_spawn() {
    let data: Value = serde_json::from_str(include_str!("../examples/tgm-spawn.json")).unwrap();
    let plan = json_command(
        &["suggest", "shirase"],
        json!({"position":data["position"], "visible":data["visible"]}),
    );
    assert_eq!(plan["action"], data["action"]);
    let check = |input| json_command(&["confirm", "shirase"], input);
    let matched = check(data.clone());
    assert_eq!(matched["status"], "Match");
    assert_eq!(matched["inputs"], plan["action"]["path"]["inputs"]);
    for (path, value, status) in [
        ("/observed_spawn", Value::Null, "Unknown"),
        ("/observed_spawn/frame", json!(1), "Mismatch"),
        ("/observed_spawn/block/piece", json!("O"), "Mismatch"),
        ("/observed_spawn/block/turn", json!(2), "Mismatch"),
        ("/observed_spawn/cells/0/0", json!(7), "Mismatch"),
    ] {
        let mut changed = data.clone();
        *changed.pointer_mut(path).unwrap() = value;
        let rejected = check(changed);
        assert_eq!(rejected["status"], status);
        assert_eq!(rejected["expected"], matched["expected"]);
        assert_eq!(rejected["inputs"], Value::Null);
    }
    let mut unknown = data;
    unknown["observed_spawn"]["block"]
        .as_object_mut()
        .unwrap()
        .remove("turn");
    assert_eq!(check(unknown)["status"], "Unknown");
}

#[test]
fn confirm_uses_the_replacement_after_an_active_hold_and_rejects_late_paths() {
    let row: Value = include_str!("../examples/tgm-calibration.jsonl")
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .find(|v| v["id"] == "synthetic-ae-cyclone")
        .unwrap();
    let mut observation =
        json!({"position":row["position"],"visible":row["visible"],"action":row["action"]});
    let frames = json_command(&["judge", "ae-master", "--frames"], observation.clone());
    for i in 0..=1 {
        observation["observed_spawn"] = frames["frames"][i].clone();
        let r = json_command(&["confirm", "ae-master"], observation.clone());
        assert_eq!(r["status"], if i == 0 { "Mismatch" } else { "Match" });
    }
    let expired = json_command(
        &["confirm", "shirase"],
        json!({
            "position":{"level":1300,"roll":3237},
            "visible":[{"piece":"O"}],
            "action":{"hold":false,"path":{"entry":{"x":0,"irs":0},"inputs":[
                {"x":0,"turn":0,"drop":"None"},{"x":0,"turn":0,"drop":"Down"}
            ]}},
            "observed_spawn":{"frame":3237,"block":{"piece":"O","turn":0},"cells":[[2,0],[2,2],[4,0],[4,2]]}
        }),
    );
    assert_eq!(expired["status"], "Expired");
    assert_eq!(expired["inputs"], Value::Null);
}

#[test]
fn judge_reports_post_entry_and_active_cells_only_when_requested() {
    let rows: Vec<Value> = include_str!("../examples/tgm-calibration.jsonl")
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    for row in rows.into_iter().filter(|r| !r["action"].is_null()) {
        let input =
            json!({"position":row["position"],"visible":row["visible"],"action":row["action"]});
        let mode = row["mode"].as_str().unwrap();
        let plain = json_command(&["judge", mode], input.clone());
        assert!(plain.get("frames").is_none());
        let mut observed = json_command(&["judge", mode, "--frames"], input);
        let data = observed.as_object_mut().unwrap().remove("frames").unwrap();
        assert_eq!(plain, observed);
        let frames = data.as_array().unwrap();
        assert_eq!(
            frames.len(),
            plain["event"]["lock"]["active"].as_u64().unwrap() as usize + 1
        );
        assert_eq!(
            frames.last().unwrap()["cells"],
            plain["event"]["lock"]["cells"]
        );
        for w in frames.windows(2) {
            assert_eq!(
                w[0]["frame"].as_u64().unwrap() + 1,
                w[1]["frame"].as_u64().unwrap()
            );
        }
        if let Some(end) = row["expected"]["lock_frame"].as_u64() {
            assert_eq!(frames.last().unwrap()["frame"], end);
        }
        if row["id"] == "synthetic-ti-ars-charge" {
            assert_eq!(frames[0]["frame"], 46);
            let x: Vec<_> = frames
                .iter()
                .map(|f| f["cells"][0][0].as_u64().unwrap())
                .collect();
            assert_eq!(x, [4, 5, 6, 7, 7]);
        }
        if row["id"] == "synthetic-ae-cyclone" {
            assert_eq!(frames[0]["block"], json!({"piece":"J","turn":0}));
            assert_eq!(frames[1]["block"]["piece"], "O");
        }
    }
}

#[test]
fn observed_motion_stops_when_the_roll_expires() {
    let data = json!({
        "position":{"level":1300,"roll":3237,"frames":12345},
        "visible":[{"piece":"O"}],
        "action":{"hold":false,"path":{"entry":{"x":0,"irs":0},"inputs":[
            {"x":0,"turn":0,"drop":"None"},{"x":0,"turn":0,"drop":"Down"}
        ]}}
    });
    let result = json_command(&["judge", "shirase", "--frames"], data);
    assert_eq!(result["event"]["expired"], true);
    assert_eq!(result["frames"].as_array().unwrap().len(), 2);
    assert_eq!(result["frames"][1]["frame"], 12345 + 3238);
}

#[test]
fn a_new_trace_can_be_verified_but_not_overwritten() {
    let p = std::env::temp_dir().join(format!(
        "tgm-{}-{}.jsonl",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let p = p.to_str().unwrap();
    let args = [
        "run",
        "ti-master",
        "--seed",
        "57",
        "--limit",
        "4",
        "--trace",
        p,
    ];
    let r = json_command(&args, Value::Null);
    assert_eq!(
        (r["seed"].as_u64(), r["locks"].as_u64()),
        (Some(57), Some(4))
    );
    assert!(!command(&args).output().unwrap().status.success());
    assert_eq!(r, json_command(&["verify", p], Value::Null));
    std::fs::remove_file(p).unwrap();
}

#[test]
fn versus_exchanges_supplies_and_rejects_unknown_or_misplaced_flags() {
    let r = json_command(
        &[
            "versus",
            "--seed",
            "7",
            "--round-frames",
            "20",
            "--width",
            "1",
            "--depth",
            "1",
        ],
        Value::Null,
    );
    assert_eq!(r[0]["rounds"][0]["seeds"][0], r[1]["rounds"][0]["seeds"][1]);
    assert_ne!(r[0]["rounds"][0]["seeds"][0], Value::Null);
    for args in [
        &["run", "ae-master", "--depth", "0"][..],
        &["run", "shirase", "--medals", "0,0,0,0"],
        &["run", "ae-master", "--previews", "7"],
        &["run", "ti-master", "--style", "world!"],
        &["run", "shiranui"],
        &["run", "ae-master", "--width", "2", "--width", "3"],
    ] {
        assert!(
            !command(args).output().unwrap().status.success(),
            "{args:?}"
        );
    }
}

#[test]
fn malformed_observations_are_errors_not_panics() {
    for (mode, position) in [
        (
            "shirase",
            json!({"board":[31,31,31,31,31,31,31,31,31,31],"ae":{"paid":31}}),
        ),
        ("ti-master", json!({"phase":"Big","roll":3238})),
        (
            "ae-master",
            json!({"level":1300,"ae":{"pending":[{"at":30,"cells":[0,0,0,0]}]}}),
        ),
        (
            "ae-master",
            json!({"level":10,"ae":{"ice":[1,0,0,0,0,0,0,0,0,0]},"board":[1,0,0,0,0,0,0,0,0,0]}),
        ),
    ] {
        let mut child = command(&["suggest", mode])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        writeln!(
            child.stdin.take().unwrap(),
            "{}",
            json!({"visible":[{"piece":"O"}],"position":position})
        )
        .unwrap();
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn disabled_hold_allows_the_full_visible_depth_without_swapping() {
    let data = json!({"position":{"level":99,"board":[15,15,15,15,15,0,15,15,15,15]},
                      "visible":[{"piece":"O"},{"piece":"I"}]});
    let plan = json_command(&["suggest", "ae-master", "--no-hold"], data);
    assert_eq!(plan["action"]["hold"], false);
    assert_eq!(plan["depth"], 2);
    let r = json_command(
        &["run", "ae-master", "--no-hold", "--limit", "3"],
        Value::Null,
    );
    assert_eq!(r["position"]["no_hold"], true);
    assert_eq!(r["start"], "Fresh");
    let pair = json_command(
        &[
            "versus",
            "--legacy",
            "--diagonals",
            "--no-hold",
            "--round-frames",
            "2",
        ],
        Value::Null,
    );
    for k in ["legacy", "diagonals", "no_hold"] {
        assert_eq!(pair[0]["rules"][k], true);
    }
    assert!(
        !command(&["run", "shirase", "--no-hold"])
            .output()
            .unwrap()
            .status
            .success()
    );
}

#[test]
fn adaptive_search_respects_the_visible_queue_and_the_explicit_caps() {
    let mut data = json!({"visible":[{"piece":"T"},{"piece":"J"},{"piece":"L"},{"piece":"I"}],
                      "position":{"hold":{"piece":"O"}}});
    let args = &["suggest", "shirase", "--adaptive"];
    let a = json_command(args, data.clone());
    assert_eq!(a["depth"], 3);
    data["position"]["level"] = json!(1300);
    let b = json_command(args, data.clone());
    assert_eq!(b["depth"], 4);
    let c = json_command(
        &["suggest", "shirase", "--adaptive", "--depth", "2"],
        data.clone(),
    );
    assert_eq!(c["depth"], 2);
    let d = json_command(
        &[
            "run",
            "ae-master",
            "--adaptive",
            "--practice",
            "--limit",
            "3",
            "--level",
            "1300",
            "--medals",
            "0,50,0,50",
        ],
        Value::Null,
    );
    assert_eq!(d["depths"][2], 3);
    let e = json_command(
        &[
            "run",
            "ae-master",
            "--adaptive",
            "--practice",
            "--limit",
            "1",
            "--level",
            "1300",
            "--medals",
            "0,50,0,28",
        ],
        Value::Null,
    );
    assert_eq!(e["depths"][2], 1);
    data["visible"]
        .as_array_mut()
        .unwrap()
        .push(json!({"piece":"S"}));
    data["visible"]
        .as_array_mut()
        .unwrap()
        .push(json!({"piece":"Z"}));
    data["position"]["board"] = json!([1, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    data["position"]["ae"] = json!({"pending":[{"at":15,"cells":[0,1,2,3]}]});
    let f = json_command(&["suggest", "ae-master", "--adaptive"], data);
    assert_eq!(f["depth"], 5);
}

#[test]
fn paired_trace_verifies_decisions_and_simultaneous_packet_settlement() {
    let p = std::env::temp_dir().join(format!(
        "tgm-pair-{}-{}.jsonl",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let path = p.to_str().unwrap();
    let args = [
        "versus",
        "--round-frames",
        "260",
        "--nodes",
        "1",
        "--trace",
        path,
    ];
    let r = json_command(&args, Value::Null);
    assert!(!command(&args).output().unwrap().status.success());
    assert_eq!(r, json_command(&["verify", path], Value::Null));
    let data = std::fs::read_to_string(&p).unwrap();
    let mut pipe = command(&["verify", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut writer = pipe.stdin.take().unwrap();
    writer.write_all(&data.as_bytes()[..1]).unwrap();
    writer.flush().unwrap();
    writer.write_all(&data.as_bytes()[1..]).unwrap();
    drop(writer);
    let verified = pipe.wait_with_output().unwrap();
    assert!(verified.status.success());
    assert_eq!(
        r,
        serde_json::from_slice::<Value>(&verified.stdout).unwrap()
    );
    let original: Vec<_> = data.lines().map(String::from).collect();
    assert!(original[0].contains("tgm-versus-v1"));
    for (line, key, value) in [
        (1, "action", Value::Null),
        (2, "at", json!(1234)),
        (3, "boards", json!([[0], [0]])),
    ] {
        let mut bad = original.clone();
        let mut row: Value = serde_json::from_str(&bad[line]).unwrap();
        assert!(!row[key].is_null());
        row[key] = value;
        bad[line] = row.to_string();
        std::fs::write(&p, bad.join("\n") + "\n").unwrap();
        let out = command(&["verify", path]).output().unwrap();
        assert_eq!(out.status.code(), Some(1));
        assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("line {}:", line + 1)));
    }
    for altered in [data[..data.len() / 2].to_owned(), data + "{}\n"] {
        std::fs::write(&p, altered).unwrap();
        assert!(
            !command(&["verify", path])
                .output()
                .unwrap()
                .status
                .success()
        );
    }
    std::fs::remove_file(p).unwrap();
}

fn rank(x: &str, ice: &str) -> Value {
    json_command(
        &["rounds", "--rewind-level", x, "--finish-ice", ice],
        Value::Null,
    )
}

#[test]
fn rounds_estimator_handles_the_ice_cutoff_caps_and_missing_observations() {
    let r = rank("1600", "25");
    assert_eq!(
        r,
        json!({
            "rewind_level":1600,"finish_ice":25,"base":"Rounds-Nine",
            "ice_bonus":5,"applied_bonus":5,"estimated":"King of Rounds"
        })
    );
    assert_eq!(rank("1940", "29")["estimated"], "Rounds-Two");
    assert_eq!(rank("1940", "30")["estimated"], "Rounds-One");
    assert_eq!(rank("1940", "31")["ice_bonus"], 0);
    assert_eq!(rank("1300", "29")["estimated"], "King of Rounds");
    assert_eq!(rank("1299", "27")["applied_bonus"], 0);
    assert_eq!(rank("1960", "0")["applied_bonus"], 14);
    let partial = json_command(&["rounds", "--rewind-level", "1300"], Value::Null);
    assert_eq!(partial["base"], "Rounds Sir Lancelot");
    for key in ["finish_ice", "ice_bonus", "applied_bonus", "estimated"] {
        assert_eq!(partial.get(key), Some(&Value::Null));
    }
    for args in [
        &["rounds"][..],
        &["rounds", "--rewind-level", "2600"],
        &["rounds", "--rewind-level", "1700", "--finish-ice", "221"],
        &["rounds", "--rewind-level", "1500", "--finish-ice", "-1"],
        &["rounds", "--rewind-level", "1500", "--practice"],
    ] {
        assert!(!command(args).output().unwrap().status.success());
    }
}

#[test]
fn rounds_titles_match_two_recorded_tgm_rule_finishes() {
    // Video timestamps and the manual ice counts are in docs/tgm-steam.md.
    // In the second run 54 is a lower bound, already above the cutoff.
    let king = rank("1798", "18");
    let six = rank("1796", "54");
    assert_eq!(king["base"], "Rounds-Six");
    assert_eq!(king["base"], six["base"]);
    assert_eq!(king["ice_bonus"], 12);
    assert_eq!(king["applied_bonus"], 8);
    assert_eq!(king["estimated"], "King of Rounds");
    assert_eq!(six["estimated"], "Rounds-Six");
    // Model predictions at the transition, not observations from the videos.
    assert_eq!(rank("1798", "22")["estimated"], "King of Rounds");
    assert_eq!(rank("1798", "23")["estimated"], "Rounds Sir Lancelot");
}

#[test]
fn rounds_estimate_agrees_between_sampled_run_and_verified_v1_trace() {
    let stem = std::env::temp_dir().join(format!(
        "tgm-rounds-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let state = stem.with_extension("json");
    let trace = stem.with_extension("jsonl");
    let finish = json!({
        "phase":"Encore","level":2599,"board":[15,15,15,15,15,0,15,15,15,15],
        "ae":{"rewind_level":1798,"finish_ice":23}
    });
    writeln!(std::fs::File::create_new(&state).unwrap(), "{finish}").unwrap();
    let path = trace.to_str().unwrap();
    let mut report = json_command(
        &[
            "run",
            "ae-master",
            "--state",
            state.to_str().unwrap(),
            "--seed",
            "60000",
            "--limit",
            "1",
            "--samples",
            "--trace",
            path,
        ],
        Value::Null,
    );
    let verified = json_command(&["verify", path], Value::Null);
    std::fs::remove_file(state).unwrap();
    std::fs::remove_file(trace).unwrap();
    assert_eq!(report["start"], "Scenario");
    assert_eq!(report["latencies_us"].as_array().unwrap().len(), 1);
    report.as_object_mut().unwrap().remove("latencies_us");
    assert_eq!(report, verified);
    assert_eq!(report["grade"], "GM Rounds");
    assert_eq!(
        report["rounds_estimate"]["estimated"],
        "Rounds Sir Lancelot"
    );
}

#[test]
fn rounds_judgement_uses_the_first_finish_and_never_awards_a_failed_encore() {
    let mut input = json!({
        "position":{"phase":"Encore","level":2599,"roll":3899,
            "board":[1,1,1,1,1,0,1,1,1,1],"ae":{"rewind_level":1550,"finish_ice":29}},
        "visible":[{"piece":"I"}],
        "action":{"hold":false,"path":{"entry":{"x":0,"irs":1},"inputs":[{"x":0,"turn":0,"drop":"Up"}]}}
    });
    let res = json_command(&["judge", "ae-master"], input.clone());
    assert_eq!(res["position"]["phase"], "Rounds");
    assert_eq!(res["rounds_estimate"]["estimated"], "Rounds Sir Tristan");
    assert_eq!(res["rounds_estimate"]["finish_ice"], 29);
    let frames = json_command(&["judge", "ae-master", "--frames"], input.clone());
    assert_eq!(frames["rounds_estimate"], res["rounds_estimate"]);
    input["position"]["entry"] = json!(1);
    let expired = json_command(&["judge", "ae-master"], input);
    assert_eq!(expired["event"]["expired"], true);
    assert!(expired.get("rounds_estimate").is_none());
}

#[test]
fn controls_count_the_initial_tap_then_repeat_at_the_configured_interval() {
    let mut data = json!({"position":{"level":300},"visible":[{"piece":"O"}],
        "action":{"hold":false,"path":{"entry":{"x":0,"irs":0},"inputs":[]}}});
    let mut keys = vec![json!({"x":1,"turn":0,"drop":"None"}); 6];
    keys.push(json!({"x":0,"turn":0,"drop":"Down"}));
    data["action"]["path"]["inputs"] = json!(keys);
    let r = json_command(
        &[
            "judge",
            "shirase",
            "--controls",
            "--das",
            "4",
            "--arr",
            "2",
            "--frames",
        ],
        data,
    );
    let xs: Vec<_> = r["frames"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["cells"][0][0].as_i64().unwrap())
        .collect();
    assert_eq!(xs, [4, 5, 5, 5, 6, 6, 7, 7]);
    assert_eq!(r["position"]["controls"]["arr"], 2);
    for flag in ["--das", "--arr", "--lead"] {
        for n in ["0", "33"] {
            assert!(
                !command(&["run", "shirase", "--controls", flag, n, "--limit", "1"])
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
    }
}

#[test]
fn controls_publish_real_button_levels_and_gate_each_frame_on_feedback() {
    let mut data = json!({
        "position":{"level":400,"entry":4,"frames":20,"style":"Ars"},
        "visible":[{"piece":"T"}],
        "action":{"hold":false,"path":{"entry":{"x":0,"irs":1},"inputs":[
           {"x":0,"turn":1,"drop":"None"},{"x":0,"turn":1,"drop":"None"},
           {"x":0,"turn":0,"drop":"ExtraUp"}]}}
    });
    let r = json_command(
        &["judge", "ae-master", "--controls", "--frames"],
        data.clone(),
    );
    let keys = &r["schedule"];
    assert_eq!(keys[0], json!({"frame":21,"down":[]}));
    assert_eq!(keys[3], json!({"frame":24,"down":["Cw1"]}));
    assert_eq!(keys[4], json!({"frame":25,"down":["Cw2"]}));
    assert_eq!(keys[5], json!({"frame":26,"down":["Cw1"]}));
    assert_eq!(keys[6], json!({"frame":27,"down":["Up","Extra"]}));
    let confirm = |v| json_command(&["confirm", "ae-master", "--controls"], v);
    data["observed_spawn"] = r["frames"][0].clone();
    let missing = confirm(data.clone());
    assert_eq!(missing["status"], "Unknown");
    assert_eq!(missing["next"], Value::Null);
    data["observed_buttons"] = json!(&keys.as_array().unwrap()[..4]);
    let ready = confirm(data.clone());
    assert_eq!(ready["status"], "Match");
    assert_eq!(ready["next"], keys[4]);
    assert_eq!(ready["inputs"], Value::Null);
    data["observed_buttons"][2]["down"] = json!([]);
    let missed = confirm(data.clone());
    assert_eq!(missed["status"], "Mismatch");
    assert_eq!(missed["next"], Value::Null);
    data.as_object_mut().unwrap().remove("observed_spawn");
    data["observed_frame"] = r["frames"][1].clone();
    data["observed_buttons"] = json!(&keys.as_array().unwrap()[..5]);
    assert_eq!(confirm(data.clone())["next"], keys[5]);
    data["observed_buttons"][1]["frame"] = json!(21);
    assert_eq!(confirm(data.clone())["next"], Value::Null);
    data["observed_buttons"] = keys.clone();
    data["observed_frame"] = r["frames"][3].clone();
    let ended = confirm(data);
    assert_eq!(ended["status"], "Locked");
    assert_eq!(ended["next"], Value::Null);
}

#[test]
fn controls_resume_from_received_frames_and_never_reuse_a_stale_path() {
    let observed = json!({"frame":11,"block":{"piece":"O","turn":0},
                       "cells":[[4,0],[4,1],[5,0],[5,1]]});
    let mut data = json!({
      "position":{"level":300,"frames":10},"visible":[{"piece":"O"}],
      "observed_buttons":[{"frame":11,"down":[]}],"observed_frame":observed
    });
    let mut stale = data.clone();
    stale["action"] = json!({"hold":false,"path":{"entry":{"x":0,"irs":0},"inputs":[
        {"x":1,"turn":0,"drop":"None"},{"x":0,"turn":0,"drop":"Down"}]}});
    let rejected = json_command(&["confirm", "shirase", "--controls"], stale);
    assert_eq!(rejected["status"], "Mismatch");
    assert!(rejected["next"].is_null());
    let recover = |v| json_command(&["recover", "shirase", "--controls"], v);
    let plan = recover(data.clone());
    assert_eq!(plan["status"], "Replanned");
    assert_eq!(plan["action"]["path"]["inputs"][0]["x"], 0);
    assert_eq!(plan["next"]["frame"], 12);
    let mut check = data.clone();
    check["action"] = plan["action"].clone();
    assert_eq!(
        json_command(&["confirm", "shirase", "--controls"], check)["next"],
        plan["next"]
    );
    data["observed_frame"]["frame"] = json!(12);
    assert!(recover(data.clone())["next"].is_null());
    data["observed_buttons"] = json!([{"frame":11,"down":[]},{"frame":12,"down":["Down"]}]);
    let locked = recover(data);
    assert_eq!(locked["status"], "Locked");
    assert!(locked["next"].is_null());
}

#[test]
#[ignore = "145 adaptive locks to cover the first two measured x70 splits"]
fn controls_leave_slack_for_the_second_ti_cool_after_an_early_quad() {
    let report = json_command(
        &[
            "run",
            "ti-master",
            "--style",
            "ars",
            "--seed",
            "71006",
            "--controls",
            "--adaptive",
            "--nodes",
            "4096",
            "--limit",
            "145",
        ],
        Value::Null,
    );
    let p = &report["position"];
    assert!(p["level"].as_u64().unwrap() >= 200);
    assert_eq!(p["ti"]["cools"], 2);
}

#[test]
fn controls_rebuild_a_late_entry_without_changing_future_timing() {
    let mut data = json!({
        "position":{"level":300,"entry":6,"frames":40}, "visible":[{"piece":"O"}],
        "observed_buttons":[
          {"frame":41,"down":[]},{"frame":42,"down":[]},
          {"frame":43,"down":["Right"]},{"frame":44,"down":["Right"]},
          {"frame":45,"down":["Right"]},{"frame":46,"down":["Right"]},
          {"frame":47,"down":["Right"]},{"frame":48,"down":["Right"]},{"frame":49,"down":["Right"]}
        ],
        "observed_frame":{"frame":49,"block":{"piece":"O","turn":0},"cells":[[4,0],[4,1],[5,0],[5,1]]}
    });
    let resume = |input| json_command(&["recover", "shirase", "--controls"], input);
    let result = resume(data.clone());
    assert_eq!(result["status"], "Replanned");
    assert_eq!(result["action"]["path"]["entry"]["late"], 1);
    assert_eq!(result["next"]["frame"], 50);
    let mut gap = data.clone();
    gap["observed_buttons"][3]["down"] = json!([]);
    assert_eq!(resume(gap)["status"], "Mismatch");
    let mut wrong = data.clone();
    wrong["observed_buttons"][1]["down"] = json!(["Right"]);
    assert_eq!(resume(wrong)["status"], "Mismatch");
    data["action"] = result["action"].clone();
    let checked = json_command(&["confirm", "shirase", "--controls"], data.clone());
    assert_eq!(checked["next"], result["next"]);
    let input =
        json!({"position":data["position"],"visible":data["visible"],"action":data["action"]});
    let judged = json_command(&["judge", "shirase", "--controls"], input);
    assert_eq!(judged["position"]["controls"]["lead"], 1);
    assert_eq!(
        judged["schedule"].as_array().unwrap()[..9],
        data["observed_buttons"].as_array().unwrap()[..]
    );
}

#[test]
fn stream_replies_before_eof_and_discards_late_or_invalid_results() {
    use std::io::{BufRead, BufReader};
    let mut child = command(&["stream", "shirase", "--controls", "--budget-us", "8000"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let mut send = |line: &str| {
        writeln!(stdin, "{line}").unwrap();
        let mut answer = String::new();
        stdout.read_line(&mut answer).unwrap();
        serde_json::from_str::<Value>(&answer).unwrap()
    };
    let ready: Value = serde_json::from_str(include_str!("../examples/tgm-confirm.json")).unwrap();
    let mut q = json!({"op":"confirm","id":7,"data":ready});
    let ok = send(&q.to_string());
    assert_eq!(ok["id"], 7);
    assert_eq!(ok["result"]["next"]["frame"], 47);
    assert!(ok["elapsed_us"].as_u64().is_some());
    assert!(send("{")["error"].is_string());
    q["id"] = json!(8);
    q["window_us"] = json!(0);
    let dropped = send(&q.to_string());
    assert_eq!(dropped["result"]["status"], "Late");
    assert!(dropped["result"]["next"].is_null());
    q.as_object_mut().unwrap().remove("window_us");
    q["data"]["position"]["controls"] = json!({"arr":3});
    assert!(send(&q.to_string())["error"].is_string());
    q["op"] = json!("recover");
    q["data"] = serde_json::from_str(include_str!("../examples/tgm-recover.json")).unwrap();
    assert_eq!(send(&q.to_string())["result"]["next"]["frame"], 48);
    q["op"] = json!("suggest");
    q["data"] = json!({"visible":[{"piece":"I"}]});
    let plan = send(&q.to_string());
    assert!(plan["result"]["schedule"].is_array());
    q["op"] = json!("judge");
    q["data"]["action"] = plan["result"]["action"].clone();
    let judged = send(&q.to_string());
    assert_eq!(judged["result"]["schedule"], plan["result"]["schedule"]);
    assert!(judged["result"]["frames"].is_array());
    drop(stdin);
    assert!(child.wait().unwrap().success());
}
