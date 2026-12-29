use super::*;
use crate::supply::{Bag, Stream};
use serde_json::{Value, json};

mod atlas;
mod drills;
use Piece::*;
use live::{Planner, Style, View};

fn mirror(p: Piece) -> Piece {
    match p {
        S => Z,
        Z => S,
        J => L,
        L => J,
        p => p,
    }
}

// Adapted from FOUR's Parapet, Kaidan, STMB and Fractal examples.
// Start with an empty hold and no knowledge beyond the visible six.
#[derive(Debug, PartialEq)]
enum Setup {
    Parapet,
    Kaidan,
    Stmb,
    Fractal,
    Stsd,
    ImperialCross,
    TripleDouble,
    SixThree,
    SevenTwo,
    Shachiku,
    CutCopy,
    SjDonation,
    LsDonation,
    IjDonation,
    Parity,
}

struct Case {
    setup: Setup,
    board: Board,
    bag: [Piece; 7],
    fixed: usize,
    locks: usize,
}

fn cases() -> [Case; 15] {
    [
        Case {
            setup: Setup::Parapet,
            board: Board([63, 63, 63, 31, 31, 31, 15, 0, 15, 63]),
            bag: [S, J, T, I, L, O, Z],
            fixed: 4,
            locks: 4,
        },
        Case {
            setup: Setup::Kaidan,
            board: Board([15, 15, 15, 15, 7, 7, 7, 3, 1, 0]),
            bag: [S, Z, T, I, L, O, J],
            fixed: 3,
            locks: 3,
        },
        Case {
            setup: Setup::Stmb,
            board: Board([15, 15, 15, 15, 7, 0, 0, 0, 7, 7]),
            bag: [S, Z, T, I, J, O, L],
            fixed: 3,
            locks: 3,
        },
        Case {
            setup: Setup::Fractal,
            board: Board([31, 31, 21, 0, 5, 15, 15, 15, 15, 15]),
            bag: [T, L, I, Z, O, J, S],
            fixed: 1,
            locks: 2,
        },
        Case {
            setup: Setup::Stsd,
            board: Board([7, 4, 16, 31, 31, 31, 31, 31, 31, 31]),
            bag: [T, L, I, Z, O, J, S],
            fixed: 1,
            locks: 2,
        },
        Case {
            setup: Setup::ImperialCross,
            board: Board([31, 31, 29, 16, 5, 7, 31, 31, 31, 31]),
            bag: [T, L, I, Z, O, J, S],
            fixed: 1,
            locks: 2,
        },
        Case {
            setup: Setup::TripleDouble,
            board: Board([63, 63, 63, 33, 10, 15, 63, 63, 63, 63]),
            bag: [T, L, I, Z, O, J, S],
            fixed: 1,
            locks: 2,
        },
        Case {
            setup: Setup::Shachiku,
            board: Board([0, 15, 15, 15, 191, 255, 255, 255, 255, 255]),
            bag: [T, I, O, L, Z, S, J],
            fixed: 2,
            locks: 6,
        },
        Case {
            setup: Setup::CutCopy,
            board: Board([511, 383, 287, 15, 16, 383, 511, 511, 511, 511]),
            bag: [T, I, J, L, S, Z, O],
            fixed: 2,
            locks: 4,
        },
        Case {
            setup: Setup::SjDonation,
            board: Board([0, 15, 31, 31, 271, 511, 255, 255, 255, 255]),
            bag: [T, I, O, L, Z, S, J],
            fixed: 2,
            locks: 6,
        },
        Case {
            setup: Setup::LsDonation,
            board: Board([0, 15, 31, 31, 271, 511, 255, 255, 255, 255]),
            bag: [T, I, O, L, Z, S, J],
            fixed: 2,
            locks: 6,
        },
        Case {
            setup: Setup::IjDonation,
            board: Board([127, 127, 127, 127, 95, 0, 15, 15, 15, 15]),
            bag: [I, S, Z, O, J, L, T],
            fixed: 1,
            locks: 4,
        },
        Case {
            // How to Tetris, Diagram 9-23. First clear the single
            // on the right, then turn the other depression into a double.
            setup: Setup::Parity,
            board: Board([63, 63, 63, 31, 63, 63, 63, 47, 7, 8]),
            bag: [O, J, T, I, L, Z, S],
            fixed: 3,
            locks: 5,
        },
        Case {
            setup: Setup::SixThree,
            board: Board([63, 63, 63, 31, 31, 31, 0, 31, 63, 63]),
            bag: [S, T, I, J, L, O, Z],
            fixed: 3,
            locks: 3,
        },
        Case {
            setup: Setup::SevenTwo,
            board: Board([63, 63, 63, 63, 31, 31, 31, 0, 31, 63]),
            bag: [S, T, I, J, L, O, Z],
            fixed: 3,
            locks: 3,
        },
    ]
}

#[derive(Debug, Default)]
struct Outcome {
    doubles: usize,
    triple_first: bool,
    raw: u32,
    quad_after: bool,
    opened: i32,
}

impl Case {
    fn run(&self, style: Style, reflected: bool, seed: u64) -> Outcome {
        self.scenario(seed).play(style, reflected, None)
    }

    fn scenario(&self, seed: u64) -> Scenario {
        let mut bag = self.bag;
        let mut refill = [I, T, L, S, O, J, Z];
        if seed != 0 {
            let mut rng = Stream(seed);
            for pieces in [&mut bag[self.fixed..], &mut refill[..]] {
                for i in (1..pieces.len()).rev() {
                    pieces.swap(i, rng.below(i as u64 + 1));
                }
            }
        }
        // An observed suffix of the preceding bag. Its order is fixed.
        let mut queue = match self.setup {
            Setup::Shachiku => vec![Z, J, T, S],
            Setup::CutCopy => vec![Z, T],
            Setup::SjDonation => vec![S, J, T, Z],
            Setup::LsDonation => vec![L, S, T, Z],
            Setup::IjDonation => vec![I, J, T],
            Setup::Parity => vec![S, T],
            _ => Vec::new(),
        };
        if matches!(
            self.setup,
            Setup::Fractal | Setup::Stsd | Setup::ImperialCross | Setup::TripleDouble
        ) {
            // Last T of the preceding bag and first T of this one.
            queue.push(T);
        }
        queue.extend(bag);
        queue.extend(refill);
        Scenario {
            board: self.board,
            held: None,
            queue,
            locks: self.locks,
            chain: Chain::default(),
            opening: false,
        }
    }

    fn success(&self, o: &Outcome) -> bool {
        match self.setup {
            Setup::Parapet => o.opened == 4 && o.quad_after,
            Setup::CutCopy => o.doubles == 2 && o.quad_after && o.raw >= 15,
            Setup::Shachiku | Setup::SjDonation | Setup::LsDonation => {
                o.doubles == 2 && o.quad_after && o.raw >= 14
            }
            Setup::IjDonation => o.doubles == 1 && o.quad_after && o.raw >= 9,
            Setup::Parity => o.doubles == 2 && o.raw >= 9,
            Setup::Kaidan => o.doubles > 0 && o.opened > 0,
            Setup::Fractal | Setup::Stsd | Setup::ImperialCross => o.doubles == 2,
            Setup::TripleDouble => o.triple_first && o.doubles == 1,
            Setup::SixThree | Setup::SevenTwo => o.quad_after,
            Setup::Stmb => o.doubles > 0,
        }
    }
}

// The diagram exporter and the assertions replay exactly the same decisions.
// Midgame drills deliberately leave the bag phase unknown.
struct Scenario {
    board: Board,
    held: Option<Piece>,
    queue: Vec<Piece>,
    locks: usize,
    chain: Chain,
    opening: bool,
}

impl Scenario {
    fn play(&self, style: Style, reflected: bool, frames: Option<&mut Vec<Value>>) -> Outcome {
        self.replay(style, reflected, frames, None)
    }

    fn replay(
        &self,
        style: Style,
        reflected: bool,
        mut frames: Option<&mut Vec<Value>>,
        packet: Option<u8>,
    ) -> Outcome {
        let mut planner = Planner::new(style, Weights::default());
        planner.width_override = Some(96);
        let mut board = self.board;
        let mut queue = self.queue.clone();
        if reflected {
            board.0.reverse();
            queue.iter_mut().for_each(|p| *p = mirror(*p));
        }
        let mut bag = if self.opening {
            Bag::remaining(&[I, T, L, S, O, J, Z])
        } else {
            Bag::default()
        };
        for &p in &queue[..6] {
            bag.reveal(p);
        }
        let mut v = View {
            rotations: Default::default(),
            board,
            queue: queue[..6].try_into().unwrap(),
            held: if reflected {
                self.held.map(mirror)
            } else {
                self.held
            },
            chain: self.chain,
            bag,
            packets: vec![],
            delayed: vec![],
            cadence: 500u32.into(),
        };
        let mut result = Outcome::default();
        let mut cursor = 0;
        let mut meter = crate::rules::Meter::default();
        if let Some(n) = packet {
            meter.push(0, n, if reflected { 8 } else { 1 });
        }
        for lock in 0..self.locks {
            let now = v.cadence.elapsed(lock);
            v.packets.clear();
            v.delayed.clear();
            for (n, due) in meter.schedule() {
                if due <= now {
                    v.packets.push(n)
                } else {
                    v.delayed.push((n, due - now))
                }
            }
            let action = planner.choose(v.clone(), None, None).unwrap();
            let current = v.queue[0];
            let reserve = v.held;
            let old = cursor;
            cursor += 1;
            let piece = if action.starts_with('S') {
                v.held.replace(current).unwrap_or_else(|| {
                    cursor += 1;
                    v.queue[1]
                })
            } else {
                current
            };
            let m = moves::replay(&v.board, piece, &action[1..]).unwrap();
            let before = v.board;
            let lines = v.board.judge(&m).unwrap();
            let attack = v.chain.score(lines, m.spin, v.board == Board::default());
            let sent = meter.cancel(attack.total());
            assert_eq!(meter.insert(&mut v.board, now, lines > 0), (0, false));
            result.raw += u32::from(attack.total());
            if m.spin == Spin::Full && lines == 3 && cursor <= 2 && result.doubles == 0 {
                result.triple_first = true;
            }
            if m.spin == Spin::Full && lines == 2 {
                result.doubles += 1;
                result.opened += reopened(&before, &v.board);
            }
            if lines == 4 && result.doubles > 0 && attack.chain > 0 {
                result.quad_after = true;
            }
            if let Some(out) = &mut frames {
                out.push(json!({
                    "before":before.0, "after":v.board.0, "action":action,
                    "queue":v.queue.map(|p|format!("{p:?}")).concat(),
                    "hold":reserve.map(|p|format!("{p:?}")), "piece":format!("{piece:?}"),
                    "cells":m.cells, "spin":format!("{:?}",m.spin), "lines":lines,
                    "attack":attack.total(), "pc":attack.pc, "stage":planner.setup,
                    "pending":meter.pending(), "sent":sent,
                    "b2b":v.chain.b2b, "streak":v.chain.streak,
                }));
            }
            assert!(moves::can_spawn(&v.board, queue[cursor]));
            if lock + 1 == self.locks {
                break;
            }
            for &p in &queue[old + 6..cursor + 6] {
                v.bag.reveal(p);
            }
            v.queue.copy_from_slice(&queue[cursor..cursor + 6]);
        }
        result
    }
}

#[test]
fn fifo_keeps_the_size_of_a_real_well_without_merging_small_packets() {
    let mut v = View {
        rotations: Default::default(),
        board: Board::default(),
        held: None,
        queue: [J, T, O, L, S, I],
        chain: Chain::default(),
        bag: Bag::default(),
        packets: vec![2, 5],
        delayed: vec![(3, 100), (5, 300)],
        cadence: 200u32.into(),
    };
    // The first five-line packet ends with eight later lines still queued.
    let packet = Packet::largest(&v);
    assert_eq!(
        [15, 13, 12, 11, 8, 3].map(|n| packet.remaining(n)),
        [5, 5, 4, 3, 0, 0]
    );
    v.packets = vec![2, 2];
    v.delayed = vec![(3, 100)];
    assert_eq!(Packet::largest(&v).remaining(7), 3);
    v.packets.clear();
    v.delayed.clear();
    assert_eq!(Packet::largest(&v).remaining(0), 0);
}

#[test]
fn side_access_discounts_a_tuck_but_a_second_deep_well_costs_an_i() {
    let rank = |mut b: Board| {
        let score = access(&b, &heights(&b), 0);
        b.0.reverse();
        assert_eq!(access(&b, &heights(&b), 9), score);
        score
    };
    let mut b = Board([0, 3, 3, 3, 5, 3, 3, 3, 3, 3]);
    let sealed = rank(b);
    b.0[5] = 1;
    let thin = rank(b);
    b.0[6] = 1;
    assert!(sealed < thin && thin < rank(b));
    let plain = Board([0, 15, 15, 15, 15, 15, 15, 15, 15, 15]);
    let mut second = plain;
    second.0[5] = 0;
    assert!(rank(second) < rank(plain));
}

#[test]
fn only_near_complete_rows_get_a_setup_bonus() {
    let mut ready = Board([15, 15, 15, 7, 0, 7, 15, 15, 15, 15]);
    let score = |b: &Board| setup(&heights(b), b);
    let high = score(&ready);
    assert!(high > 0);
    ready.0.reverse();
    assert_eq!(score(&ready), high);
    ready.0[0] = 3;
    assert!(score(&ready) < high);
    ready.0[1] = 3;
    ready.0[2] = 3;
    assert_eq!(score(&ready), 0);
}

#[test]
fn floating_double_requires_an_open_entrance_and_a_real_rotation() {
    let mut b = Board([15, 15, 15, 23, 0, 7, 15, 15, 15, 15]);
    for _ in 0..2 {
        let h = heights(&b);
        assert_eq!(cavity(&b, &h), None);
        let (projected, n) = open_slot(&b, &h, true).unwrap();
        assert_eq!(n, 2);
        assert!(moves::generate(&b, T).iter().any(|m| {
            let mut copy = b;
            m.spin == Spin::Full && copy.judge(m) == Ok(2) && copy == projected
        }));
        let mut sealed = b;
        let center = b.0.iter().position(|&c| c == 0).unwrap();
        sealed.0[center] |= 1 << 5;
        assert!(open_slot(&sealed, &heights(&sealed), true).is_none());
        b.0.reverse();
    }
}

#[test]
fn only_an_actually_uncapped_run_counts() {
    // A switch in the garbage hole below the four ready rows.
    let mut after = Board([31, 31, 31, 1, 31, 31, 31, 31, 31, 30]);
    let mut before = after;
    assert_eq!(reopened(&before, &after), 0);
    before.0[3] |= 1 << 5;
    assert_eq!(reopened(&before, &after), 4);
    after.0[3] |= 1 << 4;
    assert_eq!(reopened(&before, &after), 0);
}

#[test]
fn the_i_drops_to_the_floor_of_a_deep_well_after_the_cap_is_removed() {
    for mirrored in [false, true] {
        let mut board = cases()[0].board;
        // Raise the parapet one row, retaining the same empty column.
        for (x, col) in board.0.iter_mut().enumerate() {
            *col = (*col << 1) | u64::from(x != 7);
        }
        let mut queue = [S, J, T, I, L, O];
        if mirrored {
            board.0.reverse();
            queue = queue.map(mirror);
        }
        let mut view = View {
            rotations: Default::default(),
            board,
            queue,
            held: None,
            chain: Chain::default(),
            bag: Bag::default(),
            packets: vec![],
            delayed: vec![],
            cadence: 500u32.into(),
        };
        let mut planner = Planner::new(Style::Spin, Weights::default());
        planner.choose(view.clone(), None, None).unwrap();
        // The proof competes with a normal beam, even if the player
        // could take the quad immediately instead of building a cap.
        assert_eq!(planner.proposal.len(), 4);
        let mut previous = board;
        let mut held = None;
        let mut cursor = 0;
        for (k, &(after, reserve, next)) in planner.proposal.iter().enumerate() {
            let current = queue[cursor];
            let piece = if reserve == held && next == cursor + 1 {
                current
            } else {
                assert_eq!(reserve, Some(current));
                held.unwrap_or(queue[cursor + 1])
            };
            assert!(moves::generate(&previous, piece).iter().any(|m| {
                let mut b = previous;
                b.judge(m) == Ok([0, 0, 2, 4][k])
                    && b == after
                    && (k != 2 || m.spin == Spin::Full)
                    && (k != 3 || m.cells.iter().any(|&(_, y)| y == 0))
            }));
            previous = after;
            held = reserve;
            cursor = next;
        }
        view.delayed.push((5, 500));
        planner.choose(view, None, None).unwrap();
        assert!(planner.proposal.is_empty());
    }
}

#[test]
fn an_inserted_packet_changes_danger_but_cancelled_rows_do_not() {
    let clean = State {
        board: Board([255, 255, 255, 255, 0, 255, 255, 255, 255, 255]),
        held: Some(I),
        cursor: 0,
        chain: Chain::default(),
        pending: 0,
    };
    let incoming = State {
        pending: 8,
        ..clean
    };
    let w = Weights::default();
    let score = |slots, prior, rows| edge_terrain(&incoming, &clean, slots, prior, rows, &w);
    let normal = terrain(&clean, Slots::Known(0, moves::Rotations::Quarter), &w);
    assert_eq!(
        score(Slots::Known(0, moves::Rotations::Quarter), 0, 1),
        normal
    );
    assert!(score(Slots::Known(0, moves::Rotations::Quarter), 0, 0) < normal);
    assert_eq!(
        score(Slots::Known(0, moves::Rotations::Quarter), 0, 0),
        score(Slots::Known(0, moves::Rotations::Quarter), 8, 1)
    );
    assert_eq!(
        score(Slots::Legacy(false), 0, 0),
        score(Slots::Legacy(false), 0, 1)
    );
}

#[test]
fn two_slots_need_two_ts_after_the_actual_hold_choice() {
    let s = State {
        board: Board([31, 31, 21, 0, 5, 15, 15, 15, 15, 15]),
        held: Some(T),
        cursor: 0,
        chain: Chain::default(),
        pending: 0,
    };
    let q = [J, T, L, S, Z, O];
    let keys = choices(s, &q)
        .map(|(_, after, _, has_t)| Slots::new(Some(moves::Rotations::Quarter), has_t, &after, &q))
        .collect::<Vec<_>>();
    assert_eq!(
        keys,
        [
            Slots::Known(2, moves::Rotations::Quarter),
            Slots::Known(1, moves::Rotations::Quarter)
        ]
    );
    let value = |n| {
        terrain(
            &s,
            Slots::Known(n, moves::Rotations::Quarter),
            &Weights::default(),
        )
    };
    assert!(value(1) > value(0));
    assert!(value(2) > value(1));
    // Empty hold consumes both the current piece and the next piece.
    let empty = State { held: None, ..s };
    let (_, after, p, has_t) = choices(empty, &q).nth(1).unwrap();
    assert_eq!(p, T);
    assert_eq!(
        Slots::new(Some(moves::Rotations::Quarter), has_t, &after, &q),
        Slots::Known(0, moves::Rotations::Quarter)
    );
}

#[test]
fn pc_witness_does_not_survive_a_change_of_observation() {
    let mut v = View {
        rotations: Default::default(),
        board: Board([15, 15, 63, 63, 63, 63, 63, 63, 63, 48]),
        held: Some(T),
        queue: [O, I, S, Z, J, L],
        bag: Default::default(),
        chain: Chain::default(),
        cadence: 500u32.into(),
        packets: vec![5],
        delayed: vec![],
    };
    let mut p = Planner::new(Style::Spin, Weights::default());
    p.width_override = Some(12);
    p.choose(v.clone(), None, None).unwrap();
    assert_eq!(p.pc_witness.len(), 2);
    assert_eq!(p.route.report()["pc_at"], 2);
    v.board = Board([2047, 2047, 2047, 2047, 2047, 2047, 2047, 2047, 2047, 0]);
    v.held = Some(I);
    v.queue = [T, O, S, Z, J, L];
    v.packets = vec![9];
    let response = p.choose(v.clone(), None, None).unwrap();
    assert!(p.pc_witness.is_empty());
    assert!(response.starts_with('S'));
    let mv = moves::replay(&v.board, I, &response[1..]).unwrap();
    assert_eq!(v.board.judge(&mv), Ok(4));
}

#[test]
fn play_both_sides_of_each_setup() {
    for case in cases() {
        for mirror in [false, true] {
            let outcome = case.run(Style::Spin, mirror, 0);
            assert!(
                case.success(&outcome),
                "{:?} mirror={mirror} {outcome:?}",
                case.setup
            );
        }
    }
}

#[test]
#[ignore = "varied suffixes and mirrored stacking cases"]
fn setup_benchmark() {
    for case in cases() {
        for style in [Style::Tactics, Style::Power, Style::Spin] {
            let mut solved = 0;
            for seed in 1..=12 {
                for mirror in [false, true] {
                    solved += usize::from(case.success(&case.run(style, mirror, seed)));
                }
            }
            println!("{:?} {style:?}: {solved}/24", case.setup);
        }
    }
}

// TC15 ICLY vs CZSMALL0402, 19.367 s. Only OLISOT and held J come
// from the frame. Use a synthetic continuation, no more incoming garbage,
// and re-score every move under the local rules.
fn icly() -> Scenario {
    Scenario {
        board: Board([3, 3, 0, 0, 0, 15, 31, 31, 15, 15]),
        held: Some(J),
        queue: vec![O, L, I, S, O, T, Z, J, L, I, T, O, S],
        locks: 6,
        chain: Chain {
            b2b: true,
            streak: 3,
        },
        opening: false,
    }
}

// Syakegohan vs Kazu, round 1, 19 locks. Undo the swap visible at
// 14.12 s using the previous frame. No new garbage in the local drill.
fn kazu() -> Scenario {
    let mut board = Board([31, 31, 7, 7, 0, 3, 3, 23, 63, 63]);
    for (n, x) in [(6, 4), (3, 6), (5, 8)] {
        assert!(!board.rise(n, x));
    }
    Scenario {
        board,
        held: Some(Z),
        queue: vec![T, Z, S, I, O, L, T, J, I, S],
        locks: 4,
        chain: Chain::default(),
        opening: false,
    }
}

// Same game as kazu(). The S was tucked under the first S before
// the incoming triple. Keep the practice board free of new garbage.
fn kazu_tuck() -> Scenario {
    Scenario {
        board: Board([127, 127, 103, 1, 10, 15, 63, 63, 31, 511]),
        held: Some(T),
        queue: vec![L, J, I, S, Z, O, T, Z, S, I, O, L, T, J],
        locks: 6,
        chain: Chain::default(),
        opening: false,
    }
}

fn syakegohan() -> Scenario {
    Scenario {
        board: Board([255, 255, 255, 63, 15, 10, 97, 255, 255, 511]),
        held: Some(T),
        queue: vec![S, Z, O, T, Z, S, I, O, L, T, J],
        locks: 4,
        chain: Chain::default(),
        opening: false,
    }
}

#[test]
fn an_s_can_go_under_the_first_bag_overhang() {
    for reflected in [false, true] {
        let mut before = Board([127, 115, 97, 1, 10, 15, 63, 63, 31, 511]);
        let mut after = kazu_tuck().board;
        let piece = if reflected {
            before.0.reverse();
            after.0.reverse();
            Z
        } else {
            S
        };
        let m = moves::generate(&before, piece)
            .into_iter()
            .find(|m| {
                let mut b = before;
                b.judge(m) == Ok(0) && b == after
            })
            .unwrap();
        assert!(m.path.contains('D'));
        let replayed = moves::replay(&before, piece, &m.path).unwrap();
        let mut deep = false;
        moves::for_each_lock(&before, piece, |cells, spin| {
            deep |= cells == replayed.cells && spin == replayed.spin
        });
        assert!(deep);
        assert_eq!(before.judge(&replayed), Ok(0));
        assert_eq!(before, after);
        let outcome = kazu_tuck().play(Style::Spin, reflected, None);
        assert!(outcome.raw >= 6 && outcome.doubles >= 1);
    }
}

#[test]
fn a_delayed_triple_can_still_connect_to_a_double() {
    let case = syakegohan();
    for reflected in [false, true] {
        let mut b = case.board;
        if reflected {
            b.0.reverse();
        }
        // The triple on lock 17 is immediately available in the frame.
        assert!(moves::generate(&b, T).into_iter().any(|m| {
            let mut after = b;
            m.spin == Spin::Full && after.judge(&m) == Ok(3)
        }));
        // A local alternative can start a combo before cashing it in.
        let mut frames = vec![];
        let outcome = case.play(Style::Spin, reflected, Some(&mut frames));
        assert!(outcome.raw >= 11 && outcome.doubles >= 1);
        assert!(
            frames
                .iter()
                .any(|f| f["spin"] == "Full" && f["lines"] == 3)
        );
    }
}

#[test]
fn parapet_single_opens_the_fourth_row_for_the_i() {
    // First TSS example at https://four.lol/methods/parapet/. Only three
    // clean rows below the cap. The preview after T and I is synthetic.
    let case = Scenario {
        board: Board([31, 31, 31, 31, 63, 47, 7, 8, 63, 31]),
        held: None,
        queue: vec![T, I, L, S, O, J, Z, T],
        locks: 2,
        chain: Chain::default(),
        opening: false,
    };
    for reflected in [false, true] {
        let mut opened = [15, 15, 15, 15, 31, 31, 31, 0, 31, 15];
        let mut rest = [0, 0, 0, 0, 1, 1, 1, 0, 1, 0];
        if reflected {
            opened.reverse();
            rest.reverse();
        }
        // Assert the cells and the referee credit, not any particular
        // sequence of keys. A half turn is optional on this roof.
        for style in [Style::Tactics, Style::Spin, Style::Spin180] {
            let mut steps = vec![];
            let played = case.play(style, reflected, Some(&mut steps));
            assert_eq!(steps[0]["piece"], "T");
            assert_eq!(steps[0]["spin"], "Full");
            assert_eq!(steps[0]["lines"], 1);
            assert_eq!(steps[0]["after"], json!(opened));
            assert_eq!(steps[1]["piece"], "I");
            assert_eq!(steps[1]["lines"], 4);
            assert_eq!(steps[1]["after"], json!(rest));
            assert_eq!(played.raw, 7);
        }
    }
}

#[test]
fn kazu_opens_a_capped_well_in_time_for_the_quad() {
    let case = kazu();
    for reflected in [false, true] {
        let mut b = case.board;
        if reflected {
            b.0.reverse();
        }
        let mut chain = case.chain;
        let mut total = 0;
        for (piece, mut cells, lines) in [
            (Z, [(3, 17), (4, 16), (4, 17), (5, 16)], 0),
            (T, [(5, 17), (6, 16), (6, 17), (7, 17)], 1),
            (Z, [(2, 16), (2, 17), (3, 17), (3, 18)], 1),
            (I, [(4, 8), (4, 9), (4, 10), (4, 11)], 4),
        ] {
            let piece = if reflected {
                cells.iter_mut().for_each(|(x, _)| *x = 9 - *x);
                cells.sort_unstable();
                mirror(piece)
            } else {
                piece
            };
            let m = moves::generate(&b, piece)
                .into_iter()
                .find(|m| m.cells == cells && (piece != T || m.spin == Spin::Full))
                .unwrap_or_else(|| panic!("no {piece:?} at {cells:?} on {b:?}"));
            let replayed = moves::replay(&b, piece, &m.path).unwrap();
            assert_eq!(b.judge(&replayed), Ok(lines));
            total += chain.score(lines, replayed.spin, false).total();
        }
        assert_eq!(total, 7);
        let played = case.play(Style::Spin, reflected, None);
        assert!(played.raw >= 9 && played.quad_after && played.opened == 4);
        let mut frames = vec![];
        let forced = case.replay(Style::Spin, reflected, Some(&mut frames), Some(6));
        // The first lock is free. From the second on, a non-clear raises
        // six lines. Block with a single instead of waiting for the double.
        assert_eq!(
            frames
                .iter()
                .map(|f| f["lines"].as_u64().unwrap())
                .collect::<Vec<_>>(),
            [0, 1, 1, 4]
        );
        assert_eq!(frames[1]["spin"], "Full");
        assert_eq!(frames[3]["pending"], 0);
        assert_eq!(frames[3]["sent"], 1);
        assert_eq!(forced.raw, 7);
    }
}

#[test]
fn single_can_repair_parity_but_two_doubles_are_possible() {
    let case = cases()
        .into_iter()
        .find(|c| c.setup == Setup::Parity)
        .unwrap();
    let mut b = case.board;
    let mut chain = Chain::default();
    let mut total = 0;
    // The diagram uses a single on the right before covering the
    // depression on the left. Pin the cells, but derive the inputs.
    for (piece, cells, lines) in [
        (S, [(0, 6), (1, 6), (1, 7), (2, 7)], 0),
        (T, [(7, 4), (8, 3), (8, 4), (8, 5)], 1),
        (O, [(5, 5), (5, 6), (6, 5), (6, 6)], 0),
        (J, [(7, 5), (8, 5), (9, 4), (9, 5)], 0),
        (T, [(2, 5), (3, 4), (3, 5), (4, 5)], 2),
    ] {
        let m = moves::generate(&b, piece)
            .into_iter()
            .find(|m| m.cells == cells && (piece != T || m.spin == Spin::Full))
            .unwrap_or_else(|| panic!("no {piece:?} at {cells:?} on {b:?}"));
        let replayed = moves::replay(&b, piece, &m.path).unwrap();
        assert_eq!(b.judge(&replayed), Ok(lines));
        total += chain.score(lines, replayed.spin, false).total();
    }
    assert_eq!(total, 7);
    // With empty Hold the same supply also allows a double on the
    // first move. Both versions must beat the reference in five locks.
    for reflected in [false, true] {
        assert!(case.success(&case.run(Style::Spin, reflected, 0)));
    }
}

#[test]
fn icly_position_has_a_clean_six_lock_continuation() {
    // A counterfactual line from the visible six only. Continuing the
    // active combo is another option under Jstris scoring.
    let case = icly();
    let mut board = case.board;
    let targets = [
        [3, 3, 0, 3, 3, 15, 31, 31, 15, 15],
        [3, 3, 0, 3, 3, 63, 63, 63, 15, 15],
        [63, 3, 0, 3, 3, 63, 63, 63, 15, 15],
        [63, 3, 0, 27, 15, 63, 63, 63, 15, 15],
        [63, 3, 0, 27, 15, 63, 63, 63, 63, 63],
        [15, 1, 0, 7, 3, 15, 15, 15, 15, 15],
    ];
    for (i, (piece, target)) in case.queue.iter().zip(targets).enumerate() {
        let mv = moves::generate(&board, *piece)
            .into_iter()
            .find(|m| {
                let mut b = board;
                b.judge(m) == Ok(if i == 5 { 2 } else { 0 })
                    && b == Board(target)
                    && (i != 5 || m.spin == Spin::Full)
            })
            .unwrap();
        board
            .judge(&moves::replay(&board, *piece, &mv.path).unwrap())
            .unwrap();
    }
    for mirror in [false, true] {
        let played = case.play(Style::Spin, mirror, None);
        assert!(played.doubles >= 1 && played.raw >= 5);
    }
}
