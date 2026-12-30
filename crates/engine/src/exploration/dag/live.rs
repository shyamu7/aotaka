//! The seat owns the search graph and its expansion lanes. Workers fill
//! disjoint leaf slots. Only the coordinator rewires edges or publishes
//! values; a slower worker cannot change the order of a fixed-budget search.
use super::*;
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

type Job = Box<dyn FnOnce() + Send>;
type Lane = (Sender<Job>, JoinHandle<()>);
#[derive(Default)]
pub(in crate::exploration) struct Lanes<D> {
    threads: Vec<Lane>,
    active: usize,
    domain: std::marker::PhantomData<fn(&D)>,
}
impl<D> Drop for Lanes<D> {
    fn drop(&mut self) {
        for (send, handle) in self.threads.drain(..) {
            drop(send);
            let _ = handle.join();
        }
    }
}

type Input<'a, S> = (Key, &'a S, &'a [Piece]);

impl<D: Domain> Lanes<D> {
    fn start(&mut self, workers: usize) {
        // Caller counts as one lane. No extra OS threads on the serial path.
        let count = if cfg!(target_arch = "wasm32") {
            0
        } else {
            workers.clamp(1, 8) - 1
        };
        // PC may borrow a lane for one lock. Park the surplus workers until
        // the next request instead of recreating the pool at every change.
        for i in self.threads.len()..count {
            let (tx, rx) = mpsc::channel::<Job>();
            let Ok(handle) = std::thread::Builder::new()
                .name(format!("aotaka-dag-{i}"))
                .spawn(move || {
                    while let Ok(job) = rx.recv() {
                        job()
                    }
                })
            else {
                break;
            };
            self.threads.push((tx, handle));
        }
        self.active = count.min(self.threads.len());
    }

    pub(in crate::exploration) fn expand(
        &self,
        req: &Arc<Request<D>>,
        table: &Graph<D::State>,
        stop: &Stop,
        jobs: &[Input<'_, D::State>],
    ) -> Vec<(Row<D::State>, bool)> {
        let mut results = vec![None; jobs.len()];
        let mut local = Vec::new();
        let (tx, rx) = mpsc::channel();
        let mut dispatched = 0;
        for (slot, (key, state, draws)) in jobs.iter().enumerate() {
            if let Some(row) = table.get(key) {
                results[slot] = Some((row, true));
                continue;
            }
            let lane = dispatched % (self.active + 1);
            dispatched += 1;
            if lane == 0 {
                local.push(slot);
                continue;
            }
            let req = req.clone();
            let stop = stop.clone();
            let tx = tx.clone();
            let state = (*state).clone();
            let draws = draws.to_vec();
            let job = move || {
                let row = expand_row(&req, &state, &draws, &stop);
                let _ = tx.send((slot, row));
            };
            if let Err(err) = self.threads[lane - 1].0.send(Box::new(job)) {
                (err.0)();
            }
        }
        drop(tx);
        for slot in local {
            let (_, s, q) = jobs[slot];
            results[slot] = Some((expand_row(req, s, q, stop), false));
        }
        // Drain even after cancellation. No task outlives its request.
        for (slot, row) in rx {
            results[slot] = Some((row, false))
        }
        results
            .into_iter()
            .map(|r| r.expect("DAG lane stopped"))
            .collect()
    }
}

fn expand_row<D: Domain>(
    req: &Request<D>,
    state: &D::State,
    q: &[Piece],
    stop: &Stop,
) -> Row<D::State> {
    if stop.cancelled() {
        return Arc::from([]);
    }
    let mut edges = req.game.expand(state, q, stop);
    edges.retain(|e| (1..=q.len()).contains(&e.consumed) && !e.command.is_empty());
    edges.sort_by_key(|e| std::cmp::Reverse(e.gain.saturating_add(e.terrain)));
    // Never publish a truncated row into the general one-lock cache.
    Arc::from(edges)
}

pub(in crate::exploration) struct Live<D: Domain> {
    pub(in crate::exploration) lanes: Lanes<D>,
    pub(in crate::exploration) tree: Option<Retained<D::State>>,
}
impl<D: Domain> Default for Live<D> {
    fn default() -> Self {
        Self {
            lanes: Lanes {
                threads: vec![],
                active: 0,
                domain: Default::default(),
            },
            tree: None,
        }
    }
}
impl<D: Domain> Live<D> {
    pub(in crate::exploration) fn prepare(&mut self, workers: usize, compatible: bool) {
        self.lanes.start(workers);
        if !compatible {
            self.tree = None
        }
    }
    pub(in crate::exploration) fn bytes(&self) -> usize {
        self.tree.as_ref().map_or(0, |t| t.bytes)
    }
}

pub(in crate::exploration) struct Retained<S> {
    nodes: Vec<Node<S>>,
    bytes: usize,
    generation: usize,
    width: usize,
}
impl<S: Send + Sync> Arena<S> {
    /// Keep exact edges only along a confirmed successor. Newly revealed
    /// draws change the chance partition even on identical boards, so
    /// relink the fringe and back up before selecting a fresh leaf.
    // Copy the confirmed interior by remapping arena IDs. A single child
    // from an old sampled suffix is still speculative; require both draws
    // to be public now and identical. The fringe goes through attach().
    fn relink(&mut self, id: Id, prior: Id, old: &Retained<S>) -> bool {
        let src = &old.nodes[prior];
        let row = src.row.as_ref().unwrap();
        let depth = self.nodes[id].depth + 1;
        let cursor = self.nodes[id].cursor;
        let mask = self.nodes[id].mask;
        if depth >= self.settings.horizon
            || src.children.len() != row.len().min(self.settings.width)
            || src.children.iter().enumerate().any(|(r, ids)| {
                let at = cursor + row[r].consumed;
                ids.len() != 1
                    || at + 2 > self.visible
                    || !old.nodes[ids[0]].key.draws_match(&self.queues[0][at..])
            })
        {
            return false;
        }
        let mut children = Vec::with_capacity(src.children.len());
        for (r, ids) in src.children.iter().enumerate() {
            let key = old.nodes[ids[0]].key.clone();
            let child = self.intern(key, depth, cursor + row[r].consumed, mask);
            self.nodes[child].parents.push((id, r));
            children.push(vec![child]);
        }
        self.nodes[id].children = children;
        self.nodes[id].row = Some(row.clone());
        self.stats.depth = self.stats.depth.max(depth);
        self.stats.relinked += 1;
        true
    }

    fn advance<D: Domain<State = S>>(
        &mut self,
        work: &mut Work<'_, D>,
        old: &Retained<S>,
        rank: Option<usize>,
    ) -> bool {
        if old.width != self.settings.width {
            return false;
        }
        let start =
            match rank {
                Some(rank) => {
                    let Some(&start) = old.nodes[0].children.get(rank).and_then(|ids| {
                        ids.iter().find(|&&i| old.nodes[i].key == self.nodes[0].key)
                    }) else {
                        return false;
                    };
                    start
                }
                // The speculative successor was *already* advanced. The real
                // preview extends it at the same ply. Reprice every reveal.
                None if old.nodes[0].key == self.nodes[0].key => 0,
                None => return false,
            };
        let mut changed = vec![0];
        let mut queue = std::collections::VecDeque::from([(0, start)]);
        let mut visited = HashSet::from([0]);
        while let Some((id, prior)) = queue.pop_front() {
            if work.stop.cancelled() {
                break;
            }
            let saved = &old.nodes[prior];
            if id != 0 {
                // A confirmed cached parent does not require a new expansion.
                // Bound traversal by retained memory and the request limit.
                if changed.len() >= work.limit || !self.fits(&[id]) {
                    break;
                }
                if saved.row.is_none() || !work.graph.contains(&saved.key) {
                    continue;
                }
                if !self.relink(id, prior, old) {
                    self.attach(&work.req.game, id, saved.row.as_ref().unwrap().clone());
                }
                changed.push(id);
            }
            for (arm, targets) in self.nodes[id].children.iter().enumerate() {
                let Some(candidates) = saved.children.get(arm) else {
                    continue;
                };
                for &target in targets {
                    if let Some(&i) = candidates
                        .iter()
                        .find(|&&i| old.nodes[i].key == self.nodes[target].key)
                        && visited.insert(target)
                    {
                        queue.push_back((target, i));
                    }
                }
            }
        }
        self.stats.reused = changed.len();
        self.backup(&changed);
        true
    }
    fn retain(mut self, table: &Graph<S>, generation: usize) -> Option<Retained<S>> {
        let mut bytes = self.nodes.capacity() * size_of::<Node<S>>();
        // Arc payloads are already charged to Graph. Avoid retaining any
        // evicted payload, even if an old branch still points to its slot.
        for node in &mut self.nodes {
            if node.row.is_some() {
                node.row = table.get(&node.key);
            }
            bytes += node.key.heap()
                + node.parents.capacity() * size_of::<(Id, usize)>()
                + node.children.capacity() * size_of::<Vec<Id>>()
                + node
                    .children
                    .iter()
                    .map(|list| list.capacity() * size_of::<Id>())
                    .sum::<usize>();
        }
        if self.nodes[0].row.is_none() || bytes + table.bytes() > self.settings.memory_kib * 1024 {
            return None;
        }
        Some(Retained {
            nodes: self.nodes,
            bytes,
            generation,
            width: self.settings.width,
        })
    }
}

pub(in crate::exploration) fn persistent<D: Domain>(
    work: &mut Work<'_, D>,
    row: Row<D::State>,
    saved: &mut Option<Retained<D::State>>,
    chosen: Option<usize>,
    progress: Option<&dyn Fn(Advice)>,
) -> ResultSet {
    let req = work.req;
    let queues = frontier::futures(&req.visible, req.bag, req.settings, true);
    let mask = ((1u32 << queues.len()) - 1) as u16;
    let workers = 1 + work.lanes.unwrap().active;
    let mut arena = Arena {
        nodes: vec![],
        index: HashMap::new(),
        queues,
        visible: req.visible.len(),
        settings: req.settings,
        workers: 1,
        stats: Stats::default(),
    };
    arena.intern(Key::new(req.game.key(&req.root), &req.visible), 0, 0, mask);
    arena.attach(&req.game, 0, row);
    let mut generation = 1;
    if let Some(old) = saved.take()
        && arena.advance(work, &old, chosen)
    {
        generation = old.generation.saturating_add(usize::from(chosen.is_some()));
    } else {
        arena.backup(&[0]);
    }
    let mut rng = Stream(0x9230_3751_4b38_f5a9);
    let mut passes = 1;
    let before = arena.stats.reused.saturating_sub(1);
    let mut expanded = before + 1;
    let mut peak = 1;
    let mut checkpoint = 4;
    while arena.nodes[0].value.open && !work.stop.cancelled() {
        let remaining = work.limit - work.used;
        if remaining == 0 {
            work.exhausted = true;
            break;
        }
        if let Some(publish) = progress
            && work.used >= checkpoint
        {
            // Reserve the whole admitted share. A simultaneous suggestion
            // may arrive before this generation finishes computing.
            let partial = arena.finish(passes, expanded, 0);
            if partial.command.is_some() {
                publish(Advice {
                    command: partial.command.clone(),
                    expansions: work.limit as u64,
                    report: json!({"algorithm":"dag","requested":"dag","persistent":true,
                        "stop":"checkpoint","passes":passes,"expansions":work.limit,
                        "completed":work.used,"command":partial.command,"ranking":partial.ranking,
                        "depth":partial.depth,"width":partial.width,"dag":partial.dag}),
                });
            }
            checkpoint *= 2;
        }
        // Same reservation window regardless of worker count. Sampling with
        // replacement can repeatedly choose one leaf, so reserve it once.
        let ids = arena.select(remaining.min(8), &mut rng);
        if ids.is_empty() || !arena.fits(&ids) {
            arena.stats.capped = true;
            break;
        }
        let jobs = ids.iter().map(|&i| arena.input(i)).collect::<Vec<_>>();
        let used = work.used;
        let hits = work.hits;
        let Some(rows) = work.batch(&jobs) else { break };
        peak = peak.max((work.used - used - (work.hits - hits)).min(workers));
        for (&id, r) in ids.iter().zip(rows) {
            arena.attach(&req.game, id, r)
        }
        arena.backup(&ids);
        expanded += ids.len();
        passes += 1;
    }
    let mut result = arena.finish(passes, expanded, 0);
    let dag = result.dag.as_mut().unwrap();
    dag["owners"] = json!(workers);
    dag["peak_lanes"] = json!(peak);
    dag["generation"] = json!(generation);
    dag["carried"] = json!(before);
    dag["relinked"] = json!(arena.stats.relinked);
    // The stop check in batch() rejects partial rows. On a foreground
    // handoff preserve completed batches; the consumer still must confirm.
    if !work.stop.cancelled() || req.settings.ponder {
        *saved = arena.retain(work.graph, generation);
    }
    dag["retained_bytes"] = json!(saved.as_ref().map_or(0, |t| t.bytes));
    result
}
