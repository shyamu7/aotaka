use crate::Piece;
use std::collections::VecDeque;

/// SplitMix64. Keep this sequence stable for versioned replays.
#[derive(Clone)]
pub(crate) struct Stream(pub u64);
impl Stream {
    pub fn below(&mut self, n: u64) -> usize {
        loop {
            self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^= z >> 31;
            if z >= n.wrapping_neg() % n {
                return (z % n) as usize;
            }
        }
    }
}

/// Remaining pieces AFTER the visible queue. Zero denotes unknown.
#[derive(Clone, Copy, Default)]
pub(crate) struct Bag(u8);
impl Bag {
    const FULL: Self = Self(127);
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

#[derive(Clone)]
pub(crate) struct Supply {
    rng: Stream,
    pub bag: Bag,
    queue: VecDeque<Piece>,
    pub held: Option<Piece>,
}

impl Supply {
    pub fn new(seed: u64) -> Self {
        let mut s = Self {
            rng: Stream(seed),
            bag: Bag::FULL,
            queue: VecDeque::new(),
            held: None,
        };
        s.fill();
        for p in s.visible() {
            s.bag.reveal(p);
        }
        s
    }
    fn fill(&mut self) {
        use Piece::*;
        if self.queue.len() < 6 {
            let mut bag = [I, O, T, S, Z, J, L];
            for i in (1..7).rev() {
                let j = self.rng.below(i as u64 + 1);
                bag.swap(i, j);
            }
            self.queue.extend(bag);
        }
    }
    pub fn visible(&self) -> [Piece; 6] {
        std::array::from_fn(|i| self.queue[i])
    }
    pub fn take(&mut self, hold: bool) -> Piece {
        let empty = self.held.is_none();
        let current = self.queue.pop_front().unwrap();
        let placed = if hold {
            self.held
                .replace(current)
                .unwrap_or_else(|| self.queue.pop_front().unwrap())
        } else {
            current
        };
        let visible_before_refill = if hold && empty { 4 } else { 5 };
        self.fill();
        for i in visible_before_refill..6 {
            self.bag.reveal(self.queue[i]);
        }
        placed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn infer_only_last_piece_across_hold_and_refill() {
        for seed in 0..32 {
            let mut q = Supply::new(seed);
            let mut consumed = 0;
            for turn in 0..100 {
                let inferred = q.bag.forced();
                assert_eq!(inferred.is_some(), consumed % 7 == 0);
                let mut check = q.clone();
                for _ in 0..6 {
                    check.take(false);
                }
                if let Some(p) = inferred {
                    assert_eq!(check.take(false), p);
                }
                let hold = (turn + seed) % 3 == 0;
                consumed += 1 + usize::from(hold && q.held.is_none());
                q.take(hold);
            }
        }
    }
    #[test]
    fn bags_and_hold_consumption() {
        let mut q = Supply::new(2026);
        let mut plain = q.clone();
        let first = plain.take(false);
        assert_eq!(q.take(true), plain.take(false));
        assert_eq!(q.held, Some(first));
        assert_eq!(q.visible(), plain.visible());
        assert_eq!(q.take(true), first);
        assert_eq!(q.held, Some(plain.take(false)));
        assert_eq!(q.visible(), plain.visible());
        for seed in 0..20 {
            let mut q = Supply::new(seed);
            for _ in 0..30 {
                let mut bag = [(); 7].map(|_| q.take(false));
                bag.sort();
                assert!(bag.windows(2).all(|p| p[0] != p[1]));
            }
        }
    }
}
