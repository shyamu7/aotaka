//! Simulation time is independent of the CPU time spent finding moves.
use crate::{
    Board, Cadence,
    decision::{Beam, Budget, Greedy, Observation},
    engine::{Bot, SearchBudget},
    moves,
    opponent::Opponent,
    rules::{Chain, Meter},
    search,
    supply::{Stream, Supply},
};
pub use search::live::Style;
use search::live::{Planner, View};
use std::fmt::Write;

const PERIOD: u32 = 500;
const LIMIT: u32 = 180_000;
const VERSION: &str = "tm-local-v1";

pub(crate) fn configured_match(
    seed: u64,
    periods: [Cadence; 2],
    seats: &mut [crate::configured::Seat; 2],
    allow_180: bool,
) -> Result<Report, String> {
    let clock = Clock {
        periods,
        phase: 0,
        budget_ms: None,
        half_turns: if allow_180 { 0b11 } else { 0 },
    };
    Match::build(seed, clock, Source::Configured(seats), None, None)?.finish()
}

pub(crate) fn configured_duel(
    seed: u64,
    period: Cadence,
    seat: &mut crate::configured::Seat,
    index: usize,
    path: &str,
    window_ms: Option<u64>,
) -> Result<(Report, String, usize), String> {
    let mut opponent = Opponent::launch(path)?;
    opponent.window = window_ms.map(std::time::Duration::from_millis);
    let source = Source::External(Challenger::Configured(seat, index), &mut opponent);
    let report = Match::build(seed, Clock::equal(period), source, None, None)?.finish()?;
    Ok((report, opponent.name, opponent.resets))
}

mod controller;
mod replay;
use crate::decision::Input;
use controller::{Challenger, Source};
pub use controller::{Event, Match, MatchConfig, Seat, Snapshot, Visibility};
use replay::{Playback, playback_actions};
pub use replay::{change_one, verify};
mod clock;
use clock::{Clock, Timing};
mod review;
pub use review::{
    pc_windows, pressure_windows, rematches, response_windows, rotation_windows, single_windows,
    tbp_position,
};
mod audit;
pub use audit::{app_windows, audit, forecast_errors};
mod defense;
pub use defense::defense_window;
mod diagnose;
pub use diagnose::diagnose;

#[derive(Clone)]
struct Player {
    board: Board,
    cells: [[Option<char>; 10]; 40],
    supply: Supply,
    holes: Stream,
    chain: Chain,
    meter: Meter,
    cadence: Cadence,
    rotations: moves::Rotations,
    next: u32,
    dead: bool,
    locks: u32,
    raw: u32,
    sent: u32,
}

#[derive(Default)]
pub struct Lock {
    pub piece: Option<crate::Piece>,
    pub lines: u8,
    pub dug: u8,
    pub spin: Option<crate::Spin>,
    pub b2b_bonus: u8,
    pub combo: u8,
    pub raw: u8,
    pub sent: u8,
    pub rise: u32,
    pub pc: bool,
    pub double: bool,
    detail: String,
}

impl Lock {
    fn dry_single(&self) -> bool {
        self.lines == 1 && self.spin.is_none() && !self.pc && self.raw == 0
    }
}

// Commit both locks before exposing any new packet, including in rematches.
fn advance(players: &mut [Player; 2], now: u32, actions: [&str; 2]) -> Result<[Lock; 2], String> {
    let [a, b] = actions;
    let a = replay::decode(a)?;
    let b = replay::decode(b)?;
    settle(players, now, [a.as_ref(), b.as_ref()])
}

fn settle(
    players: &mut [Player; 2],
    now: u32,
    actions: [Option<&Input>; 2],
) -> Result<[Lock; 2], String> {
    // Resolve both inputs before mutating either seat. A bad suggestion
    // cannot consume the other player's queue or commit a partial tick.
    let prepared = |i: usize| {
        players[i]
            .prepare(now, actions[i])
            .map_err(|e| format!("{now}ms P{} {e}", i + 1))
    };
    let [a, b] = [prepared(0)?, prepared(1)?];
    let locks = [players[0].commit(now, a), players[1].commit(now, b)];
    for (i, p) in players.iter_mut().enumerate() {
        let n = locks[1 - i].sent;
        if n > 0 {
            p.meter.push(now, n, p.holes.below(10));
        }
    }
    Ok(locks)
}

struct Placement {
    hold: bool,
    landing: moves::Landing,
    board: Board,
    lines: u8,
}

impl Player {
    fn new(seed: u64, offset: u32, period: impl Into<Cadence>) -> Self {
        let cadence = period.into();
        Self {
            board: Board::default(),
            cells: [[None; 10]; 40],
            supply: Supply::new(seed),
            holes: Stream(seed ^ 0xa51b_13ca_c788_b443),
            chain: Chain::default(),
            meter: Meter::default(),
            cadence,
            rotations: moves::Rotations::Quarter,
            next: cadence.rounded() + offset,
            dead: false,
            locks: 0,
            raw: 0,
            sent: 0,
        }
    }
    fn view(&self, meter: bool) -> View {
        self.with_packets(if meter { usize::MAX } else { 0 })
    }
    fn opponent_view(&self) -> View {
        // Bound work on extreme speed mismatches; never truncate the judge.
        self.with_packets(View::PUBLIC_PACKETS).public_opponent()
    }
    fn with_packets(&self, limit: usize) -> View {
        let mut packets = vec![];
        let mut delayed = vec![];
        for (lines, due) in self.meter.entries().take(limit) {
            if due <= self.next {
                packets.push(lines);
            } else {
                delayed.push((lines, due - self.next));
            }
        }
        View {
            board: self.board,
            rotations: self.rotations,
            queue: self.supply.visible(),
            held: self.supply.held,
            chain: self.chain,
            bag: self.supply.bag,
            cadence: self.cadence,
            packets,
            delayed,
        }
    }
    fn reserve(&self) -> Result<Input, String> {
        crate::bot::choose(
            &self.board,
            self.supply.visible(),
            self.supply.held,
            self.chain,
        )
        .ok_or_else(|| "可出生但无候选落点".into())
        .and_then(Input::decode)
    }

    fn lock(&mut self, now: u32, action: &str) -> Result<Lock, String> {
        self.apply(now, replay::decode(action)?.as_ref())
    }

    fn apply(&mut self, now: u32, action: Option<&Input>) -> Result<Lock, String> {
        let placement = self.prepare(now, action)?;
        Ok(self.commit(now, placement))
    }

    fn prepare(&self, now: u32, action: Option<&Input>) -> Result<Option<Placement>, String> {
        if self.next != now {
            if action.is_some() {
                return Err("非落块时刻存在动作".into());
            }
            return Ok(None);
        }
        let input = action.ok_or("缺少落块动作")?;
        let queue = self.supply.visible();
        let piece = if input.hold {
            self.supply.held.unwrap_or(queue[1])
        } else {
            queue[0]
        };
        let landing = moves::replay(&self.board, piece, &input.path)
            .ok_or_else(|| format!("非法路径 {piece:?} {}", input.command()))?;
        let mut board = self.board;
        let lines = board.judge(&landing)?;
        Ok(Some(Placement {
            hold: input.hold,
            landing,
            board,
            lines,
        }))
    }

    fn commit(&mut self, now: u32, placement: Option<Placement>) -> Lock {
        let Some(Placement {
            hold,
            landing: mv,
            board,
            lines,
        }) = placement
        else {
            return Lock {
                detail: "wait".into(),
                ..Default::default()
            };
        };
        let piece = self.supply.take(hold);
        self.board = board;
        let atk = self
            .chain
            .score(lines, mv.spin, self.board == Board::default());
        let raw = atk.total();
        let sent = self.meter.cancel(raw);
        let (up, overflow) = self.meter.insert(&mut self.board, now, lines > 0);
        // Preserve piece provenance for TBP start snapshots after a garbage rise.
        let label = format!("{piece:?}").chars().next();
        for &(x, y) in &mv.cells {
            self.cells[y as usize][x as usize] = label;
        }
        let mut dug = 0;
        if lines > 0 {
            let mut dst = 0;
            for y in 0..40 {
                if self.cells[y].iter().any(Option::is_none) {
                    self.cells[dst] = self.cells[y];
                    dst += 1;
                } else if self.cells[y].contains(&Some('G')) {
                    dug += 1;
                }
            }
            self.cells[dst..].fill([None; 10]);
        }
        let shift = (up as usize).min(40);
        if shift > 0 {
            self.cells.copy_within(..40 - shift, shift);
            for y in 0..shift {
                self.cells[y] = std::array::from_fn(|x| self.board.occupied(x, y).then_some('G'));
            }
        }
        debug_assert!(
            (0..40)
                .all(|y| (0..10).all(|x| self.cells[y][x].is_some() == self.board.occupied(x, y)))
        );
        self.dead = overflow || !moves::can_spawn(&self.board, self.supply.visible()[0]);
        self.next += self.cadence.advance();
        self.locks += 1;
        self.raw += u32::from(raw);
        self.sent += u32::from(sent);
        Lock {
            piece: Some(piece),
            lines,
            dug,
            spin: (mv.spin != crate::Spin::None).then_some(mv.spin),
            b2b_bonus: atk.chain,
            combo: if atk.pc { 0 } else { atk.combo },
            sent,
            raw,
            pc: atk.pc,
            double: piece == crate::Piece::T && mv.spin == crate::Spin::Full && lines == 2,
            rise: up,
            detail: format!(
                "{piece:?}/{:?} lines={lines} base={} b2b_bonus={} combo_bonus={} pc={} atk={raw} cancel={} send={sent} rise={up} dead={}",
                mv.spin,
                atk.base,
                atk.chain,
                atk.combo,
                atk.pc,
                raw - sent,
                self.dead
            ),
        }
    }

    fn snapshot(&self, wait: bool) -> String {
        let mut s = format!(
            "held={:?} queue={:?} streak={} b2b={} pending={} packets=",
            self.supply.held,
            self.supply.visible(),
            self.chain.streak,
            self.chain.b2b,
            self.meter.pending()
        );
        // At large speed ratios, copying a growing FIFO into every wait
        // frame would make recordings quadratic. Only the other side's
        // just-recorded send can have modified this waiting player's queue.
        if wait && self.meter.entries().len() > 64 {
            s.push_str("carry cols=");
        } else {
            write!(s, "{:?} cols=", self.meter.schedule()).unwrap();
        }
        for col in self.board.0 {
            write!(s, "{col:010x}").unwrap()
        }
        s
    }
}

/// Kept separate from the action log so the viewer can inspect a frame without
/// changing the replay result.
pub struct Report {
    pub log: String,
    pub summary: String,
    pub frame: Option<String>,
}

pub fn battle(seed: u64, phase_ms: u32) -> Result<Report, String> {
    battle_with_clock(seed, [Cadence::default(); 2], phase_ms)
}

pub fn battle_with_clock(
    seed: u64,
    periods: [Cadence; 2],
    phase_ms: u32,
) -> Result<Report, String> {
    Match::new(
        seed,
        MatchConfig {
            periods,
            phase_ms,
            ..Default::default()
        },
        [
            Seat::new(&mut Greedy, Budget::Policy),
            Seat::new(&mut Greedy, Budget::Policy),
        ],
    )?
    .finish()
}

/// Beam on seat one against the frozen greedy policy or a TBP executable.
pub fn duel(seed: u64, width: usize, depth: usize, path: Option<&str>) -> Result<Report, String> {
    duel_with_weights(seed, width, depth, path, crate::Weights::default())
}

/// Both players get identical visibility and search limits, including no meter.
pub fn selfplay(seed: u64, profiles: [crate::Weights; 2]) -> Result<Report, String> {
    selfplay_with_clock(seed, profiles, [Cadence::default(); 2])
}

pub fn selfplay_with_clock(
    seed: u64,
    profiles: [crate::Weights; 2],
    periods: [Cadence; 2],
) -> Result<Report, String> {
    let [mut a, mut b] = profiles.map(|weights| Beam { weights });
    let cfg = search::Config::default();
    let budget = Budget::Beam(SearchBudget::fixed(cfg.width, cfg.depth));
    Match::new(
        seed,
        MatchConfig {
            periods,
            ..Default::default()
        },
        [Seat::new(&mut a, budget), Seat::new(&mut b, budget)],
    )?
    .finish()
}

pub fn duel_with_weights(
    seed: u64,
    width: usize,
    depth: usize,
    path: Option<&str>,
    weights: crate::Weights,
) -> Result<Report, String> {
    duel_at(seed, width, depth, path, weights, PERIOD)
}

pub fn duel_at(
    seed: u64,
    width: usize,
    depth: usize,
    path: Option<&str>,
    weights: crate::Weights,
    period: impl Into<Cadence>,
) -> Result<Report, String> {
    if !(1..=256).contains(&width) || !(1..=6).contains(&depth) {
        return Err("束宽 1–256，深度 1–6".into());
    }
    let clock = Clock::equal(period);
    let mut beam = Beam { weights };
    let mut first = Seat::new(&mut beam, Budget::Beam(SearchBudget::fixed(width, depth)));
    if let Some(path) = path {
        let mut remote = Opponent::launch(path)?;
        let result = Match::build(
            seed,
            clock,
            Source::External(Challenger::Local(first), &mut remote),
            None,
            None,
        )?
        .finish();
        eprintln!(
            "P2={} resync={} tbp_bag=seven_bag",
            remote.name, remote.resets
        );
        result
    } else {
        first.visibility = Visibility::Meter;
        Match::new(
            seed,
            MatchConfig {
                periods: clock.periods,
                ..Default::default()
            },
            [first, Seat::new(&mut Greedy, Budget::Policy)],
        )?
        .finish()
    }
}

/// Two local players see the same public fields, including each other's
/// visible preview and the due meter. No access to hidden queue or holes.
pub fn lab(seed: u64, styles: [Style; 2], weights: [crate::Weights; 2]) -> Result<Report, String> {
    lab_at(seed, styles, weights, PERIOD)
}
pub fn lab_at(
    seed: u64,
    styles: [Style; 2],
    weights: [crate::Weights; 2],
    period: u32,
) -> Result<Report, String> {
    lab_with_clock(seed, styles, weights, [period.into(); 2], None)
}

/// Independent simulated lock periods and an optional common real search budget.
pub fn lab_with_clock(
    seed: u64,
    styles: [Style; 2],
    weights: [crate::Weights; 2],
    periods: [Cadence; 2],
    budget_ms: Option<u32>,
) -> Result<Report, String> {
    let mut plans = std::array::from_fn(|i| Planner::new(styles[i], weights[i]));
    let clock = Clock {
        periods,
        phase: 0,
        budget_ms,
        half_turns: Clock::rotation_mask(styles),
    };
    let result = Match::build(seed, clock, Source::Lab(&mut plans), None, None)?.finish();
    for (i, p) in plans.iter().enumerate() {
        eprintln!("P{} {}", i + 1, p.stats());
    }
    result
}

/// Common wall-clock window, from sending the preview to requesting a
/// suggestion. Both sides know the bag remainder after the preview, never
/// its order. Neither receives a meter or the opponent's board.
pub fn timed(
    seed: u64,
    path: &str,
    style: Style,
    ms: u64,
    weights: crate::Weights,
) -> Result<Report, String> {
    timed_at(seed, path, style, ms, weights, PERIOD)
}
pub fn timed_at(
    seed: u64,
    path: &str,
    style: Style,
    ms: u64,
    weights: crate::Weights,
    period: impl Into<Cadence>,
) -> Result<Report, String> {
    let period = period.into();
    if !period.valid() || !(1..=u64::from(period.floor())).contains(&ms) {
        return Err("思考窗口需为正且不超过每手周期".into());
    }
    let mut remote = Opponent::launch(path)?;
    remote.window = Some(std::time::Duration::from_millis(ms));
    let mut plan = Planner::new(style, weights);
    let clock = Clock {
        half_turns: Clock::rotation_mask([style, Style::Fixed]),
        ..Clock::equal(period)
    };
    let first = Seat::new(&mut plan, Budget::Policy);
    let result = Match::build(
        seed,
        clock,
        Source::External(Challenger::Local(first), &mut remote),
        None,
        None,
    )?
    .finish();
    eprintln!(
        "P2={} resync={} tbp_bag=seven_bag budget_ms={} {}",
        remote.name,
        remote.resets,
        ms,
        plan.stats()
    );
    remote.report_window();
    result
}

fn render(players: &[Player; 2], now: u32, details: &str) -> String {
    let mut out = format!("t={now}ms\n{details}\n    P1            P2\n");
    let height = players
        .iter()
        .flat_map(|p| p.board.0)
        .map(|v| 64 - v.leading_zeros() as usize)
        .max()
        .unwrap()
        .max(20);
    for y in (0..height).rev() {
        for p in players {
            out.push('|');
            for x in 0..10 {
                out.push(if p.board.occupied(x, y) { '#' } else { '.' });
            }
            out.push_str("|  ");
        }
        out.push('\n');
    }
    writeln!(out, "+----------+  +----------+").unwrap();
    for (i, p) in players.iter().enumerate() {
        writeln!(
            out,
            "P{} hold={:?} current+next={:?} pending={} packets={:?} streak={} b2b={}",
            i + 1,
            p.supply.held,
            p.supply.visible(),
            p.meter.pending(),
            p.meter.schedule(),
            p.chain.streak,
            p.chain.b2b
        )
        .unwrap();
    }
    out
}

mod watch;
pub use watch::watch;

#[test]
fn simultaneous_perfect_clears_only_cancel_preexisting_packets() {
    let make = || {
        let mut p = (0..100)
            .map(|seed| Player::new(seed, 0, PERIOD))
            .find(|p| p.supply.visible()[0] == crate::Piece::I)
            .unwrap();
        for x in [0, 1, 2, 7, 8, 9] {
            p.board.0[x] = 1;
            p.cells[0][x] = Some('G');
        }
        p.meter.push(100, 2, 7);
        p
    };
    let mut players = [make(), make()];
    // Both seats are due. A missing second action cannot commit the first.
    assert!(advance(&mut players, PERIOD, ["PH", "-"]).is_err());
    for p in &players {
        assert_eq!(p.locks, 0);
        assert_eq!(p.meter.schedule(), [(2, 600)]);
        assert_eq!(p.supply.visible()[0], crate::Piece::I);
    }
    let locks = advance(&mut players, PERIOD, ["PH", "PH"]).unwrap();
    for (p, res) in players.iter().zip(locks) {
        assert_eq!(p.board.0, [0; 10]);
        assert_eq!(res.sent, 8);
        assert_eq!(p.meter.schedule(), [(8, 1000)]);
        assert_eq!(p.meter.due(999), 0);
        assert_eq!(p.meter.due(1000), 8);
    }
}
