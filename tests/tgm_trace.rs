#![cfg(not(target_arch = "wasm32"))]

use aotaka::{
    Board, Piece,
    tgm::{
        Config, Mode, Phase, Position, Style, Supply,
        trace::{Report, run, verify},
    },
};
use serde_json::{Value, json};

fn record(s: Position, seed: u64, limit: u32) -> (Report, Vec<u8>) {
    let mut bytes = vec![];
    let cfg = Config {
        nodes: 1,
        ..Default::default()
    };
    let report = run(s, seed, 3, cfg, limit, Some(&mut bytes)).unwrap();
    assert_eq!(verify(bytes.as_slice()).unwrap(), report);
    (report, bytes)
}

fn rows(bytes: &[u8]) -> Vec<Value> {
    std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect()
}

fn edited(bytes: &[u8], line: usize, edit: impl FnOnce(&mut Value)) -> String {
    let mut text: Vec<_> = std::str::from_utf8(bytes)
        .unwrap()
        .lines()
        .map(String::from)
        .collect();
    let mut value = serde_json::from_str(&text[line]).unwrap();
    edit(&mut value);
    text[line] = value.to_string();
    text.join("\n") + "\n"
}

#[test]
fn inspect_preserves_a_fragmented_header_and_payload() {
    use aotaka::tgm::trace::inspect;
    use std::io::{BufReader, Read};
    let bytes = b"{ \"seed\": 42, \"version\": \"tgm-versus-v1\" }\n{}\n";
    let (version, mut input) = inspect(BufReader::with_capacity(1, &bytes[..])).unwrap();
    assert_eq!(version, "tgm-versus-v1");
    let mut actual = Vec::new();
    input.read_to_end(&mut actual).unwrap();
    assert_eq!(actual, bytes);
    assert!(inspect(&bytes[..bytes.len() - 4]).is_err());
}

#[test]
fn roundtrip_tracks_only_new_locks_and_visible_supply() {
    for mode in [Mode::Shirase, Mode::TiMaster, Mode::AeMaster] {
        let mut s = Position::new(mode, Style::Ars, 0);
        s.locks = 7;
        let (r, bytes) = record(s.clone(), 42, 6);
        assert_eq!((r.locks, r.position.locks, r.truncated), (6, 13, 6));
        assert!(r.nodes >= 6);
        assert_eq!(r.latencies_us.len(), 6);
        assert_eq!(r.depths, [6, 0, 0, 0, 0, 0, 0]);
        let mut sorted = r.latencies_us.clone();
        sorted.sort_unstable();
        assert_eq!(
            (r.p50_us, r.p95_us, r.p99_us),
            (sorted[2], sorted[5], sorted[5])
        );
        assert!(
            serde_json::to_value(&r)
                .unwrap()
                .get("latencies_us")
                .is_none()
        );
        let trace = rows(&bytes);
        assert_eq!(trace.len(), 8);
        assert_eq!(trace[0]["version"], "tgm-trace-v1");
        assert_eq!(
            trace[1]["visible"],
            json!(Supply::new(&s, 42).visible(&s, 3))
        );
        let cfg = Config {
            nodes: 1,
            ..Default::default()
        };
        let plain = run(s, 42, 3, cfg, 6, None).unwrap();
        assert_eq!(plain.position, r.position);
    }
}

fn well(mode: Mode, level: u16) -> (Position, u64) {
    let mut s = Position::new(mode, Style::Srs, level);
    s.board = Board([15; 10]);
    s.board.0[5] = 0;
    let seed = (0..100)
        .find(|&n| Supply::new(&s, n).visible(&s, 0)[0].piece == Piece::I)
        .unwrap();
    (s, seed)
}

#[test]
fn sections_and_roll_kind_survive_the_final_phase_change() {
    let (s, seed) = well(Mode::Shirase, 99);
    let (r, _) = record(s, seed, 1);
    assert_eq!((r.quads, r.sections.len()), (1, 1));
    assert_eq!(
        (r.sections[0].level, r.sections[0].frames),
        (100, r.position.frames)
    );
    let (mut s, seed) = well(Mode::TiMaster, 998);
    s.ti.internal = 31;
    s.ti.cools = 9;
    s.ti.qualified = 31;
    s.ti.exam = Some(32);
    let (r, _) = record(s, seed, 1);
    assert_eq!(r.sections[0].level, 999);
    assert_eq!(r.roll_kind, Some(Phase::Invisible));
    assert!(!r.roll_survived);
    let mut s = r.position;
    s.roll = 3237;
    s.ti.roll_points = 440;
    let (r, _) = record(s, seed, 1);
    assert_eq!(r.roll_kind, Some(Phase::Invisible));
    assert!(r.roll_survived);
    assert_eq!(r.grade, "GM");
}

#[test]
fn a_short_scenario_cannot_rewind_to_a_fabricated_past() {
    let (s, seed) = well(Mode::AeMaster, 2599);
    let (r, bytes) = record(s, seed, 2);
    let trace = rows(&bytes);
    assert_eq!(r.position.phase, Phase::Rewind);
    assert_eq!(r.roll_kind, None);
    assert_eq!(trace[1]["rewind_from"], Value::Null);
    assert_eq!(r.sections[0].level, 2600);
    assert_eq!(json!(r)["start"], "Scenario");
}

#[test]
#[ignore = "full AE game and independent trace verification"]
fn rewind_restores_an_eligible_lock_and_discards_the_old_preview() {
    let s = Position::new(Mode::AeMaster, Style::Ars, 0);
    let mut bytes = Vec::new();
    let seed = 25;
    let r = run(
        s.clone(),
        seed,
        6,
        Config::default(),
        3000,
        Some(&mut bytes),
    )
    .unwrap();
    assert_eq!(verify(bytes.as_slice()).unwrap(), r);
    assert_eq!(json!(r)["start"], "Fresh");
    let trace = rows(&bytes);
    let i = trace
        .iter()
        .position(|row| row["rewind_from"].is_number())
        .unwrap();
    let cutoff = trace[i]["position"]["frames"].as_u64().unwrap() - 3900;
    let j = (1..i)
        .rfind(|&k| trace[k]["position"]["frames"].as_u64().unwrap() <= cutoff)
        .unwrap();
    assert_eq!(trace[i]["rewind_from"], trace[j]["position"]["frames"]);
    assert_eq!(trace[i]["position"]["board"], trace[j]["position"]["board"]);
    assert_eq!(trace[i]["position"]["level"], trace[j]["position"]["level"]);
    assert!(trace[i]["position"]["ae"]["finish_ice"].is_number());
    assert_eq!(r.roll_kind, Some(Phase::Encore));
    let mut old = Supply::new(&s, seed);
    for row in &trace[1..=i] {
        old.visible(&s, 6);
        old.advance(row["event"]["consumed"].as_u64().unwrap() as u8);
    }
    let encore: Position = serde_json::from_value(trace[i]["position"].clone()).unwrap();
    assert_ne!(trace[i + 1]["visible"], json!(old.visible(&encore, 6)));
}

#[test]
fn only_reaching_rounds_counts_as_a_successful_encore() {
    let (mut s, seed) = well(Mode::AeMaster, 2599);
    s.phase = Phase::Encore;
    s.ae.rewind_level = Some(1600);
    s.ae.finish_ice = Some(25);
    let (r, bytes) = record(s.clone(), seed, 1);
    assert_eq!(r.position.phase, Phase::Rounds);
    assert!(r.roll_survived);
    assert_eq!(
        r.position.rounds_estimate().unwrap().estimated,
        Some("King of Rounds")
    );
    let trace = rows(&bytes);
    let end = &trace.last().unwrap()["end"];
    assert_eq!(end["grade"], "GM Rounds");
    assert!(end.get("rounds_estimate").is_none());
    assert_eq!(end["position"]["ae"]["finish_ice"], 25);
    let mut tampered = trace[1].clone();
    tampered["position"]["ae"]["finish_ice"] = json!(24);
    let text = edited(&bytes, 1, |v| *v = tampered);
    assert!(
        verify(text.as_bytes())
            .unwrap_err()
            .contains("position or rewind mismatch")
    );

    s.roll = 3899;
    s.entry = 4;
    let (r, _) = record(s, seed, 1);
    assert_eq!(r.position.phase, Phase::Complete);
    assert_eq!(r.locks, 0);
    assert_eq!(r.decisions, 0);
    assert!(!r.roll_survived);
}

#[test]
fn true_top_out_and_forged_top_out_are_distinct() {
    let mut s = Position::new(Mode::Shirase, Style::Ars, 0);
    s.board.0[1..9].fill((1 << 21) - 1);
    let (r, _) = record(s, 42, 4);
    assert_eq!((r.locks, r.position.phase), (0, Phase::TopOut));
    assert_eq!(r.decisions, 1);
    assert_eq!(r.no_action_us, Some(r.p50_us));
    assert_eq!(r.latencies_us, [r.p50_us]);
    assert_eq!(r.depths, [0; 7]);
    let (_, bytes) = record(Position::new(Mode::Shirase, Style::Ars, 0), 42, 1);
    let altered = edited(&bytes, 1, |v| {
        v["action"] = Value::Null;
        v["event"] = Value::Null;
    });
    assert!(verify(altered.as_bytes()).unwrap_err().contains("top-out"));
}

#[test]
fn rejects_edits_at_the_first_bad_record_and_incomplete_or_extra_data() {
    let (_, bytes) = record(Position::new(Mode::Shirase, Style::Srs, 0), 7, 3);
    for (line, path, new) in [
        (0, "/version", json!("tgm-trace-v2")),
        (1, "/visible/0/turn", json!(3)),
        (1, "/action/path/inputs/0/x", json!(9)),
        (2, "/event/lock/active", json!(0)),
        (2, "/event/lines", json!(7)),
        (3, "/position/level", json!(888)),
        (4, "/end/locks", json!(0)),
    ] {
        let changed = edited(&bytes, line, |v| *v.pointer_mut(path).unwrap() = new);
        let err = verify(changed.as_bytes()).unwrap_err();
        assert!(
            err.contains(&format!("line {}", line + 1)),
            "{err} for {path}"
        );
    }
    let metadata = edited(&bytes, 0, |v| v["config"]["width"] = json!(61));
    assert!(verify(metadata.as_bytes()).is_err());
    for (i, _) in bytes.iter().enumerate().filter(|(_, c)| **c == b'\n') {
        assert!(verify(&bytes[..i]).is_err());
        if i + 1 < bytes.len() {
            assert!(verify(&bytes[..=i]).is_err());
        }
    }
    let mut extra = bytes;
    extra.push(b'\n');
    assert!(verify(extra.as_slice()).is_err());
}

#[test]
fn rejects_invalid_inputs_before_writing() {
    for (mode, previews) in [(Mode::Shiranui, 3), (Mode::Shirase, 4), (Mode::AeMaster, 7)] {
        let s = Position::new(mode, Style::Srs, 0);
        let mut out = vec![];
        assert!(run(s, 42, previews, Config::default(), 1, Some(&mut out)).is_err());
        assert!(out.is_empty());
    }
}

#[test]
fn a_short_writer_cannot_produce_a_successful_run() {
    let s = Position::new(Mode::Shirase, Style::Ars, 0);
    let mut bytes = [0; 16];
    assert!(run(s, 42, 3, Config::default(), 1, Some(&mut &mut bytes[..])).is_err());
    assert!(verify(bytes.as_slice()).is_err());
}

#[test]
fn roll_ends_before_an_impossible_next_spawn() {
    let mut s = Position::new(Mode::TiMaster, Style::Srs, 999);
    s.phase = Phase::Fading;
    s.entry = 6;
    s.roll = 3237;
    s.board.0[3..7].fill((1 << 20) - 1);
    let (r, _) = record(s, 1, 1);
    assert_eq!(
        (r.position.phase, r.position.roll, r.locks),
        (Phase::Complete, 3238, 0)
    );
    assert!(r.roll_survived);
}

#[test]
fn pending_minos_freeze_at_the_end_of_the_last_entrance_delay() {
    let mut s = Position::new(Mode::AeMaster, Style::Srs, 1500);
    s.phase = Phase::Encore;
    s.ae.rewind_level = Some(1500);
    s.roll = 3899;
    s.entry = 12;
    s.frames = 30000;
    s.board.0[0] = 1;
    s.ae.pending.push(aotaka::tgm::Batch {
        at: 30001,
        cells: [0, 255, 255, 255],
    });
    let (r, _) = record(s, 123, 1);
    assert_eq!(r.position.ae.ice.0[0], 1);
    r.position.validate().unwrap();
}
