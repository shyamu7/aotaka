//! Selective search on the visible queue. Holes are sampled only for the
//! simulator. Nodes are shared until a rise actually reveals the board.
use super::*;
use crate::rules::Meter;
use live::View;
use std::collections::HashMap;

pub(crate) mod coach;
const START: u32 = 500;
const HORIZON: usize = 5;
const MAX_NODES: usize = 4096;

fn meter(v: &View, sample: usize) -> Meter {
    let mut result = Meter::default();
    for (i, (lines, delay)) in v
        .packets
        .iter()
        .map(|&n| (n, 0))
        .chain(v.delayed.iter().copied())
        .enumerate()
    {
        // Each packet sees every column in ten samples. Multi-packet
        // combinations are stratified, not an exhaustive joint enumeration.
        let hole = (sample * [1, 3, 7, 9][i % 4] + 7 * i + sample / 10 * i) % 10;
        result.push(delay, lines, hole);
    }
    result
}

fn initial(v: &View) -> State {
    State {
        board: v.board,
        held: v.held,
        chain: v.chain,
        cursor: 0,
        pending: 0,
    }
}

#[derive(Clone)]
struct Move {
    state: State,
    gain: i32,
    raw: u8,
    prior: i32,
    path: String,
}
fn options(s: State, v: &View, w: &Weights, root: bool) -> Vec<Move> {
    let mut list = Vec::with_capacity(70);
    let acc = nnue::Acc::new(s);
    for (hold, after, p, t) in choices(s, &v.queue) {
        let mut add = |cells, spin, path| {
            // Keep the timed FIFO separate from the static beam heuristic.
            let (state, gain, raw) = transition(after, p, &cells, spin, w);
            let prior = gain + evaluate(&state, t, w) + acc.update(state).eval();
            list.push(Move {
                state,
                gain,
                raw: raw as u8,
                prior,
                path,
            });
        };
        if root {
            for mv in moves::generate(&s.board, p) {
                add(
                    mv.cells,
                    mv.spin,
                    format!("{}{}", if hold { 'S' } else { 'P' }, mv.path),
                );
            }
        } else {
            moves::for_each_lock(&s.board, p, |cells, spin| add(cells, spin, String::new()));
        }
    }
    list.sort_by_key(|m| Reverse(m.prior));
    list
}

fn apply(m: &Move, packets: &mut Meter, now: u32, v: &View) -> Option<(State, u8)> {
    let sent = packets.cancel(m.raw);
    let mut s = m.state;
    let (_, overflow) = packets.insert(&mut s.board, now, s.chain.streak > 0);
    if overflow
        || v.queue
            .get(s.cursor)
            .is_some_and(|&next| !moves::can_spawn(&s.board, next))
    {
        None
    } else {
        Some((s, sent))
    }
}

// Forecast one plausible three-lock line. All scores use the enemy's
// public preview, reserve and visible packet timing, never their chosen move.
pub(crate) fn predict(v: &View, w: &Weights) -> [u8; 3] {
    project(v, w).sends
}

#[derive(Default, Clone, Copy)]
pub(super) struct Projection {
    pub sends: [u8; 3],
    pub quiet: [bool; 3],
}

pub(super) fn project(v: &View, w: &Weights) -> Projection {
    let mut beam = vec![(initial(v), meter(v, 0), Projection::default(), 0, 0)];
    let mut forecast = Projection::default();
    for ply in 0..3 {
        let mut next = vec![];
        for (s, m, history, total, _) in beam {
            for action in options(s, v, w, false) {
                let mut packets = m.clone();
                let Some((after, sent)) =
                    apply(&action, &mut packets, START + v.cadence.elapsed(ply), v)
                else {
                    continue;
                };
                let mut line = history;
                line.sends[ply] = sent;
                line.quiet[ply] = after.chain.streak == 0;
                let gain = total + action.gain + 35 * sent as i32;
                let score = gain
                    + evaluate(
                        &after,
                        after.held == Some(Piece::T) || v.queue[after.cursor..].contains(&Piece::T),
                        w,
                    );
                next.push((after, packets, line, gain, score));
            }
        }
        if next.is_empty() {
            break;
        }
        next.sort_by_key(|x| Reverse(x.4));
        next.truncate(5);
        forecast = next[0].2;
        beam = next;
    }
    forecast
}

#[derive(Default)]
struct Stats {
    visits: u32,
    total: f64,
    deaths: u32,
}
impl Stats {
    fn mean(&self) -> f64 {
        self.total / self.visits.max(1) as f64
    }
    fn add(&mut self, value: f64, dead: bool) {
        self.total += value;
        self.visits += 1;
        self.deaths += dead as u32;
    }
}
struct Branch {
    visits: u32,
    edges: Vec<(Move, Stats)>,
}
impl Branch {
    fn new(mut options: Vec<Move>, seed: Option<&str>) -> Self {
        if let Some(seed) = seed
            && let Some(i) = options.iter().position(|m| m.path == seed)
        {
            options[..=i].rotate_right(1);
        }
        options.truncate(if seed.is_some() { 14 } else { 6 });
        Self {
            visits: 0,
            edges: options.into_iter().map(|m| (m, Stats::default())).collect(),
        }
    }
    fn select(&self) -> Option<usize> {
        let width = (2 + (self.visits as f64).sqrt() as usize).min(self.edges.len());
        let log = (self.visits as f64 + 1.).ln();
        let uct = |i: usize| {
            let s = &self.edges[i].1;
            if s.visits == 0 {
                return f64::INFINITY;
            }
            s.mean() + 1.25 * (log / f64::from(s.visits)).sqrt()
        };
        (0..width).reduce(|a, b| if uct(b) > uct(a) { b } else { a })
    }
}

type Key = (State, usize, Vec<(u8, u32)>, threat::Credit);
pub(crate) struct Tree {
    me: View,
    w: Weights,
    ids: HashMap<Key, usize>,
    branches: Vec<Branch>,
    pub count: usize,
    pub threat: [u8; 3],
    schedule: threat::Schedule,
    seed: String,
}
impl Tree {
    pub fn new(
        me: &View,
        enemy: Option<&View>,
        offset: Option<u32>,
        seed: &str,
        w: Weights,
    ) -> Self {
        let mut roots = options(initial(me), me, &w, true);
        // Eliminate immediate losses before progressive widening.
        roots.retain(|m| apply(m, &mut meter(me, 0), START, me).is_some());
        let projection = enemy.map_or_else(Projection::default, |v| project(v, &w));
        let mut schedule =
            threat::Schedule::new(me.cadence, enemy.map_or(me.cadence, |v| v.cadence), offset);
        schedule.quiet = projection.quiet;
        Self {
            me: me.clone(),
            w,
            ids: HashMap::new(),
            branches: vec![Branch::new(roots, Some(seed))],
            count: 0,
            threat: projection.sends,
            schedule,
            seed: seed.to_owned(),
        }
    }
    pub fn step(&mut self) {
        let sample = self.count;
        self.count += 1;
        let mut packets = meter(&self.me, sample);
        let mut s = initial(&self.me);
        let mut total = 0;
        let mut trace = Vec::with_capacity(HORIZON);
        let mut dead = false;
        let mut expanded = false;
        let mut counter = threat::Credit::default();
        let mut acc = nnue::Acc::new(s);
        for ply in 0..HORIZON {
            let now = START + self.me.cadence.elapsed(ply);
            let window = self.schedule.window(ply);
            let receive = |i: usize, packets: &mut Meter, counter: &mut threat::Credit| {
                if (sample / 10 + sample) % 3 != 0 {
                    let net = counter.receive(i, self.threat[i]);
                    if net > 0 {
                        packets.push(
                            START + self.schedule.times[i],
                            net,
                            (sample * 3 + i * 7) % 10,
                        );
                    }
                }
            };
            for i in window.start..window.before {
                receive(i, &mut packets, &mut counter);
            }
            let id = if ply == 0 {
                0
            } else {
                let key = (
                    s,
                    ply,
                    packets.schedule(),
                    if window.before == 3 {
                        threat::Credit::default()
                    } else {
                        counter
                    },
                );
                if let Some(&id) = self.ids.get(&key) {
                    id
                } else {
                    if expanded || self.branches.len() >= MAX_NODES {
                        break;
                    }
                    let id = self.branches.len();
                    self.branches
                        .push(Branch::new(options(s, &self.me, &self.w, false), None));
                    self.ids.insert(key, id);
                    expanded = true;
                    id
                }
            };
            let branch = &self.branches[id];
            let Some(index) = branch.select() else {
                dead = true;
                break;
            };
            trace.push((id, index));
            let m = &branch.edges[index].0;
            let Some((after, sent)) = apply(m, &mut packets, now, &self.me) else {
                dead = true;
                break;
            };
            total += (m.gain + 40 * i32::from(m.raw - sent)) * (100 - 6 * ply as i32) / 100;
            s = after;
            acc = acc.update(s);
            // Same-tick sends cannot cancel each other. Hedge the forecast
            // with quiet scenarios; predicted packets never enter the judge.
            for i in window.before..window.through {
                receive(i, &mut packets, &mut counter);
            }
            counter.send(sent, window.release);
        }
        let t = s.held == Some(Piece::T) || self.me.queue[s.cursor..].contains(&Piece::T);
        s.pending = packets.pending();
        let value = if dead {
            -3.
        } else {
            ((total + evaluate(&s, t, &self.w) + acc.eval()) as f64 / 1700.).tanh()
        };
        for (id, index) in trace {
            let b = &mut self.branches[id];
            b.visits += 1;
            b.edges[index].1.add(value, dead);
        }
    }
    pub fn answer(&self) -> Option<String> {
        let edges = &self.branches[0].edges;
        let (best, stats) = edges.iter().max_by_key(|(_, s)| s.visits)?;
        if self.count < 24 || stats.visits < 5 {
            return None;
        }
        if let Some((_, seed)) = edges.iter().find(|(m, _)| m.path == self.seed)
            && (seed.visits < 4
                || (seed.deaths * 3 < seed.visits && stats.mean() < seed.mean() + 0.56))
        {
            return None;
        }
        Some(best.path.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view() -> View {
        use Piece::*;
        View {
            rotations: Default::default(),
            board: Board::default(),
            queue: [I, S, Z, J, L, O],
            held: None,
            chain: Chain::default(),
            bag: Default::default(),
            packets: vec![],
            delayed: vec![],
            cadence: 200u32.into(),
        }
    }
    #[test]
    fn delayed_packets_cancel_before_rise_and_clear_blocks_rise() {
        let mut v = view();
        v.delayed.push((3, 300));
        for sample in 0..10 {
            let mut m = meter(&v, sample);
            let mut b = Board::default();
            assert_eq!(m.cancel(1), 0);
            assert_eq!(m.insert(&mut b, START + 200, false), (0, false));
            assert_eq!(m.insert(&mut b, START + 400, true), (0, false));
            assert_eq!(m.insert(&mut b, START + 600, false), (2, false));
            assert_eq!(b.0[sample], 0);
            assert_eq!(b.0[(sample + 1) % 10], 3);
        }
    }
    #[test]
    fn prediction_requires_visible_opponent_and_search_widens() {
        let mut enemy = view();
        enemy.board = Board([15; 10]);
        enemy.board.0[0] = 0;
        let w = Weights::default();
        let mut tree = Tree::new(&view(), Some(&enemy), Some(0), "PH", w);
        assert!(tree.threat.iter().any(|&n| n > 0));
        assert_eq!(Tree::new(&view(), None, None, "PH", w).threat, [0; 3]);
        for _ in 0..64 {
            tree.step();
        }
        let root = &tree.branches[0];
        assert_eq!(root.visits, 64);
        assert!(root.edges.iter().filter(|(_, s)| s.visits > 0).count() > 2);
        assert!(tree.branches.len() <= 65);
        if let Some(path) = tree.answer() {
            assert!(root.edges.iter().any(|(m, _)| m.path == path));
        }
    }
}
