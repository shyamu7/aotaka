//! One bounded, reusable PC lane per native caller. A task never outlives
//! the reserved pre-search and root window. WASM and single-worker
//! callers take the same synchronous path with the same ranking.
use super::{Bag, Board, PcStep, Piece};

type Routes = Vec<Vec<PcStep>>;
type ResultSet = (Routes, Vec<super::FourLine>);

/// PCF and boundary scoring read only these public fields. Local timings,
/// garbage and kicks are rechecked in the game after retrieving the routes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PcRequest {
    board: Board,
    held: Option<Piece>,
    visible: Vec<Piece>,
    after: Bag,
    depth: usize,
    limit: usize,
    allow_dpc: bool,
    jstris180: bool,
    expectimax: bool,
    four: Option<usize>,
}

impl PcRequest {
    pub fn new(
        board: &Board,
        held: Option<Piece>,
        visible: &[Piece],
        after: Bag,
        depth: usize,
        limit: usize,
        allow_dpc: bool,
    ) -> Self {
        Self {
            board: *board,
            held,
            visible: visible.to_vec(),
            after,
            depth,
            limit,
            allow_dpc,
            jstris180: false,
            expectimax: false,
            four: None,
        }
    }

    pub fn jstris180(mut self) -> Self {
        self.jstris180 = true;
        self
    }

    pub fn expectimax(mut self, enabled: bool) -> Self {
        self.expectimax = enabled;
        self
    }
    pub fn resolve(&self, task: Option<PcTask>) -> Routes {
        self.advice(task).0
    }
    pub fn four_line(mut self, enabled: bool, samples: usize) -> Self {
        self.four = enabled.then_some(if samples == 0 { 12 } else { samples.min(5040) });
        self
    }
    pub fn advice(&self, task: Option<PcTask>) -> ResultSet {
        task.and_then(|t| t.advice(self))
            .unwrap_or_else(|| self.solve(&std::sync::atomic::AtomicBool::new(false)))
    }

    pub fn launch(&self, workers: usize) -> Option<PcTask> {
        if workers < 2 || self.limit == 0 || self.visible.len() > 7 {
            return None;
        }
        if self.four.is_none() || super::four::target(&self.board).is_none() {
            super::rectangle(&self.board, self.held, &self.visible, self.depth)?;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            native::launch(self)
        }
        #[cfg(target_arch = "wasm32")]
        {
            None
        }
    }

    pub(super) fn solve(&self, cancel: &std::sync::atomic::AtomicBool) -> ResultSet {
        let solve = if self.jstris180 {
            super::boundary::solve
        } else {
            super::chain::solve
        };
        let mut routes = solve(
            &self.board,
            self.held,
            &self.visible,
            self.after,
            self.depth,
            if self.expectimax {
                super::MAX_PC_ROUTES
            } else {
                self.limit
            },
            self.allow_dpc,
            cancel,
        );
        if self.expectimax {
            super::expectimax::rank(
                &mut routes,
                &self.visible,
                self.after,
                self.jstris180,
                cancel,
            );
            routes.truncate(self.limit);
        }
        let plans = if let Some(samples) = self.four
            && self.limit > 0
            && routes.is_empty()
        {
            super::four::plan(
                &self.board,
                self.held,
                &self.visible,
                self.after,
                super::four::Options {
                    samples,
                    dpc: self.allow_dpc,
                    table: self.jstris180,
                },
                cancel,
            )
        } else {
            vec![]
        };
        (routes, plans)
    }
}

#[cfg(target_arch = "wasm32")]
pub enum PcTask {}
#[cfg(target_arch = "wasm32")]
impl PcTask {
    pub fn take(self, current: &PcRequest) -> Option<Routes> {
        self.advice(current).map(|r| r.0)
    }
    fn advice(self, _current: &PcRequest) -> Option<ResultSet> {
        match self {}
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub use native::PcTask;

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use super::{PcRequest, ResultSet, Routes};
    use std::{
        cell::RefCell,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::{Receiver, SyncSender, sync_channel},
        },
        thread,
    };

    struct Job {
        request: PcRequest,
        cancel: Arc<AtomicBool>,
        reply: SyncSender<ResultSet>,
    }
    thread_local! {
        static LANE: RefCell<Option<SyncSender<Job>>> = const { RefCell::new(None) };
    }
    fn lane() -> Option<SyncSender<Job>> {
        let (tx, rx) = sync_channel::<Job>(1);
        thread::Builder::new()
            .name("aotaka-pc".into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let result = job.request.solve(&job.cancel);
                    let _ = job.reply.send(result);
                }
            })
            .ok()?;
        Some(tx)
    }

    pub struct PcTask {
        request: PcRequest,
        cancel: Arc<AtomicBool>,
        reply: Option<Receiver<ResultSet>>,
    }
    impl PcTask {
        /// A changed preview, bag or permission discards the whole reply.
        pub fn take(self, current: &PcRequest) -> Option<Routes> {
            self.advice(current).map(|r| r.0)
        }
        pub(super) fn advice(mut self, current: &PcRequest) -> Option<ResultSet> {
            if self.request != *current {
                return None;
            }
            self.reply.take()?.recv().ok()
        }
    }
    impl Drop for PcTask {
        fn drop(&mut self) {
            if let Some(reply) = self.reply.take() {
                self.cancel.store(true, Ordering::Relaxed);
                // PCF can stop only between combinations. Reclaim the slot
                // before the caller schedules its regular beam workers.
                let _ = reply.recv();
            }
        }
    }
    pub(super) fn launch(request: &PcRequest) -> Option<PcTask> {
        let cancel = Arc::new(AtomicBool::new(false));
        let (reply, rx) = sync_channel(1);
        let job = Job {
            request: request.clone(),
            cancel: cancel.clone(),
            reply,
        };
        LANE.with(|slot| {
            let mut tx = slot.borrow_mut();
            if tx.is_none() {
                *tx = lane();
            }
            match tx.as_ref()?.try_send(job) {
                Ok(()) => Some(PcTask {
                    request: request.clone(),
                    cancel,
                    reply: Some(rx),
                }),
                Err(std::sync::mpsc::TrySendError::Disconnected(_)) => {
                    *tx = None;
                    None
                }
                Err(std::sync::mpsc::TrySendError::Full(_)) => None,
            }
        })
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use Piece::*;
    #[test]
    fn one_extra_lane_requires_permission_and_discards_stale_requests() {
        let board = Board([3, 0, 1, 1, 1, 1, 0, 3, 0, 3]);
        let q = [L, J, O, T, I, J];
        let bag = Bag::remaining(&[I, O, T, S, Z, L]);
        let request = PcRequest::new(&board, Some(J), &q, bag, 5, 8, true);
        assert!(request.launch(1).is_none());
        let task = request.launch(2).unwrap();
        let expected = super::super::chain_pc_routes(&board, Some(J), &q, bag, 5, 8, true);
        assert!(!expected.is_empty());
        assert_eq!(task.take(&request).unwrap(), expected);
        let mut changed = request.clone();
        changed.visible.swap(1, 2);
        assert!(request.launch(2).unwrap().take(&changed).is_none());
        let j = request.clone().jstris180();
        assert!(request.launch(2).unwrap().take(&j).is_none());
        drop(request.launch(2).unwrap());
        let expected = super::super::jstris_chain_pc_routes(&board, Some(J), &q, bag, 5, 8, true);
        assert_eq!(j.launch(2).unwrap().take(&j).unwrap(), expected);
    }
}
