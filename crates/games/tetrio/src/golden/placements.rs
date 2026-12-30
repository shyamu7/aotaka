use super::*;
use crate::movement::kicks;
use std::collections::BTreeSet;

fn from_rows(rows: &Value) -> Field {
    let cells = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect::<String>();
    field(&json!({"width":10,"cells":cells}))
}

// The component cases supply final poses, not routes from spawn. Check
// landing, kick-table membership, spin and (where specified) settlement.
fn static_lock(board: Field, piece: Piece, pose: Pose, offset: (i8, i8)) -> Lock {
    let shape = Shape::new(piece);
    let fits = Fits::new(board, &shape);
    assert!(fits.test(pose) && !fits.test(pose.shift(0, -1)));
    let rotation = board.rotation(
        &shape,
        Step {
            pose,
            kick: Some((b'A', offset)),
        },
        |p| fits.test(p),
    );
    board.clear(shape.cells(pose), rotation).0
}

fn kick_matches(piece: Piece, e: &Value) -> bool {
    let offset: (i8, i8) = serde_json::from_value(e["kickOffset"].clone()).unwrap();
    let i = e["kickIndex"].as_u64().unwrap() as usize;
    let id = e["kickId"].as_str().unwrap().as_bytes();
    if id == b"00" {
        return i == 0 && offset == (0, 0);
    }
    // Upstream indices omit the no-kick test.
    kicks::offsets(piece == Piece::I, id[0] - b'0', id[1] - b'0').get(i + 1) == Some(&offset)
}

#[test]
fn t_corners_and_fin_promotion() {
    let f = fixture!("spin-placement");
    for case in f["cases"].as_array().unwrap() {
        let valid = kick_matches(Piece::T, case);
        assert_eq!(valid, case["expectedError"].is_null());
        if !valid {
            continue;
        }
        let pose = anchor(Piece::T, &json!({"rotation":case["rotation"],"x":3,"y":0}));
        let lock = static_lock(
            from_rows(&case["boardRows"]),
            Piece::T,
            pose,
            serde_json::from_value(case["kickOffset"].clone()).unwrap(),
        );
        assert_eq!(spin(&case["expectedSpin"]), lock.spin());
        if let Some(stages) = case.get("expectedStages") {
            let out = attack::S2.score(None, None, 0, lock);
            assert_eq!(stages["lines"], lock.lines);
            assert_eq!(stages["afterRounding"], out.raw.iter().sum::<u64>());
            assert_eq!(chain(&stages["comboAfter"]), out.combo);
            assert_eq!(chain(&stages["b2bAfter"]), out.b2b);
        }
    }
}

#[test]
fn all_mini_plus_immobility() {
    let f = fixture!("all-spin-placement");
    for (piece, board, cases) in [
        (Piece::O, "immobileBoardRows", "cases"),
        (
            Piece::T,
            "tImmobileWithoutCornersBoardRows",
            "tPrecedenceCases",
        ),
    ] {
        let c = f[cases]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["spinBonuses"] == "all-mini+")
            .unwrap();
        let lock = static_lock(
            from_rows(&f[board]),
            piece,
            Pose { x: 4, y: 1, r: 0 },
            (0, 0),
        );
        let rotation = lock.rotation.unwrap();
        assert!(rotation.immobile);
        assert_eq!(rotation.t_spin, Spin::None);
        assert_eq!(lock.spin(), spin(&c["expectedSpin"]));
    }
}

fn placement_target(p: &Value) -> (Piece, super::super::Cells) {
    let piece: Piece = serde_json::from_value(p["piece"].clone()).unwrap();
    (piece, Shape::new(piece).cells(anchor(piece, p)))
}

#[test]
fn reachable_targets_and_piece_specific_kicks() {
    let f = fixture!("reachable-move-generation");
    for c in f["cases"].as_array().unwrap() {
        let board = field(&json!({"width":10,"cells":c["board"]}));
        let p = &c["expectedPlacement"];
        let (piece, target) = placement_target(p);

        if piece == Piece::I {
            // Both tables contain this I kick but order the last two
            // offsets differently. Never accept the other profile's index.
            let e = &p["rotationEvidence"];
            assert!(!kick_matches(piece, e));
            assert_eq!(e["kickOffset"], json!(kicks::offsets(true, 2, 1)[3]));
            assert!(!kicks::offsets(false, 2, 1).contains(&(-2, 1)));
        } else {
            assert!(kick_matches(piece, &p["rotationEvidence"]));
        }
        let timing = Timing {
            soft_cell_frames: 1,
            ..Timing::default()
        };
        let landing = board
            .generate(piece, timing)
            .into_iter()
            .find(|l| l.cells == target && l.lock.spin() == spin(&c["expectedSpin"]))
            .unwrap();
        assert_eq!(board.replay(piece, &landing.path, timing).unwrap(), landing);
    }
}

#[test]
fn exact_six_row_hard_drop_subset() {
    let f = fixture!("move-generation");
    for c in f["cases"].as_array().unwrap() {
        let expected = c["expected"]["placements"].as_array().unwrap();
        let want: BTreeSet<_> = expected
            .iter()
            .map(|p| (p["usedHold"].as_bool().unwrap(), placement_target(p)))
            .collect();
        assert_eq!(want.len(), expected.len());
        let board = field(&json!({"width":10,"cells":c["board"]}));
        let pcs = &c["pieces"];
        let mut visible: Vec<Piece> = serde_json::from_value(pcs["known"].clone()).unwrap();
        visible.insert(0, serde_json::from_value(pcs["current"].clone()).unwrap());
        let held = serde_json::from_value(pcs["hold"].clone()).unwrap();
        let mut actual = BTreeSet::new();
        for hold in [false, true] {
            if hold && pcs["holdAvailable"] != true {
                continue;
            }
            let piece = aotaka_engine::preview::draw(&visible, held, hold)
                .unwrap()
                .piece;
            let shape = Shape::new(piece);
            let fits = Fits::new(board, &shape);
            let timing = Timing::default();
            let moves = board.generate(piece, timing);
            // The covered-well fixture deliberately starts with a full row.
            // Its geometry exists, but the production path must reject it.
            if !board.valid() {
                assert_eq!(c["id"], "covered-well-is-not-reachable");
                assert!(moves.is_empty());
            }
            for r in 0..4 {
                let y = 5 - shape.forms[r].iter().map(|&(_, dy)| dy).max().unwrap();
                for x in -1..=9 {
                    let top = Pose { x, y, r: r as u8 };
                    if !fits.test(top) {
                        continue;
                    }
                    let target = shape.cells(fits.drop(top));
                    if board.valid() {
                        let m = moves
                            .iter()
                            .find(|m| m.cells == target && m.lock.spin() == Spin::None)
                            .unwrap();
                        assert_eq!(board.replay(piece, &m.path, timing).as_ref(), Some(m));
                    }
                    actual.insert((hold, (piece, target)));
                }
            }
        }
        assert_eq!(actual, want, "{}", c["id"]);
    }
}
