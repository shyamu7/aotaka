//! Local repeatable supplies for experiments, not a reconstruction of a Steam RNG.
use super::Block;
use crate::Piece;
use std::collections::VecDeque;

const ALL: [Piece; 7] = [
    Piece::I,
    Piece::O,
    Piece::T,
    Piece::S,
    Piece::Z,
    Piece::J,
    Piece::L,
];

#[derive(Clone)]
pub struct Supply {
    pieces: Stream,
    queue: VecDeque<Block>,
    bag: Vec<Piece>,
    history: [Piece; 4],
    oldest: [Piece; 7],
    first: bool,
}

impl Supply {
    pub fn new(seed: u64) -> Self {
        Self {
            pieces: Stream(seed),
            queue: VecDeque::new(),
            bag: ALL.repeat(5),
            history: [Piece::Z, Piece::S, Piece::Z, Piece::S],
            oldest: ALL,
            first: true,
        }
    }

    fn draw(&mut self) -> Piece {
        let allowed = |p| !self.first || !matches!(p, Piece::S | Piece::Z | Piece::O);
        let mut n = self.pieces.below(self.bag.len() as u64);
        while !allowed(self.bag[n]) {
            n = self.pieces.below(self.bag.len() as u64);
        }
        // Ti: the opening draw affects history only. Every rejected draw
        // replaces its slot. The rare disputed drought exception is omitted.
        let opening = self.first;
        if !self.first {
            for _ in 1..6 {
                if !self.history.contains(&self.bag[n]) {
                    break;
                }
                self.bag[n] = self.oldest[0];
                n = self.pieces.below(35);
            }
        }
        self.first = false;
        let piece = self.bag[n];
        self.history.rotate_left(1);
        self.history[3] = piece;
        if opening {
            return piece;
        }
        let pos = self.oldest.iter().position(|&p| p == piece).unwrap();
        self.oldest[pos..].rotate_left(1);
        self.bag[n] = self.oldest[0];
        piece
    }

    pub fn visible(&mut self, previews: u8) -> Vec<Block> {
        let size = 1 + previews.min(3) as usize;
        while self.queue.len() < size {
            let piece = self.draw();
            self.queue.push_back(piece.into());
        }
        self.queue.iter().take(size).copied().collect()
    }

    pub fn advance(&mut self, consumed: u8) {
        for _ in 0..consumed {
            self.queue.pop_front().expect("consume visible pieces only");
        }
    }
}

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
