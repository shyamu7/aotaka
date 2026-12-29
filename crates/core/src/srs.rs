//! Shared quarter-turn tables. Rotation policy and half turns belong to each game.
use crate::Piece;

pub type Point = (i8, i8);
pub type Shape = [Point; 4];
pub fn shapes(piece: Piece) -> [Shape; 4] {
    use Piece::*;
    let north = match piece {
        I => [(-1, 0), (0, 0), (1, 0), (2, 0)],
        O => [(0, 0), (1, 0), (0, 1), (1, 1)],
        T => [(-1, 0), (0, 0), (1, 0), (0, 1)],
        S => [(-1, 0), (0, 0), (0, 1), (1, 1)],
        Z => [(-1, 1), (0, 1), (0, 0), (1, 0)],
        J => [(-1, 1), (-1, 0), (0, 0), (1, 0)],
        L => [(1, 1), (-1, 0), (0, 0), (1, 0)],
    };
    let mut result = [north; 4];
    if piece != O {
        for r in 1..4 {
            // The I pivot is (+0.5, -0.5) relative to our anchor.
            result[r] = result[r - 1].map(|(x, y)| (y + i8::from(piece == I), -x));
        }
    }
    result
}

// Clockwise SRS offsets, indexed by starting orientation. For each inverse
// transition negate the corresponding offsets without reversing test order.
// https://news.tetris.wiki/SRS
pub const JLSTZ: [[Point; 5]; 4] = [
    [(0, 0), (-1, 0), (-1, 1), (0, -2), (-1, -2)],
    [(0, 0), (1, 0), (1, -1), (0, 2), (1, 2)],
    [(0, 0), (1, 0), (1, 1), (0, -2), (1, -2)],
    [(0, 0), (-1, 0), (-1, -1), (0, 2), (-1, 2)],
];
pub const I_KICKS: [[Point; 5]; 4] = [
    [(0, 0), (-2, 0), (1, 0), (-2, -1), (1, 2)],
    [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)],
    [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)],
    [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)],
];
