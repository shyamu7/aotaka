//! S2 frame pacing and movement settings are separate from the CPU budget.
use super::{
    Board, Piece,
    battle::{Input, Observation},
    movement::physics::Handling,
    planner::{self, Pace, Policy, Projection, Search, SearchObserver, Selection},
};
use aotaka_engine::{self as engine, Bot, Decision, Diagnostics, SearchBudget};
use std::time::Instant;

pub struct Tetrio;
impl engine::Ruleset for Tetrio {
    const ID: &'static str = "tetrio";
    type Observation<'a> = Observation<'a>;
    type Plan = Input;
    type Budget = SearchBudget<Limits>;
    type Analysis = planner::Decision;
}
impl engine::Observation for Observation<'_> {
    type Block = Piece;
    fn board(&self) -> &Board {
        &self.position.field.board
    }
    fn visible(&self) -> &[Piece] {
        self.visible
    }
    fn held(&self) -> Option<Piece> {
        self.position.hold
    }
}
impl engine::ExecutionPlan for Input {
    fn uses_hold(&self) -> bool {
        self.hold
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub workers: usize,
    pub deadline: Option<Instant>,
}

pub struct Planner {
    pub policy: Policy,
    pub selection: Selection,
    pub projection: Projection,
    pub revealed_first: Option<bool>,
    pub scenario: u32,
    pub handling: Handling,
    pub frame_budget: u16,
    pub pace: Pace,
    pub reset_wait: bool,
    pub blind: bool,
}

impl Search {
    pub fn budget(&self) -> SearchBudget<Limits> {
        SearchBudget {
            width: self.width,
            depth: self.depth,
            limits: Limits {
                workers: self.workers,
                deadline: self.deadline,
            },
        }
    }

    pub fn split(self, selection: Selection, blind: bool) -> (Planner, SearchBudget<Limits>) {
        (
            Planner {
                policy: self.policy,
                selection,
                projection: self.projection,
                revealed_first: self.revealed_first,
                scenario: self.scenario,
                handling: self.handling,
                frame_budget: self.frame_budget,
                pace: self.pace,
                reset_wait: self.reset_wait,
                blind,
            },
            self.budget(),
        )
    }
}

impl Planner {
    pub fn inspect(
        &self,
        obs: Observation<'_>,
        budget: SearchBudget<Limits>,
        observer: Option<&mut dyn SearchObserver>,
    ) -> Result<Decision<Tetrio>, String> {
        if obs.visible.is_empty() || obs.visible.len() > 6 {
            return Err("S2 expects current piece and up to five previews".into());
        }
        if budget.width == 0 || budget.depth == 0 {
            return Err("invalid S2 search budget".into());
        }
        let cfg = Search {
            width: budget.width,
            depth: budget.depth,
            workers: budget.limits.workers,
            deadline: budget.limits.deadline,
            policy: self.policy,
            projection: self.projection,
            revealed_first: self.revealed_first,
            scenario: self.scenario,
            handling: self.handling,
            frame_budget: self.frame_budget,
            pace: self.pace,
            reset_wait: self.reset_wait,
        };
        let mut analysis = obs.position.decide_observed(
            obs.visible,
            cfg,
            self.selection,
            (!self.blind).then_some(obs.opponent),
            observer,
        );
        Ok(Decision {
            plan: analysis.input.take(),
            diagnostics: Diagnostics {
                depth: analysis.depth,
                nodes: analysis.expanded,
                truncated: analysis.expired,
                fallback: analysis.fallback,
            },
            analysis,
        })
    }
}
impl Bot<Tetrio> for Planner {
    fn name(&self) -> &str {
        "s2"
    }
    fn decide(
        &mut self,
        obs: Observation<'_>,
        budget: SearchBudget<Limits>,
    ) -> Result<Decision<Tetrio>, String> {
        self.inspect(obs, budget, None)
    }
}
