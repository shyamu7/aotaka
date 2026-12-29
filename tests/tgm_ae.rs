#![cfg(not(target_arch = "wasm32"))]

use tetrisbot::{
    Board, Piece,
    tgm::{Action, Block, Drop, Entry, Input, Medals, Mode, Path, Phase, Position, Style, Supply},
};

fn setup(level: u16) -> Position {
    Position::new(Mode::AeMaster, Style::Srs, level)
}
fn hard(irs: i8) -> Action {
    Action {
        hold: false,
        pre_hold_irs: None,
        path: Path {
            entry: Entry { x: 0, irs, late: 0 },
            inputs: vec![Input {
                x: 0,
                turn: 0,
                drop: Drop::Up,
            }],
        },
    }
}
fn well(level: u16, n: u8) -> Position {
    let mut s = setup(level);
    s.board = Board([(1 << n) - 1; 10]);
    s.board.0[5] = 0;
    s
}

#[test]
fn ordinary_pikii_pays_once_thaws_at_the_boundary_then_freezes_again() {
    for level in [300, 500, 700, 800, 900] {
        let s = well(level, 4);
        let (s, e) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
        assert_eq!((e.lines, e.pikii, s.ae.medals.pikii), (4, 4, 4));
        assert_eq!(s.board, Board([15; 10]));
        assert_eq!(s.ae.medals.ac, 0);
        let (s, e) = s.play(&[Piece::O.into()], &hard(0)).unwrap();
        assert_eq!((e.lines, s.ae.medals.pikii), (0, 4));
        let mut s = well(level + 99, 4);
        s.board.0[3] |= 1 << 4;
        let (s, e) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
        assert_eq!((e.lines, e.thawed, s.ae.paid, s.board.0[3]), (4, 4, 0, 1));
    }
}

#[test]
fn medals_trade_freeze_window_for_level_progress() {
    for (p, frames) in [(28, 136), (50, 202)] {
        let m = Medals {
            quads: 50,
            pikii: p,
            ..Default::default()
        };
        assert_eq!((m.freeze_frames(), m.bonus()), (frames, 6));
    }
    let m = Medals {
        ac: 5,
        quads: 9,
        spins: 15,
        pikii: 27,
    };
    assert_eq!(m.bonus(), 0);
    assert_eq!(m.freeze_frames(), 119);
    assert_eq!(
        Medals {
            ac: 6,
            quads: 10,
            spins: 16,
            pikii: 28
        }
        .bonus(),
        4
    );
}

#[test]
fn cyclone_exposes_next_one_only_and_hold_preserves_the_observed_turn() {
    let mut s = setup(1000);
    let mut source = Supply::new(&s, 42);
    let mut turns = 0;
    for _ in 0..32 {
        let q = source.visible(&s, 6);
        assert!(q[2..].iter().all(|b| b.turn == 0));
        turns += usize::from(q[1].turn != 0);
        source.advance(1);
        assert_eq!(source.visible(&s, 6)[0], q[1]);
    }
    assert!(turns > 0);
    s.hold = Some(Piece::O.into());
    let current = Block {
        piece: Piece::J,
        turn: 3,
    };
    let (s, _) = s
        .play(
            &[current],
            &Action {
                hold: true,
                ..hard(0)
            },
        )
        .unwrap();
    assert_eq!(s.hold, Some(current));
}

#[test]
fn only_new_minos_freeze_and_they_freeze_on_the_deadline() {
    let mut s = setup(1300);
    s.board.0[0] = 1;
    let (s, _) = s.play(&[Piece::O.into()], &hard(0)).unwrap();
    assert_eq!(s.ae.ice, Board::default());
    for (entry, expected) in [(0, 0), (1, 3)] {
        let mut s = s.clone();
        s.entry = entry;
        let (n, _) = s.play(&[Piece::O.into()], &hard(0)).unwrap();
        assert_eq!(n.ae.ice.0[0], 0);
        assert_eq!(n.ae.ice.0[4], expected);
    }
}

#[test]
fn mixed_clear_leaves_ice_and_does_not_collapse_the_stack() {
    let mut s = well(1300, 1);
    s.board.0[6] |= 1 << 2;
    s.ae.ice.0[0] = 1;
    let (n, e) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!((e.lines, e.partial, n.level), (1, 1, 1302));
    assert_eq!(n.board.0, [1, 0, 0, 0, 0, 14, 4, 0, 0, 0]);
    assert_eq!(n.entry, s.physics().speed.are);
    let mut s = well(1300, 4);
    s.ae.ice.0[0] = 15;
    let (n, e) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!(
        (e.lines, e.partial, e.shaved, n.ae.ice.0[0]),
        (4, 4, true, 7)
    );
    assert_eq!(
        n.entry,
        s.physics().speed.line_are + s.physics().speed.clear
    );
}

#[test]
fn a_fast_finish_rewinds_the_field_preserves_medals_and_limits_the_second_attempt() {
    let mut s = well(2599, 1);
    s.frames = 435 * 60 - 1;
    s.ae.medals.quads = 40;
    let (finished, _) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!(finished.phase, Phase::Rewind);
    let mut past = setup(1800);
    past.frames = finished.frames - 3900;
    past.board.0[5] = 1;
    past.ae.ice = past.board;
    let mut rewind = finished.rewind(&past).unwrap();
    assert_eq!(
        (rewind.level, rewind.ae.medals, rewind.ae.ice, rewind.board),
        (1800, finished.ae.medals, Board::default(), past.board)
    );
    rewind.level = 1899;
    assert_eq!(
        rewind.play(&[Piece::O.into()], &hard(0)).unwrap().0.level,
        1900
    );
    rewind.level = 2599;
    rewind.board = well(2599, 1).board;
    for (entry, grade) in [(0, "GM Rounds"), (1, "GM")] {
        rewind.roll = 3899;
        rewind.entry = entry;
        let (n, _) = rewind.play(&[Piece::I.into()], &hard(1)).unwrap();
        assert_eq!(n.grade(), grade);
    }
    s.frames += 1;
    assert_eq!(
        s.play(&[Piece::I.into()], &hard(1)).unwrap().0.phase,
        Phase::Complete
    );
}

#[test]
fn mixed_and_clean_lines_remap_the_lifetime_of_surviving_minos() {
    let mut s = well(1300, 2);
    s.ae.ice.0[0] = 1;
    let (mut n, ev) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!((ev.lines, ev.partial, n.board.0[5]), (2, 1, 6));
    n.entry = 2;
    let (n, _) = n.play(&[Piece::O.into()], &hard(0)).unwrap();
    assert_eq!(n.ae.ice.0[5], 6);
    assert_eq!(n.ae.ice.0[0], 1);
}

#[test]
fn hidden_cyclone_turns_cannot_be_submitted_to_the_planner() {
    let s = setup(1150);
    let visible = [
        Piece::T.into(),
        Piece::J.into(),
        Block {
            piece: Piece::I,
            turn: 3,
        },
    ];
    assert!(tetrisbot::tgm::suggest(&s, &visible, Default::default()).is_err());
}

#[test]
fn master_builds_quads_before_cyclone_then_releases_singles_for_medal_bonus() {
    use tetrisbot::tgm::{Config, suggest};
    let q = [Piece::I.into(), Piece::O.into()];
    let mut s = setup(102);
    s.board = Board([1, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let first = suggest(&s, &q, Config::default()).unwrap().unwrap();
    assert!(first.action.hold);
    s.level = 1560;
    s.ae.medals = Medals {
        quads: 50,
        pikii: 50,
        ..Default::default()
    };
    s.board = Board([1, 1, 1, 1, 1, 1, 1, 1, 0, 0]);
    let plan = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (after, event) = s.play(&q, &plan.action).unwrap();
    assert_eq!((event.lines, after.level), (1, 1568));
}

#[test]
fn late_locks_do_not_change_the_board_or_get_credit_after_the_encore() {
    let mut s = well(2599, 1);
    s.phase = Phase::Encore;
    s.ae.rewind_level = Some(1750);
    s.roll = 3898;
    s.entry = 3;
    let (n, e) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!(
        (n.phase, n.roll, n.frames, n.level, n.locks),
        (Phase::Complete, 3900, 2, 2599, 0)
    );
    assert_eq!((n.board, e.lines, e.consumed), (s.board, 0, 0));
}

#[test]
fn short_ice_window_uses_the_staircase_to_clear_without_closing_the_channel() {
    use tetrisbot::tgm::{Config, suggest};
    let mut s = setup(1450);
    s.ae.medals = Medals {
        quads: 50,
        pikii: 28,
        ..Default::default()
    };
    s.board = Board([1023, 1023, 1023, 1023, 1023, 1023, 1023, 255, 63, 0]);
    s.ae.ice = s.board;
    let q = [Piece::O.into()];
    let plan = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (after, event) = s.play(&q, &plan.action).unwrap();
    assert_eq!((event.partial, after.board), (2, s.board));
    assert_eq!(after.level, 1459);
    let q = [Piece::I.into()];
    let plan = suggest(&after, &q, Config::default()).unwrap().unwrap();
    let (n, e) = after.play(&q, &plan.action).unwrap();
    assert_eq!((e.partial, n.board.0[8], n.board.0[9]), (4, 31, 0));
}

#[test]
fn preparation_for_rewind_cannot_turn_a_clean_clear_into_mixed_ice() {
    use tetrisbot::tgm::{Batch, Config, suggest};
    let mut s = setup(1800);
    s.frames = 1000;
    s.ae.medals = Medals {
        quads: 50,
        pikii: 50,
        ..Default::default()
    };
    s.board = Board([1, 1, 1, 1, 0, 0, 1, 1, 1, 1]);
    s.ae.pending.push(Batch {
        at: 1002,
        cells: [0, 255, 255, 255],
    });
    let plan = suggest(&s, &[Piece::O.into()], Config::default())
        .unwrap()
        .unwrap();
    assert_eq!(
        (plan.event.lock.active, plan.event.lines, plan.event.partial),
        (1, 1, 0)
    );
}

#[test]
fn encore_keeps_master_ice_and_cyclone_if_the_rewind_crosses_both_thresholds() {
    let mut s = setup(890);
    s.phase = Phase::Encore;
    s.ae.rewind_level = Some(890);
    let b = Block {
        piece: Piece::I,
        turn: 2,
    };
    let (next, _) = s.play(&[b], &hard(0)).unwrap();
    assert_eq!(next.ae.pending.len(), 1);
    assert_eq!(next.ae.paid, 0);
    let mut supply = Supply::new(&s, 19);
    assert!((0..15).any(|_| {
        let q = supply.visible(&s, 6);
        supply.advance(1);
        q[0].turn != 0
    }));
}

#[test]
fn ars_extra_hard_drop_shortens_the_next_normal_entry() {
    let s = Position::new(Mode::AeMaster, Style::Ars, 1000);
    let mut a = hard(0);
    a.path.inputs[0].drop = Drop::ExtraUp;
    assert_eq!(s.play(&[Piece::O.into()], &a).unwrap().0.entry, 7);
    a.path.inputs[0].drop = Drop::Down;
    assert_eq!(s.play(&[Piece::O.into()], &a).unwrap().0.entry, 12);
}

#[test]
fn staircase_processes_skew_pairs_even_with_a_temporary_overhang() {
    use tetrisbot::tgm::{Config, suggest};
    for style in [Style::Ars, Style::Srs] {
        let mut s = Position::new(Mode::AeMaster, style, 1450);
        s.ae.medals = Medals {
            quads: 50,
            pikii: 28,
            ..Default::default()
        };
        s.board = Board([1023, 1023, 1023, 1023, 1023, 1023, 1023, 255, 63, 0]);
        s.ae.ice = s.board;
        for (first, second) in [
            (Piece::Z, Piece::J),
            (Piece::S, Piece::J),
            (Piece::T, Piece::J),
            (Piece::J, Piece::T),
        ] {
            let q = [first.into(), second.into(), Piece::Z.into()];
            let cfg = Config {
                depth: 2,
                ..Default::default()
            };
            let plan = suggest(&s, &q, cfg).unwrap().unwrap();
            let (n, e) = s.play(&q, &plan.action).unwrap();
            let next = &q[e.consumed as usize..];
            let plan = suggest(&n, next, Config { depth: 1, ..cfg })
                .unwrap()
                .unwrap();
            let (n, _) = n.play(next, &plan.action).unwrap();
            assert_eq!(n.board, s.board, "{style:?} {first:?} {second:?}");
        }
    }
}

#[test]
fn a_kicked_i_above_row_22_must_be_rescued_by_a_clear_or_top_out() {
    for rescue in [false, true] {
        let mut s = setup(1300);
        s.board.0[3..7].fill((1 << 19) - 1);
        if rescue {
            // Existing row 21 is outside the horizontal spawn and first kick tests.
            for (x, col) in s.board.0.iter_mut().enumerate() {
                if x != 6 {
                    *col |= 1 << 21;
                }
            }
        }
        let mut a = hard(0);
        a.path.inputs[0].turn = 1;
        let (next, e) = s.play(&[Piece::I.into()], &a).unwrap();
        assert_eq!(e.lock.cells, [(6, 19), (6, 20), (6, 21), (6, 22)]);
        assert_eq!(e.lines, u8::from(rescue));
        assert_eq!(
            next.phase,
            if rescue {
                Phase::Playing
            } else {
                Phase::TopOut
            }
        );
        assert_eq!(next.board.0[6], (1 << 22) - 1);
        assert_eq!(
            next.ae.pending[0]
                .cells
                .iter()
                .filter(|&&x| x == 216)
                .count(),
            1
        );
        next.validate().unwrap();
    }
}

#[test]
fn practice_never_awards_an_arcade_grade_or_invites_an_encore() {
    let mut s = well(2599, 1);
    s.ae.practice = true;
    let (end, _) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
    assert_eq!((end.level, end.phase), (2600, Phase::Complete));
    assert_eq!(end.grade(), "-");
}

#[test]
fn a_real_rewind_requires_a_full_history_and_records_the_original_ice_count() {
    let mut past = setup(1500);
    past.frames = 33;
    for ice in [29, 30] {
        let mut s = well(2599, 4);
        // Keep the test ice above the four cleared rows, outside the spawn column.
        s.board.0[0] |= ((1 << 15) - 1) << 5;
        s.board.0[1] |= ((1 << (ice - 15)) - 1) << 5;
        s.ae.ice.0[0] = s.board.0[0] & !15;
        s.ae.ice.0[1] = s.board.0[1] & !15;
        for duration in [3899, 3900] {
            s.frames = past.frames + duration - 1;
            let (finish, _) = s.play(&[Piece::I.into()], &hard(1)).unwrap();
            let encore = finish.rewind(&past);
            if duration == 3899 {
                assert!(encore.is_err());
            } else {
                let n = encore.unwrap();
                assert_eq!(n.ae.finish_ice, Some(ice));
                assert_eq!(n.ae.ice, Board::default());
            }
        }
    }
}

#[test]
fn cyclone_can_store_the_rotation_from_irs_before_an_active_hold() {
    let mut s = setup(1300);
    s.hold = Some(Piece::O.into());
    let q = [Block {
        piece: Piece::J,
        turn: 3,
    }];
    let mut a = serde_json::to_value(hard(0)).unwrap();
    a["hold"] = serde_json::json!(true);
    a["pre_hold_irs"] = serde_json::json!(1);
    let mut a: Action = serde_json::from_value(a).unwrap();
    let (next, event) = s.play(&q, &a).unwrap();
    assert_eq!(next.hold, Some(Piece::J.into()));
    assert_eq!(
        (event.block.piece, event.lock.active, next.frames),
        (Piece::O, 2, 2)
    );
    a.path.entry.irs = 1;
    assert!(s.play(&q, &a).is_err());
    a.path.entry.irs = 0;
    a.hold = false;
    assert!(s.play(&q, &a).is_err());
}

#[test]
fn rounds_base_uses_both_sides_of_every_rewind_boundary() {
    use tetrisbot::tgm::RoundsEstimate;
    // Inclusive high and low endpoints, listed from strongest to weakest.
    for (lo, hi, expected) in [
        (0, 1299, "King of Rounds"),
        (1300, 1369, "Rounds Sir Lancelot"),
        (1370, 1479, "Rounds Sir Gawain"),
        (1480, 1549, "Rounds Sir Tristan"),
        (1550, 1599, "Rounds-Ten"),
        (1600, 1649, "Rounds-Nine"),
        (1650, 1699, "Rounds-Eight"),
        (1700, 1749, "Rounds-Seven"),
        (1750, 1799, "Rounds-Six"),
        (1800, 1849, "Rounds-Five"),
        (1850, 1899, "Rounds-Four"),
        (1900, 1919, "Rounds-Three"),
        (1920, 1939, "Rounds-Two"),
        (1940, 1959, "Rounds-One"),
        (1960, 2599, "Rounds"),
    ] {
        for level in [lo, hi] {
            for ice in [30, 31, 220] {
                let r = RoundsEstimate::for_clear(level, Some(ice)).unwrap();
                assert_eq!(r.base, expected, "level {level}");
                assert_eq!(r.estimated, Some(expected));
                assert_eq!((r.ice_bonus, r.applied_bonus), (Some(0), Some(0)));
            }
        }
    }
}

#[test]
fn rounds_estimate_requires_a_completed_master_encore_and_preserves_unknown_ice() {
    let mut s = setup(2600);
    s.ae.rewind_level = Some(1300);
    s.ae.finish_ice = Some(29);
    s.roll = 3900;
    for phase in [Phase::Rewind, Phase::Encore, Phase::TopOut, Phase::Complete] {
        s.phase = phase;
        assert!(s.rounds_estimate().is_none());
    }
    s.phase = Phase::Rounds;
    assert_eq!(s.grade(), "GM Rounds");
    assert_eq!(
        s.rounds_estimate().unwrap().estimated,
        Some("King of Rounds")
    );
    s.ae.practice = true;
    assert!(s.rounds_estimate().is_none());
    s.ae.practice = false;
    s.roll = 3901;
    assert!(s.rounds_estimate().is_none());
    s.roll = 3900;
    s.ae.finish_ice = None;
    let r = s.rounds_estimate().unwrap();
    assert_eq!((r.base, r.estimated), ("Rounds Sir Lancelot", None));
    s.ae.rewind_level = None;
    assert!(s.rounds_estimate().is_none());
}
