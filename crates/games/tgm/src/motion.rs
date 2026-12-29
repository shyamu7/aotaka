//! Deterministic input interpreter. Spawn, including its first gravity step, precedes
//! the first active input. The entry delay belongs to the preceding line event.
mod rotation;
mod routes;
pub(crate) use routes::Routes;

use super::{Block, Mode, Physics, Style};
use crate::{Board, Piece, Spin};

type Shape = [(i8, i8); 4];
// Valid anchor heights by rotation and x+1 (the vertical SRS I can be at -1).
type Masks = [[u32; 12]; 4];

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
#[serde(deny_unknown_fields)]
pub struct Charge {
    pub dir: i8,
    pub ticks: u8,
}

impl Charge {
    fn advance(&mut self, dir: i8, n: u8, das: u8) {
        if n == 0 {
            return;
        }
        if self.dir != dir || dir == 0 {
            *self = Self { dir, ticks: 0 };
        }
        if dir != 0 {
            self.ticks = self.ticks.saturating_add(n).min(das);
        }
    }
}

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
pub enum Drop {
    #[default]
    None,
    Up,
    Down,
    ExtraUp,
    ExtraDown,
}

/// x is held direction, turn is signed CW quarter-turns pressed THIS frame.
#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub x: i8,
    pub turn: i8,
    pub drop: Drop,
}

#[derive(
    serde::Serialize, serde::Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq, Hash,
)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub x: i8,
    pub irs: i8,
    /// Extra neutral updates observed before this entry chord only.
    #[serde(default, skip_serializing_if = "on_time")]
    pub late: u8,
}

fn on_time(late: &u8) -> bool {
    *late == 0
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Path {
    pub entry: Entry,
    pub inputs: Vec<Input>,
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lock {
    /// Lower left of each mino, including for a 2x2 mino in the big roll.
    pub cells: [(u8, u8); 4],
    pub big: bool,
    pub active: u16,
    pub extra: bool,
    pub charge: Charge,
    pub spin: Spin,
}

/// Active minos after entry or after one input, before any line collapse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Frame {
    pub frame: u32,
    pub block: Block,
    pub cells: [(u8, u8); 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Pose {
    x: i8,
    y: i8,
    r: u8,
}
impl Pose {
    fn shift(self, x: i8, y: i8) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            ..self
        }
    }
    fn turned(self, dir: i8) -> Self {
        Self {
            r: (self.r as i8 + dir).rem_euclid(4) as u8,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Flight {
    pose: Pose,
    charge: Charge,
    fraction: u8,
    grounded: u8,
    moves: u8,
    turns: u8,
    floored: bool,
    forced: bool,
    kick: u8,
}

pub struct Motion<'a> {
    board: &'a Board,
    piece: Piece,
    start: Pose,
    forms: [Shape; 4],
    rules: Physics,
    big: bool,
    masks: Option<&'a Masks>,
}

/// State at a verified active frame, reconstructed entirely from public input.
#[derive(Clone, Copy)]
pub(super) struct Continuing {
    f: Flight,
    key: Input,
    entry: Entry,
}

impl<'a> Motion<'a> {
    pub fn new(board: &'a Board, block: Block, rules: Physics) -> Self {
        let big = rules.mode == Mode::Shirase && rules.level >= 1300;
        let top = if big {
            9
        } else {
            match rules.mode {
                Mode::Shirase | Mode::TiMaster => 19,
                Mode::AeMaster => 20,
                Mode::Shiranui => 21,
            }
        };
        let lower = if block.piece == Piece::I {
            !rules.mode.ti()
        } else {
            rules.style == Style::Srs
        };
        let y = top - i8::from(lower);
        let start = Pose {
            x: if big { 1 } else { 4 },
            y,
            r: block.turn % 4,
        };
        Self {
            board,
            piece: block.piece,
            start,
            forms: rotation::forms(block.piece, rules.style),
            rules,
            big,
            masks: None,
        }
    }

    // Only the route generator uses masks. Replaying an action always
    // checks individual cells and descends one row at a time.
    fn masks(&self) -> Masks {
        let width = if self.big { 5 } else { 10 };
        let free: [u32; 10] = std::array::from_fn(|x| {
            if !self.big {
                return !self.board.0[x] as u32 & ((1 << 26) - 1);
            }
            if x >= width {
                return 0;
            }
            let taken = self.board.0[x * 2] | self.board.0[x * 2 + 1];
            (0..14).fold(0, |m, y| {
                m | ((u32::from(taken & (3 << (y * 2)) == 0)) << y)
            })
        });
        self.forms.map(|shape| {
            std::array::from_fn(|i| {
                let mut allowed = u32::MAX;
                for (dx, dy) in shape {
                    let x = (i as i8 - 1 + dx) as usize;
                    if x >= width {
                        return 0;
                    }
                    allowed &= if dy < 0 {
                        free[x] << (-dy)
                    } else {
                        free[x] >> dy
                    };
                }
                allowed
            })
        })
    }

    #[inline]
    fn occupied(&self, x: i8, y: i8) -> bool {
        if self.big {
            if !(0..5).contains(&x) || !(0..14).contains(&y) {
                return true;
            }
            let x = x as usize * 2;
            return (self.board.0[x] | self.board.0[x + 1]) & (3 << (2 * y)) != 0;
        }
        !(0..10).contains(&x) || !(0..26).contains(&y) || self.board.0[x as usize] & (1 << y) != 0
    }

    #[inline]
    fn fits(&self, p: Pose) -> bool {
        if let Some(m) = self.masks {
            return (-1..=10).contains(&p.x)
                && (0..32).contains(&p.y)
                && m[p.r as usize][(p.x + 1) as usize] & (1 << p.y) != 0;
        }
        self.forms[p.r as usize]
            .iter()
            .all(|&(x, y)| !self.occupied(p.x + x, p.y + y))
    }

    pub(super) fn after_irs(&self, irs: i8) -> Result<Frame, String> {
        let f = self
            .spawn(Entry { x: 0, irs, late: 0 })
            .ok_or("blocked spawn before hold")?;
        Ok(self.sample(f.pose, 0))
    }

    fn spawn(&self, entry: Entry) -> Option<Flight> {
        let mut charge = self.rules.charge;
        if entry.late > 0
            && (self.rules.controls.is_none() || entry.late >= self.rules.entry_window())
        {
            return None;
        }
        if self.rules.controls.is_some() {
            if entry.irs.unsigned_abs() > self.rules.rotation_keys()
                || entry.irs != 0 && !self.rules.can_buffer()
                || entry.x != 0 && self.rules.entry_window() == 0
            {
                return None;
            }
            // Release all buttons at the start of ARE. A completed precharge
            // repeats on the first active update, regardless of ARR.
            if self.rules.entry > 0 {
                charge = Charge::default();
                charge.advance(
                    entry.x,
                    self.rules.entry_window() - entry.late,
                    self.rules.speed.das.saturating_sub(1),
                );
            }
        } else {
            charge.advance(entry.x, self.rules.entry, self.rules.speed.das);
        }
        let turned = self.start.turned(entry.irs);
        let pose = if self.fits(turned) {
            turned
        } else if self.fits(self.start) {
            self.start
        } else {
            return None;
        };
        let mut f = Flight {
            pose,
            charge,
            fraction: 0,
            grounded: 0,
            moves: 0,
            turns: 0,
            floored: false,
            forced: false,
            kick: 0,
        };
        self.fall(&mut f, self.rules.speed.gravity);
        Some(f)
    }

    #[inline]
    fn fall(&self, f: &mut Flight, gravity: u16) -> bool {
        let total = gravity as u32 + f.fraction as u32;
        f.fraction = total as u8;
        let mut rows = total >> 8;
        let initial = f.pose.y;
        let grounded = if let Some(m) = self.masks {
            let valid = m[f.pose.r as usize][(f.pose.x + 1) as usize];
            // Count contiguous valid anchors downwards, including this one.
            let available = (valid << (31 - initial)).leading_ones() - 1;
            f.pose.y -= rows.min(available) as i8;
            rows >= available
        } else {
            while rows > 0 && self.fits(f.pose.shift(0, -1)) {
                f.pose.y -= 1;
                rows -= 1;
            }
            rows > 0 || !self.fits(f.pose.shift(0, -1))
        };
        if f.pose.y < initial {
            f.grounded = 0;
            f.kick = 0;
            if self.rules.style == Style::Ars {
                f.moves = 0;
                f.turns = 0;
            }
        }
        grounded
    }

    fn reset(&self, f: &mut Flight, turn: bool) {
        let (moves, turns) = self.rules.resets();
        if f.moves >= moves || f.turns >= turns {
            return;
        }
        if turn {
            f.turns += 1;
        } else {
            f.moves += 1;
        }
        if self.rules.mode.ti() && (f.turns >= turns || f.moves >= moves) {
            f.forced = true;
        }
        f.grounded = 0;
    }

    /// Rotation, horizontal movement, drop, gravity, lock. A DAS repeat is
    /// distinguished from a new press even when both translate by one column.
    fn step(&self, f: &mut Flight, key: Input) -> bool {
        self.turn(f, key.turn);
        self.translate(f, key)
    }

    fn turn(&self, f: &mut Flight, turn: i8) {
        for _ in 0..turn.unsigned_abs() {
            let Some((p, k, floor)) = self.rotate(f.pose, turn.signum(), f.floored) else {
                break;
            };
            if f.grounded > 0 {
                self.reset(f, true);
            }
            f.forced |= self.rules.mode.ti() && f.floored;
            f.floored |= floor;
            f.pose = p;
            f.kick = k;
        }
    }

    #[inline]
    fn translate(&self, f: &mut Flight, key: Input) -> bool {
        let speed = self.rules.speed;
        let tap = key.x != f.charge.dir;
        // At DAS the next repeat is due. Higher ticks encode the intervening
        // ARR frames. Preserve the phase through a wall or diagonal input.
        if let Some(c) = self.rules.controls
            && !tap
            && key.x != 0
            && f.charge.ticks >= speed.das
        {
            f.charge.ticks = if f.charge.ticks - speed.das + 1 >= c.arr {
                speed.das
            } else {
                f.charge.ticks + 1
            };
        } else {
            f.charge.advance(key.x, 1, speed.das);
        }
        if key.x != 0 && key.drop == Drop::None && (tap || f.charge.ticks == speed.das) {
            let next = f.pose.shift(key.x, 0);
            if self.fits(next) {
                if f.grounded > 0 && (tap || self.rules.mode.ti() || self.rules.legacy) {
                    self.reset(f, false);
                }
                f.pose = next;
                f.kick = 0;
            }
        }
        let gravity = match key.drop {
            Drop::Up | Drop::ExtraUp => 26 * 256,
            Drop::Down | Drop::ExtraDown => speed.gravity.max(256),
            Drop::None => speed.gravity,
        };
        let grounded = self.fall(f, gravity);
        if !grounded {
            return false;
        }
        f.grounded = f.grounded.saturating_add(1);
        f.forced
            || f.grounded >= speed.lock
            || key.drop == Drop::ExtraUp
            || key.drop == self.commit_key()
    }

    fn commit_key(&self) -> Drop {
        if self.rules.style == Style::Srs {
            Drop::Up
        } else {
            Drop::Down
        }
    }

    fn cells(&self, p: Pose) -> [(u8, u8); 4] {
        let scale = if self.big { 2 } else { 1 };
        let mut cells = self.forms[p.r as usize]
            .map(|(x, y)| (((p.x + x) * scale) as u8, ((p.y + y) * scale) as u8));
        cells.sort_unstable();
        cells
    }

    fn sample(&self, p: Pose, frame: u32) -> Frame {
        Frame {
            frame,
            block: Block {
                piece: self.piece,
                turn: p.r,
            },
            cells: self.cells(p),
        }
    }

    fn lock(&self, f: Flight, active: u16, drop: Drop) -> Lock {
        let p = f.pose;
        let mut spin = Spin::None;
        if self.piece == Piece::T && f.kick != 0 {
            let corners =
                [(-1, 1), (1, 1), (1, -1), (-1, -1)].map(|(x, y)| self.occupied(p.x + x, p.y + y));
            if corners.iter().filter(|&&c| c).count() >= 3 {
                let front = (p.r as usize + if self.rules.style == Style::Ars { 2 } else { 0 }) % 4;
                spin = if f.kick == 5 || corners[front] && corners[(front + 1) % 4] {
                    Spin::Full
                } else {
                    Spin::Mini
                };
            }
        }
        Lock {
            cells: self.cells(p),
            big: self.big,
            active,
            extra: matches!(drop, Drop::ExtraUp | Drop::ExtraDown),
            charge: f.charge,
            spin,
        }
    }

    pub fn replay(&self, path: &Path) -> Result<Lock, String> {
        self.observe(path, |_| {})
    }

    pub(super) fn observe(&self, path: &Path, visit: impl FnMut(Frame)) -> Result<Lock, String> {
        self.follow(path, visit)?
            .1
            .ok_or_else(|| "piece did not lock".into())
    }

    pub(super) fn prefix(&self, path: &Path) -> Result<(Option<Continuing>, Frame), String> {
        let (f, lock) = self.follow(path, |_| {})?;
        let key = path
            .inputs
            .last()
            .copied()
            .unwrap_or_else(|| path.entry.held());
        let frame = self.sample(f.pose, path.inputs.len() as u32);
        Ok((
            lock.is_none().then_some(Continuing {
                f,
                key,
                entry: path.entry,
            }),
            frame,
        ))
    }

    fn follow(
        &self,
        path: &Path,
        mut visit: impl FnMut(Frame),
    ) -> Result<(Flight, Option<Lock>), String> {
        let max_turn = if self.rules.mode.ti() { 1 } else { 2 };
        if path.entry.x.unsigned_abs() > 1
            || path.entry.irs.unsigned_abs() > max_turn
            || path.inputs.len() > u16::MAX as usize
        {
            return Err("invalid entry or path length".into());
        }
        let mut f = self
            .spawn(path.entry)
            .ok_or("blocked spawn or unavailable entry input")?;
        visit(self.sample(f.pose, 0));
        let mut prev = path.entry.held();
        for (i, &key) in path.inputs.iter().enumerate() {
            if key.x.unsigned_abs() > 1
                || key.turn.unsigned_abs() > max_turn
                || !self.rules.accepts(prev, key)
                || key.x != 0 && key.drop != Drop::None && !self.rules.diagonals
                || matches!(key.drop, Drop::ExtraUp | Drop::ExtraDown)
                    && (self.rules.mode.ti() || self.rules.style != Style::Ars)
            {
                return Err(format!("invalid input at frame {}", i + 1));
            }
            let locked = self.step(&mut f, key);
            prev = key;
            visit(self.sample(f.pose, i as u32 + 1));
            if locked {
                if i + 1 != path.inputs.len() {
                    return Err(format!("extra input after lock on frame {}", i + 1));
                }
                return Ok((f, Some(self.lock(f, (i + 1) as u16, key.drop))));
            }
        }
        Ok((f, None))
    }
}
