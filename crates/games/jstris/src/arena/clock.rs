//! Millisecond lock clocks. Search time is measured separately and is never
//! read during replay. Earlier formats remain canonical for equal clocks.
use super::*;
use std::time::{Duration, Instant};
pub(super) const SWAP: u64 = 0xd1b54a32d192ed03;

#[derive(Clone, Copy)]
pub(super) struct Clock {
    pub periods: [Cadence; 2],
    pub phase: u32,
    pub budget_ms: Option<u32>,
    /// Per-seat permission for the F input in v4 recordings. Bit 0 is P1.
    pub half_turns: u8,
}

impl Clock {
    pub fn equal(period: impl Into<Cadence>) -> Self {
        Self {
            periods: [period.into(); 2],
            phase: 0,
            budget_ms: None,
            half_turns: 0,
        }
    }

    pub fn rotation_mask(styles: [Style; 2]) -> u8 {
        let [a, b] = styles.map(|s| u8::from(s.rotations() == moves::Rotations::Jstris180));
        a | (b << 1)
    }

    pub fn rotations(self, seat: usize) -> moves::Rotations {
        if self.half_turns & (1 << seat) != 0 {
            moves::Rotations::Jstris180
        } else {
            moves::Rotations::Quarter
        }
    }

    pub fn check_styles(self, styles: [Style; 2]) -> Result<(), String> {
        if Self::rotation_mask(styles) == self.half_turns {
            Ok(())
        } else {
            Err("双方原始旋转选项与回放头不符".into())
        }
    }

    pub fn parse(line: &str) -> Result<(u64, Self), String> {
        let fields: Vec<_> = line.split_whitespace().collect();
        let ms = |v: &str| v.parse::<u32>().map_err(|_| "无效周期");
        let parse = |s: &str| Cadence::from_ms(s.parse().map_err(|_| "周期无效")?);
        let (seed, clock) = match fields.as_slice() {
            [VERSION, seed, phase] => (
                *seed,
                Self {
                    phase: phase.parse().map_err(|_| "无效相位")?,
                    ..Self::equal(PERIOD)
                },
            ),
            ["tm-local-v2", seed, "0", period] => (*seed, Self::equal(ms(period)?)),
            ["tm-local-v3", seed, a, b, rest @ ..] if rest.len() <= 1 => {
                let phase = rest.first().map_or(Ok(0), |v| ms(v))?;
                let periods = [parse(a)?, parse(b)?];
                if periods[0] == periods[1]
                    && !periods[0].fractional()
                    && (phase == 0 || periods[0].rounded() == PERIOD)
                {
                    return Err("等速整数毫秒且无自定义相位时请用 v1/v2".into());
                }
                (
                    *seed,
                    Self {
                        periods,
                        phase,
                        budget_ms: None,
                        half_turns: 0,
                    },
                )
            }
            ["tm-local-v4", seed, a, b, phase, mask @ ("1" | "2" | "3")] => (
                *seed,
                Self {
                    periods: [parse(a)?, parse(b)?],
                    phase: ms(phase)?,
                    budget_ms: None,
                    half_turns: mask.as_bytes()[0] - b'0',
                },
            ),
            _ => return Err("无效的回放版本或文件头".into()),
        };
        Ok((seed.parse().map_err(|_| "无效种子")?, clock))
    }

    pub fn header(self, seed: u64) -> String {
        let [a, b] = self.periods;
        if self.half_turns != 0 {
            format!(
                "tm-local-v4 {seed} {} {} {} {}\n",
                a.millis(),
                b.millis(),
                self.phase,
                self.half_turns
            )
        } else if a != b || a.fractional() || (self.phase != 0 && a.rounded() != PERIOD) {
            let phase = if self.phase == 0 {
                String::new()
            } else {
                format!(" {}", self.phase)
            };
            format!("tm-local-v3 {seed} {} {}{phase}\n", a.millis(), b.millis())
        } else if a.rounded() == PERIOD {
            format!("{VERSION} {seed} {}\n", self.phase)
        } else {
            format!("tm-local-v2 {seed} 0 {}\n", a.rounded())
        }
    }

    pub fn synchronous(self) -> bool {
        self.periods[0] == self.periods[1] && self.phase == 0
    }

    pub fn periods_ms(self) -> [f64; 2] {
        self.periods.map(Cadence::millis)
    }

    pub fn players(self, seed: u64) -> Result<[Player; 2], String> {
        if self.periods.iter().any(|p| !p.valid()) {
            return Err("周期需为 1–180000 ms".into());
        }
        if self.phase >= self.periods[1].rounded() {
            return Err("相位必须短于 P2 首次落块的周期".into());
        }
        if let Some(ms) = self.budget_ms
            && (ms == 0 || self.periods.iter().any(|&p| ms > p.floor()))
        {
            return Err("双方思考窗口需为正且不超过任一落块周期".into());
        }
        let mut pair = [
            Player::new(seed, 0, self.periods[0]),
            Player::new(seed ^ SWAP, self.phase, self.periods[1]),
        ];
        for (i, player) in pair.iter_mut().enumerate() {
            player.rotations = self.rotations(i);
        }
        Ok(pair)
    }
}

#[derive(Default)]
pub(super) struct Timing {
    samples: Vec<u64>,
    late: usize,
    fallback: usize,
    pub(super) used_reserve: bool,
    discarded_nodes: usize,
    discarded_width: usize,
}

impl Timing {
    pub fn plan(
        &mut self,
        plan: &mut Planner,
        me: &Player,
        enemy: &Player,
        budget_ms: Option<u32>,
    ) -> Result<Input, String> {
        let start = Instant::now();
        self.used_reserve = false;
        let accepted = (
            plan.accepted_nodes,
            plan.width_sum,
            plan.book_hits,
            plan.switched,
            plan.overrides,
            plan.overruns,
        );
        let deadline = budget_ms.map(|ms| start + Duration::from_millis(u64::from(ms)));
        // Reserve a legal move before deepening. Even if the OS suspends
        // this thread during the reserve search, hard drop remains legal.
        let mut reserve = Input {
            hold: false,
            path: "H".into(),
        };
        if let Some(end) = deadline {
            let greedy = me.reserve()?;
            if Instant::now() < end {
                reserve = greedy;
            }
        }
        let action = plan
            .decide(
                Observation {
                    me: me.view(true),
                    opponent: Some(enemy.opponent_view()),
                    opponent_offset_ms: Some(enemy.next - me.next),
                },
                Budget::deadline(deadline),
            )
            .and_then(|d| d.plan.ok_or_else(|| "没有可用落点".into()));
        let finish = Instant::now();
        self.samples.push((finish - start).as_micros() as u64);
        if deadline.is_some_and(|end| finish >= end) {
            self.late += 1;
            self.fallback += 1;
            self.used_reserve = true;
            // Keep attempted work and time, but the rejected action did
            // not contribute a book hit, override or accepted search.
            self.discarded_nodes += plan.accepted_nodes - accepted.0;
            self.discarded_width += plan.width_sum - accepted.1;
            (
                plan.accepted_nodes,
                plan.width_sum,
                plan.book_hits,
                plan.switched,
                plan.overrides,
                plan.overruns,
            ) = accepted;
            plan.overruns += 1;
            return Ok(reserve);
        }
        action
    }

    pub fn report(&mut self, seat: usize) {
        self.samples.sort_unstable();
        let n = self.samples.len();
        if n > 0 {
            let q = |p| self.samples[(p * n - 1) / 100];
            eprintln!(
                "clock{seat} locks={n} p50_us={} p95_us={} p99_us={} late={} fallback={} total_us={} discarded_nodes={} discarded_width={}",
                q(50),
                q(95),
                q(99),
                self.late,
                self.fallback,
                self.samples.iter().sum::<u64>(),
                self.discarded_nodes,
                self.discarded_width
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expired_lab_decision_does_not_count_as_an_accepted_pass() {
        let [mut me, enemy] = Clock::equal(500).players(452).unwrap();
        let mut planner = Planner::new(Style::Tactics, Default::default());
        let mut clock = Timing::default();
        let _ = clock.plan(&mut planner, &me, &enemy, None).unwrap();
        assert!(!clock.used_reserve);
        let saved = (planner.accepted_nodes, planner.width_sum, planner.book_hits);
        assert!(saved.0 > 0);
        // Force the deadline in the inner function. Public lab clocks
        // reject zero budgets before reaching this point.
        let action = clock.plan(&mut planner, &me, &enemy, Some(0)).unwrap();
        assert_eq!(action.command(), "PH");
        me.apply(me.next, Some(&action)).unwrap();
        assert!(clock.used_reserve);
        assert_eq!((clock.late, clock.fallback, planner.overruns), (1, 1, 1));
        assert_eq!(
            saved,
            (planner.accepted_nodes, planner.width_sum, planner.book_hits)
        );
    }
}
