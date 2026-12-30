use super::*;

fn query() -> Value {
    json!({"rules":"tetrio-s2","piece":"T","board":[0,0,0,0,0,0,0,0,0,0],
        "mode":"complete","max_frames":4})
}
fn goal(cells: Cells, spin: &str) -> Value {
    json!({"cells":cells,"spin":spin})
}

#[test]
fn changed_input_and_garbage_recover_only_revalidated_targets() {
    let mut q = query();
    q["prefix"] = json!("L");
    q["target"] = goal([(5, 0), (4, 1), (3, 0), (4, 0)], "none");
    let original = execute(&q).unwrap();
    assert_eq!(original["path"], "RH");
    assert_eq!(original["reason"], "target");
    q["before"] = q["board"].clone();
    q["board"] = json!([0, 1, 1, 1, 1, 1, 1, 1, 1, 1]);
    let shifted = execute(&q).unwrap();
    assert_eq!(shifted["rise"], 1);
    assert_eq!(shifted["reason"], "rise");
    assert_eq!(shifted["cells"], json!([[3, 1], [4, 1], [4, 2], [5, 1]]));
    q["board"][1] = json!(0);
    let changed = execute(&q).unwrap();
    assert_eq!(changed["rise"], Value::Null);
    assert_eq!(changed["matched"], false);
    assert_eq!(changed["reason"], "replan");
    q["board"] = q["before"].clone();
    q["target"]["spin"] = json!("full");
    assert_eq!(execute(&q).unwrap()["matched"], false);
}

#[test]
fn returning_a_clock_snapshot_preserves_das_fall_contact_and_kicks() {
    let mut q = query();
    q["handling"] = json!({"das":25,"arr":5,"dcd":12,"sdf":41,"lock_delay":6,"reset_limit":12});
    q["start_frame"] = json!(8187);
    q["enumerate"] = json!(true);
    for prefix in ["ll", "CS", "SC", "ACL", "S..", "S.C", "SRr"] {
        q["prefix"] = json!(prefix);
        let a = execute(&q).unwrap();
        q.as_object_mut().unwrap().remove("prefix");
        q["pose"] = a["pose"].clone();
        let b = execute(&q).unwrap();
        assert_eq!(a, b, "snapshot after {prefix}");
        q.as_object_mut().unwrap().remove("pose");
    }
    // A legal mid-flight pose need not be reachable from the current
    // spawn, for instance after a board update above the active piece.
    q["board"][4] = json!(1 << 21);
    q["pose"] = json!({"x":2,"y":1,"r":0,"frame":47,"fall":3,"lowest":1,"contact":0,"resets":0});
    assert!(!can_start(&q).unwrap());
    let report = execute(&q).unwrap();
    assert_eq!(report["pose"]["frame"], 47);
    assert_eq!(report["complete"], true);
}

#[test]
fn identical_cells_and_rotation_evidence_are_judged_per_season() {
    let mut q = query();
    q["piece"] = json!("L");
    q["board"] = json!([3, 0, 21, 29, 31, 31, 31, 15, 7, 15]);
    q["start_frame"] = json!(427);
    q["prefix"] = json!(format!("CLLLLSF{}FC", ".".repeat(48)));
    q["max_frames"] = json!(1);
    q["target"] = goal([(1, 0), (1, 1), (2, 1), (3, 1)], "mini");
    let s2 = execute(&q).unwrap();
    assert_eq!(s2["matched"], true);
    assert_eq!(s2["lines"], 2);
    assert_eq!(s2["spin"], "mini");
    q["rules"] = json!("tetrio-s1");
    q.as_object_mut().unwrap().remove("prefix");
    q["pose"] = s2["pose"].clone();
    let s1 = execute(&q).unwrap();
    assert_eq!(s1["cells"], s2["cells"]);
    assert_eq!(s1["matched"], false);
    assert_eq!(s1["spin"], "none");
}

#[test]
fn exhausted_search_keeps_a_verified_drop_and_rejects_bad_clocks() {
    let mut q = query();
    q["max_nodes"] = json!(0);
    for mode in ["fast", "complete", "auto"] {
        q["mode"] = json!(mode);
        let a = execute(&q).unwrap();
        assert_eq!(a["path"], "H");
        assert_eq!(a["nodes"], 0);
        assert_eq!(a["stop"], "max_nodes");
        assert_eq!(a["complete"], false);
    }
    q["max_nodes"] = json!(100);
    q["max_bytes"] = json!(0);
    let a = execute(&q).unwrap();
    assert_eq!(a["stop"], "snapshot_bytes");
    for (key, value) in [
        ("x", 127),
        ("r", 4),
        ("fall", 6_000_000),
        ("held", -1),
        ("contact", 301),
        ("rotation_resets", 255),
        ("frame", i64::from(u32::MAX)),
    ] {
        q["pose"] = a["pose"].clone();
        q["pose"][key] = json!(value);
        assert!(execute(&q).is_err(), "{key}");
    }
    q.as_object_mut().unwrap().remove("pose");
    q["prefix"] = json!("H");
    assert!(execute(&q).is_err());
    q["handling"] = json!({"allow_180":false});
    q["prefix"] = json!("F");
    assert!(execute(&q).is_err());
}

#[test]
fn complete_routes_distinguish_key_presses_and_elapsed_time() {
    let mut q = query();
    q["target"] = goal([(0, 0), (1, 0), (1, 1), (2, 0)], "none");
    q["handling"] = json!({"das":40,"arr":0});
    q["max_frames"] = json!(5);
    let fastest = execute(&q).unwrap();
    assert_eq!(fastest["frames"], 4);
    q["cost"] = json!("inputs");
    let taps = execute(&q).unwrap();
    assert_eq!(taps["inputs"], 2);
    assert_eq!(taps["path"], "llllH");
    assert_eq!(taps["cells"], fastest["cells"]);
    q["prefix"] = json!("ll");
    let held = execute(&q).unwrap();
    assert_eq!(held["path"], "llH");
    assert_eq!(held["inputs"], 1);
}

// Independent reference enumerates every string of 1..4 inputs through
// strict Flight replay. No state merging or route-search pruning.
#[test]
fn timed_enumeration_matches_every_short_string() {
    let mut q = query();
    q["enumerate"] = json!(true);
    let keys = b"HLRCAFSlr.";
    let mut checked = 0;
    for (gravity, sdf, board) in [
        (20_000, 41, [15, 27, 15, 11, 7, 5, 0, 1, 1, 3]),
        (900, 12, [0, 3, 0, 3, 0, 0, 1, 0, 1, 0]),
    ] {
        q["handling"] = json!({"fixed_gravity":gravity,"sdf":sdf,"lock_delay":2,
            "das":10,"arr":0,"reset_limit":4});
        q["board"] = json!(board);
        for piece in ["T", "S", "Z", "O", "L", "J", "I"] {
            q["piece"] = json!(piece);
            let f = field(&q["board"]).unwrap();
            let h = handling(&q).unwrap();
            let p = active(&q).unwrap();
            let mut reference = BTreeMap::new();
            for len in 1..=4 {
                for mut i in 0..10usize.pow(len) {
                    let mut path = String::new();
                    let mut prev = 0;
                    let mut inputs = 0;
                    let mut soft = 0;
                    for _ in 0..len {
                        let key = keys[i % 10];
                        i /= 10;
                        inputs += u32::from(key != b'.' && (key != prev || !b"lrS".contains(&key)));
                        soft += u32::from(key == b'S');
                        path.push(char::from(key));
                        prev = key;
                    }
                    checked += 1;
                    if let Some(mv) = f.replay_timed(p, &path, h, 0, false) {
                        let score = (len, inputs, soft);
                        let best = reference.entry((mv.cells, mv.lock.spin())).or_insert(score);
                        *best = (*best).min(score);
                    }
                }
            }
            let report = execute(&q).unwrap();
            assert_eq!(report["complete"], true);
            let rows = report["landings"].as_array().unwrap();
            assert_eq!(rows.len(), reference.len(), "{piece} {gravity}");
            for row in rows {
                let key = target(row).unwrap();
                let actual = (
                    integer(row, "frames", 0u32).unwrap(),
                    integer(row, "inputs", 0u32).unwrap(),
                    integer(row, "soft", 0u32).unwrap(),
                );
                assert_eq!(reference.remove(&key), Some(actual), "{piece} {row}");
            }
            assert!(reference.is_empty());
        }
    }
    assert_eq!(checked, 155_540);
}

#[test]
fn protect_next_spawn_and_replay_the_published_trace() {
    let mut q = query();
    q["board"][3] = json!((1 << 21) - 1);
    q["target"] = goal([(3, 21), (4, 21), (4, 22), (5, 21)], "none");
    let hit = execute(&q).unwrap();
    assert_eq!(hit["matched"], true);
    q["next_piece"] = json!("T");
    q["trace"] = json!(true);
    let saved = execute(&q).unwrap();
    assert_eq!(saved["matched"], false);
    assert_eq!(saved["next_safe"], true);
    assert_eq!(saved["reason"], "replan");
    let trace = saved["trace"].as_array().unwrap();
    assert_eq!(trace.last().unwrap()["locked"], true);
    assert_eq!(trace.last().unwrap()["pose"], saved["locked_pose"]);
    for step in &trace[..trace.len() - 1] {
        assert_eq!(step["locked"], false)
    }
    q["mode"] = json!("fast");
    q["max_nodes"] = json!(0);
    let blocked = execute(&q).unwrap();
    assert_eq!(blocked["next_safe"], false);
    assert_eq!(blocked["path"], "H");
}

#[test]
fn fast_and_complete_cost_smoke() {
    let mut q = query();
    q["max_frames"] = json!(5);
    q["target"] = goal([(0, 0), (1, 0), (1, 1), (2, 0)], "none");
    for mode in ["fast", "complete"] {
        q["mode"] = json!(mode);
        let sample = execute(&q).unwrap();
        let started = Instant::now();
        for _ in 0..100 {
            let r = execute(&q).unwrap();
            assert_eq!(r, sample);
            assert_eq!(r["matched"], true);
        }
        println!(
            "mode={mode}, calls=100, wall_us={}, nodes={}, bytes={}",
            started.elapsed().as_micros(),
            sample["nodes"],
            sample["snapshot_bytes"]
        );
    }
}
