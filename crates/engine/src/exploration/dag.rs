//! Search a graph of lock states. The one-lock cache does not depend on
//! the queue tail. A backed value additionally depends on the ply, draw
//! cursor and information set. Equal boards alone are never enough.
use super::*;
use aotaka_core::supply::Stream;
use std::collections::{HashMap, HashSet};

mod archive;
mod live;
pub(super) use live::{Lanes, Live, persistent};
mod select;
pub(super) use archive::Book;

type Id = usize;
const MAX_NODES: usize = 65536;
#[derive(Clone, Copy, Default)]
struct Estimate {
    score: Option<i64>,
    open: bool,
}

struct Node<S> {
    key: Key,
    depth: usize,
    cursor: usize,
    // Each bit denotes one sampled continuation still possible here.
    mask: u16,
    parents: Vec<(Id, usize)>,
    row: Option<Row<S>>,
    // One vector per legal action. Multiple targets represent a reveal,
    // never alternative actions that can be chosen with hindsight.
    children: Vec<Vec<Id>>,
    value: Estimate,
}

#[derive(Default)]
struct Stats {
    backups: usize,
    draws: usize,
    reused: usize,
    relinked: usize,
    retained_values: usize,
    migrations: usize,
    depth: usize,
    sampled: bool,
    capped: bool,
}
struct Arena<S> {
    nodes: Vec<Node<S>>,
    index: HashMap<(usize, usize, u16, Key), Id>,
    queues: Vec<Vec<Piece>>,
    settings: Settings,
    visible: usize,
    workers: usize,
    stats: Stats,
}

impl<S: Send + Sync> Arena<S> {
    fn intern(&mut self, key: Key, depth: usize, cursor: usize, mask: u16) -> Id {
        let next = self.nodes.len();
        *self
            .index
            .entry((depth, cursor, mask, key.clone()))
            .or_insert_with(|| {
                self.nodes.push(Node {
                    key,
                    depth,
                    cursor,
                    mask,
                    parents: vec![],
                    row: None,
                    children: vec![],
                    value: Estimate {
                        open: true,
                        score: None,
                    },
                });
                next
            })
    }

    fn draws(&self, id: Id) -> &[Piece] {
        let n = &self.nodes[id];
        &self.queues[n.mask.trailing_zeros() as usize][n.cursor..]
    }

    fn split(&self, mask: u16, cursor: usize) -> Vec<u16> {
        let mut groups = Vec::<u16>::new();
        for (i, q) in self.queues.iter().enumerate() {
            let bit = 1u16 << i;
            if bit & mask == 0 {
                continue;
            }
            let end = (cursor + 2).min(q.len());
            if let Some(g) = groups.iter_mut().find(|g| {
                let first = g.trailing_zeros() as usize;
                q[cursor..end] == self.queues[first][cursor..end]
            }) {
                *g |= bit
            } else {
                groups.push(bit)
            }
        }
        groups
    }
    fn attach<D: Domain<State = S>>(&mut self, game: &D, id: Id, row: Row<S>) {
        let node = &self.nodes[id];
        let (depth, cursor, mask) = (node.depth + 1, node.cursor, node.mask);
        let count = row.len().min(self.settings.width);
        let mut children = Vec::with_capacity(count);
        for (rank, edge) in row.iter().take(count).enumerate() {
            let next = cursor + edge.consumed;
            let mut targets = Vec::new();
            if depth < self.settings.horizon && next < self.queues[0].len() {
                let state = game.key(&edge.state);
                for part in self.split(mask, next) {
                    let q = &self.queues[part.trailing_zeros() as usize][next..];
                    let child = self.intern(Key::new(state.clone(), q), depth, next, part);
                    self.nodes[child].parents.push((id, rank));
                    targets.push(child);
                }
            }
            self.stats.sampled |= next > self.visible;
            children.push(targets);
        }
        self.stats.depth = self.stats.depth.max(depth);
        self.nodes[id].children = children;
        self.nodes[id].row = Some(row);
    }

    fn arm(&self, id: Id, rank: usize) -> Estimate {
        let node = &self.nodes[id];
        let edge = &node.row.as_ref().unwrap()[rank];
        let mut alive = 0i128;
        let mut dead = 0i128;
        let mut total = 0i128;
        let mut worst = i64::MAX;
        let mut open = false;
        for &child in &node.children[rank] {
            let target = &self.nodes[child];
            open |= target.value.open;
            let mass = i128::from(target.mask.count_ones());
            let value = if target.row.is_none() {
                Some(edge.terrain)
            } else {
                target.value.score
            };
            if let Some(v) = value {
                total += mass * i128::from(v);
                worst = worst.min(v);
                alive += mass
            } else {
                dead += mass
            }
        }
        let continuation = if dead + alive == 0 {
            Some(edge.terrain)
        } else if alive == 0 {
            None
        } else {
            // A failed reveal must not disappear from the denominator.
            total += dead * i128::from(worst.saturating_sub(10_000));
            Some((total / (alive + dead)) as i64)
        };
        Estimate {
            score: continuation.map(|v| edge.gain.saturating_add(v)),
            open,
        }
    }

    fn evaluate(&self, id: Id) -> Estimate {
        let mut result = Estimate::default();
        for rank in 0..self.nodes[id].children.len() {
            let arm = self.arm(id, rank);
            result.open |= arm.open;
            result.score = result.score.max(arm.score)
        }
        result
    }

    // Recompute the affected ancestor closure in reverse generation order.
    // The same parent appears at most once per layer, even for a diamond.
    fn backup(&mut self, changed: &[Id]) {
        let mut levels: [Vec<Id>; 12] = Default::default();
        for &i in changed {
            levels[self.nodes[i].depth].push(i)
        }
        for layer in (0..levels.len()).rev() {
            let mut ids = std::mem::take(&mut levels[layer]);
            if ids.is_empty() {
                continue;
            }
            ids.sort_unstable();
            ids.dedup();
            let owners = ids
                .iter()
                .map(|&i| self.nodes[i].key.fingerprint())
                .collect::<Vec<_>>();
            let (values, moved) = owner::map(&ids, self.workers, &owners, |&i| self.evaluate(i));
            self.stats.migrations += moved;
            self.stats.backups += ids.len();
            for (i, value) in ids.into_iter().zip(values) {
                self.nodes[i].value = value;
                for &(p, _) in &self.nodes[i].parents {
                    levels[layer - 1].push(p)
                }
            }
        }
    }

    fn input(&self, i: Id) -> (&S, &[Piece]) {
        let (p, rank) = self.nodes[i].parents[0];
        (
            &self.nodes[p].row.as_ref().unwrap()[rank].state,
            self.draws(i),
        )
    }

    // Count expanded work once, carrying the full set of reachable first
    // actions forward independently of the path that won the selection race.
    fn attribution(&self) -> (Vec<usize>, Vec<usize>, usize) {
        let width = self.nodes[0].children.len();
        let mut exclusive = vec![0; width];
        let mut shared = vec![0; width];
        let mut total_shared = 0;
        let mut masks = vec![0u64; self.nodes.len()];
        let mut ids: Vec<_> = (1..self.nodes.len())
            .filter(|&i| self.nodes[i].row.is_some())
            .collect();
        ids.sort_by_key(|&i| self.nodes[i].depth);
        for id in ids {
            let mask = self.nodes[id].parents.iter().fold(0, |m, &(p, rank)| {
                m | if p == 0 { 1u64 << rank } else { masks[p] }
            });
            masks[id] = mask;
            if mask.is_power_of_two() {
                exclusive[mask.trailing_zeros() as usize] += 1
            } else {
                total_shared += 1;
                let mut bits = mask;
                while bits != 0 {
                    shared[bits.trailing_zeros() as usize] += 1;
                    bits &= bits - 1;
                }
            }
        }
        (exclusive, shared, total_shared)
    }
}

impl<S: Send + Sync> Arena<S> {
    fn fits(&self, ids: &[Id]) -> bool {
        let slots: usize = ids
            .iter()
            .map(|&i| self.nodes[i].mask.count_ones() as usize * self.settings.width)
            .sum();
        self.nodes.len() + slots <= MAX_NODES
    }
    fn finish(&self, passes: usize, expanded: usize, migrations: usize) -> ResultSet {
        let root = &self.nodes[0];
        let row = root.row.as_ref().unwrap();
        let (exclusive, shared, total_shared) = self.attribution();
        let mut order = (0..root.children.len())
            .filter_map(|rank| self.arm(0, rank).score.map(|score| (rank, score)))
            .collect::<Vec<_>>();
        order.sort_by_key(|&(_, score)| std::cmp::Reverse(score));
        let command = order.first().map(|&(i, _)| row[i].command.clone());
        let ranking=order.iter().take(5).map(|&(i,score)|
            json!({"command":row[i].command,"score":score,"exclusive":exclusive[i],"shared":shared[i]})).collect();
        let stats = &self.stats;
        let dag = json!({"nodes":self.nodes.len(),"expanded":expanded,"shared":total_shared,
            "exclusive":exclusive.iter().sum::<usize>(),"backups":stats.backups,"draws":stats.draws,
            "reused":stats.reused,"retained_values":stats.retained_values,
            "owners":self.workers,"migrations":stats.migrations+migrations,"capped":stats.capped});
        ResultSet {
            command,
            ranking,
            depth: stats.depth,
            width: root.children.len(),
            passes,
            sampled: stats.sampled,
            branches: self.queues.len(),
            dag: Some(dag),
            ..Default::default()
        }
    }
}

pub(super) fn run<D: Domain>(
    work: &mut Work<'_, D>,
    row: Row<D::State>,
    book: Book,
    out: &mut Book,
) -> ResultSet {
    let req = work.req;
    let queues = frontier::futures(&req.visible, req.bag, req.settings, true);
    let mask = ((1u32 << queues.len()) - 1) as u16;
    let workers = if cfg!(target_arch = "wasm32") {
        1
    } else {
        req.workers.clamp(1, 8)
    };
    let mut arena = Arena {
        nodes: vec![],
        index: HashMap::new(),
        queues,
        visible: req.visible.len(),
        settings: req.settings,
        workers,
        stats: Stats::default(),
    };
    arena.intern(Key::new(req.game.key(&req.root), &req.visible), 0, 0, mask);
    arena.attach(&req.game, 0, row);
    arena.backup(&[0]);
    arena.restore(work, book);
    let mut rng = Stream(0x9230_3751_4b38_f5a9);
    let mut passes = 1;
    let mut expanded = arena.stats.reused.max(1);
    while arena.nodes[0].value.open && !work.stop.cancelled() {
        let count = (work.limit - work.used).min(4);
        if count == 0 {
            work.exhausted = true;
            break;
        }
        let ids = arena.select(count, &mut rng);
        if !arena.fits(&ids) {
            arena.stats.capped = true;
            break;
        }
        let jobs = ids.iter().map(|&i| arena.input(i)).collect::<Vec<_>>();
        let Some(rows) = work.batch(&jobs) else { break };
        for (&id, r) in ids.iter().zip(rows) {
            arena.attach(&req.game, id, r)
        }
        arena.backup(&ids);
        expanded += ids.len();
        passes += 1;
    }
    *out = arena.save(work.graph, &work.stop);
    arena.finish(passes, expanded, work.migrations)
}
