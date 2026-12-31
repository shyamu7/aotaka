//! One-piece feedback loop. The caller must cancel queued inputs before
//! applying a replacement and discard this tracker on a new lock or game.
use super::{Observation, Outcome, remaining_us};
use crate::{ButtonFrame, Config, Frame, Recovery, Suggestion, recover};
use std::time::Instant;

pub struct Tracking<'a> {
    boundary: Observation<'a>,
    cfg: Config,
    choice: Suggestion,
    schedule: Vec<ButtonFrame>,
    predicted: Vec<Frame>,
    confirmed: usize,
}

fn legal_start(obs: Observation<'_>, choice: &Suggestion) -> bool {
    obs.state.entry > 0
        || choice
            .action
            .path
            .inputs
            .first()
            .is_some_and(|&key| obs.state.physics().accepts_first(obs.held, key))
}

impl<'a> Tracking<'a> {
    /// Search at the lock boundary, including buffered rotation, hold and DAS.
    pub fn start(
        obs: Observation<'a>,
        cfg: Config,
        deadline: Instant,
    ) -> Result<Outcome<Self>, String> {
        let plan = match super::plan(obs, cfg, deadline)? {
            Outcome::Ready(p) => p,
            Outcome::Late => return Ok(Outcome::Late),
            Outcome::NoAction => return Ok(Outcome::NoAction),
        };
        if !legal_start(obs, &plan.choice) {
            return Ok(Outcome::NoAction);
        }
        let (_, _, predicted) = obs
            .state
            .play_with_frames(obs.visible, &plan.choice.action)?;
        if remaining_us(deadline) == 0 {
            return Ok(Outcome::Late);
        }
        Ok(Outcome::Ready(Self {
            boundary: obs,
            cfg,
            choice: plan.choice,
            schedule: plan.schedule,
            predicted,
            confirmed: 0,
        }))
    }

    /// Only inputs after the latest confirmed sample. Never resend the prefix.
    pub fn pending(&self) -> &[ButtonFrame] {
        &self.schedule[self.confirmed..]
    }

    pub fn choice(&self) -> &Suggestion {
        &self.choice
    }

    /// Pass the complete accepted input history from the boundary, including
    /// ARE. Consuming self prevents continuing a stale route after rejection.
    pub fn update(
        mut self,
        history: &[ButtonFrame],
        mut observed: Frame,
        deadline: Instant,
    ) -> Result<Outcome<Self>, String> {
        let available = remaining_us(deadline);
        if available == 0 {
            return Ok(Outcome::Late);
        }
        let obs = self.boundary;
        let Some(index) = history.len().checked_sub(obs.state.entry as usize) else {
            return Ok(Outcome::NoAction);
        };
        if history.len() < self.confirmed || !self.accepted(&history[..self.confirmed]) {
            return Ok(Outcome::NoAction);
        }
        observed.cells.sort_unstable();
        if self.accepted(history) {
            if self.predicted.get(index) != Some(&observed) || history.len() == self.schedule.len()
            {
                return Ok(Outcome::NoAction);
            }
        } else {
            let mut cfg = self.cfg;
            if cfg.budget_us == 0 || cfg.budget_us > available {
                cfg.budget_us = available;
            }
            let result = recover(obs.state, obs.visible, cfg, history, observed);
            if remaining_us(deadline) == 0 {
                return Ok(Outcome::Late);
            }
            let Recovery::Replanned(choice, _) = result? else {
                return Ok(Outcome::NoAction);
            };
            if !legal_start(obs, &choice) {
                return Ok(Outcome::NoAction);
            }
            self.schedule = obs.state.button_schedule(obs.visible, &choice.action)?;
            self.predicted = obs.state.play_with_frames(obs.visible, &choice.action)?.2;
            self.choice = choice;
        }
        self.confirmed = history.len();
        if remaining_us(deadline) == 0 {
            return Ok(Outcome::Late);
        }
        Ok(Outcome::Ready(self))
    }

    fn accepted(&self, history: &[ButtonFrame]) -> bool {
        history.len() <= self.schedule.len()
            && history
                .iter()
                .zip(&self.schedule)
                .all(|(a, b)| a.matches(b))
    }
}
