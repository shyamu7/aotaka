//! S2 raw packets. Queue cancellation and simultaneous exchange belong to the referee.
use crate::{Lock, Outcome};
use aotaka_core::{Spin, attack::ClearTable};

pub(super) const S2: AttackRules = AttackRules {
    clears: ClearTable {
        normal: [0, 0, 1, 2, 4],
        mini: [0, 0, 1, 2, 10], // Triangle spin-quad entry
        full: [0, 2, 4, 6, 8],
    },
    b2b: 1,
    surge_threshold: 4,
    garbage_bonus: 1,
    perfect_clear: 5,
    combo_divisor: 4.0,
    combo_floor_factor: 1.25,
};

pub(super) struct AttackRules {
    clears: ClearTable,
    b2b: u64,
    pub(super) surge_threshold: u32,
    garbage_bonus: u64,
    pub(super) perfect_clear: u32,
    combo_divisor: f64,
    combo_floor_factor: f64,
}

pub(crate) fn charge(b2b: Option<u32>) -> u32 {
    S2.charge(b2b)
}

impl AttackRules {
    fn charge(&self, b2b: Option<u32>) -> u32 {
        b2b.filter(|&n| n >= self.surge_threshold).unwrap_or(0)
    }

    pub(super) fn score(
        &self,
        mut b2b: Option<u32>,
        previous_combo: Option<u32>,
        frame: u32,
        lock: Lock,
    ) -> Outcome {
        if lock.lines == 0 {
            return Outcome {
                b2b,
                ..Outcome::default()
            };
        }
        // +0.008 per second after 180 s at 60 Hz. Apply before flooring.
        let scale = |amount: f64| {
            (amount * (7500.0 + f64::from(frame.saturating_sub(10800))) / 7500.0).floor() as u64
        };
        let combo = previous_combo.map_or(0, |n| n + 1);
        let spin = lock.spin();
        let special = lock.lines == 4 || spin != Spin::None;
        let mut raw = Vec::new();
        let mut released = 0;
        if special || lock.perfect_clear {
            b2b = Some(b2b.map_or(0, |n| n + 1));
        } else {
            let stored = self.charge(b2b.take());
            if stored > 0 {
                released = scale(f64::from(stored));
                let third = (released + 1) / 3;
                raw.extend([third, third, released - 2 * third]);
            }
        }
        let base = u64::from(self.clears.base(spin, lock.lines));
        let power = base
            + if b2b.is_some_and(|n| n > 0) {
                self.b2b
            } else {
                0
            };
        let c = f64::from(combo);
        let mut damage = power as f64 * (1.0 + c / self.combo_divisor);
        if combo >= 2 {
            damage = damage.max((self.combo_floor_factor * c).ln_1p());
        }
        let regular = scale(damage)
            + if special && lock.garbage_lines > 0 {
                self.garbage_bonus
            } else {
                0
            };
        if regular > 0 {
            raw.push(regular);
        }
        if lock.perfect_clear {
            raw.push(scale(f64::from(self.perfect_clear)));
        }
        Outcome {
            combo: Some(combo),
            b2b,
            released,
            raw,
            ..Outcome::default()
        }
    }
}
