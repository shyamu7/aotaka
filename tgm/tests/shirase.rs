#![cfg(not(target_arch = "wasm32"))]

use tgm::{Action, Block, Board, Drop, Entry, Input, Mode, Path, Phase, Piece, Position, Style};

fn action(irs: i8, drop: Drop) -> Action {
    Action {
        hold: false,
        path: Path {
            entry: Entry { x: 0, irs, late: 0 },
            inputs: vec![Input {
                x: 0,
                turn: 0,
                drop,
            }],
        },
    }
}

fn setup(level: u16) -> Position {
    Position::new(Mode::Shirase, Style::Ars, level)
}

#[test]
fn shirase_grade_does_not_invent_s_zero_or_require_roll_survival() {
    assert_eq!(setup(99).grade(), "-");
    let mut s = setup(100);
    s.regrets = 1;
    assert_eq!(s.grade(), "-");
    let mut s = setup(1300);
    s.phase = Phase::TopOut;
    assert_eq!(s.grade(), "S13");
    s.regrets = 1;
    assert_eq!(s.grade(), "S12");
}

fn well(level: u16, n: u8) -> Position {
    let mut s = setup(level);
    s.board = Board([(1 << n) - 1; 10]);
    s.board.0[5] = 0;
    s
}

#[test]
fn empty_hold_advances_twice_and_a_swap_once() {
    let s = setup(0);
    let p = Action {
        hold: true,
        ..action(1, Drop::Down)
    };
    let queue = [Block::from(Piece::O), Piece::I.into()];
    assert!(s.play(&queue[..1], &p).is_err());
    let (s, e) = s.play(&queue, &p).unwrap();
    assert_eq!(
        (e.consumed, e.block.piece, s.hold),
        (2, Piece::I, Some(queue[0]))
    );
    let (s, e) = s.play(&queue[1..], &p).unwrap();
    assert_eq!(
        (e.consumed, e.block.piece, s.hold),
        (1, Piece::O, Some(queue[1]))
    );
    assert_eq!(s.level, 2);
}

#[test]
fn section_stop_line_bonus_and_torikan_use_the_real_lock_frame() {
    let current = [Block::from(Piece::I)];
    let p = action(1, Drop::Down);
    let (s, _) = setup(499).play(&current, &p).unwrap();
    assert_eq!(s.level, 499);
    for (n, lv) in [(1, 501), (2, 502), (3, 504), (4, 506)] {
        let (s, event) = well(499, n).play(&current, &p).unwrap();
        assert_eq!((s.level, event.lines), (lv, n));
    }
    for (style, limit, drop) in [
        (Style::Ars, 8880, Drop::Down),
        (Style::Srs, 10980, Drop::Up),
    ] {
        for (level, target) in [(499, limit), (999, limit * 2)] {
            for late in [false, true] {
                let mut s = well(level, 4);
                s.style = style;
                s.frames = target - s.entry as u32 - 1 + u32::from(late);
                let (s, _) = s.play(&current, &action(1, drop)).unwrap();
                assert_eq!(s.phase, if late { Phase::Torikan } else { Phase::Playing });
                if late {
                    assert_eq!(s.level, level + 1)
                }
            }
        }
    }
}

#[test]
fn the_rise_counter_carries_between_sections_and_copies_the_bottom_row() {
    let mut s = setup(599);
    s.rise = 18;
    s.board.0[0] = 1;
    let (s, event) = s.play(&[Piece::O.into()], &action(0, Drop::Down)).unwrap();
    assert!(!event.raised);
    assert_eq!(s.rise, 19);
    let mut s = well(599, 2);
    s.rise = 17;
    let (s, _) = s.play(&[Piece::I.into()], &action(1, Drop::Down)).unwrap();
    assert_eq!(s.rise, 16);
    let mut s = setup(600);
    s.rise = 17;
    s.board.0[0] = 1;
    let (s, event) = s.play(&[Piece::O.into()], &action(0, Drop::Down)).unwrap();
    assert!(event.raised);
    assert_eq!((s.rise, s.board.0[0], s.board.0[4]), (0, 3, 7));
}

#[test]
fn big_roll_is_timed_separately_and_uses_actual_two_by_two_cells() {
    let s = well(1299, 4);
    let (mut roll, _) = s.play(&[Piece::I.into()], &action(1, Drop::Down)).unwrap();
    assert_eq!(roll.phase, Phase::Big);
    assert_eq!(roll.level, 1300);
    assert_eq!(roll.board, Board::default());
    let time = roll.frames;
    roll.roll = 3238 - roll.entry as u32 - 1;
    let (end, ev) = roll
        .play(&[Piece::O.into()], &action(0, Drop::Down))
        .unwrap();
    assert!(ev.lock.big);
    assert_eq!(end.board.0, [0, 0, 15, 15, 15, 15, 0, 0, 0, 0]);
    assert_eq!(
        (end.phase, end.frames, end.roll),
        (Phase::Complete, time, 3238)
    );
    assert_eq!(end.grade(), "S13");
}

#[test]
fn bottom_copy_topout_still_has_a_valid_21_row_field() {
    let mut s = setup(500);
    s.rise = 19;
    s.board.0[0] = (1 << 21) - 1;
    let (s, _) = s.play(&[Piece::O.into()], &action(0, Drop::Down)).unwrap();
    assert_eq!(s.phase, Phase::TopOut);
    s.validate().unwrap();
}

#[test]
fn ti_clips_above_buffer_before_a_clear_can_pull_minos_back() {
    let mut s = setup(300);
    s.board = Board([1 << 18; 10]);
    s.board.0[5] = 1 << 17;
    let mut a = action(0, Drop::Down);
    a.path.inputs[0].turn = 1;
    let (n, e) = s.play(&[Piece::I.into()], &a).unwrap();
    assert_eq!(e.lines, 1);
    assert_eq!(n.board.0[5], 7 << 17);
}

#[test]
fn big_roll_spends_lock_slack_to_survive_but_main_clock_stays_fast() {
    use tgm::{Config, suggest};
    let q = [Piece::O.into()];
    for level in [1200, 1300] {
        let s = setup(level);
        let plan = suggest(&s, &q, Config::default()).unwrap().unwrap();
        let (_, e) = s.play(&q, &plan.action).unwrap();
        assert_eq!(e, plan.event);
        if level == 1300 {
            assert_eq!(e.lock.active, s.physics().speed.lock as u16);
        } else {
            assert!(e.lock.active < s.physics().speed.lock as u16);
        }
    }
    let mut s = setup(1300);
    s.roll = 3233;
    let p = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (end, e) = s.play(&q, &p.action).unwrap();
    assert_eq!(
        (e.expired, end.phase, end.locks),
        (true, Phase::Complete, 0)
    );
}

#[test]
fn survival_a3_rise_thresholds_and_bone_transition() {
    for (level, limit) in [(500, 20), (600, 18), (700, 10), (800, 9), (900, 8)] {
        for offset in [1, 2] {
            let mut s = setup(level);
            s.rise = limit - offset;
            s.board.0[0] = 1;
            let (after, event) = s.play(&[Piece::O.into()], &action(0, Drop::Down)).unwrap();
            assert_eq!(event.raised, offset == 1);
            assert_eq!(after.board.0[0], if event.raised { 3 } else { 1 });
        }
    }
    let s = well(999, 1);
    assert!(!s.bone_blocks());
    let (after, event) = s.play(&[Piece::I.into()], &action(1, Drop::Down)).unwrap();
    assert!(after.bone_blocks() && !event.raised);
    assert!(setup(1300).bone_blocks());
    assert!(!Position::new(Mode::TiMaster, Style::Srs, 999).bone_blocks());
}

#[test]
fn centered_big_is_opt_in_and_only_affects_big_roll() {
    let mut s = Position::new(Mode::Shirase, Style::Srs, 1300);
    let legacy = serde_json::to_value(&s).unwrap();
    assert!(legacy.get("centered_big").is_none());
    assert_eq!(serde_json::from_value::<Position>(legacy).unwrap(), s);
    let lock = |p: &Position| {
        p.play(&[Piece::O.into()], &action(0, Drop::Up))
            .unwrap()
            .1
            .lock
            .cells
    };
    assert_eq!(lock(&s), [(2, 0), (2, 2), (4, 0), (4, 2)]);
    s.centered_big = true;
    assert_eq!(lock(&s), [(4, 0), (4, 2), (6, 0), (6, 2)]);
    let mut main = Position::new(Mode::Shirase, Style::Srs, 1200);
    let original = lock(&main);
    main.centered_big = true;
    assert_eq!(lock(&main), original);
    let mut classic = setup(1300);
    let ars_lock = |p: &Position| {
        p.play(&[Piece::O.into()], &action(0, Drop::Down))
            .unwrap()
            .1
            .lock
            .cells
    };
    assert_eq!(ars_lock(&classic), [(2, 0), (2, 2), (4, 0), (4, 2)]);
    classic.centered_big = true;
    assert_eq!(ars_lock(&classic), [(4, 0), (4, 2), (6, 0), (6, 2)]);
}
