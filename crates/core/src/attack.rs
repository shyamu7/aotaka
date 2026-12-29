//! Base attack values only. Games own chain state, bonuses and packet timing.
use crate::Spin;

/// Tetromino clears, indexed by the number of lines (0..=4).
#[derive(Clone, Copy, Debug)]
pub struct ClearTable {
    pub normal: [u8; 5],
    pub mini: [u8; 5],
    pub full: [u8; 5],
}

impl ClearTable {
    pub const fn base(&self, spin: Spin, lines: u8) -> u8 {
        let row = match spin {
            Spin::None => &self.normal,
            Spin::Mini => &self.mini,
            Spin::Full => &self.full,
        };
        row[lines as usize]
    }
}
