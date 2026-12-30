//! Optional search proposal. Adapters retain authority over legal inputs,
//! tactical constraints, confirmations and final publication.
use crate::Piece;
use aotaka_core::supply::Bag;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Algorithm {
    #[default]
    Beam,
    Graph,
    Multi,
    Puct,
    Dag,
    Auto,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sampling {
    #[default]
    Weighted,
    Ranked,
    Best,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub algorithm: Algorithm,
    #[serde(skip_serializing_if = "default_sampling")]
    pub sampling: Sampling,
    #[serde(skip_serializing_if = "default_memory")]
    pub memory_kib: usize,
    pub width: usize,
    pub horizon: usize,
    pub branches: usize,
    pub expansions: usize,
    pub simulations: usize,
    pub capacity: usize,
    pub share: usize,
    pub adaptive: bool,
    pub background: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub persistent: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub ponder: bool,
    #[serde(skip_serializing_if = "default_ponder")]
    pub ponder_expansions: usize,
}
fn default_ponder(n: &usize) -> bool {
    *n == Settings::default().ponder_expansions
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn default_sampling(s: &Sampling) -> bool {
    *s == Sampling::Weighted
}
fn default_memory(m: &usize) -> bool {
    *m == Settings::default().memory_kib
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            algorithm: Algorithm::Beam,
            sampling: Sampling::Weighted,
            memory_kib: 32768,
            width: 6,
            horizon: 8,
            branches: 3,
            expansions: 32,
            simulations: 64,
            capacity: 4096,
            share: 30,
            adaptive: false,
            background: false,
            persistent: false,
            ponder: false,
            ponder_expansions: 256,
        }
    }
}
impl Settings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn enabled(&self) -> bool {
        self.algorithm != Algorithm::Beam
    }
    pub fn validate_ranges(&self) -> Result<(), String> {
        for (name, n, low, high) in [
            ("memory_kib", self.memory_kib, 0, 262144),
            ("width", self.width, 1, 64),
            ("horizon", self.horizon, 1, 12),
            ("branches", self.branches, 1, 16),
            ("expansions", self.expansions, 1, 4096),
            ("simulations", self.simulations, 1, 8192),
            ("ponder_expansions", self.ponder_expansions, 1, 65536),
            ("capacity", self.capacity, 0, 65536),
            ("share", self.share, 1, 80),
        ] {
            if !(low..=high).contains(&n) {
                return Err(format!("exploration.{name} 需为 {low}..{high}"));
            }
        }
        Ok(())
    }
    pub fn validate(&self) -> Result<(), String> {
        self.validate_ranges()?;
        if self.persistent
            && (self.algorithm != Algorithm::Dag || self.memory_kib == 0 || self.capacity == 0)
        {
            return Err("exploration.persistent 需要 dag 及非零 capacity 和 memory_kib".into());
        }
        if self.ponder && !self.persistent {
            return Err("exploration.ponder 需要驻留 DAG".into());
        }
        if self.background && !self.enabled() {
            return Err("exploration.background 需要启用探索算法".into());
        }
        Ok(())
    }
}

/// Cache keys must cover all state and context read by expand, except draws
/// (the engine keys the first two pieces separately). No hidden queue.
pub trait Domain: Send + Sync + 'static {
    type State: Clone + Send + Sync + 'static;
    fn key(&self, state: &Self::State) -> Vec<u8>;
    /// Additional heap storage reachable from one cached position.
    fn heap_bytes(&self, _state: &Self::State) -> usize {
        0
    }
    fn expand(&self, state: &Self::State, draws: &[Piece], stop: &Stop) -> Vec<Edge<Self::State>>;
}
#[derive(Clone)]
pub struct Edge<S> {
    pub state: S,
    pub command: String,
    pub consumed: usize,
    pub gain: i64,
    pub terrain: i64,
}
#[derive(Clone)]
pub struct Request<D: Domain> {
    pub game: D,
    pub root: D::State,
    pub visible: Vec<Piece>,
    pub bag: Bag,
    pub settings: Settings,
    pub pressure: bool,
    pub max_expansions: u64,
    pub budget_us: u64,
    pub workers: usize,
}

impl<D: Domain> Request<D> {
    fn unrestricted(&self) -> bool {
        self.max_expansions == 0 && self.budget_us == 0
    }
}
#[derive(Clone, Debug)]
pub struct Advice {
    pub command: Option<String>,
    pub expansions: u64,
    pub report: Value,
}

use graph::{Graph, Key, Row};
use serde_json::json;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
#[cfg(not(target_arch = "wasm32"))]
mod background;
mod dag;
mod frontier;
mod graph;
mod owner;
mod ponder;
mod puct;
#[cfg(not(target_arch = "wasm32"))]
pub use background::Background;
pub use ponder::Thinker;
#[cfg(test)]
mod tests;

#[derive(Default, Clone)]
pub struct Stop {
    pub deadline: Option<Instant>,
    generation: Option<(Arc<AtomicU64>, u64)>,
}
impl Stop {
    pub fn cancelled(&self) -> bool {
        self.generation
            .as_ref()
            .is_some_and(|(g, id)| g.load(Ordering::Acquire) != *id)
            || self.deadline.is_some_and(|t| Instant::now() >= t)
    }
}
struct Expected {
    key: Vec<u8>,
    known: Vec<Piece>,
    bag: Bag,
}
impl Expected {
    fn accepts(&self, root: &[u8], q: &[Piece], bag: Bag) -> bool {
        if self.key != root || !q.starts_with(&self.known) {
            return false;
        }
        if self.bag == Bag::default() {
            return bag == self.bag;
        }
        let mut after = self.bag;
        for &p in &q[self.known.len()..] {
            after.reveal(p);
            if after == Bag::default() {
                return false;
            }
        }
        after == bag
    }
}

/// Retain verified single-lock rows and, in DAG mode, their relationship and values.
/// Votes, discounted path totals and PUCT selection statistics are per request.
pub struct Session<D: Domain> {
    graph: Graph<D::State>,
    book: dag::Book,
    live: dag::Live<D>,
    pending: Vec<(String, Expected)>,
    confirmed: Option<Expected>,
}
impl<D: Domain> Default for Session<D> {
    fn default() -> Self {
        Self {
            graph: Graph::default(),
            book: dag::Book::default(),
            live: Default::default(),
            pending: vec![],
            confirmed: None,
        }
    }
}
#[derive(Default)]
struct ResultSet {
    command: Option<String>,
    depth: usize,
    passes: usize,
    simulations: usize,
    branches: usize,
    width: usize,
    sampled: bool,
    ranking: Vec<Value>,
    dag: Option<Value>,
}
struct Work<'a, D: Domain> {
    req: &'a Arc<Request<D>>,
    lanes: Option<&'a dag::Lanes<D>>,
    graph: &'a mut Graph<D::State>,
    stop: Stop,
    limit: usize,
    used: usize,
    hits: usize,
    merged: usize,
    migrations: usize,
    exhausted: bool,
}
impl<D: Domain> Session<D> {
    pub fn reset(&mut self) {
        *self = Self::default()
    }
    pub fn confirm(&mut self, command: &str) {
        self.book.chosen = self.pending.iter().position(|(s, _)| s == command);
        self.confirmed = std::mem::take(&mut self.pending)
            .into_iter()
            .find_map(|(c, s)| (c == command).then_some(s));
        if self.confirmed.is_none() {
            self.reset()
        }
    }
    pub fn search(&mut self, request: Request<D>) -> Advice {
        self.run(request, None, None)
    }
    fn run(
        &mut self,
        req: Request<D>,
        generation: Option<(Arc<AtomicU64>, u64)>,
        progress: Option<&dyn Fn(Advice)>,
    ) -> Advice {
        let cfg = req.settings;
        if !cfg.enabled()
            || cfg.validate().is_err()
            || req.visible.is_empty()
            || req.visible.len() > 6
        {
            self.reset();
            return Advice {
                command: None,
                expansions: 0,
                report: json!({"algorithm":"beam","stop":"disabled","expansions":0}),
            };
        }
        let urgent = req.pressure && cfg.adaptive;
        let share = if urgent {
            (cfg.share / 2).max(1)
        } else {
            cfg.share
        };
        let pondering = cfg.ponder && generation.is_some();
        let unrestricted = req.unrestricted();
        let mut limit = if pondering && unrestricted {
            cfg.ponder_expansions.min(cfg.capacity)
        } else {
            cfg.expansions
        };
        if req.max_expansions != 0 {
            let n = req.max_expansions.saturating_mul(share as u64) / 100;
            limit = limit.min(n.min(req.max_expansions - 1) as usize);
        }
        if urgent {
            limit = if pondering && unrestricted {
                limit.div_ceil(2)
            } else {
                limit.min(cfg.expansions.div_ceil(2))
            }
        }
        let deadline = if req.budget_us == 0 || cfg!(target_arch = "wasm32") {
            None
        } else {
            Instant::now().checked_add(std::time::Duration::from_micros(
                req.budget_us.saturating_mul(share as u64) / 100,
            ))
        };
        let stop = Stop {
            deadline,
            generation,
        };
        let root = req.game.key(&req.root);
        let compatible = self
            .confirmed
            .take()
            .is_some_and(|s| s.accepts(&root, &req.visible, req.bag));
        self.pending.clear();
        let key = Key::new(root.clone(), &req.visible);
        let rerooted =
            cfg.capacity != 0 && cfg.memory_kib != 0 && compatible && self.graph.contains(&key);
        if !rerooted {
            self.graph = Graph::default();
        }
        self.graph.set_memory(cfg.memory_kib);
        if rerooted {
            self.graph
                .promote(&req.game, &req.visible, cfg.capacity, &stop, key)
        }
        let rerooted = rerooted && self.graph.size() > 0;
        let algorithm = match cfg.algorithm {
            Algorithm::Auto if req.pressure || limit <= cfg.width => Algorithm::Graph,
            Algorithm::Auto
                if req.bag != Bag::default()
                    && cfg.horizon >= req.visible.len()
                    && cfg.branches > 1 =>
            {
                Algorithm::Multi
            }
            Algorithm::Auto => Algorithm::Puct,
            a => a,
        };
        let mut prior = std::mem::take(&mut self.book);
        if !rerooted || algorithm != Algorithm::Dag {
            prior = dag::Book::default()
        }
        if !cfg.persistent {
            self.live = Default::default();
        } else {
            self.live.prepare(req.workers, rerooted);
        }
        let req = Arc::new(req);
        let mut work = Work {
            lanes: cfg.persistent.then_some(&self.live.lanes),
            req: &req,
            graph: &mut self.graph,
            stop,
            limit,
            used: 0,
            hits: 0,
            merged: 0,
            migrations: 0,
            exhausted: false,
        };
        let mut result = ResultSet::default();
        if let Some(row) = work
            .batch(&[(&req.root, req.visible.as_slice())])
            .and_then(|mut v| v.pop())
        {
            for edge in row.iter() {
                self.pending.push((
                    edge.command.clone(),
                    Expected {
                        key: req.game.key(&edge.state),
                        known: req.visible[edge.consumed..].to_vec(),
                        bag: req.bag,
                    },
                ));
            }
            if !row.is_empty() {
                result = match algorithm {
                    Algorithm::Dag if cfg.persistent => {
                        dag::persistent(&mut work, row, &mut self.live.tree, prior.chosen, progress)
                    }
                    Algorithm::Dag => dag::run(&mut work, row, prior, &mut self.book),
                    Algorithm::Puct => puct::run(&mut work, row),
                    _ => frontier::run(&mut work, row, algorithm == Algorithm::Multi),
                };
            }
        }
        if cfg.persistent && result.dag.is_none() {
            self.live.tree = None;
        }
        let cause = if work.stop.cancelled() {
            "deadline_or_cancel"
        } else if work.exhausted {
            "expansions"
        } else if result.command.is_none() {
            "no_move"
        } else {
            "complete"
        };
        let mut report = json!({"algorithm":algorithm,"requested":cfg.algorithm,
            "expansions":work.used,"limit":limit,"hits":work.hits,"merged":work.merged,
            "rerooted":rerooted,"compatible":compatible,"resident":work.graph.size(),
            "capacity":cfg.capacity,"share":share,"pressure":req.pressure,"passes":result.passes,
            "width":result.width,"sampled":result.sampled,"branches":result.branches,"depth":result.depth,"simulations":result.simulations,
            "command":result.command,"stop":cause,"ranking":result.ranking,"applied":false});
        report["memory_kib"] = json!(cfg.memory_kib);
        report["resident_bytes"] =
            json!(work.graph.bytes() + self.book.bytes() + self.live.bytes());
        if pondering {
            report["ponder"] = json!({"status":if unrestricted {"complete"} else {"budget"},
                "expansions": work.used, "limit":limit});
        }
        if algorithm == Algorithm::Dag {
            report["sampling"] = json!(cfg.sampling);
            report["dag"] = result.dag.unwrap_or_default();
        }
        Advice {
            command: result.command,
            expansions: work.used as u64,
            report,
        }
    }
}
impl<D: Domain> Work<'_, D> {
    /// Charge unique parents before dispatch. A warm graph and a cold graph
    /// must visit the same parents under a fixed-work budget.
    fn batch(&mut self, jobs: &[(&D::State, &[Piece])]) -> Option<Vec<Row<D::State>>> {
        use std::collections::HashMap;
        if self.stop.cancelled() {
            return None;
        }
        let mut seen = HashMap::new();
        let mut unique = Vec::new();
        let mut index = Vec::with_capacity(jobs.len());
        for &(s, q) in jobs {
            let key = Key::new(self.req.game.key(s), q);
            let slot = *seen.entry(key.clone()).or_insert_with(|| {
                unique.push((key, s, &q[..q.len().min(2)]));
                unique.len() - 1
            });
            index.push(slot);
        }
        if unique.len() > self.limit - self.used {
            self.exhausted = true;
            return None;
        }
        self.used += unique.len();
        self.merged += jobs.len() - unique.len();
        let game = &self.req.game;
        let table = &*self.graph;
        let stop = &self.stop;
        let compute = |(k, s, q): &(Key, &D::State, &[Piece])| {
            if let Some(row) = table.get(k) {
                return (row, true);
            }
            if stop.cancelled() {
                return (Arc::from([]), false);
            }
            let mut moves = game.expand(s, q, stop);
            moves.retain(|e| (1..=q.len()).contains(&e.consumed) && !e.command.is_empty());
            moves.sort_by_key(|e| std::cmp::Reverse(e.gain.saturating_add(e.terrain)));
            (Arc::from(moves), false)
        };
        let batch = if let Some(lanes) = self.lanes {
            lanes.expand(self.req, table, stop, &unique)
        } else if self.req.settings.algorithm == Algorithm::Dag {
            let owners = unique
                .iter()
                .map(|(k, _, _)| k.fingerprint())
                .collect::<Vec<_>>();
            let (rows, moved) = owner::map(&unique, self.req.workers, &owners, compute);
            self.migrations += moved;
            rows
        } else {
            parallel(&unique, self.req.workers, compute)
        };
        if stop.cancelled() {
            return None;
        }
        let mut fresh = Vec::new();
        for ((k, _, _), (row, hit)) in unique.into_iter().zip(&batch) {
            if *hit {
                self.hits += 1
            } else {
                fresh.push((k, row.clone()))
            }
        }
        self.graph.publish(
            game,
            fresh,
            self.req.settings.capacity,
            if self.lanes.is_some() {
                1
            } else {
                self.req.workers
            },
        );
        Some(index.into_iter().map(|i| batch[i].0.clone()).collect())
    }
}
fn parallel<T: Sync, R: Send>(items: &[T], workers: usize, f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    #[cfg(not(target_arch = "wasm32"))]
    if workers > 1 && items.len() > 1 {
        // Caller participates. Ordered chunks keep ties independent of scheduling.
        return std::thread::scope(|scope| {
            let mut chunks = items.chunks(items.len().div_ceil(workers.min(8)));
            let first = chunks.next().unwrap();
            let f = &f;
            let workers: Vec<_> = chunks
                .map(|chunk| scope.spawn(move || chunk.iter().map(f).collect::<Vec<_>>()))
                .collect();
            let mut out: Vec<_> = first.iter().map(f).collect();
            for worker in workers {
                out.extend(worker.join().expect("search worker"))
            }
            out
        });
    }
    let _ = workers;
    items.iter().map(f).collect()
}
