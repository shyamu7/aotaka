//! Offline TGM decision experiments. See docs/tgm-steam.md for assumptions.
//! The planner only consumes observations. A separate judge replays timed inputs.
mod ae;
pub mod bot;
mod controls;
pub use ae::{AeState, Batch, Medals, RoundsEstimate};
pub use controls::{Button, ButtonFrame, Controls, Recovery, recover};
mod motion;
mod position;
mod search;
pub mod shiranui;
pub use shiranui::VsState;
mod supply;
mod ti;
pub mod trace;
pub use ti::TiGrade;
mod timing;
pub use motion::{Charge, Drop, Entry, Frame, Input, Lock, Motion, Path};
pub use position::{Action, Event, Phase, Position};
pub use search::{Config, Policy, Suggestion, suggest};
pub use supply::Supply;
pub use timing::{Physics, Speed};

use tetrisbot_core::{Board, Piece, Spin};

/// ARS = Classic (Ti) / TGM (AE). SRS = World (Ti) / Standard (AE).
#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Ars,
    Srs,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mode {
    Shirase,
    TiMaster,
    AeMaster,
    Shiranui,
}

impl Mode {
    pub(crate) fn ti(self) -> bool {
        matches!(self, Self::Shirase | Self::TiMaster)
    }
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
