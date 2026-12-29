//! Absolute Eye MASTER. Separate credited lines, collapsed rows and removed
//! minos. They differ both before and after the Cyclone transition.
use super::{
    Event, Phase, Position, Speed, Style,
    position::{full, remove},
};
use crate::{Board, Spin};
use serde::{Deserialize, Serialize};

const BOTTOM: u64 = (1 << 10) - 1;
const GONE: u8 = u8::MAX;
pub(super) const ENCORE: u32 = 65 * 60;

/// Community-reported minimum rewind levels, inclusive. The last title
/// covers everything below 1300. See docs/tgm-steam.md for evidence.
const ROUNDS: [(u16, &str); 15] = [
    (1960, "Rounds"),
    (1940, "Rounds-One"),
    (1920, "Rounds-Two"),
    (1900, "Rounds-Three"),
    (1850, "Rounds-Four"),
    (1800, "Rounds-Five"),
    (1750, "Rounds-Six"),
    (1700, "Rounds-Seven"),
    (1650, "Rounds-Eight"),
    (1600, "Rounds-Nine"),
    (1550, "Rounds-Ten"),
    (1480, "Rounds Sir Tristan"),
    (1370, "Rounds Sir Gawain"),
    (1300, "Rounds Sir Lancelot"),
    (0, "King of Rounds"),
];

/// A derived estimate for a successful END GAME. Keep it out of the v1
/// replay and the search objective so the assumptions can be revisited.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RoundsEstimate {
    pub rewind_level: u16,
    pub finish_ice: Option<u8>,
    pub base: &'static str,
    pub ice_bonus: Option<u8>,
    pub applied_bonus: Option<u8>,
    pub estimated: Option<&'static str>,
}

impl RoundsEstimate {
    /// Evaluate an already completed run. Missing ice data is not zero ice.
    pub fn for_clear(rewind_level: u16, finish_ice: Option<u8>) -> Result<Self, String> {
        if rewind_level >= 2600 || finish_ice.is_some_and(|n| n > 220) {
            return Err("expected rewind level 0..2599 and frozen cell count 0..220".into());
        }
        let index = ROUNDS.partition_point(|&(low, _)| rewind_level < low);
        let ice_bonus = finish_ice.map(|n| 30u8.saturating_sub(n));
        let applied_bonus = ice_bonus.map(|n| n.min((ROUNDS.len() - 1 - index) as u8));
        Ok(Self {
            rewind_level,
            finish_ice,
            base: ROUNDS[index].1,
            ice_bonus,
            applied_bonus,
            estimated: applied_bonus.map(|n| ROUNDS[index + usize::from(n)].1),
        })
    }
}

impl Position {
    pub fn rounds_estimate(&self) -> Option<RoundsEstimate> {
        if self.mode != super::Mode::AeMaster
            || self.phase != Phase::Rounds
            || self.level != 2600
            || self.roll > ENCORE
            || self.ae.practice
        {
            return None;
        }
        RoundsEstimate::for_clear(self.ae.rewind_level?, self.ae.finish_ice).ok()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Medals {
    pub ac: u16,
    pub quads: u16,
    pub spins: u16,
    pub pikii: u16,
}

impl Medals {
    pub fn bonus(self) -> u16 {
        self.ac / 6 + self.quads / 10 + self.spins / 16 + self.pikii / 28
    }
    pub fn freeze_frames(self) -> u32 {
        2 + self.ac as u32 * 5 / 2 + self.quads as u32 + self.spins as u32 + self.pikii as u32 * 3
    }
}

/// At most four survivors per lock. A cell is y*10+x, 255 denotes a cleared mino.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Batch {
    pub at: u32,
    pub cells: [u8; 4],
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AeState {
    pub medals: Medals,
    pub paid: u64,
    pub ice: Board,
    pub pending: Vec<Batch>,
    pub practice: bool,
    pub rewind_level: Option<u16>,
    /// Frozen minos at first passage, before clearing the field for END GAME.
    pub finish_ice: Option<u8>,
}

pub(super) fn pikii(level: u16) -> bool {
    matches!(level,300..=399|500..=599|700..=999)
}

// Map a live mino through the same clears as the field. Delay compact encoding
// until after this step: a kicked I can extend above the 22 stored rows.
fn remap(x: u8, y: u8, mixed: u64, clean: u64, shave: bool) -> u8 {
    let bit = 1 << y;
    let down = (clean & (bit - 1)).count_ones() as u8 + u8::from(shave);
    if (mixed | clean) & bit != 0 || down > y || y - down >= 22 {
        GONE
    } else {
        (y - down) * 10 + x
    }
}

impl AeState {
    pub(super) fn expire(&mut self, frame: u32) {
        self.pending.retain(|batch| {
            if batch.at > frame {
                return true;
            }
            for i in batch.cells {
                if i != GONE {
                    self.ice.0[i as usize % 10] |= 1 << (i / 10);
                }
            }
            false
        });
    }

    /// Remove minos on mixed lines without moving the rest, compact clean
    /// clears, and finally shave the *new* bottom row if required.
    fn compact(&mut self, board: &mut Board, mixed: u64, clean: u64, shave: bool) {
        if mixed | clean == 0 {
            return;
        }
        for (col, ice) in board.0.iter_mut().zip(self.ice.0) {
            *col &= !mixed | ice;
        }
        for b in [&mut *board, &mut self.ice] {
            remove(b, clean);
            if shave {
                for col in &mut b.0 {
                    *col >>= 1;
                }
            }
        }
        self.pending.retain_mut(|batch| {
            for cell in &mut batch.cells {
                if *cell == GONE {
                    continue;
                }
                *cell = remap(*cell % 10, *cell / 10, mixed, clean, shave);
            }
            batch.cells != [GONE; 4]
        });
    }
}

impl Position {
    pub(super) fn cyclone(&self) -> bool {
        self.mode == super::Mode::AeMaster && (self.level >= 1000 || self.ae.rewind_level.is_some())
    }

    pub(super) fn master_ice(&self) -> bool {
        self.mode == super::Mode::AeMaster && (self.level >= 1300 || self.ae.rewind_level.is_some())
    }

    pub(super) fn ae_master(&mut self, ev: &mut Event, speed: Speed, elapsed: u32) {
        let before = self.level;
        let late = self.master_ice();
        let old = self.ae.medals;
        if late {
            self.ae.expire(self.frames);
        }
        for (x, y) in ev.lock.cells {
            self.board.0[x as usize] |= 1 << y;
        }
        let fresh = full(&self.board) & !self.ae.paid;
        ev.lines = fresh.count_ones() as u8;
        let tst = ev.lock.spin == Spin::Full && ev.lines == 3;
        let quad = ev.lines == 4;
        let mut line_delay = ev.lines > 0;
        if late {
            let mixed = fresh & self.ae.ice.0.iter().fold(0, |a, &b| a | b);
            let clean = fresh & !mixed;
            ev.partial = mixed.count_ones() as u8;
            ev.shaved = quad || tst;
            self.ae.compact(&mut self.board, mixed, clean, ev.shaved);
            let cells = ev
                .lock
                .cells
                .map(|(x, y)| remap(x, y, mixed, clean, ev.shaved));
            if cells != [GONE; 4] {
                self.ae.pending.push(Batch {
                    at: self.frames + old.freeze_frames(),
                    cells,
                });
            }
            line_delay = clean != 0 || quad;
        } else {
            let paid = if pikii(before) { fresh & BOTTOM } else { 0 };
            self.ae.paid |= paid;
            ev.pikii = paid.count_ones() as u8;
            remove(&mut self.board, fresh & !paid);
        }
        self.entry = if line_delay {
            speed.line_are + speed.clear
        } else if ev.lock.extra {
            speed.are.min(7)
        } else {
            speed.are
        };
        if ev.lines != 0 {
            let medals = &mut self.ae.medals;
            medals.pikii += ev.pikii as u16;
            medals.quads += u16::from(quad);
            medals.ac += u16::from(self.board == Board::default());
            medals.spins += u16::from(
                self.style == Style::Srs
                    && ev.lock.spin == Spin::Full
                    && (2..=3).contains(&ev.lines),
            );
            self.level += [0, 1, 2, 3, 6][ev.lines as usize] + old.bonus();
        }
        let encore = self.phase == Phase::Encore;
        if self.level < 2599 && (encore || self.level % 100 != 99) {
            self.level += 1;
        }
        self.level = self.level.min(2600);
        if before / 100 != self.level / 100 {
            ev.thawed = self.ae.paid.count_ones() as u8;
            remove(&mut self.board, self.ae.paid);
            self.ae.paid = 0;
            self.section_start = self.frames;
        }
        if encore {
            self.roll += elapsed;
        }
        // Local ceiling convention shared with SHIRANUI. A clean line
        // or bottom shave on this lock can rescue an otherwise high mino.
        self.check_ceiling();
        if self.phase == Phase::TopOut {
            return;
        }
        if self.level == 2600 {
            if !encore {
                self.ae.finish_ice =
                    Some(self.ae.ice.0.iter().map(|c| c.count_ones()).sum::<u32>() as u8);
            }
            self.phase = if encore && self.roll <= ENCORE {
                Phase::Rounds
            } else if !encore && !self.ae.practice && self.frames <= 435 * 60 {
                Phase::Rewind
            } else {
                Phase::Complete
            };
        } else if encore && self.roll >= ENCORE {
            self.phase = Phase::Complete;
        }
    }

    /// Resume from a past lock supplied by the local run/trace timeline.
    /// No future pieces are stored in a position.
    pub fn rewind(&self, past: &Self) -> Result<Self, String> {
        if self.phase != Phase::Rewind
            || past.mode != self.mode
            || past.style != self.style
            || past.phase != Phase::Playing
        {
            return Err("invalid rewind point".into());
        }
        if self
            .frames
            .checked_sub(past.frames)
            .is_none_or(|span| span < ENCORE)
        {
            return Err(
                "missing 65 s of history before the finish; start earlier or use --practice".into(),
            );
        }
        let mut n = self.clone();
        n.level = past.level;
        n.ae.rewind_level = Some(past.level);
        n.ae.ice = Board::default();
        n.ae.pending.clear();
        n.ae.paid = 0;
        n.board = past.board;
        remove(&mut n.board, past.ae.paid);
        n.hold = past.hold;
        n.entry = 0;
        n.charge = Default::default();
        n.roll = 0;
        n.phase = Phase::Encore;
        Ok(n)
    }
}

impl Speed {
    pub fn ae_master(level: u16, style: Style) -> Self {
        let ars = style == Style::Ars;
        let das = match level {
            0..=299 if ars => 10,
            0..=500 if !ars => 12,
            501..=800 if !ars => 10,
            2301.. => 4,
            _ => 8,
        };
        Self::from_row(
            5120,
            match level {
                0..=98 => [12, 8, das, 20, 6],
                99 => [12, 8, das, 20, 5],
                100..=198 => [12, 7, das, 20, 5],
                199 => [12, 7, das, 20, 4],
                200..=299 => [12, 6, das, 20, 4],
                300..=399 => [10, 6, das, 20, 4],
                400..=498 => [9, 6, das, 19, 4],
                499..=500 => [9, 6, das, 19, 3],
                501..=599 => [8, 5, das, 19, 3],
                600..=699 => [7, 5, das, 16, 3],
                700..=799 => [7, 5, das, 14, 3],
                800..=899 => [7, 5, das, 12, 3],
                900..=999 => [6, 5, das, 10, 3],
                1000..=1799 => [12, 10, das, 16, 3],
                1800..=1899 => [12, 10, das, 14, 3],
                1900..=1999 => [12, 10, das, 12, 3],
                _ => [12, 10, das, 10, 3],
            },
        )
    }
}
