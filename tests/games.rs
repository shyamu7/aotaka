use std::process::Command;
use tetrisbot::{
    Board, Piece,
    games::{
        jstris,
        tetrio::movement::{Field, Timing},
    },
};

#[test]
fn shared_board_keeps_rule_specific_moves() {
    let board = Board::default();
    let field = Field { board, garbage: 0 };
    let mut local = jstris::moves::replay(&board, Piece::T, "H").unwrap();
    let mut s2 = field.replay(Piece::T, "H", Timing::default()).unwrap();
    local.cells.sort_unstable();
    s2.cells.sort_unstable();
    assert_eq!(local.cells, s2.cells);
    assert_eq!(local.spin, s2.lock.spin());
    // Jstris defaults to quarter turns; the geometry decoder can also inspect
    // opt-in v4 paths. S2's own timing profile controls its half turns.
    assert!(
        jstris::moves::generate(&board, Piece::T)
            .iter()
            .all(|m| !m.path.contains('F'))
    );
    assert!(
        jstris::moves::Rotations::Jstris180
            .generate(&board, Piece::T)
            .iter()
            .any(|m| m.path == "FH")
    );
    assert!(
        field
            .replay(
                Piece::T,
                "FH",
                Timing {
                    allow_180: false,
                    ..Default::default()
                }
            )
            .is_none()
    );
    assert!(field.replay(Piece::T, "FH", Timing::default()).is_some());
}

#[test]
fn s2_cli_runs_all_policies_and_rejects_incompatible_options() {
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tetrisbot"))
            .args(args)
            .output()
            .unwrap()
    };
    for prefix in [&[][..], &["--threads", "1"]] {
        let result = run(&[prefix, &["tetrio-s2", "42", "1"]].concat());
        assert!(result.status.success(), "{result:?}");
        let log = String::from_utf8(result.stdout).unwrap();
        for policy in ["Immediate", "Surge", "Tactical"] {
            assert!(log.contains(&format!("{policy}  locks 1/1")));
        }
    }
    for args in [
        &["--pps", "NaN", "tetrio-s2", "42", "1"][..],
        &["--threads", "0", "tetrio-s2", "42", "1"],
        &["tetrio-s2", "42", "0"],
        &["tetrio-s2", "42", "10001"],
        &["tetrio-s2", "42"],
    ] {
        let result = run(args);
        assert_eq!(result.status.code(), Some(1), "{args:?}");
        assert!(result.stdout.is_empty());
    }
}
