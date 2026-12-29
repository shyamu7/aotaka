//! Offline SRS+ paths, from a fixed spawn without gravity or lock expiry.
use super::{Duel, Error, Lock, Outcome, Rotation};
use crate::{Board, Piece, Spin};

#[path = "kicks.rs"]
mod kicks;
type Offset = (i8, i8);
type Cells = [(u8, u8); 4];
const HEIGHT: i8 = 40;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Field {
    pub board: Board,
    /// Bit y marks a row originating from garbage, before the clear.
    pub garbage: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Timing {
    pub tap_frames: u16,
    /// Zero selects instant SDF (S). Positive values select single-cell steps (D).
    pub soft_cell_frames: u16,
    pub allow_180: bool,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            tap_frames: 1,
            soft_cell_frames: 0,
            allow_180: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    pub cells: Cells,
    pub path: String,
    pub frames: u32,
    pub kicks: u16,
    /// Successful rotation still in effect at lock, with its SRS+ offset
    /// (positive y points up). A blocked tap never replaces this evidence.
    pub rotation_input: Option<(char, (i8, i8))>,
    pub lock: Lock,
    /// After clearing, before any incoming garbage.
    pub after: Field,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Pose {
    x: i8,
    y: i8,
    r: u8,
}
const SPAWN: Pose = Pose { x: 4, y: 20, r: 0 };
impl Pose {
    fn shift(self, x: i8, y: i8) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }
}

struct Shape {
    piece: Piece,
    forms: [[Offset; 4]; 4],
}
impl Shape {
    fn north(piece: Piece) -> [Offset; 4] {
        use Piece::*;
        match piece {
            I => [(-1, 0), (0, 0), (1, 0), (2, 0)],
            O => [(0, 0), (1, 0), (0, 1), (1, 1)],
            J => [(-1, 1), (-1, 0), (0, 0), (1, 0)],
            L => [(-1, 0), (0, 0), (1, 0), (1, 1)],
            S => [(-1, 0), (0, 0), (0, 1), (1, 1)],
            Z => [(-1, 1), (0, 1), (0, 0), (1, 0)],
            T => [(-1, 0), (0, 0), (1, 0), (0, 1)],
        }
    }
    fn new(piece: Piece) -> Self {
        let mut forms = [Self::north(piece); 4];
        if piece != Piece::O {
            for r in 1..4 {
                forms[r] = forms[r - 1].map(|(x, y)| (y + i8::from(piece == Piece::I), -x));
            }
        }
        Self { piece, forms }
    }
    fn cells(&self, p: Pose) -> Cells {
        let mut cells =
            self.forms[p.r as usize].map(|(dx, dy)| ((p.x + dx) as u8, (p.y + dy) as u8));
        cells.sort_unstable();
        cells
    }
}

#[derive(Clone, Copy, Debug)]
struct Step {
    pose: Pose,
    // A successful rotation can have a zero offset.
    kick: Option<(u8, Offset)>,
}
impl Step {
    fn moved(pose: Pose) -> Self {
        Self { pose, kick: None }
    }
    fn kicked(self) -> bool {
        self.kick.is_some_and(|(_, xy)| xy != (0, 0))
    }
    fn rotation_input(self) -> Option<(char, Offset)> {
        self.kick.map(|(key, offset)| (char::from(key), offset))
    }
}

fn step(piece: Piece, p: Pose, key: u8, t: Timing, fits: impl Fn(Pose) -> bool) -> Option<Step> {
    let q = match key {
        b'L' => p.shift(-1, 0),
        b'R' => p.shift(1, 0),
        b'D' if t.soft_cell_frames > 0 => p.shift(0, -1),
        b'S' if t.soft_cell_frames == 0 => {
            let mut q = p;
            while fits(q.shift(0, -1)) {
                q.y -= 1;
            }
            return (q != p).then_some(Step::moved(q));
        }
        b'C' | b'A' | b'F' if piece != Piece::O => {
            let turn = match key {
                b'C' => 1,
                b'A' => 3,
                _ if t.allow_180 => 2,
                _ => return None,
            };
            let r = (p.r + turn) % 4;
            return kicks::offsets(piece == Piece::I, p.r, r)
                .iter()
                .find_map(|&(dx, dy)| {
                    let pose = Pose {
                        r,
                        ..p.shift(dx, dy)
                    };
                    fits(pose).then_some(Step {
                        pose,
                        kick: Some((key, (dx, dy))),
                    })
                });
        }
        _ => return None,
    };
    fits(q).then_some(Step::moved(q))
}

fn occupied(board: Board, x: i8, y: i8) -> bool {
    !(0..10).contains(&x) || !(0..HEIGHT).contains(&y) || board.0[x as usize] & (1 << y) != 0
}

impl Field {
    /// Geometric prefilter for a non-T clear blocked above by a new cell.
    /// Each form is anchored one cell below the cover. The upper translation
    /// would have fit before the setup. Rotation and timing still need replay.
    pub(super) fn covers_spin(self, piece: Piece, before: Board, cover: Cells) -> bool {
        let count = match piece {
            Piece::S | Piece::Z | Piece::I => 2,
            Piece::J | Piece::L => 4,
            _ => return false,
        };
        let shape = Shape::new(piece);
        for (x, y) in cover {
            let (x, y) = (x as i8, y as i8 - 1);
            if occupied(self.board, x, y) {
                continue;
            }
            for form in &shape.forms[..count] {
                for &(a, b) in form {
                    let fits = |board: Board, dx: i8, dy: i8| {
                        form.iter()
                            .all(|&(i, j)| !occupied(board, x + i - a + dx, y + j - b + dy))
                    };
                    if fits(self.board, 0, 0)
                        && fits(before, 0, 1)
                        && !fits(self.board, -1, 0)
                        && !fits(self.board, 1, 0)
                        && !fits(self.board, 0, -1)
                    {
                        let cells = form.map(|(i, j)| ((x + i - a) as u8, (y + j - b) as u8));
                        if self.clear(cells, None).0.lines > 0 {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }

    fn rotation(&self, shape: &Shape, last: Step, fits: impl Fn(Pose) -> bool) -> Option<Rotation> {
        let (_, offset) = last.kick?;
        let p = last.pose;
        let immobile = [(0, 1), (0, -1), (-1, 0), (1, 0)]
            .into_iter()
            .all(|(x, y)| !fits(p.shift(x, y)));
        // A stationary O turn can buy time. Keep its input on the
        // landing without changing the ordinary lock used by the judge.
        if shape.piece == Piece::O && !immobile {
            return None;
        }
        let mut t_spin = Spin::None;
        if shape.piece == Piece::T {
            let corners = [(-1, 1), (1, 1), (1, -1), (-1, -1)]
                .map(|(x, y)| occupied(self.board, p.x + x, p.y + y));
            let r = p.r as usize;
            let fin = matches!((r, offset), (1, (-1, -2)) | (3, (1, -2)));
            if corners.iter().filter(|&&b| b).count() >= 3 {
                t_spin = if fin || (corners[r] && corners[(r + 1) % 4]) {
                    Spin::Full
                } else {
                    Spin::Mini
                };
            }
        }
        Some(Rotation {
            piece: shape.piece,
            immobile,
            t_spin,
        })
    }

    fn clear(mut self, cells: Cells, rotation: Option<Rotation>) -> (Lock, Self) {
        for (x, y) in cells {
            self.board.0[x as usize] |= 1 << y;
        }
        let mut rows = self.board.0.iter().fold(u64::MAX, |a, b| a & b);
        let lines = rows.count_ones() as u8;
        let garbage_lines = (rows & self.garbage).count_ones() as u8;
        while rows != 0 {
            let y = 63 - rows.leading_zeros();
            let low = (1 << y) - 1;
            for bits in self.board.0.iter_mut().chain([&mut self.garbage]) {
                *bits = (*bits & low) | ((*bits >> 1) & !low);
            }
            rows ^= 1 << y;
        }
        (
            Lock {
                lines,
                garbage_lines,
                perfect_clear: self.board == Board::default(),
                rotation,
            },
            self,
        )
    }

    /// Strict replay: reject collisions, unknown inputs and missing terminal H.
    pub fn replay(&self, piece: Piece, path: &str, t: Timing) -> Option<Landing> {
        let keys = path.as_bytes().strip_suffix(b"H")?;
        let shape = Shape::new(piece);
        let fits = |p: Pose| {
            shape.forms[p.r as usize]
                .iter()
                .all(|&(x, y)| !occupied(self.board, p.x + x, p.y + y))
        };
        if !self.valid() || !fits(SPAWN) {
            return None;
        }
        let mut last = Step::moved(SPAWN);
        let mut frames = u32::from(t.tap_frames.max(1));
        let mut count = 0u16;
        for &key in keys {
            last = step(piece, last.pose, key, t, fits)?;
            frames = frames.checked_add(t.cost(key))?;
            count = count.checked_add(u16::from(last.kicked()))?;
        }
        while fits(last.pose.shift(0, -1)) {
            last = Step::moved(last.pose.shift(0, -1));
        }
        let cells = shape.cells(last.pose);
        let rotation = self.rotation(&shape, last, fits);
        let (lock, after) = self.clear(cells, rotation);
        Some(Landing {
            cells,
            path: path.into(),
            frames,
            kicks: count,
            rotation_input: last.rotation_input(),
            lock,
            after,
        })
    }
}

impl Timing {
    fn cost(self, key: u8) -> u32 {
        u32::from(if key == b'D' {
            self.soft_cell_frames
        } else {
            self.tap_frames.max(1)
        })
    }
}

/// Each bit is a legal pivot height. Vertical I can have pivot x=-1,
/// and inverted horizontal I can have pivot y=40.
struct Fits([[u64; 11]; 4]);
impl Fits {
    fn new(field: Field, shape: &Shape) -> Self {
        Self(shape.forms.map(|form| {
            std::array::from_fn(|col| {
                form.into_iter().fold(!0, |mask, (dx, dy)| {
                    let x = col as i8 - 1 + dx;
                    if !(0..10).contains(&x) {
                        return 0;
                    }
                    let free = !field.board.0[x as usize] & ((1 << HEIGHT) - 1);
                    mask & if dy >= 0 { free >> dy } else { free << -dy }
                })
            })
        }))
    }
    fn column(&self, p: Pose) -> u64 {
        self.0[p.r as usize]
            .get((p.x + 1) as usize)
            .copied()
            .unwrap_or(0)
    }
    fn test(&self, p: Pose) -> bool {
        (0..=HEIGHT).contains(&p.y) && self.column(p) & (1 << p.y) != 0
    }
    fn drop(&self, p: Pose) -> Pose {
        let blocked = !self.column(p) & ((1u64 << p.y) - 1);
        Pose {
            y: (64 - blocked.leading_zeros()) as i8,
            ..p
        }
    }
}

struct Node {
    pose: Pose,
    parent: usize,
    key: u8,
}
#[derive(Clone, Copy)]
struct Route {
    cost: u32,
    parent: usize,
    key: u8,
}
impl Route {
    fn path(self, nodes: &[Node]) -> String {
        let mut path = vec![b'H'];
        if self.key != 0 {
            path.push(self.key);
        }
        let mut id = self.parent;
        while id != 0 {
            path.push(nodes[id].key);
            id = nodes[id].parent;
        }
        path.reverse();
        String::from_utf8(path).expect("ASCII moves")
    }
}

impl Field {
    fn valid(&self) -> bool {
        let used = self.board.0.iter().fold(0, |a, b| a | b);
        used >> HEIGHT == 0
            && self.garbage & !used == 0
            && self.board.0.iter().fold(!0, |a, b| a & b) == 0
    }

    /// Minimum input cost for every reachable (occupied cells, spin).
    pub fn generate(&self, piece: Piece, t: Timing) -> Vec<Landing> {
        use std::{
            cmp::Reverse,
            collections::{BTreeMap, BinaryHeap},
        };
        let shape = Shape::new(piece);
        let masks = Fits::new(*self, &shape);
        let fits = |p| masks.test(p);
        if !self.valid() || !fits(SPAWN) {
            return vec![];
        }
        let mut best = BTreeMap::<(Cells, Spin), Route>::new();
        let mut record = |last: Step, route: Route| {
            let rotation = self.rotation(&shape, last, fits);
            let spin = Lock {
                rotation,
                ..Lock::default()
            }
            .spin();
            let entry = best.entry((shape.cells(last.pose), spin)).or_insert(route);
            if route.cost < entry.cost {
                *entry = route;
            }
        };
        let mut dist = [[[u32::MAX; 41]; 11]; 4];
        let index = |p: Pose| (p.r as usize, (p.x + 1) as usize, p.y as usize);
        let (r, x, y) = index(SPAWN);
        dist[r][x][y] = 0;
        let mut nodes = vec![Node {
            pose: SPAWN,
            parent: 0,
            key: 0,
        }];
        let mut queue = BinaryHeap::from([Reverse((0, 0usize))]);
        let keys = if t.soft_cell_frames == 0 {
            b"LRCAFS"
        } else {
            b"LRCAFD"
        };
        while let Some(Reverse((cost, id))) = queue.pop() {
            let p = nodes[id].pose;
            let (r, x, y) = index(p);
            if dist[r][x][y] != cost {
                continue;
            }
            let bottom = masks.drop(p);
            if bottom != p || id == 0 {
                record(
                    Step::moved(bottom),
                    Route {
                        cost,
                        parent: id,
                        key: 0,
                    },
                );
            }
            for &key in keys {
                let Some(last) = step(piece, p, key, t, fits) else {
                    continue;
                };
                let q = last.pose;
                let next = cost + t.cost(key);
                // Every successful movement replaces the last rotation. Score
                // grounded edges BEFORE merging poses, including revisits.
                if !fits(q.shift(0, -1)) {
                    record(
                        last,
                        Route {
                            cost: next,
                            parent: id,
                            key,
                        },
                    );
                }
                let (r, x, y) = index(q);
                if next < dist[r][x][y] {
                    dist[r][x][y] = next;
                    queue.push(Reverse((next, nodes.len())));
                    nodes.push(Node {
                        pose: q,
                        parent: id,
                        key,
                    });
                }
            }
        }
        best.into_iter()
            .map(|(expected, route)| {
                let landing = self
                    .replay(piece, &route.path(&nodes), t)
                    .expect("generated path must replay");
                assert_eq!((landing.cells, landing.lock.spin()), expected);
                assert_eq!(landing.frames, route.cost + t.cost(b'H'));
                landing
            })
            .collect()
    }
}

/// Independent jobs, stable input order. Zero workers uses available parallelism.
pub fn generate_batch(jobs: &[(Field, Piece)], t: Timing, workers: usize) -> Vec<Vec<Landing>> {
    super::parallel_map(jobs, workers, |(field, piece)| field.generate(*piece, t))
}

#[derive(Debug)]
pub struct Choice<'a> {
    pub landing: &'a Landing,
    pub frame: u32,
    pub outcome: Outcome,
}

/// Single-lock estimate for player zero with no opponent lock in the interval.
/// Maximize (cancelled + sent) / elapsed frames, then prefer faster inputs.
pub fn choose_attack<'a>(
    moves: &'a [Landing],
    duel: &Duel,
    start: u32,
    overhead: u32,
) -> Result<Option<Choice<'a>>, Error> {
    if duel.last_frame.is_some_and(|last| start < last) {
        return Err(Error::FrameOrder);
    }
    let mut best = None;
    let mut best_rate = (0u128, u32::MAX);
    for landing in moves {
        let elapsed = overhead
            .checked_add(landing.frames)
            .ok_or(Error::FrameOrder)?;
        let frame = start.checked_add(elapsed).ok_or(Error::FrameOrder)?;
        let outcome = duel.clone().step(frame, [Some(landing.lock), None])?[0]
            .take()
            .unwrap();
        let lines = u128::from(outcome.cancelled)
            + outcome.sent.iter().copied().map(u128::from).sum::<u128>();
        let (prev, prev_time) = best_rate;
        let lhs = lines * u128::from(prev_time);
        let rhs = prev * u128::from(elapsed);
        if best.is_none() || lhs > rhs || (lhs == rhs && elapsed < prev_time) {
            best = Some(Choice {
                landing,
                frame,
                outcome,
            });
            best_rate = (lines, elapsed);
        }
    }
    Ok(best)
}

#[path = "physics.rs"]
pub mod physics;
