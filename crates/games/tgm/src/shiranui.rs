//! Offline standard SHIRANUI. Timing, attack tables and local assumptions are
//! tracked in docs/tgm-steam.md. The search sees the meter but no garbage holes.
use super::{Action, Block, Config, Event, Mode, Phase, Position, Speed, Style, Supply};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use tetrisbot_core::{Board, Spin, supply::Stream};
mod replay;
use replay::Tape;
pub use replay::{Frame, record, timeline, verify};

const LIMIT: u32 = 120 * 60;
const REN: [u8; 12] = [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct VsState {
    /// Consecutive clearing locks. Before the next clear this is its REN index.
    pub combo: u16,
    pub b2b: bool,
    pub pending: u16,
}

impl VsState {
    fn score(&mut self, style: Style, lines: u8, spin: Spin, empty: bool) -> u8 {
        if lines == 0 {
            self.combo = 0;
            return 0;
        }
        // No TGM-type TST bonus. A mini is B2B-eligible in this local model.
        let twist = spin != Spin::None && (style == Style::Srs || lines < 3);
        let base = match lines {
            4 => 4 + u8::from(style == Style::Ars),
            _ if twist && spin == Spin::Full => 2 * lines,
            _ => lines - 1,
        };
        let bonus = self.b2b && (lines == 4 || twist && style == Style::Srs);
        self.b2b = lines == 4 || twist;
        let ren = REN[self.combo.min(11) as usize];
        self.combo = self.combo.saturating_add(1);
        if empty {
            10
        } else {
            base + u8::from(bonus) + ren
        }
    }
}

impl Speed {
    pub fn shiranui(level: u16, _style: Style) -> Self {
        // Low-gravity proxy in 1/256 G. Special exhibition tiers are excluded.
        Self::from_row(4, [7, 7, 9, if level < 900 { 30 } else { 17 }, 30])
    }
}

impl Position {
    pub(super) fn shiranui(&mut self, ev: &mut Event) {
        ev.attack = self.vs.score(
            self.style,
            ev.lines,
            ev.lock.spin,
            self.board == Board::default(),
        );
        self.vs.pending = self.vs.pending.saturating_sub(ev.attack as u16);
        // Local convention: credit the next piece at lock, without section stops.
        self.level = (self.level + 1 + ev.lines as u16).min(999);
        if self.level == 999 {
            self.phase = Phase::Complete;
        }
        self.check_ceiling();
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rules {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controls: Option<super::Controls>,
    pub previews: u8,
    pub no_hold: bool,
    pub legacy: bool,
    pub diagonals: bool,
    /// Additional local delay. Even at zero a new packet cannot rise on its send frame.
    pub delay_frames: u32,
    /// May be shortened for experiments; a regular round lasts at most 120 s.
    pub round_frames: u32,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            controls: None,
            previews: 6,
            no_hold: false,
            legacy: false,
            diagonals: false,
            delay_frames: 0,
            round_frames: LIMIT,
        }
    }
}

#[derive(Debug, Default, Clone, Serialize)]
pub struct Stats {
    pub level: u16,
    pub locks: u32,
    pub lines: u32,
    pub raw: u32,
    pub sent: u32,
    pub cancelled: u32,
    pub raised: u32,
    pub pending: u16,
    pub survived: bool,
    /// Wall-clock measurements for planning, including the final pending decision.
    pub decisions: u32,
    pub truncated: u32,
    pub overrun: u32,
    pub total_us: u64,
    pub mean_us: u64,
    pub p95_us: u64,
    pub max_us: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub enum End {
    TopOut,
    Level,
    Timeout,
}

#[derive(Debug, Serialize)]
pub struct Round {
    pub seeds: [u64; 2],
    pub frames: u32,
    pub end: End,
    /// Zero-based player index; None means a draw.
    pub winner: Option<usize>,
    pub players: [Stats; 2],
}

#[derive(Debug, Serialize)]
pub struct Match {
    pub seed: u64,
    pub swapped: bool,
    pub styles: [Style; 2],
    pub configs: [Config; 2],
    pub rules: Rules,
    pub wins: [u8; 2],
    pub winner: Option<usize>,
    pub rounds: Vec<Round>,
}

struct Packet {
    lines: u8,
    due: u32,
    hole: usize,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    seat: usize,
    latency_us: u64,
    truncated: bool,
    at: u32,
    visible: Vec<Block>,
    action: Option<Action>,
}

struct Player {
    position: Position,
    supply: Supply,
    holes: Stream,
    packets: VecDeque<Packet>,
    stats: Stats,
    timings: Vec<u64>,
}

impl Player {
    fn new(style: Style, seed: u64) -> Self {
        let position = Position::new(Mode::Shiranui, style, 0);
        Self {
            supply: Supply::new(&position, seed),
            position,
            holes: Stream(seed ^ 0xa51b_13ca_c788_b443),
            packets: VecDeque::new(),
            stats: Stats::default(),
            timings: Vec::new(),
        }
    }

    fn plan(
        &mut self,
        seat: usize,
        cfg: Config,
        previews: u8,
        tape: &mut Tape<'_>,
    ) -> Result<Plan, String> {
        let s = &self.position;
        let visible = self.supply.visible(s, previews);
        let plan = tape.plan(seat, s, visible, cfg)?;
        let us = plan.latency_us;
        self.stats.total_us = self
            .stats
            .total_us
            .checked_add(us)
            .ok_or("invalid timing total")?;
        self.timings.push(us);
        self.stats.truncated += u32::from(plan.truncated);
        self.stats.overrun += u32::from(cfg.budget_us != 0 && us > cfg.budget_us);
        Ok(plan)
    }

    fn receive(&mut self, lines: u8, due: u32) {
        if lines != 0 {
            self.position.vs.pending += lines as u16;
            self.packets.push_back(Packet {
                lines,
                due,
                hole: self.holes.below(10),
            });
        }
    }

    // Local model: cancel FIFO, including delayed packets. Only non-clears
    // raise mature packets. Each packet keeps one independent hole.
    fn settle_meter(&mut self, attack: u8, cleared: bool) -> u8 {
        let mut sent = attack;
        let s = &mut self.position;
        while let Some(p) = self.packets.front_mut() {
            let cancelled = p.lines.min(sent);
            p.lines -= cancelled;
            sent -= cancelled;
            if p.lines > 0 {
                if cleared || p.due > s.frames {
                    break;
                }
                s.board.rise(p.lines, p.hole);
                s.check_ceiling();
                self.stats.raised += p.lines as u32;
            }
            self.packets.pop_front();
        }
        s.vs.pending = self.packets.iter().map(|p| p.lines as u16).sum();
        self.stats.raw += attack as u32;
        self.stats.sent += sent as u32;
        self.stats.cancelled += (attack - sent) as u32;
        sent
    }

    fn commit(&mut self, plan: &Plan) -> Result<(u8, Option<Event>), String> {
        let Some(action) = &plan.action else {
            self.position.phase = Phase::TopOut;
            return Ok((0, None));
        };
        // Incoming attacks may have changed the meter since planning.
        let (next, event) = self.position.play(&plan.visible, action)?;
        if next.frames != plan.at {
            return Err("SHIRANUI lock time disagrees with planned action".into());
        }
        self.supply.advance(event.consumed);
        self.position = next;
        Ok((
            self.settle_meter(event.attack, event.lines > 0),
            Some(event),
        ))
    }

    fn finish(mut self) -> Stats {
        self.timings.sort_unstable();
        let n = self.timings.len();
        Stats {
            level: self.position.level,
            locks: self.position.locks,
            lines: self.position.lines,
            pending: self.position.vs.pending,
            survived: self.position.phase != Phase::TopOut,
            decisions: n as u32,
            mean_us: self.stats.total_us / n as u64,
            p95_us: self.timings[(95 * n).div_ceil(100) - 1],
            max_us: self.timings[n - 1],
            ..self.stats
        }
    }
}

fn leader<T: Ord>([left, right]: [T; 2]) -> Option<usize> {
    (left != right).then_some(usize::from(left < right))
}

fn tick(
    players: &mut [Player; 2],
    plans: &[Plan; 2],
    now: u32,
    delay: u32,
) -> Result<[Option<Event>; 2], String> {
    let mut events = [None; 2];
    let mut sent = [0; 2];
    for (i, player) in players.iter_mut().enumerate() {
        if plans[i].at == now {
            (sent[i], events[i]) = player.commit(&plans[i])?;
        }
    }
    // Neither side can cancel the other's simultaneous attack on this lock.
    for (i, amount) in sent.into_iter().enumerate() {
        players[1 - i].receive(amount, now.saturating_add(delay));
    }
    Ok(events)
}

fn round(
    seeds: [u64; 2],
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
    tape: &mut Tape<'_>,
) -> Result<Round, String> {
    let mut players = std::array::from_fn(|i| {
        let mut p = Player::new(styles[i], seeds[i]);
        p.position.no_hold = rules.no_hold;
        p.position.legacy = rules.legacy;
        p.position.controls = rules.controls;
        p.position.diagonals = rules.diagonals;
        p
    });
    let mut plans = [
        players[0].plan(0, configs[0], rules.previews, tape)?,
        players[1].plan(1, configs[1], rules.previews, tape)?,
    ];
    loop {
        let now = plans[0].at.min(plans[1].at).min(rules.round_frames);
        let locks = tick(&mut players, &plans, now, rules.delay_frames)?;
        tape.checkpoint(now, &players, &plans, locks)?;
        let alive = players
            .each_ref()
            .map(|p| p.position.phase != Phase::TopOut);
        let levels = players.each_ref().map(|p| p.position.level);
        let (end, winner) = if alive.contains(&false) {
            (End::TopOut, leader(alive))
        } else if levels.contains(&999) {
            (End::Level, leader(levels))
        } else if now == rules.round_frames {
            (End::Timeout, leader(levels))
        } else {
            for (i, plan) in plans.iter_mut().enumerate() {
                if plan.at == now {
                    *plan = players[i].plan(i, configs[i], rules.previews, tape)?;
                }
            }
            continue;
        };
        return Ok(Round {
            seeds,
            frames: now,
            end,
            winner,
            players: players.map(Player::finish),
        });
    }
}

pub fn validate(rules: Rules, configs: [Config; 2]) -> Result<(), String> {
    if let Some(c) = rules.controls {
        c.validate()?;
    }
    if rules.previews > 6 || !(1..=LIMIT).contains(&rules.round_frames) {
        return Err("SHIRANUI requires 0..6 previews and 1..7200 round frames".into());
    }
    for cfg in configs {
        cfg.validate()?;
    }
    Ok(())
}

fn series(
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
    swapped: bool,
    tape: &mut Tape<'_>,
) -> Result<Match, String> {
    validate(rules, configs)?;
    let mut wins = [0; 2];
    let mut rounds = Vec::new();
    // Local draw convention: count at most three rounds, then compare wins.
    // Split the match seed before drawing either supply. Consecutive match
    // seeds must not share five of the six individual round supplies.
    let mut rng = Stream(seed);
    let mut word = || rng.below(1 << 32) as u64;
    for _ in 0..3 {
        let mut seeds = std::array::from_fn(|_| word() << 32 | word());
        if swapped {
            seeds.swap(0, 1);
        }
        let result = round(seeds, styles, configs, rules, tape)?;
        if let Some(side) = result.winner {
            wins[side] += 1;
        }
        rounds.push(result);
        if wins.contains(&2) {
            break;
        }
    }
    Ok(Match {
        seed,
        swapped,
        styles,
        configs,
        rules,
        wins,
        winner: leader(wins),
        rounds,
    })
}

/// A local first-to-two match between two existing planners.
pub fn battle(
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
) -> Result<Match, String> {
    series(seed, styles, configs, rules, false, &mut Tape::Live)
}

/// Keep bot seats fixed and exchange both supply streams for every round.
pub fn paired(
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
) -> Result<[Match; 2], String> {
    pair(seed, styles, configs, rules, &mut Tape::Live)
}

fn pair(
    seed: u64,
    styles: [Style; 2],
    configs: [Config; 2],
    rules: Rules,
    tape: &mut Tape<'_>,
) -> Result<[Match; 2], String> {
    Ok([
        series(seed, styles, configs, rules, false, tape)?,
        series(seed, styles, configs, rules, true, tape)?,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_spins_and_back_to_back_use_local_attack_table() {
        let mut vs = VsState::default();
        for n in [0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 4, 5, 5] {
            assert_eq!(vs.score(Style::Ars, 1, Spin::None, false), n);
        }
        for style in [Style::Srs, Style::Ars] {
            let mut vs = VsState::default();
            for (lines, expected) in [(1, 2), (2, 4)] {
                assert_eq!(
                    VsState::default().score(style, lines, Spin::Full, false),
                    expected
                );
            }
            assert_eq!(vs.score(style, 1, Spin::Mini, false), 0);
            assert_eq!(vs.score(style, 0, Spin::None, false), 0);
            assert!(vs.b2b && vs.combo == 0);
            assert_eq!(
                vs.score(style, 2, Spin::Full, false),
                if style == Style::Srs { 5 } else { 4 }
            );
            assert_eq!(
                vs.score(style, 4, Spin::None, false),
                if style == Style::Srs { 5 } else { 6 }
            );
            assert_eq!(vs.score(style, 2, Spin::None, false), 2);
            assert!(!vs.b2b);
            assert_eq!(vs.score(style, 4, Spin::None, true), 10);
        }
        assert_eq!(
            VsState::default().score(Style::Srs, 3, Spin::Full, false),
            6
        );
    }

    #[test]
    fn a_clear_can_cancel_a_future_packet_and_defers_mature_packets() {
        let mut p = Player::new(Style::Srs, 17);
        p.receive(2, 7);
        p.receive(5, 22);
        p.position.frames = 9;
        p.settle_meter(3, true);
        assert_eq!(p.position.vs.pending, 4);
        assert_eq!(p.stats.cancelled, 3);
        assert_eq!(p.stats.sent, 0);
        p.position.frames = 21;
        p.settle_meter(0, false);
        assert_eq!(p.position.board, Board::default());
        p.position.frames = 22;
        p.settle_meter(0, true);
        assert_eq!(p.position.board, Board::default());
        p.settle_meter(0, false);
        assert_eq!((p.position.vs.pending, p.stats.raised), (0, 4));
        assert_eq!(p.position.board.0.iter().filter(|&&v| v == 15).count(), 9);
        p.position.board.0[2] = 1 << 21;
        p.receive(1, 22);
        p.settle_meter(0, false);
        assert_eq!(p.position.phase, Phase::TopOut);
    }

    #[test]
    fn simultaneous_quads_only_cancel_earlier_packets() {
        use crate::{Motion, Piece};
        let mut players = [Player::new(Style::Srs, 1), Player::new(Style::Srs, 2)];
        let plans = players.each_mut().map(|p| {
            let s = &mut p.position;
            let i = Piece::I.into();
            s.hold = Some(i);
            s.board = Board([15; 10]);
            s.board.0[4] = 0;
            s.board.0[0] |= 16;
            let (lock, path) = Motion::new(&s.board, i, s.physics())
                .landings()
                .into_iter()
                .find(|(lock, _)| lock.cells == [(4, 0), (4, 1), (4, 2), (4, 3)])
                .unwrap();
            Plan {
                seat: 0,
                latency_us: 0,
                truncated: false,
                at: lock.active as u32,
                visible: p.supply.visible(s, 6),
                action: Some(Action {
                    hold: true,
                    pre_hold_irs: None,
                    path,
                }),
            }
        });
        let now = plans[0].at;
        assert_eq!(now, plans[1].at);
        // This packet arrived after planning, but before either player's lock.
        players[0].receive(1, now + 5);
        tick(&mut players, &plans, now, 0).unwrap();
        assert_eq!(players.each_ref().map(|p| p.stats.sent), [3, 4]);
        assert_eq!(players.each_ref().map(|p| p.position.vs.pending), [4, 3]);
        assert_eq!(players.each_ref().map(|p| p.stats.raised), [0, 0]);
    }

    #[test]
    fn holes_cannot_advance_or_expose_piece_rng() {
        let mut a = Player::new(Style::Ars, 42);
        let mut b = Player::new(Style::Ars, 42);
        for n in 0..32 {
            a.receive(2, n);
            assert_eq!(
                a.supply.visible(&a.position, 6),
                b.supply.visible(&b.position, 6)
            );
            a.supply.advance(1);
            b.supply.advance(1);
        }
    }
}
