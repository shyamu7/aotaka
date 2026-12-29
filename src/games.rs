//! Each game owns its movement, scoring, clock and search policy.
pub use goshawk_jstris as jstris;
pub use goshawk_tetrio as tetrio;
#[cfg(not(target_arch = "wasm32"))]
pub use goshawk_tgm as tgm;
