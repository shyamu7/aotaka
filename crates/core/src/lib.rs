//! Shared values and geometry. No clocks, opponent models, strategies or protocol.
pub mod attack;
pub mod srs;
pub mod supply;

#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Piece {
    I,
    O,
    T,
    S,
    Z,
    J,
    L,
}
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Spin {
    None,
    Mini,
    Full,
}

/// Ten columns. Bit zero is the floor, rows 20..40 are hidden.
#[cfg_attr(
    not(target_arch = "wasm32"),
    derive(serde::Serialize, serde::Deserialize)
)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Board(pub [u64; 10]);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    pub cells: [(u8, u8); 4],
    pub spin: Spin,
    pub path: String,
}

impl Board {
    pub fn occupied(&self, x: usize, y: usize) -> bool {
        self.0[x] & (1 << y) != 0
    }

    /// Search fast path. Compact each column at the indices of full rows.
    pub fn lock(&mut self, mv: &Landing) -> u8 {
        self.lock_cells(&mv.cells)
    }

    pub fn lock_cells(&mut self, cells: &[(u8, u8); 4]) -> u8 {
        self.lock_rows(cells).count_ones() as u8
    }

    // Row indices before compaction, also used for tracking visible garbage.
    pub fn lock_rows(&mut self, cells: &[(u8, u8); 4]) -> u64 {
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
    pub fn judge(&mut self, mv: &Landing) -> Result<u8, String> {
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

    pub fn rise(&mut self, amount: u8, hole: usize) -> bool {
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
