//! Try edge-safe equivalent inputs before a bounded search from a scheduled neutral frame.
use crate::{
    Action, Config, Controls, Input, Motion, Path, Suggestion,
    motion::Routes,
    runtime::{Outcome, Pending, Plan},
};
use std::time::{Duration, Instant};

impl Pending {
    pub(super) fn reroute(
        &mut self,
        cfg: Config,
        started: Instant,
        reserve: u32,
    ) -> Result<Outcome<()>, String> {
        let deadline = started
            .checked_add(Duration::from_micros(cfg.budget_us))
            .filter(|_| cfg.budget_us != 0)
            .map_or(self.deadline, |cap| cap.min(self.deadline));
        let physics = self.state.physics();
        let neutral = Input::default();
        if self.state.entry != 0
            || self.plan.choice.action.hold
            || !physics.accepts_first(&self.held, neutral)
            || (reserve != 0 && !self.held.is_empty())
        {
            return Ok(Outcome::NoAction);
        }
        let motion = Motion::new(&self.state.board, self.plan.choice.event.block, physics);
        if Instant::now() >= deadline {
            return Ok(Outcome::Late);
        }
        if let Some(plan) = self.same_lock(&motion)? {
            self.plan = plan;
            return Ok(if Instant::now() >= deadline {
                Outcome::Late
            } else {
                Outcome::Ready(())
            });
        }
        let prefix = Path {
            inputs: vec![neutral],
            ..Path::default()
        };
        let Some(from) = motion.prefix(&prefix)?.0 else {
            return Ok(Outcome::NoAction);
        };
        let mut routes = Routes::default();
        if !motion.enumerate_from(&mut routes, Some(from), || Instant::now() < deadline) {
            return Ok(Outcome::Late);
        }
        let result = self.select_route(&routes, cfg.nodes, deadline)?;
        if Instant::now() >= deadline {
            return Ok(Outcome::Late);
        }
        let Some(plan) = result else {
            return Ok(Outcome::NoAction);
        };
        self.plan = plan;
        Ok(if self.can_start() {
            Outcome::Ready(())
        } else {
            Outcome::NoAction
        })
    }

    // Retime a real wait or remove a cancelling rotation pair. Full lock
    // equality includes charge, spin, cells, BIG and elapsed active frames.
    fn same_lock(&self, motion: &Motion<'_>) -> Result<Option<Plan>, String> {
        let original = &self.plan.choice;
        let mut delayed = original.action.clone();
        let keys = &mut delayed.path.inputs;
        if let Some(wait) = keys.iter().position(|k| *k == Input::default()) {
            keys[..=wait].rotate_right(1);
        }
        let mut straight = original.action.clone();
        for key in straight.path.inputs.iter_mut().take(2) {
            key.turn = 0;
        }
        for action in [delayed, straight] {
            if !self
                .state
                .physics()
                .accepts_first(&self.held, action.path.inputs[0])
                || motion.replay(&action.path) != Ok(original.event.lock)
            {
                continue;
            }
            let schedule = self.state.button_schedule(&self.visible, &action)?;
            let first_change = Controls::first_change_frame(&self.held, &schedule)?;
            return Ok(Some(Plan {
                choice: Suggestion {
                    action,
                    ..original.clone()
                },
                schedule,
                first_change,
            }));
        }
        Ok(None)
    }

    fn select_route(
        &self,
        routes: &Routes,
        limit: usize,
        deadline: Instant,
    ) -> Result<Option<Plan>, String> {
        let original = &self.plan.choice;
        let target = original.event.lock.cells;
        // Same four cells first. Among alternatives prefer more shared cells,
        // then the shortest route. Do not borrow the original beam's depth.
        let mut ranked: Vec<_> = routes.iter().enumerate().collect();
        ranked.sort_by_key(|(_, lock)| {
            (
                lock.cells
                    .iter()
                    .filter(|cell| !target.contains(cell))
                    .count(),
                lock.active,
            )
        });
        let mut nodes = original.nodes;
        for (index, _) in ranked {
            if Instant::now() >= deadline || (limit != 0 && nodes >= limit) {
                break;
            }
            nodes += 1;
            let mut path = routes.path(index);
            path.inputs.insert(0, Input::default());
            let action = Action { hold: false, path };
            let (_, event) = self.state.play(&self.visible, &action)?;
            if event.expired {
                continue;
            }
            let schedule = self.state.button_schedule(&self.visible, &action)?;
            let first_change = Controls::first_change_frame(&self.held, &schedule)?;
            return Ok(Some(Plan {
                choice: Suggestion {
                    action,
                    event,
                    depth: 1,
                    nodes,
                    truncated: true,
                },
                schedule,
                first_change,
            }));
        }
        Ok(None)
    }
}
