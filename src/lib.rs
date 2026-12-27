//! Deterministic local two-player falling-block experiments.
pub mod arena;
mod bot;
pub mod moves;
mod opponent;
mod rules;
mod search;
mod supply;
pub mod tbp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Piece {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Spin {
    None,
    Mini,
    Full,
}

/// Ten columns. Bit zero is the floor, rows 20..40 are hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Board(pub [u64; 10]);

pub use search::Config as SearchConfig;

mod weights;
pub use weights::Weights;
pub mod solo;
