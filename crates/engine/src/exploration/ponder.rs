//! A local seat lends its graph to one bounded job between two calls.
//! The job may use a predicted successor only after the host publishes a
//! move. The host must separately confirm the action and the public state.
use super::*;

pub struct Thinker<D: Domain> {
    session: Session<D>,
    seed: Option<Request<D>>,
    previous: Option<Value>,
    #[cfg(not(target_arch = "wasm32"))]
    lane: Option<native::Lane<D>>,
}

impl<D: Domain> Default for Thinker<D> {
    fn default() -> Self {
        Self {
            session: Session::default(),
            seed: None,
            previous: None,
            #[cfg(not(target_arch = "wasm32"))]
            lane: None,
        }
    }
}
impl<D: Domain> Thinker<D> {
    pub fn reset(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(lane) = &mut self.lane {
            lane.cancel();
        }
        self.seed = None;
        self.previous = None;
        self.session.reset();
    }

    pub fn confirm(&mut self, command: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(active) = self.lane.as_mut().and_then(|l| l.active.as_mut()) {
            if active.command == command {
                active.confirmed = true;
            } else {
                self.reset();
            }
            return;
        }
        self.session.confirm(command);
    }

    /// Until this job completes these lanes aren't available to the other seat.
    pub fn reserved(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = self.lane.as_ref().and_then(|l| l.active.as_ref())
            && f.generation.load(Ordering::Acquire) == 0
        {
            return f.workers;
        }
        0
    }

    /// Called before launching any PC or beam task for the next observation.
    pub fn pause(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(lane) = &mut self.lane
            && let Some(flight) = lane.active.take()
        {
            let interrupted = flight.generation.swap(1, Ordering::AcqRel) == 0;
            if let Ok((mut session, advice)) = lane.reply.recv()
                && flight.confirmed
            {
                // Prediction is never an input command. Re-enter through
                // Expected::accepts, including the new bag and context key.
                session.pending.clear();
                session.book.chosen = None;
                session.confirmed = Some(flight.expected);
                self.session = session;
                self.previous = Some(json!({
                    "expansions":advice.expansions,"limit":advice.report["limit"],
                    "stop":advice.report["stop"], "interrupted":interrupted,
                    "confirmed":true,"backups":advice.report["dag"]["backups"],
                    "peak_lanes":advice.report["dag"]["peak_lanes"]
                }));
            }
        }
    }

    pub fn search(&mut self, request: Request<D>) -> Advice
    where
        D: Clone,
    {
        self.pause();
        self.seed = request.settings.ponder.then(|| request.clone());
        let mut advice = self.session.search(request);
        if self.seed.is_some() {
            let mut previous = self.previous.take();
            if let Some(p) = &mut previous {
                p["reused"] = json!(advice.report["rerooted"] == true);
                p["carried"] = advice.report["dag"]["carried"].clone();
            }
            advice.report["ponder"] = json!({"status":"idle","previous":previous});
        }
        advice
    }

    /// Launch only AFTER primary and PC tasks finish. Workers includes the
    /// caller, which stays with the host and does not participate in this job.
    pub fn start(&mut self, command: &str, workers: usize, report: &mut Value) {
        let Some(seed) = self.seed.take() else { return };
        let previous = report["ponder"]["previous"].take();
        let mut state = json!({"previous":previous, "workers":0,"limit":0});
        state["status"] = json!(if seed.max_expansions != 0 || seed.budget_us != 0 {
            "budget"
        } else if workers < 2 {
            "single_worker"
        } else {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.dispatch(seed, command, workers, &mut state)
            }
            #[cfg(target_arch = "wasm32")]
            {
                let _ = command;
                "unavailable"
            }
        });
        report["ponder"] = state;
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn dispatch(
        &mut self,
        mut req: Request<D>,
        command: &str,
        workers: usize,
        state: &mut Value,
    ) -> &'static str {
        let key = Key::new(req.game.key(&req.root), &req.visible);
        let Some(row) = self.session.graph.get(&key) else {
            return "no_edge";
        };
        let Some(edge) = row.iter().find(|e| e.command == command) else {
            return "no_edge";
        };
        req.root = edge.state.clone();
        req.visible.drain(..edge.consumed);
        // The next action's two-piece key must already be fully public.
        if req.visible.len() < 2 {
            return "no_preview";
        }
        if self.lane.is_none() {
            self.lane = native::Lane::new();
        }
        let Some(lane) = &mut self.lane else {
            return "unavailable";
        };
        let generation = Arc::new(AtomicU64::new(0));
        req.workers = (workers - 1).min(8);
        let flight = native::Flight {
            generation: generation.clone(),
            command: command.to_owned(),
            confirmed: false,
            workers: req.workers,
            expected: Expected {
                key: req.game.key(&req.root),
                known: req.visible.clone(),
                bag: req.bag,
            },
        };
        let mut limit = req.settings.ponder_expansions.min(req.settings.capacity);
        if req.pressure && req.settings.adaptive {
            limit = limit.div_ceil(2);
        }
        let session = std::mem::take(&mut self.session);
        let job = native::Job {
            session,
            req,
            generation,
            command: command.to_owned(),
        };
        if let Err(error) = lane.tx.as_ref().unwrap().send(job) {
            self.session = error.0.session;
            self.lane = None;
            return "unavailable";
        }
        state["limit"] = json!(limit);
        state["workers"] = json!(flight.workers);
        lane.active = Some(flight);
        "started"
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::*;
    use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
    use std::thread::{Builder, JoinHandle};
    pub(super) struct Job<D: Domain> {
        pub session: Session<D>,
        pub req: Request<D>,
        pub generation: Arc<AtomicU64>,
        pub command: String,
    }
    pub(super) struct Flight {
        pub generation: Arc<AtomicU64>,
        pub workers: usize,
        pub expected: Expected,
        pub command: String,
        pub confirmed: bool,
    }
    pub(super) struct Lane<D: Domain> {
        pub active: Option<Flight>,
        pub tx: Option<SyncSender<Job<D>>>,
        pub reply: Receiver<(Session<D>, Advice)>,
        worker: Option<JoinHandle<()>>,
    }
    impl<D: Domain> Lane<D> {
        pub fn new() -> Option<Self> {
            let (tx, rx) = sync_channel::<Job<D>>(1);
            let (send, reply) = sync_channel(1);
            let worker = Builder::new()
                .name("aotaka-ponder".into())
                .spawn(move || {
                    while let Ok(Job {
                        mut session,
                        req,
                        generation,
                        command,
                    }) = rx.recv()
                    {
                        session.confirm(&command);
                        let advice = session.run(req, Some((generation.clone(), 0)), None);
                        generation.store(2, Ordering::Release);
                        if send.send((session, advice)).is_err() {
                            break;
                        }
                    }
                })
                .ok()?;
            Some(Self {
                active: None,
                tx: Some(tx),
                reply,
                worker: Some(worker),
            })
        }
        pub fn cancel(&mut self) {
            if let Some(active) = self.active.take() {
                active.generation.store(1, Ordering::Release);
                let _ = self.reply.recv();
            }
        }
    }
    impl<D: Domain> Drop for Lane<D> {
        fn drop(&mut self) {
            self.cancel();
            drop(self.tx.take());
            if let Some(worker) = self.worker.take() {
                let _ = worker.join();
            }
        }
    }
}
