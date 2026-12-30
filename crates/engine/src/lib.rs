//! Shared decision boundary. A bot receives only a game's public observation.
//! The referee owns clocks, supplies, settlement and replay verification.
pub mod beam;
pub mod campaign;
pub mod debug;
pub mod decision;
pub mod exploration;
pub mod features;
pub mod odds;
pub mod policy;
pub mod preview;
pub mod resources;
pub mod scoring;
pub mod slots;
pub mod strategy;
pub mod training;
pub mod turn;
pub use aotaka_core::{Board, Piece, Spin};

/// The visible sequence starts with the current block. TGM blocks carry IRS data.
pub trait Observation {
    type Block: Copy;
    fn board(&self) -> &Board;
    fn visible(&self) -> &[Self::Block];
    fn held(&self) -> Option<Self::Block>;
}

/// Keep frame-accurate commands and geometric paths as different concrete types.
pub trait ExecutionPlan {
    fn uses_hold(&self) -> bool;
}

pub trait Ruleset {
    const ID: &'static str;
    type Observation<'a>: Observation;
    type Plan: ExecutionPlan;
    type Budget: Copy;
    type Analysis;
}

/// Fixed work and game-specific limits. A deadline is not simulated game time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SearchBudget<L = ()> {
    pub width: usize,
    pub depth: usize,
    pub limits: L,
}

impl SearchBudget {
    pub const fn fixed(width: usize, depth: usize) -> Self {
        Self {
            width,
            depth,
            limits: (),
        }
    }
}

/// Counts have game-specific meanings and are comparable only within a ruleset.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Diagnostics {
    pub nodes: usize,
    pub depth: usize,
    pub truncated: bool,
    pub fallback: bool,
}

pub struct Decision<R: Ruleset> {
    /// An absent legal move is distinct from a failed engine call.
    pub plan: Option<R::Plan>,
    pub diagnostics: Diagnostics,
    pub analysis: R::Analysis,
}

/// Implementations can own reusable caches. Start a new match with reset().
pub trait Bot<R: Ruleset> {
    fn name(&self) -> &str;
    fn reset(&mut self) {}
    fn decide(
        &mut self,
        observation: R::Observation<'_>,
        budget: R::Budget,
    ) -> Result<Decision<R>, String>;
}

/// The referee projects an observation without granting access to its state.
pub trait GameState<R: Ruleset> {
    type Seat: Copy;
    fn observe(&self, seat: Self::Seat) -> R::Observation<'_>;
}

/// Drivers choose the next event, never a platform-specific tick duration.
pub trait Arena {
    type Snapshot;
    type Event;
    type Result;
    fn snapshot(&self) -> Self::Snapshot;
    fn step(&mut self) -> Result<Option<Self::Event>, String>;
    fn result(&self) -> Option<&Self::Result>;
}

/// Decoding an observation and encoding an action are adapter responsibilities.
pub trait GameAdapter<R: Ruleset> {
    type Input;
    type Output;
    fn observe<'a>(&'a self, input: &'a Self::Input) -> Result<R::Observation<'a>, String>;
    fn encode(&self, decision: &Decision<R>) -> Result<Self::Output, String>;
}
