use super::*;
use Piece::*;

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
            let (swap, mv) = legal_move(&v, &b, &[p], None).unwrap();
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
fn advance_explicit_hold_moves() {
    let mut s = Position::start(&start()).unwrap();
    for (p, n, held) in [(I, 4, Some(T)), (T, 3, Some(J)), (L, 2, Some(J))] {
        let v = encode(p, &moves::replay(&s.board, p, "H").unwrap());
        s.play(&v).unwrap();
        assert_eq!(s.queue.len(), n);
        assert_eq!(s.held, held);
    }
    let mut s = Position::start(&start()).unwrap();
    s.queue[1] = T;
    s.play(&encode(T, &moves::replay(&s.board, T, "H").unwrap()))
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
    v["randomizer"] = json!({"type":"seven_bag","bag_state":["Z","J"]});
    s.handle(&v);
    let forced = |s: &Session| s.state.as_ref().unwrap().bag.forced();
    assert_eq!(forced(&s), None);
    s.handle(&json!({"type":"rules","randomizer":"seven_bag"}));
    s.handle(&v);
    s.handle(&json!({"type":"new_piece","piece":"J"}));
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
fn period_is_per_game_and_observations_do_not_change_it() {
    let mut s = Session {
        base_period: Some(2000),
        ..Default::default()
    };
    let mut game = start();
    game["tm_period_ms"] = json!(200);
    s.handle(&game);
    s.handle(&json!({"type":"tm_update","tm_period_ms":1,"tm_due":5,"tm_packets":[3,2],"tm_delayed":[[1,300]],"tm_enemy":start()}));
    let (me, enemy) = s.observation.as_ref().unwrap();
    assert_eq!(me.period, 200);
    assert_eq!(me.packets, vec![3, 2]);
    assert_eq!(me.delayed, vec![(1, 300)]);
    assert_eq!(enemy.as_ref().unwrap().period, 200);
    s.handle(&start());
    let (me, enemy) = s.observation.as_ref().unwrap();
    assert_eq!(me.period, 2000);
    assert!(me.packets.is_empty() && me.delayed.is_empty() && enemy.is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn background_progress_and_stop() {
    use std::time::{Duration, Instant};
    let mut s = Session {
        worker: Some(ponder::Worker::new(Default::default(), 2).unwrap()),
        base_period: Some(3000),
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
    for name in ["pc", "tempo", "tactics"] {
        let reply = s
            .handle(&json!({"type":"suggest","tm_style":name,"tm_due":9}))
            .unwrap();
        if name == "tactics" {
            assert!(reply["move_info"]["depth"].as_u64().unwrap() > 1);
        } else {
            assert_eq!(reply["move_info"]["depth"], 1);
        }
        let pos = s.state.as_ref().unwrap();
        let (hold, mv) = legal_move(&reply["moves"][0], &pos.board, &pos.queue, pos.held).unwrap();
        assert!(hold);
        let mut board = pos.board;
        assert_eq!(board.judge(&mv), Ok(4));
        assert_eq!(board, Board::default());
    }
}
