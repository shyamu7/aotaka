//! Two bags of observed shapes, not scripted inputs. Each row is bottom first.
//! '#' must already exist, letters are this stage's placements. A nonzero
//! finish requires a reachable full T-spin for exactly that many lines.
use super::{Position, Search, Turn};
use crate::{Piece, Spin};

const SHAPES: &[(u64, u8, &str)] = &[
    (0, 2, "LL.IIIISOO/L...ZZSSOO/L..ZZ.SJJJ/.......J.."),
    (
        0,
        1,
        "OOSS...JLI/OO.SSJJJLI/Z......LLI/ZZ.......I/.Z........",
    ),
    (
        0,
        0,
        "OOTSS.LLLI/OOTTSS.ZLI/..T....ZZI/..JJ....ZI/...J....../...J......",
    ),
    (
        7,
        2,
        "####.SJ###/###.SSJ###/###.SLJJZ#/I#...LLLZZ/IOO......Z/IOO......./I.........",
    ),
    (
        7,
        2,
        "####.SL###/###.SSL###/###.SLLJZ#/I#...JJJZZ/IOO......Z/IOO......./I.........",
    ),
    (
        7,
        3,
        "#####.####/######.###/IJ#SS..###/IJ##SS.Z##/IJJ#...ZZL/I..#..OOZL/......OOLL",
    ),
    (
        7,
        3,
        "#####.####/######.###/IJ#SS..###/IJ##SS.L##/IJJ#...LOO/IZZ#..LLOO/ZZ........",
    ),
    (
        7,
        3,
        "#####.####/######.###/OO#SS..###/OO##SS.L##/JJJ#...LLL/JZZ#..IIII/ZZ........",
    ),
];

struct Shape {
    base: [u64; 10],
    cells: [[u64; 10]; 7],
    finish: u8,
}

impl Shape {
    fn new(rows: &str, finish: u8, mirror: bool) -> Self {
        let mut shape = Self {
            base: [0; 10],
            cells: [[0; 10]; 7],
            finish,
        };
        let names = if mirror { b"IOTZSLJ" } else { b"IOTSZJL" };
        for (y, row) in rows.split('/').enumerate() {
            for (x, c) in row.bytes().enumerate() {
                let x = if mirror { 9 - x } else { x };
                match c {
                    b'#' => shape.base[x] |= 1 << y,
                    b'.' => (),
                    _ => shape.cells[names.iter().position(|&p| p == c).unwrap()][x] |= 1 << y,
                }
            }
        }
        shape
    }

    // Match whole pieces only. Never keep a route after an unrelated lock.
    fn fits(&self, pos: &Position, done: usize) -> bool {
        let mut board = self.base;
        let mut n = 0;
        for mask in self.cells {
            if mask != [0; 10] && (0..10).all(|x| mask[x] & !pos.field.board.0[x] == 0) {
                n += 1;
                for (col, bits) in board.iter_mut().zip(mask) {
                    *col |= bits;
                }
            }
        }
        n == done && board == pos.field.board.0
    }

    fn solve(
        &self,
        pos: &Position,
        q: &[Piece],
        left: usize,
        cfg: Search,
        route: &mut Vec<Turn>,
    ) -> bool {
        if cfg.expired() {
            return false;
        }
        if left == 0 {
            return true;
        }
        let spin = left == 1 && self.finish > 0;
        // The last reserved T may require swapping an as yet unseen current
        // piece. Validate the spin, but never return that hypothetical turn.
        if q.is_empty() {
            return spin
                && pos.hold == Some(Piece::T)
                && pos
                    .moves(Piece::T, true, cfg)
                    .iter()
                    .any(|m| m.lock.lines == self.finish && m.lock.spin() == Spin::Full);
        }
        if !pos.valid_start(q, cfg) {
            return false;
        }
        for hold in [false, true] {
            let Some(draw) = pos.draw(q, hold) else {
                continue;
            };
            let mask = self.cells[draw.piece as usize];
            if spin && draw.piece != Piece::T || !spin && mask == [0; 10] {
                continue;
            }
            if mask.iter().zip(pos.field.board.0).any(|(a, b)| a & b != 0) {
                continue;
            }
            for m in pos.moves(draw.piece, hold, cfg) {
                if spin {
                    if m.lock.lines != self.finish || m.lock.spin() != Spin::Full {
                        continue;
                    }
                } else if m.lock.lines != 0
                    || !m
                        .cells
                        .iter()
                        .all(|&(x, y)| mask[x as usize] & (1 << y) != 0)
                {
                    continue;
                }
                let Some((next, t)) = pos.resolve(draw, m, cfg) else {
                    continue;
                };
                if !t.outcome.risen.is_empty() {
                    continue;
                }
                route.push(t);
                if self.solve(&next, &q[draw.consumed..], left - 1, cfg, route) {
                    return true;
                }
                route.pop();
            }
        }
        false
    }
}

#[derive(Default)]
pub(super) struct Route {
    pub turns: Vec<Turn>,
    pub family: Option<&'static str>,
    pub(super) finish: u8,
}
impl Route {
    pub fn value(&self, ply: usize) -> i64 {
        // The held T may be just outside preview. Its geometry was checked
        // separately; credit the projected attack only until it is realized.
        if ply > 1
            && self
                .family
                .is_some_and(|f| aotaka_engine::resources::FAMILIES.contains(&f))
        {
            return 0;
        }
        let finished =
            ply >= self.turns.len() && self.turns.last().is_some_and(|t| t.landing.lock.lines > 0);
        match (finished, self.finish) {
            (true, 1) => 220,
            (true, _) => 0,
            (_, 3) => 600,
            (_, 2) => 440,
            (_, 1) => 390,
            _ => 370,
        }
    }
}
pub(super) fn route(pos: &Position, q: &[Piece], cfg: Search) -> Route {
    ordered(pos, q, cfg, None)
}

pub(super) fn ordered(
    pos: &Position,
    q: &[Piece],
    cfg: Search,
    allowed: Option<&[String]>,
) -> Route {
    let p = &pos.duel.players[0];
    if p.locks >= 14
        || pos.field.garbage != 0
        || q.len() != 6
        || (p.pending() > 0 && p.locks % 7 != 6)
    {
        return Route::default();
    }
    let done = (p.locks % 7) as usize;
    let mut visible = q.to_vec();
    if done == 0 && pos.hold.is_none() {
        // At a known bag boundary the missing seventh type is forced.
        let Some(last) = pos.bag_after_preview(q).forced() else {
            return Route::default();
        };
        visible.push(last);
    }
    // In the alternate run, only change which feasible target is tried first.
    let offset = if cfg.policy == super::Policy::Triple {
        SHAPES.iter().position(|&(_, lines, _)| lines == 0).unwrap()
    } else {
        0
    };
    let count = allowed.map_or(SHAPES.len(), <[String]>::len);
    for n in 0..count {
        let id = allowed.map_or_else(
            || (offset + n) % SHAPES.len(),
            |names| {
                crate::configured::OPENINGS
                    .iter()
                    .position(|&s| s == names[n])
                    .expect("validated family")
            },
        );
        let (start, finish, rows) = SHAPES[id];
        if p.locks / 7 * 7 != start {
            continue;
        }
        for mirror in [false, true] {
            if cfg.expired() {
                return Route::default();
            }
            let shape = Shape::new(rows, finish, mirror);
            let mut route = vec![];
            if shape.fits(pos, done) && shape.solve(pos, &visible, 7 - done, cfg, &mut route) {
                return Route {
                    turns: route,
                    family: Some(crate::configured::OPENINGS[id]),
                    finish,
                };
            }
        }
    }
    Route::default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lock;
    use Piece::*;

    #[test]
    fn opening_variants_are_whole_disjoint_pieces() {
        for &(_, finish, rows) in SHAPES {
            assert!(rows.split('/').all(|row| row.len() == 10));
            for mirror in [false, true] {
                let shape = Shape::new(rows, finish, mirror);
                for piece in [I, O, T, S, Z, J, L] {
                    let count: u32 = shape.cells[piece as usize]
                        .iter()
                        .map(|c| c.count_ones())
                        .sum();
                    assert_eq!(count, if piece == T && finish > 0 { 0 } else { 4 });
                }
            }
        }
    }

    #[test]
    fn mirrored_triple_is_legal_and_incoming_disables_the_setup() {
        for mirror in [false, true] {
            let q: Vec<_> = [
                J, T, L, Z, I, S, O, I, T, J, L, S, Z, O, S, I, T, O, J, Z, L,
            ]
            .into_iter()
            .map(|p| {
                if mirror {
                    [I, O, T, Z, S, L, J][p as usize]
                } else {
                    p
                }
            })
            .collect();
            let mut p = Position::default();
            let cfg = Search::default();
            let mut cursor = 0;
            for i in 1..=14 {
                let visible = &q[cursor..cursor + 6];
                let book = route(&p, visible, cfg);
                let t = book.turns.first().expect("missing opening");
                let actual = p.play_path(visible, t.hold, &t.landing.path, cfg).unwrap();
                assert_eq!(&actual, t);
                cursor += t.consumed;
                if i == 14 {
                    assert_eq!(
                        (t.landing.lock.spin(), t.landing.lock.lines),
                        (Spin::Full, 3)
                    );
                } else {
                    assert_eq!(t.landing.lock.lines, 0);
                }
            }
            let mut threatened = Position {
                frame: 1,
                ..Position::default()
            };
            threatened
                .duel
                .step(
                    1,
                    [
                        None,
                        Some(Lock {
                            lines: 4,
                            ..Lock::default()
                        }),
                    ],
                )
                .unwrap();
            assert!(route(&threatened, &q[..6], cfg).turns.is_empty());
        }
    }
}
