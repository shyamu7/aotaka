use crate::{Board, Spin, moves::Landing};
use std::collections::VecDeque;

impl Board {
    pub(crate) fn occupied(&self, x: usize, y: usize) -> bool {
        self.0[x] & (1 << y) != 0
    }

    /// Search fast path. Compact each column at the indices of full rows.
    pub(crate) fn lock(&mut self, mv: &Landing) -> u8 {
        self.lock_cells(&mv.cells)
    }

    pub(crate) fn lock_cells(&mut self, cells: &[(u8, u8); 4]) -> u8 {
        self.lock_rows(cells).count_ones() as u8
    }

    // Row indices before compaction, also used for tracking visible garbage.
    pub(crate) fn lock_rows(&mut self, cells: &[(u8, u8); 4]) -> u64 {
        for &(x, y) in cells {
            self.0[x as usize] |= 1 << y;
        }
        let mut rows = self.0.iter().fold(u64::MAX, |a, &b| a & b);
        let cleared = rows;
        while rows != 0 {
            let y = 63 - rows.leading_zeros();
            let lower = (1u64 << y) - 1;
            for col in &mut self.0 {
                *col = (*col & lower) | ((*col >> 1) & !lower);
            }
            rows ^= 1 << y;
        }
        cleared
    }

    /// Independent cell-by-cell judge, used for each actual lock.
    pub(crate) fn judge(&mut self, mv: &Landing) -> Result<u8, String> {
        let mut grid = [[false; 10]; 40];
        for (y, row) in grid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                *cell = self.occupied(x, y);
            }
        }
        for &(x, y) in &mv.cells {
            if x >= 10 || y >= 40 || grid[y as usize][x as usize] {
                return Err("越界或重复占用".into());
            }
            grid[y as usize][x as usize] = true;
        }
        let mut next = Board::default();
        let mut lines = 0;
        for (y, row) in grid.iter().enumerate() {
            if row.iter().all(|v| *v) {
                lines += 1;
                continue;
            }
            for (x, &v) in row.iter().enumerate() {
                if v {
                    next.0[x] |= 1 << (y - lines)
                }
            }
        }
        let mut fast = *self;
        if fast.lock(mv) as usize != lines || fast != next {
            return Err("位板与逐格裁判结果不一致".into());
        }
        *self = next;
        Ok(lines as u8)
    }

    pub(crate) fn rise(&mut self, amount: u8, hole: usize) -> bool {
        let mut overflow = false;
        for (x, col) in self.0.iter_mut().enumerate() {
            overflow |= *col >> (40 - amount) != 0;
            *col = (*col << amount) & ((1 << 40) - 1);
            if x != hole {
                *col |= (1 << amount) - 1;
            }
        }
        overflow
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Chain {
    /// Consecutive clearing locks, before translating to zero-based combo index.
    pub streak: u32,
    pub b2b: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Attack {
    pub base: u8,
    pub chain: u8,
    pub combo: u8,
    pub pc: bool,
}
impl Attack {
    pub fn total(&self) -> u8 {
        if self.pc {
            10
        } else {
            self.base + self.chain + self.combo
        }
    }
}

impl Chain {
    pub fn score(&mut self, lines: u8, spin: Spin, empty: bool) -> Attack {
        if lines == 0 {
            self.streak = 0;
            return Attack::default();
        }
        let base = match spin {
            Spin::Full => 2 * lines,
            Spin::Mini if lines == 1 => 0,
            _ => [0, 0, 1, 2, 4][lines as usize],
        };
        let difficult = lines == 4 || spin != Spin::None;
        let chain = u8::from(difficult && self.b2b);
        let combo = [0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5][self.streak.min(12) as usize];
        self.streak = self.streak.saturating_add(1);
        self.b2b = difficult;
        Attack {
            base,
            chain,
            combo,
            pc: empty,
        }
    }
}

#[derive(Clone, Debug)]
struct Packet {
    due: u32,
    lines: u8,
    hole: usize,
}

#[derive(Clone, Default)]
pub(crate) struct Meter(VecDeque<Packet>);
impl Meter {
    /// Public packet timing for replay diagnostics, never expose future holes.
    pub fn schedule(&self) -> Vec<(u8, u32)> {
        self.0.iter().map(|p| (p.lines, p.due)).collect()
    }
    pub fn push(&mut self, now: u32, lines: u8, hole: usize) {
        self.0.push_back(Packet {
            due: now + 500,
            lines,
            hole,
        });
    }
    pub fn pending(&self) -> u32 {
        self.0.iter().map(|p| p.lines as u32).sum()
    }
    /// Cancel oldest packets including those still in their delay window.
    pub fn cancel(&mut self, mut out: u8) -> u8 {
        while out > 0 {
            let Some(p) = self.0.front_mut() else { break };
            let n = p.lines.min(out);
            p.lines -= n;
            out -= n;
            if p.lines == 0 {
                self.0.pop_front();
            }
        }
        out
    }
    pub fn insert(&mut self, board: &mut Board, now: u32, cleared: bool) -> (u32, bool) {
        let mut count = 0;
        let mut overflow = false;
        while !cleared && self.0.front().is_some_and(|p| p.due <= now) {
            let p = self.0.pop_front().unwrap();
            overflow |= board.rise(p.lines, p.hole);
            count += p.lines as u32;
        }
        (count, overflow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Spin::*;

    #[test]
    fn attack_tables_and_chain_breaks() {
        for (spin, table) in [
            (None, &[0, 0, 1, 2, 4][..]),
            (Mini, &[0, 0, 1]),
            (Full, &[0, 2, 4, 6]),
        ] {
            for (lines, &n) in table.iter().enumerate() {
                assert_eq!(Chain::default().score(lines as u8, spin, false).total(), n);
            }
        }
        let mut c = Chain::default();
        for n in [0, 0, 1, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5, 5, 5] {
            assert_eq!(c.score(1, None, false).total(), n);
        }
        assert_eq!(c.score(0, None, false).total(), 0);
        assert_eq!(c.score(4, None, false).total(), 4);
        c.score(0, None, false);
        assert_eq!(c.score(2, Full, false).total(), 5);
        assert_eq!(c.score(1, None, false).total(), 0);
        assert!(!c.b2b);
        assert_eq!(c.score(4, None, false).total(), 5); // +1 from combo, not B2B
        assert_eq!(c.score(4, None, true).total(), 10);
    }

    #[test]
    fn cancel_oldest_and_pause_until_nonclear() {
        let mut q = Meter::default();
        let mut b = Board::default();
        q.push(0, 4, 2);
        q.push(100, 3, 8);
        assert_eq!(q.cancel(5), 0);
        assert_eq!(q.pending(), 2);
        assert_eq!(q.insert(&mut b, 599, false), (0, false));
        assert_eq!(q.insert(&mut b, 600, true), (0, false));
        assert_eq!(q.insert(&mut b, 601, false), (2, false));
        assert_eq!(q.pending(), 0);
        assert_eq!(b.0[8], 0);
        assert_eq!(b.0[2], 3);
        q.push(1000, 1, 7);
        assert_eq!(q.cancel(4), 3);
        assert_eq!(q.pending(), 0);
    }

    #[test]
    fn delay_boundary_and_overflow() {
        for (time, count) in [(499, 0), (500, 2), (501, 2)] {
            let mut q = Meter::default();
            let mut b = Board::default();
            b.0[6] = 1 << 38;
            q.push(0, 2, 6);
            assert_eq!(q.insert(&mut b, time, false), (count, count > 0));
            assert_eq!(q.pending() + count, 2);
            assert!(b.0.iter().all(|col| col >> 40 == 0));
        }
    }

    #[test]
    fn separated_rows_and_invalid_lock() {
        let mut board = Board([0b101; 10]);
        board.0[4] = 0;
        board.0[3] |= 1 << 3;
        let mv = Landing {
            cells: [(4, 0), (4, 1), (4, 2), (4, 3)],
            spin: None,
            path: String::new(),
        };
        assert_eq!(board.judge(&mv), Ok(2));
        assert_eq!(board.0, [0, 0, 0, 2, 3, 0, 0, 0, 0, 0]);
        assert!(board.judge(&mv).is_err());
    }
}
