//! Ti MASTER. Grade units in the roll are hundredths of a displayed grade.
//! Timing and promotion assumptions are documented in docs/tgm-steam.md.
use super::{Event, Phase, Position, Speed};
use crate::Board;
use serde::{Deserialize, Serialize};

const BOOST: [u8; 18] = [
    0, 1, 2, 3, 4, 5, 7, 9, 12, 15, 18, 19, 20, 23, 25, 27, 29, 31,
];
const COOL: [u32; 9] = [52, 52, 49, 45, 45, 42, 42, 38, 38];
const REGRET: [u32; 10] = [90, 75, 75, 68, 60, 60, 50, 50, 50, 50];
const COMBO: [[u16; 4]; 10] = [
    [10, 10, 10, 10],
    [10, 12, 14, 15],
    [10, 12, 15, 18],
    [10, 14, 16, 20],
    [10, 14, 17, 22],
    [10, 14, 18, 23],
    [10, 14, 19, 24],
    [10, 15, 20, 25],
    [10, 15, 21, 26],
    [10, 20, 25, 30],
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TiGrade {
    pub internal: u8,
    pub points: u8,
    pub decay: u8,
    pub combo: u8,
    pub cools: u8,
    /// Pending and previous successful x70 splits in frames.
    pub split: Option<u32>,
    pub previous: Option<u32>,
    pub after_regret: Option<u8>,
    pub roll_points: u16,
    /// Local account assumptions. Never infer a GM exam from the board.
    pub enrolled: bool,
    pub qualified: u8,
    pub exam: Option<u8>,
}

impl TiGrade {
    pub(super) fn invisible(&self) -> bool {
        self.enrolled && self.cools == 9 && self.internal >= 27
    }

    pub fn boost(&self) -> u8 {
        BOOST.partition_point(|&level| level <= self.internal) as u8 - 1
    }

    pub fn potential(&self) -> u8 {
        let ceiling = if self.cools == 9 && self.internal >= 31 && self.roll_points >= 600 {
            32
        } else {
            31
        };
        (self.boost() as u16 + self.cools as u16 + self.roll_points / 100).min(ceiling) as u8
    }

    /// Eligibility, not a guarantee that an exam will be offered.
    pub fn exam_target(&self, mut recent: [u8; 7]) -> Option<u8> {
        recent.sort_unstable();
        let avg = recent[3..6].iter().map(|&x| x as u16).sum::<u16>() / 3;
        let target = (avg.min(32) as u8).min(if self.qualified < 31 { 31 } else { 32 });
        (target > self.qualified).then_some(target)
    }

    pub fn awarded(&self, complete: bool) -> u8 {
        let gm = complete
            && self.enrolled
            && self.cools == 9
            && self.internal >= 31
            && self.roll_points >= 600
            && (self.qualified == 32 || self.qualified == 31 && self.exam == Some(32));
        self.potential().min(if gm { 32 } else { 31 })
    }

    pub fn name(grade: u8) -> String {
        match grade {
            0..=8 => (9 - grade).to_string(),
            9..=17 => format!("S{}", grade - 8),
            18..=26 => format!("m{}", grade - 17),
            27..=32 => ["Master", "MK", "MV", "MO", "MM", "GM"][(grade - 27) as usize].to_string(),
            _ => "unknown".to_owned(),
        }
    }

    pub(super) fn validate(&self) -> Result<(), String> {
        if self.internal > 31 || self.points > 99 || self.roll_points > 30000 || self.qualified > 32
        {
            return Err("invalid grade".into());
        }
        if self.exam.is_some_and(|v| {
            !self.enrolled || v > 32 || v <= self.qualified || v == 32 && self.qualified != 31
        }) {
            return Err("invalid exam".into());
        }
        if self.previous.is_some_and(|v| v > 3120)
            || self.split.is_some_and(|v| v > 3120)
            || self.after_regret.is_some_and(|v| v > 17)
        {
            return Err("invalid section history".into());
        }
        Ok(())
    }

    fn decay_points(&mut self, ev: &Event) {
        let rate = match self.internal {
            0 => 125,
            1..=2 => 80,
            3 => 50,
            4..=6 => 45,
            7..=11 => 40,
            12..=14 => 30,
            15..=19 => 20,
            20..=29 => 15,
            _ => 10,
        };
        if self.points > 0 && self.combo == 0 {
            let elapsed = self.decay as u32 + ev.lock.active as u32;
            self.points = (self.points as u32).saturating_sub(elapsed / rate) as u8;
            self.decay = if self.points == 0 {
                0
            } else {
                (elapsed % rate) as u8
            };
        }
    }
    fn add(&mut self, level: u16, ev: &Event) {
        self.decay_points(ev);
        if ev.lines == 0 {
            self.combo = 0;
            return;
        }
        let table: [u16; 4] = match self.internal {
            0 => [10, 20, 40, 50],
            1..=2 => [10, 20, 30, 40],
            3 => [10, 15, 30, 40],
            4 => [10, 15, 20, 40],
            5 => [5, 15, 20, 30],
            6 => [5, 10, 20, 30],
            7..=9 => [5, 10, 15, 30],
            _ => [2, 12, 13, 30],
        };
        let n = ev.lines as usize - 1;
        let mult = COMBO[self.combo.min(9) as usize][n];
        let gain = (table[n] * mult).div_ceil(10) * (1 + level / 250);
        if self.points as u16 + gain >= 100 {
            self.internal = (self.internal + 1).min(31);
            self.points = 0;
            self.decay = 0;
        } else {
            self.points += gain as u8;
        }
        if ev.lines >= 2 {
            self.combo = self.combo.saturating_add(1);
        }
    }

    fn penalize(&mut self) {
        let boost = self.boost();
        if boost > 0 && self.after_regret.is_none_or(|prev| boost >= prev + 2) {
            self.internal = BOOST[boost as usize] - 1;
            self.points = 0;
            self.decay = 0;
            self.after_regret = Some(boost - 1);
        }
    }

    pub(super) fn roll_clear(&mut self, phase: Phase, lines: u8, survived: bool) {
        let values = if phase == Phase::Invisible {
            [0, 10, 20, 30, 100, 160]
        } else {
            [0, 4, 8, 12, 26, 50]
        };
        self.roll_points += values[lines as usize] + if survived { values[5] } else { 0 };
    }
}

impl Position {
    pub(super) fn ti_master(&mut self, ev: &Event) {
        let before = self.level;
        let section = before as usize / 100;
        // The line-clear level belongs to this lock. Natural +1 belongs
        // to the following spawn. Do not let it inflate the grade multiplier.
        let cleared = (before + [0, 1, 2, 4, 6][ev.lines as usize]).min(999);
        self.ti.add(cleared, ev);
        self.level = cleared;
        if self.level % 100 != 99 && self.level < 998 {
            self.level += 1;
        }
        self.update_section(section, before, cleared);
        if before < 500 && self.level >= 500 && self.frames > 7 * 60 * 60 && self.ti.exam.is_none()
        {
            self.level = 500;
            self.phase = Phase::Torikan;
        }
        if self.level == 999 {
            self.phase = if self.ti.invisible() {
                Phase::Invisible
            } else {
                Phase::Fading
            };
            self.board = Board::default();
            self.charge = Default::default();
            self.entry = 0;
        }
    }
    fn update_section(&mut self, section: usize, before: u16, cleared: u16) {
        let elapsed = self.frames - self.section_start;
        if section < 9 && before % 100 < 70 && self.level as usize >= section * 100 + 70 {
            let limit = self
                .ti
                .previous
                .map_or(u32::MAX, |t| t + 120)
                .min(COOL[section] * 60);
            let split = if (cleared as usize) < section * 100 + 70 {
                elapsed + self.entry as u32
            } else {
                elapsed
            };
            self.ti.split = (split <= limit).then_some(split);
        }
        if self.level as usize / 100 > section || self.level == 999 {
            if self.ti.split.is_some() {
                self.ti.cools += 1;
            }
            self.ti.previous = self.ti.split.take();
            if elapsed > REGRET[section] * 60 {
                self.regrets += 1;
                self.ti.penalize();
            }
            self.section_start = self.frames;
        }
    }
}

impl Speed {
    pub fn ti_master(speed: u16) -> Self {
        const G: &[(u16, u16)] = &[
            (0, 4),
            (30, 6),
            (35, 8),
            (40, 10),
            (50, 12),
            (60, 16),
            (70, 32),
            (80, 48),
            (90, 64),
            (100, 80),
            (120, 96),
            (140, 112),
            (160, 128),
            (170, 144),
            (200, 4),
            (220, 32),
            (230, 64),
            (233, 96),
            (236, 128),
            (239, 160),
            (243, 192),
            (247, 224),
            (251, 256),
            (300, 512),
            (330, 768),
            (360, 1024),
            (400, 1280),
            (420, 1024),
            (450, 768),
            (500, 5120),
        ];
        let g = G[G.partition_point(|&(lv, _)| lv <= speed) - 1].1;
        Self::from_row(
            g,
            match speed {
                0..=499 => [27, 27, 16, 30, 40],
                500..=599 => [27, 27, 10, 30, 25],
                600..=699 => [27, 18, 10, 30, 16],
                700..=799 => [18, 14, 10, 30, 12],
                800..=899 => [14, 8, 10, 30, 6],
                900..=999 => [14, 8, 8, 17, 6],
                1000..=1099 => [8, 8, 8, 17, 6],
                1100..=1199 => [7, 7, 8, 15, 6],
                _ => [6, 6, 8, 15, 6],
            },
        )
    }
}
