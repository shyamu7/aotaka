use super::{Charge, Mode, Style};

/// Gravity in 1/256 cell units, delays in model frames. DAS includes the press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speed {
    pub gravity: u16,
    pub are: u8,
    pub line_are: u8,
    pub das: u8,
    pub lock: u8,
    pub clear: u8,
}

impl Speed {
    pub(crate) fn from_row(gravity: u16, [are, line_are, das, lock, clear]: [u8; 5]) -> Self {
        Self {
            gravity,
            are,
            line_are,
            das,
            lock,
            clear,
        }
    }

    pub fn shirase(level: u16) -> Self {
        Self::from_row(
            5120,
            match level {
                0..=99 => [12, 8, 10, 18, 6],
                100..=199 => [12, 7, 8, 18, 5],
                200..=299 => [12, 6, 8, 17, 4],
                300..=499 => [6, 6, 8, 15, 4],
                500..=599 => [6, 5, 6, 13, 3],
                600..=1099 => [6, 5, 6, 12, 3],
                1100..=1199 => [6, 5, 6, 10, 3],
                1200..=1299 => [6, 5, 6, 8, 3],
                _ => [6, 6, 6, 15, 6],
            },
        )
    }
}

/// All timing that can affect the next path, including direction held at the last lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Physics {
    pub controls: Option<super::Controls>,
    pub mode: Mode,
    pub style: Style,
    pub level: u16,
    pub speed: Speed,
    pub entry: u8,
    pub charge: Charge,
    pub legacy: bool,
    pub diagonals: bool,
}

impl Physics {
    pub fn shirase(level: u16, style: Style) -> Self {
        let speed = Speed::shirase(level);
        Self {
            controls: None,
            mode: Mode::Shirase,
            style,
            level,
            speed,
            entry: speed.are,
            charge: Charge::default(),
            legacy: false,
            diagonals: false,
        }
    }

    pub(crate) fn resets(self) -> (u8, u8) {
        match self.mode {
            Mode::TiMaster | Mode::Shirase if self.style == Style::Ars => (0, 0),
            Mode::TiMaster | Mode::Shirase => (10, 8),
            Mode::AeMaster if self.level < 900 => (16, 4),
            Mode::AeMaster if self.level >= 1200 => (0, 0),
            _ => (8, 2),
        }
    }
}
