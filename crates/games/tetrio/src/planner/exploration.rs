//! A seat-local graph of actual timed placements. The main planner still
//! owns the playable shortlist, tactical proof and final choice.
use super::{Position, Search, Selection, evaluate};
use crate::{Piece, battle::Input, record::command};
use aotaka_engine::{
    exploration::{Advice, Domain, Edge, Request, Stop, Thinker},
    features::peak,
    policy::Policy,
};
use serde_json::json;

#[derive(Clone)]
struct Game(Search, super::Condition);

impl Domain for Game {
    type State = Position;

    fn key(&self, pos: &Position) -> Vec<u8> {
        // Keep structural identity, including packet order and frame, not a
        // board hash. The engine adds draws. Budget and width affect which
        // edges we visit, never a completed expansion.
        let cfg = self.0;
        let h = cfg.handling;
        let a = pos.duel.assumptions;
        let p = &pos.duel.players[0];
        let packets: Vec<_> = p
            .queue
            .iter()
            .map(|q| (q.frame, q.index, q.lines))
            .collect();
        let mut key = serde_json::to_vec(&(
            (
                pos.field.board.0,
                pos.field.garbage,
                pos.frame,
                pos.hold.map(|p| p as u8),
                pos.last_clear,
                pos.revealed.map(|r| (r.frame, r.index, r.column)),
            ),
            (
                pos.duel.season as u8,
                pos.duel.last_frame,
                a.boost_on_equal,
                a.boost_once_per_lock,
                a.activate_after_boundary,
            ),
            (p.locks, p.sent, p.b2b, p.combo, p.dpc_start, packets),
            (
                h.das,
                h.arr,
                h.dcd,
                h.sdf,
                h.lock_delay,
                h.reset_limit,
                h.allow_180,
                h.fixed_gravity,
                h.inclusive_delay,
                h.legacy_fall,
            ),
            (
                cfg.frame_budget,
                cfg.pace.pps.map(f64::to_bits),
                cfg.pace.phase,
                cfg.pace.average,
                cfg.reset_wait,
                cfg.policy as u8,
                cfg.scenario,
                cfg.projection as u8,
                cfg.revealed_first,
            ),
        ))
        .expect("finite integer placement key");
        if self.1.active {
            self.1.append_key(&mut key)
        }
        key
    }

    fn heap_bytes(&self, s: &Position) -> usize {
        s.duel
            .players
            .iter()
            .map(|p| p.queue.capacity() * std::mem::size_of::<crate::Packet>())
            .sum()
    }

    fn expand(&self, pos: &Position, draws: &[Piece], stop: &Stop) -> Vec<Edge<Position>> {
        let mut edges = Vec::new();
        let cfg = self.0;
        // Stop covers both the budget and the generation of the active job.
        pos.successors_until(draws, cfg, Some(&|| stop.cancelled()), |mut after, t| {
            // The real spawn view also discards the opponent's meter. A
            // hypothetical outgoing packet must never become a future input.
            after.duel.players[1] = Default::default();
            let terrain = evaluate(&after, &t.outcome, cfg.policy);
            let (extra, leaf) = if self.1.active {
                self.1.backup(super::conditional_edge(
                    self.1,
                    pos,
                    &after,
                    &t,
                    &draws[t.consumed..],
                    terrain,
                ))
            } else {
                (0, 0)
            };
            edges.push(Edge {
                command: command(t.hold, &t.landing.path),
                consumed: t.consumed,
                gain: t.gain(pos.frame) + extra,
                terrain: terrain + leaf,
                state: after,
            });
        });
        edges
    }
}

#[derive(Default)]
pub(crate) struct Explorer {
    pub(crate) condition: super::Condition,
    session: Thinker<Game>,
    pending: Option<(u64, String)>,
}

impl Explorer {
    pub(crate) fn pause(&mut self) {
        self.session.pause()
    }
    pub(crate) fn reserved(&self) -> usize {
        self.session.reserved()
    }

    /// Called on the next spawn from this seat's own judge event. A replay
    /// prefix has no pending search and cannot warm a live graph.
    pub fn confirm(&mut self, locks: u64, last: Option<(bool, &str)>) {
        if let Some((expected, proposed)) = self.pending.take() {
            if locks == expected
                && last.is_some_and(|(hold, path)| {
                    crate::record::matches_command(&proposed, hold, path)
                })
            {
                self.session.confirm(&proposed);
            } else {
                self.session.reset();
            }
        }
    }

    pub fn propose(
        &mut self,
        p: &Policy,
        view: &Position,
        visible: &[Piece],
        mut cfg: Search,
        mode: Selection,
    ) -> Advice {
        if self.pending.take().is_some() {
            // A new request without the intervening lock confirmation.
            self.session.reset();
        }
        let budget_us = match cfg.deadline.take() {
            None => 0,
            Some(end) => {
                let left = end
                    .saturating_duration_since(std::time::Instant::now())
                    .as_micros() as u64;
                if left == 0 {
                    self.session.reset();
                    return Advice {
                        command: None,
                        expansions: 0,
                        report: json!({"stop":"deadline","expansions":0}),
                    };
                }
                left
            }
        };
        if mode == Selection::Steady {
            cfg.reset_wait = true;
        }
        let visible = &visible[..visible.len().min(6)];
        let mut root = view.clone();
        root.duel.players[1] = Default::default();
        let pressure =
            i64::from(peak(&root.field.board)) + root.duel.pending()[0].min(40) as i64 >= 13;
        self.session.search(Request {
            game: Game(cfg, self.condition),
            root,
            visible: visible.to_vec(),
            bag: view.bag_after_preview(visible),
            settings: p.exploration,
            pressure,
            max_expansions: p.search.max_expansions,
            budget_us,
            workers: cfg.workers,
        })
    }

    pub fn ponder(&mut self, workers: usize, report: &mut serde_json::Value) {
        if let Some((_, command)) = &self.pending {
            self.session.start(command, workers, report)
        }
    }
    pub fn publish(&mut self, ply: u64, input: Option<&Input>) {
        self.pending = input.map(|m| (ply, command(m.hold, &m.path)));
        if input.is_none() {
            self.session.reset();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Duel, Packet,
        Piece::*,
        Season,
        battle::{Observation, Opponent},
        configured::{self, SeatState},
        planner::{Pace, Projection, RevealedHole},
        record,
    };
    use aotaka_engine::{
        exploration::Algorithm,
        policy::{Rules, Visibility},
    };
    use std::time::Instant;

    #[test]
    fn placement_identity_includes_timing_settlement_and_visible_holes() {
        let mut cfg = Search::default();
        let mut pos = Position::default();
        let key = Game(cfg, Default::default()).key(&pos);
        cfg.width *= 2;
        cfg.workers = 1;
        cfg.deadline = Some(Instant::now());
        pos.duel.players[1].sent = 3;
        assert_eq!(key, Game(cfg, Default::default()).key(&pos));
        macro_rules! distinct {
            ($($change:expr),*) => {
                $({
                    let before = Game(cfg,Default::default()).key(&pos);
                    $change;
                    assert_ne!(before, Game(cfg,Default::default()).key(&pos), "{}", stringify!($change));
                })*
            };
        }
        distinct!(
            pos.duel.season = Season::S1,
            pos.duel.assumptions.boost_on_equal = true,
            pos.frame = 18,
            pos.last_clear = true,
            pos.hold = Some(O),
            pos.field.garbage = 3,
            pos.duel.players[0].locks = 1,
            pos.duel.players[0].sent = 2,
            pos.duel.players[0].combo = Some(0),
            pos.duel.players[0].b2b = Some(0),
            pos.duel.players[0].queue.push_back(Packet {
                frame: 3,
                index: 0,
                lines: 4
            }),
            pos.duel.players[0].queue[0].index = 1,
            pos.revealed = Some(RevealedHole {
                frame: 3,
                index: 1,
                column: 5
            }),
            cfg.handling.allow_180 = !cfg.handling.allow_180,
            cfg.pace = Pace::new(2.5).unwrap(),
            cfg.reset_wait = true,
            cfg.policy = super::super::Policy::Immediate,
            cfg.projection = Projection::Median,
            cfg.scenario = 1
        );
    }

    fn policy(rules: Rules) -> Policy {
        let mut p = configured::defaults("native", rules).unwrap();
        p.training_trace = true;
        p.search.width = 24;
        p.search.depth = 1;
        p.search.max_expansions = 40;
        p.exploration.algorithm = Algorithm::Graph;
        p.exploration.width = 5;
        p.exploration.horizon = 3;
        p.exploration.share = 50;
        p
    }

    #[test]
    fn both_seasons_can_promote_a_legal_line_and_reuse_only_their_own_locks() {
        for rules in [Rules::TetrioS1, Rules::TetrioS2] {
            let first = policy(rules);
            let mut reserve = first.clone();
            reserve.search.max_expansions = 1;
            let log = configured::play(42, 125, &[first, reserve], [Pace::new(3.0).unwrap(); 2], 1)
                .unwrap();
            record::verify(&log).unwrap();
            let mut promoted = false;
            let mut reused = false;
            for d in log["decisions"].as_array().unwrap() {
                let policy = &d["policy"];
                let advice = &policy["exploration"];
                let spent = advice["expansions"].as_u64().unwrap();
                assert_eq!(d["interval"]["unit"], "search_parents");
                assert_eq!(d["work"]["expansions"], spent + 1);
                assert_eq!(d["work"]["exploration_expansions"], spent);
                if d["work"]["max_expansions"] == 1 {
                    assert_eq!(spent, 0);
                    assert_eq!(advice["applied"], false);
                } else {
                    assert!((1..=20).contains(&spent));
                    if advice["rerooted"] == true {
                        assert!(d["turn"]["ply"].as_u64().unwrap() > 1);
                        assert!(advice["hits"].as_u64().unwrap() > 0);
                        reused = true;
                    }
                }
                let input = &d["turn"]["command"];
                let training = &policy["training"];
                let index = training["selected"].as_u64().unwrap() as usize;
                assert_eq!(training["candidates"][index]["input"], *input);
                assert_eq!(policy["plan"]["steps"][0]["input"], *input);
                if advice["applied"] == true {
                    assert_eq!(advice["command"], *input);
                    assert_eq!(policy["reason"], "exploration");
                    promoted = true;
                }
            }
            assert!(promoted, "{rules:?} never changed a beam decision");
            assert!(reused, "{rules:?} never reused a confirmed root");
        }
    }

    #[test]
    fn both_seasons_share_the_timed_hold_and_settlement_model() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut cfg = Search {
                pace: Pace::new(2.5).unwrap(),
                ..Default::default()
            };
            configured::bind(&policy(rules), &mut cfg).unwrap();
            let game = Game(cfg, Default::default());
            let mut root = Position {
                duel: Duel::for_season(season),
                ..Default::default()
            };
            root.duel.players[0].queue.push_back(Packet {
                frame: 0,
                index: 0,
                lines: 2,
            });
            let mut seen = [false; 2];
            for edge in game.expand(&root, &[O, I], &Stop::default()) {
                let hold = edge.command.starts_with('S');
                seen[usize::from(hold)] = true;
                let mut replay = root.clone();
                let t = replay
                    .play_path(&[O, I], hold, &edge.command[1..], cfg)
                    .unwrap();
                assert_eq!(t.outcome.season, season);
                assert_eq!(edge.consumed, 1 + usize::from(hold));
                assert_eq!(edge.gain, t.gain(root.frame));
                assert_eq!(edge.terrain, evaluate(&replay, &t.outcome, cfg.policy));
                assert_eq!(game.key(&edge.state), game.key(&replay));
            }
            assert_eq!(seen, [true, true]);
        }
    }

    #[test]
    fn future_votes_and_puct_are_playable_across_worker_counts() {
        for rules in [Rules::TetrioS1, Rules::TetrioS2] {
            let mut multi = policy(rules);
            multi.exploration.algorithm = Algorithm::Multi;
            multi.exploration.horizon = 8;
            multi.exploration.width = 2;
            multi.exploration.branches = 2;
            let mut puct = multi.clone();
            puct.exploration.algorithm = Algorithm::Puct;
            let seats = [multi, puct];
            let play = |workers| {
                configured::play(17, 25, &seats, [Pace::new(3.0).unwrap(); 2], workers).unwrap()
            };
            let a = play(1);
            let b = play(2);
            record::verify(&a).unwrap();
            record::verify(&b).unwrap();
            assert_eq!(a["actions"], b["actions"]);
            let first = &a["decisions"][0]["policy"]["exploration"];
            assert_eq!(first["branches"], 2);
            let second = &a["decisions"][1]["policy"]["exploration"];
            assert!(second["simulations"].as_u64().unwrap() > 0);
        }
    }

    #[test]
    fn hidden_meter_and_opponent_never_change_the_proposal_or_pressure() {
        let mut p = policy(Rules::TetrioS2);
        p.visibility = Visibility::Own;
        p.exploration.algorithm = Algorithm::Auto;
        p.exploration.adaptive = true;
        let mut cfg = Search {
            workers: 1,
            ..Default::default()
        };
        let mode = configured::bind(&p, &mut cfg).unwrap();
        let run = |position: &Position, opponent: Opponent| {
            let obs = Observation {
                side: 0,
                position,
                visible: &[O, I, J, L, T, S],
                opponent,
            };
            configured::decide_with_state(&p, obs, cfg, mode, None, &mut SeatState::default())
                .0
                .policy_report()
        };
        let mut pos = Position::default();
        let before = run(&pos, Opponent::default());
        pos.duel.players[0].queue.push_back(Packet {
            frame: 0,
            index: 0,
            lines: 22,
        });
        pos.revealed = Some(RevealedHole {
            frame: 0,
            index: 0,
            column: 5,
        });
        let after = run(
            &pos,
            Opponent {
                pending: 14,
                locks: 23,
                ..Default::default()
            },
        );
        assert_eq!(after["exploration"]["pressure"], false);
        assert_eq!(before, after);
    }

    #[test]
    fn a_mismatch_or_restart_cannot_reuse_even_an_identical_successor() {
        let p = policy(Rules::TetrioS2);
        let mut cfg = Search {
            workers: 1,
            ..Default::default()
        };
        let mode = configured::bind(&p, &mut cfg).unwrap();
        let q = [O, I, J, L, T, S, Z, T];
        let run = |locks, wrong_hold: bool, skip_confirmation: bool| {
            let mut explorer = Explorer::default();
            let mut pos = Position::default();
            let first = explorer.propose(&p, &pos, &q[..6], cfg, mode);
            let planned = first.command.unwrap();
            let t = pos
                .play_path(&q[..6], planned.starts_with('S'), &planned[1..], cfg)
                .unwrap();
            explorer.publish(1, Some(&Input::from(&t)));
            if !skip_confirmation {
                explorer.confirm(locks, Some((t.hold ^ wrong_hold, &t.landing.path)));
            }
            explorer
                .propose(&p, &pos, &q[t.consumed..], cfg, mode)
                .report
        };
        assert_eq!(run(1, false, false)["compatible"], true);
        assert_eq!(run(1, true, false)["compatible"], false);
        assert_eq!(run(0, false, false)["compatible"], false);
        assert_eq!(run(1, false, true)["compatible"], false);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn ponder_advances_both_seasons_with_a_timed_public_path() {
        for (rules, season) in [(Rules::TetrioS1, Season::S1), (Rules::TetrioS2, Season::S2)] {
            let mut p = policy(rules);
            p.exploration.algorithm = Algorithm::Dag;
            p.exploration.ponder = true;
            p.exploration.persistent = true;
            p.exploration.expansions = 8;
            p.exploration.ponder_expansions = 16;
            p.search.max_expansions = 0;
            let mut cfg = Search {
                workers: 3,
                ..Default::default()
            };
            let mode = configured::bind(&p, &mut cfg).unwrap();
            let q = [O, I, J, L, T, S, Z, T];
            let mut explorer = Explorer::default();
            let mut pos = Position {
                duel: Duel::for_season(season),
                ..Default::default()
            };
            let mut first = explorer.propose(&p, &pos, &q[..6], cfg, mode);
            let planned = first.command.unwrap();
            let t = pos
                .play_path(&q[..6], planned.starts_with('S'), &planned[1..], cfg)
                .unwrap();
            explorer.publish(1, Some(&Input::from(&t)));
            explorer.ponder(cfg.workers, &mut first.report);
            assert_eq!(first.report["ponder"]["status"], "started");
            let start = Instant::now();
            while explorer.reserved() != 0 {
                assert!(start.elapsed().as_secs() < 5);
                std::thread::yield_now();
            }
            explorer.confirm(1, Some((t.hold, &t.landing.path)));
            let next = explorer.propose(&p, &pos, &q[t.consumed..], cfg, mode);
            assert_eq!(
                next.report["ponder"]["previous"]["reused"], true,
                "{next:?}"
            );
            assert!(next.report["dag"]["carried"].as_u64().unwrap() > 0);
        }
    }

    #[test]
    fn cancelling_an_expansion_stops_before_another_landing_or_hold() {
        use std::cell::Cell;
        let pos = Position::default();
        let queue = [O, I, J, L, T, S];
        let cancelled = Cell::new(false);
        let mut emitted = 0;
        pos.successors_until(
            &queue,
            Search::default(),
            Some(&|| cancelled.get()),
            |_, _| {
                emitted += 1;
                cancelled.set(true);
            },
        );
        assert_eq!(emitted, 1);

        // Cancel inside movement generation, before the first landing is scored.
        let polls = Cell::new(0);
        let stop = || {
            polls.set(polls.get() + 1);
            polls.get() >= 2
        };
        pos.successors_until(&queue, Search::default(), Some(&stop), |_, _| emitted += 1);
        assert!(polls.get() >= 2);
        assert_eq!(emitted, 1);
    }

    #[test]
    fn expired_request_spends_no_exploration_work() {
        let p = policy(Rules::TetrioS1);
        let cfg = Search {
            deadline: Some(Instant::now()),
            ..Default::default()
        };
        let pos = Position {
            duel: Duel::for_season(Season::S1),
            ..Default::default()
        };
        let obs = Observation {
            side: 0,
            position: &pos,
            visible: &[O, I, J, L, T, S],
            opponent: Opponent::default(),
        };
        let (d, _, work) = configured::decide_with_state(
            &p,
            obs,
            cfg,
            Selection::Base,
            None,
            &mut SeatState::default(),
        );
        assert_eq!(work["expansions"], 0);
        assert!(d.input.is_some() && d.fallback && d.expired);
        assert_eq!(d.policy_report()["exploration"]["applied"], false);
    }
}

#[cfg(test)]
#[test]
fn conditional_graph_isolates_scores_without_changing_legal_edges() {
    use crate::{Duel, Piece::*, Season, battle::Opponent, configured};
    use aotaka_engine::policy::{Rules, Visibility};
    for (season, rules) in [(Season::S1, Rules::TetrioS1), (Season::S2, Rules::TetrioS2)] {
        let mut p = configured::defaults("native", rules).unwrap();
        p.visibility = Visibility::Both;
        p.opponent.enabled = true;
        p.decision.conditioning = 10;
        let mut cfg = Search::default();
        configured::bind(&p, &mut cfg).unwrap();
        let mut pos = Position {
            duel: Duel::for_season(season),
            ..Default::default()
        };
        pos.field.board = crate::Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        let plain = Game(cfg, Default::default());
        let live = Game(cfg, super::condition(&p, Some(Opponent::default())));
        assert_ne!(plain.key(&pos), live.key(&pos));
        let a = plain.expand(&pos, &[I, O], &Stop::default());
        let b = live.expand(&pos, &[I, O], &Stop::default());
        assert_eq!(a.len(), b.len());
        let mut changed = (false, false);
        for (a, b) in a.iter().zip(&b) {
            assert_eq!(a.command, b.command);
            assert_eq!(plain.key(&a.state), plain.key(&b.state));
            changed.0 |= a.gain != b.gain;
            changed.1 |= a.terrain != b.terrain;
        }
        assert_eq!(changed, (true, true));
    }
}
