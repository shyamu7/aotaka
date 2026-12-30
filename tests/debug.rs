//! Debugging is opt-in, separate from TBP stdout and safe to leave disabled.
#![cfg(unix)]
use serde_json::Value;
use std::{
    fs,
    io::Write,
    os::unix::fs::PermissionsExt,
    process::{Command, Stdio},
};

#[test]
fn diagnostic_session_bounds_untrusted_suggestions_and_never_clobbers() {
    let dir = std::env::temp_dir().join(format!("aotaka-journal-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let fake = dir.join("opponent");
    let log = dir.join("duel.jsonl");
    let bin = env!("CARGO_BIN_EXE_aotaka");
    fs::write(&fake,r#"#!/bin/sh
test -z "$AOTAKA_DEBUG_LOG" || exit 1
echo '{"type":"info","name":"untrusted-text"}'
while read -r line; do
  case "$line" in
    *rules*) echo '{"type":"ready"}' ;;
    *suggest*) echo '{"type":"suggestion","moves":[{"location":{"type":"untrusted-text"}},{},{},{},{},{},{},{},{}],"move_info":{"nodes":27}}' ;;
    *quit*) exit 0 ;;
  esac
done
"#).unwrap();
    fs::set_permissions(&fake, fs::Permissions::from_mode(0o700)).unwrap();
    let duel = Command::new(bin)
        .env("AOTAKA_DEBUG_LOG", &log)
        .arg("duel")
        .arg(&fake)
        .args(["42", "-", "1", "1"])
        .output()
        .unwrap();
    assert!(
        duel.status.success(),
        "{}",
        String::from_utf8_lossy(&duel.stderr)
    );
    let content = fs::read_to_string(&log).unwrap();
    assert!(!content.contains("untrusted-text"));
    let events: Vec<Value> = content
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    let kinds: Vec<_> = events
        .iter()
        .map(|r| r["event"].as_str().unwrap())
        .collect();
    assert_eq!(
        kinds,
        [
            "start",
            "child_launch",
            "child_ready",
            "invalid_suggestion",
            "child_exit",
            "stop"
        ]
    );
    for (index, row) in events.iter().enumerate() {
        assert_eq!(row["seq"], index);
    }
    let bad = &events[3]["data"];
    assert_eq!(bad["nodes"], 27);
    assert!(bad["root_visits"].is_null());
    assert_eq!(bad["rejected"], 9);
    assert_eq!(bad["candidates"].as_array().unwrap().len(), 8);
    assert!(
        !Command::new(bin)
            .arg("tbp")
            .env("AOTAKA_DEBUG_LOG", &log)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&log).unwrap(), content);
    let protocol = dir.join("protocol.jsonl");
    let mut bot = Command::new(bin)
        .arg("tbp")
        .env("AOTAKA_DEBUG_LOG", &protocol)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(
        bot.stdin.take().unwrap(),
        "{}",
        serde_json::json!({"type":"quit"})
    )
    .unwrap();
    let result = bot.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&result.stdout).unwrap()["type"],
        "info"
    );
    assert!(
        fs::read_to_string(protocol)
            .unwrap()
            .contains("\"message\":\"quit\"")
    );
    fs::remove_dir_all(dir).unwrap();
}
