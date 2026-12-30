//! Public observations only. See KasugAI 15b8bae strategy.rs (MIT,
//! third_party/kasugai/LICENSE) and Nana 3cb49c6 Belief.hpp / Eval.cpp.
//! Nana's fitted Stadium filter needs a sequence of received rows aligned
//! with attacks. A meter snapshot does not supply it. This is a local,
//! hand-specified two-state filter, with no trained weights or hidden input.
use super::{AfterPc, Candidate, Enemy, Observation, Settings};
use crate::{
    Board, Piece,
    features::{heights, holes, peak},
    policy::{FourWide, four_wide},
};
use serde::Serialize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Mode {
    #[default]
    Normal,
    Rival,
    Rush,
    Counter,
    Seed,
    Plain,
}

#[derive(Clone, Debug, Default)]
pub struct Tracker {
    active: Mode,
    candidate: Mode,
    streak: u32,
    last: Option<(Option<u64>, Board, u32, bool)>,
    posterior: Option<i32>,
    no_rival: bool,
    plain: bool,
    saw_wide: bool,
    scout: super::scout::Scout,
    seed_cells: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Read {
    mode: Mode,
    candidate: Mode,
    reason: &'static str,
    streak: u32,
    ours: u32,
    theirs: Option<u32>,
    ren_gap: Option<u32>,
    pressure: Option<i32>,
    danger: Option<i32>,
    attack_posterior: Option<i32>,
    confidence: i32,
    #[serde(skip)]
    wide: Option<FourWide>,
    #[serde(skip)]
    pub(super) height: i32,
    #[serde(skip)]
    pub(super) profile: Option<super::scout::Profile>,
}

// One transition per distinct public lock. Both rows sum to one:
// P(attacking next | building) = .16, P(attacking next | attacking) = .78.
// Conditioning evidence is one mutually exclusive public category.
// Numbers are hypotheses rather than frequencies measured in any room.
fn posterior(old: Option<i32>, e: &Enemy, quality: i32) -> i32 {
    let prior = old.map_or(300, |p| 160 + 620 * p / 1000);
    let (active, building) = match (e.ren > 0, e.b2b) {
        (true, true) => (42, 8),
        (true, false) => (28, 12),
        (false, true) => (20, 30),
        (false, false) => (10, 50),
    };
    let yes = prior * active;
    let updated = 1000 * yes / (yes + (1000 - prior) * building);
    // A skipped lock is not evidence for another identical emission.
    prior + (updated - prior) * quality / 1000
}

fn central(b: &Board) -> i32 {
    *heights(b)[3..7].iter().max().unwrap()
}

pub(super) fn gates(e: &Enemy) -> (i32, i32) {
    // Two opponent-feature directions: pressure on us vs exposure to us.
    // An unavailable preview supplies no evidence in either direction.
    let ready = match e.visible_t {
        Some(true) => 2,
        Some(false) => -1,
        None => 0,
    };
    let reserve = match e.held {
        Some(Piece::I | Piece::T) => 2,
        _ => 0,
    };
    let pressure = 2 * e.ren.min(5) as i32 + 3 * i32::from(e.b2b) + ready + reserve;
    let danger =
        central(&e.board) + e.pending.min(20) as i32 + holes(&e.board, None).min(4) as i32 - 8;
    (pressure.clamp(0, 16), danger.clamp(0, 16))
}

impl Tracker {
    // Never count duplicate suggestions on the same public lock as multiple
    // votes. Without a lock counter require a changed public playfield/chain.
    fn evidence(&mut self, e: &Enemy) -> (bool, i32) {
        let sample = (e.locks, e.board, e.ren, e.b2b);
        let result = match self.last {
            Some((Some(last), ..)) if e.locks.is_some_and(|now| now < last) => {
                *self = Self::default();
                (true, 1000)
            }
            Some((Some(last), ..)) if e.locks == Some(last) => (false, 0),
            Some((Some(last), ..)) if e.locks.is_some_and(|now| now - last > 1) => (true, 500),
            Some(old) if old == sample => (false, 0),
            _ if e.locks.is_none() => (true, 750),
            _ => (true, 1000),
        };
        self.last = Some(sample);
        result
    }

    fn vote(&mut self, mode: Mode, n: u32) {
        if self.candidate != mode {
            self.streak = 0;
        }
        self.candidate = mode;
        if self.active == mode {
            self.streak = 0;
            return;
        }
        self.streak = self.streak.saturating_add(1);
        if self.streak >= n.max(1) {
            self.streak = 0;
            self.active = mode;
        }
    }

    pub fn observe(&mut self, s: &Settings, o: &Observation) -> Read {
        let mut read = Read {
            ours: o
                .wide
                .and_then(|w| four_wide(&o.own, w))
                .map_or(0, |w| w.potential),
            height: central(&o.own),
            wide: o.wide,
            reason: "no_enemy",
            ..Default::default()
        };
        // An uninterrupted opening adds exactly four blocks per lock.
        // A clear, a garbage insertion or a fourth build ends seed play.
        let cells = o.own.0.iter().map(|c| c.count_ones()).sum::<u32>();
        let seed = s.after_pc == AfterPc::Seed
            && o.wide.is_some()
            && ((o.after_pc && cells == 0)
                || (o.ren == 0
                    && cells < 16
                    && self.seed_cells.is_some_and(|prev| cells == prev + 4)));
        let Some(e) = o.enemy.as_ref() else {
            *self = Self::default();
            if seed {
                self.seed_cells = Some(cells);
                read.mode = Mode::Seed;
                read.reason = "pc_seed";
            }
            return read;
        };
        let (changed, quality) = self.evidence(e);
        self.seed_cells = seed.then_some(cells);
        let theirs = four_wide(
            &e.board,
            FourWide {
                allow_side: false,
                allow_center: true,
                allow_midgame: true,
            },
        )
        .map_or(0, |w| w.potential);
        if s.adaptive && (s.scouting > 0 || s.prediction > 0) {
            read.profile = Some(
                self.scout
                    .observe(e, changed, quality, theirs, s.prediction > 0),
            );
        } else {
            self.scout = Default::default();
        }
        let gap = e.ren.saturating_sub(o.ren);
        read.theirs = Some(theirs);
        read.ren_gap = Some(gap);
        read.confidence = quality;
        if s.gate != 0 {
            let (pressure, danger) = gates(e);
            read.pressure = Some(pressure);
            read.danger = Some(danger);
        }
        if s.belief != 0 {
            if changed {
                self.posterior = Some(posterior(self.posterior, e, quality));
            }
            read.attack_posterior = self.posterior;
        }
        self.saw_wide |= theirs >= 3;
        if o.after_pc {
            self.no_rival |= s.after_pc == AfterPc::NoRival;
            self.plain |= s.after_pc == AfterPc::Plain && self.saw_wide;
        }
        // Confirmed PC rules supersede a pending vote, even on the same
        // enemy frame. Do not wait for a new enemy lock to leave Rival.
        if self.no_rival && (self.active == Mode::Rival || self.candidate == Mode::Rival) {
            self.active = Mode::Normal;
            self.candidate = Mode::Normal;
            self.streak = 0;
        }
        let competitive = read.ours >= 3
            || read.ours > 0 && read.ours + 2 >= theirs
            || read.ours == 0 && peak(&o.own) <= 6 && theirs <= 5;
        let (next, reason) = if !s.wide_response {
            (Mode::Normal, "disabled")
        } else if s.ren_gap > 0 && gap >= s.ren_gap {
            (Mode::Counter, "ren_lead")
        } else if theirs < 3 {
            (Mode::Normal, "no_well")
        } else if self.no_rival {
            (Mode::Rush, "pc_no_rival")
        } else if o.wide.is_some() && competitive {
            (Mode::Rival, "match_well")
        } else {
            (Mode::Rush, "race_well")
        };
        if changed {
            self.vote(next, s.confirmations);
        }
        read.candidate = self.candidate;
        read.streak = self.streak;
        (read.mode, read.reason) = if self.plain {
            (Mode::Plain, "pc_plain")
        } else if seed {
            (Mode::Seed, "pc_seed")
        } else if !changed {
            (self.active, "same_lock")
        } else {
            (self.active, reason)
        };
        read
    }
}

impl Read {
    pub fn avoid_wide(&self) -> bool {
        matches!(self.mode, Mode::Counter | Mode::Rush | Mode::Plain)
    }
    pub fn avoid_book(&self) -> bool {
        self.mode == Mode::Plain
    }
    pub fn bonus(&self, s: &Settings, c: &Candidate) -> i32 {
        let sent = c.sent.min(64) as i32;
        let blocked = c.cancelled.min(64) as i32;
        let clear = i32::from(c.lines > 0);
        let lower = (self.height - central(&c.board) - c.rise.min(64) as i32).clamp(-4, 4);
        let mut score = 0;
        if let (Some(pressure), Some(danger)) = (self.pressure, self.danger) {
            score += s.gate * (pressure * (blocked + clear + lower) + danger * sent) / 16;
        }
        if let Some(p) = self.attack_posterior {
            // A new action gets a fresh value. Preserve differences between
            // large attacks and do not merge a clear with a non-clear.
            let defend = 2 * blocked + clear + lower;
            let press = sent + clear;
            score += s.belief * (p * defend + (1000 - p) * press) / 1000;
        }
        let alignment = match self.mode {
            Mode::Normal | Mode::Plain => 0,
            Mode::Rush => sent + clear,
            Mode::Counter => 2 * blocked + lower + clear,
            Mode::Seed => {
                // TETR.IO materializes the rise on the board. Only Jstris
                // reports an unmaterialized rise in c.rise.
                let risen =
                    c.rise > 0 || c.incoming.saturating_sub(u64::from(c.cancelled)) > c.pending;
                if c.opening || risen || c.lines > 0 {
                    return score;
                }
                let Some(wide) = self.wide else { return score };
                let h = heights(&c.board);
                let shoulder = h
                    .windows(3)
                    .any(|x| x[0].min(x[2]) == x[1] + 1 && x[0].max(x[2]) >= x[1] + 2);
                let base = (0..=6).any(|x| {
                    let allowed = if x == 0 || x == 6 {
                        wide.allow_side
                    } else {
                        wide.allow_center
                    };
                    allowed && c.board.0[x..x + 4].iter().filter(|&&v| v & 1 != 0).count() == 3
                });
                2 * i32::from(shoulder) + i32::from(base) - holes(&c.board, None).min(4) as i32
            }
            Mode::Rival => {
                let Some(wide) = self.wide else { return score };
                let well = four_wide(&c.board, wide);
                let gain = well.map_or(0, |w| w.potential) as i32 - self.ours as i32;
                let seed = well.is_some_and(|w| w.residue % 4 == 3);
                gain.clamp(-4, 4) + i32::from(seed) + 2 * i32::from(c.wide)
            }
        };
        score + s.intent * alignment
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn settings() -> Settings {
        Settings {
            wide_response: true,
            intent: 8,
            belief: 4,
            gate: 6,
            ..Default::default()
        }
    }
    fn match_well(n: u64) -> Observation {
        Observation {
            wide: Some(FourWide {
                allow_center: true,
                allow_side: false,
                allow_midgame: true,
            }),
            enemy: Some(Enemy {
                board: Board([15, 15, 15, 1, 1, 1, 0, 15, 15, 15]),
                locks: Some(n),
                ..Default::default()
            }),
            ..Default::default()
        }
    }
    #[test]
    fn one_vote_per_new_enemy_lock_in_both_directions() {
        let mut t = Tracker::default();
        let s = settings();
        let r = t.observe(&s, &match_well(1));
        assert_eq!((r.theirs, r.candidate, r.streak), (Some(4), Mode::Rival, 1));
        let repeat = t.observe(&s, &match_well(1));
        assert_eq!(
            (repeat.streak, repeat.confidence, repeat.attack_posterior),
            (1, 0, r.attack_posterior)
        );
        let skip = t.observe(&s, &match_well(5));
        assert_eq!(
            (skip.streak, skip.confidence, skip.mode),
            (2, 500, Mode::Normal)
        );
        assert_eq!(t.observe(&s, &match_well(6)).mode, Mode::Rival);
        for n in 7..=9 {
            let mut o = match_well(n);
            o.enemy.as_mut().unwrap().ren = 5;
            let r = t.observe(&s, &o);
            assert_eq!(r.mode, if n == 9 { Mode::Counter } else { Mode::Rival });
            assert_eq!(r.avoid_wide(), n == 9);
        }
        let reset = t.observe(&s, &match_well(1));
        assert_eq!(
            (reset.mode, reset.streak, reset.attack_posterior),
            (Mode::Normal, 1, r.attack_posterior)
        );
    }
    #[test]
    fn missing_screen_clears_history_and_unclocked_duplicates_do_not_vote() {
        let s = Settings {
            confirmations: 1,
            ..settings()
        };
        let mut t = Tracker::default();
        let mut o = match_well(1);
        o.enemy.as_mut().unwrap().locks = None;
        o.own.0[3] = 127;
        let rush = t.observe(&s, &o);
        assert_eq!((rush.mode, rush.confidence), (Mode::Rush, 750));
        assert!(rush.avoid_wide());
        let attack = Candidate {
            sent: 6,
            ..Default::default()
        };
        assert!(rush.bonus(&s, &attack) > rush.bonus(&s, &Candidate::default()));
        o.enemy.as_mut().unwrap().pending = 8;
        assert_eq!(t.observe(&s, &o).confidence, 0);
        o.enemy = None;
        let plain = t.observe(&s, &o);
        assert_eq!(
            (
                plain.mode,
                plain.attack_posterior,
                plain.pressure,
                plain.theirs
            ),
            (Mode::Normal, None, None, None)
        );
        assert_eq!(plain.bonus(&s, &attack), 0);
        assert!(!plain.avoid_book() && !plain.avoid_wide());
    }
    #[test]
    fn post_pc_is_explicit_and_plain_needs_opponent_wide() {
        for policy in [AfterPc::NoRival, AfterPc::Plain] {
            let s = Settings {
                after_pc: policy,
                confirmations: 1,
                ..settings()
            };
            let mut t = Tracker::default();
            let mut o = match_well(1);
            assert_eq!(t.observe(&s, &o).mode, Mode::Rival);
            o.after_pc = true;
            assert_ne!(t.observe(&s, &o).mode, Mode::Rival);
            let r = t.observe(&s, &match_well(2));
            assert_eq!(
                r.mode,
                if policy == AfterPc::Plain {
                    Mode::Plain
                } else {
                    Mode::Rush
                }
            );
            assert_eq!(r.avoid_book(), policy == AfterPc::Plain);
        }
        let s = Settings {
            after_pc: AfterPc::Plain,
            ..settings()
        };
        let o = Observation {
            enemy: Some(Enemy::default()),
            after_pc: true,
            ..Default::default()
        };
        assert!(!Tracker::default().observe(&s, &o).avoid_book());
    }
    #[test]
    fn seed_requires_permission_and_ends_on_a_clear_or_rise() {
        let s = Settings {
            after_pc: AfterPc::Seed,
            ..settings()
        };
        let mut o = Observation {
            after_pc: true,
            ..match_well(0)
        };
        o.enemy = None;
        let mut t = Tracker::default();
        let r = t.observe(&s, &o);
        assert_eq!(r.mode, Mode::Seed);
        let m = Candidate {
            board: Board([0, 0, 1, 1, 1, 1, 0, 0, 0, 0]),
            ..Default::default()
        };
        assert!(r.bonus(&s, &m) > 0);
        let embedded = Candidate {
            incoming: 3,
            pending: 1,
            ..m
        };
        assert_eq!(r.bonus(&s, &embedded), 0);
        assert!(
            r.bonus(
                &s,
                &Candidate {
                    cancelled: 2,
                    ..embedded
                }
            ) > 0
        );
        o.after_pc = false;
        o.own = m.board;
        assert_eq!(t.observe(&s, &o).mode, Mode::Seed);
        let mut rise = t.clone();
        o.ren = 1;
        assert_eq!(t.observe(&s, &o).mode, Mode::Normal);
        o.ren = 0;
        o.own.0[0] = 8191;
        assert_eq!(rise.observe(&s, &o).mode, Mode::Normal);
        o.after_pc = true;
        o.wide = None;
        o.own = Board::default();
        assert_eq!(t.observe(&s, &o).mode, Mode::Normal);
    }
    #[test]
    fn separate_belief_and_conditioning_with_observable_evidence() {
        let s = Settings {
            belief: 20,
            ..Default::default()
        };
        let mut o = match_well(1);
        o.enemy.as_mut().unwrap().b2b = true;
        o.enemy.as_mut().unwrap().ren = 2;
        let r = Tracker::default().observe(&s, &o);
        let quiet = Tracker::default().observe(&s, &match_well(1));
        assert!(r.attack_posterior > quiet.attack_posterior);
        let mut c = Candidate {
            sent: 9,
            ..Default::default()
        };
        let first = r.bonus(&s, &c);
        c.sent += 1;
        assert!(r.bonus(&s, &c) > first);
        let before = r.bonus(&s, &c);
        c.lines = 1;
        assert!(r.bonus(&s, &c) > before);
        let materialized = Candidate {
            board: Board([0, 0, 0, 3, 3, 3, 3, 0, 0, 0]),
            ..c
        };
        let projected = Candidate { rise: 2, ..c };
        assert_eq!(r.bonus(&s, &materialized), r.bonus(&s, &projected));
        let gate = Settings {
            gate: 10,
            ..Default::default()
        };
        let read = |o: &Observation| Tracker::default().observe(&gate, o);
        let unknown = read(&o);
        assert!(unknown.attack_posterior.is_none());
        o.enemy.as_mut().unwrap().visible_t = Some(false);
        assert!(read(&o).pressure < unknown.pressure);
        let e = o.enemy.as_mut().unwrap();
        e.held = Some(Piece::I);
        e.pending = u64::MAX;
        e.visible_t = Some(true);
        let exposed = read(&o);
        assert!(exposed.pressure > unknown.pressure);
        assert!(exposed.bonus(&gate, &c) > unknown.bonus(&gate, &c));
    }
}
