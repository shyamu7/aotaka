use super::*;
use Piece::*;

fn position() -> View {
    View {
        rotations: Default::default(),
        board: Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]),
        queue: [S, I, Z, J, L, O],
        held: None,
        chain: Chain::default(),
        bag: Default::default(),
        cadence: 500u32.into(),
        packets: vec![],
        delayed: vec![],
    }
}

#[test]
fn pc_witness_obeys_the_observed_seats_rotations_on_every_ply() {
    // 627340, P1 after lock 12. Swap in L, swap in J for a covered
    // half turn, then play L. The new input first matters below the root.
    let mut v = position();
    v.cadence = crate::Cadence::at(307692308, 13).unwrap();
    v.board = Board([15, 15, 7, 1, 15, 14, 2, 3, 7, 7]);
    v.queue = [J, S, L, Z, I, T];
    v.held = Some(L);
    v.chain.b2b = true;
    let old = scan(&v, true, None);
    assert_eq!(old.target, Some(3));
    assert!(old.checked && old.sends.is_none());
    v.rotations = moves::Rotations::Jstris180;
    let full = scan(&v, true, None);
    assert_eq!(full.target, old.target);
    assert!(full.checked && full.sends.unwrap()[2] > 0);
    assert_eq!(scan(&v, false, None).sends, None);

    // One lock later, five visible rows are due before the final lock.
    v.cadence.advance();
    v.board = Board([7, 7, 7, 7, 7, 6, 0, 1, 3, 3]);
    v.queue = [S, L, Z, I, T, O];
    v.held = Some(J);
    v.chain = Chain {
        streak: 1,
        b2b: false,
    };
    v.delayed.push((5, 192));
    let after = scan(&v, true, None);
    assert_eq!(after.target, Some(2));
    assert!(after.sends.unwrap()[1] > 0);
    v.rotations = moves::Rotations::Quarter;
    assert_eq!(scan(&v, true, None).sends, None);
}

#[test]
fn one_lock_needs_access_to_the_i_and_uses_net_damage() {
    let mut v = position();
    let geometry = scan(&v, false, None);
    assert_eq!(geometry.target, Some(1));
    assert!(!geometry.checked);
    assert_eq!(geometry.nodes, 0);
    assert_eq!(scan(&v, true, None).sends, Some([10, 0, 0]));
    v.held = Some(T);
    let blocked = scan(&v, true, None);
    assert!(blocked.checked);
    assert_eq!(blocked.sends, None);
    v.held = Some(I);
    v.packets.push(3);
    v.delayed.push((2, 250));
    assert_eq!(scan(&v, true, None).sends, Some([5, 0, 0]));
    v.packets.push(6);
    assert_eq!(scan(&v, true, None).sends, Some([0; 3]));
}

#[test]
fn tall_target_and_garbage_timing() {
    let mut v = position();
    v.board = Board([255; 10]);
    v.board.0[5] = 0;
    v.queue = [I, I, Z, J, L, O];
    let alert = scan(&v, true, None);
    assert_eq!((alert.target, alert.sends), (Some(2), Some([4, 10, 0])));
    // Four empty pairs can only be filled by two O's, with no clear on lock 1.
    v.board = Board([3, 3, 0, 0, 3, 3, 0, 0, 3, 3]);
    v.queue = [O, O, Z, J, L, I];
    v.delayed.push((4, 1));
    assert_eq!(scan(&v, true, None).sends, Some([0, 6, 0]));
    v.delayed.clear();
    v.packets.push(4);
    let raised = scan(&v, true, None);
    assert!(raised.rise_possible && raised.checked && raised.sends.is_none());
    v.board.0[2] |= 1;
    assert_eq!(scan(&v, true, None).target, None);
}

#[test]
fn timeout_and_unknown_top_are_not_negative_proofs() {
    let mut v = position();
    let expired = scan(&v, true, Some(Instant::now()));
    assert!(expired.interrupted && !expired.checked && expired.sends.is_none());
    let original = scan(&v, true, None);
    v.board.0[0] |= 1 << 25;
    assert_eq!(original, scan(&v, true, None));
    v.board.0[1] |= 1 << 19;
    let clipped = scan(&v, true, None);
    assert!(clipped.clipped && !clipped.checked && clipped.sends.is_none());
}

#[test]
fn sealed_cut_and_three_steps() {
    let mut v = position();
    v.board = Board([0, 1, 1, 1, 1, 0, 0, 0, 1, 1]);
    assert_eq!(scan(&v, false, None).target, None);
    v.board = Board([3, 3, 0, 0, 0, 0, 0, 0, 3, 3]);
    v.queue = [O, O, O, S, Z, I];
    let alert = scan(&v, true, None);
    assert_eq!((alert.target, alert.sends), (Some(3), Some([0, 0, 10])));
}

#[test]
fn unequal_clocks_keep_crossfire_and_expiry_distinct() {
    // Enemy sends at 100, 300, 500. Our first follow-up is at 500.
    let c = Schedule::new(500, 200, Some(100));
    let w = c.window(1);
    assert_eq!((w.start, w.before, w.through, w.due), (0, 2, 3, 0));
    let w = c.window(2);
    assert_eq!((w.start, w.before, w.through, w.due), (3, 3, 3, 3));
    for p in [
        1, 40, 83, 125, 167, 199, 200, 249, 250, 251, 333, 499, 500, 501, 1429, 180000,
    ] {
        let c = Schedule::new(p, p, Some(0));
        let deadline = 500u32.div_ceil(p) as usize;
        assert_eq!(c.window(deadline - 1).due, 0);
        assert_eq!(c.window(deadline).due, 1);
        assert_eq!(c.window(0).before, 0);
        assert_eq!(c.window(0).through, 1);
    }
}

#[test]
fn cover_requires_agreement_and_an_exposed_lock() {
    let v = position();
    let a = scan(&v, true, None);
    let schedule = Schedule::new(200, 500, Some(500));
    assert!(schedule.check_spawn(Some(a), [10, 0, 0]));
    assert!(!schedule.check_spawn(Some(a), [9, 0, 0]));
    assert!(!schedule.check_spawn(Some(a), [0, 10, 0]));
    assert!(!schedule.check_spawn(Some(a), [10, 2, 0]));
    assert!(!schedule.check_spawn(None, [10, 0, 0]));
    for offset in [Some(501), None] {
        assert!(!Schedule::new(200, 500, offset).check_spawn(Some(a), [10, 0, 0]));
    }
    let mut v = v;
    v.board = Board([3, 3, 0, 0, 0, 0, 0, 0, 3, 3]);
    v.queue = [O, O, O, S, Z, I];
    let a = scan(&v, true, None);
    let c = Schedule::new(500, 500, Some(0));
    assert!(c.check_spawn(Some(a), [0, 0, 10]));
    let earlier = Alert {
        sends: Some([1, 0, 10]),
        ..a
    };
    assert!(!c.check_spawn(Some(earlier), [0, 0, 10]));
}

#[test]
fn a_response_requires_net_pressure_within_a_known_horizon() {
    use live::Style::*;
    let mut v = position();
    let alert = scan(&v, true, None);
    let c = Schedule::new(100, 1000, Some(500));
    assert_eq!(c.response(PcGuard, Some(alert)), Response::Guard(1));
    assert_eq!(c.response(PcRush, Some(alert)), Response::Rush(10));
    assert_eq!(c.response(PcScout, Some(alert)), Response::Normal);
    assert_eq!(c.response(PcGuard, None), Response::Normal);
    assert_eq!(
        c.response(PcGuard, Some(scan(&v, false, None))),
        Response::Normal
    );
    for t in [None, Some(501)] {
        assert_eq!(
            Schedule::new(100, 1000, t).response(PcGuard, Some(alert)),
            Response::Normal
        );
    }
    v.packets.push(7);
    assert_eq!(
        c.response(PcRush, Some(scan(&v, true, None))),
        Response::Normal
    );
}

#[test]
fn fractional_clock_boundary_matches_garbage_and_intercept_horizons() {
    let pace = crate::Cadence::from_pps(12.).unwrap();
    let mut enemy = crate::Cadence::from_pps(3.).unwrap();
    let mut me = pace;
    for _ in 0..12 {
        let c = Schedule::new(me, enemy, Some(0));
        assert_eq!(c.window(5).due, 0);
        assert_eq!(c.window(6).due, 1);
        let e = Schedule::new(me, enemy, Some(1));
        assert_eq!(e.window(6).due, 0);
        assert_eq!(e.window(7).due, 1);
        me.advance();
        enemy.advance();
    }
}

#[test]
fn attacks_do_not_distinguish_blocked_from_inserted_garbage() {
    for (times, quiet, expected) in [
        ([100, 300, 500], [true, false, false], 6), // still in transit
        ([0, 499, 998], [true, true, false], 6),
        ([0, 500, 1000], [true, true, false], 10), // a quiet lock inserts at exactly 500
        ([0, 500, 1000], [true, false, false], 6), // a single blocks even if it sends zero
    ] {
        let mut credit = Credit::default();
        credit.send(4, release(0, &times, &quiet));
        credit.receive(0, 0);
        credit.receive(1, 0);
        assert_eq!(credit.receive(2, 10), expected);
    }
}

#[test]
fn forecast_credit_matches_judge_fifo_across_clock_ratios() {
    use crate::rules::Meter;
    let mut rng = crate::supply::Stream(404);
    for rate in [0.5, 1.25, 1.99, 2., 2.01, 3.25, 4.5, 12., 40., 1000.] {
        let c = crate::Cadence::from_pps(rate).unwrap();
        for _ in 0..500 {
            let mut m = Meter::default();
            let mut credit = Credit::default();
            let offset = rng.below(c.floor() as u64) as u32;
            let times: [u32; 4] = std::array::from_fn(|i| offset + c.elapsed(i));
            let quiet = std::array::from_fn(|_| rng.below(2) == 0);
            let mut prev = 0;
            for (i, now) in times.into_iter().enumerate() {
                let t = prev + rng.below(u64::from(now - prev) + 1) as u32;
                let n = rng.below(10) as u8 + 1;
                let raw = if quiet[i] { 0 } else { rng.below(11) as u8 };
                if t < now {
                    m.push(t, n, 5);
                    credit.send(n, release(t, &times, &quiet));
                }
                assert_eq!(m.cancel(raw), credit.receive(i, raw));
                m.insert(&mut Board::default(), now, !quiet[i]);
                if t == now {
                    m.push(t, n, 5);
                    credit.send(n, release(t, &times, &quiet));
                }
                assert_eq!(m.pending(), u32::from(credit.total));
                prev = now + 1;
            }
        }
    }
}
