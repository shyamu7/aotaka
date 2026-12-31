//! Offline TGM decision experiments. See README.md for assumptions.
//! The planner only consumes observations. A separate judge replays timed inputs.
mod controls;
pub mod replay;
pub mod runtime;
pub use controls::{Button, ButtonFrame, Controls, Recovery, recover};
mod motion;
mod poochy;
mod position;
mod search;
mod supply;
mod ti;
mod ti_policy;
pub use ti::TiGrade;
mod timing;
pub use motion::{Charge, Drop, Entry, Frame, Input, Lock, Motion, Path};
pub use position::{Action, Event, Phase, Position};
pub use search::{Config, Policy, Suggestion, suggest};
pub use supply::Supply;
pub use timing::{Physics, Speed};

mod model;
mod srs;
pub use model::{Board, Piece, Spin};
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Ars,
    Srs,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Shirase,
    TiMaster,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(deny_unknown_fields)]
pub struct Block {
    pub piece: Piece,
    /// Number of clockwise quarter turns relative to the style's spawn.
    #[serde(default)]
    pub turn: u8,
}

impl From<Piece> for Block {
    fn from(piece: Piece) -> Self {
        Self { piece, turn: 0 }
    }
}
