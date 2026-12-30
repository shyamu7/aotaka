//! Deterministic beam search over the observable queue only.
use crate::{Board, Piece, Spin, Weights, moves, rules::Chain};
use aotaka_engine::{
    SearchBudget,
    beam::{self, Step},
    features::heights,
    preview,
};
use evaluation::*;
use simulation::{blocked_after_rise, blocked_at_height, choices, raised_surface};
use std::{cmp::Reverse, collections::HashSet};

mod book;
mod cache;
pub(crate) mod configured;
mod evaluation;
mod graph;
mod nnue;
mod simulation;
pub(crate) mod tree;

pub(crate) mod live;
mod rescue;
mod setups;
mod spin;
mod value;

fn thread_count() -> usize {
    #[cfg(not(target_arch = "wasm32"))]
    if rayon::current_thread_index().is_some() {
        return rayon::current_num_threads();
    }
    1
}

#[derive(Default)]
struct Extra<'a> {
    draws: &'a [Piece],
    planner: Option<&'a mut live::Planner>,
}
mod pc;
#[cfg(test)]
mod survival;
mod tactics;
mod tempo;
pub(crate) mod threat;

const ATTACK: bool = cfg!(feature = "attack");

#[derive(Clone, Copy)]
pub struct Config {
    pub width: usize,
    pub depth: usize,
    pub weights: Weights,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            weights: Weights::default(),
            width: 24,
            depth: if ATTACK { 5 } else { 6 },
        }
    }
}

pub(crate) struct Decision {
    pub action: String,
    pub nodes: usize,
    pub depth: usize,
}

#[derive(Clone, Copy, Hash, PartialEq, Eq)]
struct State {
    board: Board,
    held: Option<Piece>,
    cursor: usize,
    chain: Chain,
    pending: u32,
}

#[derive(Clone, Copy)]
struct Node {
    route: tactics::Route,
    state: State,
    first: usize,
    reward: i32,
    score: i32,
    inputs: usize,
}

fn advance(s: State, piece: Piece, cells: &[(u8, u8); 4], spin: Spin, w: &Weights) -> (State, i32) {
    let (state, gain, _) = transition(s, piece, cells, spin, w);
    (state, gain)
}
fn transition(
    s: State,
    piece: Piece,
    cells: &[(u8, u8); 4],
    spin: Spin,
    w: &Weights,
) -> (State, i32, i32) {
    let (after, gain, sent, _) = transition_at(s, piece, cells, spin, w, 0, 0);
    (after, gain, sent)
}

fn transition_at(
    s: State,
    piece: Piece,
    cells: &[(u8, u8); 4],
    spin: Spin,
    w: &Weights,
    deferred: u32,
    risen: u8,
) -> (State, i32, i32, u64) {
    let result = simulation::lock(s, cells, spin, deferred, risen);
    let gain = evaluation::reward(&s, &result, piece, spin, w, deferred, risen);
    let sent = i32::from(result.attack.total()) - result.cancelled as i32;
    (result.after, gain, sent, result.rows)
}

const TOP_OUT: i32 = -1_000_000;

impl Node {
    fn rank(&self) -> (Reverse<i32>, usize, usize) {
        (Reverse(self.score), self.inputs, self.first)
    }
    // The position cache omits unknown garbage holes. After an insertion,
    // an identical surface still has a different spawn height and PC status.
    fn beam_key(self, spin_focus: bool) -> (State, u8) {
        (self.state, if spin_focus { self.route.risen } else { 0 })
    }
}

// Partition small indices, not the full board records. Keep looking past
// duplicate states until the beam is full or there are no more candidates.
fn prune(candidates: &[Node], beam: &mut Vec<Node>, width: usize, spin_focus: bool) {
    beam::select_distinct(candidates, beam, width, Node::rank, |c| {
        (c.score != TOP_OUT).then(|| c.beam_key(spin_focus))
    });
}

// A reveal permits a new placement or a hold, never a change to the prefix.
fn replies(
    node: &Node,
    draw: Piece,
    next_t: bool,
    focus: Option<moves::Rotations>,
    w: &Weights,
    nodes: &mut usize,
    mut emit: impl FnMut(Node),
) {
    let s = node.state;
    if !moves::can_spawn(&s.board, draw) {
        return;
    }
    for swap in [false, true] {
        let mut after = s;
        let piece = if swap {
            let Some(p) = after.held.replace(draw) else {
                continue;
            };
            if p == draw {
                continue;
            }
            p
        } else {
            draw
        };
        after.cursor += 1;
        let held_t = after.held == Some(Piece::T);
        let slots = if let Some(rotations) = focus {
            Slots::Known(u8::from(held_t) + u8::from(next_t), rotations)
        } else {
            Slots::Legacy(held_t || next_t)
        };
        slots
            .rotations()
            .for_each_lock(&s.board, piece, |cells, spin| {
                *nodes += 1;
                let (state, gain) = advance(after, piece, &cells, spin, w);
                let reward = node.reward + gain * (100 - s.cursor as i32 * w.discount) / 100;
                let score = reward + terrain(&state, slots, w);
                emit(Node {
                    state,
                    reward,
                    score,
                    ..*node
                });
            });
    }
}

fn best_reply(
    node: &Node,
    draw: Piece,
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let mut best = TOP_OUT;
    replies(node, draw, false, focus, w, nodes, |n| {
        best = best.max(n.score)
    });
    best
}

fn expected_score(
    node: &Node,
    draws: &[Piece],
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let sum: i32 = draws
        .iter()
        .map(|&draw| best_reply(node, draw, w, nodes, focus))
        .sum();
    sum / draws.len() as i32
}

// The last two draws are correlated. After the first reveal the remaining
// piece is certain. Compare the two orders with equal probability.
fn forecast(
    node: &Node,
    draws: &[Piece],
    w: &Weights,
    nodes: &mut usize,
    focus: Option<moves::Rotations>,
) -> i32 {
    let &[a, b] = draws else {
        return expected_score(node, draws, w, nodes, focus);
    };
    let mut sum = 0;
    for (draw, last) in [(a, b), (b, a)] {
        let mut best = None::<Node>;
        let mut second = None::<Node>;
        replies(node, draw, last == Piece::T, focus, w, nodes, |n| {
            if !moves::can_spawn(&n.state.board, last) {
                return;
            }
            if best.is_none_or(|x| n.score > x.score) {
                second = best.replace(n);
            } else if second.is_none_or(|x| n.score > x.score) {
                second = Some(n);
            }
        });
        let score = best
            .into_iter()
            .chain(second)
            .map(|n| best_reply(&n, last, w, nodes, focus))
            .max()
            .unwrap_or(TOP_OUT);
        sum += score;
    }
    sum / 2
}

pub(crate) fn with_bag(
    bag: crate::supply::Bag,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
) -> Option<Decision> {
    search_bag(bag, board, queue, held, chain, pending, config, None)
}

#[allow(clippy::too_many_arguments)]
fn search_bag(
    bag: crate::supply::Bag,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    mut config: Config,
    planner: Option<&mut live::Planner>,
) -> Option<Decision> {
    let extended = planner.is_some();
    // Plain TBP and legacy duels use a transient graph in a worker pool.
    // Match their original forecast policy and preserve the caller's weights.
    let mut temporary;
    let planner = if !extended && thread_count() > 1 {
        temporary = live::Planner::new(live::Style::Fixed, config.weights);
        Some(&mut temporary)
    } else {
        planner
    };
    let mut known = [Piece::I; 7];
    let mut draws = [Piece::I; 7];
    let mut count = 0;
    let mut visible = queue;
    if !ATTACK && config.depth == 6 && queue.len() == 6 {
        if let Some(last) = bag.forced() {
            known[..6].copy_from_slice(queue);
            known[6] = last;
            visible = &known;
            config.depth += 1;
        } else if held.is_some() && (!extended || pending == 0) && safety_margin(board, pending) > 0
        {
            // Every path consumes exactly six visible pieces. An empty reserve
            // makes the first hidden piece path-dependent, so skip speculation.
            for p in bag.draws() {
                draws[count] = p;
                count += 1;
            }
            // No declared bag on some guest hosts. A uniform prior does
            // not expose a hidden piece or establish a bag boundary.
            if count == 0 && planner.as_ref().is_some_and(|p| p.partition.is_some()) {
                use Piece::*;
                draws = [I, O, T, J, L, S, Z];
                count = draws.len();
            }
            if !extended && count > 3 {
                count = 0;
            }
        }
    }
    search(
        board,
        visible,
        held,
        chain,
        pending,
        config,
        Extra {
            draws: &draws[..count],
            planner,
        },
    )
}

#[cfg(test)]
pub(crate) fn suggest(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
) -> Option<Decision> {
    search(board, queue, held, chain, pending, config, Extra::default())
}

fn search(
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    chain: Chain,
    pending: u32,
    config: Config,
    mut extra: Extra,
) -> Option<Decision> {
    if !moves::can_spawn(board, *queue.first()?) {
        return None;
    }
    // Keep lock counts equal when an empty hold consumes one extra preview.
    let horizon = preview::horizon(queue, held, config.depth);
    let initial = State {
        board: *board,
        held,
        chain,
        pending,
        cursor: 0,
    };
    let mut nodes = 0;
    if !ATTACK {
        let specialized = extra
            .planner
            .as_ref()
            .is_some_and(|p| matches!(p.style, live::Style::Tempo | live::Style::Pc));
        if specialized {
            if let Some(limits) = extra.planner.as_mut()?.pc_limits.take()
                && let Some(_left) = pc::first_target(board, horizon)
            {
                let mut solve =
                    || pc::bounded(board, queue, held, horizon, &mut nodes, Some(limits));
                // One-lock finishes cost less than scheduling two tasks.
                #[cfg(not(target_arch = "wasm32"))]
                if _left > 1 && thread_count() > 1 {
                    let (backup, pc) = rayon::join(
                        || beam_search(initial, queue, config, horizon, 0, &mut extra),
                        solve,
                    );
                    extra.planner.as_mut()?.pc_selected = pc.is_some();
                    let total = nodes + backup.as_ref().map_or(0, |d| d.nodes);
                    return pc.or(backup).map(|d| Decision { nodes: total, ..d });
                }
                if let Some(pc) = solve() {
                    extra.planner.as_mut()?.pc_selected = true;
                    return Some(pc);
                }
            }
        } else if extra.planner.as_ref().is_none_or(|p| !p.style.spin())
            && chain.streak < 4
            && pending == 0
            && let Some(pc) = pc::find(board, queue, held, horizon, &mut nodes)
        {
            return Some(pc);
        }
    }
    beam_search(initial, queue, config, horizon, nodes, &mut extra)
}

// Eight unique final boards may all descend from the same first move.
// Keep the best surviving leaf per missing non-single root and charge
// only for forecasting those alternatives, without a second beam search.
fn missing_roots(next: &[Node], beam: &[Node], actions: usize) -> Vec<Node> {
    let mut best = vec![None::<Node>; actions];
    for &n in next {
        if n.score != TOP_OUT
            && !n.route.dry_root
            && best[n.first].is_none_or(|old| n.rank() < old.rank())
        {
            best[n.first] = Some(n);
        }
    }
    for n in beam {
        best[n.first] = None;
    }
    let mut roots: Vec<_> = best.into_iter().flatten().collect();
    roots.sort_unstable_by_key(Node::rank);
    roots.truncate(3);
    roots
}

fn beam_search(
    initial: State,
    queue: &[Piece],
    config: Config,
    horizon: usize,
    mut nodes: usize,
    extra: &mut Extra,
) -> Option<Decision> {
    let draws = extra.draws;
    let pending = initial.pending;
    let tempo = extra
        .planner
        .as_ref()
        .is_some_and(|p| p.style == live::Style::Tempo);
    let coach = extra
        .planner
        .as_ref()
        .is_some_and(|p| p.style == live::Style::Coach);
    let explain = extra.planner.as_ref().is_some_and(|p| p.trace.is_some());
    let protect = !ATTACK
        && extra
            .planner
            .as_ref()
            .is_some_and(|p| p.style == live::Style::Chain);
    let bank = extra.planner.as_ref().is_some_and(|p| p.bank);
    let style = extra.planner.as_ref().map(|p| p.style);
    let focus = style
        .filter(|s| !ATTACK && s.spin())
        .map(live::Style::rotations);
    let spin_focus = focus.is_some();
    let avoid_dry_root = extra.planner.as_ref().is_some_and(|p| p.avoid_dry_root);
    let packet = extra.planner.as_ref().map(|p| p.packet).unwrap_or_default();
    let discount = config.weights.discount + if spin_focus { 3 } else { 0 };
    let app = extra.planner.as_ref().is_some_and(|p| {
        p.style.efficiency()
            && tactics::app_window(&initial.board, pending, initial.chain.streak, p.last_threat)
    });
    let dynamic = coach || extra.planner.as_ref().is_some_and(|p| p.style.dynamic());
    let threat = extra.planner.as_ref().map_or([0; 3], |p| p.last_threat);
    let response = extra
        .planner
        .as_ref()
        .map(|p| p.response)
        .unwrap_or_default();
    let schedule = extra
        .planner
        .as_ref()
        .map(|p| p.schedule)
        .unwrap_or_default();
    let mut witness = Vec::new();
    if dynamic
        && !ATTACK
        && let Some(planner) = extra.planner.as_mut()
    {
        if let Some(limits) = planner.pc_limits.take() {
            pc::with_route(
                &initial.board,
                queue,
                initial.held,
                horizon,
                &mut nodes,
                Some(limits),
                &mut witness,
            );
            if spin_focus {
                planner.pc_witness.clone_from(&witness);
            }
        } else if spin_focus {
            // The next pass widens this same root. Keep its proven prefix
            // without running the bounded solver again.
            witness.clone_from(&planner.pc_witness);
        }
    }
    let proposal = extra
        .planner
        .as_ref()
        .map(|p| p.proposal.clone())
        .unwrap_or_default();
    let root = Node {
        route: if dynamic {
            tactics::Route::start(&initial.board, style == Some(live::Style::Spin180Dig))
        } else {
            Default::default()
        },
        state: initial,
        first: 0,
        reward: 0,
        inputs: 0,
        score: 0,
    };
    let mut actions = Vec::new();
    let partition = extra.planner.as_ref().and_then(|p| p.partition);
    let mut root_index = 0;
    let mut decision = None;
    let mut next = Vec::with_capacity(config.width * 60);
    let budget = SearchBudget::fixed(config.width, horizon);
    let expand = |layer: beam::Layer, parents: &[Node], beam: &mut Vec<Node>| {
        let ply = layer.ply;
        let window = schedule.window(ply);
        next.clear();
        let mut best = None;
        let mut best_route = tactics::Route::default();
        let deferred = extra.planner.as_mut().map_or(0, |p| {
            p.graph.deferred = p.deferred[ply];
            p.graph.deferred
        });
        let pressure = extra.planner.as_ref().map_or(0, |p| p.pressure);
        let neural = if layer.remaining == 0 {
            extra.planner.as_ref().map_or(0, |p| p.neural())
        } else {
            0
        };
        #[cfg(not(target_arch = "wasm32"))]
        if ply > 0
            && let Some(p) = extra.planner.as_mut()
            && p.threads > 1
            && (p.expired()
                || !p
                    .graph
                    .prepare(parents, queue, &config.weights, neural, p.deadline, focus))
        {
            return Step::Stop;
        }
        for parent in parents {
            if ply > 0 && extra.planner.as_ref().is_some_and(|p| p.expired()) {
                return Step::Stop;
            }
            let s = parent.state;
            for (hold, after, piece, has_t) in choices(s, queue) {
                // The previous lock checked the current spawn. Swapping can
                // put a wider piece into a blocked column after that rise.
                if spin_focus
                    && hold
                    && parent.route.risen > 0
                    && blocked_at_height(&s, u32::from(parent.route.risen), Some(piece))
                {
                    continue;
                }
                let slots = Slots::new(focus, has_t, &after, queue);
                let mut visit = |state: State,
                                 gain: i32,
                                 terrain: i32,
                                 sent: i32,
                                 rows: u64,
                                 spin: Spin,
                                 first,
                                 inputs| {
                    nodes += 1;

                    let (state, gain, sent) = if protect {
                        parent
                            .route
                            .correct_clear(&s, state, gain, sent, rows, spin)
                    } else {
                        (state, gain, sent)
                    };
                    // Prefer a realized attack to a similar one far in the preview.
                    let gain = if tempo {
                        gain + tempo::credit(&s, &state, sent, deferred, pressure)
                    } else {
                        gain
                    };
                    let mut route = parent.route;
                    let (extra_gain, position) = if dynamic {
                        route.step(
                            &s,
                            &state,
                            tactics::Edge {
                                weights: &config.weights,
                                ply,
                                rows,
                                piece,
                                sent,
                                queue,
                                deferred,
                                pressure,
                                threat,
                                window,
                                response,
                                spin,
                                protect,
                                spin_focus,
                                style,
                                packet,
                                target: witness.get(ply),
                                hint: proposal.get(ply),
                            },
                        )
                    } else {
                        (0, 0)
                    };
                    let gain = if app {
                        gain + tactics::efficiency(&s, &state, piece, rows, sent)
                    } else {
                        gain
                    };
                    let gain = if bank
                        && !(protect && route.protected())
                        && !(spin_focus && route.has_pc())
                    {
                        gain - tactics::cancel_cost(&s, &state, rows)
                            * if spin_focus { 3 } else { 2 }
                            / 2
                    } else {
                        gain
                    };
                    // Restricted passes prefer a surviving alternative
                    // over a dry single, retaining it if every other move dies.
                    let gain = if avoid_dry_root
                        && ply == 0
                        && rows.count_ones() == 1
                        && spin == Spin::None
                        && sent == 0
                        && state.pending == s.pending
                    {
                        gain - 100_000
                    } else {
                        gain
                    };
                    let reward =
                        parent.reward + (gain + extra_gain) * (100 - ply as i32 * discount) / 100;
                    let next_piece = queue.get(state.cursor).copied();
                    let dead = if spin_focus {
                        blocked_at_height(&state, u32::from(route.risen), next_piece)
                    } else {
                        blocked_after_rise(&state, s.pending.saturating_sub(deferred), next_piece)
                    };
                    let reward = reward
                        + pressure
                            * sent.min(6)
                            * (if s.chain.streak > 0 { 2 } else { 1 })
                            * (6 - ply.min(6) as i32)
                            / 6;
                    let score = if dead {
                        TOP_OUT
                    } else {
                        reward
                            + terrain
                            + position
                            + if ply == 0 && neural == 2 {
                                nnue::Acc::new(state).eval()
                            } else if ply == 0 && neural == 1 {
                                value::value(&state)
                            } else {
                                0
                            }
                    };
                    let child = Node {
                        route,
                        state,
                        first,
                        reward,
                        score,
                        inputs,
                    };
                    let rank = child.rank();
                    if best.is_none_or(|b| rank < b) {
                        best = Some(rank);
                        best_route = route;
                    }
                    if coach || explain || layer.remaining > 0 || !draws.is_empty() {
                        next.push(child);
                    }
                };
                if ply == 0 {
                    for mv in slots.rotations().generate(&s.board, piece) {
                        let index = root_index;
                        root_index += 1;
                        if partition.is_some_and(|(lane, count)| index % count != lane) {
                            continue;
                        }
                        actions.push(format!("{}{}", if hold { 'S' } else { 'P' }, mv.path));
                        let (state, gain, sent, rows) = transition_at(
                            after,
                            piece,
                            &mv.cells,
                            mv.spin,
                            &config.weights,
                            deferred,
                            0,
                        );
                        visit(
                            state,
                            gain,
                            edge_terrain(&s, &state, slots, 0, rows, &config.weights),
                            sent,
                            rows,
                            mv.spin,
                            actions.len() - 1,
                            mv.path.len() + usize::from(hold),
                        );
                    }
                } else {
                    if let Some(planner) = extra.planner.as_mut() {
                        planner.graph.expand(
                            after,
                            piece,
                            graph::Surface::new(slots, parent.route.risen),
                            &config.weights,
                            neural,
                            |state, gain, terrain, sent, rows, spin| {
                                visit(
                                    state,
                                    gain,
                                    terrain,
                                    sent,
                                    rows,
                                    spin,
                                    parent.first,
                                    parent.inputs,
                                )
                            },
                        );
                        continue;
                    }
                    cache::expand(
                        after,
                        piece,
                        has_t,
                        &config.weights,
                        |state, gain, terrain| {
                            visit(
                                state,
                                gain,
                                terrain,
                                0,
                                0,
                                Spin::None,
                                parent.first,
                                parent.inputs,
                            )
                        },
                    );
                }
            }
        }
        if ply == 0
            && pending > 0
            && let Some(p) = extra.planner.as_mut()
            && p.style == live::Style::Rescue
        {
            p.roots.clear();
            p.roots.extend(
                next.iter()
                    .filter(|n| n.score != TOP_OUT)
                    .map(|n| (*n, actions[n.first].clone())),
            );
        }
        let Some((Reverse(score), _, first)) = best else {
            return Step::Stop;
        };
        // A forced loss on a deeper ply must not override a surviving prefix.
        if score == TOP_OUT && decision.is_some() {
            return Step::Stop;
        }
        let mut comparison = (score * 2, 0);
        let mut check = None;
        let first = if layer.remaining == 0 && !draws.is_empty() && score != TOP_OUT {
            let finalists = if partition.is_some() { 32 } else { 8 };
            prune(&next, beam, layer.width.min(finalists), spin_focus);
            // A missing reply invalidates the whole forecast, not just one move.
            let evaluate_reply = |node: &Node| {
                if extra.planner.as_ref().is_some_and(|p| p.expired()) {
                    return None;
                }
                let mut count = 0;
                let expected = forecast(node, draws, &config.weights, &mut count, focus);
                Some((
                    (
                        Reverse(node.score + expected),
                        node.rank(),
                        node.first,
                        node.route,
                    ),
                    count,
                ))
            };
            let sequential = || beam.iter().map(evaluate_reply).collect::<Option<Vec<_>>>();
            #[cfg(not(target_arch = "wasm32"))]
            let ranked = if beam.len() >= 3 && extra.planner.as_ref().is_some_and(|p| p.threads > 1)
            {
                use rayon::prelude::*;
                beam.par_iter()
                    .map(evaluate_reply)
                    .collect::<Option<Vec<_>>>()
            } else {
                sequential()
            };
            #[cfg(target_arch = "wasm32")]
            let ranked = sequential();
            let mut selected = ranked
                .as_ref()
                .and_then(|rows| {
                    rows.iter()
                        .copied()
                        .map(|(k, n)| {
                            nodes += n;
                            k
                        })
                        .min_by_key(|k| (k.0, k.1, k.2))
                })
                .map_or(first, |(Reverse(value), _, index, route)| {
                    comparison = (value, if draws.len() == 2 { 2 } else { 1 });
                    best_route = route;
                    index
                });
            if matches!(style, Some(live::Style::SpinCheck | live::Style::SpinTie))
                && !avoid_dry_root
                && partition.is_none()
                && pending == 0
                && initial.board.0.iter().all(|c| *c < 1 << 12)
                && comparison.1 > 0
                && best_route.recheck()
                && !extra.planner.as_ref().unwrap().expired()
            {
                let roots = missing_roots(&next, beam, actions.len());
                let mut evaluated = Vec::new();
                for n in &roots {
                    let Some((key, count)) = evaluate_reply(n) else {
                        break;
                    };
                    nodes += count;
                    evaluated.push(key);
                }
                let complete = evaluated.len() == roots.len();
                let tie = style == Some(live::Style::SpinTie);
                let p = extra.planner.as_mut().unwrap();
                p.rescored += usize::from(!evaluated.is_empty());
                if tie {
                    // Include existing finalists. Changing the tie preference
                    // must not reward an alternative merely for missing the cut.
                    evaluated.extend(ranked.iter().flatten().map(|(key, _)| *key));
                    evaluated.retain(|key| key.3.keeps_pressure(best_route));
                }
                if complete
                    && !p.expired()
                    && let Some((Reverse(value), _, index, route)) =
                        evaluated.into_iter().min_by_key(|k| (k.0, k.1, k.2))
                {
                    let replace = value >= comparison.0 + if tie { -100 } else { 250 };
                    if explain {
                        check = Some(serde_json::json!({"original":actions[selected],
                            "comparison":comparison,"alternate":actions[index],
                            "alternative_score":[value,comparison.1],"chosen":replace,
                            "additional_roots":roots.len()}));
                    }
                    if replace {
                        p.switched += 1;
                        comparison.0 = value;
                        best_route = route;
                        selected = index;
                    }
                }
            }
            selected
        } else {
            first
        };
        if dynamic && let Some(p) = extra.planner.as_mut() {
            p.route = best_route;
            if partition.is_some()
                || matches!(p.style, live::Style::SpinCheck | live::Style::SpinTie)
            {
                p.comparison = Some(comparison);
            }
            if coach || explain {
                p.roots.clear();
                let mut top = vec![None::<Node>; actions.len()];
                for n in &next {
                    if n.score != TOP_OUT && top[n.first].is_none_or(|old| n.rank() < old.rank()) {
                        top[n.first] = Some(*n);
                    }
                }
                p.roots.extend(
                    top.into_iter()
                        .flatten()
                        .map(|n| (n, actions[n.first].clone())),
                );
                p.roots.sort_by_key(|(n, _)| n.rank());
                if let Some(trace) = p.trace.as_mut() {
                    let leaders = p
                        .roots
                        .iter()
                        .take(4)
                        .map(|(n, a)| {
                            serde_json::json!({
                                "move": a, "score":n.score, "reward":n.reward,
                                "position":n.score - n.reward, "route":n.route.report()
                            })
                        })
                        .collect::<Vec<_>>();
                    // Diagnostics only. Report the best surviving immediate,
                    // delayed and double-T branches on the very same beam.
                    let mut plans = serde_json::Map::new();
                    // The first T on the route must do the double. A later
                    // T cannot justify spending this one on another single.
                    let first_t_double = next
                        .iter()
                        .filter(|n| {
                            n.score != TOP_OUT && n.route.risen == 0 && n.route.first_t_double()
                        })
                        .min_by_key(|n| n.rank())
                        .map(|n| {
                            serde_json::json!({"action":actions[n.first],
                            "score":n.score,"reward":n.reward,"route":n.route.report()})
                        });
                    for (key, delayed, two) in [
                        ("now", false, false),
                        ("wait", true, false),
                        ("now_two", false, true),
                        ("wait_two", true, true),
                    ] {
                        if let Some(n) = next
                            .iter()
                            .filter(|n| {
                                let [a, b] = n.route.doubles;
                                n.score != TOP_OUT
                                    && a != 0
                                    && (a > 1) == delayed
                                    && (!two || b != 0)
                                    && n.route.risen == 0
                            })
                            .min_by_key(|n| n.rank())
                        {
                            plans.insert(
                                key.into(),
                                serde_json::json!({"action":actions[n.first],
                                "score":n.score,"reward":n.reward,"route":n.route.report()}),
                            );
                        }
                    }
                    trace.push(serde_json::json!({
                        "ply":ply+1,"paths":next.len(),"topouts":next.iter().filter(|n| n.score == TOP_OUT).count(),
                        "roots":p.roots.len(), "best":actions[first], "leaders":leaders,
                        "comparison":comparison,"chosen_route":best_route.report(),
                        "first_t_double":first_t_double,
                        "doubles":plans
                    }));
                    if let Some(info) = check {
                        trace.last_mut().unwrap()["single_check"] = info;
                    }
                }
            }
        }
        decision = Some(Decision {
            action: actions[first].clone(),
            nodes,
            depth: ply + 1,
        });
        if score == TOP_OUT || layer.remaining == 0 {
            return Step::Stop;
        }
        prune(&next, beam, layer.width, spin_focus);
        if dynamic {
            tactics::reserve(&next, beam, &config.weights, spin_focus);
        }
        Step::Advance
    };
    // Final leaves are scored in place; no path copies are needed for them.
    beam::search(root, budget, expand)?;
    decision
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Piece::*, Spin};

    #[test]
    fn shelf_requires_an_accessible_notch_and_low_stack() {
        let mut b = Board([3, 3, 3, 1, 0, 1, 3, 3, 3, 3]);
        let score = |b: &Board| {
            let h = heights(b);
            shelf(&h, b, *h.iter().max().unwrap())
        };
        assert_eq!(score(&b), 100);
        b.0[0] = 1;
        assert_eq!(score(&b), 76);
        b.0.reverse();
        assert_eq!(score(&b), 76);
        b.0[0] = 2047;
        assert_eq!(score(&b), 0);
        let well = Board([15, 15, 15, 15, 0, 15, 15, 15, 15, 15]);
        assert_eq!(score(&well), 0);
    }

    #[test]
    fn consecutive_quads_get_timing_credit_without_changing_attack() {
        let b = Board([31, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        let run = |streak| {
            advance(
                State {
                    board: b,
                    held: None,
                    cursor: 1,
                    chain: Chain { streak, b2b: false },
                    pending: 5,
                },
                I,
                &[(9, 0), (9, 1), (9, 2), (9, 3)],
                Spin::None,
                &Weights::default(),
            )
        };
        let (single, a) = run(0);
        let (chained, b) = run(1);
        assert_eq!(single.pending, 1);
        assert_eq!(chained.pending, 1);
        assert_eq!(single.board, chained.board);
        assert_eq!(b - a, if ATTACK { 92 } else { 0 });
    }

    #[test]
    fn projected_double_matches_a_real_spin_from_either_side() {
        let mut board = Board([3, 3, 3, 5, 0, 1, 3, 3, 3, 3]);
        for _ in 0..2 {
            let (predicted, lines) = cavity(&board, &heights(&board)).unwrap();
            assert_eq!(lines, 2);
            let legal = moves::generate(&board, T).into_iter().any(|mv| {
                let mut copy = board;
                mv.spin == Spin::Full && copy.judge(&mv) == Ok(2) && copy == predicted
            });
            assert!(legal);
            board.0.reverse();
        }
        board.0[4] = 1 << 4; // Block the entry above the slot.
        assert!(cavity(&board, &heights(&board)).is_none());
    }

    #[test]
    fn a_rise_can_block_the_reserve_but_leave_the_current_spawn_open() {
        let s = State {
            board: Board([1, 1, 3, 65535, 0, 0, 0, 0, 0, 0]),
            held: Some(I),
            chain: Chain::default(),
            pending: 0,
            cursor: 1,
        };
        assert!(moves::can_spawn(&s.board, I));
        let mut real = Board(s.board.0.map(|column| column << 5));
        for col in &mut real.0[..9] {
            *col |= 31;
        }
        for p in [O, I] {
            assert_eq!(
                blocked_at_height(&s, 5, Some(p)),
                !moves::can_spawn(&real, p)
            );
        }
        assert!(!blocked_at_height(&s, 5, Some(O)));
        assert!(blocked_at_height(&s, 5, Some(I)));
    }

    #[test]
    fn prune_skips_duplicate_paths_and_top_outs() {
        let candidate = Node {
            route: Default::default(),
            state: State {
                board: Board::default(),
                held: None,
                cursor: 1,
                chain: Chain::default(),
                pending: 0,
            },
            first: 0,
            reward: 0,
            score: 20,
            inputs: 3,
        };
        let mut candidates = vec![candidate; 10];
        candidates[8].score = 10;
        candidates[8].state.held = Some(I);
        candidates[9].score = TOP_OUT;
        candidates[9].state.held = Some(T);
        candidates[3].first = 1;
        candidates[3].inputs = 1;
        let mut kept = vec![];
        candidates[4].route.risen = 4;
        prune(&candidates, &mut kept, 3, true);
        assert_eq!(kept.len(), 3);
        assert_eq!((kept[0].route.risen, kept[1].route.risen), (0, 4));
        prune(&candidates, &mut kept, 3, false);
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].first, 1);
        assert_eq!(kept[1].state.held, Some(I));
    }

    #[test]
    fn full_preview_depth_respects_hold_consumption() {
        let q = [I, O, T, S, Z, J];
        let run = |held| {
            suggest(
                &Board::default(),
                &q,
                held,
                Chain::default(),
                0,
                Config {
                    width: 6,
                    depth: 6,
                    ..Config::default()
                },
            )
            .unwrap()
            .depth
        };
        assert_eq!(run(None), 5);
        assert_eq!(run(Some(L)), 6);
    }

    #[test]
    fn setup_then_hold_t_double() {
        // Regression from a local duel. With T in reserve, Z makes the ledge.
        let mut b = Board([7, 7, 7, 7, 5, 0, 1, 1, 3, 3]);
        let plan = suggest(
            &b,
            &[Z, I, Z, O, J, T],
            Some(T),
            Chain::default(),
            0,
            Config::default(),
        )
        .unwrap();
        assert_eq!(plan.depth, Config::default().depth);
        assert!(plan.nodes > 100 && plan.action.starts_with('P'));
        let ledge = moves::replay(&b, Z, &plan.action[1..]).unwrap();
        assert_eq!(b.judge(&ledge), Ok(0));
        let reply = suggest(
            &b,
            &[I, Z, O, J, T, L],
            Some(T),
            Chain::default(),
            4,
            Config::default(),
        )
        .unwrap();
        assert!(reply.action.starts_with('S'));
        let mv = moves::replay(&b, T, &reply.action[1..]).unwrap();
        assert_eq!(mv.spin, Spin::Full);
        assert_eq!(b.judge(&mv), Ok(2));
    }

    #[test]
    fn no_hidden_queue_and_empty_hold() {
        let mut b = Board([15; 10]);
        b.0[9] = 0;
        let run = |q: &[Piece]| suggest(&b, q, None, Chain::default(), 0, Config::default());
        assert!(run(&[]).is_none());
        assert_eq!(run(&[O]).unwrap().depth, 1);
        let choice = run(&[O, I]).unwrap();
        assert_eq!(choice.depth, 1);
        assert!(choice.action.starts_with('S'));
        assert_eq!(choice.action, run(&[O, I]).unwrap().action);
        let lock = moves::replay(&b, I, &choice.action[1..]).unwrap();
        assert_eq!(b.judge(&lock), Ok(4));
    }
}

#[cfg(test)]
mod triples {
    use super::*;
    #[test]
    fn kick_triple() {
        let mut b = Board([7, 7, 7, 7, 16, 5, 7, 7, 7, 7]);
        for _ in 0..2 {
            let projected = triple(&b, moves::Rotations::Quarter).unwrap();
            assert!(moves::generate(&b, Piece::T).into_iter().any(|mv| {
                let mut test = b;
                mv.spin == Spin::Full && test.judge(&mv) == Ok(3) && test == projected
            }));
            b.0.reverse();
        }
    }
}

#[cfg(all(test, not(feature = "attack")))]
mod tactic_tests {
    use super::*;
    use crate::{Piece::*, supply::Bag};
    #[test]
    fn known_last_piece_adds_one_ply_only_at_default_depth() {
        let mut b = Board::default();
        b.0[0] = 31;
        let depth = |bag, held, depth| {
            with_bag(
                bag,
                &b,
                &[S, Z, I, O, J, L],
                held,
                Chain::default(),
                0,
                Config {
                    depth,
                    width: 3,
                    ..Config::default()
                },
            )
            .unwrap()
            .depth
        };
        assert_eq!(depth(Bag::default(), Some(O), 6), 6);
        assert_eq!(depth(Bag::remaining(&[T, I]), Some(O), 6), 6);
        assert_eq!(depth(Bag::remaining(&[T]), Some(O), 6), 7);
        assert_eq!(depth(Bag::remaining(&[T]), None, 6), 6);
        assert_eq!(depth(Bag::remaining(&[T]), Some(O), 4), 4);
    }

    #[test]
    fn buried_entry_distinguishes_open_covered_and_split_rows() {
        let mut b = Board([7; 10]);
        b.0[5] = 0;
        assert_eq!(buried_entry(&b), 0);
        b.0[5] = 0b10100;
        assert_eq!(buried_entry(&b), 2);
        b.0[2] = 0;
        assert_eq!(buried_entry(&b), 0);
    }

    #[test]
    fn late_combo_single_beats_setup_credit() {
        let mut board = Board([1; 10]);
        board.0[9] = 0;
        let single = |streak| {
            advance(
                State {
                    board,
                    held: None,
                    cursor: 1,
                    chain: Chain { streak, b2b: false },
                    pending: 0,
                },
                I,
                &[(9, 0), (9, 1), (9, 2), (9, 3)],
                Spin::None,
                &Weights::default(),
            )
            .1
        };
        assert!(single(0) < 0);
        assert!(single(9) > 500);
        assert!(single(12) > single(9));
    }
}

#[cfg(all(test, not(feature = "attack")))]
mod planning {
    use super::*;
    use crate::{Piece::*, supply::Bag};

    #[test]
    fn switch_counts_only_extra_cover() {
        let mut b = Board([15; 10]);
        b.0[0] = 12; // bottom two gaps
        b.0[9] = 3; // upper two gaps
        assert_eq!(entry_cost(&b), 0);
        b.0[0] |= 16;
        let lower = entry_cost(&b);
        assert!(lower > 0);
        b.0[0] = 12;
        b.0[9] |= 16;
        assert!(entry_cost(&b) > lower);
        b.0.reverse();
        assert!(entry_cost(&b) > lower);
    }

    #[test]
    fn reveal_averages_replies_without_committing_to_a_draw() {
        let n = Node {
            route: Default::default(),
            state: State {
                board: Board::default(),
                held: Some(O),
                cursor: 6,
                chain: Chain::default(),
                pending: 0,
            },
            first: 0,
            reward: 10,
            score: 0,
            inputs: 0,
        };
        let mut nodes = 0;
        let mut run =
            |draws: &[Piece]| expected_score(&n, draws, &Weights::default(), &mut nodes, None);
        let a = run(&[I]);
        let b = run(&[T]);
        assert_eq!(run(&[I, T]), (a + b) / 2);
        assert_eq!(run(&[T, I]), (a + b) / 2);
        assert!(nodes > 0);
        let mut deep = 0;
        let ab = forecast(&n, &[I, T], &Weights::default(), &mut deep, None);
        let mut reverse = 0;
        assert_eq!(
            ab,
            forecast(&n, &[T, I], &Weights::default(), &mut reverse, None)
        );
        assert_eq!(deep, reverse);
        let mut shallow = 0;
        expected_score(&n, &[I, T], &Weights::default(), &mut shallow, None);
        assert!(deep > shallow);
    }

    #[test]
    fn rerank_only_when_queue_reaches_bag_boundary() {
        let mut b = Board::default();
        b.0[0] = 31;
        let run = |pieces: &[Piece], held| {
            with_bag(
                Bag::remaining(pieces),
                &b,
                &[I, Z, O, J, S, L],
                held,
                Chain::default(),
                0,
                Config {
                    width: 4,
                    ..Config::default()
                },
            )
            .unwrap()
        };
        let known = run(&[I, T], Some(O));
        assert_eq!(known.depth, 6);
        assert!(known.nodes > run(&[], Some(O)).nodes);
        assert_eq!(known.action, run(&[T, I], Some(O)).action);
        assert!(run(&[I, T, J], Some(O)).nodes > run(&[], Some(O)).nodes);
        assert_eq!(run(&[I, T, J, S], Some(O)).nodes, run(&[], Some(O)).nodes);
        assert_eq!(run(&[I, T], None).nodes, run(&[], None).nodes);
    }
}
