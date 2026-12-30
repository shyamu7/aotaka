//! The shared explorer supplies public draws separately. Cache one lock,
//! never a queue suffix, a relative search depth or a future garbage hole.
use super::*;
use crate::Cadence;
#[cfg(not(target_arch = "wasm32"))]
use aotaka_engine::exploration::Background;
use aotaka_engine::exploration::{Advice, Domain, Edge, Request, Stop, Thinker};
use std::sync::Arc;

#[derive(Clone)]
struct Position {
    board: Board,
    held: Option<Piece>,
    chain: Chain,
    garbage: u64,
    rise: u8,
    cadence: Cadence,
    // FIFO (lines, milliseconds until due). Zero means due at this lock.
    packets: Arc<[(u8, u32)]>,
}

#[derive(Clone)]
struct Game {
    condition: Condition,
    weights: Weights,
    rotations: moves::Rotations,
    tspin: bool,
    combo: bool,
    dig: bool,
    context: Vec<u8>,
}

impl Domain for Game {
    type State = Position;

    fn key(&self, s: &Position) -> Vec<u8> {
        let mut k = self.context.clone();
        k.extend([
            self.rotations as u8,
            self.tspin as u8,
            self.combo as u8,
            self.dig as u8,
        ]);
        for column in s.board.0 {
            k.extend(column.to_le_bytes());
        }
        k.extend([s.held.map_or(255, |p| p as u8), s.chain.b2b as u8, s.rise]);
        k.extend(s.chain.streak.to_le_bytes());
        k.extend(s.garbage.to_le_bytes());
        k.extend(s.cadence.nanos().to_le_bytes());
        k.extend(s.cadence.locks().to_le_bytes());
        for &(n, ms) in s.packets.iter() {
            k.push(n);
            k.extend(ms.to_le_bytes());
        }
        k
    }

    fn heap_bytes(&self, s: &Position) -> usize {
        // Charge each reference in full, even if several placements share it.
        std::mem::size_of_val(&*s.packets) + 2 * std::mem::size_of::<usize>()
    }

    fn expand(&self, s: &Position, draws: &[Piece], stop: &Stop) -> Vec<Edge<Position>> {
        let mut edges = Vec::new();
        let Some(board) = raised_surface(&s.board, u32::from(s.rise)) else {
            return edges;
        };
        if draws.is_empty() || !moves::can_spawn(&board, draws[0]) {
            return edges;
        }
        let before = State {
            board: s.board,
            held: s.held,
            chain: s.chain,
            cursor: 0,
            pending: s.packets.iter().map(|&(n, _)| u32::from(n)).sum(),
        };
        let delayed = s
            .packets
            .iter()
            .filter(|(_, ms)| *ms > 0)
            .map(|&(n, _)| u32::from(n))
            .sum();
        let mut cadence = s.cadence;
        let elapsed = cadence.advance();
        // All locks with the same net cancellation share a packet suffix.
        let mut suffixes = std::collections::HashMap::new();
        for (hold, state, piece, _) in choices(before, draws) {
            if stop.cancelled() {
                return vec![];
            }
            for mv in self.rotations.generate(&board, piece) {
                if stop.cancelled() {
                    return vec![];
                }
                let cells = mv.cells.map(|(x, y)| (x, y - s.rise));
                let result = simulation::lock(state, &cells, mv.spin, delayed, s.rise);
                let after = result.after;
                let rise = u32::from(s.rise) + result.rise;
                if blocked_at_height(&after, rise, draws.get(after.cursor).copied()) {
                    continue;
                }
                let packets = suffixes.entry(after.pending).or_insert_with(|| {
                    let mut removed = before.pending - after.pending;
                    Arc::<[_]>::from(
                        s.packets
                            .iter()
                            .filter_map(|&(n, ms)| {
                                let skipped = removed.min(u32::from(n));
                                removed -= skipped;
                                (skipped < u32::from(n))
                                    .then_some((n - skipped as u8, ms.saturating_sub(elapsed)))
                            })
                            .collect::<Vec<_>>(),
                    )
                });
                let mut gain = i32::from(result.attack.total()) * 140
                    + result.cancelled as i32 * 40
                    - result.rise as i32 * 50;
                if result.attack.chain > 0 {
                    gain += self.weights.b2b
                }
                if result.rows.count_ones() == 4 && !result.attack.pc {
                    gain += self.weights.quad - 4 * 140
                }
                if self.dig {
                    gain += (s.garbage & result.rows).count_ones() as i32 * self.weights.dig_credit
                }
                let terrain = terrain_for(
                    &after,
                    Slots::new(Some(self.rotations), false, &after, draws),
                    &self.weights,
                    rise as i32,
                    self.tspin,
                    self.combo,
                );
                let (extra, leaf) = if self.condition.active {
                    self.condition.backup(self.condition.edge(Placement {
                        board: &after.board,
                        held: after.held,
                        remaining: &draws[after.cursor..],
                        piece,
                        spin: mv.spin,
                        pc: result.attack.pc,
                        b2b_before: before.chain.b2b,
                        b2b_after: after.chain.b2b,
                        lines: result.rows.count_ones() as u8,
                        raw: u64::from(result.attack.total()),
                        sent: u64::from(result.attack.total()) - u64::from(result.cancelled),
                        effort: effort(&cells, hold),
                        terrain: i64::from(terrain),
                    }))
                } else {
                    (0, 0)
                };
                edges.push(Edge {
                    state: Position {
                        board: after.board,
                        held: after.held,
                        chain: after.chain,
                        cadence,
                        packets: packets.clone(),
                        rise: rise as u8,
                        garbage: remaining_garbage(s.garbage, result.rows),
                    },
                    consumed: after.cursor,
                    command: Input {
                        hold,
                        path: mv.path,
                    }
                    .command(),
                    gain: i64::from(gain) + extra,
                    terrain: i64::from(terrain) + leaf,
                });
            }
        }
        edges
    }
}

fn request(
    policy: &Policy,
    weights: &Weights,
    me: &View,
    garbage: u64,
    meter: bool,
) -> Request<Game> {
    let packets: Vec<_> = me
        .packets
        .iter()
        .map(|&n| (n, 0))
        .chain(me.delayed.iter().copied())
        .collect();
    let pressure = !packets.is_empty() || me.board.0[3..7].iter().any(|c| *c >= 1 << 14);
    let mut context = weights.exploration_key();
    context.push(meter as u8);
    Request {
        game: Game {
            condition: Condition::default(),
            weights: *weights,
            rotations: me.rotations,
            tspin: policy.tactics.tspin.enabled(),
            combo: policy.tactics.combo.enabled(),
            dig: policy.tactics.dig.enabled(),
            context,
        },
        root: Position {
            board: me.board,
            held: me.held,
            chain: me.chain,
            cadence: me.cadence,
            garbage,
            rise: 0,
            packets: packets.into(),
        },
        visible: me.queue.to_vec(),
        bag: me.bag,
        settings: policy.exploration,
        pressure,
        max_expansions: policy.search.max_expansions,
        budget_us: policy.search.budget_us,
        workers: 1,
    }
}

fn conditioned_request(
    policy: &Policy,
    weights: &Weights,
    obs: &Observation,
    garbage: u64,
    meter: bool,
) -> Request<Game> {
    let mut req = request(policy, weights, &obs.me, garbage, meter);
    req.game.condition = condition(policy, obs);
    if req.game.condition.active {
        req.game.condition.append_key(&mut req.game.context);
    }
    req
}

#[derive(Default)]
pub(crate) struct Explorer {
    session: Thinker<Game>,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<Background<Game>>,
    #[cfg(not(target_arch = "wasm32"))]
    submitted: Option<(Observation, u64, bool)>,
}

impl Explorer {
    pub(crate) fn pause(&mut self) {
        self.session.pause()
    }
    pub(crate) fn reserved(&self) -> usize {
        self.session.reserved()
    }
    pub(crate) fn ponder(&mut self, command: &str, workers: usize, report: &mut serde_json::Value) {
        self.session.start(command, workers, report)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn submit(
        &mut self,
        policy: &Policy,
        weights: &Weights,
        obs: Observation,
        garbage: u64,
        meter: bool,
    ) {
        if policy.exploration.ponder
            && self
                .submitted
                .as_ref()
                .is_some_and(|(previous, rows, known)| {
                    *previous == obs && *rows == garbage && *known == meter
                })
        {
            return;
        }
        self.worker
            .get_or_insert_with(Background::default)
            .submit(conditioned_request(policy, weights, &obs, garbage, meter));
        self.submitted = Some((obs, garbage, meter));
    }

    #[cfg(all(test, not(target_arch = "wasm32"), not(feature = "attack")))]
    pub(crate) fn ready(&self) -> bool {
        self.worker.as_ref().and_then(Background::latest).is_some()
    }

    pub(super) fn advise(
        &mut self,
        policy: &Policy,
        weights: &Weights,
        obs: &Observation,
        garbage: u64,
        meter: bool,
        workers: usize,
    ) -> Advice {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(worker) = &mut self.worker {
            let matches = self
                .submitted
                .take()
                .is_some_and(|(old, g, m)| g == garbage && m == meter && old == *obs);
            if matches && let Some(mut advice) = worker.latest() {
                advice.report["background"] = json!("ready");
                return advice;
            }
            worker.cancel();
            return Advice {
                command: None,
                expansions: 0,
                report: json!({"background": if matches {"pending"} else {"stale"}}),
            };
        }
        let mut req = conditioned_request(policy, weights, obs, garbage, meter);
        if policy.exploration.persistent {
            req.workers = workers;
        }
        self.session.search(req)
    }

    pub(crate) fn confirm(&mut self, command: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(worker) = &mut self.worker {
            self.submitted = None;
            return worker.confirm(command);
        }
        self.session.confirm(command)
    }

    pub(crate) fn reset(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(worker) = &mut self.worker {
            worker.cancel();
            self.submitted = None;
        }
        self.session.reset()
    }
}

#[cfg(all(test, not(feature = "attack")))]
#[test]
fn empty_hold_cancels_fifo_and_keeps_clock_precision() {
    use Piece::*;
    let policy = Policy::new(aotaka_engine::policy::Rules::Jstris);
    let mut view = View {
        board: Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]),
        held: None,
        chain: Default::default(),
        queue: [O, I, L, S, Z, T],
        rotations: Default::default(),
        bag: Default::default(),
        packets: vec![2],
        delayed: vec![(9, 250), (3, 750)],
        cadence: Cadence::from(500),
    };
    let req = request(&policy, &Weights::default(), &view, 15, true);
    let edges = req
        .game
        .expand(&req.root, &view.queue[..2], &Stop::default());
    let pc = edges
        .iter()
        .find(|edge| edge.state.board == Board::default())
        .unwrap();
    assert_eq!(pc.consumed, 2);
    assert_eq!(pc.state.held, Some(O));
    assert_eq!(pc.state.garbage, 0);
    assert_eq!(pc.state.rise, 0);
    assert_eq!(&*pc.state.packets, &[(1, 0), (3, 250)]);
    assert!(
        edges
            .iter()
            .any(|edge| edge.consumed == 1 && edge.state.rise == 2)
    );
    view.cadence = Cadence::at(500_000_001, 1).unwrap();
    let other = request(&policy, &Weights::default(), &view, 15, true);
    assert_ne!(req.game.key(&req.root), other.game.key(&other.root));
}
