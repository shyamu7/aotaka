//! Geometric reachability in the local 10×40 ruleset, without frame timing.
//! Coordinates increase right and up. The last action H always locks the piece.

use crate::{Board, Piece, Spin};
use std::collections::BTreeSet;

pub use tetrisbot_core::Landing;
use tetrisbot_core::srs::{I_KICKS, JLSTZ, Point, Shape, shapes};

pub(crate) struct QuarterMatch {
    pub same_cells: bool,
    pub same_result: bool,
}

/// A T can land on the same four cells with different spin credit.
/// Comparing the path string alone overcounts half-turn-only outcomes.
pub(crate) fn quarter_match(landing: &Landing, board: &Board, piece: Piece) -> QuarterMatch {
    let ordinary = !landing.path.contains('F');
    let mut found = QuarterMatch {
        same_cells: ordinary,
        same_result: ordinary,
    };
    if !ordinary {
        for_each_lock(board, piece, |cells, spin| {
            if cells == landing.cells {
                found.same_cells = true;
                found.same_result |= spin == landing.spin;
            }
        });
    }
    found
}

const ACTIONS: &[u8] = b"LRCAD";

/// A searcher's permitted inputs. Existing strategies retain the original
/// quarter-turn action order, including its shortest-path tie breaking.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub enum Rotations {
    #[default]
    Quarter,
    Jstris180,
}

// After an in-place half turn fails, try one cell in the *starting*
// direction. The I pivot correction is already in shapes(). Coordinates
// point up here. See docs/jstris-rotations.md for sources and limitations.
const HALF_KICK: [Point; 4] = [(0, 1), (1, 0), (0, -1), (-1, 0)];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
struct Pose {
    x: i8,
    y: i8,
    r: usize,
}

const SPAWN: Pose = Pose { x: 4, y: 20, r: 0 };

impl Pose {
    fn offset(self, dx: i8, dy: i8) -> Self {
        Self {
            x: self.x + dx,
            y: self.y + dy,
            ..self
        }
    }
}

fn step(piece: Piece, from: Pose, key: u8, fits: impl Fn(Pose) -> bool) -> Option<(Pose, usize)> {
    let next = match key {
        b'L' => from.offset(-1, 0),
        b'R' => from.offset(1, 0),
        b'D' => from.offset(0, -1),
        b'F' if piece != Piece::O => {
            let flipped = Pose {
                r: from.r ^ 2,
                ..from
            };
            if fits(flipped) {
                return Some((flipped, 1));
            }
            let (dx, dy) = HALF_KICK[from.r];
            let kicked = flipped.offset(dx, dy);
            return fits(kicked).then_some((kicked, 2));
        }
        b'C' | b'A' if piece != Piece::O => {
            let cw = key == b'C';
            let r = (from.r + if cw { 1 } else { 3 }) % 4;
            let table = if piece == Piece::I { &I_KICKS } else { &JLSTZ };
            let sign = if cw { 1 } else { -1 };
            for (k, &(x, y)) in table[if cw { from.r } else { r }].iter().enumerate() {
                let p = Pose {
                    r,
                    ..from.offset(sign * x, sign * y)
                };
                if fits(p) {
                    return Some((p, k + 1));
                }
            }
            return None;
        }
        _ => return None,
    };
    fits(next).then_some((next, 0))
}

fn occupied(board: &Board, x: i8, y: i8) -> bool {
    !(0..10).contains(&x) || !(0..40).contains(&y) || board.0[x as usize] & (1 << y) != 0
}

fn fits_cells(board: &Board, forms: &[Shape; 4], p: Pose) -> bool {
    forms[p.r]
        .iter()
        .all(|&(x, y)| !occupied(board, p.x + x, p.y + y))
}

pub fn can_spawn(board: &Board, piece: Piece) -> bool {
    fits_cells(board, &shapes(piece), SPAWN)
}

fn classify(board: &Board, piece: Piece, p: Pose, kick: usize) -> Spin {
    if piece != Piece::T || kick == 0 {
        return Spin::None;
    }
    let corners =
        [(-1, 1), (1, 1), (1, -1), (-1, -1)].map(|(x, y)| occupied(board, p.x + x, p.y + y));
    if corners.iter().filter(|&&b| b).count() < 3 {
        Spin::None
    } else if kick == 5 || corners[p.r] && corners[(p.r + 1) % 4] {
        Spin::Full
    } else {
        Spin::Mini
    }
}

fn cells(forms: &[Shape; 4], p: Pose) -> [(u8, u8); 4] {
    let mut out = forms[p.r].map(|(x, y)| ((p.x + x) as u8, (p.y + y) as u8));
    out.sort_unstable();
    out
}

/// Check an explicit path (including F for a half turn) directly against individual cells, without the
/// generator's collision masks, drop shortcut, or visited-state pruning.
pub fn replay(board: &Board, piece: Piece, path: &str) -> Option<Landing> {
    replay_traced(board, piece, path, |_, _, _| {})
}

/// Emit the occupied cells after spawn, each successful input, and lock.
/// A rotation reports its one-based kick test, even if the cells did not
/// move. The hard drop itself is not another rotation.
pub(crate) fn replay_traced(
    board: &Board,
    piece: Piece,
    path: &str,
    mut trace: impl FnMut(u8, usize, [(u8, u8); 4]),
) -> Option<Landing> {
    let keys = path.as_bytes().strip_suffix(b"H")?;
    let forms = shapes(piece);
    let fits = |p| fits_cells(board, &forms, p);
    let (mut p, mut kick) = (SPAWN, 0);
    if !fits(p) {
        return None;
    }
    trace(b'B', 0, cells(&forms, p));
    for &k in keys {
        (p, kick) = step(piece, p, k, fits)?;
        trace(k, kick, cells(&forms, p));
    }
    while fits(p.offset(0, -1)) {
        p.y -= 1;
        kick = 0;
    }
    let landed = cells(&forms, p);
    trace(b'H', 0, landed);
    Some(Landing {
        cells: landed,
        spin: classify(board, piece, p, kick),
        path: path.into(),
    })
}

// Vertical I can have its anchor at x=-1; horizontal I facing south at y=40.
type Masks = [[u64; 11]; 4];
fn masks(board: &Board, forms: &[Shape; 4]) -> Masks {
    let mut result = [[0; 11]; 4];
    for (r, shape) in forms.iter().enumerate() {
        for x in -1..=9 {
            let mut valid = !0;
            for &(dx, dy) in shape {
                let Some(&column) = board.0.get((x + dx) as usize) else {
                    valid = 0;
                    break;
                };
                let empty = !column & ((1u64 << 40) - 1);
                valid &= if dy >= 0 { empty >> dy } else { empty << -dy };
            }
            result[r][(x + 1) as usize] = valid;
        }
    }
    result
}

fn column(map: &Masks, p: Pose) -> u64 {
    map[p.r].get((p.x + 1) as usize).copied().unwrap_or(0)
}

struct Node {
    pose: Pose,
    parent: usize,
    key: u8,
}

fn path(nodes: &[Node], mut i: usize, last: u8) -> String {
    let mut out = vec![b'H', last];
    while i != 0 {
        out.push(nodes[i].key);
        i = nodes[i].parent;
    }
    out.reverse();
    String::from_utf8(out).expect("move keys are ASCII")
}

/// One shortest input sequence per distinct (occupied cells, spin) result.
pub fn generate(board: &Board, piece: Piece) -> Vec<Landing> {
    Rotations::Quarter.generate(board, piece)
}

impl Rotations {
    fn actions(self) -> &'static [u8] {
        match self {
            Self::Quarter => ACTIONS,
            Self::Jstris180 => b"LRCADF",
        }
    }

    /// Generate a shortest path per cells + spin outcome. F is a single
    /// edge and never requires either intermediate quarter-turn pose.
    pub fn generate(self, board: &Board, piece: Piece) -> Vec<Landing> {
        generate_with(board, piece, self.actions())
    }

    /// Offline ablation. Other inputs, including three rotations in the
    /// opposite direction, may still reach a clearing pose under a roof.
    pub(crate) fn omitting(self, board: &Board, piece: Piece, turn: u8) -> Vec<Landing> {
        debug_assert!(matches!(turn, b'C' | b'A' | b'F'));
        let keys: Vec<_> = self
            .actions()
            .iter()
            .copied()
            .filter(|&key| key != turn)
            .collect();
        generate_with(board, piece, &keys)
    }
}

fn generate_with(board: &Board, piece: Piece, actions: &[u8]) -> Vec<Landing> {
    let forms = shapes(piece);
    let map = masks(board, &forms);
    let fits = |p: Pose| (0..=40).contains(&p.y) && (column(&map, p) >> p.y) & 1 != 0;
    if !fits(SPAWN) {
        return Vec::new();
    }
    let mut nodes = Vec::with_capacity(768);
    nodes.push(Node {
        pose: SPAWN,
        parent: 0,
        key: 0,
    });
    let mut visited = [[0u64; 11]; 4];
    visited[0][5] = 1 << 20;
    let mut out = Vec::new();
    let mut unique = BTreeSet::new();

    let mut emit = |p: Pose, kick: usize, nodes: &[Node], i: usize, key: u8| {
        let bits = column(&map, p);
        // The highest blocked anchor below p stops a vertical drop.
        let blocked = !bits & ((1u64 << p.y) - 1);
        let y = (64 - blocked.leading_zeros()) as i8;
        let lock = Pose { y, ..p };
        let spin = if y == p.y {
            classify(board, piece, p, kick)
        } else {
            Spin::None
        };
        let cells = cells(&forms, lock);
        if unique.insert((cells, spin)) {
            let path = if key == 0 {
                "H".to_string()
            } else {
                path(nodes, i, key)
            };
            out.push(Landing { cells, spin, path });
        }
    };
    emit(SPAWN, 0, &nodes, 0, 0);
    let mut i = 0;
    while i < nodes.len() {
        for &key in actions {
            let Some((pose, kick)) = step(piece, nodes[i].pose, key, fits) else {
                continue;
            };
            let seen = &mut visited[pose.r][(pose.x + 1) as usize];
            let bit = 1u64 << pose.y;
            // A T can re-enter the same pose with a different spin outcome.
            // Check the incoming edge even if all outgoing edges are known.
            if *seen & bit == 0 || piece == Piece::T && !fits(pose.offset(0, -1)) {
                emit(pose, kick, &nodes, i, key);
            }
            if *seen & bit == 0 {
                *seen |= bit;
                nodes.push(Node {
                    pose,
                    parent: i,
                    key,
                });
            }
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests;

mod frontier;
pub(crate) use frontier::{for_each_lock, half_adds_lock};
