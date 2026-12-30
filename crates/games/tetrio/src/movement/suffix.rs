//! One frame per edge. All candidates are replayed with Flight before
//! publication, including fast paths, natural locks and the emergency H.
use super::*;

#[derive(Clone, Copy)]
pub(super) enum Cost {
    Frames,
    Inputs,
    Soft,
}
#[derive(Clone, Copy, Default)]
struct Effort {
    inputs: u16,
    soft: u16,
    frames: u16,
}
impl Effort {
    fn step(mut self, prev: u8, key: u8) -> Self {
        self.frames += 1;
        self.inputs +=
            u16::from(key != b'.' && !(key == prev && matches!(key, b'l' | b'r' | b'S')));
        self.soft += u16::from(key == b'S');
        self
    }
    fn rank(self, cost: Cost) -> (u16, u16, u16) {
        match cost {
            Cost::Frames => (self.frames, self.inputs, self.soft),
            Cost::Inputs => (self.inputs, self.frames, self.soft),
            Cost::Soft => (self.soft, self.frames, self.inputs),
        }
    }
}

struct Candidate {
    effort: Effort,
    mv: Landing,
}
pub(super) struct Search<'a> {
    origin: &'a Flight,
    prev: u8,
    next: Option<Piece>,
    trace: bool,
    fast: bool,
    cost: Cost,
    season: Season,
    end: Option<Instant>,
    frames: u16,
    max_nodes: usize,
    max_bytes: usize,
    nodes: usize,
    bytes: usize,
    best: BTreeMap<Target, Candidate>,
    pub(super) stop: Option<&'static str>,
    pub(super) complete: bool,
}

impl<'a> Search<'a> {
    pub(super) fn new(
        v: &Value,
        f: &'a Flight,
        soft: bool,
        season: Season,
        end: Option<Instant>,
    ) -> Result<Self, String> {
        let frames = integer(v, "max_frames", 12u16)?;
        let max_nodes = integer(v, "max_nodes", 60_000usize)?;
        let max_bytes = integer(v, "max_bytes", 8 * 1024 * 1024usize)?;
        if !(1..=120).contains(&frames)
            || max_nodes > 1_000_000
            || max_bytes > 256 * 1024 * 1024
            || f.state.frame.checked_add(u32::from(frames)).is_none()
        {
            return Err("invalid execution limits".into());
        }
        let cost = match text(v, "cost", "frames")? {
            "frames" => Cost::Frames,
            "inputs" => Cost::Inputs,
            "soft" => Cost::Soft,
            _ => return Err("invalid cost".into()),
        };
        let mut search = Self {
            next: v
                .get("next_piece")
                .map(|x| aotaka_protocol_tbp::piece(x).ok_or("invalid next_piece"))
                .transpose()?,
            trace: flag(v, "trace", false)?,
            fast: false,
            origin: f,
            prev: if soft { b'S' } else { f.state.direction },
            cost,
            season,
            end,
            frames,
            max_nodes,
            max_bytes,
            nodes: 0,
            bytes: 0,
            best: BTreeMap::new(),
            stop: None,
            complete: false,
        };
        search.consider("H")?;
        Ok(search)
    }

    fn expired(&self) -> bool {
        self.end.is_some_and(|t| Instant::now() >= t)
    }

    fn replay(&self, path: &str) -> Result<Candidate, String> {
        let mut flight = Flight {
            world: World {
                field: self.origin.world.field,
                shape: Shape::new(self.origin.world.shape.piece),
                masks: Fits(self.origin.world.masks.0),
                h: self.origin.world.h,
            },
            state: self.origin.state,
            path: String::new(),
            done: false,
        };
        let mut effort = Effort::default();
        let mut prev = self.prev;
        for k in path.bytes() {
            effort = effort.step(prev, k);
            prev = k;
            match flight.tick(k) {
                Some(Tick::Falling) => (),
                Some(Tick::Locked(mut mv)) if mv.path == path => {
                    mv.lock = self.season.normalize(mv.lock);
                    return Ok(Candidate { effort, mv });
                }
                _ => break,
            }
        }
        Err("execution replay diverged".into())
    }
    fn consider(&mut self, path: &str) -> Result<(), String> {
        let c = self.replay(path)?;
        let key = (c.mv.cells, c.mv.lock.spin());
        if self
            .best
            .get(&key)
            .is_none_or(|b| c.effort.rank(self.cost) < b.effort.rank(self.cost))
        {
            self.best.insert(key, c);
        }
        Ok(())
    }

    pub(super) fn run(
        &mut self,
        mode: &str,
        target: Option<Target>,
        enumerate: bool,
    ) -> Result<(), String> {
        let fast = match mode {
            "fast" => true,
            "complete" => false,
            "auto" => matches!(self.cost, Cost::Frames) && !enumerate,
            _ => return Err("invalid mode".into()),
        };
        self.fast = fast;
        if self.expired() {
            self.stop = Some("deadline");
            return Ok(());
        }
        if fast {
            let mut budget = RouteBudget {
                nodes: self.max_nodes,
                bytes: self.max_bytes,
                visited: 0,
                exhausted: None,
            };
            let limits = MoveLimits {
                actions: self.frames,
                period: 0,
                reset_wait: false,
                deadline: self.end,
                cancelled: None,
            };
            let moves = self.origin.continuations(limits, &mut budget);
            self.nodes = budget.visited;
            self.bytes = self.nodes * size_of::<Visit>();
            for mv in moves {
                if self.expired() {
                    break;
                }
                self.consider(&mv.path)?
            }
            self.stop = if self.expired() {
                Some("deadline")
            } else {
                budget.exhausted
            };
            if self.stop.is_some()
                || mode == "fast"
                || target.is_none_or(|key| {
                    self.best
                        .get(&key)
                        .is_some_and(|c| self.next_safe(c) != Some(false))
                })
            {
                return Ok(());
            }
        }
        self.fast = false;
        self.exact()
    }

    fn admit(&mut self) -> bool {
        if self.nodes >= self.max_nodes {
            self.stop = Some("max_nodes");
            return false;
        }
        if self.bytes + size_of::<Node>() > self.max_bytes {
            self.stop = Some("snapshot_bytes");
            return false;
        }
        self.nodes += 1;
        self.bytes += size_of::<Node>();
        true
    }

    // At the same frame and identical physical state, the lower additive
    // cost dominates every identical continuation. Include the soft key
    // history so merging cannot change the next press cost.
    fn exact(&mut self) -> Result<(), String> {
        if !self.admit() {
            return Ok(());
        }
        let mut nodes = vec![Node {
            state: self.origin.state,
            parent: 0,
            key: self.prev,
            effort: Effort::default(),
        }];
        let mut first = 0;
        let mut seen = HashMap::<(State, bool), usize>::new();
        for frame in 1..=self.frames {
            let end = nodes.len();
            seen.clear();
            for id in first..end {
                if (id - first).is_multiple_of(16) && self.expired() {
                    self.stop = Some("deadline");
                    return Ok(());
                }
                let node = nodes[id];
                for &key in b"HLRCAFSlr." {
                    let mut state = node.state;
                    let Some(locked) = self.origin.world.advance(&mut state, key) else {
                        continue;
                    };
                    let effort = node.effort.step(node.key, key);
                    if locked {
                        let w = &self.origin.world;
                        let cells = w.shape.cells(state.last.pose);
                        let rotation = w.field.rotation(&w.shape, state.last, |q| w.masks.test(q));
                        let spin = self
                            .season
                            .normalize(crate::Lock {
                                rotation,
                                ..Default::default()
                            })
                            .spin();
                        if self
                            .best
                            .get(&(cells, spin))
                            .is_none_or(|b| effort.rank(self.cost) < b.effort.rank(self.cost))
                        {
                            let mut path = vec![key];
                            let mut p = id;
                            while p != 0 {
                                path.push(nodes[p].key);
                                p = nodes[p].parent
                            }
                            path.reverse();
                            self.consider(
                                std::str::from_utf8(&path).expect("frame keys are ASCII"),
                            )?;
                        }
                    } else if frame < self.frames {
                        let mut canonical = state;
                        // These counters are diagnostic once the kick guard
                        // has saturated; preserve the true values in Node.
                        canonical.kicks = 0;
                        canonical.rotations = canonical
                            .rotations
                            .min(u16::from(self.origin.world.h.reset_limit) + 16);
                        let mark = (canonical, key == b'S');
                        let next = Node {
                            state,
                            parent: id,
                            key,
                            effort,
                        };
                        if let Some(&j) = seen.get(&mark) {
                            if effort.rank(self.cost) < nodes[j].effort.rank(self.cost) {
                                nodes[j] = next
                            }
                        } else {
                            if !self.admit() {
                                return Ok(());
                            }
                            seen.insert(mark, nodes.len());
                            nodes.push(next);
                        }
                    }
                }
            }
            first = end;
            if first == nodes.len() {
                break;
            }
        }
        self.complete = true;
        Ok(())
    }

    fn next_safe(&self, c: &Candidate) -> Option<bool> {
        self.next.map(|p| {
            c.mv.after
                .can_spawn(p, self.origin.world.h, c.mv.lock.lines > 0)
        })
    }

    pub(super) fn report(
        &self,
        target: Option<Target>,
        enumerate: bool,
        was_target: bool,
        translated: bool,
    ) -> Result<Value, String> {
        let matches = |c: &Candidate| target == Some((c.mv.cells, c.mv.lock.spin()));
        let c = self
            .best
            .values()
            .min_by_key(|c| {
                let board = &c.mv.after.board;
                let height = peak(board);
                (
                    self.next_safe(c) == Some(false),
                    !matches(c),
                    height >= 20,
                    Reverse(c.mv.lock.lines),
                    holes(board, None),
                    height,
                    c.effort.rank(self.cost),
                )
            })
            .expect("direct H prevalidated");
        let matched = matches(c);
        let reason = if matched {
            if translated { "rise" } else { "target" }
        } else if self.stop.is_some() && c.mv.path == "H" {
            "hard_drop"
        } else if was_target {
            "replan"
        } else {
            "surface"
        };
        let summary = |c: &Candidate| {
            json!({"path":c.mv.path,"cells":c.mv.cells,
            "spin":spin_name(c.mv.lock.spin()),"inputs":c.effort.inputs,"frames":c.mv.frames,
            "soft":c.effort.soft,"lines":c.mv.lock.lines,"kicks":c.mv.kicks,
            "metrics":{"inputs":c.effort.inputs,"frames":c.mv.frames,"soft":c.effort.soft},
            "next_safe":self.next_safe(c),"lock_frame":self.origin.state.frame+c.mv.frames})
        };
        let mut report = summary(c);
        report["matched"] = json!(matched);
        report["reason"] = json!(reason);
        report["nodes"] = json!(self.nodes);
        report["snapshot_bytes"] = json!(self.bytes);
        report["complete"] = json!(self.complete);
        report["stop"] = json!(match self.stop {
            Some("nodes") => "max_nodes",
            Some(other) => other,
            None if self.complete => "complete",
            None => "fast",
        });
        report["count"] = json!(self.best.len());
        report["candidates"] = json!(self.best.len());
        report["verified"] = json!(true);
        report["mode"] = json!(if self.fast { "fast" } else { "complete" });
        report["optimal"] = json!(matched && self.complete);
        report["cost"] = json!(match self.cost {
            Cost::Frames => "frames",
            Cost::Inputs => "inputs",
            Cost::Soft => "soft",
        });
        let mut trace = Vec::new();
        let mut state = self.origin.state;
        for (i, k) in c.mv.path.bytes().enumerate() {
            let last = i + 1 == c.mv.path.len();
            if self.origin.world.advance(&mut state, k) != Some(last) {
                return Err("invalid lock time during execution replay".into());
            }
            if self.trace {
                trace
                    .push(json!({"key":char::from(k),"pose":snapshot(state,k==b'S'),"locked":last}))
            }
        }
        report["locked_pose"] = snapshot(state, c.mv.path.ends_with('S'));
        if self.trace {
            report["trace"] = Value::Array(trace)
        }
        if enumerate {
            report["landings"] = Value::Array(self.best.values().map(summary).collect())
        }
        Ok(report)
    }
}

#[derive(Clone, Copy)]
struct Node {
    state: State,
    parent: usize,
    key: u8,
    effort: Effort,
}
