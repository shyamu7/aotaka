use crate::Piece;

/// SplitMix64. Keep this sequence stable for versioned replays.
#[derive(Clone)]
pub struct Stream(pub u64);
impl Stream {
    pub fn word(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: u64) -> usize {
        loop {
            let z = self.word();
            if z >= n.wrapping_neg() % n {
                return (z % n) as usize;
            }
        }
    }
}

/// Remaining pieces AFTER the visible queue. Zero denotes unknown.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Bag(u8);
impl Bag {
    pub const FULL: Self = Self(127);
    pub fn remaining(pieces: &[Piece]) -> Self {
        let mut mask = 0u8;
        for &p in pieces {
            let bit = 1 << p as u8;
            if mask & bit != 0 {
                return Self::default();
            }
            mask |= bit;
        }
        Self(mask)
    }
    /// A remainder describes the bag *after* the whole preview. Rewinding
    /// through its visible suffix must not add a piece twice, even on resync.
    pub fn after_preview(queue: &[Piece], left: &[Piece]) -> Self {
        let bag = Self::remaining(left);
        let mut seen = bag.0;
        for &piece in queue.iter().rev() {
            if seen == Self::FULL.0 {
                seen = 0;
            }
            let bit = 1 << piece as u8;
            if seen & bit != 0 {
                return Self::default();
            }
            seen |= bit;
        }
        bag
    }
    pub fn reveal(&mut self, p: Piece) {
        let bit = 1 << p as u8;
        if self.0 & bit == 0 {
            self.0 = 0;
            return;
        }
        self.0 ^= bit;
        if self.0 == 0 {
            *self = Self::FULL;
        }
    }
    pub fn draws(self) -> impl Iterator<Item = Piece> {
        use Piece::*;
        [I, O, T, S, Z, J, L]
            .into_iter()
            .filter(move |&p| self.0 & (1 << p as u8) != 0)
    }
    pub fn forced(self) -> Option<Piece> {
        use Piece::*;
        self.0
            .is_power_of_two()
            .then(|| [I, O, T, S, Z, J, L][self.0.trailing_zeros() as usize])
    }
}
