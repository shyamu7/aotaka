use super::*;
use std::collections::{HashSet, VecDeque};

type Outcomes = BTreeSet<([(u8, u8); 4], Spin)>;

// Slow flood fill keeps the last rotation state, descends row by row, and
// records only resting poses. It shares the piece and kick definitions.
fn reference(board: &Board, piece: Piece) -> Outcomes {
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
            if let Some((next, kick)) = step(piece, p, key, fits) {
                let item = (next, if piece == Piece::T { kick } else { 0 });
                if seen.insert(item) {
                    open.push_back(item);
                }
            }
        }
    }
    out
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
        assert_eq!(
            actual,
            reference(&board, piece),
            "{index}: {board:?} {piece:?}"
        );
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
