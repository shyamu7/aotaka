//! Each game owns its movement, scoring, clock and search policy.
pub use tetrisbot_jstris as jstris;
pub use tetrisbot_tetrio as tetrio;
#[cfg(not(target_arch = "wasm32"))]
pub use tetrisbot_tgm as tgm;
