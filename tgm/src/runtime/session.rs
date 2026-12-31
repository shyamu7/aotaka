//! Strict delivery at a lock boundary. The adapter owns the observations.
mod replan;
use super::{Observation, Outcome, QueuedRelease, prepare_with_reserve, same_keys};
use crate::{Block, ButtonFrame, Config, Suggestion};
use std::time::Instant;
impl super::Pending {
    // A positive entry starts with a neutral lead. With no entry, validate
    // the first active edge against the sampled lock keys instead.
    fn can_start(&self) -> bool {
        self.state.entry > 0
            || self
                .plan
                .choice
                .action
                .path
                .inputs
                .first()
                .is_some_and(|&key| self.state.physics().accepts_first(&self.held, key))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BatchId {
    pub session: u64,
    pub serial: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Queue {
    /// Confirmed drained or cancelled, including any old release.
    Empty,
    /// Whole batch accepted, identified by its planning sample in this session.
    Accepted(BatchId),
}

#[derive(Clone, Copy)]
pub struct Sample<'a> {
    pub observation: Observation<'a>,
    pub session: u64,
    /// Strictly increasing capture number, including rechecks on the same frame.
    pub serial: u64,
    pub frame: u32,
    /// Advance on any input outside the expected schedule, even down-up-down.
    pub history_epoch: u64,
    pub queue: Queue,
}

/// The session keeps the receipt private until the next queue confirmation.
#[derive(Debug)]
pub struct Batch {
    pub id: BatchId,
    pub choice: Suggestion,
    pub frames: Vec<ButtonFrame>,
    pub queued_release: bool,
    /// Original, rejected lock for diagnostics only. Never execute it.
    pub replaced: Option<crate::Lock>,
}

struct Previous {
    batch: BatchId,
    history_epoch: u64,
    preview: Vec<Block>,
    prediction: QueuedRelease,
    queued: bool,
}
impl Previous {
    fn matches(&self, id: BatchId, start: Sample<'_>) -> bool {
        let obs = start.observation;
        self.batch == id
            && self.history_epoch == start.history_epoch
            && obs.visible.starts_with(&self.preview)
            && *obs.state == self.prediction.next
            && same_keys(&self.prediction.held, obs.held)
    }
}

/// Keep one owner for the whole game, including retries. Never reuse a session id.
/// A failure consumes the previous receipt. Cancel external inputs and collect a
/// new reliable boundary before retrying. Never infer an empty queue from silence.
pub struct DeliverySession {
    id: u64,
    latest: Option<u64>,
    frame: u32,
    epoch: u64,
    sent: Option<(u32, u32)>,
    previous: Option<Previous>,
    search_reserve_us: u64,
    replan: bool,
    expired: Option<Suggestion>,
}

impl DeliverySession {
    pub fn new(id: u64) -> Self {
        Self {
            id,
            latest: None,
            frame: 0,
            epoch: 0,
            sent: None,
            previous: None,
            search_reserve_us: 0,
            replan: false,
            expired: None,
        }
    }

    /// Opt in to searching a new route before refresh on a zero-ARE edge conflict.
    pub fn with_replan(id: u64) -> Self {
        Self {
            replan: true,
            ..Self::new(id)
        }
    }

    /// Leave this many microseconds for verification or a second attempt.
    /// This never extends the send deadline or changes transport frames.
    pub fn with_search_reserve_us(mut self, us: u64) -> Self {
        self.search_reserve_us = us;
        self
    }

    fn observe(&mut self, s: Sample<'_>) -> bool {
        if s.session != self.id || self.latest.is_some_and(|n| s.serial <= n) {
            return false;
        }
        self.latest = Some(s.serial);
        let advanced = s.frame >= self.frame && s.history_epoch >= self.epoch;
        self.epoch = self.epoch.max(s.history_epoch);
        self.frame = self.frame.max(s.frame);
        advanced
            && Some(s.frame)
                == s.observation
                    .state
                    .frames
                    .checked_add(s.observation.state.roll)
            && self
                .sent
                .is_none_or(|(frame, locks)| s.frame > frame && s.observation.state.locks > locks)
    }

    /// Offline diagnostic for the last NoAction only. Never enqueue this proposal.
    pub fn take_expired(&mut self) -> Option<Suggestion> {
        self.expired.take()
    }

    fn prepare_batch(
        &mut self,
        obs: Observation<'_>,
        cfg: Config,
        deadline: Instant,
        reserve: u32,
    ) -> Result<Outcome<(super::Pending, Option<crate::Lock>)>, String> {
        let started = Instant::now();
        let mut pending = match prepare_with_reserve(
            obs,
            cfg,
            deadline,
            self.search_reserve_us,
            &mut self.expired,
        )? {
            Outcome::Ready(p) => p,
            Outcome::Late => return Ok(Outcome::Late),
            Outcome::NoAction => return Ok(Outcome::NoAction),
        };
        if pending.can_start() {
            return Ok(Outcome::Ready((pending, None)));
        }
        if !self.replan {
            return Ok(Outcome::NoAction);
        }
        let original = pending.plan.choice.event.lock;
        Ok(match pending.reroute(cfg, started, reserve)? {
            Outcome::Ready(()) => Outcome::Ready((pending, Some(original))),
            Outcome::Late => Outcome::Late,
            Outcome::NoAction => Outcome::NoAction,
        })
    }

    /// Pass None for missing or unreliable evidence, including incomplete
    /// history. Refresh after planning, before releasing any samples. The
    /// session and planning serial identify the batch if and only if this returns Ready.
    pub fn deliver<'a>(
        &mut self,
        source: Option<Sample<'_>>,
        cfg: Config,
        deadline: Instant,
        reserve: u32,
        refresh: impl FnOnce() -> Option<Sample<'a>>,
    ) -> Result<Outcome<Batch>, String> {
        self.expired = None;
        let previous = self.previous.take();
        let Some(start) = source.filter(|s| self.observe(*s)) else {
            return Ok(Outcome::NoAction);
        };
        let obs = start.observation;
        obs.state.validate()?;
        crate::Controls::first_change_frame(obs.held, &[])?;
        let receipt = match (previous, start.queue) {
            (None, Queue::Empty) => None,
            (Some(p), Queue::Accepted(id)) if p.matches(id, start) => {
                p.queued.then_some(p.prediction)
            }
            _ => return Ok(Outcome::NoAction),
        };
        let (pending, replaced) = match self.prepare_batch(obs, cfg, deadline, reserve)? {
            Outcome::Ready(pair) => pair,
            Outcome::Late => return Ok(Outcome::Late),
            Outcome::NoAction => return Ok(Outcome::NoAction),
        };
        let Some(end) = refresh().filter(|s| self.observe(*s)) else {
            return Ok(Outcome::NoAction);
        };
        if end.history_epoch != start.history_epoch || end.queue != start.queue {
            return Ok(Outcome::NoAction);
        }
        let Some(sent) = pending.verify_batch(end.observation, end.frame, reserve, receipt)? else {
            return Ok(if Instant::now() >= deadline {
                Outcome::Late
            } else {
                Outcome::NoAction
            });
        };
        let queued_release = sent.queued;
        let id = BatchId {
            session: self.id,
            serial: start.serial,
        };
        let previous = Previous {
            batch: id,
            history_epoch: start.history_epoch,
            preview: obs.visible[sent.choice.event.consumed as usize..].to_vec(),
            prediction: sent.prediction,
            queued: sent.queued,
        };
        if Instant::now() >= deadline {
            return Ok(Outcome::Late);
        }
        self.sent = Some((start.frame, obs.state.locks));
        self.previous = Some(previous);
        Ok(Outcome::Ready(Batch {
            id,
            choice: sent.choice,
            frames: sent.frames,
            queued_release,
            replaced,
        }))
    }
}
