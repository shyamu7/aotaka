#![cfg(not(target_arch = "wasm32"))]
use tetrisbot::{
    Piece,
    tgm::{Action, Controls, Drop, Entry, Input, Mode, Path, Position, Style},
};

fn state(mode: Mode) -> Position {
    let mut s = Position::new(mode, Style::Ars, 300);
    s.controls = Some(Controls::default());
    s.entry = 9;
    s
}

fn key(x: i8, turn: i8) -> Input {
    Input {
        x,
        turn,
        ..Default::default()
    }
}
fn plan(x: i8, irs: i8, mut keys: Vec<Input>) -> Action {
    keys.push(Input {
        drop: Drop::Down,
        ..Default::default()
    });
    Action {
        hold: false,
        pre_hold_irs: None,
        path: Path {
            entry: Entry { x, irs, late: 0 },
            inputs: keys,
        },
    }
}

#[test]
fn held_buttons_need_a_release_or_a_distinct_binding() {
    let visible = [Piece::T.into(), Piece::L.into()];
    let one = key(0, 1);
    let two = key(0, 2);
    let neutral = Input::default();
    let mut s = state(Mode::AeMaster);
    for path in [
        plan(0, 0, vec![one, two]),
        plan(0, 2, vec![one]),
        plan(0, 0, vec![two, two]),
        plan(1, 0, vec![key(-1, 0)]),
    ] {
        assert!(s.play(&visible, &path).is_err(), "{path:?}");
    }
    assert!(s.play(&visible, &plan(0, 1, vec![one, one])).is_ok());
    s.controls.as_mut().unwrap().single = true;
    assert!(s.play(&visible, &plan(0, 1, vec![one])).is_err());
    assert!(s.play(&visible, &plan(0, 1, vec![neutral, one])).is_ok());
    assert!(s.play(&visible, &plan(0, 0, vec![two])).is_err());
    let mut ti = state(Mode::Shirase);
    assert!(ti.play(&visible, &plan(0, 0, vec![one, one])).is_err());
    assert!(
        ti.play(&visible, &plan(0, 0, vec![one, neutral, one]))
            .is_ok()
    );
    ti.entry = 0;
    assert!(ti.play(&visible, &plan(0, 1, vec![])).is_err());
    let mut ihs = plan(0, 0, vec![]);
    ihs.hold = true;
    assert!(ti.play(&visible, &ihs).is_err());
}

#[test]
fn every_planned_landing_is_executable_after_losing_one_entry_frame() {
    use tetrisbot::tgm::Motion;
    let mut checked = 0;
    for (mode, level) in [
        (Mode::Shirase, 300),
        (Mode::TiMaster, 700),
        (Mode::AeMaster, 900),
        (Mode::Shiranui, 0),
    ] {
        for style in [Style::Ars, Style::Srs] {
            for (entry, arr, single) in [(0, 1, false), (6, 1, false), (9, 2, true), (13, 3, false)]
            {
                let mut s = Position::new(mode, style, level);
                s.entry = entry;
                s.controls = Some(Controls {
                    arr,
                    single,
                    ..Default::default()
                });
                for piece in [Piece::T, Piece::I, Piece::J, Piece::O] {
                    let mut rules = s.physics();
                    let m = Motion::new(&s.board, piece.into(), rules);
                    rules.controls.as_mut().unwrap().lead += 1;
                    let late = Motion::new(&s.board, piece.into(), rules);
                    let paths = m.landings();
                    assert!(!paths.is_empty());
                    for (lock, route) in paths {
                        assert_eq!(m.replay(&route), Ok(lock), "{mode:?} {style:?} {route:?}");
                        // One delayed directional sample changes neither spawn
                        // nor the clocks. Keep IRS unchanged for this check.
                        if route.entry.x != 0 {
                            assert_eq!(
                                late.replay(&route),
                                Ok(lock),
                                "{mode:?} {style:?} {route:?}"
                            );
                        }
                        checked += 1;
                    }
                }
            }
        }
    }
    assert!(checked > 1000);
}

#[test]
fn an_empty_entry_has_no_unseen_charge_or_held_buttons() {
    use tetrisbot::tgm::{Button, ButtonFrame, Charge};
    let mut s = state(Mode::Shirase);
    s.entry = 0;
    s.charge = Charge { dir: 1, ticks: 7 };
    assert!(s.validate().is_err());
    s.charge = Charge::default();
    s.validate().unwrap();
    let sample = ButtonFrame {
        frame: 1,
        down: vec![Button::Right, Button::Down],
    };
    let repeat = ButtonFrame {
        frame: 1,
        down: vec![Button::Right, Button::Right],
    };
    assert!(!sample.matches(&repeat));
    assert!(!repeat.matches(&sample));
    assert!(!repeat.matches(&repeat));
}

#[test]
fn a_sonic_drop_can_reach_the_far_well_after_five_charged_updates() {
    use tetrisbot::{Board, tgm::Motion};
    let mut s = state(Mode::TiMaster);
    s.level = 82;
    s.entry = 27;
    s.board = Board([3, 255, 255, 1023, 2047, 4095, 1023, 1023, 511, 0]);
    let m = Motion::new(&s.board, Piece::I.into(), s.physics());
    let mut keys = vec![key(-1, 0); 5];
    keys.push(Input {
        drop: Drop::Up,
        ..Default::default()
    });
    keys.push(Input::default());
    let path = plan(-1, 1, keys).path;
    let target = m.replay(&path).unwrap();
    assert_eq!(target.cells, [(0, 2), (0, 3), (0, 4), (0, 5)]);
    let choices = m.landings();
    assert!(
        choices
            .iter()
            .any(|(l, _)| l.cells == target.cells && l.active <= target.active),
        "missing the far well among {} choices",
        choices.len()
    );
}
