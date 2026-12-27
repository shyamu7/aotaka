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
