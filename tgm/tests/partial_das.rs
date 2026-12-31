use tgm::{
    Action, Board, Charge, Controls, Drop, Entry, Input, Mode, Motion, Path, Piece, Position, Style,
};

fn short(mode: Mode, style: Style) -> Position {
    let level = if mode == Mode::TiMaster { 900 } else { 1200 };
    let mut s = Position::new(mode, style, level);
    if mode == Mode::TiMaster {
        s.ti.cools = 1;
    }
    s.controls = Some(Controls::default());
    s.entry = s.physics().speed.are;
    s
}

fn check_edge(s: &Position, late: bool) {
    let visible = [Piece::O.into()];
    let m = Motion::new(&s.board, visible[0], s.physics());
    let base = m.landings();
    assert!(base.iter().all(|(_, p)| p.entry.x == 0));
    let paths = m.partial_landings(0, late).unwrap();
    let (l, p) = paths
        .iter()
        .find(|(l, _)| l.cells.iter().any(|c| c.0 == 9))
        .unwrap();
    assert_eq!(
        p.entry,
        Entry {
            x: 1,
            irs: 0,
            late: late.into()
        }
    );
    assert_eq!(l.active, 5 + u16::from(late));
    assert_eq!(m.replay(p), Ok(*l));
    let action = Action {
        hold: false,
        path: p.clone(),
    };
    let samples = s.button_schedule(&visible, &action).unwrap();
    assert_eq!(
        samples.iter().position(|x| !x.down.is_empty()),
        Some(1 + usize::from(late))
    );
    let (_, _, frames) = s.play_with_frames(&visible, &action).unwrap();
    assert_eq!(frames[usize::from(late)].cells, frames[0].cells);
    assert_ne!(frames[usize::from(late) + 1].cells, frames[0].cells);
}

#[test]
fn inclusive_das_and_one_frame_delay() {
    for mode in [Mode::TiMaster, Mode::Shirase] {
        for style in [Style::Ars, Style::Srs] {
            let s = short(mode, style);
            assert_eq!(s.entry, s.physics().speed.das);
            check_edge(&s, false);
            check_edge(&s, true);
        }
    }
}

#[test]
fn old_clear_window_new_das() {
    for style in [Style::Ars, Style::Srs] {
        let mut s = Position::new(Mode::Shirase, style, 499);
        s.controls = Some(Controls::default());
        s.entry = 6;
        s.board = Board([1; 10]);
        s.board.0[5] = 0;
        let visible = [Piece::I.into()];
        let m = Motion::new(&s.board, visible[0], s.physics());
        let (next, event) = m
            .landings()
            .into_iter()
            .filter_map(|(_, path)| s.play(&visible, &Action { hold: false, path }).ok())
            .find(|(_, e)| e.lines == 1)
            .unwrap();
        assert_eq!(
            (event.lines, next.entry, next.physics().speed.das),
            (1, 10, 6)
        );
        let m = Motion::new(&next.board, Piece::O.into(), next.physics());
        for late in [false, true] {
            let paths = m.partial_landings(s.physics().speed.clear, late).unwrap();
            assert!(paths.iter().any(|(_, p)| p.entry.x != 0));
            for (l, p) in paths {
                if p.entry.x != 0 {
                    assert_eq!(p.entry.late, 3 + u8::from(late));
                }
                assert_eq!(m.replay(&p), Ok(l));
            }
        }
    }
}

#[test]
fn neutral_release_required_before_reversal() {
    for style in [Style::Ars, Style::Srs] {
        let mut s = short(Mode::Shirase, style);
        s.charge = Charge { dir: -1, ticks: 6 };
        let m = Motion::new(&s.board, Piece::O.into(), s.physics());
        let mut p = Path {
            entry: Entry {
                x: 1,
                ..Default::default()
            },
            inputs: vec![
                Input {
                    x: -1,
                    ..Default::default()
                },
                Input {
                    drop: if style == Style::Ars {
                        Drop::Down
                    } else {
                        Drop::Up
                    },
                    ..Default::default()
                },
            ],
        };
        assert!(m.replay(&p).is_err());
        p.inputs.insert(0, Input::default());
        let lock = m.replay(&p).unwrap();
        assert_eq!(lock.cells.iter().map(|c| c.0).min(), Some(3));
        assert_eq!(lock.charge, Charge::default());
        assert!(m.partial_landings(7, false).is_err());
        assert_eq!(m.partial_landings(5, true).unwrap(), m.landings());
    }
}

#[test]
fn legacy_entry_and_excluded_animation_round_trip() {
    let legacy = r#"{"x":1,"irs":0}"#;
    let e: Entry = serde_json::from_str(legacy).unwrap();
    assert_eq!(serde_json::to_string(&e).unwrap(), legacy);
    for style in [Style::Ars, Style::Srs] {
        let mut s = short(Mode::TiMaster, style);
        let speed = s.physics().speed;
        s.entry = speed.clear + speed.line_are;
        let visible = [Piece::O.into()];
        let m = Motion::new(&s.board, visible[0], s.physics());
        let (_, path) = m
            .partial_landings(speed.clear, true)
            .unwrap()
            .into_iter()
            .find(|(_, p)| p.entry.x != 0)
            .unwrap();
        let encoded = serde_json::to_string(&path).unwrap();
        assert_eq!(serde_json::from_str::<Path>(&encoded).unwrap(), path);
        let samples = s
            .button_schedule(&visible, &Action { hold: false, path })
            .unwrap();
        assert_eq!(
            samples.iter().position(|f| !f.down.is_empty()),
            Some(usize::from(speed.clear) + 1)
        );
    }
}
