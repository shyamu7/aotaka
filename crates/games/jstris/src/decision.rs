//! Jstris public decision types. Neither supply nor garbage-hole RNG is exposed.
use crate::{
    Board, Piece,
    engine::{self, Bot, Decision, Diagnostics, SearchBudget},
    search::{self, live::Planner},
};
use crate::{SearchConfig, Weights};
pub use crate::{
    rules::Chain,
    search::live::{Style, View},
};
pub use aotaka_core::supply::Bag;
use std::time::Instant;

pub struct Jstris;

impl engine::Ruleset for Jstris {
    const ID: &'static str = "jstris";
    type Observation<'a> = Observation;
    type Plan = Input;
    type Budget = Budget;
    type Analysis = ();
}

#[derive(Clone, Eq, PartialEq)]
pub struct Observation {
    pub me: View,
    pub opponent: Option<View>,
    pub opponent_offset_ms: Option<u32>,
}

impl engine::Observation for Observation {
    type Block = Piece;
    fn board(&self) -> &Board {
        &self.me.board
    }
    fn visible(&self) -> &[Piece] {
        &self.me.queue
    }
    fn held(&self) -> Option<Piece> {
        self.me.held
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub hold: bool,
    pub path: String,
}

impl engine::ExecutionPlan for Input {
    fn uses_hold(&self) -> bool {
        self.hold
    }
}

impl Input {
    pub(crate) fn decode(mut code: String) -> Result<Self, String> {
        let hold = match code.as_bytes().first() {
            Some(b'P') => false,
            Some(b'S') => true,
            _ => return Err("动作前缀应为 P 或 S".into()),
        };
        code.remove(0);
        Ok(Self { hold, path: code })
    }

    pub fn command(&self) -> String {
        format!("{}{}", if self.hold { 'S' } else { 'P' }, self.path)
    }
}

/// Beam has fixed width/depth. Adaptive policies own their expansion schedule.
#[derive(Clone, Copy, Debug, Default)]
pub enum Budget {
    #[default]
    Policy,
    Until(Instant),
    Beam(SearchBudget),
}

impl Budget {
    pub(crate) fn deadline(end: Option<Instant>) -> Self {
        end.map_or(Self::Policy, Self::Until)
    }
}

pub struct Greedy;

impl Bot<Jstris> for Greedy {
    fn name(&self) -> &str {
        "greedy"
    }
    fn decide(&mut self, obs: Observation, budget: Budget) -> Result<Decision<Jstris>, String> {
        if !matches!(budget, Budget::Policy) {
            return Err("贪心策略只支持单步决策".into());
        }
        let v = obs.me;
        let code = crate::bot::choose(&v.board, v.queue, v.held, v.chain);
        Ok(Decision {
            plan: code.map(Input::decode).transpose()?,
            diagnostics: Diagnostics {
                depth: 1,
                ..Default::default()
            },
            analysis: (),
        })
    }
}

#[derive(Default)]
pub struct Beam {
    pub weights: Weights,
}

impl Bot<Jstris> for Beam {
    fn name(&self) -> &str {
        "beam"
    }
    fn decide(&mut self, obs: Observation, budget: Budget) -> Result<Decision<Jstris>, String> {
        let Budget::Beam(work) = budget else {
            return Err("束搜索需要固定宽深".into());
        };
        if !(1..=256).contains(&work.width) || !(1..=6).contains(&work.depth) {
            return Err("束宽 1–256，深度 1–6".into());
        }
        let v = obs.me;
        let pending = v.due() + v.delayed.iter().map(|(n, _)| u32::from(*n)).sum::<u32>();
        let choice = search::with_bag(
            v.bag,
            &v.board,
            &v.queue,
            v.held,
            v.chain,
            pending,
            SearchConfig {
                width: work.width,
                depth: work.depth,
                weights: self.weights,
            },
        );
        let diagnostics = choice
            .as_ref()
            .map_or_else(Diagnostics::default, |d| Diagnostics {
                nodes: d.nodes,
                depth: d.depth,
                ..Default::default()
            });
        Ok(Decision {
            plan: choice.map(|d| Input::decode(d.action)).transpose()?,
            diagnostics,
            analysis: (),
        })
    }
}

impl Style {
    pub fn bot(self, weights: Weights) -> impl Bot<Jstris> {
        Planner::new(self, weights)
    }
}

impl Bot<Jstris> for Planner {
    fn name(&self) -> &str {
        "planner"
    }
    fn reset(&mut self) {
        self.restart();
    }
    fn decide(&mut self, obs: Observation, budget: Budget) -> Result<Decision<Jstris>, String> {
        let end = match budget {
            Budget::Policy => None,
            Budget::Until(end) => Some(end),
            Budget::Beam(_) => return Err("动态策略使用自身的宽深配置".into()),
        };
        let overruns = self.overruns;
        let action = self.choose_at(obs.me, obs.opponent, obs.opponent_offset_ms, end)?;
        Ok(Decision {
            plan: Some(Input::decode(action)?),
            diagnostics: Diagnostics {
                nodes: self.info.0,
                depth: self.info.1,
                truncated: self.overruns != overruns,
                fallback: false,
            },
            analysis: (),
        })
    }
}
