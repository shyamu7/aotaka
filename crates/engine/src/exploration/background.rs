use super::*;
use std::sync::{Condvar, Mutex};
use std::thread::{Builder, JoinHandle};

struct Mail<D: Domain> {
    job: Option<Request<D>>,
    ready: Option<Advice>,
    confirm: Option<String>,
    closed: bool,
}
struct Shared<D: Domain> {
    generation: Arc<AtomicU64>,
    mail: Mutex<Mail<D>>,
    wake: Condvar,
}
/// One outstanding request per seat. Both submission and cancellation
/// invalidate the previous publication before releasing the mailbox.
pub struct Background<D: Domain> {
    shared: Arc<Shared<D>>,
    worker: Option<JoinHandle<()>>,
}
impl<D: Domain> Default for Background<D> {
    fn default() -> Self {
        Self {
            worker: None,
            shared: Arc::new(Shared {
                generation: Arc::new(AtomicU64::new(0)),
                wake: Condvar::new(),
                mail: Mutex::new(Mail {
                    job: None,
                    ready: None,
                    confirm: None,
                    closed: false,
                }),
            }),
        }
    }
}
impl<D: Domain> Background<D> {
    pub fn submit(&mut self, req: Request<D>) {
        if self.worker.is_none() {
            let shared = self.shared.clone();
            self.worker = Builder::new()
                .name("aotaka-exploration".into())
                .spawn(move || serve(shared))
                .ok();
        }
        let mut m = self.shared.mail.lock().unwrap();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        m.ready = None;
        m.job = Some(req);
        self.shared.wake.notify_one();
    }
    pub fn latest(&self) -> Option<Advice> {
        self.shared.mail.lock().unwrap().ready.clone()
    }
    pub fn confirm(&mut self, command: &str) {
        let mut m = self.shared.mail.lock().unwrap();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        m.job = None;
        m.confirm = m.ready.take().map(|_| command.to_owned());
    }
    pub fn cancel(&mut self) {
        let mut m = self.shared.mail.lock().unwrap();
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        m.job = None;
        m.ready = None;
        m.confirm = None;
    }
}
impl<D: Domain> Drop for Background<D> {
    fn drop(&mut self) {
        self.cancel();
        self.shared.mail.lock().unwrap().closed = true;
        self.shared.wake.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn serve<D: Domain>(shared: Arc<Shared<D>>) {
    let mut session = Session::default();
    loop {
        let mut m = shared.mail.lock().unwrap();
        while !m.closed && m.job.is_none() {
            m = shared.wake.wait(m).unwrap()
        }
        if m.closed {
            return;
        }
        let id = shared.generation.load(Ordering::Acquire);
        let req = m.job.take().unwrap();
        let command = m.confirm.take();
        drop(m);
        if let Some(c) = command {
            session.confirm(&c)
        } else {
            session.reset()
        }
        let ponder = req.settings.ponder;
        let unlimited = req.budget_us == 0 && req.max_expansions == 0;
        let publish = |mut partial: Advice| {
            if ponder {
                partial.report["ponder"] = json!({"status": if unlimited {"thinking"} else {"budget"},
                    "expansions": partial.report["completed"], "limit":partial.expansions});
            }
            let mut m = shared.mail.lock().unwrap();
            if shared.generation.load(Ordering::Acquire) == id {
                m.ready = Some(partial);
            }
        };
        let result = session.run(req, Some((shared.generation.clone(), id)), Some(&publish));
        let mut m = shared.mail.lock().unwrap();
        if shared.generation.load(Ordering::Acquire) == id {
            m.ready = Some(result)
        }
    }
}
