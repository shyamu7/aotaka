#![cfg(not(target_arch = "wasm32"))]

use tetrisbot::{
    Board, Piece,
    tgm::{Input, Motion, Path, Physics, Style},
};

#[test]
fn shirase_spawns_at_20g_and_locks_only_at_the_end_of_the_path() {
    let board = Board::default();
    let m = Motion::new(&board, Piece::O.into(), Physics::shirase(0, Style::Ars));
    let p = Path {
        inputs: vec![Input::default(); 18],
        ..Path::default()
    };
    let lock = m.replay(&p).unwrap();
    assert_eq!(lock.cells, [(4, 0), (4, 1), (5, 0), (5, 1)]);
    assert_eq!(lock.active, 18);
    for n in [17, 19] {
        assert!(
            m.replay(&Path {
                inputs: vec![Input::default(); n],
                ..p.clone()
            })
            .is_err()
        );
    }
}

use tetrisbot::tgm::{Charge, Drop, Entry};

fn key(x: i8, turn: i8, drop: Drop) -> Input {
    Input { x, turn, drop }
}

#[test]
fn precharge_is_bounded_by_entry_time_and_can_continue_over_a_lock() {
    let board = Board::default();
    let mut rules = Physics::shirase(300, Style::Ars);
    let p = Path {
        entry: Entry {
            x: 1,
            irs: 0,
            late: 0,
        },
        inputs: vec![
            key(1, 0, Drop::None),
            key(1, 0, Drop::None),
            key(1, 0, Drop::None),
            key(0, 0, Drop::Down),
        ],
    };
    // Six entry frames and DAS 8 inclusive. First repeat occurs on frame two.
    let run = |rules| {
        Motion::new(&board, Piece::O.into(), rules)
            .replay(&p)
            .unwrap()
    };
    assert_eq!(run(rules).cells[0], (6, 0));
    rules.charge = Charge { dir: 1, ticks: 3 };
    assert_eq!(run(rules).cells[0], (7, 0));
    rules.charge.dir = -1;
    assert_eq!(run(rules).cells[0], (6, 0));
    rules.entry = 0;
    assert_eq!(run(rules).cells[0], (5, 0));
}

#[test]
fn manual_locks_and_lock_resets_depend_on_style() {
    let board = Board::default();
    let sequence = |style, inputs| {
        Motion::new(&board, Piece::O.into(), Physics::shirase(1200, style)).replay(&Path {
            inputs,
            ..Path::default()
        })
    };
    assert!(sequence(Style::Ars, vec![key(0, 0, Drop::Up)]).is_err());
    assert!(sequence(Style::Srs, vec![key(0, 0, Drop::Down)]).is_err());
    assert!(sequence(Style::Srs, vec![key(0, 0, Drop::Up)]).is_ok());
    let mut steps = vec![Input::default(); 8];
    steps[2].x = -1;
    steps[3].x = 1;
    assert!(sequence(Style::Ars, steps.clone()).is_ok());
    assert!(sequence(Style::Srs, steps.clone()).is_err());
    steps.extend([Input::default(); 3]);
    assert!(sequence(Style::Srs, steps).is_ok());
}

#[test]
fn pre_rotation_happens_before_gravity_and_can_avoid_a_blocked_spawn() {
    let mut board = Board::default();
    board.0[3] = 1 << 19;
    let m = Motion::new(&board, Piece::I.into(), Physics::shirase(0, Style::Ars));
    let mut p = Path {
        inputs: vec![key(0, 0, Drop::Down)],
        ..Path::default()
    };
    assert!(m.replay(&p).is_err());
    p.entry.irs = 1;
    assert_eq!(
        m.replay(&p).unwrap().cells,
        [(5, 0), (5, 1), (5, 2), (5, 3)]
    );
    p.entry.irs = 2;
    assert!(m.replay(&p).is_err());
}

#[test]
fn o_reachability_matches_independent_descent_over_every_pair_of_pillars() {
    let (mut total, mut changed) = (0, 0);
    for a in 0..9 {
        for b in (a + 1)..10 {
            let mut board = Board::default();
            board.0[a] = 3;
            board.0[b] = 3;
            let m = Motion::new(&board, Piece::O.into(), Physics::shirase(0, Style::Ars));
            let mut actual = Vec::new();
            for (lock, path) in m.landings() {
                assert_eq!(m.replay(&path).unwrap(), lock);
                actual.push(lock.cells[0]);
            }
            actual.sort_unstable();
            let y = |x: usize| {
                if (board.0[x] | board.0[x + 1]) == 0 {
                    0
                } else {
                    2
                }
            };
            let mut left = 4;
            let mut right = 4;
            while left > 0 && y(left - 1) <= y(left) {
                left -= 1;
            }
            while right < 8 && y(right + 1) <= y(right) {
                right += 1;
            }
            let expected: Vec<_> = (left..=right).map(|x| (x as u8, y(x))).collect();
            assert_eq!(actual, expected, "pillars {a} and {b}");
            total += actual.len();
            changed += usize::from(actual.len() < 9);
        }
    }
    assert_eq!((total, changed), (267, 38));
}

#[test]
fn paths_all_replay_across_styles_gravity_and_lock_speeds() {
    for style in [Style::Ars, Style::Srs] {
        for level in [0, 300, 1200, 1300] {
            let rules = Physics::shirase(level, style);
            for piece in [
                Piece::I,
                Piece::O,
                Piece::T,
                Piece::J,
                Piece::L,
                Piece::S,
                Piece::Z,
            ] {
                let board = Board::default();
                let m = Motion::new(&board, piece.into(), rules);
                let paths = m.landings();
                let min = if level == 1300 {
                    1
                } else {
                    match piece {
                        Piece::O => 9,
                        Piece::I | Piece::S | Piece::Z => 17,
                        _ => 34,
                    }
                };
                assert!(
                    paths.len() >= min,
                    "{style:?} {level} {piece:?} got {}",
                    paths.len()
                );
                for (lock, path) in paths {
                    assert_eq!(m.replay(&path).unwrap(), lock);
                }
            }
        }
    }
}

#[test]
fn classic_t_prefers_a_legal_floor_kick_then_locks_on_the_next_turn() {
    let mut board = Board::default();
    board.0[3] = 1;
    board.0[5] = 1;
    let m = Motion::new(&board, Piece::T.into(), Physics::shirase(0, Style::Ars));
    let mut path = Path {
        entry: Entry {
            x: 0,
            irs: 1,
            late: 0,
        },
        inputs: vec![key(0, 1, Drop::Down)],
    };
    assert_eq!(
        m.replay(&path).unwrap().cells,
        [(3, 1), (4, 1), (4, 2), (5, 1)]
    );
    path.inputs = vec![key(0, 1, Drop::None), key(0, 1, Drop::None)];
    assert_eq!(m.replay(&path).unwrap().active, 2);
}

#[test]
fn world_caps_rotations_while_classic_uses_step_reset() {
    let board = Board::default();
    let mut path = Path {
        inputs: vec![Input::default()],
        ..Path::default()
    };
    path.inputs
        .extend((0..8).map(|i| key(0, if i % 2 == 0 { 1 } else { -1 }, Drop::None)));
    let check =
        |style| Motion::new(&board, Piece::T.into(), Physics::shirase(0, style)).replay(&path);
    assert!(check(Style::Ars).is_err());
    assert_eq!(check(Style::Srs).unwrap().active, 9);
}

#[test]
fn ae_i_starts_one_row_below_the_top_of_the_two_row_spawn_area() {
    use tetrisbot::tgm::{Mode, Position};
    for (mode, y) in [(Mode::AeMaster, 19), (Mode::Shiranui, 20)] {
        for style in [Style::Srs, Style::Ars] {
            let mut s = Position::new(mode, style, 0);
            s.board.0[5] = 1 << y;
            let m = Motion::new(&s.board, Piece::I.into(), s.physics());
            let p = Path {
                entry: Entry::default(),
                inputs: vec![key(
                    0,
                    0,
                    if style == Style::Ars {
                        Drop::ExtraUp
                    } else {
                        Drop::Up
                    },
                )],
            };
            assert!(m.replay(&p).is_err());
        }
    }
}

#[test]
fn ae_resets_stop_at_the_section_limit_then_require_a_step_down() {
    use tetrisbot::tgm::{Mode, Position};
    let empty = Board::default();
    for (level, resets) in [(899, 16), (900, 8), (1199, 8), (1200, 0)] {
        let rules = Position::new(Mode::AeMaster, Style::Srs, level).physics();
        let m = Motion::new(&empty, Piece::O.into(), rules);
        let end = (rules.speed.lock as usize) + resets;
        let mut p = Path {
            inputs: vec![Input::default(); end],
            ..Default::default()
        };
        for i in 1..end {
            p.inputs[i].x = if i % 2 == 0 { 1 } else { -1 };
        }
        assert_eq!(m.replay(&p).unwrap().active as usize, end);
        p.inputs.pop();
        assert!(m.replay(&p).is_err());
    }
}

#[test]
fn legacy_repeats_buy_lock_time_and_diagonal_up_preserves_charge_without_moving() {
    use tetrisbot::tgm::{Mode, Position};
    let empty = Board::default();
    let mut s = Position::new(Mode::AeMaster, Style::Srs, 0);
    s.entry = 15;
    let mut p = Path {
        entry: Entry {
            x: 1,
            irs: 0,
            late: 0,
        },
        inputs: vec![Input::default(); 20],
    };
    p.inputs[..4].fill(key(1, 0, Drop::None));
    let run = |s: &Position, p: &Path| Motion::new(&empty, Piece::O.into(), s.physics()).replay(p);
    assert_eq!(run(&s, &p).unwrap().cells[0], (8, 0));
    s.legacy = true;
    assert!(run(&s, &p).is_err());
    p.inputs.extend([Input::default(); 3]);
    assert_eq!(run(&s, &p).unwrap().active, 23);
    p.inputs = vec![key(1, 0, Drop::Up)];
    assert!(run(&s, &p).is_err());
    s.diagonals = true;
    let lock = run(&s, &p).unwrap();
    assert_eq!(
        (lock.cells[0], lock.charge.dir, lock.charge.ticks),
        ((4, 0), 1, 14)
    );
}
