//! Infer fixed pacing from completed locks. No access to either seat's
//! configured rate, phase, current inputs, or scheduled landing.

#[derive(Clone, Copy)]
struct Ratio(u64, u64);

impl Ratio {
    fn below(self, other: Self) -> bool {
        // Numerators and denominators are bounded by the match frame limit.
        self.0 * other.1 < other.0 * self.1
    }
}

#[derive(Clone, Copy)]
struct Fit {
    phase: u32,
    // If f(n) = phase + ceil(n * period), every timestamp narrows the
    // intersection of (f(n)-phase-1)/n < period <= (f(n)-phase)/n.
    lower: Ratio,
    upper: Ratio,
}

impl Fit {
    fn tighten(&mut self, lower: Ratio) -> bool {
        if self.lower.below(lower) {
            self.lower = lower;
        }
        self.lower.below(self.upper)
    }

    fn range(self, n: u64) -> (u32, u32) {
        let lo = self.lower.0 * n / self.lower.1 + 1;
        let hi = (self.upper.0 * n).div_ceil(self.upper.1);
        (self.phase + lo as u32, self.phase + hi as u32)
    }
}

#[derive(Default)]
pub(super) struct Cadence([Option<Fit>; 2]);

impl Cadence {
    pub(super) fn observe(&mut self, n: u64, previous: u32, frame: u32) {
        if n == 2 {
            // The first lock can contain a start delay. The second gap is
            // either ceil(period) or one less, leaving at most two phases.
            let gap = frame - previous;
            self.0 = [gap, gap + 1].map(|first| {
                Some(Fit {
                    phase: previous.checked_sub(first)?,
                    lower: Ratio(u64::from(first - 1), 1),
                    upper: Ratio(u64::from(first), 1),
                })
            });
        }
        for slot in &mut self.0 {
            let Some(fit) = slot else { continue };
            let elapsed = u64::from(frame - fit.phase);
            let upper = Ratio(elapsed, n);
            if upper.below(fit.upper) {
                fit.upper = upper;
            }
            if !fit.tighten(Ratio(elapsed - 1, n)) {
                *slot = None;
            }
        }
    }

    pub(super) fn forecast(&self, n: u64, now: u32, recent: [u32; 2]) -> Option<[u32; 2]> {
        if n < 4 {
            return None;
        }
        let mut bounds = [(u32::MAX, 0); 2];
        for mut fit in self.0.iter().flatten().copied() {
            // Even between enemy locks we know f(n+1) > now.
            if fit.tighten(Ratio(u64::from(now - fit.phase), n + 1)) {
                for (j, (min, max)) in bounds.iter_mut().enumerate() {
                    let (lo, hi) = fit.range(n + 1 + j as u64);
                    *min = (*min).min(lo);
                    *max = (*max).max(hi);
                }
            }
        }
        // Keep the old prediction wherever it is still plausible. For
        // irregular play an empty intersection disables the adjustment.
        if bounds[0].1 == 0 {
            return None;
        }
        Some([0, 1].map(|i| recent[i].clamp(bounds[i].0, bounds[i].1)))
    }
}

#[cfg(test)]
mod tests {
    use super::Cadence;

    #[test]
    fn delayed_and_fractional_clocks_are_inferred_from_the_prefix() {
        // 3.7 PPS, without floating point or access to the private clock.
        for delay in [0, 1, 7, 103] {
            let mut model = Cadence::default();
            let mut last = 0;
            for n in 1..=542 {
                let now = delay + (n * 600u32).div_ceil(37);
                model.observe(u64::from(n), last, now);
                last = now;
            }
            assert_eq!(last, 8790 + delay);
            assert_eq!(
                model.forecast(542, last, [last + 17, last + 34]),
                Some([last + 16, last + 32])
            );
            // A missing expected lock rules out even a well-established fit.
            assert_eq!(model.forecast(542, last + 16, [last + 17, last + 34]), None);
        }
    }

    #[test]
    fn inconsistent_or_short_history_disables_correction() {
        let mut model = Cadence::default();
        let mut last = 0;
        for (i, now) in [14, 28, 42, 56, 59, 73].into_iter().enumerate() {
            let n = (i + 1) as u64;
            model.observe(n, last, now);
            let expected = [now + 14, now + 28];
            assert_eq!(
                model.forecast(n, now, expected),
                (n == 4).then_some(expected)
            );
            last = now;
        }
    }

    #[test]
    fn ideal_clocks_never_move_an_estimate_farther_from_the_real_lock() {
        for milli in [810, 2000, 3137, 4250, 7130, 14999, 59000, 60000] {
            for phase in [0, 5, 32] {
                let at = |n: u64| phase + (n * 60_000).div_ceil(milli) as u32;
                let mut model = Cadence::default();
                let mut last = 0;
                for n in 1..=1200 {
                    let frame = at(n);
                    model.observe(n, last, frame);
                    let gap = frame - last;
                    last = frame;
                    if n < 4 {
                        continue;
                    }
                    for now in [frame, at(n + 1) - 1] {
                        let next = (frame + gap).max(now + 1);
                        let old = [next, next + gap];
                        let new = model.forecast(n, now, old).unwrap();
                        assert!(now < new[0] && new[0] < new[1]);
                        for i in [0, 1] {
                            let real = at(n + i as u64 + 1);
                            assert!(new[i].abs_diff(real) <= old[i].abs_diff(real));
                        }
                    }
                }
            }
        }
    }
}
