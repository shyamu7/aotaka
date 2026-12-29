//! Local repeatable supplies for experiments, not a reconstruction of a Steam RNG.
use super::{Block, Mode, Position, Style};
use std::collections::VecDeque;
use tetrisbot_core::{Piece, supply::Stream};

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
    turns: Stream,
    queue: VecDeque<Block>,
    seven: bool,
    ti: bool,
    bag: Vec<Piece>,
    history: [Piece; 4],
    oldest: [Piece; 7],
    first: bool,
}

impl Supply {
    pub fn new(s: &Position, seed: u64) -> Self {
        let seven = s.mode == Mode::Shiranui || s.mode == Mode::AeMaster && s.style == Style::Srs;
        Self {
            pieces: Stream(seed),
            turns: Stream(seed ^ 0x2ae4_1d5c_cd92_807b),
            queue: VecDeque::new(),
            seven,
            ti: s.mode.ti(),
            bag: if seven { vec![] } else { ALL.repeat(5) },
            history: [Piece::Z, Piece::S, Piece::Z, Piece::S],
            oldest: ALL,
            first: true,
        }
    }

    fn draw(&mut self) -> Piece {
        let allowed = |p| !self.first || !matches!(p, Piece::S | Piece::Z | Piece::O);
        if self.seven && self.bag.is_empty() {
            self.bag.extend(ALL);
        }
        let mut n = self.pieces.below(self.bag.len() as u64);
        while !allowed(self.bag[n]) {
            n = self.pieces.below(self.bag.len() as u64);
        }
        if self.seven {
            self.first = false;
            return self.bag.swap_remove(n);
        }
        // Ti: the opening draw affects history only. Every rejected draw
        // replaces its slot. The rare disputed drought exception is omitted.
        // For AE's less documented IRM, only refill accepted slots.
        let opening = self.first;
        if !self.first {
            for _ in 1..6 {
                if !self.history.contains(&self.bag[n]) {
                    break;
                }
                if self.ti {
                    self.bag[n] = self.oldest[0];
                }
                n = self.pieces.below(35);
            }
        }
        self.first = false;
        let piece = self.bag[n];
        self.history.rotate_left(1);
        self.history[3] = piece;
        if self.ti && opening {
            return piece;
        }
        let pos = self.oldest.iter().position(|&p| p == piece).unwrap();
        self.oldest[pos..].rotate_left(1);
        self.bag[n] = self.oldest[0];
        piece
    }

    pub fn visible(&mut self, s: &Position, previews: u8) -> Vec<Block> {
        let size = 1 + previews.min(if s.mode.ti() { 3 } else { 6 }) as usize;
        while self.queue.len() < size {
            let piece = self.draw();
            let turn = self.turns.below(4) as u8;
            self.queue.push_back(Block { piece, turn });
        }
        self.queue
            .iter()
            .take(size)
            .enumerate()
            .map(|(i, &block)| {
                if s.cyclone() && i <= 1 && block.piece != Piece::O {
                    block
                } else {
                    block.piece.into()
                }
            })
            .collect()
    }

    pub fn advance(&mut self, consumed: u8) {
        for _ in 0..consumed {
            self.queue.pop_front().expect("consume visible pieces only");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ti_first_piece_changes_only_history_and_rejected_rolls_also_refill_the_pool() {
        let s = Position::new(Mode::TiMaster, Style::Srs, 0);
        let mut checked = false;
        for seed in 0..256 {
            let mut source = Supply::new(&s, seed);
            let initial = source.bag.clone();
            let first = source.draw();
            assert_eq!(source.bag, initial);
            assert_eq!(source.oldest, ALL);
            assert_eq!(source.history[3], first);
            let mut rng = source.pieces.clone();
            let reject = rng.below(35);
            let accept = rng.below(35);
            if initial[reject] == Piece::I
                || !source.history.contains(&initial[reject])
                || source.history.contains(&initial[accept])
            {
                continue;
            }
            assert_eq!(source.draw(), initial[accept]);
            assert_eq!(source.bag[reject], Piece::I);
            assert_eq!(source.bag[accept], source.oldest[0]);
            checked = true;
            break;
        }
        assert!(checked);
    }
}
