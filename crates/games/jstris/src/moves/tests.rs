use super::*;
use std::collections::{HashSet, VecDeque};

mod openings;

type Outcomes = BTreeSet<([(u8, u8); 4], Spin)>;

// Slow flood fill keeps the last rotation state, descends row by row, and
// records only resting poses. It shares the piece and kick definitions.
fn reference(board: &Board, piece: Piece) -> Outcomes {
    reference_with(board, piece, Rotations::Quarter)
}

fn reference_with(board: &Board, piece: Piece, rotations: Rotations) -> Outcomes {
    reference_omitting(board, piece, rotations, 0)
}

fn reference_omitting(board: &Board, piece: Piece, rotations: Rotations, omit: u8) -> Outcomes {
    let forms = shapes(piece);
    let fits = |p| fits_cells(board, &forms, p);
    let mut out = Outcomes::new();
    if !fits(SPAWN) {
        return out;
    }
    let mut open = VecDeque::from([(SPAWN, 0)]);
    let mut seen = HashSet::from([(SPAWN, 0)]);
    while let Some((p, k)) = open.pop_front() {
        if !fits(p.offset(0, -1)) {
            out.insert((cells(&forms, p), classify(board, piece, p, k)));
        }
        for &key in ACTIONS {
            if key == omit {
                continue;
            }
            if let Some((next, kick)) = step(piece, p, key, fits) {
                let item = (next, if piece == Piece::T { kick } else { 0 });
                if seen.insert(item) {
                    open.push_back(item);
                }
            }
        }
        if rotations == Rotations::Jstris180 && piece != Piece::O && omit != b'F' {
            // Deliberately independent from step(), HALF_KICK and the bit
            // frontier. Orient first, then test the alternate anchor.
            let half = Pose {
                r: (p.r + 2) % 4,
                ..p
            };
            let other = match p.r {
                0 => half.offset(0, 1),
                1 => half.offset(1, 0),
                2 => half.offset(0, -1),
                3 => half.offset(-1, 0),
                _ => unreachable!(),
            };
            if let Some(next) = [half, other].into_iter().find(|&pose| fits(pose)) {
                let item = (next, usize::from(piece == Piece::T));
                if seen.insert(item) {
                    open.push_back(item);
                }
            }
        }
    }
    out
}

#[test]
fn half_turn_checks_the_center_before_the_directional_kick() {
    for piece in [Piece::I, Piece::T, Piece::L, Piece::J, Piece::S, Piece::Z] {
        for (r, (x, y)) in [(4, 21), (5, 20), (4, 19), (3, 20)].into_iter().enumerate() {
            let p = Pose { r, ..SPAWN };
            let straight = Pose {
                r: (r + 2) % 4,
                ..p
            };
            let kicked = Pose { x, y, ..straight };
            assert_eq!(step(piece, p, b'F', |_| true), Some((straight, 1)));
            assert_eq!(step(piece, p, b'F', |q| q == kicked), Some((kicked, 2)));
            assert_eq!(step(piece, p, b'F', |q| q == p), None);
            if piece == Piece::I {
                let forms = shapes(piece);
                assert_eq!(cells(&forms, kicked), cells(&forms, p));
            }
        }
    }
    assert_eq!(replay(&Board::default(), Piece::O, "FH"), None);
    for piece in [Piece::J, Piece::L, Piece::T] {
        let board = Board::default();
        let half = replay(&board, piece, "FH").unwrap();
        assert_eq!(half.cells, replay(&board, piece, "CCH").unwrap().cells);
        assert_eq!(half.cells, replay(&board, piece, "AAH").unwrap().cells);
        assert!(Rotations::Jstris180.generate(&board, piece).contains(&half));
        assert!(!generate(&board, piece).contains(&half));
    }
}

#[test]
fn roofed_i_requires_both_quarter_turns_and_a_flip_to_clear_anything() {
    // 626503, swapped supply. The second kick of F leaves I on the
    // same cells, but changes the direction of the following SRS kicks.
    let board = Board([1023, 527, 240, 255, 255, 1023, 1023, 255, 255, 255]);
    let rules = Rotations::Jstris180;
    let target = [(1, 4), (1, 5), (1, 6), (1, 7)];
    for piece in [Piece::I, Piece::Z] {
        for &omit in b"ACF" {
            let without = reference_omitting(&board, piece, rules, omit);
            let generated = rules
                .omitting(&board, piece, omit)
                .into_iter()
                .map(|m| (m.cells, m.spin))
                .collect::<Outcomes>();
            assert_eq!(generated, without);
            for (cells, _) in without {
                let mut b = board;
                assert_eq!(b.lock_rows(&cells), 0);
            }
        }
    }
    let mv = replay(&board, Piece::I, "ADDDDDDDDDDAFCH").unwrap();
    assert_eq!(mv.cells, target);
    assert!(!quarter_match(&mv, &board, Piece::I).same_cells);
    assert!(reference_with(&board, Piece::I, rules).contains(&(target, Spin::None)));
    let mut b = board;
    assert_eq!(b.judge(&mv), Ok(4));
}

#[test]
fn half_turn_mini_does_not_get_a_fifth_kick_upgrade() {
    let board = Board([511, 1016, 511, 383, 127, 3199, 2047, 391, 1023, 4095]);
    let mv = replay(&board, Piece::T, "ADDDDDDDDDDDFDFCH").unwrap();
    assert_eq!(mv.spin, Spin::Mini);
    assert!(!quarter_match(&mv, &board, Piece::T).same_result);
    assert!(
        Rotations::Jstris180
            .generate(&board, Piece::T)
            .contains(&mv)
    );
    let mut b = board;
    assert_eq!(b.judge(&mv), Ok(1));
}

#[test]
fn mirrored_roofs_need_a_half_turn_after_the_slide() {
    // Seed 610500, lock 767. Neither two right nor two left rotations
    // can replace the final flip under the roof. Check a mirrored L too.
    let mut b = Board([63, 63, 63, 63, 159, 511, 511, 416, 511, 1023]);
    for (piece, path, mut target) in [
        (
            Piece::J,
            "LLDDDDDDDDDDDDDDRFH",
            [(2, 6), (3, 6), (4, 5), (4, 6)],
        ),
        (
            Piece::L,
            "RRRDDDDDDDDDDDDDDLFH",
            [(7, 6), (6, 6), (5, 5), (5, 6)],
        ),
    ] {
        target.sort_unstable();
        let mv = replay(&b, piece, path).unwrap();
        assert_eq!((mv.cells, mv.spin), (target, Spin::None));
        let mut after = b;
        assert_eq!(after.judge(&mv), Ok(1));
        assert!(
            !reference(&b, piece)
                .iter()
                .any(|(cells, _)| *cells == target)
        );
        assert!(
            Rotations::Jstris180
                .generate(&b, piece)
                .iter()
                .any(|m| m.cells == target && m.path.contains('F'))
        );
        let mut fast = false;
        Rotations::Jstris180.for_each_lock(&b, piece, |cells, spin| {
            fast |= (cells, spin) == (target, Spin::None);
        });
        assert!(fast);
        b.0.reverse();
    }
}

#[test]
fn empty_counts_and_invalid_paths() {
    use Piece::*;
    let b = Board::default();
    for (piece, n) in [(I, 17), (O, 9), (T, 34), (J, 34), (L, 34), (S, 17), (Z, 17)] {
        assert_eq!(generate(&b, piece).len(), n);
    }
    for bad in ["", "R", "XH", "HH", "LLLLLH", "HCH", "🦀H"] {
        assert_eq!(replay(&b, T, bad), None);
    }
    let mut blocked = b;
    blocked.0[4] = 1 << 20;
    assert!(!can_spawn(&blocked, O));
    assert!(generate(&blocked, O).is_empty());
    assert_eq!(replay(&blocked, O, "H"), None);
}

#[test]
fn kicks_and_spin_outcomes() {
    let b = Board::default();
    let i = replay(&b, Piece::I, "CLLLLLCH").unwrap();
    assert_eq!(i.cells, [(0, 0), (1, 0), (2, 0), (3, 0)]);
    let t = replay(&b, Piece::T, "ARRRRRCH").unwrap();
    assert_eq!(t.cells, [(7, 0), (8, 0), (8, 1), (9, 0)]);
    let mut slot = b;
    // A north-facing T on the floor has two occupied back corners.
    slot.0[3] = 2;
    let p = Pose { x: 4, y: 0, r: 0 };
    assert_eq!(classify(&slot, Piece::T, p, 0), Spin::None);
    assert_eq!(classify(&slot, Piece::T, p, 1), Spin::Mini);
    assert_eq!(classify(&slot, Piece::T, p, 5), Spin::Full);
    slot.0[5] = 2;
    assert_eq!(classify(&slot, Piece::T, p, 1), Spin::Full);

    // The overhang at (3, 2) prevents a straight drop. Descend on the
    // right, then turn the foot of the T down into the two bottom corners.
    slot.0[3] = 0b101;
    slot.0[5] = 0b001;
    let inputs = format!("C{}CH", "D".repeat(19));
    let tuck = replay(&slot, Piece::T, &inputs).unwrap();
    assert_eq!(tuck.cells, [(3, 1), (4, 0), (4, 1), (5, 1)]);
    assert_eq!(tuck.spin, Spin::Full);
    assert!(
        generate(&slot, Piece::T)
            .iter()
            .any(|m| m.cells == tuck.cells && m.spin == Spin::Full)
    );
}

fn fast_locks(board: &Board, piece: Piece) -> Outcomes {
    let mut got = Outcomes::new();
    for_each_lock(board, piece, |cells, spin| {
        assert!(got.insert((cells, spin)))
    });
    got
}

fn bounded_locks(board: &Board, piece: Piece, rows: u32, expected: &Outcomes) {
    let mut actual = Outcomes::new();
    Rotations::Quarter.for_each_lock_below(board, piece, rows, |cells, spin| {
        assert!(actual.insert((cells, spin)));
    });
    let filtered = expected
        .iter()
        .copied()
        .filter(|(cells, _)| cells.iter().all(|&(_, y)| u32::from(y) < rows))
        .collect::<Outcomes>();
    assert_eq!(actual, filtered, "{board:?} {piece:?} rows={rows}");
}

#[test]
fn low_solid_stacks_and_roofs_have_the_same_bounded_locks_as_the_judge() {
    use Piece::*;
    for mut b in [
        Board::default(),
        Board([0, 1, 7, 31, 1, 1, 15, 3, 0, 1]),
        Board([1, 31, 0, 0, 0, 15, 262143, 1, 15, 0]),
        Board([15, 15, 15, 23, 0, 7, 15, 15, 15, 15]),
    ] {
        for _ in 0..2 {
            for piece in [I, T, O, J, L, S, Z] {
                let expected = reference(&b, piece);
                assert_eq!(fast_locks(&b, piece), expected);
                for rows in [1, 2, 3, 4, 5, 6, 40] {
                    bounded_locks(&b, piece, rows, &expected);
                }
            }
            b.0.reverse();
        }
    }
}

// The same cells can be reached by different kick tests. Collapsing by
// occupancy alone loses the fifth-test upgrade at a Fin.
#[test]
fn fin_and_neo_keep_distinct_results_on_the_same_cells() {
    let mut board = Board([3, 3, 3, 7, 16, 17, 3, 3, 3, 3]);
    let target = [(4, 0), (4, 1), (4, 2), (5, 1)];
    let check = |b: Board, prefix: &str, suffix: &str, expected| {
        let path = format!("{prefix}{}{suffix}", "D".repeat(15));
        let m = replay(&b, Piece::T, &path).unwrap();
        assert_eq!((m.cells, m.spin), (target, expected));
        let mut after = b;
        assert_eq!(after.judge(&m), Ok(2));
        let locks = fast_locks(&b, Piece::T);
        assert_eq!(locks, reference(&b, Piece::T));
        assert!(locks.contains(&(target, expected)));
        assert!(
            generate(&b, Piece::T)
                .iter()
                .any(|m| m.cells == target && m.spin == expected)
        );
    };
    check(board, "RR", "CDDCLAH", Spin::Full);
    check(board, "RR", "CDDCLLAH", Spin::Mini);
    board.0[5] = 1;
    check(board, "R", "CDDCLAH", Spin::Mini);
    assert!(!fast_locks(&board, Piece::T).contains(&(target, Spin::Full)));
}

#[test]
fn non_t_tucks_clear_lines_without_t_spin_credit() {
    use Piece::*;
    let jl = Board([3, 1, 3, 0, 2, 0, 3, 1, 3, 3]);
    for (board, piece, prefix, drop, end) in [
        (jl, J, "", 18, "CDAH"),
        (jl, L, "", 18, "ADCH"),
        (Board([2, 3, 2, 0, 1, 2, 3, 3, 3, 3]), S, "", 18, "CLCH"),
        (Board([2, 3, 1, 0, 2, 3, 3, 3, 2, 2]), Z, "", 18, "AAH"),
        (
            Board([0, 14, 0, 8, 3, 3, 9, 7, 11, 9]),
            I,
            "LLL",
            16,
            "ADDCH",
        ),
    ] {
        let path = format!("{prefix}{}{end}", "D".repeat(drop));
        let m = replay(&board, piece, &path).unwrap();
        let mut after = board;
        assert_eq!(after.judge(&m), Ok(1), "{piece:?}");
        assert_eq!(m.spin, Spin::None);
        let locks = fast_locks(&board, piece);
        assert_eq!(locks, reference(&board, piece));
        assert!(locks.contains(&(m.cells, Spin::None)));
        assert!(
            generate(&board, piece)
                .iter()
                .any(|pose| pose.cells == m.cells && pose.spin == Spin::None)
        );
    }
}

#[test]
fn fast_t_spin_double() {
    let mut b = Board([3; 10]);
    b.0[3] = 0b101;
    b.0[4] = 0;
    b.0[5] = 0b001;
    let target = ([(3, 1), (4, 0), (4, 1), (5, 1)], Spin::Full);
    let locks = fast_locks(&b, Piece::T);
    assert!(locks.contains(&target));
    let mv = generate(&b, Piece::T)
        .into_iter()
        .find(|m| (m.cells, m.spin) == target)
        .unwrap();
    assert_eq!(b.judge(&mv), Ok(2));
}

fn differential(count: usize) {
    use Piece::*;
    let mut seed = 0x4832_fbbc_398d_1a88u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut board = Board::default();
    for index in 0..count {
        if index % 25 == 0 {
            board = Board::default();
            // Legal starting garbage rows with one hole per row.
            for row in 0..(next() % 17) {
                let hole = next() % 10;
                for x in 0..10 {
                    if x != hole {
                        board.0[x as usize] |= 1 << row;
                    }
                }
            }
        }
        let piece = [I, O, T, S, Z, J, L][(next() % 7) as usize];
        let moves = generate(&board, piece);
        let mut actual = Outcomes::new();
        for m in &moves {
            assert_eq!(replay(&board, piece, &m.path).as_ref(), Some(m));
            assert!(actual.insert((m.cells, m.spin)));
        }
        assert_eq!(
            fast_locks(&board, piece),
            actual,
            "{index}: {board:?} {piece:?}"
        );
        bounded_locks(&board, piece, 1 + index as u32 % 6, &actual);
        assert_eq!(
            actual,
            reference(&board, piece),
            "{index}: {board:?} {piece:?}"
        );
        check_half_turns(board, piece, 1 + index as u32 % 6, &actual);
        if moves.is_empty() {
            board = Board::default();
            continue;
        }
        let m = &moves[next() as usize % moves.len()];
        for &(x, y) in &m.cells {
            board.0[x as usize] |= 1 << y;
        }
        let mut row = 0;
        while row < 40 {
            let bit = 1u64 << row;
            if board.0.iter().all(|col| col & bit != 0) {
                for col in &mut board.0 {
                    let below = bit - 1;
                    *col = (*col & below) | ((*col >> 1) & !below);
                }
            } else {
                row += 1;
            }
        }
        if board.0.iter().any(|col| col >> 20 != 0) {
            board = Board::default();
        }
    }
}

fn check_half_turns(board: Board, piece: Piece, rows: u32, quarter: &Outcomes) {
    let turns = Rotations::Jstris180;
    let mut all = Outcomes::new();
    for m in turns.generate(&board, piece) {
        assert_eq!(replay(&board, piece, &m.path).as_ref(), Some(&m));
        assert!(all.insert((m.cells, m.spin)));
    }
    assert!(quarter.is_subset(&all));
    assert_eq!(half_adds_lock(&board, piece), &all != quarter);
    assert_eq!(
        all,
        reference_with(&board, piece, turns),
        "{board:?} {piece:?}"
    );
    let mut fast = Outcomes::new();
    turns.for_each_lock(&board, piece, |cells, spin| {
        assert!(fast.insert((cells, spin)))
    });
    assert_eq!(fast, all, "{board:?} {piece:?}");
    fast.clear();
    turns.for_each_lock_below(&board, piece, rows, |cells, spin| {
        assert!(fast.insert((cells, spin)))
    });
    all.retain(|(cells, _)| cells.iter().all(|&(_, y)| u32::from(y) < rows));
    assert_eq!(fast, all, "{board:?} {piece:?} rows={rows}");
}
#[test]
fn smoke_differential() {
    differential(60);
}
#[test]
#[ignore = "run in release mode"]
fn ten_thousand_positions() {
    differential(10_000);
}

#[test]
#[ignore = "run in release mode"]
fn reachable_bag_positions_with_hold() {
    use crate::supply::{Stream, Supply};
    let mut rng = Stream(7701);
    let mut board = Board::default();
    let mut supply = Supply::new(13);
    let mut unique = HashSet::new();
    let mut samples = [0usize; 7];
    let mut high = 0;
    let mut swapped = 0;
    for _ in 0..30_000 {
        if !can_spawn(&board, supply.visible()[0]) {
            board = Board::default();
            supply = Supply::new(rng.0);
        }
        let queue = supply.visible();
        let reserve = supply.held.unwrap_or(queue[1]);
        let hold = rng.below(2) == 1 && can_spawn(&board, reserve);
        let piece = supply.take(hold);
        assert_eq!(piece, if hold { reserve } else { queue[0] });
        let choices = generate(&board, piece);
        if unique.insert((board.0, piece)) {
            samples[piece as usize] += 1;
            high += usize::from(board.0.iter().any(|col| col >> 16 != 0));
            swapped += usize::from(hold);
            let mut actual = Outcomes::new();
            for mv in &choices {
                assert!(actual.insert((mv.cells, mv.spin)));
                assert_eq!(replay(&board, piece, &mv.path).as_ref(), Some(mv));
            }
            assert_eq!(fast_locks(&board, piece), actual, "{board:?} {piece:?}");
            assert_eq!(actual, reference(&board, piece));
        }
        board
            .judge(&choices[rng.below(choices.len() as u64)])
            .unwrap();
        if unique.len() == 10_000 {
            break;
        }
    }
    assert_eq!(unique.len(), 10_000);
    assert!(high > 100 && swapped > 1000 && samples.iter().all(|n| *n > 500));
    println!(
        "unique board/piece pairs={} high={high} hold={swapped} by_piece={samples:?}",
        unique.len()
    );
}

#[test]
fn grounded_tuck_avoids_midair_stop_without_changing_the_shortest_generator() {
    let board = Board([3, 3, 3, 3, 3, 0, 0, 8, 3, 3]);
    let target = [(6, 0), (6, 1), (7, 0), (7, 1)];
    let shortest = generate(&board, Piece::O)
        .into_iter()
        .find(|m| m.cells == target)
        .unwrap();
    assert_eq!(shortest.path, format!("R{}RH", "D".repeat(19)));
    let policy = Rotations::Quarter;
    let route = policy
        .easier_path(&board, Piece::O, &shortest.path, None)
        .unwrap();
    // Finish the descent before sliding right. One extra D removes a stop.
    assert_eq!(route, format!("R{}RH", "D".repeat(20)));
    let locked = replay(&board, Piece::O, &route).unwrap();
    assert_eq!((locked.cells, locked.spin), (target, Spin::None));
    assert!(policy.easier_path(&board, Piece::O, &route, None).is_none());
    assert!(
        policy
            .easier_path(
                &board,
                Piece::O,
                &shortest.path,
                Some(std::time::Instant::now())
            )
            .is_none()
    );
}

#[test]
fn route_refinement_preserves_spin_and_rotation_permissions() {
    let board = Board([3, 3, 3, 7, 16, 17, 3, 3, 3, 3]);
    for policy in [Rotations::Quarter, Rotations::Jstris180] {
        let mut outcomes = Outcomes::new();
        let mut improved = 0;
        for m in policy.generate(&board, Piece::T) {
            let easier = policy.easier_path(&board, Piece::T, &m.path, None);
            improved += usize::from(easier.is_some());
            let route = easier.as_deref().unwrap_or(&m.path);
            assert!(policy == Rotations::Jstris180 || !route.contains('F'));
            let locked = replay(&board, Piece::T, route).unwrap();
            assert_eq!((locked.cells, locked.spin), (m.cells, m.spin));
            outcomes.insert((locked.cells, locked.spin));
        }
        assert!(improved > 0);
        assert_eq!(outcomes, reference_with(&board, Piece::T, policy));
    }
}
