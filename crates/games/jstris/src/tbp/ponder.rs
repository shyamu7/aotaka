//! One long-lived worker for this native TBP connection. The protocol loop
//! never waits for a search to finish before reading play/stop/quit.
use super::*;
use crate::search::tree::Tree;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

struct Job {
    id: u64,
    me: View,
    enemy: Option<View>,
    offset: Option<u32>,
    locks: usize,
    deadline: Instant,
}
#[derive(Clone)]
pub(super) struct Answer {
    id: u64,
    pub action: String,
    pub nodes: usize,
    pub depth: usize,
    pub visits: usize,
    pub threat: [u8; 3],
}

pub(super) struct Worker {
    tx: Option<mpsc::Sender<Job>>,
    thread: Option<thread::JoinHandle<()>>,
    version: Arc<AtomicU64>,
    result: Arc<Mutex<Option<Answer>>>,
}
impl Worker {
    pub fn new(weights: crate::Weights, threads: usize) -> io::Result<Self> {
        let (tx, rx) = mpsc::channel::<Job>();
        let version = Arc::new(AtomicU64::new(0));
        let result = Arc::new(Mutex::new(None));
        let latest = version.clone();
        let mailbox = result.clone();
        let pool = if threads > 1 {
            Some(
                rayon::ThreadPoolBuilder::new()
                    .num_threads(threads)
                    .build()
                    .map_err(io::Error::other)?,
            )
        } else {
            None
        };
        let handle = thread::Builder::new()
            .name("tbp-ponder".into())
            .spawn(move || {
                let run = move || {
                    let mut plan = Planner::new(Style::Nnue, weights);
                    while let Ok(job) = rx.recv() {
                        let current = || latest.load(Ordering::Acquire) == job.id;
                        if !current() || Instant::now() >= job.deadline {
                            continue;
                        }
                        plan.turns = job.locks;
                        let warmup = job.deadline.min(Instant::now() + Duration::from_millis(8));
                        let Ok(seed) = plan.choose(job.me.clone(), job.enemy.clone(), Some(warmup))
                        else {
                            continue;
                        };
                        if !current() {
                            continue;
                        }
                        let publish = |action, visits, threat| {
                            *mailbox.lock().unwrap() = Some(Answer {
                                id: job.id,
                                action,
                                nodes: plan.info.0,
                                depth: plan.info.1,
                                visits,
                                threat,
                            });
                        };
                        publish(seed.clone(), 0, [0; 3]);
                        if Instant::now() >= job.deadline {
                            continue;
                        }
                        let mut tree =
                            Tree::new(&job.me, job.enemy.as_ref(), job.offset, &seed, weights);
                        while current() && Instant::now() < job.deadline {
                            tree.step();
                            if tree.count.is_multiple_of(32) {
                                publish(
                                    tree.answer().unwrap_or_else(|| seed.clone()),
                                    tree.count,
                                    tree.threat,
                                );
                            }
                        }
                        if current() {
                            publish(tree.answer().unwrap_or(seed), tree.count, tree.threat);
                        }
                    }
                };
                if let Some(pool) = pool {
                    pool.install(run);
                } else {
                    run();
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            thread: Some(handle),
            version,
            result,
        })
    }
    pub fn cancel(&self) {
        self.version.fetch_add(1, Ordering::AcqRel);
    }
    pub fn submit(&self, me: View, enemy: Option<View>, offset: Option<u32>, locks: usize) {
        self.cancel();
        let id = self.version.load(Ordering::Acquire);
        let deadline = Instant::now() + me.cadence.ponder_budget();
        let _ = self.tx.as_ref().unwrap().send(Job {
            id,
            me,
            enemy,
            offset,
            locks,
            deadline,
        });
    }
    pub fn latest(&self) -> Option<Answer> {
        let answer = self.result.lock().unwrap();
        answer
            .as_ref()
            .filter(|v| v.id == self.version.load(Ordering::Acquire))
            .cloned()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
        self.tx.take();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}
