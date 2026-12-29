//! Public game modules and the native command-line entry point.
pub mod games;
pub use aotaka_core::{Board, Piece, Spin};
pub use aotaka_engine as engine;
pub use games::jstris::{Cadence, SearchConfig, Weights, arena, moves, solo, tbp};
#[cfg(not(target_arch = "wasm32"))]
pub use games::tgm;
