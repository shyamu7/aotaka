use super::*;
use crate::supply::{Bag, Supply};
use Piece::*;
use live::{Planner, Style};

fn view(board: Board, held: Option<Piece>, known: &[Piece], locked: usize) -> View {
    let queue: [Piece; 6] = known[..6].try_into().unwrap();
    let revealed = (locked + usize::from(held.is_some()) + 6) % 7;
    let mut bag = Bag::remaining(&[I, O, T, S, Z, J, L]);
    for &p in &queue[6 - revealed..] {
        bag.reveal(p);
    }
    View {
        rotations: Default::default(),
        board,
        queue,
        held,
        chain: Chain::default(),
        bag,
        packets: vec![],
        delayed: vec![],
        cadence: 500u32.into(),
    }
}

#[test]
fn pressure_interrupts_setups_and_an_unknown_phase_allows_only_visible_doubles() {
    let mut v = view(Board::default(), None, &[I, L, S, T, J, O], 0);
    assert_eq!(phase(&v), Some(0));
    assert_eq!(choose(&v, Style::Tdpc, None).unwrap().0, "honey_tuck");
    v.packets.push(4);
    assert!(choose(&v, Style::Tdpc, None).is_none());
    v.packets.clear();
    v.delayed.push((3, 150));
    assert!(choose(&v, Style::Tdpc, None).is_none());
    v.delayed.clear();
    v.bag = Bag::default();
    let (name, d) = choose(&v, Style::Tdpc, None).unwrap();
    assert_eq!((name, d.depth), ("fast", 6));
    v.queue = [I, L, S, Z, J, O];
    assert!(choose(&v, Style::Tdpc, None).is_none());
    let v = view(
        Board([0, 0, 0, 0, 0, 1, 1, 1, 1, 0]),
        None,
        &[L, S, T, J, O, Z],
        1,
    );
    assert!(choose(&v, Style::Tdpc, None).is_none());
    let v = view(Board::default(), Some(O), &[L, S, O, Z, J, I], 20);
    assert_eq!(phase(&v), Some(6));
    assert_eq!(choose(&v, Style::Spin, None).unwrap().0, "dpc");
    let v = view(Board::default(), None, &[O, L, S, O, Z, J], 20);
    assert_eq!(phase(&v), Some(6));
    assert_eq!(v.bag.draws().collect::<Vec<_>>(), [I, T]);
    assert_eq!(choose(&v, Style::Spin, None).unwrap().0, "dpc");
}

#[test]
fn visible_double_needs_no_bag_or_favorable_refill() {
    // Neither refill has to obey the seven-bag rule.
    for tail in [S, I] {
        let mut queue = vec![I, T, L, J, O, S];
        queue.extend([tail; 7]);
        let mut board = Board::default();
        let mut held = None;
        for k in 0..6 {
            let pos = k + usize::from(held.is_some());
            let mut v = view(board, held, &queue[pos..], k);
            v.bag = Bag::default();
            let (name, d) = choose(&v, Style::Spin, None).unwrap();
            assert_eq!((name, d.depth), ("fast", 6 - k));
            let p = if d.action.starts_with('S') {
                held.replace(queue[pos]).unwrap_or(queue[pos + 1])
            } else {
                queue[pos]
            };
            let m = moves::replay(&board, p, &d.action[1..]).unwrap();
            let lines = board.judge(&m).unwrap();
            if k == 5 {
                assert_eq!((p, lines, m.spin), (T, 2, Spin::Full));
            } else {
                assert_eq!(lines, 0);
            }
        }
    }
}

#[test]
fn five_bag_continuation_uses_only_public_observations() {
    for mirror in [false, true] {
        let mut queue = vec![
            I, L, S, T, J, O, Z, L, Z, S, I, J, O, T, T, Z, S, L, J, I, O, L, S, O, Z, J, I, T, Z,
            O, J, S, L, T, I, S, Z, I, O, L, T, J,
        ];
        if mirror {
            for p in &mut queue {
                *p = reflected(*p);
            }
        }
        let mut held = None;
        let mut board = Board::default();
        let mut chain = Chain::default();
        let mut events = vec![];
        let mut plans = Planner::new(Style::Tdpc, Weights::default());
        for k in 0..35 {
            let pos = k + usize::from(held.is_some());
            let mut v = view(board, held, &queue[pos..], k);
            v.chain = chain;
            assert_eq!(phase(&v), Some(k % 7));
            let action = plans.choose(v, None, None).unwrap();
            let p = if action.starts_with('S') {
                held.replace(queue[pos]).unwrap_or(queue[pos + 1])
            } else {
                queue[pos]
            };
            let m = moves::replay(&board, p, &action[1..]).unwrap();
            let n = board.judge(&m).unwrap();
            let a = chain.score(n, m.spin, board == Board::default());
            if n > 0 {
                events.push((k + 1, n, m.spin, a.pc));
            }
        }
        assert!(events.contains(&(14, 3, Spin::Full, false)), "{events:?}");
        assert!(events.contains(&(15, 2, Spin::Full, false)), "{events:?}");
        assert!(
            events.iter().any(|&(k, _, _, pc)| k == 20 && pc),
            "{events:?}"
        );
        assert!(events.contains(&(28, 2, Spin::Full, false)), "{events:?}");
        assert!(
            events.iter().any(|&(k, _, _, pc)| k == 35 && pc),
            "{events:?}"
        );
    }
}

fn each_bag(mut run: impl FnMut([Piece; 7])) {
    fn walk(bag: &mut [Piece; 7], start: usize, run: &mut impl FnMut([Piece; 7])) {
        if start == 7 {
            run(*bag);
            return;
        }
        for j in start..7 {
            bag.swap(start, j);
            walk(bag, start + 1, run);
            bag.swap(start, j);
        }
    }
    walk(&mut [I, T, O, L, J, S, Z], 0, &mut run);
}

#[test]
#[ignore = "check all first bags with real moves and Hold"]
fn first_bags() {
    let mut totals = [0; 10];
    each_bag(|bag| {
        let pieces = bag.repeat(2);
        for td in [true, false] {
            let mut held = None;
            let mut board = Board::default();
            for k in 0..7 {
                let pos = k + usize::from(held.is_some());
                let v = view(board, held, &pieces[pos..], k);
                let (stage, d) = choose(&v, if td { Style::Tdpc } else { Style::Spin }, None)
                    .unwrap_or_else(|| panic!("{bag:?} stopped at {k}"));
                if k == 0 {
                    let index = match stage {
                        "stray" => 0,
                        "honey" => 1,
                        "fast" => 2,
                        "single" => 3,
                        "tki" => 4,
                        "late" => 5,
                        "mko" => 6,
                        "pco" => 7,
                        "pco_i" => 8,
                        "honey_tuck" => 9,
                        _ => panic!("{stage}"),
                    };
                    totals[index] += 1;
                }
                let p = if d.action.starts_with('S') {
                    held.replace(pieces[pos]).unwrap_or(pieces[pos + 1])
                } else {
                    pieces[pos]
                };
                let m = moves::replay(&board, p, &d.action[1..]).unwrap();
                let n = board.judge(&m).unwrap();
                if k == 6 && stage == "finish" {
                    assert!(!td && d.depth == 4);
                    break;
                }
                if d.depth == 1 {
                    if td || stage == "pco_i" {
                        assert_eq!((k, n), (6, 0));
                    } else if matches!(stage, "pco" | "mko") {
                        assert_eq!((k, n), (5, 0));
                    } else {
                        assert_eq!(m.spin, Spin::Full);
                        assert_eq!(n, if stage == "single" { 1 } else { 2 });
                    }
                    break;
                }
                assert_eq!(n, 0);
                assert!(k < 6, "unfinished first bag {bag:?}");
            }
        }
    });
    println!("stray honey fast single tki late mko pco pco_i honey_tuck = {totals:?}");
    assert_eq!(totals[0] + totals[1] + totals[9], 5040);
    assert_eq!(totals[2..9].iter().sum::<usize>(), 5040);
}

#[test]
#[ignore = "independent seven-bag sequences, no incoming attacks"]
fn opening_trials() {
    use std::collections::BTreeMap;
    for style in [Style::Tactics, Style::Power, Style::Spin, Style::Tdpc] {
        let mut total = BTreeMap::<&str, usize>::new();
        for seed in 313000..313300 {
            let mut supply = Supply::new(seed);
            let mut p = Planner::new(style, Weights::default());
            let mut board = Board::default();
            let mut chain = Chain::default();
            let mut opener = None;
            let (mut triple, mut double, mut pc, mut dpc) = (false, false, false, false);
            for k in 1..=35 {
                let v = View {
                    rotations: Default::default(),
                    board,
                    queue: supply.visible(),
                    held: supply.held,
                    chain,
                    bag: supply.bag,
                    packets: vec![],
                    delayed: vec![],
                    cadence: 500u32.into(),
                };
                let action = p.choose(v, None, None).unwrap();
                let piece = supply.take(action.starts_with('S'));
                let m = moves::replay(&board, piece, &action[1..]).unwrap();
                let n = board.judge(&m).unwrap();
                let a = chain.score(n, m.spin, board == Board::default());
                let ts = m.spin == Spin::Full;
                let tsd = n == 2 && ts;
                if k == 7 {
                    opener = p.setup;
                }
                triple |= k == 14 && n == 3 && ts;
                double |= (15..=20).contains(&k) && tsd;
                pc |= k == 20 && a.pc;
                dpc |= k == 28 && tsd && p.setup == Some("dpc");
                for (name, hit) in [
                    ("T", piece == T),
                    ("ts", ts && n > 0),
                    ("ts_single", ts && n == 1),
                    ("ts_after14", ts && n > 0 && (15..=20).contains(&k)),
                    ("after28", ts && n > 0 && k > 28),
                    ("dpc_rack", k == 28 && pc && dpc),
                    ("multi", ts && n >= 2),
                    ("pc", a.pc),
                    ("first_tss", k == 7 && ts && n == 1),
                    ("first_tsd", k <= 7 && tsd),
                    ("stray", k == 7 && p.setup == Some("stray")),
                    ("honey", k == 7 && p.setup == Some("honey")),
                    ("honey_tuck", k == 7 && p.setup == Some("honey_tuck")),
                    ("extra_tsd", k > 28 && tsd),
                    ("14_tst", k == 14 && triple),
                    ("14_tsd", k == 14 && tsd),
                    ("20_tsd", k == 20 && double),
                    ("10_pc", k == 10 && a.pc),
                    ("15_pc", k == 15 && a.pc),
                    ("21_tpc", k == 21 && p.setup == Some("tpc")),
                    ("28_tpc", k == 28 && p.setup == Some("tpc_spin")),
                    ("20_pc", k == 20 && pc),
                    ("28_tsd", k == 28 && tsd),
                    ("35_pc", k == 35 && a.pc),
                    ("20_to_35_dpc", k == 35 && pc && dpc && a.pc),
                    (
                        "stray_loop",
                        k == 35 && opener == Some("stray") && triple && double && pc && dpc && a.pc,
                    ),
                    (
                        "td_loop",
                        k == 35
                            && matches!(opener, Some("stray" | "honey" | "honey_tuck"))
                            && triple
                            && double
                            && pc
                            && dpc
                            && a.pc,
                    ),
                ] {
                    *total.entry(name).or_default() += usize::from(hit);
                }
                for (name, end) in [
                    ("attack7", 7),
                    ("attack14", 14),
                    ("attack20", 20),
                    ("attack35", 35),
                ] {
                    if k <= end {
                        *total.entry(name).or_default() += usize::from(a.total());
                    }
                }
            }
        }
        println!("{style:?} {total:?}");
    }
}
#[test]
fn a_fifth_bag_finish_preserves_the_next_opener() {
    // The second J belongs to the following bag. Using both of them
    // for this PC would leave a spare S in Hold and no J for the opener.
    let mut b = Board([3, 1, 1, 0, 5, 7, 7, 7, 7, 3]);
    let mut held = Some(T);
    let q = [Z, S, I, J, J, Z, O, T, S, L, I];
    let mut chain = Chain {
        b2b: true,
        streak: 0,
    };
    let mut played = vec![];
    for turn in 0..5 {
        let mut v = view(b, held, &q[turn..], 135 + turn);
        v.chain = chain;
        let (stage, d) = choose(&v, Style::Tdpc, None).expect("a PC with the current bag");
        assert_eq!((stage, d.depth), ("finish", 5 - turn));
        let p = if d.action.starts_with('S') {
            held.replace(q[turn]).unwrap()
        } else {
            q[turn]
        };
        let mv = moves::replay(&b, p, &d.action[1..]).unwrap();
        let n = b.judge(&mv).unwrap();
        chain.score(n, mv.spin, b == Board::default());
        played.push(p);
    }
    assert_eq!(b, Board::default());
    assert_eq!(held, Some(J));
    for piece in [T, Z, S, I, J] {
        assert!(played.contains(&piece));
    }
}

#[test]
fn late_i_with_a_reserved_i_finds_a_dpc_before_the_budget_runs_out() {
    let obs = view(Board::default(), Some(I), &[T, L, J, S, O, Z], 20);
    assert_eq!(obs.bag.forced(), Some(I));
    let (name, decision) = choose(&obs, Style::Tdpc, None).unwrap();
    assert_eq!((name, decision.depth), ("dpc", 8));
}

#[test]
#[ignore = "all seven DPC carries with both empty and occupied Hold"]
fn all_carries() {
    let mut seen = std::collections::BTreeMap::new();
    for carry in [I, T, O, L, J, S, Z] {
        let mut solved = [0usize; 2];
        each_bag(|bag| {
            // At lock 20 the carry is either in reserve or current.
            // In the latter case the last two pieces are unknown.
            let stream = [&[carry][..], &bag, &bag].concat();
            for (n, mut held) in [Some(carry), None].into_iter().enumerate() {
                let mut board = Board::default();
                let mut chain = Chain {
                    streak: 1,
                    b2b: true,
                };
                for k in 0..8 {
                    let cursor = k + usize::from(held.is_some());
                    let mut obs = view(board, held, &stream[cursor..], 20 + k);
                    obs.chain = chain;
                    let (stage, d) = choose(&obs, Style::Spin, None).unwrap_or_else(|| {
                        panic!("hold={n} carry={carry:?} {bag:?} stopped at {k}")
                    });
                    assert_eq!((stage, d.depth), ("dpc", 8 - k));
                    let piece = if d.action.starts_with('S') {
                        held.replace(stream[cursor]).unwrap_or(stream[cursor + 1])
                    } else {
                        stream[cursor]
                    };
                    let m = moves::replay(&board, piece, &d.action[1..]).unwrap();
                    let lines = board.judge(&m).unwrap();
                    chain.score(lines, m.spin, board == Board::default());
                    if k == 7 {
                        assert_eq!((m.spin, lines), (Spin::Full, 2));
                    } else {
                        assert_eq!(lines, 0);
                    }
                }
                if let Some(reserve) = held {
                    assert_eq!(reserve, bag[0]);
                }
                *seen.entry((board.0, held.is_some())).or_insert(0usize) += 1;
                solved[n] += 1;
            }
        });
        assert_eq!(solved, [5040; 2]);
        println!("DPC {carry:?} (held, current) {solved:?}");
    }
    // The goals above use the carry plus the entire fourth bag. At
    // this point exactly one fifth-bag piece may be in reserve. Check
    // all fifth bags once per *reached* (field, hold occupancy) class.
    // Count bounded proofs, not successful online plays with incoming.
    let mut attempts = 0u64;
    let mut missed = 0u64;
    for ((cols, held), count) in seen {
        let board = Board(cols);
        let mut missing = 0;
        each_bag(|bag| {
            let mut nodes = 0;
            let d = pc::finish(
                board,
                &bag[usize::from(held)..],
                held.then_some(bag[0]),
                7,
                &mut nodes,
                pc::Limits {
                    rotations: moves::Rotations::Quarter,
                    deadline: None,
                    ceiling: 4,
                    clear_from: usize::MAX,
                },
            );
            if d.is_none() {
                missing += 1;
            }
        });
        println!("DPC exit held={held} reached={count} misses={missing} {cols:?}");
        attempts += count as u64 * 5040;
        missed += count as u64 * missing;
    }
    println!("DPC finish missing={missed} of {attempts}");
    assert_eq!(attempts, 70560 * 5040);
    assert!(missed * 1_000 < attempts);
}
