//! Incremental timing preferences over the Bag baseline. Never change the
//! judge's attack or the cached edge, which can reappear under new pressure.
use super::*;

// Reward actual defense first, then efficient bursts. A single that
// breaks B2B for no damage should not earn credit just for keeping REN.
pub(super) fn credit(
    before: &State,
    after: &State,
    sent: i32,
    deferred: u32,
    pressure: i32,
) -> i32 {
    if after.chain.streak == 0 || after.board == Board::default() {
        return 0;
    }
    let cancelled = before.pending - after.pending;
    let due = before.pending.saturating_sub(deferred);
    let urgent = cancelled.min(due);
    let peak = 64 - before.board.0.iter().max().unwrap().leading_zeros();
    let danger = (peak + due).saturating_sub(10).min(6) as i32;
    let defense = danger * (8 * urgent as i32 + 3 * (cancelled - urgent) as i32);
    let ren = before.chain.streak.min(5) as i32;
    let burst = sent.min(6) * (ren * 5 + pressure / 3);
    let keep = if before.chain.b2b && !after.chain.b2b && ren < 2 && danger == 0 {
        -55
    } else {
        0
    };
    defense + burst + keep
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Piece::*, rules::Meter, supply::Supply};
    use live::{Planner, Style, View};

    fn position() -> View {
        View {
            rotations: Default::default(),
            board: Board([3, 3, 3, 3, 3, 3, 0, 0, 0, 0]),
            queue: [O, O, J, I, T, L],
            held: Some(Z),
            chain: Chain::default(),
            bag: Default::default(),
            packets: vec![],
            delayed: vec![],
            cadence: 200u32.into(),
        }
    }

    fn state(v: &View, pending: u32) -> State {
        State {
            board: v.board,
            held: v.held,
            chain: v.chain,
            pending,
            cursor: 0,
        }
    }

    #[test]
    fn fifo_matches_judge_before_at_and_after_activation() {
        let mut v = position();
        v.board = Board([31, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        let mut meter = Meter::default();
        for (frame, n) in [(0, 2), (200, 4), (400, 3)] {
            meter.push(frame, n, 7);
        }
        let mut s = state(&v, 9);
        // Quad cancels two due and two delayed lines. The first quiet
        // lock is still too early to raise any of the five remaining lines.
        for (time, future, piece) in [(500, 7, I), (699, 7, O), (700, 3, O), (900, 0, O)] {
            let mv = moves::generate(&s.board, piece)
                .into_iter()
                .find(|mv| piece == O || mv.cells.iter().all(|&(x, _)| x == 9))
                .unwrap();
            let mut board = s.board;
            let lines = board.judge(&mv).unwrap();
            let mut chain = s.chain;
            let raw = chain
                .score(lines, mv.spin, board == Board::default())
                .total();
            let expected_sent = meter.cancel(raw);
            let (risen, _) = meter.insert(&mut board, time, lines != 0);
            let (after, _, sent, _) =
                transition_at(s, piece, &mv.cells, mv.spin, &Weights::default(), future, 0);
            assert_eq!(sent, i32::from(expected_sent));
            assert_eq!(after.pending, meter.pending());
            if lines == 0 {
                assert_eq!(risen, s.pending - after.pending);
            }
            s = State { board, ..after };
        }
        assert_eq!(s.pending, 0);
    }

    #[test]
    fn same_meter_different_activation_separates_cached_edges() {
        let mut g = graph::Graph::default();
        let s = state(&position(), 7);
        for delayed in [0, 4, 7, 0] {
            g.deferred = delayed;
            let mut seen = 0;
            g.expand(
                s,
                O,
                graph::Surface::new(Slots::Legacy(false), 0),
                &Weights::default(),
                0,
                |after, _, _, _, _, _| {
                    assert_eq!(after.pending, delayed);
                    seen += 1;
                },
            );
            assert!(seen > 0);
        }
    }

    #[test]
    fn high_ren_sends_and_danger_switches_to_cancellation() {
        let mut s = state(&position(), 0);
        s.chain.b2b = true;
        let mut clear = s;
        clear.chain.b2b = false;
        clear.chain.streak = 1;
        assert!(credit(&s, &clear, 0, 0, 10) < 0);
        s.chain.streak = 6;
        clear.chain.streak = 7;
        assert!(credit(&s, &clear, 4, 0, 30) > credit(&s, &clear, 1, 0, 30));
        s.pending = 14;
        clear.pending = 10;
        assert!(credit(&s, &clear, 0, 0, 0) > credit(&s, &clear, 0, 14, 0));
    }

    #[cfg(not(feature = "attack"))]
    #[test]
    fn pc_can_block_a_packet_but_cannot_wait_through_a_rise_or_break_ren() {
        let mut planner = Planner::new(Style::Tempo, Weights::default());
        let mut v = position();
        v.delayed = vec![(5, 200)];
        let action = planner.choose(v.clone(), None, None).unwrap();
        assert!(planner.pc_selected);
        assert_eq!(planner.deferred, [5, 0, 0, 0, 0, 0, 0]);
        let mut finish = v.clone();
        let first = moves::replay(&v.board, O, &action[1..]).unwrap();
        assert_eq!(finish.board.judge(&first), Ok(0));
        finish.delayed.clear();
        finish.packets = vec![5];
        finish.chain.streak = 6;
        finish.queue.rotate_left(1);
        let last = planner.choose(finish.clone(), None, None).unwrap();
        assert!(planner.pc_selected);
        let mv = moves::replay(&finish.board, O, &last[1..]).unwrap();
        assert_eq!(finish.board.judge(&mv), Ok(2));
        assert_eq!(finish.board, Board::default());
        v.delayed.clear();
        v.packets = vec![5];
        planner.choose(v.clone(), None, None).unwrap();
        assert!(!planner.pc_selected);
        v.packets.clear();
        v.chain.streak = 3;
        planner.choose(v, None, None).unwrap();
        assert!(!planner.pc_selected);
    }

    #[cfg(all(not(feature = "attack"), not(target_arch = "wasm32")))]
    #[test]
    fn shared_pool_matches_serial_and_expired_pc_falls_back_to_a_legal_move() {
        let run = || {
            let mut planner = Planner::new(Style::Tempo, Weights::default());
            let mut v = position();
            let mut picked = vec![];
            for delay in [300, 0, 200] {
                v.delayed = if delay == 0 { vec![] } else { vec![(5, delay)] };
                v.packets = if delay == 0 { vec![5] } else { vec![] };
                let action = planner.choose(v.clone(), None, None).unwrap();
                assert_eq!(planner.pc_selected, delay != 0);
                picked.push(action);
            }
            let fallback = planner
                .choose(v.clone(), None, Some(std::time::Instant::now()))
                .unwrap();
            assert!(!planner.pc_selected);
            let p = if fallback.starts_with('S') { Z } else { O };
            assert!(moves::replay(&v.board, p, &fallback[1..]).is_some());
            picked
        };
        let expected = run();
        for n in [2, 4] {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(n)
                .build()
                .unwrap();
            assert_eq!(pool.install(run), expected);
        }
    }

    // Synthetic four-row well. The supply is sampled independently of
    // the fixture. Count completed PCs, not just solver hits on move one.
    #[test]
    #[ignore = "research: six-lock perfect clear scenarios"]
    fn six_lock_pc_drill() {
        for style in [
            Style::Bag,
            Style::Pc,
            Style::Tempo,
            Style::Tactics,
            Style::Coach,
        ] {
            let mut wins = 0;
            for seed in 215000..215128 {
                let mut supply = Supply::new(seed);
                supply.take(true);
                let mut plan = Planner::new(style, Weights::default());
                plan.turns = 10;
                let mut v = position();
                v.board = Board([15, 15, 15, 15, 0, 0, 0, 0, 0, 0]);
                for _ in 0..6 {
                    v.queue = supply.visible();
                    v.held = supply.held;
                    v.bag = supply.bag;
                    let action = plan.choose(v.clone(), None, None).unwrap();
                    let piece = supply.take(action.starts_with('S'));
                    let mv = moves::replay(&v.board, piece, &action[1..]).unwrap();
                    let lines = v.board.judge(&mv).unwrap();
                    let pc = v.board == Board::default();
                    v.chain.score(lines, mv.spin, pc);
                    if pc {
                        wins += 1;
                        break;
                    }
                }
            }
            eprintln!("{style:?} completed {wins}/128 six-lock PCs");
        }
    }
}
