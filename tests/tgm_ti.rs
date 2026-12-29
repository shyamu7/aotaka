#![cfg(not(target_arch = "wasm32"))]
use tetrisbot::{
    Board, Piece,
    tgm::{Action, Drop, Entry, Input, Mode, Path, Phase, Position, Style, TiGrade},
};

fn setup(level: u16) -> Position {
    Position::new(Mode::TiMaster, Style::Srs, level)
}

#[test]
fn the_fifteen_minute_timer_enforces_shirase_speed_at_the_next_decision() {
    let mut s = setup(570);
    let fast = tetrisbot::tgm::Speed::shirase(600);
    s.frames = 53999;
    assert_ne!(s.physics().speed, fast);
    s.frames = 54000;
    assert_eq!(s.physics().speed, fast);
}

#[test]
fn level_multiplier_uses_the_line_clear_but_not_next_piece_progress() {
    for (lv, old) in [(249, 10), (499, 20), (749, 30)] {
        assert_eq!(clear(setup(lv - 1), 1).ti.points, old);
        assert_eq!(clear(setup(lv), 1).ti.points, old + 10);
    }
}

#[test]
fn natural_x70_is_timed_at_next_spawn_but_a_clear_reaches_it_immediately() {
    for (level, n, cool) in [(69, 0, false), (69, 1, true), (68, 1, false)] {
        let mut s = setup(level);
        s.frames = 52 * 60 - 1;
        assert_eq!(clear(s, n).ti.split.is_some(), cool);
    }
}

fn clear(mut s: Position, n: u8) -> Position {
    s.board = Board([(1 << n) - 1; 10]);
    s.board.0[5] = 0;
    let action = Action {
        hold: false,
        pre_hold_irs: None,
        path: Path {
            entry: Entry {
                x: 0,
                irs: 1,
                late: 0,
            },
            inputs: vec![Input {
                x: 0,
                turn: 0,
                drop: Drop::Up,
            }],
        },
    };
    let (s, event) = s.play(&[Piece::I.into()], &action).unwrap();
    assert_eq!(event.lines, n);
    s
}

#[test]
fn cool_is_earned_at_70_but_only_applied_on_section_completion() {
    let mut s = setup(69);
    s.frames = 40 * 60 - 1;
    let mut s = clear(s, 1);
    assert_eq!(s.ti.cools, 0);
    assert_eq!(s.ti.split, Some(2400));
    s.level = 99;
    let mut s = clear(s, 1);
    assert_eq!(s.ti.cools, 1);
    assert_eq!(s.physics().speed.gravity, 4); // speed 201, not 101
    s.level = 169;
    s.entry = 0;
    s.frames = s.section_start + 42 * 60 - 1;
    let pass = clear(s.clone(), 1);
    s.frames += 1;
    let miss = clear(s, 1);
    assert_eq!(pass.ti.split, Some(2520));
    assert_eq!(miss.ti.split, None);
}

#[test]
fn internal_points_round_before_level_multiplier_and_discard_excess() {
    let mut s = setup(500);
    s.ti.internal = 10;
    s.ti.combo = 1;
    assert_eq!(clear(s.clone(), 2).ti.points, 45);
    s.ti.points = 60;
    let n = clear(s, 2);
    assert_eq!((n.ti.internal, n.ti.points, n.ti.boost()), (11, 0, 7));
}

#[test]
fn regret_and_cool_can_coexist_and_regret_does_not_repeat_the_same_penalty() {
    let mut s = setup(99);
    s.frames = 91 * 60;
    s.ti.internal = 18;
    s.ti.split = Some(2400);
    let mut s = clear(s, 1);
    assert_eq!(
        (s.ti.cools, s.regrets, s.ti.internal, s.ti.points),
        (1, 1, 17, 0)
    );
    s.level = 199;
    s.frames += 80 * 60;
    let s = clear(s, 1);
    assert_eq!((s.regrets, s.ti.internal), (2, 17));
}

#[test]
fn invisible_is_gated_and_the_last_six_grades_do_not_bypass_the_exam() {
    let mut s = setup(998);
    assert_eq!(clear(s.clone(), 0).level, 998);
    s.ti.internal = 31;
    s.ti.cools = 9;
    s.ti.enrolled = false;
    assert_eq!(clear(s.clone(), 1).phase, Phase::Fading);
    s.ti.enrolled = true;
    let mut roll = clear(s, 1);
    assert_eq!(
        (roll.phase, roll.level, roll.board),
        (Phase::Invisible, 999, Board::default())
    );
    for n in [4, 4, 4, 4, 2] {
        roll = clear(roll, n);
    }
    roll.roll = 3238 - roll.entry as u32 - 1;
    let mut end = clear(roll, 2);
    assert_eq!((end.phase, end.ti.roll_points), (Phase::Complete, 600));
    assert_eq!(end.grade(), "MM");
    assert_eq!(end.ti.potential(), 32);
    end.ti.qualified = 31;
    end.ti.exam = Some(32);
    assert_eq!(end.grade(), "GM");
    assert_eq!(end.ti.exam_target([32, 32, 32, 32, 29, 30, 31]), Some(32));
    assert_eq!(end.ti.exam_target([32, 32, 32, 31, 29, 30, 31]), None);
    assert_eq!(TiGrade::default().exam_target([32; 7]), Some(31));
}

#[test]
fn master_keeps_a_clean_well_and_an_i_in_reserve_when_only_one_line_is_ready() {
    use tetrisbot::tgm::{Config, suggest};
    let mut s = setup(300);
    s.board = Board([1, 1, 1, 1, 1, 1, 1, 1, 1, 0]);
    let q = [Piece::I.into(), Piece::O.into()];
    let plan = suggest(&s, &q, Config::default()).unwrap().unwrap();
    let (n, e) = s.play(&q, &plan.action).unwrap();
    assert_eq!((n.board.0[9], e.lines, n.hold), (0, 0, Some(q[0])));
}

#[test]
fn pacing_uses_replayable_waits_without_crossing_the_cool_deadline() {
    use tetrisbot::tgm::{Config, suggest};
    let mut s = setup(69);
    s.frames = 1480;
    let q = [Piece::O.into()];
    let run = |s: &Position| suggest(s, &q, Config::default()).unwrap().unwrap();
    let plan = run(&s);
    assert!(plan.event.lock.active > 1);
    assert_eq!(s.play(&q, &plan.action).unwrap().1, plan.event);
    s.frames = 3119 - s.physics().speed.are as u32;
    let urgent = run(&s);
    assert_eq!(urgent.event.lock.active, 1);
    assert_eq!(s.play(&q, &urgent.action).unwrap().0.ti.split, Some(3120));
}

#[test]
fn ordinary_roll_points_cannot_produce_a_gm_exam_record() {
    let mut t = TiGrade {
        internal: 31,
        cools: 8,
        roll_points: 900,
        ..Default::default()
    };
    assert_eq!(t.potential(), 31);
    t.cools = 9;
    assert_eq!(t.potential(), 32);
}

#[test]
fn only_promotion_attempts_bypass_the_seven_minute_gate() {
    let mut s = setup(499);
    s.frames = 7 * 60 * 60 - 1;
    assert_eq!(clear(s.clone(), 1).phase, Phase::Playing);
    s.frames += 1;
    let late = clear(s.clone(), 1);
    assert_eq!((late.level, late.phase), (500, Phase::Torikan));
    s.ti.exam = Some(5);
    assert_eq!(clear(s, 1).phase, Phase::Playing);
}

#[test]
fn reject_impossible_grade_state_before_it_can_generate_a_tenth_cool_or_a_fake_exam() {
    let mut s = setup(998);
    s.ti.cools = 9;
    s.ti.split = Some(1500);
    assert!(s.validate().is_err());
    s.ti.split = None;
    s.ti.exam = Some(32);
    assert!(s.validate().is_err());
    s.ti.qualified = 31;
    assert!(s.validate().is_ok());
    s.ti.enrolled = false;
    assert!(s.validate().is_err());
}

#[test]
fn no_roll_credit_before_the_roll_or_gm_from_an_inconsistent_fading_snapshot() {
    let mut s = setup(998);
    s.ti.cools = 9;
    s.ti.internal = 31;
    s.ti.qualified = 31;
    s.ti.exam = Some(32);
    s.ti.roll_points = 600;
    assert!(s.validate().is_err());
    s.level = 999;
    s.roll = 3200;
    s.phase = Phase::Fading;
    assert!(s.validate().is_err());
    s.phase = Phase::Invisible;
    assert!(s.validate().is_ok());
    s.phase = Phase::Fading;
    s.ti.internal = 26;
    assert!(s.validate().is_ok());
}
