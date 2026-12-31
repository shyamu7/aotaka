//! One decision boundary per lock. Level is the level of the incoming piece.
//! Time is the last lock timestamp. The pending entry delay is charged exactly once.
use super::{Block, Charge, Frame, Lock, Mode, Motion, Path, Physics, Speed, Style, TiGrade};
use crate::Board;
use serde::{Deserialize, Serialize};

pub(super) const ROLL_FRAMES: u32 = 3238;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Playing,
    Big,
    Fading,
    Invisible,
    Complete,
    Torikan,
    TopOut,
}

impl Phase {
    pub fn terminal(self) -> bool {
        matches!(self, Self::Complete | Self::Torikan | Self::TopOut)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub hold: bool,
    pub path: Path,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub block: Block,
    pub consumed: u8,
    pub lock: Lock,
    pub lines: u8,
    pub raised: bool,
    /// The deadline occurred before the proposed lock. No minos were placed.
    pub expired: bool,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Choice {
    pub block: Block,
    pub consumed: u8,
    pub stored: Option<Block>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Position {
    pub mode: Mode,
    pub style: Style,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub controls: Option<super::Controls>,
    /// Steam WORLD and CLASSIC BIG, observed pivot x=5. Older offline traces spawn one cell left.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub centered_big: bool,
    pub board: Board,
    pub hold: Option<Block>,
    pub charge: Charge,
    pub entry: u8,
    pub level: u16,
    pub phase: Phase,
    pub frames: u32,
    pub roll: u32,
    pub section_start: u32,
    pub regrets: u8,
    pub rise: u8,
    pub locks: u32,
    pub lines: u32,
    pub ti: TiGrade,
}

impl Position {
    pub fn new(mode: Mode, style: Style, level: u16) -> Self {
        let phase = if mode == Mode::Shirase && level >= 1300 {
            Phase::Big
        } else {
            Phase::Playing
        };
        Self {
            mode,
            style,
            controls: None,
            centered_big: false,
            level,
            phase,
            board: Board::default(),
            hold: None,
            charge: Charge::default(),
            entry: 0,
            frames: 0,
            roll: 0,
            section_start: 0,
            regrets: 0,
            rise: 0,
            locks: 0,
            lines: 0,
            ti: TiGrade {
                enrolled: mode == Mode::TiMaster,
                ..Default::default()
            },
        }
    }

    pub fn physics(&self) -> Physics {
        let mut speed = match self.mode {
            Mode::TiMaster if self.frames >= 15 * 60 * 60 => Speed::shirase(600),
            Mode::TiMaster => Speed::ti_master(self.level + self.ti.cools as u16 * 100),
            Mode::Shirase => Speed::shirase(self.level),
        };
        if let Some(das) = self.controls.and_then(|v| v.das) {
            speed.das = das;
        }
        Physics {
            controls: self.controls,
            centered_big: self.centered_big,
            mode: self.mode,
            style: self.style,
            level: self.level,
            speed,
            entry: self.entry,
            charge: self.charge,
        }
    }

    /// Cambridge Survival A3 getSkin. Monochrome cells still collide normally.
    pub fn bone_blocks(&self) -> bool {
        self.mode == Mode::Shirase && self.level >= 1000
    }

    pub fn grade(&self) -> String {
        if self.mode == Mode::TiMaster {
            return TiGrade::name(self.ti.awarded(self.phase == Phase::Complete));
        }
        let grade = (self.level / 100).saturating_sub(self.regrets as u16);
        if grade == 0 {
            "-".into()
        } else {
            format!("S{grade}")
        }
    }

    pub(super) fn choose(&self, visible: &[Block], hold: bool) -> Option<Choice> {
        let &current = visible.first()?;
        if !hold {
            return Some(Choice {
                block: current,
                stored: self.hold,
                consumed: 1,
            });
        }
        if !self.physics().can_buffer() {
            return None;
        }
        let (block, consumed) = match self.hold {
            Some(piece) => (piece, 1),
            None => (*visible.get(1)?, 2),
        };
        Some(Choice {
            block,
            consumed,
            stored: Some(current),
        })
    }

    pub fn check_visible(&self, visible: &[Block]) -> Result<(), String> {
        if visible.is_empty() || visible.len() > 4 {
            return Err("provide the current block and at most the visible NEXT slots".into());
        }
        if visible.iter().any(|b| b.turn != 0) {
            return Err("Ti requires default spawn turns".into());
        }
        self.validate()
    }

    pub(super) fn has_lock(&self, visible: &[Block]) -> bool {
        [false, true].into_iter().any(|hold| {
            self.choose(visible, hold).is_some_and(|c| {
                !Motion::new(&self.board, c.block, self.physics())
                    .landings()
                    .is_empty()
            })
        })
    }

    pub fn validate(&self) -> Result<(), String> {
        if let Some(c) = self.controls {
            c.validate()?;
            if self.entry == 0 && self.charge != Charge::default() {
                return Err("controls require a neutral start when there is no entry delay".into());
            }
        }
        let max = match self.mode {
            Mode::Shirase => 1300,
            Mode::TiMaster => 999,
        };
        self.check_clocks()?;
        self.check_grade()?;
        if self.level > max || !self.phase_valid(max) || self.hold.is_some_and(|b| b.turn != 0) {
            return Err("inconsistent mode, hold or phase".into());
        }
        if full(&self.board) != 0 || self.board.0.iter().any(|c| c >> 21 != 0) {
            return Err("invalid playfield".into());
        }
        Ok(())
    }

    fn check_clocks(&self) -> Result<(), String> {
        if self.section_start > self.frames
            || self.frames > 10_000_000
            || self.roll > 100_000
            || self.locks > 1_000_000
            || self.lines > 4_000_000
        {
            return Err("invalid counters".into());
        }
        if self.rise > 20
            || self.regrets > 20
            || self.charge.dir.unsigned_abs() > 1
            || self.charge.ticks > self.controls.map_or(32, |c| 31 + c.arr)
        {
            return Err("invalid rise, regrets or DAS charge".into());
        }
        Ok(())
    }

    fn check_grade(&self) -> Result<(), String> {
        let t = &self.ti;
        if self.mode != Mode::TiMaster && *t != TiGrade::default() {
            return Err("MASTER grade outside MASTER".into());
        }
        if t.cools > 9
            || u16::from(t.cools) > self.level / 100
            || t.split.is_some() && (self.level >= 900 || self.level % 100 < 70)
        {
            return Err("invalid section progress".into());
        }
        if t.roll_points > 0 && self.level != 999 || self.phase == Phase::Fading && t.invisible() {
            return Err("invalid roll".into());
        }
        t.validate()
    }

    fn phase_valid(&self, max: u16) -> bool {
        match self.phase {
            Phase::Playing => self.level < max && self.roll == 0,
            Phase::Big => {
                self.mode == Mode::Shirase && self.level == 1300 && self.roll < ROLL_FRAMES
            }
            Phase::Fading | Phase::Invisible => {
                self.mode == Mode::TiMaster && self.level == 999 && self.roll < ROLL_FRAMES
            }
            Phase::Torikan => self.level == 500 || self.mode == Mode::Shirase && self.level == 1000,
            Phase::Complete | Phase::TopOut => true,
        }
    }

    /// Judge an action without invoking search or consuming any unseen pieces.
    pub fn play(&self, visible: &[Block], action: &Action) -> Result<(Self, Event), String> {
        self.judge(visible, action, |_| {})
    }

    /// Include intermediate observations on a continuous model clock. Frame
    /// zero of a path is the pose after entry and the initial gravity step.
    pub fn play_with_frames(
        &self,
        visible: &[Block],
        action: &Action,
    ) -> Result<(Self, Event, Vec<Frame>), String> {
        let mut frames = Vec::new();
        let (s, event) = self.judge(visible, action, |mut sample| {
            let elapsed = u32::from(self.entry) + sample.frame;
            if !self.expires_before_spawn()
                && self.deadline().is_none_or(|d| self.roll + elapsed <= d)
            {
                sample.frame = self.frames + elapsed + self.roll;
                frames.push(sample);
            }
        })?;
        Ok((s, event, frames))
    }

    fn judge(
        &self,
        visible: &[Block],
        action: &Action,
        visit: impl FnMut(Frame),
    ) -> Result<(Self, Event), String> {
        self.check_visible(visible)?;
        if self.phase.terminal() {
            return Err("position has ended".into());
        }
        let c = self
            .choose(visible, action.hold)
            .ok_or("hold disabled or preview unavailable")?;
        let lock =
            Motion::new(&self.board, c.block, self.physics()).observe(&action.path, visit)?;
        Ok(self.settle(c, lock))
    }

    pub(super) fn deadline(&self) -> Option<u32> {
        match self.phase {
            Phase::Big | Phase::Fading | Phase::Invisible => Some(ROLL_FRAMES),
            _ => None,
        }
    }

    pub(super) fn expires_before_spawn(&self) -> bool {
        self.deadline()
            .is_some_and(|limit| self.roll + self.entry as u32 >= limit)
    }

    pub(super) fn expire(&mut self) {
        let limit = self.deadline().expect("timed phase");
        if self.mode == Mode::TiMaster {
            self.ti.roll_clear(self.phase, 0, true);
        }
        self.roll = limit;
        self.phase = Phase::Complete;
    }

    pub(super) fn settle(&self, c: Choice, lock: Lock) -> (Self, Event) {
        let mut next = self.clone();
        let elapsed = self.entry as u32 + lock.active as u32;
        let speed = self.physics().speed;
        let mut event = Event {
            block: c.block,
            consumed: c.consumed,
            lock,
            lines: 0,
            raised: false,
            expired: false,
        };
        if let Some(limit) = self.deadline()
            && self.roll + elapsed > limit
        {
            event.expired = true;
            event.consumed = 0;
            next.expire();
            return (next, event);
        }
        next.hold = c.stored;
        next.charge = lock.charge;
        next.locks += 1;
        let lines = place(&mut next.board, lock);
        next.lines += lines as u32;
        event.lines = lines;
        next.entry = if lines == 0 {
            speed.are
        } else {
            speed.line_are + speed.clear
        };
        if matches!(self.phase, Phase::Big | Phase::Fading | Phase::Invisible) {
            next.roll = (self.roll + elapsed).min(ROLL_FRAMES);
            if next.roll == ROLL_FRAMES {
                next.phase = Phase::Complete;
            }
            if self.mode == Mode::TiMaster {
                next.ti
                    .roll_clear(self.phase, lines, next.phase == Phase::Complete);
            }
            return (next, event);
        }
        next.frames += elapsed;
        match self.mode {
            Mode::TiMaster => next.ti_master(&event),
            Mode::Shirase => next.shirase(&mut event),
        }
        (next, event)
    }

    fn shirase(&mut self, ev: &mut Event) {
        let before = self.level;
        let section = before / 100;
        self.level += [0, 1, 2, 4, 6][ev.lines as usize];
        if self.level / 100 > section {
            let limit = if section < 2 { 3600 } else { 3000 };
            self.regrets += u8::from(self.frames - self.section_start > limit);
            self.section_start = self.frames;
            let target = (section + 1) * 100;
            let half = if self.style == Style::Ars {
                8880
            } else {
                10980
            };
            if (target == 500 || target == 1000) && self.frames > half * (target as u32 / 500) {
                self.level = target;
                self.phase = Phase::Torikan;
                return;
            }
            if target == 1300 {
                self.level = target;
                self.phase = Phase::Big;
                self.board = Board::default();
                self.entry = 0;
                self.charge = Charge::default();
                return;
            }
        }
        if (500..1000).contains(&before) {
            self.rise = (self.rise + 1).saturating_sub(ev.lines);
            if self.level < 1000 && self.rise >= [20, 18, 10, 9, 8][self.level as usize / 100 - 5] {
                self.rise = 0;
                ev.raised = true;
                for col in &mut self.board.0 {
                    *col = (*col << 1) | (*col & 1);
                    if *col >> 21 != 0 {
                        *col &= (1 << 21) - 1;
                        self.phase = Phase::TopOut;
                    }
                }
            }
        }
        if self.level % 100 != 99 {
            self.level += 1;
        }
    }
}

fn place(board: &mut Board, lock: Lock) -> u8 {
    // Discard above-buffer minos before compacting. A simultaneous clear
    // cannot bring a discarded mino back into the 21-row Ti field.
    let size = if lock.big { 2 } else { 1 };
    for (x, y) in lock.cells {
        let mask = (((1u64 << size) - 1) << y) & ((1 << 21) - 1);
        for col in &mut board.0[x as usize..x as usize + size] {
            *col |= mask;
        }
    }
    let rows = full(board);
    remove(board, rows);
    rows.count_ones() as u8 / size as u8
}

pub(super) fn full(board: &Board) -> u64 {
    board.0.iter().fold(u64::MAX, |a, &b| a & b)
}

pub(super) fn remove(board: &mut Board, mut rows: u64) {
    while rows != 0 {
        let y = 63 - rows.leading_zeros();
        let mask = (1 << y) - 1;
        for col in &mut board.0 {
            *col = (*col & mask) | ((*col >> 1) & !mask);
        }
        rows ^= 1 << y;
    }
}
