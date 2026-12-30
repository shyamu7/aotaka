//! Local motifs. Match only a small footprint and its mirror; never infer a
//! kick, credit a second clear or add attack from the footprint itself.
use crate::{Board, Piece, Spin, policy::Rules, strategy::Edge};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Pattern {
    #[default]
    None,
    Fin,
    Neo,
    Iso,
    Stsd,
    ImperialCross,
    Fractal,
    TripleDouble,
    Tss,
    Tsd,
    Tst,
    Mini,
    AllMini,
    Donation,
}

struct Mask {
    name: Pattern,
    cols: &'static [u8],
    height: u8,
    x: u8,
    y: u8,
    lines: u32,
    mini: bool,
}
use Pattern::*;
// Columns start at the local floor. Anchor is the T's three-neighbour cell.
// First three footprints from FOUR's Polymer T-Spins, the others from the
// Jstris two-spin regression boards. See docs/stage15/techniques.md.
const FORMS: [Mask; 7] = [
    Mask {
        name: Fin,
        cols: &[3, 17, 16, 31],
        height: 5,
        x: 2,
        y: 1,
        lines: 2,
        mini: false,
    },
    Mask {
        name: Neo,
        cols: &[3, 1, 16, 23, 31],
        height: 5,
        x: 2,
        y: 1,
        lines: 2,
        mini: true,
    },
    Mask {
        name: Iso,
        cols: &[3, 19, 16, 21, 31],
        height: 5,
        x: 2,
        y: 1,
        lines: 2,
        mini: false,
    },
    Mask {
        name: Stsd,
        cols: &[7, 4, 16, 31],
        height: 5,
        x: 2,
        y: 1,
        lines: 2,
        mini: false,
    },
    Mask {
        name: ImperialCross,
        cols: &[31, 29, 16, 5, 7, 31],
        height: 5,
        x: 2,
        y: 1,
        lines: 2,
        mini: false,
    },
    Mask {
        name: Fractal,
        cols: &[31, 21, 0, 5, 15],
        height: 5,
        x: 2,
        y: 3,
        lines: 2,
        mini: false,
    },
    Mask {
        name: TripleDouble,
        cols: &[63, 33, 10, 15, 63],
        height: 6,
        x: 1,
        y: 2,
        lines: 3,
        mini: false,
    },
];

fn fits(b: &Board, m: &Mask, x: usize, y: usize) -> bool {
    let Some(row) = y.checked_sub(usize::from(m.y)) else {
        return false;
    };
    let mask = (1u64 << m.height) - 1;
    for mirrored in [false, true] {
        let pivot = if mirrored {
            m.cols.len() - 1 - usize::from(m.x)
        } else {
            usize::from(m.x)
        };
        let Some(start) = x.checked_sub(pivot) else {
            continue;
        };
        if start + m.cols.len() > 10 {
            continue;
        }
        if m.cols.iter().enumerate().all(|(i, &column)| {
            let j = if mirrored { m.cols.len() - 1 - i } else { i };
            (b.0[start + j] >> row) & mask == u64::from(column)
        }) {
            return true;
        }
    }
    false
}

pub(super) fn identify(e: &Edge<'_>, rules: Rules) -> Pattern {
    if e.lines == 0 || e.spin == Spin::None {
        return None;
    }
    if e.piece != Piece::T {
        return if rules == Rules::TetrioS2 {
            AllMini
        } else {
            None
        };
    }
    if e.lines >= 2
        && let Some(&(x, y)) = e.cells.iter().find(|&&(x, y)| {
            e.cells
                .iter()
                .filter(|&&(a, b)| x.abs_diff(a) + y.abs_diff(b) == 1)
                .count()
                == 3
        })
    {
        for m in &FORMS {
            if m.lines == e.lines
                && m.mini == (e.spin == Spin::Mini)
                && fits(e.before, m, x.into(), y.into())
            {
                return m.name;
            }
        }
    }
    if e.spin == Spin::Mini {
        Mini
    } else {
        match e.lines {
            1 => Tss,
            2 => Tsd,
            3 => Tst,
            _ => None,
        }
    }
}

/// Pure geometric prediction. A full double/triple opens another level,
/// but only the game adapter can prove an input path and score a spin.
#[derive(Clone, Copy, Default)]
pub(super) struct Projection {
    pub lines: u8,
    pub count: u8,
    pub relief: i32,
}

pub(super) fn project(b: &Board, e: &Edge<'_>, depth: u8) -> Projection {
    let ts = usize::from(e.held == Some(Piece::T))
        + e.remaining.iter().filter(|&&p| p == Piece::T).count();
    let limit = ts.min(usize::from(depth.min(3)));
    if e.virtual_rise != 0 || limit == 0 {
        return Projection::default();
    }
    simulate(b, limit)
}

pub(super) fn simulate(b: &Board, limit: usize) -> Projection {
    let mut budget = 16;
    let mut result = Projection::default();
    explore(b, limit, 0, 0, &mut budget, &mut result);
    result
}

fn explore(b: &Board, left: usize, lines: u8, count: u8, budget: &mut u8, best: &mut Projection) {
    if left == 0 || *budget == 0 {
        return;
    }
    for x in 1u8..9 {
        let i = usize::from(x);
        let [l, c, r] = [b.0[i - 1], b.0[i], b.0[i + 1]];
        // Bit y is a hollow pivot with three occupied diagonal corners.
        // Include the floor. Test the four possible arms independently of
        // the pivot height (the middle of a Fractal can be completely empty).
        let (bl, br, tl, tr) = ((l << 1) | 1, (r << 1) | 1, l >> 1, r >> 1);
        let three = (bl & br & (tl | tr)) | (tl & tr & (bl | br));
        let mut pivots = three & !c & ((1u64 << 39) - 1);
        while pivots != 0 && *budget != 0 {
            let y = pivots.trailing_zeros() as u8;
            pivots &= pivots - 1;
            if c >> (y + 4) != 0 {
                continue;
            }
            let arms = [(x - 1, y), (x + 1, y), (x, y + 1), (x, y.wrapping_sub(1))];
            let open = arms.map(|(a, h)| h < 40 && !b.occupied(a.into(), h.into()));
            if open.iter().filter(|&&v| v).count() < 3 {
                continue;
            }
            for missing in 0..4 {
                if *budget == 0 {
                    return;
                }
                let cells = [
                    (x, y),
                    arms[(missing + 1) % 4],
                    arms[(missing + 2) % 4],
                    arms[(missing + 3) % 4],
                ];
                if (0..4).any(|n| n != missing && !open[n])
                    || !cells
                        .iter()
                        .any(|&(a, h)| h == 0 || b.occupied(a.into(), usize::from(h - 1)))
                {
                    continue;
                }
                let mut next = *b;
                let cleared = next.lock_cells(&cells);
                if !(1..=3).contains(&cleared) {
                    continue;
                }
                *budget -= 1;
                let total = lines + cleared;
                let relief = -super::field::Field::read(&next).buried();
                if (total, relief) > (best.lines, best.relief) {
                    *best = Projection {
                        lines: total,
                        count: count + 1,
                        relief,
                    };
                }
                if cleared >= 2 {
                    explore(&next, left - 1, total, count + 1, budget, best);
                }
            }
        }
    }
}
