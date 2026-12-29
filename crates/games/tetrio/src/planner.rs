//! Receding-horizon S2 planner. Player zero is local. Predict no new
//! opponent locks until the next observation, and model pending packets only.
use super::movement::{Field, Landing, physics::Handling};
use super::{Duel, Outcome, Packet, Piece, parallel_map};
use std::time::Instant;
use tetrisbot_engine::{
    SearchBudget,
    beam::{self, Step},
    preview,
};
mod simulation;
pub(crate) use simulation::rise;
mod evaluation;
use evaluation::evaluate;

mod allspin;
mod decision;
mod opening;
mod projection;
pub use projection::{Projection, RevealedHole};
mod tactics;
pub use decision::{Alternative, Decision, Selection};

/// 60 Hz pacing. By default a slow placement shifts subsequent targets.
/// Average mode instead shortens future waits until the clock catches up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pace {
    pps: Option<f64>,
    phase: u32,
    average: bool,
}

impl Pace {
    pub fn new(pps: f64) -> Result<Self, &'static str> {
        if !pps.is_finite() || pps <= 0.0 {
            return Err("PPS must be positive and finite, or raw");
        }
        Ok(Self {
            pps: Some(pps),
            phase: 0,
            average: false,
        })
    }

    pub fn pps(self) -> Option<f64> {
        self.pps
    }

    /// Delay only the first target. Waiting consumes real input frames.
    /// A slower input path or a forced lock can mask the requested offset.
    pub fn with_phase(mut self, frames: u32) -> Result<Self, &'static str> {
        if frames > 108_000 || (frames != 0 && self.pps.is_none()) {
            return Err("phase needs a numeric PPS and 0..108000 frames");
        }
        self.phase = frames;
        Ok(self)
    }

    pub fn phase(self) -> u32 {
        self.phase
    }

    pub fn with_average(mut self) -> Result<Self, &'static str> {
        if self.pps.is_none() {
            return Err("average pacing requires a numeric PPS");
        }
        self.average = true;
        Ok(self)
    }

    pub fn is_average(self) -> bool {
        self.average
    }

    pub fn pair(value: &str) -> Result<[Self; 2], &'static str> {
        match value.split_once(',') {
            Some((a, b)) => Ok([a.parse()?, b.parse()?]),
            None => Ok([value.parse()?; 2]),
        }
    }

    // Test the candidate frame in rate space. At 0.7 PPS, 1260 / 0.7
    // rounds just above 1800 while 1260 / 1800 recovers the requested rate.
    fn cumulative(pps: f64, n: u64) -> u64 {
        let work = n as f64 * 60.0;
        let frame = (work / pps).floor();
        (frame as u64)
            .saturating_add(u64::from(n != 0 && (frame == 0.0 || work / frame > pps)))
            .max(n)
    }

    /// Nominal length of the next slot, without any overrun adjustment.
    pub fn interval(self, locks: u64) -> u32 {
        let Some(pps) = self.pps else { return 0 };
        // One input per frame. Targets beyond a whole match need only
        // run up to the first forced lock or match boundary.
        if pps < 60.0 / 108_001.0 {
            return 108_001;
        }
        Self::cumulative(pps, locks.saturating_add(1))
            .saturating_sub(Self::cumulative(pps, locks))
            .max(1)
            .saturating_add(if locks == 0 { u64::from(self.phase) } else { 0 })
            .min(108_001) as u32
    }

    /// Absolute target for the next lock. An average target can already
    /// be in the past. Keep that fact visible to replay diagnostics.
    pub fn target(self, locks: u64, start: u32) -> Option<u32> {
        let pps = self.pps?;
        Some(if self.average {
            Self::cumulative(pps, locks.saturating_add(1))
                .saturating_add(u64::from(self.phase))
                .min(u64::from(u32::MAX)) as u32
        } else {
            start.saturating_add(self.interval(locks))
        })
    }

    /// Time available from the actual spawn, including Hold. A late piece
    /// still needs at least one real frame, even if the target has passed.
    pub fn interval_at(self, locks: u64, start: u32) -> u32 {
        self.target(locks, start)
            .map_or(0, |due| due.saturating_sub(start).clamp(1, 108_001))
    }
}

impl std::str::FromStr for Pace {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s == "raw" {
            return Ok(Self::default());
        }
        let rate = s.strip_prefix("avg:").unwrap_or(s);
        let pace = Self::new(
            rate.parse()
                .map_err(|_| "expected a PPS number, avg:N or raw")?,
        )?;
        if rate == s {
            Ok(pace)
        } else {
            pace.with_average()
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Only value realized damage and defense, plus board quality.
    Immediate,
    /// Value unfinished chains and unspent charge at the search frontier.
    Surge,
    /// S2 openings, well and spin construction, and PC / combo alternatives.
    Tactical,
    /// Same evaluation, but try a first-bag triple setup before fast spins.
    Triple,
    /// Tactical evaluation and pruning with no first-bag preference.
    Free,
}
impl Policy {
    fn tactical(self) -> bool {
        matches!(self, Self::Tactical | Self::Triple | Self::Free)
    }
}
#[derive(Clone, Copy, Debug)]
pub struct Search {
    pub handling: Handling,
    pub policy: Policy,
    pub width: usize,
    pub depth: usize,
    pub workers: usize,
    pub frame_budget: u16,
    /// Soft cadence, including the Hold input. Independent of the action budget.
    pub pace: Pace,
    /// Try pose-preserving inputs to extend a wait before natural lock.
    pub reset_wait: bool,
    /// Optional wall-clock cutoff. Simulation frames advance only through inputs.
    pub deadline: Option<Instant>,
    /// Offline estimate for unknown holes. Never take the live generator seed.
    pub scenario: u32,
    pub projection: Projection,
}
impl Default for Search {
    fn default() -> Self {
        Self {
            handling: Handling::default(),
            policy: Policy::Surge,
            width: 24,
            depth: 5,
            workers: 4,
            frame_budget: 48,
            pace: Pace::default(),
            reset_wait: false,
            deadline: None,
            scenario: 0,
            projection: Projection::Frame,
        }
    }
}

impl Search {
    fn expired(self) -> bool {
        self.deadline.is_some_and(|t| Instant::now() >= t)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Position {
    pub field: Field,
    pub duel: Duel,
    /// Last completed frame.
    pub frame: u32,
    pub hold: Option<Piece>,
    pub last_clear: bool,
    pub revealed: Option<RevealedHole>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Turn {
    pub piece: Piece,
    pub hold: bool,
    pub consumed: usize,
    pub frame: u32,
    pub landing: Landing,
    pub outcome: Outcome,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub turns: Vec<Turn>,
    pub after: Position,
    pub score: i64,
}

/// Optional inspection of the real beam, without a second move generator.
/// A route is a hypothesis using only the information available at its root.
pub trait SearchObserver {
    /// A fallback starts a new attempt with its own layer counts.
    fn begin(&mut self);
    /// Each viable edge is reported before pruning, and again if retained.
    fn candidate(&mut self, prefix: &[Turn], turn: &Turn, score: i64, kept: bool);
    fn chosen(&mut self, turns: &[Turn]);
}

impl Position {
    /// Plan from the current piece and at most five visible next pieces.
    pub fn plan(&self, q: &[Piece], cfg: Search) -> Option<Plan> {
        self.search(q, cfg, None, &mut None)
    }

    fn search(
        &self,
        q: &[Piece],
        cfg: Search,
        mut review: Option<&mut Decision>,
        observer: &mut Option<&mut dyn SearchObserver>,
    ) -> Option<Plan> {
        let q = &q[..q.len().min(6)];
        let depth = preview::horizon(q, self.hold, cfg.depth);
        if depth == 0 || cfg.width == 0 {
            return None;
        }
        let route = if matches!(cfg.policy, Policy::Tactical | Policy::Triple) {
            opening::route(self, q, cfg)
        } else {
            opening::Route::default()
        };
        let root = Node {
            pos: self.clone(),
            cursor: 0,
            gain: 0,
            on_route: !route.turns.is_empty(),
            score: 0,
            turns: vec![],
        };
        let budget = SearchBudget::fixed(cfg.width, depth);
        let beam = beam::search(root, budget, |layer, parents, survivors| {
            let ply = layer.ply;
            if cfg.expired() {
                return Step::Stop;
            }
            let expanded = parallel_map(parents, cfg.workers, |node| {
                if cfg.expired() {
                    vec![]
                } else {
                    node.expand(q, cfg, &route)
                }
            });
            if cfg.expired() {
                return Step::Stop;
            }
            let mut children: Vec<_> = expanded.into_iter().flatten().collect();
            if let Some(d) = review.as_deref() {
                d.terrain(self, q, &mut children);
            }
            children.sort_by_key(|n| std::cmp::Reverse(n.score));
            if let Some(trace) = observer.as_deref_mut() {
                for n in &children {
                    trace.candidate(n.turns.prefix, &n.turns.last, n.score, false);
                }
            }
            let fixed = if let Some(d) = review.as_deref_mut() {
                let mut fixed = d.protect(self, &mut children, ply, layer.width);
                if d.mode == Selection::AllSpin && layer.remaining > 0 && cfg.policy.tactical() {
                    fixed = fixed.max(allspin::protect(self, q, &mut children, cfg));
                }
                fixed
            } else {
                1
            };
            if cfg.policy.tactical() {
                tactics::prune(&mut children, layer.width, layer.remaining, fixed);
            } else {
                children.truncate(layer.width);
            }
            if cfg.expired() {
                return Step::Stop;
            }
            if children.is_empty() {
                return Step::NoMoves;
            }
            if let Some(d) = review.as_deref_mut() {
                d.record(&children);
            }
            if let Some(trace) = observer.as_deref_mut() {
                for n in &children {
                    trace.candidate(n.turns.prefix, &n.turns.last, n.score, true);
                }
            }
            survivors.extend(children.into_iter().map(Child::into_node));
            Step::Advance
        })?;
        if beam.first()?.turns.is_empty() {
            return None;
        }
        let pick = review.map_or(0, |d| d.rank(self, &beam, cfg));
        let n = beam.into_iter().nth(pick)?;
        Some(Plan {
            turns: n.turns,
            after: n.pos,
            score: n.score,
        })
    }
}

struct Node<Path = Vec<Turn>> {
    pos: Position,
    cursor: usize,
    gain: i64,
    on_route: bool,
    score: i64,
    turns: Path,
}

// Most children are immediately pruned. Borrow the shared history until
// selection, and keep the large last turn out of the array being sorted.
struct Extension<'a> {
    prefix: &'a [Turn],
    last: Box<Turn>,
}
type Child<'a> = Node<Extension<'a>>;

impl Child<'_> {
    fn first(&self) -> &Turn {
        self.turns.prefix.first().unwrap_or(&self.turns.last)
    }

    fn into_node(self) -> Node {
        let mut turns = Vec::with_capacity(self.turns.prefix.len() + 1);
        turns.extend_from_slice(self.turns.prefix);
        turns.push(*self.turns.last);
        Node {
            pos: self.pos,
            cursor: self.cursor,
            gain: self.gain,
            on_route: self.on_route,
            score: self.score,
            turns,
        }
    }
}

impl Node {
    fn expand(&self, q: &[Piece], cfg: Search, route: &opening::Route) -> Vec<Child<'_>> {
        let mut children = vec![];
        self.pos.successors(&q[self.cursor..], cfg, |pos, turn| {
            let cursor = self.cursor + turn.consumed;
            let out = &turn.outcome;
            let gain = self.gain + turn.gain(self.pos.frame);
            let on_route =
                self.on_route && route.turns.get(self.turns.len()).is_none_or(|t| t == &turn);
            let mut score = gain + evaluate(&pos, out, cfg.policy);
            if cfg.policy.tactical() {
                score += tactics::potential(
                    pos.field.board,
                    pos.hold,
                    &q[cursor..],
                    pos.duel.pending()[0],
                );
                // Keep the continuation prior at the frontier even when
                // this horizon straddles the bag boundary. Never add it to gain.
                if on_route {
                    score += route.value(self.turns.len() + 1);
                }
            }
            children.push(Child {
                pos,
                cursor,
                gain,
                on_route,
                score,
                turns: Extension {
                    prefix: &self.turns,
                    last: Box::new(turn),
                },
            });
        });
        children
    }
}
