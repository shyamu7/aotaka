//! SRS-family geometry and ordered kick profiles. Input permissions, timing
//! and spin credit belong to the game, not the table of legal offsets.
use crate::Piece;

pub type Point = (i8, i8);
pub type Shape = [Point; 4];
pub fn north(piece: Piece) -> Shape {
    use Piece::*;
    match piece {
        I => [(-1, 0), (0, 0), (1, 0), (2, 0)],
        O => [(0, 0), (1, 0), (0, 1), (1, 1)],
        T => [(-1, 0), (0, 0), (1, 0), (0, 1)],
        S => [(-1, 0), (0, 0), (0, 1), (1, 1)],
        Z => [(-1, 1), (0, 1), (0, 0), (1, 0)],
        J => [(-1, 1), (-1, 0), (0, 0), (1, 0)],
        L => [(1, 1), (-1, 0), (0, 0), (1, 0)],
    }
}

pub fn shapes(piece: Piece) -> [Shape; 4] {
    use Piece::*;
    let mut result = [north(piece); 4];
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

/// Tests in priority order, indexed by starting orientation (N, E, S, W).
/// Quarter turns begin at (0, 0), also required by the empty-sky fast path.
/// Empty half-turn rows disable that transition.
pub struct KickTable {
    pub cw: [[Point; 5]; 4],
    pub ccw: [[Point; 5]; 4],
    pub half: [&'static [Point]; 4],
}

impl KickTable {
    /// The turn is measured in clockwise quarter turns (1, 2 or 3).
    #[inline]
    pub fn offsets(&self, from: usize, turn: usize) -> &[Point] {
        match turn {
            1 => &self.cw[from],
            2 => self.half[from],
            3 => &self.ccw[from],
            _ => unreachable!("rotation must change orientation"),
        }
    }
}

/// Both SRS and SRS+ use the same pivots. O timing is handled separately.
pub struct RotationSystem {
    pub i: KickTable,
    pub jlstz: KickTable,
}

impl RotationSystem {
    #[inline]
    pub fn table(&self, piece: Piece) -> &KickTable {
        if piece == Piece::I {
            &self.i
        } else {
            &self.jlstz
        }
    }
}

// Materialize inverse transitions once. SRS+ I has its own CCW ordering.
const fn inverse(cw: [[Point; 5]; 4]) -> [[Point; 5]; 4] {
    let mut ccw = cw;
    let mut r = 0;
    while r < 4 {
        let mut k = 0;
        while k < 5 {
            let (x, y) = cw[(r + 3) % 4][k];
            ccw[r][k] = (-x, -y);
            k += 1;
        }
        r += 1;
    }
    ccw
}

pub const SRS: RotationSystem = RotationSystem {
    i: KickTable {
        cw: I_KICKS,
        ccw: inverse(I_KICKS),
        half: [&[]; 4],
    },
    jlstz: KickTable {
        cw: JLSTZ,
        ccw: inverse(JLSTZ),
        half: [&[]; 4],
    },
};

// First try the centre, then one cell in the starting direction. The I
// pivot correction is already in shapes(). See docs/jstris-rotations.md.
const DIRECTIONAL: [&[Point]; 4] = [
    &[(0, 0), (0, 1)],
    &[(0, 0), (1, 0)],
    &[(0, 0), (0, -1)],
    &[(0, 0), (-1, 0)],
];

pub const JSTRIS: RotationSystem = RotationSystem {
    i: KickTable {
        half: DIRECTIONAL,
        ..SRS.i
    },
    jlstz: KickTable {
        half: DIRECTIONAL,
        ..SRS.jlstz
    },
};

/// SRS+, y up. See docs/tetrio-s2-movement.md.
pub const SRS_PLUS: RotationSystem = RotationSystem {
    i: KickTable {
        cw: [
            [(0, 0), (1, 0), (-2, 0), (-2, -1), (1, 2)],
            [(0, 0), (-1, 0), (2, 0), (-1, 2), (2, -1)],
            [(0, 0), (2, 0), (-1, 0), (2, 1), (-1, -2)],
            [(0, 0), (1, 0), (-2, 0), (1, -2), (-2, 1)],
        ],
        ccw: [
            [(0, 0), (-1, 0), (2, 0), (2, -1), (-1, 2)],
            [(0, 0), (-1, 0), (2, 0), (-1, -2), (2, 1)],
            [(0, 0), (-2, 0), (1, 0), (-2, 1), (1, -2)],
            [(0, 0), (1, 0), (-2, 0), (1, 2), (-2, -1)],
        ],
        half: DIRECTIONAL,
    },
    jlstz: KickTable {
        half: [
            &[(0, 0), (0, 1), (1, 1), (-1, 1), (1, 0), (-1, 0)],
            &[(0, 0), (1, 0), (1, 2), (1, 1), (0, 2), (0, 1)],
            &[(0, 0), (0, -1), (-1, -1), (1, -1), (-1, 0), (1, 0)],
            &[(0, 0), (-1, 0), (-1, 2), (-1, 1), (0, 2), (0, 1)],
        ],
        ..SRS.jlstz
    },
};
