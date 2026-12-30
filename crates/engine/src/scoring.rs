//! Optional adjustments to configured search. Judging and movement never
//! depend on these weights. See docs/stage12/12.5 for units and sources.
use crate::{
    Board, Piece,
    features::{heights, peak, well_depth},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scoring {
    pub covered_depth: i32,
    pub cover_cap: u32,
    pub above_floor: i32,
    pub floor: i32,
    pub columns: [i32; 10],
    pub well: [i32; 10],
    pub jeopardy: i32,
    pub counter_cancel: i32,
    pub rush_sent: i32,
    pub tetris_wait: i32,
    pub tetris_wait_height: u32,
}

impl Default for Scoring {
    fn default() -> Self {
        Self {
            covered_depth: 0,
            cover_cap: 6,
            above_floor: 0,
            floor: 0,
            columns: [0; 10],
            well: [0; 10],
            jeopardy: 0,
            counter_cancel: 0,
            rush_sent: 0,
            tetris_wait: 0,
            tetris_wait_height: 8,
        }
    }
}

/// Actual draw options and projected outcome of one legal edge. The caller
/// strips inaccessible meter and opponent information before constructing it.
pub struct Step<'a> {
    pub before: &'a Board,
    pub after: &'a Board,
    pub incoming: u32,
    pub rise_before: u32,
    pub rise_after: u32,
    pub has_i: bool,
    pub placed: Piece,
    pub lines: u32,
    pub full_spin: bool,
    pub pc: bool,
    pub opening: bool,
    pub sent: u32,
    pub cancelled: u32,
    pub enemy: Option<(&'a Board, u32)>,
    pub time: u32,
}

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize)]
pub struct Delta {
    pub covered_depth: i32,
    pub above_floor: i32,
    pub floor: i32,
    pub columns: i32,
    pub well: i32,
    pub jeopardy: i32,
    pub counter_cancel: i32,
    pub rush_sent: i32,
    pub tetris_wait: i32,
}

impl Delta {
    pub fn gain(self) -> i32 {
        self.jeopardy + self.counter_cancel + self.rush_sent + self.tetris_wait
    }
    pub fn terrain(self) -> i32 {
        self.covered_depth + self.above_floor + self.floor + self.columns + self.well
    }
}

fn lowest(h: &[i32; 10]) -> usize {
    (0..10).min_by_key(|&x| h[x]).unwrap()
}

// CC2's coveredness caps each cell separately. Count only empty cells below
// the highest occupied cell of their own column, including in the well.
fn buried(board: &Board, h: &[i32; 10], cap: u32) -> i32 {
    let mut sum = 0;
    for (&col, &height) in board.0.iter().zip(h) {
        let mut holes = !col & (1u64.checked_shl(height as u32).unwrap_or(0).wrapping_sub(1));
        while holes != 0 {
            sum += (height as u32 - holes.trailing_zeros()).min(cap);
            holes &= holes - 1;
        }
    }
    sum as i32
}

impl Scoring {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
    pub fn enabled(&self) -> bool {
        *self
            != Self {
                cover_cap: self.cover_cap,
                tetris_wait_height: self.tetris_wait_height,
                ..Self::default()
            }
    }

    pub fn validate(&self) -> Result<(), String> {
        let weights = [
            self.covered_depth,
            self.above_floor,
            self.floor,
            self.jeopardy,
            self.counter_cancel,
            self.rush_sent,
            self.tetris_wait,
        ];
        if weights
            .iter()
            .chain(&self.columns)
            .chain(&self.well)
            .any(|v| !(-100..=100).contains(v))
        {
            return Err("scoring 权重必须在 -100..100 内".into());
        }
        if !(1..=64).contains(&self.cover_cap) || self.tetris_wait_height > 64 {
            return Err("scoring.cover_cap 需为 1..64，tetris_wait_height 需为 0..64".into());
        }
        Ok(())
    }

    /// Unweighted linear terms for a single public, projected edge. Follow
    /// KasugAI feature_dump's unit probe. Scale the two fractional terms by
    /// their denominators before evaluation to avoid losing their remainder.
    pub fn features(&self, s: &Step<'_>) -> serde_json::Value {
        let probe = Self {
            covered_depth: 1,
            above_floor: 1,
            floor: 1,
            jeopardy: 10,
            counter_cancel: 1,
            rush_sent: 20,
            tetris_wait: 1,
            columns: [0; 10],
            well: [0; 10],
            ..*self
        }
        .evaluate(s);
        let columns = heights(s.after);
        let x = lowest(&columns);
        let well: [i32; 10] = std::array::from_fn(|i| i32::from(i == x));
        serde_json::json!({
            "covered_depth":probe.covered_depth, "above_floor":probe.above_floor, "floor":probe.floor,
            "columns":columns, "well":well, "jeopardy":f64::from(probe.jeopardy) / 10.0,
            "counter_cancel":probe.counter_cancel, "rush_sent":f64::from(probe.rush_sent) / 20.0,
            "tetris_wait":probe.tetris_wait,
        })
    }

    pub fn evaluate(&self, s: &Step<'_>) -> Delta {
        let h = heights(s.after);
        let x = lowest(&h);
        let floor = h[x];
        let mut d = Delta {
            floor: self.floor * floor,
            well: self.well[x],
            ..Delta::default()
        };
        if self.covered_depth != 0 {
            d.covered_depth = self.covered_depth * buried(s.after, &h, self.cover_cap);
        }
        // clys: hole_a counts holes above the minimum surface. hole_b
        // measures the floor itself, even if there are no holes.
        for (i, &height) in h.iter().enumerate() {
            let filled = s.after.0[i]
                .checked_shr(floor as u32)
                .unwrap_or(0)
                .count_ones() as i32;
            d.above_floor += self.above_floor * (height - floor - filled);
            d.columns += self.columns[i] * height;
        }

        let top = peak(s.after) + s.rise_after.min(64) as i32;
        d.jeopardy = self.jeopardy * (top - 10).max(0) * s.time.min(600) as i32 / 10;
        if s.incoming > 0 {
            d.counter_cancel = self.counter_cancel * s.cancelled.min(s.incoming).min(64) as i32;
        }
        if let Some((board, pending)) = s.enemy {
            let height = heights(board);
            let danger = (*height[3..7].iter().max().unwrap() + pending.min(20) as i32).min(20);
            d.rush_sent = self.rush_sent * s.sent.min(64) as i32 * danger / 20;
        }

        // KasugAI's tetris_wait. A spent I loses the opportunity twice.
        if self.tetris_wait != 0
            && s.has_i
            && !s.opening
            && !s.pc
            && s.lines != 4
            && !(s.full_spin && s.lines >= 2)
            && peak(s.before) as u32 + s.rise_before.min(64) + s.incoming.min(64)
                >= self.tetris_wait_height
        {
            let h = heights(s.before);
            let x = lowest(&h);
            if well_depth(s.before, x, h[x] as u32) >= 4 {
                d.tetris_wait = self.tetris_wait * if s.placed == Piece::I { 2 } else { 1 };
            }
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample<'a>(before: &'a Board, after: &'a Board) -> Step<'a> {
        Step {
            before,
            after,
            incoming: 0,
            rise_before: 0,
            rise_after: 0,
            has_i: true,
            placed: Piece::O,
            lines: 0,
            full_spin: false,
            pc: false,
            opening: false,
            sent: 0,
            cancelled: 0,
            enemy: None,
            time: 0,
        }
    }

    #[test]
    fn training_features_preserve_fractional_pressure_without_changing_weights() {
        let mut b = Board::default();
        b.0[4] = 1 << 11;
        let w = Scoring {
            cover_cap: 2,
            ..Default::default()
        };
        let mut s = sample(&b, &b);
        s.time = 3;
        s.sent = 1;
        s.incoming = 1;
        s.cancelled = 1;
        let without = w.features(&s);
        assert_eq!(without["rush_sent"], 0.0);
        s.enemy = Some((&b, 1));
        let x = w.features(&s);
        assert_eq!(x["covered_depth"], 22);
        assert_eq!(x["columns"][4], 12);
        assert_eq!(x["well"][0], 1);
        assert_eq!(x["counter_cancel"], 1);
        assert_eq!(x["jeopardy"], 0.6);
        assert_eq!(x["rush_sent"], 0.65);
        assert_eq!(w.evaluate(&s), Delta::default());
    }

    #[test]
    fn per_cell_caps_and_floor_are_distinct() {
        // Minimum surface is two. The first column has holes at 0, 2, 3.
        let b = Board([0b10010, 2, 2, 2, 2, 2, 2, 2, 2, 2]);
        let mut w = Scoring {
            covered_depth: -1,
            cover_cap: 3,
            above_floor: -4,
            floor: 6,
            ..Default::default()
        };
        w.well[1] = 17;
        w.columns[0] = -2;
        let d = w.evaluate(&sample(&b, &b));
        assert_eq!(d.covered_depth, -(3 + 3 + 2 + 9 * 2));
        assert_eq!(d.above_floor, -8);
        assert_eq!(d.floor, 12);
        assert_eq!(d.well, 17);
        assert_eq!(d.columns, -10);
        assert_eq!(d.terrain(), -15);
        assert_eq!(d.gain(), 0);
        let high = Board([1 << 63; 10]);
        assert_eq!(buried(&high, &heights(&high), 64), 10 * (64 * 65 / 2 - 1));
        assert_eq!(w.evaluate(&sample(&b, &high)).above_floor, 0);
    }

    #[test]
    fn delayed_quad_requires_the_well_piece_and_threat_together() {
        let mut b = Board([15; 10]);
        b.0[9] = 0;
        let w = Scoring {
            tetris_wait: -11,
            ..Default::default()
        };
        let mut s = sample(&b, &b);
        let wait = |s: &Step<'_>| w.evaluate(s).tetris_wait;
        assert_eq!(wait(&s), 0);
        s.incoming = 3;
        s.rise_before = 1;
        assert_eq!(wait(&s), -11);
        s.placed = Piece::I;
        assert_eq!(wait(&s), -22);
        s.has_i = false;
        assert_eq!(wait(&s), 0);
        s.has_i = true;
        s.opening = true;
        assert_eq!(wait(&s), 0);
        s.opening = false;
        for (lines, full_spin, pc, expected) in [
            (4, false, false, 0),
            (1, false, true, 0),
            (2, true, false, 0),
            (1, true, false, -22),
            (2, false, false, -22),
        ] {
            s.lines = lines;
            s.full_spin = full_spin;
            s.pc = pc;
            assert_eq!(wait(&s), expected);
        }
        let mut broken = b;
        broken.0[4] &= !2;
        s.before = &broken;
        assert_eq!(wait(&s), 0);
    }

    #[test]
    fn only_exposed_pressure_and_real_net_rows_affect_the_bonus() {
        let mut b = Board::default();
        b.0[4] = 1 << 11;
        let w = Scoring {
            jeopardy: -3,
            counter_cancel: 8,
            rush_sent: 10,
            ..Default::default()
        };
        let mut s = sample(&b, &b);
        s.time = 20;
        s.sent = 4;
        s.cancelled = 2;
        let d = w.evaluate(&s);
        assert_eq!(d.gain(), -12);
        s.incoming = 2;
        s.enemy = Some((&b, 3));
        let d = w.evaluate(&s);
        assert_eq!((d.counter_cancel, d.rush_sent, d.jeopardy), (16, 30, -12));
        s.sent = 0;
        assert_eq!(w.evaluate(&s).rush_sent, 0);
        assert_eq!(Scoring::default().evaluate(&s), Delta::default());
    }
}
