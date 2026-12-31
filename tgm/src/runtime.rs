//! One decision per lock boundary. The caller owns actual sampling and delivery.
mod session;
mod tracking;
use crate::{Block, Button, ButtonFrame, Config, Controls, Position, Suggestion, suggest};
pub use session::{Batch, BatchId, DeliverySession, Queue, Sample};
use std::time::Instant;
pub use tracking::Tracking;

#[derive(Clone, Copy)]
pub struct Observation<'a> {
    pub state: &'a Position,
    pub visible: &'a [Block],
    pub held: &'a [Button],
}

#[derive(Debug)]
pub struct Plan {
    pub choice: Suggestion,
    pub schedule: Vec<ButtonFrame>,
    pub first_change: Option<u32>,
}

#[derive(Debug)]
pub enum Outcome<T = Plan> {
    Ready(T),
    Late,
    NoAction,
}

/// A single delivery attempt tied to the lock boundary that produced it.
/// The schedule stays private until the final check.
#[derive(Debug)]
pub struct Pending {
    state: Box<Position>,
    visible: Vec<Block>,
    held: Vec<Button>,
    deadline: Instant,
    plan: Plan,
}

/// Like plan, but retain the source observation and the local send deadline.
pub fn prepare(
    obs: Observation<'_>,
    cfg: Config,
    deadline: Instant,
) -> Result<Outcome<Pending>, String> {
    prepare_with_reserve(obs, cfg, deadline, 0, &mut None)
}

/// Stop searching early, retaining the original hard check for release.
fn prepare_with_reserve(
    obs: Observation<'_>,
    cfg: Config,
    deadline: Instant,
    search_reserve_us: u64,
    expired: &mut Option<Suggestion>,
) -> Result<Outcome<Pending>, String> {
    let result = plan_recording_expiry(
        obs,
        cfg,
        search_reserve_us,
        || remaining_us(deadline),
        expired,
    )?;
    Ok(match result {
        Outcome::Ready(plan) => Outcome::Ready(Pending {
            state: Box::new(obs.state.clone()),
            visible: obs.visible.to_vec(),
            held: obs.held.to_vec(),
            deadline,
            plan,
        }),
        Outcome::Late => Outcome::Late,
        Outcome::NoAction => Outcome::NoAction,
    })
}

impl Pending {
    /// Re-sample the same lock boundary. now is the last processed game frame,
    /// reserve is transport time in frames. Discard on any failure, including
    /// a change in session or intervening input history known to the caller.
    ///
    /// ```compile_fail,E0382
    /// use tgm::runtime::{Observation, Pending};
    /// fn retry(p: Pending, obs: Observation<'_>) {
    ///     let _ = p.release(obs, 50, 1);
    ///     let _ = p.release(obs, 51, 0); // first attempt consumed p
    /// }
    /// ```
    pub fn release(
        self,
        current: Observation<'_>,
        now: u32,
        reserve: u32,
    ) -> Result<Option<Vec<ButtonFrame>>, String> {
        Ok(self
            .checked(current, now, reserve, None)?
            .map(|(plan, _)| plan.schedule))
    }
}

/// A verified action and the absolute samples to enqueue. Retain the receipt
/// only if the transport has accepted the whole batch, including its tail.
#[derive(Debug)]
pub struct Dispatch {
    pub choice: Suggestion,
    pub frames: Vec<ButtonFrame>,
    pub tail: Option<QueuedRelease>,
}

/// One neutral sample after a predicted lock. Never reuse after desync.
#[derive(Debug)]
pub struct QueuedRelease {
    next: Position,
    held: Vec<Button>,
}

struct Verified {
    choice: Suggestion,
    frames: Vec<ButtonFrame>,
    prediction: QueuedRelease,
    queued: bool,
}

fn same_keys(expected: &[Button], current: &[Button]) -> bool {
    // Both inputs have already passed the sample validator.
    expected.len() == current.len() && current.iter().all(|key| expected.contains(key))
}

impl Pending {
    /// Accept only a confirmed first entry sample from the preceding dispatch.
    /// The observation is still the lock boundary, before that sample executes.
    pub fn dispatch(
        self,
        current: Observation<'_>,
        now: u32,
        reserve: u32,
        previous: Option<QueuedRelease>,
    ) -> Result<Option<Dispatch>, String> {
        Ok(self
            .verify_batch(current, now, reserve, previous)?
            .map(|v| Dispatch {
                choice: v.choice,
                frames: v.frames,
                tail: v.queued.then_some(v.prediction),
            }))
    }

    fn verify_batch(
        self,
        current: Observation<'_>,
        now: u32,
        reserve: u32,
        previous: Option<QueuedRelease>,
    ) -> Result<Option<Verified>, String> {
        let Some((plan, deadline)) = self.checked(current, now, reserve, previous)? else {
            return Ok(None);
        };
        let (next, event) = current.state.play(current.visible, &plan.choice.action)?;
        if event != plan.choice.event || event.expired {
            return Err("dispatch prediction mismatch".into());
        }
        let mut frames = plan.schedule;
        let last = frames.last().ok_or("missing lock sample")?;
        if last.frame != next.clock() {
            return Err("wrong dispatch lock time".into());
        }
        let held = last.down.clone();
        let queued = next.entry > 0 && !next.phase.terminal() && !next.expires_before_spawn();
        if queued {
            frames.push(ButtonFrame {
                frame: next.clock() + 1,
                down: Vec::new(),
            });
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        Ok(Some(Verified {
            choice: plan.choice,
            frames,
            prediction: QueuedRelease { next, held },
            queued,
        }))
    }

    fn checked(
        self,
        current: Observation<'_>,
        now: u32,
        reserve: u32,
        previous: Option<QueuedRelease>,
    ) -> Result<Option<(Plan, Instant)>, String> {
        if current.state != self.state.as_ref()
            || current.visible != self.visible
            || now < self.state.clock()
        {
            return Ok(None);
        }
        Controls::first_change_frame(current.held, &[])?;
        if !same_keys(&self.held, current.held) {
            return Ok(None);
        }
        let mut plan = self.plan;
        let initial = if let Some(prior) = previous {
            if prior.next != *current.state
                || !same_keys(&prior.held, current.held)
                || now != prior.next.clock()
                || !plan.schedule[0].down.is_empty()
            {
                return Ok(None);
            }
            plan.schedule.remove(0);
            &[][..]
        } else {
            current.held
        };
        if !Controls::can_deliver(initial, &plan.schedule, now, reserve)? {
            return Ok(None);
        }
        plan.schedule.retain(|sample| sample.frame > now);
        if plan.schedule.is_empty() || Instant::now() >= self.deadline {
            return Ok(None);
        }
        Ok(Some((plan, self.deadline)))
    }
}

/// The window starts at the observation and ends before transport. The caller
/// must reserve transfer time and recheck the game clock before applying keys.
pub fn plan(obs: Observation<'_>, cfg: Config, deadline: Instant) -> Result<Outcome, String> {
    plan_with_clock(obs, cfg, 0, || remaining_us(deadline))
}

fn remaining_us(deadline: Instant) -> u64 {
    deadline
        .checked_duration_since(Instant::now())
        .map_or(0, |d| d.as_micros().min(u64::MAX as u128) as u64)
}

fn plan_with_clock(
    obs: Observation<'_>,
    cfg: Config,
    search_reserve_us: u64,
    remaining: impl Fn() -> u64,
) -> Result<Outcome, String> {
    plan_recording_expiry(obs, cfg, search_reserve_us, remaining, &mut None)
}

fn plan_recording_expiry(
    obs: Observation<'_>,
    mut cfg: Config,
    search_reserve_us: u64,
    remaining: impl Fn() -> u64,
    expired: &mut Option<Suggestion>,
) -> Result<Outcome, String> {
    let available = remaining();
    if available <= search_reserve_us {
        return Ok(Outcome::Late);
    }
    if cfg.budget_us == 0 || cfg.budget_us > available {
        cfg.budget_us = available;
    }
    let candidate = if search_reserve_us == 0 {
        suggest(obs.state, obs.visible, cfg)
    } else {
        // Include validation in the budget and never reset the caller's clock.
        let cutoff = search_reserve_us.max(available - cfg.budget_us);
        crate::search::suggest_until(obs.state, obs.visible, cfg, || remaining() <= cutoff)
    };
    if remaining() == 0 {
        return Ok(Outcome::Late);
    }
    let Some(choice) = candidate? else {
        return Ok(Outcome::NoAction);
    };
    let schedule = obs.state.button_schedule(obs.visible, &choice.action)?;
    let Some(first) = schedule.first() else {
        if remaining() == 0 {
            return Ok(Outcome::Late);
        }
        if choice.event.expired && choice.event.consumed == 0 {
            *expired = Some(choice);
        }
        return Ok(Outcome::NoAction);
    };
    if first.frame != obs.state.clock() + 1 {
        return Err("schedule does not follow observation".into());
    }
    let first_change = Controls::first_change_frame(obs.held, &schedule)?;
    if remaining() == 0 {
        return Ok(Outcome::Late);
    }
    Ok(Outcome::Ready(Plan {
        choice,
        schedule,
        first_change,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Mode, Piece, Style};
    use std::cell::Cell;

    fn boundary() -> Position {
        let mut state = Position::new(Mode::Shirase, Style::Ars, 300);
        state.controls = Some(Controls {
            lead: 4,
            ..Controls::default()
        });
        state.entry = 6;
        state.frames = 50;
        state
    }

    fn pending(obs: Observation<'_>) -> Pending {
        let deadline = Instant::now() + std::time::Duration::from_secs(30);
        let cfg = Config {
            depth: 1,
            ..Config::default()
        };
        let Outcome::Ready(pending) = prepare(obs, cfg, deadline).unwrap() else {
            panic!("expected a pending schedule")
        };
        pending
    }

    #[test]
    fn release_requires_the_original_boundary_and_all_visible_slots() {
        let state = boundary();
        let obs = Observation {
            state: &state,
            visible: &[Piece::I.into(), Piece::T.into()],
            held: &[],
        };
        let mut changed = state.clone();
        changed.locks += 1;
        for current in [
            Observation {
                state: &changed,
                ..obs
            },
            Observation {
                visible: &[Piece::I.into(), Piece::L.into()],
                ..obs
            },
            Observation {
                visible: &obs.visible[..1],
                ..obs
            },
            Observation {
                held: &[Button::Left],
                ..obs
            },
        ] {
            assert!(pending(obs).release(current, 50, 0).unwrap().is_none());
        }
        let invalid = Observation {
            held: &[Button::Left, Button::Left],
            ..obs
        };
        assert!(pending(obs).release(invalid, 50, 0).is_err());
    }

    #[test]
    fn binding_identity_matters_but_sample_order_does_not() {
        let state = boundary();
        let obs = Observation {
            state: &state,
            visible: &[Piece::T.into()],
            held: &[Button::Left, Button::Cw1],
        };
        let swapped = Observation {
            held: &[Button::Left, Button::Cw2],
            ..obs
        };
        assert!(pending(obs).release(swapped, 50, 0).unwrap().is_none());
        let released = Observation { held: &[], ..obs };
        assert!(pending(obs).release(released, 50, 0).unwrap().is_none());
        let reordered = Observation {
            held: &[Button::Cw1, Button::Left],
            ..obs
        };
        assert!(pending(obs).release(reordered, 50, 0).unwrap().is_some());
    }

    #[test]
    fn release_checks_both_clocks_and_only_returns_future_frames() {
        let state = boundary();
        let obs = Observation {
            state: &state,
            visible: &[Piece::T.into()],
            held: &[],
        };
        let ready = pending(obs);
        let change = ready.plan.first_change.unwrap();
        assert!(change >= 55);
        let future = ready.release(obs, 51, change - 52).unwrap().unwrap();
        assert_eq!(future[0].frame, 52);
        for (now, reserve) in [
            (49, 0),
            (51, change - 51),
            (change, 0),
            (change + 1, 0),
            (51, u32::MAX),
        ] {
            assert!(pending(obs).release(obs, now, reserve).unwrap().is_none());
        }
        let mut expired = pending(obs);
        expired.deadline = Instant::now();
        assert!(expired.release(obs, 50, 0).unwrap().is_none());
    }

    #[test]
    fn confirmed_tail_covers_only_the_first_neutral_sample() {
        let state = boundary();
        let obs = Observation {
            state: &state,
            visible: &[Piece::T.into()],
            held: &[],
        };
        let first = pending(obs).dispatch(obs, 50, 0, None).unwrap().unwrap();
        let prior = first.tail.unwrap();
        let next = prior.next.clone();
        let now = next.clock();
        let current = Observation {
            state: &next,
            visible: &[Piece::I.into()],
            held: &prior.held,
        };
        assert_eq!(
            first.frames.last().unwrap(),
            &ButtonFrame {
                frame: now + 1,
                down: vec![]
            }
        );
        let receipt = || QueuedRelease {
            next: next.clone(),
            held: current.held.to_vec(),
        };
        assert!(!current.held.is_empty());
        assert!(
            pending(current)
                .dispatch(current, now, 1, None)
                .unwrap()
                .is_none()
        );
        let mut expired = pending(current);
        expired.deadline = Instant::now();
        assert!(
            expired
                .dispatch(current, now, 1, Some(receipt()))
                .unwrap()
                .is_none()
        );
        assert!(
            pending(current)
                .dispatch(current, now, u32::MAX, Some(receipt()))
                .unwrap()
                .is_none()
        );
        let mut stale = receipt();
        stale.next.locks += 1;
        assert!(
            pending(current)
                .dispatch(current, now, 1, Some(stale))
                .unwrap()
                .is_none()
        );
        let mut wrong = receipt();
        wrong.held = vec![Button::Left, Button::Hold, Button::Cw2];
        assert!(
            pending(current)
                .dispatch(current, now, 1, Some(wrong))
                .unwrap()
                .is_none()
        );
        assert!(
            pending(current)
                .dispatch(current, now + 1, 1, Some(receipt()))
                .unwrap()
                .is_none()
        );
        let ready = pending(current);
        let expected = ready.plan.schedule[1..].to_vec();
        let sent = ready
            .dispatch(current, now, 1, Some(receipt()))
            .unwrap()
            .unwrap();
        assert_eq!(&sent.frames[..expected.len()], expected);
        assert_eq!(sent.frames[0].frame, now + 2);
    }

    #[test]
    fn expired_window_never_releases_a_plan() {
        let mut state = Position::new(Mode::Shirase, Style::Ars, 300);
        state.controls = Some(Controls::default());
        state.entry = 6;
        state.frames = 50;
        let visible = [Piece::I.into(), Piece::T.into()];
        let run = |checks| {
            let left = Cell::new(checks);
            plan_with_clock(
                Observation {
                    state: &state,
                    visible: &visible,
                    held: &[Button::Left],
                },
                Config {
                    depth: 1,
                    ..Config::default()
                },
                0,
                || {
                    if left.get() == 0 {
                        return 0;
                    }
                    left.set(left.get() - 1);
                    1_000_000
                },
            )
            .unwrap()
        };
        for n in 0..3 {
            assert!(matches!(run(n), Outcome::Late));
        }
        let Outcome::Ready(plan) = run(3) else {
            panic!("expected valid plan")
        };
        assert_eq!(plan.first_change, Some(51));
        assert!(plan.schedule[0].down.is_empty());
    }
}

#[cfg(test)]
mod deadline_tests;
