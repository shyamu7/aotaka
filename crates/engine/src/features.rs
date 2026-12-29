//! Geometry only. Use the actual or projected board selected by the game.
use crate::Board;

#[inline]
pub fn heights(board: &Board) -> [i32; 10] {
    board.0.map(|c| (u64::BITS - c.leading_zeros()) as i32)
}

#[inline]
pub fn peak(board: &Board) -> i32 {
    (u64::BITS - board.0.iter().max().unwrap().leading_zeros()) as i32
}

#[inline]
pub fn holes(board: &Board, skip: Option<usize>) -> u32 {
    board
        .0
        .iter()
        .enumerate()
        .filter(|(x, _)| Some(*x) != skip)
        .map(|(_, c)| u64::BITS - c.leading_zeros() - c.count_ones())
        .sum()
}

#[inline]
pub fn well_depth(board: &Board, well: usize, height: u32) -> u32 {
    let filled = board
        .0
        .iter()
        .enumerate()
        .filter(|(x, _)| *x != well)
        .fold(!0, |mask, (_, col)| mask & col);
    filled.checked_shr(height).unwrap_or(0).trailing_ones()
}

#[derive(Clone, Copy, Default)]
pub struct Surface {
    pub peak: i32,
    pub holes: i32,
    pub roughness: i32,
    pub squared_roughness: i32,
}

impl Surface {
    /// Omitting a well joins its two neighbors for roughness only. Holes
    /// still include all columns, including the well.
    #[inline]
    pub fn measure(board: &Board, heights: &[i32; 10], skip: Option<usize>) -> Self {
        let mut surface = Self::default();
        let mut prev: Option<i32> = None;
        for (x, (&col, &h)) in board.0.iter().zip(heights).enumerate() {
            surface.peak = surface.peak.max(h);
            surface.holes += h - col.count_ones() as i32;
            if Some(x) != skip {
                if let Some(old) = prev {
                    let diff = h - old;
                    surface.roughness += diff.abs();
                    surface.squared_roughness += diff * diff;
                }
                prev = Some(h);
            }
        }
        surface
    }
}
