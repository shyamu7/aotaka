use super::*;
use std::collections::{HashMap, VecDeque};

fn sample(piece: Piece, board: Board) -> Value {
    json!({"rules":"jstris","piece":format!("{piece:?}"),"board":board.0})
}

#[test]
fn reroutes_after_an_actual_shift_or_anchored_observation() {
    let mut v = sample(Piece::T, Board::default());
    v["prefix"] = json!("L");
    v["target"] = outcome(&replay(&Board::default(), Piece::T, "H").unwrap());
    v["trace"] = json!(true);
    let a = execute(&v).unwrap();
    assert_eq!(a["pose"]["x"], 3);
    assert_eq!(a["path"], "RH");
    assert_eq!(a["trace"][0]["pose"]["x"], 4);
    assert_eq!(a["trace"][1]["pose"], a["locked_pose"]);
    assert_eq!(a["optimal"], true);
    v["pose"] = json!({"x":6,"y":5,"r":0});
    let b = execute(&v).unwrap();
    assert_eq!(b["pose_mismatch"], true);
    assert_eq!(b["path"], "LLH");
    v["max_nodes"] = json!(0);
    let c = execute(&v).unwrap();
    assert_eq!(c["path"], "H");
    assert_eq!(c["nodes"], 0);
    assert_eq!(c["stop"], "max_nodes");
    assert_eq!(c["matched"], false);
    assert_eq!(c["reason"], "hard_drop");
    assert_eq!(c["verified"], true);
    assert_eq!(c["complete"], false);
}

#[test]
fn cost_priority_changes_the_route_not_the_tuck() {
    let b = Board([3, 3, 3, 3, 3, 0, 0, 8, 3, 3]);
    let mut v = sample(Piece::O, b);
    v["target"] = json!({"cells":[[6,0],[7,1],[7,0],[6,1]],"spin":"none"});
    for (cost, drops, stops) in [("inputs", 19, 1), ("soft", 19, 1), ("segments", 20, 0)] {
        v["cost"] = json!(cost);
        let out = execute(&v).unwrap();
        assert_eq!(out["path"], format!("R{}RH", "D".repeat(drops)));
        assert_eq!(out["metrics"]["soft"], drops);
        assert_eq!(out["metrics"]["stops"], stops);
        assert_eq!(out["matched"], true)
    }
    v["prefix"] = json!(format!("R{}", "D".repeat(17)));
    let out = execute(&v).unwrap();
    assert_eq!(out["path"], "DDDRH");
    assert_eq!(out["metrics"]["sections"], 0);
}

#[test]
fn retain_rotation_evidence_only_when_verified_by_prefix() {
    let b = Board([0, 0, 0, 5, 0, 1, 0, 0, 0, 0]);
    let mut v = sample(Piece::T, b);
    let prefix = format!("C{}C", "D".repeat(19));
    v["prefix"] = json!(prefix);
    v["target"] = outcome(&replay(&b, Piece::T, &format!("{prefix}H")).unwrap());
    v["max_nodes"] = json!(0);
    let witnessed = execute(&v).unwrap();
    assert_eq!(witnessed["spin"], "full");
    assert_eq!(witnessed["matched"], true);
    v["pose"] = witnessed["pose"].clone();
    v["prefix"] = json!("");
    let blind = execute(&v).unwrap();
    assert_eq!(blind["spin"], "none");
    assert_eq!(blind["matched"], false);
    assert_eq!(blind["cells"], witnessed["cells"]);
}

#[test]
fn only_equivalent_garbage_rise_shifts_the_old_goal() {
    let b = Board([0, 0, 0, 0, 0, 0, 0, 0, 1, 1]);
    let mut v = sample(Piece::O, b);
    let mut now = b;
    assert!(!now.rise(1, 2));
    assert!(!now.rise(1, 9));
    v["before"] = json!(b.0);
    v["board"] = json!(now.0);
    v["target"] = outcome(&replay(&b, Piece::O, "H").unwrap());
    let translated = execute(&v).unwrap();
    assert_eq!(translated["reason"], "rise");
    assert_eq!(translated["cells"], json!([[4, 2], [4, 3], [5, 2], [5, 3]]));
    assert_eq!(translated["rise"], 2);
    now.0[7] |= 4;
    v["board"] = json!(now.0);
    let replanned = execute(&v).unwrap();
    assert!(replanned["rise"].is_null());
    assert_eq!(replanned["matched"], false);
    assert_eq!(replanned["reason"], "replan");
    assert!(replay(&now, Piece::O, replanned["path"].as_str().unwrap()).is_some());
}

#[test]
fn verified_next_spawn_can_veto_a_reachable_goal() {
    let b = Board([0, 0, 0, 0, 1 << 19, 1 << 19, 0, 0, 0, 0]);
    let mut v = sample(Piece::O, b);
    v["target"] = outcome(&replay(&b, Piece::O, "H").unwrap());
    v["cost"] = json!("segments");
    assert_eq!(execute(&v).unwrap()["matched"], true);
    v["next_piece"] = json!("T");
    let r = execute(&v).unwrap();
    assert_eq!(r["matched"], false);
    assert_eq!(r["next_safe"], true);
}

#[test]
fn reject_invalid_request_and_keep_the_enabled_rotation_profile() {
    let mut v = sample(Piece::I, Board::default());
    for (key, val) in [
        ("board", json!([0, 0, 0, 0, 0, 0, 0, 0, 0, 1u64 << 40])),
        ("pose", json!({"r":1,"x":9,"y":0})),
        ("pose", json!({"r":4,"x":2,"y":0})),
        ("prefix", json!("F")),
        ("prefix", json!("S")),
        ("prefix", json!("H")),
        ("max_nodes", json!(-1)),
        ("cost", json!("oops")),
        ("mode", json!("none")),
        (
            "target",
            json!({"cells":[[0,0],[0,0],[2,0],[3,0]],"spin":"none"}),
        ),
    ] {
        let mut bad = v.clone();
        bad[key] = val;
        assert!(execute(&bad).is_err(), "{bad}")
    }
    v["prefix"] = json!("F");
    v["allow_180"] = json!(true);
    assert_eq!(execute(&v).unwrap()["pose"]["r"], 2);
    v["prefix"] = json!("");
    for pose in [json!({"x":-1,"y":20,"r":1}), json!({"x":4,"y":40,"r":2})] {
        v["pose"] = pose;
        assert_eq!(execute(&v).unwrap()["verified"], true);
    }
}

// Deliberately slower label-correcting oracle. Use individual-cell collision,
// no bit jumps or dominance across incoming kick evidence.
fn reference(t: &Task) -> BTreeMap<Lock, Cost> {
    let mut result = BTreeMap::new();
    let root = (t.start.pose, t.start.kick, t.start.dropping);
    let mut labels = HashMap::from([(root, [0u16; 4])]);
    let mut queue = VecDeque::from([root]);
    while let Some(state @ (p, kick, dropping)) = queue.pop_front() {
        let cost = labels[&state];
        let fits = |p| fits_cells(&t.now, &t.forms, p);
        let mut landed = p;
        while fits(landed.offset(0, -1)) {
            landed.y -= 1
        }
        let spin = classify(&t.now, t.piece, landed, if landed == p { kick } else { 0 });
        let entry = result
            .entry((cells(&t.forms, landed), spin))
            .or_insert([u16::MAX; 4]);
        *entry = (*entry).min(cost);
        for &key in t.rotations.actions() {
            let Some((pose, test)) = step(t.piece, p, key, fits) else {
                continue;
            };
            let down = key == b'D';
            let extra = match t.priority {
                Priority::Inputs => [1, 0, 0, 0],
                Priority::Soft => [
                    down as u16,
                    (!down) as u16,
                    (!down && dropping && p.y != landed.y) as u16,
                    (down && !dropping) as u16,
                ],
                Priority::Segments => [
                    (!down && dropping && p.y != landed.y) as u16,
                    (down && !dropping) as u16,
                    (!down) as u16,
                    down as u16,
                ],
            };
            let next = std::array::from_fn(|i| cost[i] + extra[i]);
            let state = (pose, spin_kick(key, test), down);
            let prev = labels.entry(state).or_insert([u16::MAX; 4]);
            if next < *prev {
                *prev = next;
                queue.push_back(state)
            }
        }
    }
    result
}

#[test]
fn all_optimal_witnesses_agree_with_cell_search_and_bit_frontier() {
    use Piece::*;
    let cases = [
        (O, Board([3, 3, 3, 3, 3, 0, 0, 8, 3, 3])),
        (T, Board([3, 3, 3, 7, 16, 17, 3, 3, 3, 3])),
        (
            T,
            Board([511, 1016, 511, 383, 127, 3199, 2047, 391, 1023, 4095]),
        ),
        (
            I,
            Board([1023, 527, 240, 255, 255, 1023, 1023, 255, 255, 255]),
        ),
        (J, Board([0, 0, 0, 0, 3, 6, 0, 0, 0, 0])),
        (S, Board::default()),
        (Z, Board::default()),
        (L, Board::default()),
    ];
    for (piece, board) in cases {
        for allow in [false, true] {
            let mut req = sample(piece, board);
            req["mode"] = json!("complete");
            req["allow_180"] = json!(allow);
            req["enumerate"] = json!(true);
            let t = Task::parse(&req).unwrap();
            let mut deep = BTreeSet::new();
            t.rotations.for_each_lock(&board, piece, |c, s| {
                deep.insert((c, s));
            });
            for cost in ["inputs", "soft", "segments"] {
                req["cost"] = json!(cost);
                let t = Task::parse(&req).unwrap();
                let batch = t.search();
                let mut got = BTreeMap::new();
                for m in &batch.routes {
                    let (_, cost, _) = t.verify(m, false).unwrap();
                    assert!(
                        got.insert((m.cells, m.spin), t.priority.order(cost))
                            .is_none()
                    );
                }
                assert_eq!(got.keys().copied().collect::<BTreeSet<_>>(), deep);
                assert_eq!(got, reference(&t), "{board:?} {piece:?} {allow} {cost}");
            }
        }
    }
}
