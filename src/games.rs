//! Each game owns its movement, scoring, clock and search policy.
pub use aotaka_jstris as jstris;
pub use aotaka_tetrio as tetrio;
#[cfg(not(target_arch = "wasm32"))]
pub use aotaka_tgm as tgm;
