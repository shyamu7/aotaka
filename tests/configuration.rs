//! Public CLI contracts. Every test uses isolated artifacts and an unrelated cwd.
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aotaka-config-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn put(&self, name: &str, body: &str) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap()
    }
    // Tests that make assertions about exact defaults must not depend on
    // the owner's editable config/default.toml or chosen search budget.
    fn pc_match(&self, rules: &str) -> String {
        self.put("config/a.toml", BOT);
        self.put(
            "config/styles/b.toml",
            &format!("{BOT}extends='../a.toml'\n[tactics]\npc='off'"),
        );
        let path = "config/matches/pc.toml";
        self.put(path, &MATCH.replace("tetrio-s2", rules));
        path.into()
    }
    fn run(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_aotaka"))
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "{args:?} {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap()
    }
    fn value(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).unwrap()
    }
    fn reject(&self, args: &[&str], error: &str) {
        let out = self.run(args);
        let message = String::from_utf8_lossy(&out.stderr);
        assert!(
            !out.status.success() && out.stdout.is_empty() && message.contains(error),
            "{args:?} {message}"
        );
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn template(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("config/matches")
        .join(format!("{name}.toml"))
        .to_string_lossy()
        .into_owned()
}
const BOT: &str = "schema_version=1\nkind='bot'\n";
const MATCH: &str = "schema_version=1\nkind='match'\n[game]\nrules='tetrio-s2'\ncontext='offline'\nvisibility='both'\n[left]\nbot='../a.toml'\n[right]\nbot='../styles/b.toml'\n";

#[test]
fn typed_overrides_keep_each_seat_and_the_origin_of_its_budget() {
    let w = Work::new();
    w.put("config/a.toml",&format!("{BOT}base='tactical:cadence@sample'\n[search]\nwidth=5\nbudget_us=800\n[opening]\nallowed=['cc-mko','cc-dt-cannon']"));
    w.put("config/styles/b.toml",&format!("{BOT}extends='../a.toml'\n[opening]\nallowed=['cc-tki-flat-top']\n[opponent]\nenabled=false"));
    w.put("config/matches/duel.toml",&format!("{MATCH}[right.override.search]\nwidth=7\nbudget_us=0\n[limits]\nbudget_us=400\nworkers=1"));
    let flags = [
        "config",
        "--match-config",
        "config/matches/duel.toml",
        "--set",
        "left.search.budget_us=200",
        "--set",
        "right.search.width=11",
    ];
    let cfg = w.value(&flags);
    assert_eq!(
        cfg["left"]["search"],
        json!({"width":5,"depth":2,"budget_us":200})
    );
    assert_eq!(
        cfg["right"]["search"],
        json!({"width":11,"depth":2,"budget_us":400})
    );
    assert_eq!(
        cfg["right"]["opening"]["allowed"],
        json!(["cc-tki-flat-top"])
    );
    assert_eq!(cfg["left"]["opponent"]["response"], "cadence");
    assert_eq!(cfg["right"]["opponent"]["response"], "off");
    assert_eq!(cfg["right"]["forecast"]["holes"], "sample");
    assert_eq!(cfg["sources"]["right"]["search.width"], "--set");
    assert_eq!(
        cfg["sources"]["right"]["search.budget_us"],
        "limits.budget_us"
    );
    assert_eq!(cfg["sources"]["right"]["opening.allowed"], "styles/b.toml");
    assert_eq!(cfg["digest"], w.value(&flags)["digest"]);
    assert!(!cfg.to_string().contains(w.0.to_str().unwrap()));
    w.reject(
        &[
            "play",
            "--match-config",
            flags[2],
            "--expect-config",
            cfg["digest"].as_str().unwrap(),
            "--out",
            "stale.json",
        ],
        "预览",
    );
    assert!(!w.0.join("stale.json").exists());
}

#[test]
fn reject_early_even_under_an_inactive_parent() {
    let w = Work::new();
    let path = template("s2-pc");
    for (flag, error) in [
        ("left.tactics.unknown=what", "unknown"),
        ("left.tactics.pc=true", "tactics.pc"),
        ("left.tactics.pc=broken", "tactics.pc"),
        ("right.opening.allowed=[\"made-up\"]", "opening.allowed"),
        ("left.opening.allowed=[]", "opening.allowed"),
        ("right.opponent.enabled=true", "visibility"),
        ("right.opponent.response=timing", "response"),
        ("right.forecast.holes=xyz", "forecast.holes"),
        ("right.evaluation.weights=\"secret\"", "evaluation"),
        ("left.base.a=off", "base"),
        ("right.search.budget_us=-3", "budget_us"),
        ("left.search.width=0", "width"),
        ("left.search.depth=7", "depth"),
        ("left.tactics.pc=1\nextra=2", "一个值"),
        ("game.context=offline", "前缀"),
    ] {
        w.reject(&["config", "--match-config", &path, "--set", flag], error);
    }
    for (a, b, error) in [
        (
            "left.tactics.opening=off",
            "left.opening.allowed=[\"wrong\"]",
            "opening.allowed",
        ),
        (
            "left.tactics.combo=off",
            "left.tactics.four_wide=prefer",
            "combo",
        ),
        ("left.tactics.dig=force", "left.tactics.pc=force", "force"),
        ("left.tactics.pc=auto", "left.tactics.pc=off", "重复"),
        (
            "left.forecast.holes=median",
            "left.forecast.revealed_first=false",
            "frame",
        ),
    ] {
        w.reject(
            &["config", "--match-config", &path, "--set", a, "--set", b],
            error,
        );
    }
    w.reject(
        &[
            "config",
            "--match-config",
            &template("s1-pc"),
            "--set",
            "left.forecast.holes=frame",
        ],
        "forecast",
    );
    w.reject(
        &[
            "config",
            "--match-config",
            &path,
            "--weights",
            "legacy.json",
        ],
        "--weights",
    );
}

#[test]
fn files_cannot_choose_a_host_or_escape_the_root() {
    let w = Work::new();
    w.put("outer.toml", BOT);
    w.put("cfg/styles/b.toml", &format!("{BOT}extends='../a.toml'"));
    let entry = "cfg/a.toml";
    let flags = ["config", "--bot-config", entry];
    for (text, error) in [
        ("schema_version=2\nkind='bot'\n".into(), "schema_version"),
        (format!("{BOT}extends='styles/b.toml'"), "循环"),
        (format!("{BOT}extends='../outer.toml'"), "根目录"),
        (format!("{BOT}extends='/bad'"), "相对路径"),
        (
            format!("{BOT}extends='styles/b.toml'\nbase='native'"),
            "base",
        ),
        (format!("{BOT}[game]\ncontext='offline'"), "game"),
        (format!("{BOT}[executable]\npath='false'"), "executable"),
        (format!("{BOT}[tactics]\npc='auto'\npc='off'"), "TOML"),
    ] {
        w.put(entry, &text);
        w.reject(&flags, error);
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(w.0.join("outer.toml"), w.0.join("cfg/link.toml")).unwrap();
        w.put(entry, &format!("{BOT}extends='link.toml'"));
        w.reject(&flags, "根目录");
    }
    w.put(entry, &format!("{BOT}[tactics]\npc='force'"));
    w.reject(&["tbp", "--bot-config", entry], "force");
    #[cfg(not(feature = "attack"))]
    {
        w.put(entry, &format!("{BOT}[search]\nbudget_us=1"));
        w.reject(&["config", "--bot-config", entry, "--host", "wasm"], "WASM");
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn configured_duel_only_accepts_explicit_trusted_local_opponents() {
    let w = Work::new();
    w.put("bot.toml", BOT);
    let base = [
        "duel",
        "--bot-config",
        "bot.toml",
        "--out",
        "r.tmr",
        "--rival",
        "relative",
    ];
    w.reject(&base, "绝对路径");
    for ms in ["0", "5001", "-1", "0.1"] {
        let mut args = base.to_vec();
        args.extend(["--rival-window-ms", ms]);
        w.reject(&args, "--rival-window-ms");
    }
    w.reject(
        &[
            "config",
            "--bot-config",
            "bot.toml",
            "--rival-window-ms",
            "20",
        ],
        "--rival-window-ms",
    );
    let cfg = w.value(&["config", "--host", "duel", "--bot-config", "bot.toml"]);
    assert_eq!(cfg["game"]["visibility"], "own");
    assert_eq!(cfg["capabilities"]["force"], false);
    w.put("bot.toml", &format!("{BOT}[tactics]\npc='force'"));
    w.reject(&base, "force");
    assert!(!w.0.join("r.tmr").exists());
}

#[test]
#[cfg(not(feature = "attack"))]
fn inherited_weight_content_is_frozen_and_bound_to_the_declaring_file() {
    let w = Work::new();
    w.put(
        "cfg/root.toml",
        &format!("{BOT}[evaluation]\nweights='values.json'"),
    );
    w.put(
        "cfg/styles/child.toml",
        &format!("{BOT}extends='../root.toml'"),
    );
    let mut values = aotaka::Weights::default().json();
    w.put("cfg/values.json", &values.to_string());
    let args = ["config", "--bot-config", "cfg/styles/child.toml"];
    let first = w.value(&args);
    assert_eq!(first["assets"]["policy"]["weights"], values);
    assert_eq!(
        first["sources"]["policy"]["evaluation.weights"],
        "values.json"
    );
    let number = values
        .as_object_mut()
        .unwrap()
        .values_mut()
        .find(|v| v.as_i64().unwrap() > 2)
        .unwrap();
    *number = json!(number.as_i64().unwrap() + 1);
    w.put("cfg/values.json", &values.to_string());
    let next = w.value(&args);
    assert_ne!(first["digest"], next["digest"]);
    w.put("cfg/values.json", "{}");
    w.reject(&args, "evaluation.weights");
}

#[test]
fn seasons_freeze_both_budgets_and_replay_only_their_own_inputs() {
    let w = Work::new();
    for season in ["s1", "s2"] {
        let path = w.pc_match(&format!("tetrio-{season}"));
        let mut args = vec![
            "config",
            "--match-config",
            &path,
            "--set",
            "right.search.width=3",
            "--set",
            "right.search.depth=1",
        ];
        let config = w.value(&args);
        let rules = &config["ruleset"];
        assert_eq!(rules["rules"], config["game"]["rules"]);
        assert_eq!(rules["motion"]["allow_180"], true);
        assert_eq!(rules["motion"]["clock"], "frames_60hz");
        let one = season == "s1";
        assert_eq!(rules["spin"], if one { "t_only" } else { "all_mini_plus" });
        assert_eq!(
            rules["perfect_clear"],
            json!({"mode":"add","lines":if one{10}else{5}})
        );
        assert_eq!(rules["garbage"]["delay"], if one { 0 } else { 20 });
        assert_eq!(rules["garbage"]["rise_cap"], json!((!one).then_some(8)));
        assert_eq!(rules["garbage"]["cross_cancel"], !one);
        assert_eq!(config["differences"].as_array().unwrap().len(), 3);
        let file = format!("{season}.json");
        args[0] = "play";
        args.extend([
            "--out",
            &file,
            "--frames",
            "90",
            "--seed",
            "14",
            "--expect-config",
            config["digest"].as_str().unwrap(),
        ]);
        let summary = w.value(&args);
        let replay = format!("{season}-replay");
        assert_eq!(summary, w.value(&[&replay, &file]));
        w.reject(
            &[
                if season == "s1" {
                    "s2-replay"
                } else {
                    "s1-replay"
                },
                &file,
            ],
            "赛季",
        );
        let record: Value = serde_json::from_slice(&fs::read(w.0.join(&file)).unwrap()).unwrap();
        assert_eq!(record["settings"]["rules"], config["game"]["rules"]);
        assert_eq!(
            record["settings"]["policies"],
            json!([config["left"], config["right"]])
        );
        let mut counts = [0, 0];
        for (action, info) in record["actions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(record["decisions"].as_array().unwrap())
        {
            let i = action["side"].as_u64().unwrap() as usize;
            let seat = ["left", "right"][i];
            let turn = &info["turn"];
            assert_eq!(turn["binding"], config["bindings"][seat]);
            assert_eq!(turn["binding"]["backend"], "tetrio_planner");
            assert_eq!(turn["position"]["rules"], config["game"]["rules"]);
            assert_eq!(turn["position"]["visible"], action["visible"]);
            assert_eq!(turn["position"]["columns"], action["board"]);
            assert_eq!(turn["position"]["held"], action["held"]);
            assert_eq!(turn["ply"], action["ply"]);
            assert_eq!(turn["command"], action["input"]);
            let receipt = &info["confirmation"];
            if receipt["state"] == "locked" {
                let event = &record["events"][receipt["event"].as_u64().unwrap() as usize];
                assert_eq!(event["side"], i);
                assert_eq!(event["input"], action["input"]);
                assert_eq!(receipt["matched"], true);
                counts[i] += 1;
            } else {
                assert_eq!(receipt["state"], "pending");
            }
        }
        assert_eq!(
            counts.iter().sum::<usize>(),
            record["events"].as_array().unwrap().len()
        );
        assert!(counts.iter().all(|&c| c > 0));
        assert_eq!(record["decisions"][0]["planned_width"], 6);
        assert_eq!(record["decisions"][1]["planned_width"], 3);
        assert_eq!(record["decisions"][1]["planned_depth"], 1);
        let meta: Value =
            serde_json::from_slice(&fs::read(w.0.join(format!("{file}.config.json"))).unwrap())
                .unwrap();
        assert_eq!(meta["config"], config);
        let watch = format!("{season}.html");
        w.ok(&[&format!("{season}-watch"), &file, &watch]);
        let html = fs::read_to_string(w.0.join(watch)).unwrap();
        assert!(
            html.contains(&format!("{} 双人复盘", season.to_uppercase()))
                && html.contains(&format!("data-season=\"{}\"", season.to_uppercase()))
                && !html.contains("__SEASON__")
        );
        let probe = w.value(&[&format!("{season}-probe"), &file, "1", "7", "--depth", "2"]);
        assert_eq!(probe["turn"]["binding"]["search"]["width"], 7);
        assert_eq!(probe["turn"]["binding"]["search"]["budget_us"], 0);
        assert_eq!(probe["planned_width"], 7);
        assert_eq!(probe["planned_depth"], 2);
        let mut broken = record.clone();
        broken["events"][0]["lines"] = json!(42);
        w.put("bad.json", &broken.to_string());
        assert!(!w.run(&[&replay, "bad.json"]).status.success());
        let branch = format!("{season}-fork.json");
        w.ok(&[&format!("{season}-fork"), &file, "0", "same", &branch]);
        w.ok(&[&replay, &branch]);
        w.reject(&args, &file);
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn jstris_writes_matching_receipt_without_overwriting_either_file() {
    let w = Work::new();
    let path = w.pc_match("jstris");
    let cfg = w.value(&["config", "--match-config", &path]);
    let rules = &cfg["ruleset"];
    assert_eq!(rules["motion"]["allow_180"], false);
    assert_eq!(rules["motion"]["clock"], "milliseconds");
    assert_eq!(rules["perfect_clear"], json!({"mode":"replace","lines":10}));
    assert_eq!(rules["garbage"]["delay"], 500);
    assert_eq!(
        cfg["differences"],
        json!([{"field":"tactics.pc","left":"auto","right":"off"}])
    );
    let args = [
        "play",
        "--match-config",
        &path,
        "--pps",
        "0.05",
        "--out",
        "game.tmr",
    ];
    w.ok(&args);
    w.ok(&["replay", "game.tmr"]);
    let receipt: Value =
        serde_json::from_slice(&fs::read(w.0.join("game.tmr.config.json")).unwrap()).unwrap();
    assert_eq!(receipt["config"], cfg);
    for seat in ["left", "right"] {
        for (i, item) in receipt["diagnostics"][seat]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
        {
            assert_eq!(item["turn"]["binding"], cfg["bindings"][seat]);
            assert_eq!(item["turn"]["binding"]["backend"], "jstris_beam");
            assert_eq!(item["turn"]["ply"], i + 1);
            assert_eq!(item["turn"]["command"], item["action"]);
            assert_eq!(
                item["confirmation"],
                json!({"state":"locked","matched":true,"event":i})
            );
        }
    }
    assert_eq!(receipt["diagnostics"]["left"][0]["pc_enabled"], true);
    assert_eq!(receipt["diagnostics"]["right"][0]["pc_enabled"], false);
    assert!(receipt["diagnostics"]["left"][0]["confirmed"].is_object());
    let mut second = args;
    second[6] = "other.tmr";
    w.put("other.tmr.config.json", "keep");
    w.reject(&second, "other.tmr.config.json");
    assert_eq!(
        fs::read(w.0.join("other.tmr.config.json")).unwrap(),
        b"keep"
    );
    assert!(!w.0.join("other.tmr").exists());
}

#[test]
#[cfg(not(feature = "attack"))]
fn each_packaged_match_resolves_and_default_changes_are_explicit() {
    let w = Work::new();
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("config");
    for file in fs::read_dir(base.join("matches")).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "toml") {
            let snapshot = w.value(&["config", "--match-config", path.to_str().unwrap()]);
            assert_eq!(snapshot["schema_version"], 1);
            assert_eq!(snapshot["digest"].as_str().unwrap().len(), 64);
        }
    }
    w.put("default.toml", BOT);
    w.put("other.toml", BOT);
    let config = w.value(&["config", "--bot-config", "default.toml"]);
    let alt = w.value(&["config", "--bot-config", "other.toml"]);
    assert_eq!(config["digest"], alt["digest"]);
    assert_eq!(
        config["policy"],
        json!(aotaka::engine::policy::Policy::new(
            aotaka::engine::policy::Rules::Jstris
        ))
    );
    w.put("default.toml", "invalid local file");
    w.ok(&["battle", "42"]);
}

#[test]
fn playback_does_not_load_or_execute_a_missing_opening_library() {
    let w = Work::new();
    let path = template("s1-pc");
    let result = w.value(&[
        "play",
        "--match-config",
        &path,
        "--out",
        "game.json",
        "--frames",
        "90",
    ]);
    let mut record: Value =
        serde_json::from_slice(&fs::read(w.0.join("game.json")).unwrap()).unwrap();
    record["settings"]["book_sha256"] = json!("0".repeat(64));
    record["settings"]["policies"][0]["opening"]["allowed"] = json!(["optional-opener"]);
    w.put("copy.json", &record.to_string());
    assert_eq!(w.value(&["s1-replay", "copy.json"]), result);
    w.ok(&["s1-watch", "copy.json", "copy.html"]);
    w.reject(&["s1-probe", "copy.json", "0", "4"], "定式库");
    w.reject(
        &["s1-fork", "copy.json", "0", "same", "fork.json"],
        "定式库",
    );
    assert!(!w.0.join("fork.json").exists());
}

#[test]
fn recover_after_an_unintended_shift_then_fork_and_rejudge() {
    for season in ["s1", "s2"] {
        let w = Work::new();
        let path = w.pc_match(&format!("tetrio-{season}"));
        w.ok(&[
            "play",
            "--match-config",
            &path,
            "--frames",
            "64",
            "--pps",
            "3,4",
            "--seed",
            "42",
            "--out",
            "a.json",
        ]);
        let read = |name: &str| -> Value {
            serde_json::from_slice(&fs::read(w.0.join(name)).unwrap()).unwrap()
        };
        let mut original = read("a.json");
        let cmd = format!("{season}-recover");
        let first = |log: &Value| {
            log["events"]
                .as_array()
                .unwrap()
                .iter()
                .find(|e| e["side"] == 0)
                .unwrap()
                .clone()
        };
        let expected = first(&original);
        assert!(expected["input"].as_str().unwrap().starts_with("SL"));
        let intact = w.value(&[&cmd, "a.json", "0", "SL", "--max-nodes", "1"]);
        assert_eq!(intact["nodes"], 0);
        assert_eq!(intact["input"], expected["input"]);
        // 20-frame cadence, one Hold frame, 48 extra frames for manipulation.
        let late = format!("S{}", ".".repeat(67));
        let missed = w.value(&[&cmd, "a.json", "0", &late, "--max-nodes", "1"]);
        assert_eq!(missed["status"], "not_found");
        assert!(missed.get("input").is_none());
        w.reject(
            &[&cmd, "a.json", "0", &format!("{late}.")],
            "exceeds turn duration",
        );
        let report = w.value(&[&cmd, "a.json", "0", "SR"]);
        assert_eq!(report["status"], "recovered");
        assert_eq!(report["target"], expected["cells"]);
        assert_eq!(report["spin"], expected["spin"]);
        assert_eq!(report["frame"], expected["frame"]);
        let input = format!("SR{}", report["suffix"].as_str().unwrap());
        assert_eq!(report["input"], input);
        w.ok(&[&format!("{season}-fork"), "a.json", "0", &input, "b.json"]);
        w.ok(&[&format!("{season}-replay"), "b.json"]);
        let mut actual = first(&read("b.json"));
        assert_eq!(actual["input"], input);
        actual["input"] = expected["input"].clone();
        assert_eq!(actual, expected);
        for (option, resource) in [("--max-nodes", "nodes"), ("--max-bytes", "snapshot_bytes")] {
            let r = w.value(&[&cmd, "a.json", "0", "SR", option, "1"]);
            assert_eq!(r["status"], "unsupported_budget");
            assert_eq!(r["resource"], resource);
            assert!(r.get("input").is_none());
        }
        for (prefix, error) in [
            ("P", "changes the recorded Hold"),
            ("SH", "already locked"),
            ("SQ", "invalid prefix input"),
        ] {
            w.reject(&[&cmd, "a.json", "0", prefix], error);
        }
        w.reject(
            &[
                if season == "s1" {
                    "s2-recover"
                } else {
                    "s1-recover"
                },
                "a.json",
                "0",
                "SR",
            ],
            "赛季",
        );
        original["events"][0]["lines"] = json!(99);
        w.put("bad.json", &original.to_string());
        w.reject(&[&cmd, "bad.json", "0", "SR"], "settlement 0 inconsistent");
    }
}

#[test]
fn match_caps_parent_expansions_without_raising_a_smaller_seat_limit() {
    let w = Work::new();
    let path = w.pc_match("tetrio-s2");
    let plain = w.value(&["config", "--match-config", &path]);
    let zeros = w.value(&[
        "config",
        "--match-config",
        &path,
        "--set",
        "right.search.initial_width=0",
        "--set",
        "left.search.max_expansions=0",
    ]);
    assert_eq!(plain["digest"], zeros["digest"]);
    let one = w.value(&[
        "config",
        "--match-config",
        &path,
        "--set",
        "right.search.initial_width=2",
    ]);
    assert_ne!(plain["digest"], one["digest"]);
    assert!(
        one["differences"]
            .as_array()
            .unwrap()
            .contains(&json!({"field":"search.initial_width","left":0,"right":2}))
    );
    for (setting, msg) in [
        ("right.search.initial_width=7", "initial_width"),
        ("right.search.max_expansions=-1", "max_expansions"),
        ("right.search.max_expansions=4294967296", "max_expansions"),
        ("left.search.initial_width=true", "initial_width"),
    ] {
        w.reject(&["config", "--match-config", &path, "--set", setting], msg);
    }
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        w.put(
            &path,
            &format!(
                "{}[limits]\nmax_expansions=3\n",
                MATCH.replace("tetrio-s2", rules)
            ),
        );
        let mut args = vec![
            "config",
            "--match-config",
            &path,
            "--set",
            "left.search.max_expansions=1",
            "--set",
            "right.search.max_expansions=30",
            "--set",
            "right.search.initial_width=2",
            "--set",
            "right.search.depth=2",
        ];
        if cfg!(feature = "attack") && rules == "jstris" {
            w.reject(&args, "不支持 attack");
            continue;
        }
        let cfg = w.value(&args);
        assert_eq!(
            cfg["sources"]["right"]["search.max_expansions"],
            "limits.max_expansions"
        );
        assert_eq!(cfg["sources"]["left"]["search.max_expansions"], "--set");
        assert_eq!(cfg["right"]["search"]["max_expansions"], 3);
        assert_eq!(cfg["left"]["search"]["max_expansions"], 1);
        let j = rules == "jstris";
        let out = format!("{rules}.{}", if j { "tmr" } else { "json" });
        args[0] = "play";
        args.extend([
            "--expect-config",
            cfg["digest"].as_str().unwrap(),
            "--out",
            &out,
            "--seed",
            "42",
            "--pps",
            if j { "0.1" } else { "3,4" },
        ]);
        if !j {
            args.extend(["--frames", "90"]);
        }
        w.ok(&args);
        w.ok(&[
            match rules {
                "jstris" => "replay",
                "tetrio-s1" => "s1-replay",
                _ => "s2-replay",
            },
            &out,
        ]);
        let log: Value = serde_json::from_slice(
            &fs::read(w.0.join(if j { format!("{out}.config.json") } else { out })).unwrap(),
        )
        .unwrap();
        for (i, side) in ["left", "right"].iter().enumerate() {
            let note = if j {
                &log["diagnostics"][side][0]
            } else {
                &log["decisions"][i]
            };
            let work = &note["work"];
            assert_eq!(work["stop"], "max_expansions", "{rules}: {note}");
            assert_eq!(work["expansions"], if i == 0 { 1 } else { 3 });
            assert_eq!(work["max_expansions"], work["expansions"]);
            assert_eq!(note["turn"]["expired"], false);
            assert_eq!(note["turn"]["depth"], i + 1);
            assert_eq!(note["confirmation"]["matched"], true);
        }
    }
}

#[test]
fn scoring_is_frozen_for_each_seat_and_checked_before_play() {
    let w = Work::new();
    for rules in ["tetrio-s1", "tetrio-s2", "jstris"] {
        if rules == "jstris" && cfg!(feature = "attack") {
            continue;
        }
        let path = w.pc_match(rules);
        let plain = w.value(&["config", "--match-config", &path]);
        assert!(plain["left"].get("scoring").is_none());
        let off = w.value(&[
            "config",
            "--match-config",
            &path,
            "--set",
            "right.scoring.tetris_wait=0",
        ]);
        assert_eq!(plain["digest"], off["digest"]);
        for setting in [
            "cover_cap=0",
            "cover_cap=65",
            "tetris_wait_height=65",
            "jeopardy=-101",
            "columns=[0,1]",
            "well=[0,0,0,0,0,0,0,0,0,101]",
            "tetris_wait=true",
            "bogus=2",
        ] {
            w.reject(
                &[
                    "config",
                    "--match-config",
                    &path,
                    "--set",
                    &format!("left.scoring.{setting}"),
                ],
                "scoring",
            );
        }
        w.put(
            "config/a.toml",
            &format!("{BOT}[scoring]\ncovered_depth=-2\ncover_cap=5"),
        );
        w.put(
            "config/styles/b.toml",
            &format!("{BOT}extends='../a.toml'\n[scoring]\ncovered_depth=0\ncover_cap=6"),
        );
        let mut args = vec![
            "config",
            "--match-config",
            &path,
            "--set",
            "left.scoring.well=[9,9,9,9,9,9,9,9,9,9]",
            "--set",
            "left.scoring.rush_sent=4",
        ];
        let cfg = w.value(&args);
        assert_ne!(plain["digest"], cfg["digest"]);
        assert!(cfg["right"].get("scoring").is_none());
        assert_eq!(cfg["left"]["scoring"]["cover_cap"], 5);
        assert_eq!(cfg["bindings"]["left"]["scoring"], cfg["left"]["scoring"]);
        assert_eq!(cfg["sources"]["left"]["scoring.well"], "--set");
        assert!(cfg["warnings"].to_string().contains("rush_sent"));
        let j = rules == "jstris";
        let out = format!("{rules}.{}", if j { "tmr" } else { "json" });
        args[0] = "play";
        args.extend([
            "--expect-config",
            cfg["digest"].as_str().unwrap(),
            "--out",
            &out,
            "--seed",
            "42",
            "--pps",
            if j { "0.1" } else { "3,4" },
        ]);
        if !j {
            args.extend(["--frames", "90"]);
        }
        w.ok(&args);
        w.ok(&[
            match rules {
                "jstris" => "replay",
                "tetrio-s1" => "s1-replay",
                _ => "s2-replay",
            },
            &out,
        ]);
        let log: Value = serde_json::from_slice(
            &fs::read(w.0.join(if j { format!("{out}.config.json") } else { out })).unwrap(),
        )
        .unwrap();
        let left = if j {
            &log["diagnostics"]["left"][0]
        } else {
            &log["decisions"][0]
        };
        let right = if j {
            &log["diagnostics"]["right"][0]
        } else {
            &log["decisions"][1]
        };
        assert!(right.get("evaluation").is_none());
        assert_eq!(left["turn"]["binding"], cfg["bindings"]["left"]);
        let e = &left["evaluation"];
        assert_eq!(
            e["score"],
            e["reward"].as_i64().unwrap() + e["position"].as_i64().unwrap()
        );
        assert_eq!(e["delta"]["well"], 9);
        assert_eq!(e["delta"]["rush_sent"], 0);
    }
}

#[test]
fn strategy_is_optional_bound_and_checked_before_each_match() {
    let w = Work::new();
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        if rules == "jstris" && cfg!(feature = "attack") {
            continue;
        }
        let path = w.pc_match(rules);
        let plain = w.value(&["config", "--match-config", &path]);
        let off = w.value(&[
            "config",
            "--match-config",
            &path,
            "--set",
            "right.strategy.pc_order=first",
        ]);
        assert_eq!(plain["digest"], off["digest"]);
        assert!(off["right"].get("strategy").is_none());
        let on = w.value(&[
            "config",
            "--match-config",
            &path,
            "--set",
            "left.strategy.pc_order=attack",
            "--set",
            "left.strategy.ren=[1,3,5,7,9]",
            "--set",
            "left.strategy.early_fire=-11",
        ]);
        assert_ne!(on["digest"], plain["digest"]);
        assert_eq!(on["bindings"]["left"]["strategy"], on["left"]["strategy"]);
        assert_eq!(on["left"]["strategy"]["ren"][4], 9);
        assert_eq!(on["left"]["strategy"]["early_fire"], -11);
        assert!(on["right"].get("strategy").is_none());
        for invalid in [
            "exclude=['bad:x']",
            "slot_limit=4",
            "book_depth=7",
            "ren=[1,2,3]",
            "bridge=-101",
            "pc_order=random",
            "pc_exclusive=2",
            "pc_odds=101",
        ] {
            w.reject(
                &[
                    "config",
                    "--match-config",
                    &path,
                    "--set",
                    &format!("left.strategy.{invalid}"),
                ],
                "strategy",
            );
        }
    }
}

#[test]
fn decision_defaults_permissions_and_s2_limits_are_checked_for_each_seat() {
    let w = Work::new();
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        if rules == "jstris" && cfg!(feature = "attack") {
            continue;
        }
        let path = w.pc_match(rules);
        let cfg = |opt: &str| w.value(&["config", "--match-config", &path, "--set", opt]);
        let plain = w.value(&["config", "--match-config", &path]);
        assert_eq!(
            cfg("left.decision.confirmations=3")["digest"],
            plain["digest"]
        );
        assert!(plain["left"].get("decision").is_none());
        let adaptive = cfg("left.decision.adaptive=true");
        assert_eq!(adaptive["left"]["decision"]["adaptive"], true);
        assert!(adaptive["right"].get("decision").is_none());
        assert_eq!(adaptive["capabilities"]["decision_defaults"]["danger"], 15);
        assert_eq!(cfg("left.decision.danger=15")["digest"], plain["digest"]);
        let on = cfg("right.decision.safety=visits");
        assert_ne!(on["digest"], plain["digest"]);
        assert_eq!(on["bindings"]["right"]["decision"]["safety"], "visits");
        assert!(on["left"].get("decision").is_none());
        let mut bad = vec![
            "adaptive=1",
            "danger=3",
            "danger=21",
            "scouting=101",
            "tempo=-1",
            "offense=-1",
            "relief=101",
            "position=101",
            "horizon=-1",
            "reserve=101",
            "intent=101",
            "gate=-1",
            "belief=true",
            "confirmations=0",
            "confirmations=33",
            "ren_gap=65",
            "after_pc=random",
            "safety=unknown",
        ];
        if rules == "tetrio-s2" {
            assert_eq!(
                cfg("left.decision.solvency=true")["left"]["decision"]["solvency"],
                true
            );
        } else {
            bad.extend(["solvency=true", "topout=true"]);
        }
        for opt in bad {
            w.reject(
                &[
                    "config",
                    "--match-config",
                    &path,
                    "--set",
                    &format!("left.decision.{opt}"),
                ],
                "decision",
            );
        }
    }
}

#[test]
fn exploration_preserves_legacy_defaults_and_layers_each_seat() {
    let w = Work::new();
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        if rules == "jstris" && cfg!(feature = "attack") {
            continue;
        }
        let path = w.pc_match(rules);
        let plain = w.value(&["config", "--match-config", &path]);
        let cfg = |opt: &str| w.value(&["config", "--match-config", &path, "--set", opt]);
        assert!(plain["left"].get("exploration").is_none());
        assert_eq!(
            plain["capabilities"]["exploration_defaults"]["algorithm"],
            "beam"
        );
        let defaults = &plain["capabilities"]["exploration_defaults"];
        assert_eq!(defaults["sampling"], "weighted");
        assert_eq!(defaults["memory_kib"], 32768);
        assert_eq!(
            cfg("left.exploration.capacity=4096")["digest"],
            plain["digest"]
        );
        let on = cfg("right.exploration.algorithm=puct");
        assert_ne!(on["digest"], plain["digest"]);
        assert!(on["left"].get("exploration").is_none());
        assert_eq!(on["right"]["exploration"]["algorithm"], "puct");
        assert!(on["right"]["exploration"].get("sampling").is_none());
        assert!(on["right"]["exploration"].get("memory_kib").is_none());
        assert!(
            on["differences"]
                .as_array()
                .unwrap()
                .contains(&json!({"field":"exploration.algorithm","left":"beam","right":"puct"}))
        );

        w.put(
            "config/a.toml",
            &format!("{BOT}[exploration]\nalgorithm='multi'\nwidth=3\n"),
        );
        w.put(&path, &format!("{}[left.override.exploration]\nwidth=4\n[right.override.exploration]\nalgorithm='graph'\ncapacity=0\n", MATCH.replace("tetrio-s2", rules)));
        let layered = cfg("right.exploration.width=5");
        assert_eq!(layered["left"]["exploration"]["algorithm"], "multi");
        assert_eq!(layered["left"]["exploration"]["width"], 4);
        assert_eq!(layered["right"]["exploration"]["algorithm"], "graph");
        assert_eq!(layered["right"]["exploration"]["width"], 5);
        assert_eq!(layered["right"]["exploration"]["capacity"], 0);
        assert_eq!(layered["sources"]["right"]["exploration.width"], "--set");
        assert_eq!(layered["sources"]["left"]["exploration.width"], "override");
        for bad in [
            "algorithm=random",
            "sampling=random",
            "memory_kib=262145",
            "memory_kib=-1",
            "memory_kib=true",
            "width=0",
            "horizon=13",
            "branches=17",
            "expansions=4097",
            "simulations=8193",
            "capacity=65537",
            "share=81",
            "adaptive=1",
            "background=true",
        ] {
            w.reject(
                &[
                    "config",
                    "--match-config",
                    &path,
                    "--set",
                    &format!("left.exploration.{bad}"),
                ],
                "exploration",
            );
        }
        // Even a value masked by both a seat and a CLI override must be valid.
        w.put("config/a.toml", &format!("{BOT}[exploration]\nwidth=65"));
        w.reject(
            &[
                "config",
                "--match-config",
                &path,
                "--set",
                "left.exploration.width=6",
            ],
            "exploration.width",
        );
    }
}

#[test]
fn dag_defaults_stay_compact_and_overrides_keep_their_source() {
    let w = Work::new();
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        if rules == "jstris" && cfg!(feature = "attack") {
            continue;
        }
        let path = w.pc_match(rules);
        let config = |options: &[&str]| {
            let mut args = vec!["config", "--match-config", &path];
            for opt in options {
                args.extend(["--set", opt]);
            }
            w.value(&args)
        };
        let algorithm = "left.exploration.algorithm=dag";
        let base = config(&[algorithm]);
        assert_eq!(base["left"]["exploration"]["algorithm"], "dag");
        let explicit = config(&[
            algorithm,
            "left.exploration.sampling=weighted",
            "left.exploration.memory_kib=32768",
        ]);
        assert_eq!(explicit["digest"], base["digest"]);
        w.put(
            "config/a.toml",
            &format!("{BOT}[exploration]\nalgorithm='dag'\nsampling='ranked'\nmemory_kib=262144\n"),
        );
        let custom = config(&[
            "left.exploration.sampling=best",
            "right.exploration.memory_kib=0",
        ]);
        assert_eq!(custom["left"]["exploration"]["sampling"], "best");
        assert_eq!(custom["left"]["exploration"]["memory_kib"], 262144);
        assert_eq!(custom["right"]["exploration"]["sampling"], "ranked");
        assert_eq!(custom["right"]["exploration"]["memory_kib"], 0);
        assert_eq!(custom["sources"]["left"]["exploration.sampling"], "--set");
        assert!(
            custom["differences"]
                .as_array()
                .unwrap()
                .contains(&json!({"field":"exploration.memory_kib","left":262144,"right":0}))
        );
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn background_requires_a_native_tbp_host_and_an_exploration_algorithm() {
    let w = Work::new();
    let file = "config/bot.toml";
    w.put(file, &format!("{BOT}[exploration]\nbackground=true"));
    w.reject(&["config", "--bot-config", file], "exploration.background");
    let flag = "exploration.algorithm=auto";
    let cfg = w.value(&[
        "config",
        "--bot-config",
        file,
        "--set",
        flag,
        "--host",
        "tbp",
    ]);
    assert_eq!(cfg["policy"]["exploration"]["background"], true);
    for host in ["duel", "wasm"] {
        w.reject(
            &[
                "config",
                "--bot-config",
                file,
                "--set",
                flag,
                "--host",
                host,
            ],
            "exploration.background",
        );
    }
    w.reject(
        &["duel", "--bot-config", file, "--set", flag],
        "exploration.background",
    );
}

#[test]
fn training_trace_is_opt_in_and_describes_only_the_published_pass() {
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        let j = rules == "jstris";
        if j && cfg!(feature = "attack") {
            continue;
        }
        let w = Work::new();
        let path = w.pc_match(rules);
        let play = |out: &str, enabled: bool, timed: bool| {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_aotaka"));
            cmd.current_dir(&w.0)
                .env("AOTAKA_TRAINING_TRACE", if enabled { "1" } else { "0" })
                .args([
                    "play",
                    "--match-config",
                    &path,
                    "--seed",
                    "42",
                    "--out",
                    out,
                    "--set",
                    "left.search.max_expansions=1",
                    "--set",
                    "right.search.initial_width=2",
                    "--set",
                    "right.search.depth=2",
                    "--set",
                    "right.decision.safety=visits",
                    "--pps",
                    if j { "0.1" } else { "3,4" },
                ]);
            if !j {
                cmd.args(["--frames", "90"]);
            }
            if timed {
                cmd.args(["--set", "left.search.budget_us=500"]);
            }
            cmd.output().unwrap()
        };
        let bad = play("timed", true, true);
        assert!(
            !bad.status.success() && String::from_utf8_lossy(&bad.stderr).contains("budget_us=0")
        );
        let read = |name: &str| -> Value {
            serde_json::from_slice(&fs::read(w.0.join(name)).unwrap()).unwrap()
        };
        for (out, enabled) in [("off", false), ("on", true)] {
            let r = play(out, enabled, false);
            assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
            w.ok(&[
                match rules {
                    "jstris" => "replay",
                    "tetrio-s1" => "s1-replay",
                    _ => "s2-replay",
                },
                out,
            ]);
            let log = if j {
                read(&format!("{out}.config.json"))
            } else {
                read(out)
            };
            for (i, seat) in ["left", "right"].iter().enumerate() {
                let d = if j {
                    &log["diagnostics"][seat][0]
                } else {
                    &log["decisions"][i]
                };
                let note = if j { d } else { &d["policy"] };
                if !enabled {
                    assert!(note.get("training").is_none());
                    continue;
                }
                let trace = &note["training"];
                assert_eq!(trace["schema_version"], 1);
                assert_eq!(trace["depth"], i + 1);
                assert_eq!(trace["truncated"], i == 0);
                assert_eq!(trace["unmapped"], 0);
                let candidates = trace["candidates"].as_array().unwrap();
                assert!(candidates.len() > 6);
                assert!(
                    candidates
                        .windows(2)
                        .all(|pair| pair[0]["input"].as_str() < pair[1]["input"].as_str())
                );
                assert!(
                    candidates
                        .iter()
                        .enumerate()
                        .all(|(id, c)| c["index"] == id)
                );
                let selected = &candidates[trace["selected"].as_u64().unwrap() as usize];
                assert_eq!(selected["input"], d["turn"]["command"]);
                assert!(selected["visits"].as_u64().unwrap() > 0 && selected["score"].is_i64());
                assert_eq!(trace["features"]["columns"].as_array().unwrap().len(), 10);
            }
        }
        assert_eq!(
            read("off.config.json")["config"],
            read("on.config.json")["config"]
        );
        if j {
            assert_eq!(
                fs::read(w.0.join("off")).unwrap(),
                fs::read(w.0.join("on")).unwrap()
            );
        } else {
            for field in ["actions", "events", "summary"] {
                assert_eq!(read("off")[field], read("on")[field]);
            }
        }
    }
}

#[test]
fn campaign_inheritance_and_overrides_are_checked_without_changing_legacy_headers() {
    let w = Work::new();
    let path = w.pc_match("tetrio-s2");
    let base = w.value(&["config", "--match-config", &path]);
    let off = w.value(&[
        "config",
        "--match-config",
        &path,
        "--set",
        "left.campaign.enabled=false",
        "--set",
        "left.strategy.pc_chain=false",
        "--set",
        "left.strategy.book_mirror=false",
    ]);
    assert_eq!(base["digest"], off["digest"]);
    assert!(off["left"].get("strategy").is_none());
    w.put(
        "config/a.toml",
        &format!("{BOT}[campaign]\nenabled=true\nmax_age=4\n[strategy]\nbook_mirror=true\n"),
    );
    let v = w.value(&[
        "config",
        "--match-config",
        &path,
        "--set",
        "left.campaign.max_age=6",
        "--set",
        "right.campaign.enabled=false",
    ]);
    assert_eq!(v["left"]["strategy"]["campaign"]["max_age"], 6);
    assert_eq!(v["right"]["strategy"]["campaign"]["max_age"], 4);
    assert_eq!(v["left"]["strategy"]["book_mirror"], true);
    assert_eq!(v["sources"]["left"]["campaign.max_age"], "--set");
    assert!(
        v["differences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["field"] == "campaign.max_age")
    );
    for key in [
        "max_age=0",
        "reserve=7",
        "power=101",
        "danger=23",
        "ren_cut=-1",
        "ren_weak=101",
        "spike_min=0",
        "spike_min=41",
        "spin_depth=4",
        "stacking=wrong",
        "enabled=1",
        "other=true",
    ] {
        w.reject(
            &[
                "config",
                "--match-config",
                &path,
                "--set",
                &format!("left.campaign.{key}"),
            ],
            "campaign",
        );
    }
    w.reject(
        &[
            "config",
            "--match-config",
            &path,
            "--set",
            "left.strategy.campaign=true",
        ],
        "strategy.campaign",
    );
}

#[test]
fn half_turns_require_a_shared_offline_jstris_ruleset() {
    let w = Work::new();
    let path = w.pc_match("tetrio-s2");
    let args = ["config", "--match-config", &path];
    let extra = MATCH.replace("[game]", "[game]\nallow_180=true");
    w.put(&path, &extra);
    w.reject(&args, "game.allow_180");
    let local = extra
        .replace("tetrio-s2", "jstris")
        .replace("both", "meter");
    w.put(&path, &local.replace("offline", "standard"));
    w.reject(&args, "game.allow_180");
    if !cfg!(feature = "attack") {
        w.put(&path, &format!("{local}[limits]\nworkers=2"));
        let cfg = w.value(&args);
        assert_eq!(cfg["ruleset"]["motion"]["allow_180"], true);
        assert_eq!(cfg["limits"]["workers"], 2);
        w.put(&path, &format!("{local}[limits]\nworkers=3"));
        w.reject(&args, "limits.workers");
    }
}

#[test]
fn portable_match_and_independent_styles_keep_effective_settings() {
    for rules in ["jstris", "tetrio-s1", "tetrio-s2"] {
        let w = Work::new();
        let path = w.pc_match(rules);
        if rules == "jstris" && cfg!(feature = "attack") {
            w.reject(
                &["config", "--match-config", &path, "--export", "match"],
                "不支持 attack",
            );
            continue;
        }
        let mut match_text = MATCH.replace("tetrio-s2", rules);
        match_text.push_str(
            "[limits]\nbudget_us=400\nmax_expansions=16\n[left.override.search]\nwidth=14\n",
        );
        if rules == "jstris" {
            match_text = match_text.replace("[game]", "[game]\nallow_180=true");
        }
        if rules == "tetrio-s2" {
            match_text.push_str("[left.override.forecast]\nholes='median'\n[left.override.decision]\nsolvency=true\n");
        }
        w.put(&path, &match_text);
        let mut args = vec![
            "config",
            "--match-config",
            &path,
            "--set",
            "left.search.width=8",
            "--set",
            "left.search.max_expansions=34",
            "--set",
            "right.search.budget_us=500",
            "--set",
            "right.search.initial_width=2",
            "--set",
            "right.opening.allowed=[]",
            "--set",
            "right.tactics.opening=off",
            "--set",
            "left.decision.adaptive=true",
            "--set",
            "left.campaign.enabled=true",
            "--set",
            "left.exploration.algorithm=dag",
            "--set",
            "left.exploration.memory_kib=4096",
        ];
        let expected = w.value(&args);
        args.extend([
            "--expect-config",
            expected["digest"].as_str().unwrap(),
            "--export",
            "preview",
        ]);
        let preview = w.value(&args);
        for name in ["match", "left", "right"] {
            *args.last_mut().unwrap() = name;
            let exported = w.ok(&args);
            assert_eq!(exported, preview["portable"][name]);
            assert!(!exported.contains("extends") && !exported.contains("a.toml"));
            assert_eq!(exported.contains("forecast]"), rules == "tetrio-s2");
            w.put(&format!("new/{name}.toml"), &exported);
        }
        let spec = match_text
            .replace("../a.toml", "left.toml")
            .replace("../styles/b.toml", "right.toml");
        w.put(
            "new/styles.toml",
            spec.split("[left.override").next().unwrap(),
        );
        for imported in ["new/match.toml", "new/styles.toml"] {
            let got = w.value(&["config", "--match-config", imported]);
            for field in [
                "digest", "game", "limits", "left", "right", "bindings", "assets",
            ] {
                assert_eq!(expected[field], got[field], "{rules} {field} {imported}");
            }
        }
        let other = if rules == "jstris" {
            "tetrio-s1"
        } else {
            "jstris"
        };
        w.put(
            "new/wrong.toml",
            &MATCH
                .replace("tetrio-s2", other)
                .replace("../a.toml", "left.toml"),
        );
        w.reject(&["config", "--match-config", "new/wrong.toml"], "for_rules");
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn portable_weights_preserve_content_and_stay_off_the_web() {
    let w = Work::new();
    let path = w.pc_match("jstris");
    let mut weights = aotaka::Weights::default().json();
    weights["holes"] = json!(weights["holes"].as_i64().unwrap() + 1);
    w.put("config/private.json", &weights.to_string());
    w.put(
        "config/a.toml",
        &format!("{BOT}[evaluation]\nweights='private.json'"),
    );
    let bot = w.ok(&[
        "config",
        "--bot-config",
        "config/styles/b.toml",
        "--export",
        "bot",
    ]);
    let game = w.ok(&["config", "--match-config", &path, "--export", "match"]);
    let preview = w.value(&["config", "--match-config", &path, "--export", "preview"]);
    assert!(preview.get("portable").is_none());
    assert!(!bot.contains("private.json") && !game.contains("private.json"));
    w.put("new/bot.toml", &bot);
    w.put("new/game.toml", &game);
    w.put("config/private.json", "{}");
    let restored = w.value(&["config", "--bot-config", "new/bot.toml"]);
    assert_eq!(restored["assets"]["policy"]["weights"], weights);
    assert_eq!(
        w.value(&["config", "--match-config", "new/game.toml"])["digest"],
        preview["digest"]
    );
}

#[test]
fn portable_input_never_grants_additional_file_or_host_access() {
    let w = Work::new();
    let path = w.pc_match("tetrio-s2");
    for (content, error) in [
        (format!("[left.style]\n{BOT}"), "只能选择"),
        (format!("[left.style]\n{BOT}extends='missing.toml'"), "内嵌"),
        (
            format!("[left.style]\n{BOT}[left.style.evaluation]\nweights='missing.json'"),
            "内嵌",
        ),
        (
            format!("[left.style]\n{BOT}[left.style.evaluation.inline]\nholes=1"),
            "evaluation.inline",
        ),
        (
            format!("[left.style]\n{BOT}[left.style.game]\nvisibility='both'"),
            "禁止覆盖",
        ),
    ] {
        let mut m = MATCH.replace("tetrio-s2", "jstris");
        if error != "只能选择" {
            m = m.replace("bot='../a.toml'", "");
        }
        w.put("config/matches/invalid.toml", &format!("{m}{content}"));
        w.reject(
            &["config", "--match-config", "config/matches/invalid.toml"],
            error,
        );
    }
    w.reject(
        &[
            "config",
            "--match-config",
            &path,
            "--expect-config",
            "wrong",
            "--export",
            "left",
        ],
        "生效配置已变化",
    );
    w.reject(
        &["play", "--match-config", &path, "--export", "left"],
        "不接受 --export",
    );
    w.reject(
        &["config", "--match-config", &path, "--export", "bot"],
        "--export match",
    );
}

#[cfg(unix)]
#[test]
fn configured_external_seats_verify_without_relaunch() {
    use std::os::unix::fs::PermissionsExt;
    let w = Work::new();
    let program = w.0.join("trusted");
    let path = program.to_str().unwrap();
    w.reject(
        &[
            "play",
            "--match-config",
            &template("s2-pool"),
            "--out",
            "bad",
            "--rival",
            path,
        ],
        "--rival-seat",
    );
    for game in ["jstris", "s1", "s2"] {
        let j = game == "jstris";
        if j && cfg!(feature = "attack") {
            continue;
        }
        if j {
            w.put(
                "trusted",
                &format!("#!/bin/sh\nexec \"{}\" tbp\n", env!("CARGO_BIN_EXE_aotaka")),
            );
        } else {
            w.put(
                "trusted",
                include_str!("../crates/protocol-tbp/tests/fixtures/rival.py"),
            );
        }
        fs::set_permissions(&program, fs::Permissions::from_mode(0o700)).unwrap();
        let template = template(&format!("{game}-pool"));
        for (i, seat) in ["left", "right"].into_iter().enumerate() {
            let out = format!("{game}-{seat}");
            let mut args = vec![
                "play",
                "--match-config",
                &template,
                "--seed",
                "42",
                "--out",
                &out,
                "--rival",
                path,
                "--rival-seat",
                seat,
            ];
            if j {
                args.extend(["--pps", "0.1", "--rival-window-ms", "10"]);
            } else {
                args.extend(["--pps", "3.75", "--frames", "16"]);
            }
            w.ok(&args);
            let manifest: Value =
                serde_json::from_slice(&fs::read(w.0.join(format!("{out}.config.json"))).unwrap())
                    .unwrap();
            let trace = &manifest["diagnostics"];
            assert_eq!(trace["rival"]["seat"], seat);
            assert_eq!(trace["rival"]["sha256"].as_str().unwrap().len(), 64);
            assert!(!manifest.to_string().contains(path));
            if j {
                assert!(trace[["right", "left"][i]].as_array().unwrap().len() > 1);
                assert!(trace.get(seat).is_none());
            } else {
                let record: Value =
                    serde_json::from_slice(&fs::read(w.0.join(out)).unwrap()).unwrap();
                assert_eq!(record["settings"]["styles"][i], "tbp");
                assert_eq!(record["decisions"][i]["selected_rank"], 1);
            }
        }
        fs::remove_file(&program).unwrap();
        for seat in ["left", "right"] {
            let out = format!("{game}-{seat}");
            if j {
                assert_eq!(w.value(&["frames", &out])["forfeit"], false);
            } else {
                w.ok(&[&format!("{game}-replay"), &out]);
            }
        }
    }
}
