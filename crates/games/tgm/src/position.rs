//! One decision boundary per lock. Level is the level of the incoming piece.
//! Time is the last lock timestamp. The pending entry delay is charged exactly once.
use super::{
    AeState, Block, Charge, Frame, Lock, Mode, Motion, Path, Physics, Speed, Style, TiGrade,
};
use crate::Board;
use serde::{Deserialize, Serialize};

pub(super) const ROLL_FRAMES: u32 = 3238;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    Playing,
    Big,
    Fading,
    Invisible,
    Rewind,
    Encore,
    Rounds,
    Complete,
    Torikan,
    TopOut,
}

impl Phase {
    pub fn terminal(self) -> bool {
        matches!(
            self,
            Self::Complete | Self::Torikan | Self::TopOut | Self::Rewind | Self::Rounds
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub hold: bool,
    /// Optional observed Cyclone IRS *before* an active hold. None means
    /// immediate IHS followed by the incoming piece's normal entry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_hold_irs: Option<i8>,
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
    pub pikii: u8,
    pub thawed: u8,
    pub partial: u8,
    pub shaved: bool,
    /// The deadline occurred before the proposed lock. No minos were placed.
    pub expired: bool,
    pub attack: u8,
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
    pub legacy: bool,
    pub diagonals: bool,
    pub no_hold: bool,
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
    pub ae: AeState,
    pub vs: super::VsState,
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
            level,
            phase,
            legacy: false,
            diagonals: false,
            no_hold: false,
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
            ae: AeState::default(),
            vs: super::VsState::default(),
        }
    }

    pub fn physics(&self) -> Physics {
        let mut speed = match self.mode {
            Mode::TiMaster if self.frames >= 15 * 60 * 60 => Speed::shirase(600),
            Mode::TiMaster => Speed::ti_master(self.level + self.ti.cools as u16 * 100),
            Mode::AeMaster => Speed::ae_master(self.level, self.style),
            Mode::Shiranui => Speed::shiranui(self.level, self.style),
            Mode::Shirase => Speed::shirase(self.level),
        };
        if self.legacy && !self.mode.ti() {
            speed.das += 2;
        }
        if let Some(das) = self.controls.and_then(|v| v.das) {
            speed.das = das;
        }
        Physics {
            controls: self.controls,
            mode: self.mode,
            style: self.style,
            level: self.level,
            speed,
            entry: self.entry,
            charge: self.charge,
            legacy: self.legacy,
            diagonals: self.diagonals,
        }
    }

    pub fn grade(&self) -> String {
        if self.mode == Mode::Shiranui || self.ae.practice {
            return "-".to_owned();
        }
        if self.mode == Mode::AeMaster {
            return if self.phase == Phase::Rounds {
                "GM Rounds"
            } else if self.level >= 2600 && self.phase != Phase::TopOut
                || self.ae.rewind_level.is_some()
            {
                "GM"
            } else if self.level >= 1100 {
                "MASTER"
            } else {
                "-"
            }
            .to_owned();
        }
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
        if self.no_hold || !self.physics().can_buffer() {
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
        if visible.is_empty() || visible.len() > if self.mode.ti() { 4 } else { 7 } {
            return Err("provide the current block and at most the visible NEXT slots".into());
        }
        let cyclone = self.cyclone();
        if visible
            .iter()
            .enumerate()
            .any(|(i, b)| b.turn > 3 || b.turn != 0 && (!cyclone || i > 1))
        {
            return Err("only current and NEXT1 can have a visible Cyclone turn".into());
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

    pub(super) fn check_ceiling(&mut self) {
        for col in &mut self.board.0 {
            if *col >> 22 != 0 {
                self.phase = Phase::TopOut;
                *col &= (1 << 22) - 1;
            }
        }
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
            Mode::TiMaster | Mode::Shiranui => 999,
            Mode::AeMaster => 2600,
        };
        if self.level > max
            || self.section_start > self.frames
            || self.frames > 10_000_000
            || self.roll > 100_000
            || self.locks > 1_000_000
            || self.lines > 4_000_000
            || self.rise > 20
            || self.regrets > 20
            || self.charge.dir.unsigned_abs() > 1
            || self.charge.ticks > self.controls.map_or(32, |c| 31 + c.arr)
            || self.hold.is_some_and(|b| b.turn > 3)
            || self.ti.cools > 9
            || self.ti.cools as u16 > self.level / 100
            || self.ti.split.is_some() && (self.level >= 900 || self.level % 100 < 70)
            || self.ti.internal > 31
            || self.ti.points > 99
            || self.ti.roll_points > 30000
            || self.ti.roll_points > 0 && self.level != 999
            || self.phase == Phase::Fading && self.ti.invisible()
            || self.ti.qualified > 32
            || self.ti.exam.is_some_and(|v| {
                !self.ti.enrolled
                    || v > 32
                    || v <= self.ti.qualified
                    || v == 32 && self.ti.qualified != 31
            })
            || self.ti.previous.is_some_and(|v| v > 3120)
            || self.ti.split.is_some_and(|v| v > 3120)
            || self.ti.after_regret.is_some_and(|v| v > 17)
        {
            return Err("invalid timing, level or grade".into());
        }
        let m = self.ae.medals;
        let phase_ok = match self.phase {
            Phase::Playing => self.level < max && self.roll == 0 && self.ae.rewind_level.is_none(),
            Phase::Big => {
                self.mode == Mode::Shirase && self.level == 1300 && self.roll < ROLL_FRAMES
            }
            Phase::Fading | Phase::Invisible => {
                self.mode == Mode::TiMaster && self.level == 999 && self.roll < ROLL_FRAMES
            }
            Phase::Encore => {
                self.mode == Mode::AeMaster
                    && self.level < 2600
                    && self.ae.rewind_level.is_some()
                    && self.roll < super::ae::ENCORE
            }
            Phase::Rewind | Phase::Rounds => self.mode == Mode::AeMaster && self.level == 2600,
            Phase::Torikan => {
                self.mode.ti() && self.level == 500
                    || self.mode == Mode::Shirase && self.level == 1000
            }
            Phase::Complete | Phase::TopOut => true,
        };
        if !phase_ok
            || self.mode.ti() && (self.legacy || self.diagonals || self.no_hold)
            || self.no_hold && self.hold.is_some()
            || self.mode != Mode::AeMaster && self.ae != AeState::default()
            || self
                .ae
                .finish_ice
                .is_some_and(|n| n > 220 || self.level < 2600 && self.ae.rewind_level.is_none())
            || self
                .ae
                .rewind_level
                .is_some_and(|l| self.ae.practice || l > self.level)
            || self.mode != Mode::Shiranui && self.vs != super::VsState::default()
            || self.mode != Mode::TiMaster && self.ti != TiGrade::default()
            || self.hold.is_some_and(|b| b.turn != 0 && !self.cyclone())
        {
            return Err("inconsistent mode, controls or phase".into());
        }
        if [m.quads, m.ac, m.spins, m.pikii].iter().any(|&v| v > 3000)
            || self.ae.pending.len() > 220
            || !self.master_ice()
                && (!self.ae.pending.is_empty() || self.ae.ice != Board::default())
            || self.ae.paid != 0 && (!super::ae::pikii(self.level) || self.master_ice())
            || self.ae.paid >> 10 != 0
            || full(&self.board) != self.ae.paid
            || self
                .board
                .0
                .iter()
                .any(|&c| c >> if self.mode.ti() { 21 } else { 22 } != 0)
            || self
                .board
                .0
                .iter()
                .zip(self.ae.ice.0)
                .any(|(&c, f)| f & !c != 0)
        {
            return Err("invalid playfield or freeze state".into());
        }
        let mut tagged = self.ae.ice;
        for batch in &self.ae.pending {
            if batch.at <= self.frames || batch.cells == [255; 4] {
                return Err("invalid freeze deadline or empty batch".into());
            }
            for i in batch.cells {
                if i == 255 {
                    continue;
                }
                let x = i as usize % 10;
                let b = 1u64 << (i / 10);
                if self.board.0[x] & b == 0 || tagged.0[x] & b != 0 {
                    return Err("freeze batch references an absent or repeated mino".into());
                }
                tagged.0[x] |= b;
            }
        }
        Ok(())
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
                sample.frame = self.frames + elapsed + if self.mode.ti() { self.roll } else { 0 };
                frames.push(sample);
            }
        })?;
        Ok((s, event, frames))
    }

    fn judge(
        &self,
        visible: &[Block],
        action: &Action,
        mut visit: impl FnMut(Frame),
    ) -> Result<(Self, Event), String> {
        self.check_visible(visible)?;
        if self.phase.terminal() {
            return Err("position has ended".into());
        }
        let mut c = self
            .choose(visible, action.hold)
            .ok_or("hold disabled or preview unavailable")?;
        let mut physics = self.physics();
        if let Some(irs) = action.pre_hold_irs {
            if self.controls.is_some() {
                return Err("active Hold after IRS is not scheduled in controls mode".into());
            }
            if !action.hold
                || !self.cyclone()
                || !(1..=2).contains(&irs.unsigned_abs())
                || action.path.entry != Default::default()
            {
                return Err("pre_hold_irs needs Cyclone, hold and neutral second entry".into());
            }
            let first = Motion::new(&self.board, visible[0], physics).after_irs(irs)?;
            c.stored = Some(first.block);
            visit(first);
            // Local input convention: holding the spawned piece costs one
            // neutral frame. The replacement gets no second ARE or IRS.
            physics.entry = 0;
            physics.charge = Charge::default();
        }
        let mut lock =
            Motion::new(&self.board, c.block, physics).observe(&action.path, |mut f| {
                f.frame += u32::from(action.pre_hold_irs.is_some());
                visit(f);
            })?;
        if action.pre_hold_irs.is_some() {
            lock.active = lock
                .active
                .checked_add(1)
                .ok_or("active hold path too long")?;
        }
        Ok(self.settle(c, lock))
    }

    pub(super) fn deadline(&self) -> Option<u32> {
        match self.phase {
            Phase::Big | Phase::Fading | Phase::Invisible => Some(ROLL_FRAMES),
            Phase::Encore => Some(super::ae::ENCORE),
            _ => None,
        }
    }

    pub(super) fn expires_before_spawn(&self) -> bool {
        self.deadline()
            .is_some_and(|limit| self.roll + self.entry as u32 >= limit)
    }

    pub(super) fn expire(&mut self) {
        let limit = self.deadline().expect("timed phase");
        if self.phase == Phase::Encore {
            self.frames += limit.saturating_sub(self.roll);
            self.ae.expire(self.frames);
        }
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
            pikii: 0,
            thawed: 0,
            partial: 0,
            shaved: false,
            expired: false,
            attack: 0,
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
        if self.mode == Mode::AeMaster {
            next.frames += elapsed;
            next.ae_master(&mut event, speed, elapsed);
            next.lines += event.lines as u32;
            return (next, event);
        }
        let lines = if self.mode == Mode::Shiranui {
            next.board.lock_rows(&lock.cells).count_ones() as u8
        } else {
            place(&mut next.board, lock)
        };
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
            Mode::Shiranui => next.shiranui(&mut event),
            Mode::AeMaster => unreachable!(),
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
