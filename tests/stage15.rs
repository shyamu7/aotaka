use aotaka::{
    Board, Piece, Spin,
    engine::{
        campaign::{Event, Kind, Options, Plan},
        policy::{Mode, Policy, Rules},
        strategy::Edge,
    },
    moves,
};
use serde_json::json;

fn edge<'a>(before: &'a Board, after: &'a Board) -> Edge<'a> {
    Edge {
        before,
        after,
        piece: Piece::O,
        held: None,
        remaining: &[],
        bag: Default::default(),
        lines: 0,
        streak: 0,
        before_streak: 0,
        b2b: false,
        spin: Spin::None,
        cells: &[(4, 0), (5, 0), (4, 1), (5, 1)],
        pending: 0,
        rise: 0,
        virtual_rise: 0,
        pc: false,
    }
}
fn enabled(rules: Rules) -> Policy {
    let mut p = Policy::new(rules);
    p.strategy.campaign.enabled = true;
    p
}
fn step(prior: Plan, p: &Policy, e: &Edge<'_>, event: Event) -> Plan {
    prior.advance(
        &p.strategy.campaign,
        p.rules,
        p.tactics,
        p.four_wide,
        e,
        event,
    )
}

#[test]
fn named_spins_require_real_paths_and_local_classification_in_both_directions() {
    // FOUR Polymer T-Spins and the existing Jstris donation regression cases.
    let mut p = enabled(Rules::Jstris);
    for (cols, label, expected) in [
        ([3, 3, 3, 3, 3, 3, 1, 16, 23, 31], "neo", Spin::Mini),
        ([3, 3, 3, 3, 3, 3, 3, 17, 16, 31], "fin", Spin::Full),
        ([3, 3, 3, 3, 3, 3, 19, 16, 21, 31], "iso", Spin::Full),
        ([7, 4, 16, 31, 31, 31, 31, 31, 31, 31], "stsd", Spin::Full),
        (
            [31, 31, 29, 16, 5, 7, 31, 31, 31, 31],
            "imperial_cross",
            Spin::Full,
        ),
        (
            [31, 31, 21, 0, 5, 15, 15, 15, 15, 15],
            "fractal",
            Spin::Full,
        ),
        (
            [63, 63, 63, 33, 10, 15, 63, 63, 63, 63],
            "triple_double",
            Spin::Full,
        ),
    ] {
        let mut reversed = cols;
        reversed.reverse();
        for b in [Board(cols), Board(reversed)] {
            let mut matched = false;
            for m in moves::generate(&b, Piece::T) {
                if m.spin != expected {
                    continue;
                }
                assert_eq!(moves::replay(&b, Piece::T, &m.path), Some(m.clone()));
                let mut after = b;
                let lines = after.lock(&m);
                let mut e = edge(&b, &after);
                e.piece = Piece::T;
                e.cells = &m.cells;
                e.lines = lines.into();
                e.spin = m.spin;
                if step(Plan::default(), &p, &e, Event::default()).report()["pattern"] == label {
                    assert_eq!(lines, if label == "triple_double" { 3 } else { 2 });
                    p.tactics.tspin = Mode::Off;
                    assert_eq!(
                        step(Plan::default(), &p, &e, Event::default()).report()["pattern"],
                        "none"
                    );
                    p.tactics.tspin = Mode::Auto;
                    e.spin = Spin::None;
                    assert_eq!(
                        step(Plan::default(), &p, &e, Event::default()).report()["pattern"],
                        "none"
                    );
                    matched = true;
                }
            }
            assert!(matched, "missing {label} on {b:?}");
        }
    }
}

#[test]
fn a_shaft_is_valuable_only_with_supply_and_uncovered_rows() {
    let p = enabled(Rules::Jstris);
    for (x, name) in [(0, "9-0"), (3, "6-3"), (7, "7-2"), (9, "9-0")] {
        let mut b = Board([15; 10]);
        b.0[x] = 0;
        let mut e = edge(&b, &b);
        let plan = |e: &Edge<'_>| step(Plan::default(), &p, e, Event::default());
        let missing = plan(&e);
        assert_eq!(missing.report()["formation"], name);
        assert_eq!(missing.report()["field"]["depth"], 4);
        assert_eq!(missing.report()["i_wait"], json!(null));
        e.held = Some(Piece::I);
        let ready = plan(&e);
        assert!(ready.terrain > missing.terrain);
        assert_eq!(ready.report()["i_wait"], 0);
        let mut blocked = b;
        blocked.0[x] = 16;
        e.after = &blocked;
        let bad = plan(&e);
        assert!(bad.terrain < ready.terrain);
        assert_eq!(bad.report()["field"]["blocked"], 4);
    }
}

#[test]
fn confirmed_objectives_convert_expire_and_yield_to_pressure() {
    let mut p = enabled(Rules::Jstris);
    let b = Board([1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    let mut e = edge(&b, &b);
    let opening = Event {
        opening: true,
        ..Default::default()
    };
    let first = step(Plan::default(), &p, &e, opening);
    let next = step(first, &p, &e, opening);
    assert_eq!((next.kind, next.age), (Kind::Opening, 2));
    p.strategy.campaign.max_age = 2;
    let fresh = step(next, &p, &e, opening);
    assert_eq!(fresh.report()["change"], "expired");
    assert_eq!(fresh.age, 1);
    e.pending = 14;
    let urgent = step(first, &p, &e, opening);
    assert_eq!(urgent.kind, Kind::Survival);
    assert_eq!(urgent.report()["change"], "interrupted");
    e.lines = 4;
    let counter = step(
        urgent,
        &p,
        &e,
        Event {
            raw: 4,
            cancelled: 4,
            ..Default::default()
        },
    );
    assert_eq!(counter.kind, Kind::Counter);
    assert_eq!(counter.report()["change"], "converted");
    assert_eq!(counter.report()["sent"], 0);
    e.pending = 0;
    e.pc = true;
    let pc = step(first, &p, &e, Event::default());
    assert_eq!(pc.report()["change"], "completed");
    e.pc = false;
    assert_eq!(step(pc, &p, &e, opening).age, 1);
    p.strategy.campaign = Options::default();
    assert_eq!(step(first, &p, &e, opening), Plan::default());
}

#[test]
fn separate_surge_credit_chain_and_net_burst() {
    let b = Board::default();
    let mut e = edge(&b, &b);
    e.lines = 1;
    let release = Event {
        raw: 6,
        cancelled: 2,
        sent: 4,
        released: 6,
        b2b_before: Some(6),
        ..Default::default()
    };
    for rules in [Rules::Jstris, Rules::TetrioS1, Rules::TetrioS2] {
        let p = enabled(rules);
        let s = step(Plan::default(), &p, &e, release);
        assert_eq!(
            s.report()["released"],
            if rules == Rules::TetrioS2 { 6 } else { 0 }
        );
        assert_eq!(s.report()["spike"], 4);
        let follow = step(
            s,
            &p,
            &e,
            Event {
                raw: 2,
                sent: 2,
                ..Default::default()
            },
        );
        assert_eq!(follow.kind, Kind::Burst);
        assert_eq!(follow.report()["spike"], 6);
        let blocked = step(
            follow,
            &p,
            &e,
            Event {
                raw: 4,
                cancelled: 4,
                ..Default::default()
            },
        );
        assert_eq!(blocked.report()["spike"], 0);
    }
}

#[test]
fn an_exclusive_pc_preserves_referee_damage_but_cannot_stack_tactical_rewards() {
    let b = Board::default();
    let mut e = edge(&b, &b);
    e.pc = true;
    e.piece = Piece::T;
    e.spin = Spin::Full;
    e.lines = 2;
    e.before_streak = 4;
    e.streak = 5;
    for r in [Rules::Jstris, Rules::TetrioS1, Rules::TetrioS2] {
        let p = enabled(r);
        let mut event = Event {
            raw: 10,
            sent: 10,
            pc_exclusive: true,
            b2b_before: Some(2),
            b2b_after: Some(3),
            ..Event::default()
        };
        let isolated = step(Plan::default(), &p, &e, event);
        event.pc_exclusive = false;
        let stacked = step(Plan::default(), &p, &e, event);
        assert_eq!(isolated.gain, 8 * p.strategy.campaign.power);
        assert!(stacked.gain > isolated.gain);
        for key in ["raw", "sent", "spike", "pattern", "pc", "b2b", "streak"] {
            assert_eq!(isolated.report()[key], stacked.report()[key]);
        }
    }
}

#[test]
fn a_real_streak_can_convert_to_a_burst_without_losing_the_combo() {
    let b = Board::default();
    let mut e = edge(&b, &b);
    let p = enabled(Rules::TetrioS2);
    e.lines = 2;
    e.before_streak = 3;
    e.streak = 4;
    let first = step(
        Plan::default(),
        &p,
        &e,
        Event {
            raw: 3,
            sent: 3,
            ..Event::default()
        },
    );
    assert_eq!(first.kind, Kind::Ren);
    e.before_streak = 4;
    e.streak = 5;
    let second = step(
        first,
        &p,
        &e,
        Event {
            raw: 3,
            sent: 3,
            ..Event::default()
        },
    );
    assert_eq!(second.kind, Kind::Burst);
    assert_eq!(second.report()["change"], "converted");
    assert_eq!(second.report()["streak"], 5);
    assert_eq!(second.report()["burst"], true);
}

#[test]
fn voluntary_breaks_are_distinct_from_a_dead_end_and_survival_overrides_both() {
    let b = Board::default();
    let mut e = edge(&b, &b);
    let mut p = enabled(Rules::Jstris);
    e.lines = 1;
    e.streak = 1;
    let first = step(Plan::default(), &p, &e, Event::default());
    e.before_streak = 1;
    e.streak = 2;
    let second = step(first, &p, &e, Event::default());
    e.lines = 0;
    e.before_streak = 2;
    e.streak = 0;
    let mut forced = step(second, &p, &e, Event::default());
    let mut voluntary = forced;
    let opts = p.strategy.campaign;
    assert_eq!(forced.check_ren(&opts, false), -2 * opts.ren_weak);
    assert_eq!(
        voluntary.check_ren(&opts, true),
        -2 * opts.ren_weak - opts.ren_cut
    );
    assert_eq!(voluntary.check_ren(&opts, true), 0);
    assert_eq!(forced.gain - voluntary.gain, opts.ren_cut);
    e.pending = 15;
    assert_eq!(
        step(second, &p, &e, Event::default()).check_ren(&opts, true),
        0
    );
    p.tactics.combo = Mode::Off;
    e.pending = 0;
    assert_eq!(
        step(second, &p, &e, Event::default()).check_ren(&opts, true),
        0
    );
}

#[test]
fn projected_fractal_consumes_visible_ts_and_never_claims_an_actual_clear() {
    let mut p = enabled(Rules::Jstris);
    let b = Board([31, 31, 21, 0, 5, 15, 15, 15, 15, 15]);
    let mut e = edge(&b, &b);
    let forecast =
        |p: &Policy, e: &Edge<'_>| step(Plan::default(), p, e, Event::default()).report();
    assert_eq!(forecast(&p, &e)["projected_spins"], 0);
    e.remaining = &[Piece::T];
    let one = forecast(&p, &e);
    assert_eq!(one["potential"], 2);
    assert_eq!(one["projected_spins"], 1);
    e.remaining = &[Piece::J, Piece::I, Piece::L, Piece::T];
    let delayed = forecast(&p, &e);
    assert!(one["spin_value"].as_i64().unwrap() > delayed["spin_value"].as_i64().unwrap());
    e.held = Some(Piece::T);
    let two = forecast(&p, &e);
    assert_eq!(two["potential"], 4);
    assert_eq!(two["projected_spins"], 2);
    assert_eq!(two["sent"], 0);
    assert_eq!(two["pattern"], "none");
    p.strategy.campaign.spin_depth = 1;
    assert_eq!(forecast(&p, &e)["projected_spins"], 1);
    p.strategy.campaign.spin_depth = 0;
    assert_eq!(forecast(&p, &e)["potential"], 0);
}

#[test]
fn stack_target_scores_the_wing_before_a_full_shaft_and_yields_to_pressure() {
    use aotaka::engine::campaign::Stacking;
    for (x, policy, label) in [
        (0, Stacking::Edge, "9-0"),
        (7, Stacking::SevenTwo, "7-2"),
        (3, Stacking::SixThree, "6-3"),
    ] {
        for col in [x, 9 - x] {
            let mut p = enabled(Rules::Jstris);
            let mut b = Board([3; 10]);
            b.0[col] = 0;
            b.0[if col < 5 { 9 } else { 0 }] = 0;
            // A shallow secondary notch leaves no full row. Make the
            // selected column the only viable target of this orientation.
            if x == 0 {
                b.0[if col == 0 { 9 } else { 0 }] = 1;
            }
            let mut e = edge(&b, &b);
            e.remaining = &[Piece::I, Piece::J, Piece::O];
            p.strategy.campaign.stacking = Stacking::Off;
            let ordinary = step(Plan::default(), &p, &e, Event::default());
            p.strategy.campaign.stacking = policy;
            let chosen = step(Plan::default(), &p, &e, Event::default());
            assert_eq!(chosen.report()["target"], col);
            assert_eq!(chosen.report()["target_formation"], label);
            assert!(chosen.terrain > ordinary.terrain);
            e.pending = 14;
            let danger = step(Plan::default(), &p, &e, Event::default());
            assert!(danger.report()["target"].is_null());
            assert_eq!(danger.kind, Kind::Survival);
        }
    }
}
