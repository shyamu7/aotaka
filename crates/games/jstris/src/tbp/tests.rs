use super::*;
use Piece::*;
use tetrisbot_protocol_tbp::ORIENTATIONS;

fn start() -> Value {
    let rows = vec![vec![Value::Null; 10]; 40];
    json!({"type":"start","queue":["T","I","J","L","O","S"],"hold":null,"back_to_back":false,"combo":0,"board":rows})
}

#[test]
fn true_rotation_centers() {
    let b = Board::default();
    for (p, centers) in [
        (I, [(1, 0), (0, 2), (2, 0), (0, 1)]),
        (O, [(0, 0), (0, 1), (1, 1), (1, 0)]),
    ] {
        for (r, (x, y)) in centers.into_iter().enumerate() {
            let v = json!({"spin":"none","location":{"type":format!("{p:?}"),"x":x,"y":y,"orientation":ORIENTATIONS[r]}});
            let (swap, mv) = legal_move(&v, &b, &[p], None, moves::Rotations::Quarter).unwrap();
            assert!(!swap);
            assert_eq!(
                mv.cells,
                match p {
                    O => [(0, 0), (0, 1), (1, 0), (1, 1)],
                    _ if r % 2 == 0 => [(0, 0), (1, 0), (2, 0), (3, 0)],
                    _ => [(0, 0), (0, 1), (0, 2), (0, 3)],
                }
            );
        }
    }
}

#[test]
fn legal_roundtrip_and_reject_invalid() {
    let mut b = Board::default();
    b.0[3] = 2;
    b.0[5] = 2;
    for p in [I, O, T, S, Z, J, L] {
        for mv in moves::generate(&b, p) {
            let value = encode(p, &mv);
            assert_eq!(
                decode(&value, &b, &[p], None),
                Some(format!("P{}", mv.path))
            );
        }
    }
    let mut value = encode(I, &moves::replay(&b, I, "H").unwrap());
    assert!(decode(&value, &b, &[O, T], None).is_none());
    assert!(decode(&value, &b, &[O, I], Some(T)).is_none());
    value["spin"] = json!("full");
    assert!(decode(&value, &b, &[I], None).is_none());
    value["location"]["x"] = json!(u64::MAX);
    assert!(decode(&value, &b, &[I], None).is_none());
}

#[test]
#[cfg(not(feature = "attack"))]
fn held_flip_play_uses_the_latest_suggestion_rules() {
    let mut v = start();
    v["hold"] = json!("J");
    v["queue"] = json!(["O", "Z", "I", "J", "T", "O"]);
    v["combo"] = json!(1);
    v["back_to_back"] = json!(true);
    v["tm_period_ms"] = json!(200);
    for (x, col) in [63, 63, 63, 63, 159, 511, 511, 416, 511, 1023]
        .into_iter()
        .enumerate()
    {
        for y in 0..10 {
            if col & (1 << y) != 0 {
                v["board"][y][x] = json!("G");
            }
        }
    }
    let mut s = Session::default();
    let flip = json!({"type":"suggest","tm_style":"spin-180"});
    s.handle(&v);
    let answer = s.handle(&flip).unwrap();
    let m = &answer["moves"][0];
    assert_eq!(
        m,
        &json!({"spin":"none","location":{"type":"J","x":3,"y":6,"orientation":"south"}})
    );
    assert_eq!(answer["move_info"]["inputs"], "SLLDDDDDDDDDDDDDDRFH");
    assert_eq!(answer["move_info"]["requires_180"], true);
    assert_eq!(answer["move_info"]["quarter_same_cells"], false);
    let pos = s.state.as_ref().unwrap();
    assert!(decode(m, &pos.board, &pos.queue, pos.held).is_none());
    let play = json!({"type":"play","move":m});
    s.handle(&play);
    let pos = s.state.as_ref().unwrap();
    assert_eq!(pos.held, Some(O));
    assert_eq!(pos.queue, [Z, I, J, T, O]);
    assert_eq!(pos.chain.streak, 2);
    assert!(!pos.chain.b2b);
    assert_eq!(s.suggested_rotations, moves::Rotations::Quarter);
    for overwrite in [&v, &json!({"type":"suggest","tm_style":"spin"})] {
        s.handle(&v);
        s.handle(&flip);
        s.handle(overwrite);
        s.handle(&play);
        assert!(s.state.is_none());
    }
}

#[test]
fn advance_explicit_hold_moves() {
    let mut s = Position::start(&start()).unwrap();
    for (p, n, held) in [(I, 4, Some(T)), (T, 3, Some(J)), (L, 2, Some(J))] {
        let v = encode(p, &moves::replay(&s.board, p, "H").unwrap());
        s.play(&v, moves::Rotations::Quarter).unwrap();
        assert_eq!(s.queue.len(), n);
        assert_eq!(s.held, held);
    }
    let mut s = Position::start(&start()).unwrap();
    s.queue[1] = T;
    s.play(
        &encode(T, &moves::replay(&s.board, T, "H").unwrap()),
        moves::Rotations::Quarter,
    )
    .unwrap();
    assert_eq!(s.queue.len(), 5);
    assert!(s.held.is_none());
}

#[test]
fn stream_handshake_reset_and_recovery() {
    let mut v = start();
    let first = encode(I, &moves::replay(&Board::default(), I, "LLH").unwrap());
    let mut messages = vec![
        json!({"type":"rules"}),
        v.clone(),
        json!({"type":"play","move":first}),
        json!({"type":"new_piece","piece":"Z"}),
        json!({"type":"new_piece","piece":"T"}),
        json!({"type":"unknown"}),
        json!({"type":"suggest"}),
        json!({"type":"stop"}),
    ];
    v["board"][20][4] = json!("G");
    messages.extend([
        v,
        json!({"type":"suggest"}),
        start(),
        json!({"type":"suggest"}),
        json!({"type":"quit"}),
        json!({"type":"rules"}),
    ]);
    let stream = messages
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = vec![];
    run(stream.as_bytes(), &mut out, Default::default()).unwrap();
    let replies: Vec<Value> = std::str::from_utf8(&out)
        .unwrap()
        .lines()
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["type"], "info");
    assert_eq!(replies[1]["type"], "ready");
    assert_eq!(replies[2]["type"], "suggestion");
    assert!(matches!(
        replies[2]["moves"][0]["location"]["type"].as_str(),
        Some("J" | "T")
    ));
    assert_eq!(replies[3]["moves"], json!([]));
    assert!(matches!(
        replies[4]["moves"][0]["location"]["type"].as_str(),
        Some("T" | "I")
    ));
}

#[test]
fn bag_is_after_preview_and_resets_on_resync() {
    let mut s = Session::default();
    let mut v = start();
    v["randomizer"] = json!({"type":"seven_bag","bag_state":["Z","T"]});
    s.handle(&v);
    let forced = |s: &Session| s.state.as_ref().unwrap().bag.forced();
    assert_eq!(forced(&s), None);
    s.handle(&json!({"type":"rules","randomizer":"seven_bag"}));
    s.handle(&v);
    s.handle(&json!({"type":"new_piece","piece":"T"}));
    assert_eq!(forced(&s), Some(Z));
    s.handle(&json!({"type":"new_piece","piece":"Z"}));
    assert_eq!(forced(&s), None);
    v["randomizer"]["bag_state"] = json!(["Z"]);
    s.handle(&v);
    assert_eq!(forced(&s), Some(Z));
    s.handle(&start());
    assert_eq!(forced(&s), None);
    v["randomizer"]["bag_state"] = json!(["T", "T"]);
    s.handle(&v);
    assert_eq!(forced(&s), None);
    v["randomizer"]["bag_state"] = json!(["S"]);
    s.handle(&v);
    assert_eq!(forced(&s), None);
    v["queue"] = json!(["T", "I", "J", "L", "O", "O"]);
    s.handle(&v);
    assert_eq!(forced(&s), None);
    // Duplicate pieces on different sides of a bag boundary are fine.
    v["randomizer"]["bag_state"] = json!(["I", "J", "L", "S", "T", "Z"]);
    s.handle(&v);
    assert_eq!(s.state.as_ref().unwrap().bag.draws().count(), 6);
}

#[test]
fn large_valid_fifo_preserves_the_clock_and_both_public_views() {
    let mut game = start();
    game["tm_period_ms"] = json!(1);
    game["tm_due"] = json!(150);
    game["tm_packets"] = json!(vec![3; 50]);
    game["tm_delayed"] = json!(vec![[2, 300]; 150]);
    let mut enemy = game.clone();
    enemy["tm_period_ms"] = json!(180000);
    enemy["tm_next_ms"] = json!(179999);
    game["tm_enemy"] = enemy;
    let mut s = Session::default();
    s.handle(&game);
    assert_eq!(s.enemy_offset, Some(179999));
    let (me, enemy) = s.observation.unwrap();
    let enemy = enemy.unwrap();
    assert_eq!((me.due(), me.delayed.len()), (150, 150));
    assert_eq!((enemy.due(), enemy.delayed.len()), (150, 78));
    game["tm_enemy"]["tm_packets"] = json!([150]);
    let mut s = Session::default();
    s.handle(&game);
    assert!(s.enemy_offset.is_none());
}

#[test]
fn due_is_scoped_to_one_suggestion() {
    let mut session = Session::default();
    session.handle(&start());
    let plain = json!({"type":"suggest"});
    let initial = session.handle(&plain).unwrap();
    let under_pressure = session
        .handle(&json!({"type":"suggest","tm_due":99}))
        .unwrap();
    assert_eq!(
        under_pressure,
        session
            .state
            .as_ref()
            .unwrap()
            .suggestion(session.weights, 40)
            .unwrap()
    );
    assert_ne!(initial, under_pressure);
    assert_eq!(initial, session.handle(&plain).unwrap());
}

#[test]
fn opt_in_planner_respects_bag_and_session_boundaries() {
    let mut s = Session::default();
    let mut v = start();
    v["hold"] = json!("J");
    v["randomizer"] = json!({"type":"seven_bag","bag_state":["Z"]});
    v["board"][6][1] = json!("G");
    s.handle(&json!({"type":"rules","randomizer":"seven_bag"}));
    s.handle(&v);
    let msg = json!({"type":"suggest","tm_style":"bag"});
    let first = s.handle(&msg).unwrap();
    assert_eq!(first, s.handle(&msg).unwrap());
    assert_eq!(first["moves"].as_array().unwrap().len(), 1);
    if !cfg!(feature = "attack") {
        assert_eq!(first["move_info"]["depth"], 7);
    }
    let due = json!({"type":"suggest","tm_style":"rescue","tm_due":5});
    let mut bad = due.clone();
    bad["tm_packets"] = json!([2, 2]);
    assert_eq!(s.handle(&due), s.handle(&bad));
    s.handle(&json!({"type":"stop"}));
    assert!(s.planner.is_none());
    s.handle(&start());
    assert_eq!(
        s.handle(&json!({"type":"suggest"})),
        s.state.as_ref().unwrap().suggestion(s.weights, 0)
    );
}

#[test]
fn spin_suggestions_reset_and_short_previews_use_plain_search() {
    let mut s = Session::default();
    let mut v = start();
    v["hold"] = json!("T");
    v["queue"] = json!(["T", "S", "I", "L", "Z", "J"]);
    let msg = json!({"type":"suggest","tm_style":"spin"});
    s.handle(&v);
    let first = s.handle(&msg).unwrap();
    if cfg!(feature = "attack") {
        assert_eq!(first["move_info"]["power"], true);
        assert_eq!(first["move_info"]["fallback"], "attack");
        assert!(first["move_info"].get("spin").is_none());
    } else {
        assert_eq!(first["move_info"]["spin"], true);
    }
    assert!(first["move_info"]["tactics"].is_object());
    assert_eq!(first, s.handle(&msg).unwrap());
    s.handle(&json!({"type":"stop"}));
    assert!(s.planner.is_none());
    v["queue"] = json!(["O", "J", "T"]);
    s.handle(&v);
    assert_eq!(
        s.handle(&msg),
        s.state.as_ref().unwrap().suggestion(s.weights, 0)
    );
    assert!(s.planner.is_none());
}

#[test]
fn period_is_per_game_and_observations_do_not_change_it() {
    let mut s = Session {
        base_cadence: Some(2000.into()),
        ..Default::default()
    };
    let mut game = start();
    game["tm_period_ms"] = json!(200);
    s.handle(&game);
    s.handle(&json!({"type":"tm_update","tm_period_ms":1,"tm_due":5,"tm_packets":[3,2],"tm_delayed":[[1,300]],"tm_enemy":start()}));
    let (me, enemy) = s.observation.as_ref().unwrap();
    assert_eq!(me.cadence.rounded(), 200);
    assert_eq!(me.packets, vec![3, 2]);
    assert_eq!(me.delayed, vec![(1, 300)]);
    assert_eq!(enemy.as_ref().unwrap().cadence.rounded(), 200);
    s.handle(&start());
    let (me, enemy) = s.observation.as_ref().unwrap();
    assert_eq!(me.cadence.rounded(), 2000);
    assert!(me.packets.is_empty() && me.delayed.is_empty() && enemy.is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn background_progress_and_stop() {
    use std::time::{Duration, Instant};
    let mut s = Session {
        worker: Some(ponder::Worker::new(Default::default(), 2).unwrap()),
        base_cadence: Some(3000.into()),
        ..Default::default()
    };
    s.handle(&start());
    let end = Instant::now() + Duration::from_secs(4);
    while s
        .worker
        .as_ref()
        .unwrap()
        .latest()
        .is_none_or(|a| a.visits < 64)
    {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    }
    let r = s.handle(&json!({"type":"suggest"})).unwrap();
    assert!(r["move_info"]["visits"].as_u64().unwrap() >= 64);
    assert!(decode(&r["moves"][0], &Board::default(), &[T, I, J, L, O, S], None).is_some());
    s.handle(&json!({"type":"play","move":r["moves"][0]}));
    assert!(s.worker.as_ref().unwrap().latest().is_none());
    s.handle(&start());
    s.handle(&json!({"type":"stop"}));
    assert!(s.worker.as_ref().unwrap().latest().is_none());
    assert_eq!(
        s.handle(&json!({"type":"suggest"})).unwrap()["moves"],
        json!([])
    );
}

#[test]
#[cfg(not(feature = "attack"))]
fn pc_styles_replay_a_hold_finish_under_pressure() {
    let mut v = start();
    v["hold"] = json!("I");
    v["combo"] = json!(7);
    for y in 0..4 {
        for x in 0..9 {
            v["board"][y][x] = json!("G");
        }
    }
    let mut s = Session::default();
    s.handle(&v);
    for name in ["pc", "tempo", "tactics", "spin"] {
        let reply = s
            .handle(&json!({"type":"suggest","tm_style":name,"tm_due":9}))
            .unwrap();
        if matches!(name, "tactics" | "spin") {
            assert!(reply["move_info"]["depth"].as_u64().unwrap() > 1);
        } else {
            assert_eq!(reply["move_info"]["depth"], 1);
        }
        let pos = s.state.as_ref().unwrap();
        let (hold, mv) = legal_move(
            &reply["moves"][0],
            &pos.board,
            &pos.queue,
            pos.held,
            moves::Rotations::Quarter,
        )
        .unwrap();
        assert!(hold);
        let mut board = pos.board;
        assert_eq!(board.judge(&mv), Ok(4));
        assert_eq!(board, Board::default());
    }
}

#[test]
#[cfg(not(feature = "attack"))]
fn spin_workers_split_only_root_moves_and_clear_overrides() {
    let mut s = Session::default();
    let mut v = start();
    v["hold"] = json!("L");
    v["board"][0][4] = json!("G");
    v["queue"] = json!(["T", "S", "I", "L", "Z", "J"]);
    s.handle(&v);
    let req = json!({"type":"suggest","tm_style":"spin","tm_max":true,"tm_partition":[0,1,256]});
    let baseline = s.handle(&req).unwrap();
    assert_eq!(baseline["move_info"]["forecast_depth"], 1);
    let mut seen = Vec::new();
    for i in 0..4 {
        let mut part = req.clone();
        part["tm_partition"] = json!([i, 4, 256]);
        let reply = s.handle(&part).unwrap();
        let info = &reply["move_info"];
        assert!(info["score"].is_i64());
        assert_eq!(info["width"], 256);
        assert_eq!(info["depth"], 6);
        assert_eq!(info["bag_known"], false);
        let mv = &reply["moves"][0];
        let pos = s.state.as_ref().unwrap();
        assert!(
            legal_move(
                mv,
                &pos.board,
                &pos.queue,
                pos.held,
                moves::Rotations::Quarter
            )
            .is_some()
        );
        assert!(!seen.contains(mv));
        seen.push(mv.clone());
    }
    for bad in [
        json!([0, 0, 512]),
        json!([1, 1, 256]),
        json!([0, 8, 256]),
        json!([0, 1, 90000]),
    ] {
        let mut msg = req.clone();
        msg["tm_partition"] = bad;
        let reply = s.handle(&msg).unwrap();
        assert!(reply["move_info"]["score"].is_null());
        assert_eq!(reply["move_info"]["width"], 256);
    }
    assert_eq!(baseline, s.handle(&req).unwrap());
    let reply = s
        .handle(&json!({"type":"suggest","tm_style":"spin"}))
        .unwrap();
    assert!(reply["move_info"]["width"].is_null());
    assert!(reply["move_info"]["score"].is_null());
}

#[test]
fn fractional_start_keeps_its_phase_across_suggest_and_play() {
    let mut game = start();
    game["tm_interval_ns"] = json!(333333333);
    game["tm_lock_index"] = json!(2);
    game["tm_period_ms"] = json!(333);
    let mut s = Session::default();
    s.handle(&game);
    assert_eq!(s.cadence.unwrap().elapsed(1), 333);
    assert_eq!(s.locks, 1);
    let reply = s.handle(&json!({"type":"suggest"})).unwrap();
    let again = s.handle(&json!({"type":"suggest"})).unwrap();
    assert_eq!(reply["moves"], again["moves"]);
    s.handle(&json!({"type":"play","move":reply["moves"][0]}));
    assert!(s.state.is_some());
    assert_eq!(s.cadence, Cadence::at(333333333, 3));
    s.handle(&json!({"type":"tm_update","tm_period_ms":500}));
    assert_eq!(s.cadence, Cadence::at(333333333, 3));
    s.handle(&start());
    assert!(s.cadence.is_none());
}

#[test]
fn enemy_refresh_preserves_known_packets_only_on_the_same_lock() {
    let mut s = Session::default();
    let mut game = start();
    game["tm_due"] = json!(4);
    game["tm_packets"] = json!([1, 3]);
    game["tm_delayed"] = json!([[2, 300]]);
    s.handle(&game);
    assert!(s.observed_meter);
    let mut refresh = json!({"type":"suggest","tm_enemy":start()});
    let (me, _) = s.views(&refresh).unwrap();
    assert_eq!(me.packets, [1, 3]);
    assert_eq!(me.delayed, [(2, 300)]);
    refresh["type"] = json!("tm_update");
    s.handle(&refresh);
    assert!(!s.observed_meter);
    let (me, _) = s.observation.as_ref().unwrap();
    assert_eq!(me.packets, [1, 3]);
    assert_eq!(me.delayed, [(2, 300)]);
    let mut restart = start();
    restart["tm_enemy"] = start();
    s.handle(&restart);
    let (me, _) = s.observation.as_ref().unwrap();
    assert!(me.packets.is_empty() && me.delayed.is_empty());
    assert!(!s.observed_meter);
}

#[cfg(not(feature = "attack"))]
#[test]
fn cover_requires_a_complete_meter_on_the_same_snapshot() {
    let mut s = Session::default();
    let mut game = start();
    game["tm_period_ms"] = json!(500);
    game["tm_due"] = json!(0);
    game["tm_delayed"] = json!([]);
    let request = json!({"type":"suggest","tm_style":"spin-180-cover"});
    let fallback = |s: &mut Session, msg: &Value| {
        s.handle(msg).unwrap()["move_info"]["fallback"] == "unknown_meter"
    };
    s.handle(&game);
    assert!(!fallback(&mut s, &request));
    let mut partial = request.clone();
    partial["tm_enemy"] = start();
    assert!(fallback(&mut s, &partial));
    // An ad hoc suggestion does not replace the stored snapshot.
    assert!(!fallback(&mut s, &request));
    for (key, value) in [
        ("tm_delayed", json!([[5, 0]])),
        ("tm_delayed", Value::Null),
        ("tm_packets", json!([4])),
        ("tm_due", Value::Null),
    ] {
        let mut bad = game.clone();
        bad[key] = value;
        s.handle(&bad);
        assert!(fallback(&mut s, &request));
    }
    partial["tm_due"] = json!(0);
    partial["tm_delayed"] = json!([]);
    assert!(!fallback(&mut s, &partial));
}

#[cfg(not(feature = "attack"))]
#[test]
fn only_the_opponents_explicit_permission_expands_a_pc_witness() {
    let mut game = start();
    game["tm_period_ms"] = json!(308);
    game["tm_180"] = json!(true);
    let mut foe = json!({
        "queue":["J","S","L","Z","I","T"],"hold":"L","back_to_back":true,"combo":0,
        "board":game["board"],"tm_period_ms":308,"tm_interval_ns":307692308,
        "tm_lock_index":13,"tm_next_ms":0,"tm_due":0,"tm_packets":[],"tm_delayed":[]
    });
    for (x, col) in [15, 15, 7, 1, 15, 14, 2, 3, 7, 7].into_iter().enumerate() {
        for y in 0..4 {
            if col & (1 << y) != 0 {
                foe["board"][y][x] = json!("G");
            }
        }
    }
    game["tm_enemy"] = foe.clone();
    let mut s = Session::default();
    s.handle(&game);
    let request = json!({"type":"suggest","tm_style":"pc-guard"});
    let alert = |s: &mut Session| s.handle(&request).unwrap()["move_info"]["pc_alert"].clone();
    let ordinary = alert(&mut s);
    assert_eq!(ordinary["target"], 3);
    assert_eq!(ordinary["checked"], true);
    assert!(ordinary["sends"].is_null());
    assert_eq!(ordinary["active"], false);
    for permission in [
        json!(true),
        json!(1),
        json!("true"),
        json!(false),
        Value::Null,
    ] {
        foe["tm_180"] = permission.clone();
        s.handle(&json!({"type":"tm_update","tm_enemy":foe}));
        let now = alert(&mut s);
        assert_eq!(s.suggested_rotations, moves::Rotations::Quarter);
        if permission == true {
            assert_eq!(now["active"], true);
            assert_eq!(now["eta_ms"], 615);
            assert!(now["sends"][2].as_u64().unwrap() >= 4);
            let report = s
                .handle(&json!({"type":"suggest","tm_style":"pc-scout"}))
                .unwrap();
            assert_eq!(report["move_info"]["pc_alert"]["sends"], now["sends"]);
            assert_eq!(report["move_info"]["pc_alert"]["active"], false);
        } else {
            assert_eq!(now, ordinary);
        }
    }
}

#[cfg(not(feature = "attack"))]
#[test]
fn alert_requires_fresh_enemy_time_and_matching_public_meter() {
    let mut game = start();
    game["tm_period_ms"] = json!(250);
    let mut e = start();
    for i in [0, 1, 2, 7, 8, 9] {
        e["board"][0][i] = json!("G");
    }
    e["board"][29][3] = json!("G");
    e["tm_period_ms"] = json!(333);
    e["tm_interval_ns"] = json!(333333333);
    e["tm_lock_index"] = json!(2);
    e["tm_next_ms"] = json!(333);
    e["tm_due"] = json!(3);
    e["tm_packets"] = json!([3]);
    e["tm_delayed"] = json!([]);
    game["tm_enemy"] = e;
    let mut s = Session::default();
    s.handle(&game);
    let request = json!({"type":"suggest","tm_style":"pc-guard"});
    let reply = s.handle(&request).unwrap();
    let a = &reply["move_info"]["pc_alert"];
    assert_eq!(a["eta_ms"], 333);
    assert_eq!(a["sends"], json!([7, 0, 0]));
    assert_eq!(a["active"], true);
    assert_eq!(
        s.observation.as_ref().unwrap().1.as_ref().unwrap().board.0[3],
        0
    );
    for (key, value) in [
        ("tm_next_ms", json!(334)),
        ("tm_next_ms", Value::Null),
        ("tm_due", json!(2)),
        ("tm_due", json!(41)),
        ("tm_delayed", json!([[0, 1]])),
        ("tm_interval_ns", json!(1000000)),
        ("tm_lock_index", json!(0)),
    ] {
        let mut change = game.clone();
        change["tm_enemy"][key] = value;
        s.handle(&change);
        assert!(s.enemy_offset.is_none());
        let reply = s.handle(&request).unwrap();
        assert_ne!(reply["move_info"]["pc_alert"]["active"], true);
    }
    s.handle(&game);
    s.handle(&json!({"type":"tm_update","tm_due":1}));
    assert!(s.handle(&request).unwrap()["move_info"]["pc_alert"].is_null());
}
