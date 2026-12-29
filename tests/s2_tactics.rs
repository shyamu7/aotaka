use Piece::*;
use tetrisbot::{
    Board, Piece, Spin,
    games::tetrio::{
        Lock,
        battle::{Stop, play},
        planner::{Policy, Position, Search},
    },
};

fn pieces(s: &str) -> Vec<Piece> {
    s.chars()
        .map(|c| [I, O, T, S, Z, J, L]["iotszjl".find(c).unwrap()])
        .collect()
}
fn config() -> Search {
    Search {
        policy: Policy::Tactical,
        workers: 1,
        ..Search::default()
    }
}

#[test]
fn observed_bags_build_full_spins_and_replay_every_lock() {
    for (s, expected) in [
        ("ozjtslitjozlsijsotliz", &[(7, 1), (14, 2)][..]),
        ("islojtzzjsotiljtsoilz", &[(7, 2)]),
        ("jtlzisoitjlszositojzlljzosit", &[(16, 3), (17, 2)]),
    ] {
        let q = pieces(s);
        let mut p = Position::default();
        let mut n = 0;
        let mut spins = vec![];
        for i in 1..=expected.last().unwrap().0 {
            let visible = &q[n..q.len().min(n + 6)];
            let plan = p.plan(visible, config()).unwrap();
            let turn = &plan.turns[0];
            let actual = p
                .play_path(visible, turn.hold, &turn.landing.path, config())
                .unwrap();
            assert_eq!(&actual, turn);
            if turn.landing.lock.lines > 0 && turn.landing.lock.spin() == Spin::Full {
                spins.push((i, turn.landing.lock.lines));
            }
            n += turn.consumed;
        }
        assert_eq!(spins, expected, "{s}");
    }
}
#[test]
fn tactical_is_preview_bounded_and_worker_stable() {
    let q = pieces("ozjtslit");
    let a = Position::default().plan(&q, config()).unwrap();
    let b = Position::default()
        .plan(
            &pieces("ozjtsloo"),
            Search {
                workers: 4,
                ..config()
            },
        )
        .unwrap();
    assert_eq!(a.turns, b.turns);
    assert_eq!(a.score, b.score);
}
#[test]
fn pc_is_reachable_and_credited_once() {
    let mut p = Position {
        hold: Some(T),
        ..Position::default()
    };
    p.field.board = Board([3, 3, 3, 3, 3, 3, 0, 0, 0, 0]);
    let plan = p.plan(&[O, O], config()).unwrap();
    assert!(plan.turns[1].landing.lock.perfect_clear);
    assert_eq!(plan.turns[1].outcome.raw, [1, 5]);
    assert_eq!(plan.after.field.board, Board::default());
    assert!(
        !p.plan(&[O], config()).unwrap().turns[0]
            .landing
            .lock
            .perfect_clear
    );
}
#[test]
fn single_before_quad_converts_ren_into_real_attack() {
    let mut p = Position {
        hold: Some(I),
        ..Position::default()
    };
    p.field.board = Board([31, 31, 31, 15, 0, 15, 31, 31, 31, 31]);
    let plan = p.plan(&[L, O], config()).unwrap();
    let turns = plan.turns;
    assert_eq!((turns[0].piece, turns[0].landing.lock.lines), (L, 1));
    assert_eq!((turns[1].piece, turns[1].landing.lock.lines), (I, 4));
    assert_eq!(turns[1].outcome.combo, Some(1));
    assert_eq!(turns[1].outcome.sent, [5]);
}
#[test]
fn pressured_well_cancels_before_garbage_can_rise() {
    let mut p = Position {
        hold: Some(I),
        frame: 22,
        ..Position::default()
    };
    p.field.board = Board([31, 31, 31, 15, 0, 15, 31, 31, 31, 31]);
    p.duel
        .step(
            1,
            [
                None,
                Some(Lock {
                    lines: 4,
                    ..Lock::default()
                }),
            ],
        )
        .unwrap();
    let t = p.plan(&[L], config()).unwrap().turns.remove(0);
    assert_eq!(t.piece, I);
    assert_eq!(t.outcome.cancelled, 4);
    assert!(t.outcome.risen.is_empty());
}
#[test]
fn same_frame_attacks_cross_before_enqueue() {
    let cfg = Search {
        width: 4,
        depth: 3,
        ..config()
    };
    let game = play(42, 240, [cfg; 2]).unwrap();
    assert_eq!(game.stopped, [Some(Stop::Limit); 2]);
    assert!(game.events.iter().any(|e| e.turn.outcome.crossed > 0));
    for pair in game.events.chunks(2) {
        assert_eq!(pair[0].turn, pair[1].turn);
        assert!(pair[0].turn.outcome.sent.is_empty());
        assert_eq!(pair[0].field, pair[1].field);
    }
}
#[test]
fn independent_clocks_preserve_accounting_and_garbage_rows() {
    let cfg = Search {
        width: 6,
        depth: 3,
        ..config()
    };
    let game = play(
        8,
        450,
        [
            cfg,
            Search {
                policy: Policy::Surge,
                ..cfg
            },
        ],
    )
    .unwrap();
    assert!(game.events.windows(2).any(|p| p[0].side == p[1].side));
    let mut risen = 0;
    let mut pending = [0u64; 2];
    let mut last = 0;
    for e in game.events {
        let t = e.turn;
        assert!(t.frame >= last && t.frame <= game.frame);
        last = t.frame;
        let o = t.outcome;
        let sent = o.sent.iter().sum::<u64>();
        let n = o.risen.iter().map(|p| p.lines).sum::<u64>();
        risen += n;
        assert_eq!(
            o.raw.iter().sum::<u64>() + o.extra_cancelled,
            o.cancelled + o.crossed + sent
        );
        pending[e.side] -= o.cancelled + n;
        pending[1 - e.side] += sent;
        assert_eq!(
            e.field.garbage,
            (t.landing.after.garbage << n) | ((1 << n) - 1)
        );
        for y in 0..n {
            assert_eq!(
                e.field
                    .board
                    .0
                    .iter()
                    .filter(|&&col| col & (1 << y) == 0)
                    .count(),
                1
            );
        }
    }
    assert!(risen > 0);
}

#[test]
fn triple_priority_changes_the_opening_on_the_same_bag() {
    let queue = pieces("tjiszolltozijstjzsoilzslitoj");
    let first_clear = |policy, workers| {
        let cfg = Search {
            policy,
            workers,
            ..config()
        };
        let mut p = Position::default();
        let mut cursor = 0;
        for i in 1..=14 {
            let visible = &queue[cursor..cursor + 6];
            let plan = p.plan(visible, cfg).unwrap();
            let t = &plan.turns[0];
            let actual = p.play_path(visible, t.hold, &t.landing.path, cfg).unwrap();
            assert_eq!(actual, *t);
            cursor += actual.consumed;
            if actual.landing.lock.lines > 0 {
                return (i, actual.landing.lock.spin(), actual.landing.lock.lines);
            }
        }
        panic!("missing opening clear");
    };
    let target = (14, Spin::Full, 3);
    assert_eq!(first_clear(Policy::Triple, 1), target);
    assert_eq!(first_clear(Policy::Triple, 4), target);
    assert_ne!(first_clear(Policy::Tactical, 1), target);
}
