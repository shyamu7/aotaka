use tetrisbot::{
    Board, Piece, Spin,
    games::tetrio::{
        movement::{
            Field, Timing,
            physics::{Flight, Handling},
        },
        planner::{Pace, Policy, Position, Search, SearchObserver, Selection, Turn},
    },
};

struct Slot {
    piece: Piece,
    cols: [u64; 10],
    path: &'static str,
    kick: (char, (i8, i8)),
    roof: u64,
}

const SLOTS: [Slot; 3] = [
    Slot {
        piece: Piece::L,
        cols: [1, 1, 1, 1, 8, 15, 1, 1, 1, 1],
        path: "LLSRAH",
        kick: ('A', (1, 0)),
        roof: 48,
    },
    Slot {
        piece: Piece::J,
        cols: [1, 1, 1, 15, 8, 1, 1, 1, 1, 1],
        path: "RRSLCH",
        kick: ('C', (-1, 0)),
        roof: 48,
    },
    Slot {
        piece: Piece::L,
        cols: [1, 1, 1, 7, 4, 5, 5, 1, 1, 1],
        path: "RRRASCFH",
        kick: ('F', (-1, 0)),
        roof: 24,
    },
];

type Offset = (i8, i8);
#[path = "../crates/games/tetrio/src/kicks.rs"]
mod kicks;

// Share just the published offsets. Walk unit cells, with no timing or
// deadline, so a failure even here rules out a longer airborne detour.
// The fixtures all have an unobstructed spawn. Accept a dig or, if the
// previous piece cleared, any clear regardless of the spin classification.
fn scalar_can_clear(
    field: Field,
    piece: Piece,
    disabled: Option<char>,
    previous_clear: bool,
) -> bool {
    scalar_without(field, piece, disabled, previous_clear, None)
}

fn scalar_without(
    field: Field,
    piece: Piece,
    disabled: Option<char>,
    previous_clear: bool,
    skip: Option<(Piece, u8, u8, usize)>,
) -> bool {
    let north = match piece {
        Piece::J => [(-1, 0), (0, 0), (1, 0), (-1, 1)],
        Piece::L => [(-1, 0), (0, 0), (1, 0), (1, 1)],
        Piece::T => [(-1, 0), (0, 0), (1, 0), (0, 1)],
        Piece::I => [(-1, 0), (0, 0), (1, 0), (2, 0)],
        Piece::O => [(0, 0), (1, 0), (0, 1), (1, 1)],
        Piece::S => [(-1, 0), (0, 0), (0, 1), (1, 1)],
        Piece::Z => [(-1, 1), (0, 1), (0, 0), (1, 0)],
    };
    let cells = |(x, y, r): (i8, i8, u8)| {
        north.map(|(mut a, mut b)| {
            for _ in 0..r {
                (a, b) = (b + i8::from(piece == Piece::I), -a);
            }
            (x + a, y + b)
        })
    };
    let fits = |p| {
        cells(p).into_iter().all(|(x, y)| {
            (0..10).contains(&x)
                && (0..40).contains(&y)
                && field.board.0[x as usize] & (1u64 << y) == 0
        })
    };
    let mut pending = vec![(4, 21, 0)];
    assert!(fits(pending[0]));
    let mut seen = std::collections::BTreeSet::new();
    while let Some(p @ (x, y, r)) = pending.pop() {
        if !seen.insert(p) {
            continue;
        }
        if !fits((x, y - 1, r)) {
            let placed = cells(p);
            for (_, row) in placed {
                if (previous_clear || field.garbage & (1 << row) != 0)
                    && (0..10).all(|col| {
                        field.board.0[col as usize] & (1 << row) != 0
                            || placed.contains(&(col, row))
                    })
                {
                    return true;
                }
            }
        }
        for next in [(x - 1, y, r), (x + 1, y, r), (x, y - 1, r)] {
            if fits(next) {
                pending.push(next);
            }
        }
        for (key, turn) in [('A', 3), ('C', 1), ('F', 2)] {
            if piece == Piece::O || disabled == Some(key) {
                continue;
            }
            let to = (r + turn) % 4;
            if let Some(next) = kicks::offsets(piece == Piece::I, r, to)
                .iter()
                .enumerate()
                .filter(|(index, _)| skip != Some((piece, r, to, *index)))
                .map(|(_, (dx, dy))| (x + dx, y + dy, to))
                .find(|&p| fits(p))
            {
                pending.push(next);
            }
        }
    }
    false
}

#[test]
fn each_garbage_slot_requires_its_own_kick_direction() {
    for s in SLOTS {
        let field = Field {
            board: Board(s.cols),
            garbage: 1,
        };
        assert!(scalar_can_clear(field, s.piece, None, false));
        assert!(
            !scalar_can_clear(field, s.piece, Some(s.kick.0), false),
            "{:?}",
            s.kick
        );
    }
}

#[derive(Default)]
struct Trace {
    generated: Vec<Vec<Turn>>,
    kept: Vec<Vec<Turn>>,
    chosen: Vec<Turn>,
}

impl SearchObserver for Trace {
    fn begin(&mut self) {
        *self = Self::default();
    }
    fn candidate(&mut self, prefix: &[Turn], t: &Turn, _: i64, kept: bool) {
        let queue = if kept {
            &mut self.kept
        } else {
            &mut self.generated
        };
        queue.push(prefix.iter().cloned().chain([t.clone()]).collect());
    }
    fn chosen(&mut self, turns: &[Turn]) {
        self.chosen = turns.to_vec();
    }
}

#[test]
fn overrun_l_dig_keeps_its_lock_time_at_the_root_and_on_the_next_ply() {
    use Piece::*;
    // Extend the observed L position backwards by a synthetic ordinary
    // single, so both layers must reach the same clock and board.
    let board = Board([3, 0, 21, 29, 31, 31, 31, 15, 7, 15]);
    let mut before = Position {
        field: Field { board, garbage: 1 },
        frame: 409,
        hold: Some(O),
        ..Default::default()
    };
    for x in [0, 1, 2, 3, 8, 9] {
        before.field.board.0[x] |= 1 << 5;
    }
    for frame in 1..=23 {
        before
            .duel
            .step(frame, [Some(Default::default()), None])
            .unwrap();
    }
    let q = [I, L, Z, J, J, T];
    let cfg = Search {
        workers: 1,
        width: 80,
        depth: 2,
        pace: Pace::new(3.375).unwrap(),
        ..Default::default()
    };
    let mut trace = Trace::default();
    before.decide_observed(&q, cfg, Selection::Base, None, Some(&mut trace));
    let route = trace
        .generated
        .iter()
        .find(|v| {
            v.len() == 2
                && v[0].piece == I
                && v[0].landing.after.board == board
                && v[1].piece == L
                && v[1].landing.cells == [(1, 0), (1, 1), (2, 1), (3, 1)]
        })
        .unwrap();
    let mut root = before;
    let first = root
        .play_path(&q, false, &route[0].landing.path, cfg)
        .unwrap();
    assert_eq!(first, route[0]);
    assert_eq!(root.frame, 427);
    assert!(root.last_clear);
    let mut second = Trace::default();
    root.decide_observed(
        &q[1..],
        Search { depth: 1, ..cfg },
        Selection::Base,
        None,
        Some(&mut second),
    );
    let t = &route[1];
    assert!(second.generated.iter().any(|v| &v[0] == t));
    assert_eq!(t.landing.lock.spin(), Spin::Mini);
    assert_eq!(t.landing.lock.garbage_lines, 1);
    assert_eq!(t.outcome.combo, Some(1));
    assert!(t.frame > 445 && t.frame <= 445 + 48);
    assert_eq!(
        Some(t),
        root.play_path(&q[1..], false, &t.landing.path, cfg)
            .as_ref()
    );
}

#[test]
fn a_visible_z_can_recover_the_o_cover_before_a_t_double() {
    use Piece::*;
    use tetrisbot::games::tetrio::Lock;
    // Replay 495 / 1, just before #103. Recreate the public counters only.
    let mut p = Position {
        frame: 1563,
        hold: Some(O),
        ..Position::default()
    };
    p.field.board = Board([31, 31, 31, 5, 0, 1, 7, 15, 15, 511]);
    for frame in 1..=102 {
        let lines = if (81..=101).contains(&frame) && frame % 2 == 1 {
            4
        } else {
            0
        };
        p.duel
            .step(
                frame,
                [
                    Some(Lock {
                        lines,
                        ..Lock::default()
                    }),
                    None,
                ],
            )
            .unwrap();
    }
    assert_eq!((p.locks(), p.b2b()), (102, Some(10)));
    let q = [Z, T, L, O, J, T];
    let cfg = Search {
        pace: Pace::new(3.5).unwrap(),
        policy: Policy::Free,
        width: 8,
        depth: 3,
        workers: 1,
        ..Search::default()
    };
    let cover = [(5, 3), (5, 4), (6, 3), (6, 4)];
    let root = |ts: &&Vec<Turn>| ts.len() == 1 && ts[0].hold && ts[0].landing.cells == cover;
    for mode in [Selection::Horizon, Selection::Roof, Selection::AllSpin] {
        let mut trace = Trace::default();
        let d = p.decide_observed(&q, cfg, mode, None, Some(&mut trace));
        assert_eq!(d.depth, 3);
        assert_eq!(trace.generated.iter().position(|v| root(&v)), Some(19));
        assert_eq!(trace.kept.iter().filter(|v| v.len() == 1).count(), 8);
        assert_eq!(
            trace.kept.iter().filter(root).count(),
            usize::from(mode == Selection::AllSpin)
        );
        if mode != Selection::AllSpin {
            continue;
        }
        assert_eq!(trace.chosen[0].landing.cells, cover);
        let expected = [
            (O, 0, Spin::None, 0, 10),
            (Z, 2, Spin::Mini, 2, 11),
            (T, 2, Spin::Full, 6, 12),
        ];
        let mut played = p.clone();
        for (i, (piece, lines, spin, attack, level)) in expected.into_iter().enumerate() {
            let t = &trace.chosen[i];
            assert!(t.hold);
            assert_eq!(
                (t.piece, t.landing.lock.lines, t.landing.lock.spin()),
                (piece, lines, spin)
            );
            assert_eq!(t.outcome.raw.iter().sum::<u64>(), attack);
            assert_eq!(t.outcome.b2b, Some(level));
            assert_eq!(
                played
                    .play_path(&q[i..], true, &t.landing.path, cfg)
                    .as_ref(),
                Some(t)
            );
        }
        assert_eq!(
            played
                .field
                .board
                .0
                .iter()
                .map(|c| 64 - c.leading_zeros() - c.count_ones())
                .sum::<u32>(),
            0
        );
        let parallel = Search { workers: 3, ..cfg };
        assert_eq!(p.decide(&q, parallel, mode, None).input, d.input);
    }
}

#[test]
fn real_digs_cannot_substitute_a_different_rotation_or_the_other_piece() {
    use Piece::*;
    // Local v2, 2.45 PPS. Each start is the frame after any Hold.
    // Seed 1365280603 P1 #222 and seed 1340389211 P1 #372 and #515.
    for (cols, garbage, piece, other, start, pre, key, path, lines) in [
        (
            [14, 127, 55, 7, 1, 31, 63, 63, 31, 7],
            7,
            J,
            O,
            5413,
            false,
            'A',
            "ASA....................H",
            1,
        ),
        (
            [3, 7, 7, 15, 15, 4, 1, 3, 3, 7],
            1,
            Z,
            T,
            9086,
            false,
            'C',
            "RSC.....................H",
            2,
        ),
        (
            [7, 3, 15, 8, 3, 3, 3, 3, 3, 3],
            3,
            L,
            Z,
            12589,
            true,
            'F',
            "RSLF...................H",
            1,
        ),
    ] {
        let field = Field {
            board: Board(cols),
            garbage,
        };
        let h = Handling::default();
        let result = field.replay_timed(piece, path, h, start, pre).unwrap();
        assert_eq!(result.rotation_input.unwrap().0, key);
        assert_eq!(result.lock.spin(), Spin::Mini);
        assert_eq!((result.lock.lines, result.lock.garbage_lines), (lines, 1));
        assert!(
            field
                .timed_moves(piece, h, start, pre, 48)
                .iter()
                .any(|m| m.cells == result.cells && m.lock == result.lock)
        );
        assert!(scalar_can_clear(field, piece, None, pre));
        // Remove only the decisive SRS+ test, leaving the key and the other
        // piece's full table enabled. Include the in-place test at index 0.
        let (from, to, index) = match key {
            'A' => (3, 2, 2),
            'C' => (0, 1, 3),
            'F' => (0, 2, 0),
            _ => unreachable!(),
        };
        let offsets = kicks::offsets(false, from, to);
        assert_eq!(offsets[index], result.rotation_input.unwrap().1);
        for candidate in [piece, other] {
            assert!(
                !scalar_can_clear(field, candidate, Some(key), pre),
                "{key} {candidate:?}"
            );
            assert!(!scalar_without(
                field,
                candidate,
                None,
                pre,
                Some((piece, from, to, index))
            ));
        }
        assert!(scalar_without(
            field,
            piece,
            None,
            pre,
            Some((piece, from, to, index + 1))
        ));
    }
}

#[test]
fn a_midair_wait_allows_three_different_rotation_continuations() {
    use Piece::*;
    // Public archive 249/1/20 and 495/1/176. Same boards and Hold, a slow
    // counterfactual slot of 86 frames. Recreate only the prior REN here.
    for (board, garbage, q, held, start, key, cells) in [
        (
            [511, 1023, 1023, 1023, 735, 0, 31, 895, 511, 511],
            7,
            [L, Z, S, T, L, J],
            T,
            522,
            'A',
            [(5, 7), (6, 7), (6, 8), (7, 7)],
        ),
        (
            [511, 1023, 1023, 1023, 735, 0, 31, 895, 511, 511],
            7,
            [L, Z, S, T, L, J],
            T,
            522,
            'C',
            [(5, 7), (6, 6), (6, 7), (7, 7)],
        ),
        (
            [2047, 1023, 511, 511, 511, 1023, 1023, 431, 0, 31],
            15,
            [J, Z, S, I, T, L],
            O,
            2913,
            'F',
            [(7, 4), (8, 4), (8, 5), (8, 6)],
        ),
    ] {
        let mut pos = Position {
            frame: start,
            field: Field {
                board: Board(board),
                garbage,
            },
            hold: Some(held),
            last_clear: true,
            ..Default::default()
        };
        let prev = tetrisbot::games::tetrio::Lock {
            lines: 1,
            ..Default::default()
        };
        pos.duel.step(start, [Some(prev), None]).unwrap();
        let cfg = Search {
            pace: Pace::new(60. / 86.).unwrap(),
            policy: Policy::Free,
            workers: 1,
            width: 8,
            depth: 1,
            ..Default::default()
        };
        let mut trace = Trace::default();
        pos.decide_observed(&q, cfg, Selection::Base, None, Some(&mut trace));
        let m = trace
            .generated
            .iter()
            .map(|v| &v[0])
            .find(|t| t.landing.cells == cells && t.landing.lock.spin() == Spin::Mini)
            .unwrap();
        assert_eq!(m.hold, key != 'F');
        assert_eq!(m.landing.rotation_input.unwrap().0, key);
        assert_eq!(m.outcome.combo, Some(1));
        assert_eq!(m.frame, start + 86);
        assert!(m.landing.path.trim_end_matches(['.', 'H']).contains('.'));
        assert_eq!(
            pos.play_path(&q, m.hold, &m.landing.path, cfg).as_ref(),
            Some(m)
        );
    }
}

#[test]
fn a_kick_from_a_fractional_fall_cannot_phantom_dig() {
    let field = Field {
        board: Board([1, 1, 1, 1, 1, 5, 8, 13, 1, 33]),
        garbage: 1,
    };
    let h = Handling {
        fixed_gravity: Some(500),
        das: 1000,
        legacy_fall: true,
        ..Handling::default()
    };
    let target = field
        .replay_timed(Piece::L, "RRSRARCFH", h, 0, false)
        .unwrap();
    assert_eq!(target.cells, [(6, 0), (6, 1), (7, 1), (8, 1)]);
    assert_eq!(target.lock.spin(), Spin::Mini);
    assert_eq!(target.lock.garbage_lines, 1);
    assert!(
        field
            .timed_moves(Piece::L, h, 0, false, 9)
            .iter()
            .any(|m| m.cells == target.cells && m.lock == target.lock)
    );
    let corrected = field
        .replay_timed(
            Piece::L,
            "RRSRARCFH",
            Handling {
                legacy_fall: false,
                ..h
            },
            0,
            false,
        )
        .unwrap();
    assert_eq!(corrected.cells, [(6, 4), (6, 5), (7, 5), (8, 5)]);
    assert_eq!(corrected.lock.spin(), Spin::None);
    assert_eq!(corrected.lock.garbage_lines, 0);
}

#[test]
fn a_half_turn_dig_must_not_borrow_the_fall_before_a_kick() {
    let s = &SLOTS[2];
    let field = Field {
        board: Board(s.cols),
        garbage: 1,
    };
    let h = Handling {
        legacy_fall: true,
        ..Handling::default()
    };
    let target = field.replay_timed(s.piece, "RSRACFH", h, 0, false).unwrap();
    assert_eq!(target.rotation_input, Some(s.kick));
    assert_eq!(target.lock.garbage_lines, 1);
    assert!(field.timed_moves(s.piece, h, 0, false, 7).contains(&target));
    let h = Handling::default();
    let corrected = field.replay_timed(s.piece, "RSRACFH", h, 0, false).unwrap();
    assert_eq!(corrected.cells, [(6, 3), (6, 4), (7, 4), (8, 4)]);
    assert_eq!(corrected.lock.spin(), Spin::None);
    assert_eq!(corrected.lock.garbage_lines, 0);
    assert_eq!(
        field
            .replay_timed(s.piece, s.path, h, 0, false)
            .unwrap()
            .cells,
        target.cells
    );
}

#[test]
fn accepted_part_of_a_gravity_step_survives_leaving_a_ledge() {
    let field = Field {
        board: Board([0, 0, 0, 0, 3, 1, 0, 0, 0, 0]),
        garbage: 0,
    };
    for (legacy_fall, bottom) in [(true, 0), (false, 1)] {
        let h = Handling {
            legacy_fall,
            fixed_gravity: Some(500),
            ..Handling::default()
        };
        let mut flight = Flight::new(field, Piece::O, h, 0, false).unwrap();
        for key in b"SRR" {
            flight.tick(*key).unwrap();
        }
        assert_eq!(flight.cells()[0], (6, bottom));
    }
}

#[test]
fn descending_into_a_garbage_hole_at_the_reset_cap_keeps_contact_time() {
    let f = Field {
        board: Board([1, 1, 1, 1, 1, 0, 1, 1, 1, 1]),
        garbage: 1,
    };
    // Fourteen shifts, then wait on the ledge until the delay is full.
    // The fifteenth shift crosses the hole. Only *blocked* gravity locks.
    let approach = format!("AS{}{}R", "LR".repeat(7), ".".repeat(29));
    assert_eq!(approach.len(), 46);
    for (g, frame) in [(20, 47), (480, 48), (1000, 47), (1500, 46), (5125, 46)] {
        let h = Handling {
            fixed_gravity: Some(g),
            ..Handling::default()
        };
        let path = format!("{approach}{}", ".".repeat(frame - approach.len()));
        let t = f.replay_timed(Piece::I, &path, h, 0, false).unwrap();
        assert_eq!(t.lock.garbage_lines, 1);
        assert_eq!(t.cells, [(5, 0), (5, 1), (5, 2), (5, 3)]);
        assert!(
            f.replay_timed(Piece::I, &format!("{path}H"), h, 0, false)
                .is_none()
        );
        let old = Handling {
            legacy_fall: true,
            ..h
        };
        assert!(
            f.replay_timed(
                Piece::I,
                &format!("{path}{}", ".".repeat(30)),
                old,
                0,
                false
            )
            .is_some()
        );
    }
}

#[test]
fn a_fully_accepted_gravity_step_still_allows_one_final_shift() {
    for (piece, g, suffix, left) in [(Piece::I, 1950, "RCAR", 6), (Piece::T, 1000, "LCAR", 2)] {
        let f = Field::default();
        let h = Handling {
            fixed_gravity: Some(g),
            ..Handling::default()
        };
        let path = format!("S{}{suffix}", "LR".repeat(6));
        let t = f.replay_timed(piece, &path, h, 0, false).unwrap();
        assert_eq!((t.frames, t.cells[0]), (17, (left, 0)));
        let old = Handling {
            legacy_fall: true,
            ..h
        };
        assert!(f.replay_timed(piece, &path, old, 0, false).is_none());
        assert!(f.replay_timed(piece, &path[..16], old, 0, false).is_some());
    }
}

#[test]
fn repeated_airborne_turns_accelerate_until_the_next_new_low() {
    let f = Field::default();
    for piece in [Piece::I, Piece::O, Piece::T] {
        let mut flight = Flight::new(f, piece, Handling::default(), 0, false).unwrap();
        for _ in 0..48 {
            flight.tick(b'C').unwrap();
        }
        assert_eq!(flight.anchor().1, 19);
    }
}

#[test]
fn an_o_turn_resets_the_timer_without_moving_or_creating_a_spin() {
    for turn in ['A', 'C', 'F'] {
        let path = format!("S{}{turn}{}", ".".repeat(29), ".".repeat(30));
        let f = Field::default();
        let t = f
            .replay_timed(Piece::O, &path, Handling::default(), 0, false)
            .unwrap();
        assert_eq!(t.frames, 61);
        assert_eq!(t.rotation_input, Some((turn, (0, 0))));
        assert_eq!(t.lock.spin(), Spin::None);
        assert_eq!(t.cells, [(4, 0), (4, 1), (5, 0), (5, 1)]);
    }
}

#[test]
fn the_last_allowed_half_turn_can_leave_one_frame_to_kick_and_continue_ren() {
    let slot = &SLOTS[1];
    let cols = std::array::from_fn(|x| slot.cols[x] | if x == 4 || x == 5 { 0 } else { slot.roof });
    for (start, wait) in [(23000, 0), (23143, 29)] {
        let mut pos = Position {
            frame: start - 1,
            field: Field {
                board: Board(cols),
                garbage: 1,
            },
            ..Position::default()
        };
        let cfg = Search {
            depth: 1,
            width: 8,
            policy: Policy::Free,
            ..Search::default()
        };
        let q = [Piece::O, Piece::T, Piece::Z];
        let first = pos.play_path(&q, false, "H", cfg).unwrap();
        assert_eq!((first.frame, first.landing.lock.lines), (start, 2));
        assert_eq!(pos.field.board, Board(slot.cols));
        let original = pos.clone();
        let path = format!("RRS{}LF{}FC", "RL".repeat(6), ".".repeat(wait));
        let result = pos.play_path(&q[1..], false, &path, cfg).unwrap();
        let m = &result.landing;
        assert_eq!(m.frames, 19 + wait as u32);
        assert_eq!(m.cells, [(4, 0), (4, 1), (4, 2), (5, 1)]);
        assert_eq!(m.rotation_input, Some(('C', (-1, 0))));
        assert_eq!(
            (m.lock.spin(), m.lock.garbage_lines, result.outcome.combo),
            (Spin::Mini, 1, Some(1))
        );
        let mut trace = Trace::default();
        original.decide_observed(&q[1..], cfg, Selection::Base, None, Some(&mut trace));
        // The beam may use a shorter equivalent path than the boundary witness.
        assert!(trace.generated.iter().any(|p| p[0].landing.cells == m.cells
            && p[0].landing.lock == m.lock
            && p[0].outcome.combo == Some(1)));
        let high = original
            .field
            .replay_timed(Piece::T, &path[..path.len() - 1], cfg.handling, 25000, true)
            .unwrap();
        assert_eq!(high.lock.lines, 0);
    }
}

#[test]
fn charged_shift_between_rotations_crosses_a_trench_for_a_mini_double() {
    let field = Field {
        board: Board([31, 63, 127, 127, 63, 511, 9, 5, 0, 3]),
        garbage: 1,
    };
    let h = Handling::default();
    let start = 63000;
    let m = field
        .replay_timed(Piece::J, "CRrrrrrrFAH", h, start, false)
        .unwrap();
    assert_eq!(m.cells, [(6, 1), (7, 1), (8, 0), (8, 1)]);
    assert_eq!(m.rotation_input, Some(('A', (-1, -1))));
    assert_eq!(
        (m.lock.lines, m.lock.garbage_lines, m.lock.spin()),
        (2, 1, Spin::Mini)
    );
    let taps = field
        .replay_timed(Piece::J, "CRRRRRRRFAH", h, start, false)
        .unwrap();
    assert_ne!(taps.cells, m.cells);
    let reached =
        |t: &Turn| t.piece == Piece::J && t.landing.cells == m.cells && t.landing.lock == m.lock;
    assert!(
        field
            .timed_moves(Piece::J, h, start, false, 48)
            .iter()
            .any(|a| a.cells == m.cells && a.lock == m.lock)
    );
    let q = [Piece::J, Piece::Z];
    for pace in [Pace::default(), Pace::new(3.137).unwrap()] {
        let cfg = Search {
            depth: 1,
            width: 8,
            policy: Policy::Free,
            pace,
            ..Search::default()
        };
        let pos = Position {
            field,
            frame: start,
            ..Position::default()
        };
        let mut trace = Trace::default();
        pos.decide_observed(&q, cfg, Selection::Base, None, Some(&mut trace));
        assert!(trace.generated.iter().any(|t| reached(&t[0])));
        assert!(trace.kept.iter().any(|t| reached(&t[0])));
        assert!(reached(&trace.chosen[0]));
    }
}

#[test]
fn a_last_budget_rotation_can_wait_for_a_natural_lock() {
    let s = &SLOTS[0];
    let field = Field {
        board: Board(s.cols),
        garbage: 1,
    };
    let mut p = Position {
        field,
        ..Position::default()
    };
    let cfg = Search {
        frame_budget: 5,
        depth: 1,
        workers: 1,
        pace: Pace::new(2.0).unwrap(),
        ..Search::default()
    };
    let turn = p
        .clone()
        .play_path(&[s.piece], false, &format!("LLSRA{}", ".".repeat(30)), cfg)
        .unwrap();
    assert_eq!(turn.landing.lock.garbage_lines, 1);
    assert_eq!(turn.frame, 35);
    let mut trace = Trace::default();
    let d = p.decide_observed(&[s.piece], cfg, Selection::Base, None, Some(&mut trace));
    assert!(trace.generated.iter().any(|v| v[0] == turn));
    let m = d.input.unwrap();
    assert_eq!(p.play_path(&[s.piece], m.hold, &m.path, cfg).unwrap(), turn);
    for pace in [Pace::new(60.0 / 29.0).unwrap(), Pace::default()] {
        let pos = Position {
            field,
            ..Position::default()
        };
        pos.decide_observed(
            &[s.piece],
            Search { pace, ..cfg },
            Selection::Base,
            None,
            Some(&mut trace),
        );
        assert!(
            !trace
                .generated
                .iter()
                .any(|p| p[0].landing.lock.garbage_lines > 0)
        );
    }
}

#[test]
fn both_quarter_turns_and_half_turn_dig_the_expected_garbage_cell() {
    for s in SLOTS {
        let field = Field {
            board: Board(s.cols),
            garbage: 1,
        };
        let geometric = field.replay(s.piece, s.path, Timing::default()).unwrap();
        assert_eq!(geometric.rotation_input, Some(s.kick));
        assert_eq!(geometric.lock.spin(), Spin::Mini);
        assert_eq!((geometric.lock.lines, geometric.lock.garbage_lines), (1, 1));
        let timed = field
            .replay_timed(s.piece, s.path, Handling::default(), 0, false)
            .unwrap();
        assert_eq!(timed, geometric);
        if s.kick.0 == 'F' {
            let h = Handling {
                allow_180: false,
                ..Handling::default()
            };
            assert!(
                !field
                    .timed_moves(s.piece, h, 0, false, 48)
                    .iter()
                    .any(|v| v.lock.garbage_lines > 0)
            );
        }
        for pace in [
            Pace::default(),
            Pace::new(2.7).unwrap(),
            Pace::new(7.125).unwrap(),
        ] {
            let cfg = Search {
                depth: 1,
                width: 8,
                workers: 1,
                policy: Policy::Free,
                pace,
                ..Search::default()
            };
            let mut pos = Position {
                field,
                ..Position::default()
            };
            let mut trace = Trace::default();
            let d = pos.decide_observed(&[s.piece], cfg, Selection::Base, None, Some(&mut trace));
            let digs =
                |t: &Turn| t.landing.lock == geometric.lock && t.landing.cells == geometric.cells;
            assert!(trace.generated.iter().any(|r| digs(&r[0])));
            assert!(trace.kept.iter().any(|r| digs(&r[0])));
            let m = d.input.unwrap();
            let actual = pos.play_path(&[s.piece], m.hold, &m.path, cfg).unwrap();
            assert_eq!(actual, trace.chosen[0]);
            assert!(digs(&actual), "{:?}: {m:?}", s.kick);
            assert_eq!(actual.landing.rotation_input, Some(s.kick));
            assert_eq!(actual.outcome.raw, [1]);
            assert_eq!(actual.landing.after.garbage, 0);
        }
    }
}

#[test]
fn a_rotated_dig_after_an_o_double_extends_ren_in_the_actual_beam() {
    let trench = Slot {
        piece: Piece::J,
        cols: [31, 63, 127, 127, 63, 511, 9, 5, 0, 3],
        path: "CRrrrrrrFAH",
        kick: ('A', (-1, -1)),
        roof: 3 << 9,
    };
    for (s, start) in SLOTS.into_iter().map(|s| (s, 0)).chain([(trench, 62999)]) {
        let cols = std::array::from_fn(|x| s.cols[x] | if x == 4 || x == 5 { 0 } else { s.roof });
        let field = Field {
            board: Board(cols),
            garbage: 1,
        };
        let q = [Piece::O, s.piece, Piece::Z];
        for workers in [1, 3] {
            let cfg = Search {
                depth: 2,
                width: 8,
                workers,
                policy: Policy::Free,
                pace: Pace::new(3.137).unwrap(),
                ..Search::default()
            };
            let mut pos = Position {
                field,
                frame: start,
                ..Position::default()
            };
            let mut trace = Trace::default();
            let d = pos.decide_observed(&q, cfg, Selection::Base, None, Some(&mut trace));
            assert_eq!(pos.decide(&q, cfg, Selection::Base, None).input, d.input);
            let matches = |p: &[Turn]| {
                p.len() == 2
                    && p[0].piece == Piece::O
                    && p[0].landing.lock.lines == 2
                    && p[0].landing.after.board == Board(s.cols)
                    && p[1].piece == s.piece
                    && (start == 0 || p[1].landing.lock.lines == 2)
                    && p[1].landing.rotation_input == Some(s.kick)
                    && p[1].landing.lock.spin() == Spin::Mini
                    && p[1].landing.lock.garbage_lines == 1
                    && p[1].outcome.combo == Some(1)
            };
            assert!(
                trace.generated.iter().any(|p| matches(p)),
                "missing {:?}",
                s.kick
            );
            assert!(trace.kept.iter().any(|p| matches(p)), "pruned {:?}", s.kick);
            assert!(
                matches(&trace.chosen),
                "not selected {:?}: {:?}",
                s.kick,
                trace.chosen
            );
            for (i, t) in trace.chosen.iter().enumerate() {
                let actual = pos
                    .play_path(&q[i..], t.hold, &t.landing.path, cfg)
                    .unwrap();
                assert_eq!(actual, *t);
            }
        }
    }
}
