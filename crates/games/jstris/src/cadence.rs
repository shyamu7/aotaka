//! Derive every millisecond timestamp from the same origin. Rounding the
//! interval instead would make six 12 PPS locks take 498 ms, missing a rise.
const MS: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cadence {
    nanos: u64,
    // One-based ordinal of the next lock. Public even when Hold was used.
    index: u32,
}

impl From<u32> for Cadence {
    fn from(ms: u32) -> Self {
        Self {
            nanos: u64::from(ms) * MS,
            index: 1,
        }
    }
}

impl Default for Cadence {
    fn default() -> Self {
        500u32.into()
    }
}

impl Cadence {
    pub fn from_pps(pps: f64) -> Result<Self, String> {
        Self::from_ms(1000.0 / pps)
    }

    pub fn from_ms(ms: f64) -> Result<Self, String> {
        if !(1.0..=180_000.0).contains(&ms) {
            return Err("PPS 对应的落块间隔应在 1–180000 毫秒内".into());
        }
        Ok(Self {
            nanos: (ms * MS as f64).round() as u64,
            index: 1,
        })
    }

    pub(crate) fn at(nanos: u64, index: u32) -> Option<Self> {
        ((MS..=180_000 * MS).contains(&nanos) && (1..=180_001).contains(&index))
            .then_some(Self { nanos, index })
    }

    pub(crate) fn nanos(self) -> u64 {
        self.nanos
    }

    pub(crate) fn locks(self) -> usize {
        (self.index - 1) as usize
    }

    /// Public time of the previous lock relative to this player's origin.
    /// An ordinal is required. A relative phase alone is not a timestamp.
    pub(crate) fn last_lock_ms(self) -> Option<u64> {
        let n = self.locks() as u64;
        (n != 0).then(|| (self.nanos * n + MS / 2) / MS)
    }

    pub(crate) fn valid(self) -> bool {
        Self::at(self.nanos, self.index).is_some()
    }

    pub fn rounded(self) -> u32 {
        ((self.nanos + MS / 2) / MS) as u32
    }
    pub fn floor(self) -> u32 {
        (self.nanos / MS) as u32
    }
    pub(crate) fn ceil(self) -> u32 {
        self.nanos.div_ceil(MS) as u32
    }
    pub(crate) fn millis(self) -> f64 {
        self.nanos as f64 / MS as f64
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn ponder_budget(self) -> std::time::Duration {
        std::time::Duration::from_nanos(self.nanos * 95 / 100)
    }
    pub(crate) fn fractional(self) -> bool {
        !self.nanos.is_multiple_of(MS)
    }

    pub(crate) fn advance(&mut self) -> u32 {
        let delta = self.elapsed(1);
        self.index += 1;
        delta
    }

    pub(crate) fn elapsed(self, ply: usize) -> u32 {
        // Subtract on u64 to keep untrusted TBP ordinals out of u32
        // absolute timestamps. All internal look-aheads are short.
        let instant = |k: u64| (k * self.nanos + MS / 2) / MS;
        let i = u64::from(self.index);
        (instant(i + ply as u64) - instant(i)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn pondering_keeps_fractional_milliseconds() {
        assert_eq!(Cadence::from(1).ponder_budget().as_micros(), 950);
        assert_eq!(
            Cadence::from_pps(800.6).unwrap().ponder_budget().as_nanos(),
            1_186_609
        );
    }

    #[test]
    fn cumulative_time_tracks_fractional_rates() {
        for rate in [
            1. / 180.,
            0.5,
            1.7,
            2.,
            2.0001,
            3.,
            3.25,
            5.,
            6.,
            7.5,
            12.,
            47.5,
            800.,
            1000.,
        ] {
            let mut pace = Cadence::from_pps(rate).unwrap();
            let mut now = pace.rounded();
            for i in 1..=(180. * rate) as usize {
                assert!(
                    (f64::from(now) - 1000. * i as f64 / rate).abs() < 0.6,
                    "{rate} {i}"
                );
                let delta = pace.advance();
                assert!(delta >= 1);
                now += delta;
            }
        }
        let mut c = Cadence::from_pps(12.).unwrap();
        for _ in 0..24 {
            assert_eq!(c.elapsed(6), 500);
            c.advance();
        }
        for invalid in [0., -4., f64::NAN, f64::INFINITY, 0.001, 1001.] {
            assert!(Cadence::from_pps(invalid).is_err());
        }
    }
}
