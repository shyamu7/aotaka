//! Preserve the complete per-frame action and the lock predicted by search.
//! Supply and the trace recorder never enter an observation.
use super::{Action, Block, Board, Config, Event, Policy, Position, search};
use tetrisbot_engine::{self as engine, Bot, Decision, Diagnostics, SearchBudget};

pub struct Tgm;
impl engine::Ruleset for Tgm {
    const ID: &'static str = "tgm";
    type Observation<'a> = Observation<'a>;
    type Plan = Action;
    type Budget = SearchBudget<Limits>;
    type Analysis = Option<Event>;
}

#[derive(Clone, Copy)]
pub struct Observation<'a> {
    pub position: &'a Position,
    pub visible: &'a [Block],
}
impl engine::Observation for Observation<'_> {
    type Block = Block;
    fn board(&self) -> &Board {
        &self.position.board
    }
    fn visible(&self) -> &[Block] {
        self.visible
    }
    fn held(&self) -> Option<Block> {
        self.position.hold
    }
}
impl engine::ExecutionPlan for Action {
    fn uses_hold(&self) -> bool {
        self.hold
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Limits {
    pub nodes: usize,
    pub budget_us: u64,
}

pub struct Planner {
    pub policy: Policy,
    pub adaptive: bool,
}
impl Config {
    pub fn split(self) -> (Planner, SearchBudget<Limits>) {
        (
            Planner {
                policy: self.policy,
                adaptive: self.adaptive,
            },
            SearchBudget {
                width: self.width,
                depth: self.depth,
                limits: Limits {
                    nodes: self.nodes,
                    budget_us: self.budget_us,
                },
            },
        )
    }
}
impl Bot<Tgm> for Planner {
    fn name(&self) -> &str {
        match self.policy {
            Policy::Safe => "safe",
            Policy::Target => "target",
        }
    }
    fn decide(
        &mut self,
        obs: Observation<'_>,
        budget: SearchBudget<Limits>,
    ) -> Result<Decision<Tgm>, String> {
        let cfg = Config {
            policy: self.policy,
            adaptive: self.adaptive,
            width: budget.width,
            depth: budget.depth,
            nodes: budget.limits.nodes,
            budget_us: budget.limits.budget_us,
        };
        let result = search::search(obs.position, obs.visible, cfg, None)?;
        Ok(match result {
            Some(s) => Decision {
                plan: Some(s.action),
                diagnostics: Diagnostics {
                    depth: s.depth,
                    nodes: s.nodes,
                    truncated: s.truncated,
                    fallback: false,
                },
                analysis: Some(s.event),
            },
            None => Decision {
                plan: None,
                diagnostics: Diagnostics::default(),
                analysis: None,
            },
        })
    }
}
