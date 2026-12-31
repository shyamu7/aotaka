use super::{Motion, Pose, Shape};
use crate::Style;
use crate::{Piece, srs as moves};

// The Arika World I table is not obtained by reversing clockwise kicks.
// Each pair is CW, CCW for a given source rotation. See tetris.wiki/SRS#Arika_SRS.
const WORLD_I: [[(i8, i8); 4]; 8] = [
    [(-2, 0), (1, 0), (1, 2), (-2, -1)],
    [(2, 0), (-1, 0), (-1, 2), (2, -1)],
    [(-1, 0), (2, 0), (-1, 2), (2, -1)],
    [(2, 0), (-1, 0), (2, 1), (-1, -2)],
    [(2, 0), (-1, 0), (2, 1), (-1, -1)],
    [(-2, 0), (1, 0), (-2, 1), (1, -1)],
    [(-2, 0), (1, 0), (-2, 1), (1, -2)],
    [(1, 0), (-2, 0), (1, 2), (-2, -1)],
];

pub(super) fn forms(piece: Piece, style: Style) -> [Shape; 4] {
    let s = moves::shapes(piece);
    if style == Style::Srs {
        return s;
    }
    let down = |shape: Shape| shape.map(|(x, y)| (x, y - 1));
    // Relative to the centre of the ARS box. Horizontal forms rest on its bottom.
    match piece {
        Piece::I => [s[0], s[1], s[0], s[1]],
        Piece::O => [down(s[0]); 4],
        Piece::S => [down(s[0]), s[3], down(s[0]), s[3]],
        Piece::Z => [down(s[0]), s[1], down(s[0]), s[1]],
        _ => [s[2], s[3], down(s[0]), s[1]],
    }
}

impl Motion<'_> {
    /// Return the new pose, the SRS test index (1-based) and use of a floor kick.
    pub(super) fn rotate(&self, from: Pose, dir: i8, kicked: bool) -> Option<(Pose, u8, bool)> {
        if self.piece == Piece::O {
            return None;
        }
        let next = from.turned(dir);
        if self.fits(next) {
            return Some((next, 1, false));
        }
        if self.rules.style == Style::Srs {
            return self.world_kick(from, next, dir);
        }
        if self.piece == Piece::I {
            return self.classic_i_kick(from, next, kicked);
        }
        // The FIRST collision in reading order determines the centre-column veto.
        if matches!(self.piece, Piece::J | Piece::L | Piece::T)
            && from.r % 2 == 0
            && self.forms[next.r as usize]
                .iter()
                .copied()
                .filter(|&(x, y)| self.occupied(next.x + x, next.y + y))
                .min_by_key(|&(x, y)| (-y, x))
                .is_some_and(|(x, _)| x == 0)
        {
            return None;
        }
        for dx in [1, -1] {
            let p = next.shift(dx, 0);
            if self.fits(p) {
                return Some((p, 1, false));
            }
        }
        let up = next.shift(0, 1);
        (self.piece == Piece::T && next.r == 2 && self.fits(up)).then_some((up, 1, true))
    }

    fn world_kick(&self, from: Pose, next: Pose, dir: i8) -> Option<(Pose, u8, bool)> {
        let i = self.piece == Piece::I;
        let cw = dir > 0;
        let table = &moves::JLSTZ;
        for n in 0..4 {
            let (dx, dy) = if i {
                WORLD_I[2 * from.r as usize + usize::from(!cw)][n]
            } else {
                let (x, y) = table[if cw { from.r } else { next.r } as usize][n + 1];
                (x * dir, y * dir)
            };
            let p = next.shift(dx, dy);
            if self.fits(p) {
                return Some((p, n as u8 + 2, false));
            }
        }
        None
    }

    fn classic_i_kick(&self, from: Pose, next: Pose, kicked: bool) -> Option<(Pose, u8, bool)> {
        let grounded = !self.fits(from.shift(0, -1));
        if next.r % 2 == 0 {
            if self.fits(from.shift(-1, 0)) && self.fits(from.shift(1, 0)) {
                return None;
            }
            for x in [1, 2, -1] {
                let p = next.shift(x, 0);
                if self.fits(p) {
                    return Some((p, 1, false));
                }
            }
        } else if grounded && !kicked {
            for up in [1, 2] {
                let p = next.shift(0, up);
                if self.fits(p) {
                    return Some((p, 1, true));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod nullpo {
    use super::*;
    use crate::{Board, Physics};

    // StandardSymmetricWallkick.java, NullNoname, see licenses/NullNoname.txt.
    // The Java field grows downwards. Keep the upstream sign in this fixture.
    #[test]
    fn standard_giza_i_order_matches_world() {
        let right = [
            [(-2, 0), (1, 0), (1, -2), (-2, 1)],
            [(-1, 0), (2, 0), (-1, -2), (2, 1)],
            [(2, 0), (-1, 0), (2, -1), (-1, 1)],
            [(-2, 0), (1, 0), (-2, -1), (1, 2)],
        ];
        let left = [
            [(2, 0), (-1, 0), (-1, -2), (2, 1)],
            [(2, 0), (-1, 0), (2, -1), (-1, 2)],
            [(-2, 0), (1, 0), (-2, -1), (1, 1)],
            [(1, 0), (-2, 0), (1, -2), (-2, 1)],
        ];
        for r in 0..4 {
            assert_eq!(WORLD_I[2 * r], right[r].map(|(x, y)| (x, -y)));
            assert_eq!(WORLD_I[2 * r + 1], left[r].map(|(x, y)| (x, -y)));
        }
    }

    #[test]
    fn classic_plus_grounded_i_needs_two_rows_and_a_free_kick() {
        let board = Board::default();
        let motion = Motion::new(&board, Piece::I.into(), Physics::shirase(1200, Style::Ars));
        let from = Pose { x: 4, y: 0, r: 0 };
        assert_eq!(
            motion.rotate(from, 1, false),
            Some((Pose { x: 4, y: 2, r: 1 }, 1, true))
        );
        assert_eq!(motion.rotate(from, 1, true), None);
    }
}
