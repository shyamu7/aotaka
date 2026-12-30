use super::*;
use Piece::*;
#[derive(Clone)]
struct Mock;
impl Domain for Mock {
    type State = u32;
    fn key(&self, s: &u32) -> Vec<u8> {
        s.to_le_bytes().to_vec()
    }
    fn expand(&self, s: &u32, q: &[Piece], _: &Stop) -> Vec<Edge<u32>> {
        assert!((1..=2).contains(&q.len()));
        (0..3)
            .map(|i| Edge {
                state: s * 3 + i + 1,
                command: format!("{s}-{i}"),
                consumed: 1,
                gain: if *s == 2 { 5000 } else { 0 },
                terrain: 100 - i64::from(i) * 10,
            })
            .collect()
    }
}
fn request(algorithm: Algorithm) -> Request<Mock> {
    Request {
        game: Mock,
        root: 0,
        visible: vec![O, S, T],
        bag: Bag::remaining(&[Z, L, J, I]),
        settings: Settings {
            algorithm,
            width: 3,
            horizon: 3,
            simulations: 32,
            expansions: 64,
            ..Default::default()
        },
        max_expansions: 0,
        budget_us: 0,
        workers: 1,
        pressure: false,
    }
}
fn next() -> Request<Mock> {
    let mut req = request(Algorithm::Graph);
    req.root = 2;
    req.visible = vec![S, T, J];
    req.bag.reveal(J);
    req
}
#[test]
fn only_exact_confirmed_descendants_survive() {
    let mut warm = Session::default();
    let a = warm.search(request(Algorithm::Graph));
    assert_eq!(a.command.as_deref(), Some("0-1"));
    warm.confirm("0-1");
    let b = warm.search(next());
    assert_eq!(b.report["rerooted"], true);
    assert_eq!(b.report["hits"], 1);
    let mut uncached = next();
    uncached.settings.capacity = 0;
    let c = warm.search(uncached);
    assert_eq!(c.report["resident"], 0);
    assert_eq!(c.expansions, b.expansions);
    assert_eq!(c.report["ranking"], b.report["ranking"]);
    for i in 0..6 {
        warm.search(request(Algorithm::Graph));
        if i != 0 {
            warm.confirm("0-1")
        }
        let mut altered = next();
        match i {
            1 => altered.visible[0] = T,
            2 => altered.root += 1,
            3 => altered.bag = Bag::FULL,
            4 => altered.visible[2] = T,
            5 => warm.confirm("other"),
            _ => {}
        }
        let report = warm.search(altered).report;
        assert_eq!(report["compatible"], false);
        assert_eq!(report["hits"], 0)
    }
}
#[test]
fn unknown_bag_can_reuse_known_draws_only() {
    let mut session = Session::default();
    let mut a = request(Algorithm::Graph);
    a.bag = Bag::default();
    session.search(a);
    session.confirm("0-1");
    let mut b = next();
    b.bag = Bag::default();
    assert_eq!(session.search(b).report["rerooted"], true);
}
#[test]
fn sampled_queues_respect_known_boundary_and_merge_shared_prefix() {
    let mut req = request(Algorithm::Multi);
    req.settings.horizon = 7;
    let qs = frontier::futures(&req.visible, req.bag, req.settings, true);
    assert_eq!(qs.len(), 3);
    assert_eq!(
        qs,
        frontier::futures(&req.visible, req.bag, req.settings, true)
    );
    for q in qs {
        assert!(q.starts_with(&req.visible));
        let mut left = req.bag;
        for &p in &q[3..] {
            left.reveal(p);
            assert_ne!(left, Bag::default())
        }
    }
    assert_eq!(
        frontier::futures(&req.visible, Bag::default(), req.settings, true),
        vec![req.visible.clone()]
    );
    let result = Session::default().search(req);
    assert_eq!(result.report["depth"], 7);
    assert!(result.report["merged"].as_u64().unwrap() > 0);
    assert_eq!(result.report["ranking"][0]["votes"], 3);
}
#[test]
fn parallel_and_serial_results_agree() {
    for algorithm in [Algorithm::Graph, Algorithm::Puct, Algorithm::Multi] {
        let mut req = request(algorithm);
        req.settings.horizon = 4;
        let a = Session::default().search(req);
        let mut req = request(algorithm);
        req.settings.horizon = 4;
        req.workers = 3;
        let b = Session::default().search(req);
        assert_eq!(a.report, b.report);
        if algorithm == Algorithm::Puct {
            assert_eq!(b.report["simulations"], 32);
            let visits: u64 = b.report["ranking"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["visits"].as_u64().unwrap())
                .sum();
            assert_eq!(visits, 32);
            assert_eq!(b.command.as_deref(), Some("0-1"));
        }
    }
}
#[test]
fn auto_limits_admission_before_dispatch() {
    let mut req = request(Algorithm::Auto);
    req.pressure = true;
    req.settings.adaptive = true;
    req.settings.capacity = 5;
    req.max_expansions = 100;
    let r = Session::default().search(req);
    assert_eq!(r.report["algorithm"], "graph");
    assert_eq!(r.report["limit"], 15);
    assert_eq!(r.report["passes"], 2);
    assert_eq!(r.report["resident"], 3);
    for n in 1..4 {
        let mut req = request(Algorithm::Auto);
        req.max_expansions = n;
        let r = Session::default().search(req);
        assert_eq!(r.expansions, 0);
        assert!(r.command.is_none());
    }
    let mut req = request(Algorithm::Auto);
    assert_eq!(
        Session::default().search(request(Algorithm::Auto)).report["algorithm"],
        "multi"
    );
    req.bag = Bag::default();
    assert_eq!(Session::default().search(req).report["algorithm"], "puct");
}
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn only_latest_immutable_publication_is_observable() {
    let mut worker = Background::default();
    let read = |w: &Background<Mock>| {
        let start = Instant::now();
        loop {
            if let Some(a) = w.latest() {
                return a;
            }
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
    };
    for _ in 0..20 {
        worker.submit(request(Algorithm::Puct));
        worker.cancel();
        assert!(worker.latest().is_none())
    }
    worker.submit(request(Algorithm::Graph));
    let a = read(&worker);
    worker.confirm(a.command.as_ref().unwrap());
    assert!(worker.latest().is_none());
    worker.submit(next());
    let b = read(&worker);
    assert_eq!(b.report["rerooted"], true);
    assert!(b.command.unwrap().starts_with("2-"));
}
#[test]
fn multi_defaults_reach_beyond_six_visible_draws() {
    for algorithm in [Algorithm::Multi, Algorithm::Auto] {
        let mut req = request(algorithm);
        req.visible = vec![I, O, T, J, S, L];
        req.bag = Bag::remaining(&[Z]);
        req.settings = Settings {
            algorithm,
            adaptive: algorithm == Algorithm::Auto,
            ..Default::default()
        };
        let r = Session::default().search(req);
        assert_eq!(r.report["branches"], 3);
        assert_eq!(r.report["sampled"], true);
        assert_eq!(r.report["depth"], 8);
        assert!(r.expansions <= 32)
    }
}

// Two different first moves reach one common position at the same ply.
// The value of their shared successor must propagate through both parents,
// while incoming rewards remain path-local.
struct Diamond;
impl Domain for Diamond {
    type State = u32;
    fn key(&self, s: &u32) -> Vec<u8> {
        s.to_le_bytes().to_vec()
    }
    fn expand(&self, s: &u32, q: &[Piece], _: &Stop) -> Vec<Edge<u32>> {
        let edge = |state, gain, terrain| Edge {
            state,
            command: format!("{s}->{state}"),
            consumed: 1,
            gain,
            terrain,
        };
        match s {
            0 => vec![edge(1, 10, 0), edge(2, 0, 5)],
            1 => vec![edge(3, 20, 0)],
            2 => vec![edge(3, 40, 0)],
            3 => vec![edge(4, if q[0] == T { 100 } else { -100 }, 0)],
            4 => vec![edge(5, if q[0] == J { 5 } else { 500 }, 0)],
            _ => vec![],
        }
    }
}
fn diamond() -> Request<Diamond> {
    Request {
        game: Diamond,
        root: 0,
        visible: vec![O, S, T, J],
        bag: Bag::default(),
        settings: Settings {
            algorithm: Algorithm::Dag,
            width: 2,
            horizon: 4,
            expansions: 24,
            ..Default::default()
        },
        pressure: false,
        budget_us: 0,
        max_expansions: 0,
        workers: 1,
    }
}
#[test]
fn dag_backs_up_every_parent_and_attributes_shared_work_once() {
    for sampling in [Sampling::Best, Sampling::Ranked, Sampling::Weighted] {
        for workers in [1, 2, 4] {
            let mut req = diamond();
            req.workers = workers;
            req.settings.sampling = sampling;
            let a = Session::default().search(req);
            assert_eq!(a.command.as_deref(), Some("0->2"));
            assert_eq!(a.expansions, 5);
            let d = &a.report["dag"];
            assert_eq!(d["expanded"], 5);
            assert_eq!(d["shared"], 2);
            assert_eq!(d["exclusive"], 2);
            let ranking = &a.report["ranking"];
            assert_eq!(ranking[0]["score"], 145);
            assert_eq!(ranking[1]["score"], 135);
            for r in ranking.as_array().unwrap() {
                assert_eq!(r["exclusive"], 1);
                assert_eq!(r["shared"], 2);
            }
        }
    }
}

#[test]
fn retained_values_require_an_unchanged_continuation_and_exact_confirmation() {
    for mismatch in [false, true] {
        let mut session = Session::default();
        session.search(diamond());
        session.confirm("0->2");
        let mut req = diamond();
        req.root = 2;
        req.visible = vec![S, T, if mismatch { Z } else { J }, L];
        req.settings.horizon = 3;
        let a = session.search(req);
        let d = &a.report["dag"];
        if mismatch {
            assert_eq!(d["reused"], 0);
            assert_eq!(a.report["ranking"][0]["score"], 640);
        } else {
            // Last key now has a second draw, so recompute its parent.
            assert_eq!(d["reused"], 2);
            assert_eq!(d["retained_values"], 0);
            assert_eq!(a.report["ranking"][0]["score"], 145);
        }
    }
    let mut session = Session::default();
    let mut req = diamond();
    req.visible.push(L);
    session.search(req);
    session.confirm("0->1");
    let mut req = diamond();
    req.root = 1;
    req.visible = vec![S, T, J, L, Z];
    req.settings.horizon = 3;
    let a = session.search(req);
    assert_eq!(a.report["dag"]["retained_values"], 3);
    assert_eq!(a.report["ranking"][0]["score"], 125);
}

#[test]
fn dag_memory_and_work_caps_do_not_bypass_admission() {
    for mem in [0, 1, 16] {
        let mut req = diamond();
        req.settings.memory_kib = mem;
        req.max_expansions = 10;
        let a = Session::default().search(req);
        assert!(a.expansions <= 3);
        assert!(a.report["resident_bytes"].as_u64().unwrap() <= mem as u64 * 1024);
        if mem == 0 {
            assert_eq!(a.report["resident"], 0)
        }
    }
    let mut req = diamond();
    req.max_expansions = 1;
    let a = Session::default().search(req);
    assert_eq!(a.expansions, 0);
    assert!(a.command.is_none());
}
#[test]
fn dag_speculation_and_sampling_are_independent_of_thread_count() {
    for sampling in [Sampling::Weighted, Sampling::Ranked, Sampling::Best] {
        let run = |workers| {
            let mut req = request(Algorithm::Dag);
            req.settings.sampling = sampling;
            req.settings.horizon = 7;
            req.settings.branches = 4;
            req.workers = workers;
            let mut a = Session::default().search(req).report;
            assert_eq!(a["branches"], 4);
            assert_eq!(a["sampled"], true);
            a["dag"]["owners"] = Value::Null;
            a["dag"]["migrations"] = Value::Null;
            a
        };
        assert_eq!(run(1), run(3));
    }
}

// Two equally likely reveals. An action that fails on one of them must
// not receive the value of its sole surviving continuation.
struct Reveal;
impl Domain for Reveal {
    type State = u32;
    fn key(&self, s: &u32) -> Vec<u8> {
        s.to_le_bytes().to_vec()
    }
    fn expand(&self, s: &u32, q: &[Piece], _: &Stop) -> Vec<Edge<u32>> {
        let edge = |state, gain| Edge {
            state,
            command: format!("{s}/{state}"),
            consumed: 1,
            gain,
            terrain: 0,
        };
        match s {
            0 => {
                assert_eq!(q, [O, S]);
                vec![edge(1, 10), edge(2, 0), edge(3, 500)]
            }
            1 if q.get(1) == Some(&J) => vec![edge(4, 100)],
            2 => vec![edge(4, 20)],
            _ => vec![],
        }
    }
}
#[test]
fn dead_reveals_keep_probability_mass_and_proven_dead_moves_are_excluded() {
    let req = Request {
        game: Reveal,
        root: 0,
        visible: vec![O, S],
        bag: Bag::remaining(&[J, L]),
        settings: Settings {
            algorithm: Algorithm::Dag,
            horizon: 2,
            width: 3,
            branches: 8,
            ..Default::default()
        },
        pressure: false,
        budget_us: 0,
        max_expansions: 0,
        workers: 2,
    };
    let a = Session::default().search(req);
    assert_eq!(a.report["branches"], 2);
    assert_eq!(a.command.as_deref(), Some("0/2"));
    assert_eq!(a.report["ranking"].as_array().unwrap().len(), 2);
    assert_eq!(a.report["ranking"][0]["score"], 20);
    assert_eq!(a.report["ranking"][1]["score"], -4890);
}

#[test]
fn live_graph_advances_only_a_verified_edge_and_reprices_new_draws() {
    for workers in [1, 2, 4] {
        let mut seat = Session::default();
        let mut req = diamond();
        req.settings.persistent = true;
        req.workers = workers;
        let a = seat.search(req);
        assert_eq!(a.command.as_deref(), Some("0->2"));
        assert_eq!(a.report["dag"]["shared"], 2);
        assert_eq!(a.report["dag"]["generation"], 1);
        assert_eq!(a.report["dag"]["owners"], workers);
        seat.confirm("0->2");
        let mut req = diamond();
        req.settings.persistent = true;
        req.workers = workers;
        req.root = 2;
        req.settings.horizon = 3;
        req.visible = vec![S, T, J, L];
        let b = seat.search(req);
        assert_eq!(b.report["dag"]["generation"], 2);
        assert_eq!(b.report["dag"]["carried"], 1);
        assert_eq!(b.report["ranking"][0]["score"], 145);
        assert_eq!(b.expansions, 2);
        seat.confirm("2->3");
        let mut req = diamond();
        req.settings.persistent = true;
        req.root = 3;
        req.visible = vec![T, Z, L, J];
        let c = seat.search(req);
        assert_eq!(c.report["compatible"], false);
        assert_eq!(c.report["dag"]["generation"], 1);
        assert_eq!(c.report["dag"]["carried"], 0);
    }
}

#[test]
fn visible_links_survive_while_pc_borrows_a_lane() {
    let mut seat = Session::default();
    let mut req = diamond();
    req.settings.persistent = true;
    req.workers = 2;
    req.visible.push(L);
    let first = seat.search(req);
    seat.confirm(first.command.as_deref().unwrap());
    let mut next = diamond();
    next.settings.persistent = true;
    next.root = 2;
    next.settings.horizon = 3;
    next.visible = vec![S, T, J, L, Z];
    let result = seat.search(next);
    assert_eq!(result.report["dag"]["generation"], 2);
    assert_eq!(result.report["dag"]["owners"], 1);
    assert_eq!(result.report["dag"]["relinked"], 1);
    assert_eq!(result.report["ranking"][0]["score"], 145);
}

#[test]
fn persistent_budget_order_and_checkpoints_are_bounded() {
    let mut expected = None;
    for workers in [1, 2, 4] {
        let mut req = request(Algorithm::Dag);
        req.workers = workers;
        req.settings.persistent = true;
        req.settings.horizon = 7;
        req.settings.memory_kib = 16;
        req.max_expansions = 70;
        let partial = std::cell::RefCell::new(Vec::new());
        let a = Session::default().run(req, None, Some(&|part| partial.borrow_mut().push(part)));
        assert_eq!(a.expansions, 21);
        assert!(a.report["resident_bytes"].as_u64().unwrap() <= 16384);
        let ranking = &a.report["ranking"];
        assert_eq!(expected.get_or_insert_with(|| ranking.clone()), ranking);
        assert!(a.report["dag"]["peak_lanes"].as_u64().unwrap() <= workers as u64);
        let checkpoints = partial.into_inner();
        assert!(!checkpoints.is_empty());
        for checkpoint in checkpoints {
            assert_eq!(checkpoint.expansions, 21);
            assert!(checkpoint.command.is_some());
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn pondering(next_lock: bool) -> Request<Mock> {
    let mut r = if next_lock {
        next()
    } else {
        request(Algorithm::Dag)
    };
    r.settings.algorithm = Algorithm::Dag;
    r.settings.persistent = true;
    r.settings.ponder = true;
    r.settings.expansions = 8;
    r.settings.ponder_expansions = 36;
    r.settings.horizon = 6;
    r.workers = 3;
    r
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ponder_advances_once_only_after_confirmed_lock_and_public_reveal() {
    for variant in 0..6 {
        let mut thinker = Thinker::default();
        let mut a = thinker.search(pondering(false));
        thinker.start("0-1", 3, &mut a.report);
        assert_eq!(a.report["ponder"]["status"], "started");
        assert_eq!(a.report["ponder"]["workers"], 2);
        let start = Instant::now();
        while thinker.reserved() > 0 {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        if variant != 5 {
            thinker.confirm(if variant == 1 { "0-0" } else { "0-1" });
        }
        let mut q = pondering(true);
        match variant {
            2 => q.visible[0] = Z,
            3 => q.root = 3,
            4 => q.bag = Bag::FULL,
            _ => (),
        }
        let b = thinker.search(q);
        let stats = &b.report["ponder"]["previous"];
        assert_eq!(b.report["rerooted"], variant == 0, "{b:?}");
        if variant == 0 {
            assert_eq!(stats["expansions"], 36);
            assert_eq!(stats["reused"], true);
            assert_eq!(stats["peak_lanes"], 2);
            assert!(stats["carried"].as_u64().unwrap() > 0);
            assert_eq!(b.expansions, 8);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ponder_quota_and_stop_are_independent_from_foreground_work() {
    let mut t = Thinker::default();
    for (workers, limit, us, status) in [
        (1, 0, 0, "single_worker"),
        (2, 80, 0, "budget"),
        (2, 0, 1_000_000, "budget"),
        (2, 0, 0, "started"),
    ] {
        let mut request = pondering(false);
        request.settings.adaptive = true;
        request.pressure = true;
        request.max_expansions = limit;
        request.budget_us = us;
        let mut a = t.search(request);
        t.start("0-1", workers, &mut a.report);
        assert_eq!(a.report["ponder"]["status"], status);
        if status == "started" {
            assert_eq!(a.report["ponder"]["limit"], 18);
        }
        t.reset();
        assert_eq!(t.reserved(), 0);
    }
    let mut invalid = pondering(false).settings;
    invalid.persistent = false;
    assert!(invalid.validate().is_err());
    invalid.persistent = true;
    invalid.ponder_expansions = 0;
    assert!(invalid.validate().is_err());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ponder_mailbox_waits_at_ceiling_and_respects_explicit_parent_limit() {
    let mut bg = Background::default();
    for cap in [0, 20] {
        let mut req = pondering(false);
        req.max_expansions = cap;
        bg.submit(req);
        let start = Instant::now();
        let advice = loop {
            if let Some(a) = bg.latest()
                && a.report["stop"] != "checkpoint"
            {
                break a;
            }
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        };
        assert_eq!(advice.expansions, if cap == 0 { 36 } else { 6 });
        assert_eq!(
            advice.report["ponder"]["status"],
            if cap == 0 { "complete" } else { "budget" }
        );
        bg.cancel();
        assert!(bg.latest().is_none());
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn ponder_interrupt_at_batch_boundary_keeps_only_completed_rows() {
    // Stall an expansion after several backups; cancellation must not
    // publish a partial row as a dead end in the next generation.
    #[derive(Clone)]
    struct Gate(Arc<AtomicU64>);
    impl Domain for Gate {
        type State = u32;
        fn key(&self, s: &u32) -> Vec<u8> {
            Mock.key(s)
        }
        fn expand(&self, s: &u32, q: &[Piece], stop: &Stop) -> Vec<Edge<u32>> {
            if stop.generation.is_some() && self.0.fetch_add(1, Ordering::AcqRel) == 12 {
                let start = Instant::now();
                while !stop.cancelled() {
                    assert!(start.elapsed().as_secs() < 5);
                    std::thread::yield_now();
                }
                return vec![];
            }
            Mock.expand(s, q, stop)
        }
    }
    let calls = Arc::new(AtomicU64::new(0));
    let req = |next: bool| {
        let r = pondering(next);
        Request {
            game: Gate(calls.clone()),
            root: r.root,
            visible: r.visible,
            bag: r.bag,
            settings: r.settings,
            pressure: false,
            max_expansions: 0,
            budget_us: 0,
            workers: 1,
        }
    };
    let mut seat = Thinker::default();
    let mut a = seat.search(req(false));
    seat.start("0-1", 2, &mut a.report);
    let start = Instant::now();
    while calls.load(Ordering::Acquire) < 13 {
        assert!(start.elapsed().as_secs() < 5);
        std::thread::yield_now();
    }
    seat.confirm("0-1");
    let b = seat.search(req(true));
    assert_eq!(b.report["ponder"]["previous"]["interrupted"], true);
    assert_eq!(b.report["ponder"]["previous"]["reused"], true);
    assert!(b.report["dag"]["carried"].as_u64().unwrap() > 0);
    assert!(b.command.is_some());
}
