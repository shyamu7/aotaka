//! Small per-seat filter over committed public observations. The clock measures
//! effective game speed, not CPU time. Counts never reconstruct hidden packets.
use super::Enemy;
use crate::features::{holes, peak};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Scout {
    last: Option<(u64, u64)>,
    last_holes: Option<u32>,
    activity: i32,
    digging: i32,
    profile: Option<Profile>,
    transitions: Transitions,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Profile {
    pub samples: u32,
    pub pps_milli: Option<u32>,
    pub pressure: i32,
    pub exposure: i32,
    pub confidence: i32,
    pub style: &'static str,
    pub headroom: i32,
    pub activity: i32,
    pub charge: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none", flatten)]
    pub forecast: Option<Forecast>,
}

impl Scout {
    pub fn observe(
        &mut self,
        e: &Enemy,
        changed: bool,
        quality: i32,
        wide: u32,
        predict: bool,
    ) -> Profile {
        if !changed && let Some(mut p) = self.profile {
            // An arriving packet changes exposure even if the opponent has
            // not locked another piece. Do not fabricate a timing sample.
            let (_, danger) = super::model::gates(e);
            p.headroom = 20 - peak(&e.board) - e.pending.min(20) as i32;
            p.exposure = danger.max((12 - p.headroom).clamp(0, 16));
            return p;
        }
        let mut samples = self.profile.map_or(0, |p| p.samples);
        let mut speed = self.profile.and_then(|p| p.pps_milli);
        // A reconnect or a clock moving backwards invalidates previous intervals.
        let now = e.locks.zip(e.at_ms);
        match (self.last, now) {
            (Some((a, start)), Some((b, end))) if b > a && end > start => {
                let rate = (b - a).saturating_mul(1_000_000) / (end - start);
                speed = if (1..=20_000).contains(&rate) {
                    let rate = rate as u32;
                    Some(speed.map_or(rate, |old| (3 * old + rate + 2) / 4))
                } else {
                    None
                };
            }
            (Some((_, start)), Some((_, end))) if end < start => {
                *self = Self::default();
                samples = 0;
                speed = None;
            }
            _ => speed = None,
        }
        self.last = now;
        let pits = holes(&e.board, None);
        let digging = self.last_holes.is_some_and(|last| last > pits);
        self.last_holes = Some(pits);
        let activity = 1000 * i32::from(e.ren > 0);
        self.activity = if samples == 0 {
            activity
        } else {
            (self.activity * 3 + activity) / 4
        };
        self.digging = (self.digging * 3 + 1000 * i32::from(digging)) / 4;
        samples = samples.saturating_add(1);
        let confidence = (samples.min(5) as i32 * 200) * quality / 1000;
        let headroom = 20 - peak(&e.board) - e.pending.min(20) as i32;
        let style = if wide >= 3 {
            "wide"
        } else if samples < 2 {
            "unknown"
        } else if e.charge.unwrap_or(0) >= 4 || e.ren >= 3 || self.activity >= 700 {
            "chain"
        } else if self.digging >= 375 {
            "dig"
        } else if speed.is_some_and(|p| p >= 2800) {
            "fast"
        } else {
            "balanced"
        };
        let (base, danger) = super::model::gates(e);
        let pressure = (base
            + e.charge.unwrap_or(0).min(6) as i32
            + wide.min(5) as i32
            + self.activity / 250
            + speed.map_or(0, |p| (p / 1000).min(5) as i32))
        .clamp(0, 24);
        let exposure = danger.max((12 - headroom).clamp(0, 16));
        let p = Profile {
            samples,
            pps_milli: speed,
            confidence,
            pressure,
            exposure,
            style,
            headroom,
            activity: self.activity,
            charge: e.charge,
            forecast: predict
                .then(|| self.transitions.observe(e, speed))
                .flatten(),
        };
        self.profile = Some(p);
        p
    }
}

/// Conditional frequencies of public clears. No reconstruction of packet sizes:
/// an observed clear may have sent zero rows after cancellation.
#[derive(Clone, Copy, Debug, Default)]
struct Transitions {
    counts: [[u16; 2]; 2],
    last: Option<(u64, bool)>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Forecast {
    pub next_clear_permille: i32,
    pub repeat_clear_permille: i32,
    pub interval_ms: Option<u32>,
    pub transitions: u32,
}

impl Transitions {
    fn observe(&mut self, e: &Enemy, speed: Option<u32>) -> Option<Forecast> {
        let Some(n) = e.locks.filter(|&n| n > 0) else {
            *self = Self::default();
            return None;
        };
        let clear = e.ren > 0;
        let previous = self.last.replace((n, clear))?;
        if previous.0.checked_add(1) != Some(n) {
            // Do not interpolate across an unseen lock, or carry an obsolete
            // model across a reconnect. Use this lock as the new anchor.
            self.counts = [[0; 2]; 2];
            return None;
        }
        if self.counts.iter().flatten().sum::<u16>() >= 32 {
            for c in self.counts.iter_mut().flatten() {
                *c /= 2;
            }
        }
        self.counts[usize::from(previous.1)][usize::from(clear)] += 1;
        let transitions = u32::from(self.counts.iter().flatten().sum::<u16>());
        if transitions < 3 {
            return None;
        }
        // Beta(1,1) prior: repeated events cannot force a probability of 1.
        let chance = |from: bool| {
            let [no, yes] = self.counts[usize::from(from)].map(i32::from);
            (yes + 1) * 1000 / (yes + no + 2)
        };
        let next = chance(clear);
        Some(Forecast {
            next_clear_permille: next,
            repeat_clear_permille: next * chance(true) / 1000,
            interval_ms: speed.filter(|v| *v > 0).map(|pps| 1_000_000 / pps),
            transitions,
        })
    }
}
