//! A fork changes only P1's first move. Both players re-plan from the
//! updated clocks after it. The judge owns the two independent hidden streams.
use super::*;
use crate::Weights;

#[derive(Default)]
struct Totals {
    locks: u32,
    lines: u32,
    singles: u32,
    dry: u32,
    dug: u32,
    sent: u32,
    raw: u32,
    rise: u32,
    new_rise: u32,
    initial: u32,
    pcs: u32,
    first_t: Option<u32>,
    doubles: Vec<(u32, u32)>,
    peak: u32,
    attacks: Vec<(u32, u8)>,
}

impl Totals {
    fn add(&mut self, elapsed: u32, event: &Lock, p: &Player) {
        self.locks += 1;
        self.lines += u32::from(event.lines);
        self.singles += u32::from(event.lines == 1);
        self.dry += u32::from(event.dry_single());
        self.dug += u32::from(event.dug);
        self.raw += u32::from(event.raw);
        self.sent += u32::from(event.sent);
        self.pcs += u32::from(event.pc);
        if event.piece == Some(crate::Piece::T) {
            self.first_t.get_or_insert(self.locks);
        }
        if event.double {
            self.doubles.push((self.locks, elapsed));
        }
        self.rise += event.rise;
        // Remaining pre-fork packets are always a FIFO prefix.
        self.initial = self
            .initial
            .saturating_sub(u32::from(event.raw - event.sent));
        self.new_rise += event.rise.saturating_sub(self.initial);
        self.initial = self.initial.saturating_sub(event.rise);
        self.peak = self.peak.max(height(&p.board));
        self.attacks.push((elapsed, event.sent));
    }

    fn report(&self, p: &Player) -> Value {
        let mut peak4 = 0;
        let mut second = 0;
        let (mut left, mut sum) = (0, 0u32);
        for (i, &(t, n)) in self.attacks.iter().enumerate() {
            sum += u32::from(n);
            while t - self.attacks[left].0 > 1000 {
                sum -= u32::from(self.attacks[left].1);
                left += 1;
            }
            second = second.max(sum);
            peak4 = peak4.max(
                self.attacks[i.saturating_sub(3)..=i]
                    .iter()
                    .map(|a| u32::from(a.1))
                    .sum::<u32>(),
            );
        }
        let survived = |n| {
            if self.locks >= n || p.dead {
                Some(self.locks > n || !p.dead)
            } else {
                None
            }
        };
        json!({"locks":self.locks,"attack":self.raw,"cancel":self.raw-self.sent,"sent":self.sent,
          "lines":self.lines,"singles":self.singles,"dry":self.dry,"dug":self.dug,
          "rise":self.rise,"new_rise":self.new_rise,"pc":self.pcs,
          "first_t":self.first_t,"doubles":self.doubles,"peak4":peak4,"one_second":second,
          "first_send_ms":self.attacks.iter().find(|a|a.1>0).map(|a|a.0),
          "max_height":self.peak,"height":height(&p.board),"pending":p.meter.pending(),
          "survive5":survived(5),"survive10":survived(10),"dead":p.dead})
    }
}

pub(super) fn alternate(players: &[Player; 2], seed: u64, sample: u32) -> [Player; 2] {
    let mut pair = players.clone();
    if sample != 0 {
        // A sample follows its supply across swapped legs. Never use a
        // single shared seat-specific continuation for the whole corpus.
        for (p, supply) in pair.iter_mut().zip([seed, seed ^ clock::SWAP]) {
            let mut key = Stream(u64::from(p.locks) << 32 | u64::from(sample));
            let mut random = Stream(supply ^ key.word());
            p.supply.resample(random.word());
            p.holes = Stream(random.word());
            let fifo = std::mem::take(&mut p.meter).schedule();
            for (count, due) in fifo {
                p.meter.push(
                    due - crate::rules::GARBAGE_DELAY_MS,
                    count,
                    p.holes.below(10),
                );
            }
        }
    }
    pair
}

pub(super) fn simulate(
    mut pair: [Player; 2],
    initial: [&str; 2],
    styles: [Style; 2],
    span: u32,
) -> Result<Value, String> {
    let first = pair[0].next;
    let mut plans = styles.map(|s| Planner::new(s, Weights::default()));
    let mut totals = pair.each_ref().map(|p| Totals {
        initial: p.meter.pending(),
        peak: height(&p.board),
        ..Default::default()
    });
    let mut trace = Vec::new();
    let mut end = first;
    let outcome = loop {
        let now = pair[0].next.min(pair[1].next);
        if now > LIMIT {
            break "limit";
        }
        if totals[0].locks >= span {
            break "open";
        }
        let mut actions = ["-".to_string(), "-".to_string()];
        for i in 0..2 {
            if pair[i].next != now {
                continue;
            }
            if now == first {
                actions[i] = initial[i].into();
            } else {
                plans[i].turns = pair[i].locks as usize;
                actions[i] = plans[i].choose_at(
                    pair[i].view(true),
                    Some(pair[1 - i].opponent_view()),
                    Some(pair[1 - i].next - now),
                    None,
                )?;
            }
        }
        let events = advance(&mut pair, now, [&actions[0], &actions[1]])?;
        for i in 0..2 {
            if actions[i] != "-" {
                totals[i].add(now - first, &events[i], &pair[i]);
            }
        }
        trace.push(json!([now, actions[0], actions[1]]));
        end = now;
        match (pair[0].dead, pair[1].dead) {
            (true, true) => break "both",
            (true, false) => break "loss",
            (false, true) => break "win",
            _ => {}
        }
    };
    Ok(
        json!({"outcome":outcome,"elapsed_ms":end-first,"trace":trace,
        "p1":totals[0].report(&pair[0]),"p2":totals[1].report(&pair[1])}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alternate_futures_are_keyed_by_supply_and_lock_not_seat() {
        let base = Clock::equal(500).players(37).unwrap();
        let mut mirror = base.clone();
        mirror.swap(0, 1);
        let mut a = alternate(&base, 37, 1);
        let mut b = alternate(&mirror, 37 ^ clock::SWAP, 1);
        assert_eq!(a[0].holes.0, b[1].holes.0);
        assert_ne!(a[0].holes.0, alternate(&base, 12, 1)[0].holes.0);
        assert_ne!(a[0].holes.0, alternate(&base, 37, 2)[0].holes.0);
        for _ in 0..35 {
            assert_eq!(a[0].supply.take(false), b[1].supply.take(false));
        }
    }

    #[test]
    fn consumes_oldest_packets_before_counting_new_rises() {
        let p = Player::new(91, 0, 500);
        let mut totals = Totals {
            initial: 6,
            ..Default::default()
        };
        totals.add(
            0,
            &Lock {
                raw: 2,
                ..Default::default()
            },
            &p,
        );
        totals.add(
            300,
            &Lock {
                rise: 3,
                ..Default::default()
            },
            &p,
        );
        assert_eq!((totals.initial, totals.new_rise), (1, 0));
        totals.add(
            700,
            &Lock {
                rise: 5,
                ..Default::default()
            },
            &p,
        );
        assert_eq!((totals.initial, totals.new_rise), (0, 4));
        assert!(totals.report(&p)["survive5"].is_null());
    }

    #[cfg(not(feature = "attack"))]
    #[test]
    fn hidden_streams_and_upper_rows_cannot_change_scout_or_choice() {
        let mut pair = Clock::equal(500).players(37).unwrap();
        for p in &mut pair {
            for _ in 0..3 {
                let a = p.reserve().unwrap();
                p.apply(p.next, Some(&a)).unwrap();
            }
            p.meter.push(p.next - 200, 3, 4);
        }
        let mut other = alternate(&pair, 37, 9);
        assert_ne!(pair[0].holes.0, other[0].holes.0);
        other[1].board.0[0] |= 1 << 25;
        for i in 0..2 {
            assert_eq!(pair[i].supply.visible(), other[i].supply.visible());
            assert_eq!(pair[i].meter.schedule(), other[i].meter.schedule());
        }
        for style in [
            Style::Spin,
            Style::PcGuard,
            Style::SpinFifo,
            Style::SpinClean,
            Style::SpinRen,
            Style::SpinFlow,
            Style::SpinCheck,
            Style::SpinTie,
            Style::PcRisk,
        ] {
            let (a, x) = decide(&pair, style, "original").unwrap();
            let (b, y) = decide(&other, style, "original").unwrap();
            assert_eq!(a, b);
            for k in ["trace", "route", "alert", "enemy"] {
                assert_eq!(x[k], y[k]);
            }
        }
    }
}
