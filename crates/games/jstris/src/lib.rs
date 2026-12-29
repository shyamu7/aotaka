//! Jstris moves, scoring, strategies, event-driven matches and TBP adapter.
pub mod arena;
mod cadence;
pub use cadence::Cadence;
mod bot;
mod decision;
pub use decision::*;
pub mod moves;
mod opponent;
mod rules;
mod search;
mod supply;
pub mod tbp;

pub use tetrisbot_core::{Board, Piece, Spin};
pub use tetrisbot_engine as engine;

pub use search::Config as SearchConfig;

mod weights;
pub use weights::Weights;
pub mod solo;
