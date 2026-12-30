//! Upstream S2 component and placement fixtures. See tests/fixtures/sold/README.md.
use super::{Fits, Pose, Shape, Step};
use crate::{
    Duel, Lock, Packet, Piece, Player, Rotation, Spin, attack,
    movement::{Field, Timing},
};
use serde_json::{Value, json};

macro_rules! fixture {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/sold/",
            $name,
            ".json"
        )))
        .unwrap()
    };
}

// The adapter counts successful clears starting at one. None is inactive here.
fn chain(v: &Value) -> Option<u32> {
    u32::try_from(v.as_u64().unwrap()).unwrap().checked_sub(1)
}

fn spin(v: &Value) -> Spin {
    match v.as_str().unwrap() {
        "mini" => Spin::Mini,
        "normal" => Spin::Full,
        "none" => Spin::None,
        other => panic!("unexpected spin {other}"),
    }
}

#[test]
fn chain_transitions_and_surge_packets() {
    let f = fixture!("chain-and-surge");
    for c in f["chainCases"].as_array().unwrap() {
        let before = &c["before"];
        let clear = &c["clear"];
        let t_spin = spin(&clear["spin"]);
        let lock = Lock {
            lines: serde_json::from_value(clear["lines"].clone()).unwrap(),
            perfect_clear: clear["perfectClear"].as_bool().unwrap(),
            rotation: (t_spin != Spin::None).then_some(Rotation {
                piece: Piece::T,
                t_spin,
                immobile: false,
            }),
            ..Lock::default()
        };
        let b2b = chain(&before["b2b"]);
        let out = attack::S2.score(b2b, chain(&before["combo"]), 0, lock);
        let expected = &c["expected"];
        assert_eq!(out.combo, chain(&expected["comboAfter"]));
        assert_eq!(out.b2b, chain(&expected["b2bAfter"]));
        assert_eq!(expected["brokeB2b"], b2b.is_some() && out.b2b.is_none());
    }
    for c in f["surgeCases"].as_array().unwrap() {
        assert_eq!(c["multiplier"], 1);
        let single = Lock {
            lines: 1,
            ..Lock::default()
        };
        let out = attack::S2.score(chain(&c["brokenB2bCount"]), None, 0, single);
        assert_eq!(c["expected"]["amount"], out.released);
        assert_eq!(c["expected"]["chunks"], json!(out.raw));
    }
}

// Arrival is only used as a FIFO cutoff in these already-confirmed packets.
// The small upstream packet IDs fit in index and let us verify identity.
fn packets(v: &Value) -> std::collections::VecDeque<Packet> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| {
            assert_eq!(p["confirmed"], true);
            Packet {
                frame: serde_json::from_value(p["arrivalFrame"].clone()).unwrap(),
                index: serde_json::from_value(p["packetId"].clone()).unwrap(),
                lines: p["amount"].as_u64().unwrap(),
            }
        })
        .collect()
}

#[test]
fn fifo_across_chunk_boundaries() {
    let f = fixture!("cancel-fifo");
    for c in f["cases"].as_array().unwrap() {
        let mut player = Player {
            queue: packets(&f["initialPackets"]),
            ..Player::default()
        };
        let mut cancelled = 0;
        let mut sent = Vec::new();
        for chunk in c["outgoingChunks"].as_array().unwrap() {
            let lines = chunk.as_u64().unwrap();
            let used = player.consume(lines, u32::MAX, |_| {});
            cancelled += used;
            if used < lines {
                sent.push(lines - used);
            }
        }
        let e = &c["expected"];
        assert_eq!(e["cancelled"], cancelled);
        assert_eq!(e["outgoingChunks"], json!(sent));
        assert_eq!(
            e["remainingPacketIds"],
            json!(player.queue.iter().map(|p| p.index).collect::<Vec<_>>())
        );
        assert_eq!(
            e["remainingAmounts"],
            json!(player.queue.iter().map(|p| p.lines).collect::<Vec<_>>())
        );
    }
}

fn field(board: &Value) -> Field {
    let mut field = Field::default();
    assert_eq!(board["width"], 10);
    for (i, ch) in board["cells"].as_str().unwrap().bytes().enumerate() {
        if ch != b'_' {
            field.board.0[i % 10] |= 1 << (i / 10);
        }
        if ch == b'G' {
            field.garbage |= 1 << (i / 10);
        }
    }
    field
}

fn anchor(piece: Piece, p: &Value) -> Pose {
    // Upstream x/y is the lower-left corner of its 2x2, 3x3 or 4x4 box.
    let (dx, dy) = match piece {
        Piece::I => (1, 2),
        Piece::O => (0, 0),
        _ => (1, 1),
    };
    let x = p["x"].as_i64().unwrap() + dx;
    let y = p["y"].as_i64().unwrap() + dy;
    let form = match p["rotation"].as_str().unwrap() {
        "spawn" => 0,
        "right" => 1,
        "reverse" => 2,
        "left" => 3,
        r => panic!("{r}"),
    };
    Pose {
        x: i8::try_from(x).unwrap(),
        y: i8::try_from(y).unwrap(),
        r: form,
    }
}

fn resolve(f: &Value) -> (Lock, Field) {
    let state = &f["input"]["state"];
    let p = &f["input"]["action"]["placement"];
    let board = field(&state["board"]);
    assert_eq!(p["usedHold"], false);
    assert_eq!(p["piece"], state["pieces"]["current"]);
    let piece: Piece = serde_json::from_value(p["piece"].clone()).unwrap();
    let pose = anchor(piece, p);
    let shape = Shape::new(piece);
    let target = shape.cells(pose);
    let timing = Timing::default();
    let landing = board
        .generate(piece, timing)
        .into_iter()
        .find(|l| l.cells == target);
    let evidence = &p["rotationEvidence"];
    if f["id"] == "placement-tspin-single" {
        // This component fixture supplies a final rotation, not an input path.
        // Check the static lock separately. It must not pass as a legal route.
        assert!(landing.is_none());
        assert_eq!(evidence["lastInputWasRotation"], true);
        let offset = serde_json::from_value(evidence["kickOffset"].clone()).unwrap();
        let masks = Fits::new(board, &shape);
        assert!(masks.test(pose) && !masks.test(pose.shift(0, -1)));
        let last = Step {
            pose,
            kick: Some((b'C', offset)),
        };
        let rotation = board.rotation(&shape, last, |p| masks.test(p));
        return board.clear(target, rotation);
    }
    let landing = landing.unwrap_or_else(|| panic!("unreachable {} {target:?}", f["id"]));
    assert_eq!(
        evidence["lastInputWasRotation"],
        landing.rotation_input.is_some()
    );
    assert_eq!(board.replay(piece, &landing.path, timing).unwrap(), landing);
    (landing.lock, landing.after)
}

fn placement(f: Value) {
    let (actual, cleared) = resolve(&f);
    let state = &f["input"]["state"];
    let e = &f["expected"];
    let lock = &e["lockResult"];
    assert_eq!(lock["lines"], actual.lines);
    assert_eq!(spin(&lock["spin"]), actual.spin());
    assert_eq!(lock["perfectClear"], actual.perfect_clear);
    assert_eq!(field(&e["nextState"]["board"]), cleared);

    let mut duel = Duel::default();
    let seat = &mut duel.players[0];
    seat.b2b = chain(&state["chain"]["b2b"]);
    seat.combo = chain(&state["chain"]["combo"]);
    seat.locks = state["time"]["piecesPlaced"].as_u64().unwrap();
    seat.queue = packets(&state["garbage"]["packets"]);
    seat.sent = state["garbage"]["generatorState"]["sentForOpener"]
        .as_u64()
        .unwrap();
    let frame = serde_json::from_value(state["time"]["logicalFrame"].clone()).unwrap();
    let out = duel.step(frame, [Some(actual), None]).unwrap()[0]
        .take()
        .unwrap();
    let after = &e["nextState"]["chain"];
    assert_eq!(out.combo, chain(&after["combo"]));
    assert_eq!(out.b2b, chain(&after["b2b"]));
    let stages = &e["attackStages"];
    if actual.perfect_clear {
        // Only the PC bonus differs here. Keep both models explicit.
        assert_eq!(stages["perfectClearBonus"], 10);
        assert_eq!(out.raw, vec![5]);
        assert_eq!(stages["outgoingBeforeCancel"], stages["perfectClearBonus"]);
    } else {
        assert_eq!(stages["outgoingBeforeCancel"], out.raw.iter().sum::<u64>());
        if out.released > 0 {
            assert_eq!(stages["surgeChunks"], json!(out.raw));
        }
        // The upstream foundation and charging variants don't apply opener credit.
        if f["id"] == "placement-opener-phase-cancel" || state["garbage"]["packets"] == json!([]) {
            assert_eq!(e["cancelResult"]["cancelled"], out.cancelled);
            assert_eq!(
                e["cancelResult"]["outgoingAfterCancel"],
                out.sent.iter().sum::<u64>()
            );
            assert_eq!(
                duel.players[0].queue,
                packets(&e["cancelResult"]["remainingIncoming"])
            );
        }
    }
}

#[test]
fn board_derived_attacks() {
    placement(fixture!("placement-combo-multiplier-rounding"));
    placement(fixture!("placement-perfect-clear"));
    placement(fixture!("placement-b2b-charging-surge"));
    placement(fixture!("placement-quad-partial-cancel"));
    placement(fixture!("placement-opener-phase-cancel"));
}

#[test]
fn static_tspin_lock_does_not_imply_reachability() {
    placement(fixture!("placement-tspin-single"));
}

#[path = "golden/garbage.rs"]
mod garbage;
#[path = "golden/placements.rs"]
mod placements;

#[test]
fn component_damage_uses_the_selected_combo_table() {
    let f = fixture!("attack-stages");
    for c in f["cases"].as_array().unwrap() {
        let input = &c["input"];
        let clear = &input["clear"];
        let spin = spin(&clear["spin"]);
        let lock = Lock {
            lines: serde_json::from_value(clear["lines"].clone()).unwrap(),
            garbage_lines: serde_json::from_value(clear["garbageCleared"].clone()).unwrap(),
            perfect_clear: clear["perfectClear"].as_bool().unwrap(),
            rotation: (spin != Spin::None).then_some(Rotation {
                piece: Piece::T,
                immobile: false,
                t_spin: spin,
            }),
        };
        // Adapter counters already include the current clear.
        let prior = |v: &Value| chain(v).and_then(|n| n.checked_sub(1));
        let frame = match input["multiplier"].as_f64().unwrap() {
            1.0 => 0,
            1.5 => 10800 + 3750,
            other => panic!("unsupported multiplier {other}"),
        };
        let out = attack::S2.score(
            prior(&input["chain"]["b2b"]),
            prior(&input["chain"]["combo"]),
            frame,
            lock,
        );
        let expected = &c["expected"]["outgoingBeforeCancel"];
        match c["id"].as_str().unwrap() {
            "modern-combo-double" => {
                // Modern guideline table vs local multiplicative combo.
                assert_eq!(expected, 2);
                assert_eq!(out.raw, vec![1]);
            }
            "perfect-clear-separate-chunk" => {
                assert_eq!(expected, 10);
                assert_eq!(out.raw, vec![5]);
            }
            _ => assert_eq!(expected, out.raw.iter().sum::<u64>()),
        }
    }
}

#[test]
fn rounding_profiles_remain_distinct() {
    for (f, upstream, local) in [
        (fixture!("placement-rounding-rng"), 2, 1),
        (fixture!("placement-dynamic-multiplier-accumulation"), 5, 6),
    ] {
        let (lock, after) = resolve(&f);
        let state = &f["input"]["state"];
        let expected = &f["expected"];
        assert_eq!(field(&expected["nextState"]["board"]), after);
        assert_eq!(expected["lockResult"]["lines"], lock.lines);
        let frame = serde_json::from_value(state["time"]["logicalFrame"].clone()).unwrap();
        let out = attack::S2.score(
            chain(&state["chain"]["b2b"]),
            chain(&state["chain"]["combo"]),
            frame,
            lock,
        );
        assert_eq!(expected["attackStages"]["outgoingBeforeCancel"], upstream);
        assert_eq!(out.raw, vec![local]);
    }
}
