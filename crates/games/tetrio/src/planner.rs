//! Receding-horizon S2 planner. Player zero is local. Predict no new
//! opponent locks until the next observation, and model pending packets only.
use super::movement::{Field, Landing, physics::Handling};
use super::{Duel, Outcome, Packet, Piece, parallel_map};
use aotaka_engine::{
    SearchBudget,
    beam::{self, Step},
    preview,
    turn::WorkBudget,
};
use std::time::Instant;
mod simulation;
pub(crate) use simulation::rise;
mod evaluation;
use aotaka_engine::decision::conditioning::{Basis, Condition, Placement, Public};
pub(crate) fn condition(
    p: &aotaka_engine::policy::Policy,
    enemy: Option<crate::battle::Opponent>,
) -> Condition {
    let view = enemy
        .as_ref()
        .filter(|_| p.binding().opponent)
        .map(|e| Public {
            board: &e.board,
            pending: e.pending,
            b2b: e.b2b.map_or(0, |n| n.saturating_add(1)),
            combo: e.combo.unwrap_or(0),
            held: None,
            queue: &[],
        });
    Condition::new(&p.decision, view)
}
fn conditional_edge(
    direction: Condition,
    before: &Position,
    after: &Position,
    t: &Turn,
    remaining: &[Piece],
    terrain: i64,
) -> Basis {
    let lock = t.landing.lock;
    let spin = if t.outcome.season == crate::Season::S1 && t.piece != Piece::T {
        crate::Spin::None
    } else {
        lock.spin()
    };
    direction.edge(Placement {
        board: &t.landing.after.board,
        held: after.hold,
        remaining,
        piece: t.piece,
        spin,
        pc: lock.perfect_clear,
        b2b_before: before.b2b().is_some(),
        b2b_after: t.outcome.b2b.is_some(),
        lines: lock.lines,
        raw: t.outcome.raw.iter().sum(),
        sent: t.outcome.sent.iter().sum(),
        terrain,
        effort: t
            .landing
            .path
            .bytes()
            .filter(|&c| c != b'.' && c != b'H')
            .count() as u32
            + u32::from(t.hold),
    })
}

pub(crate) mod exploration;
mod strategy;
use evaluation::evaluate;

mod allspin;
mod control;
pub(crate) use campaign::Session as CampaignSession;
use control::campaign;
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
    /// None keeps legacy Frame/Sample/Median behavior. Never affects the judge.
    pub revealed_first: Option<bool>,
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
            revealed_first: None,
        }
    }
}

impl Search {
    pub(crate) fn expired(self) -> bool {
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

type EarlyPc = (
    aotaka_engine::resources::PcRequest,
    aotaka_engine::resources::PcTask,
);

/// Owned by one configured decision. A root hit saves the physical parent
/// expansion; opening advice, scores and tactical evidence are recomputed.
/// The player, season, clock, handling and projected holes are immutable
/// within the request. The no-preview rescue can change the queue.
pub(crate) struct MainWork {
    pc_job: Option<EarlyPc>,
    pub budget: WorkBudget,
    pub root_reuses: usize,
    pub proposal: Option<String>,
    pub read: Option<aotaka_engine::decision::Read>,
    pub pc_tail: Option<aotaka_engine::strategy::Carry>,
    pub campaign: campaign::Seed,
    cache: Option<RootMoves>,
}

#[derive(Default)]
struct RootMoves {
    queue: Vec<Piece>,
    moves: Vec<(Position, Turn)>,
}

impl MainWork {
    /// Launch from the already masked seat view. The same shape and public
    /// supply must still match when the beam asks for PC advice.
    pub(crate) fn reserve_pc(
        &mut self,
        pos: &Position,
        q: &[Piece],
        cfg: Search,
        p: &aotaka_engine::policy::Policy,
    ) -> usize {
        self.pc_job = control::Control::early(pos, q, cfg, p);
        usize::from(self.pc_job.is_some())
    }

    /// Generate only timed legal moves. Scoring, tactical labels and selection
    /// still use the final exploration proposal after both tasks complete.
    pub(crate) fn prime_root(&mut self, view: &Position, q: &[Piece], cfg: Search) {
        if cfg.expired() || !self.budget.admit(1) {
            return;
        }
        let q = &q[..q.len().min(6)];
        let mut root = RootMoves {
            queue: q.to_vec(),
            moves: Vec::new(),
        };
        view.successors(q, Search { workers: 1, ..cfg }, |pos, t| {
            root.moves.push((pos, t))
        });
        self.cache = Some(root);
    }

    pub fn new(limit: u64, widening: bool) -> Self {
        Self {
            budget: WorkBudget::new(limit),
            root_reuses: 0,
            proposal: None,
            read: None,
            pc_tail: None,
            campaign: Default::default(),
            cache: widening.then(RootMoves::default),
            pc_job: None,
        }
    }
}

impl Position {
    /// Plan from the current piece and at most five visible next pieces.
    pub fn plan(&self, q: &[Piece], cfg: Search) -> Option<Plan> {
        self.search(q, cfg, None, &mut None, None)
    }

    fn search(
        &self,
        q: &[Piece],
        cfg: Search,
        mut review: Option<&mut Decision>,
        observer: &mut Option<&mut dyn SearchObserver>,
        mut work: Option<&mut MainWork>,
    ) -> Option<Plan> {
        let q = &q[..q.len().min(6)];
        let depth = preview::horizon(q, self.hold, cfg.depth);
        if depth == 0 || cfg.width == 0 {
            return None;
        }
        let seed = work.as_ref().map(|w| w.campaign).unwrap_or_default();
        let mut primed = false;
        let route = if let Some(c) = review.as_deref_mut().and_then(|d| d.control.as_mut()) {
            c.pc_tail = work.as_deref().and_then(|w| w.pc_tail.clone());
            c.campaign = seed.into();
            c.begin(work.as_deref().and_then(|w| w.read.clone()));
            let job = work.as_deref_mut().and_then(|w| w.pc_job.take());
            c.opening(self, q, cfg, job, || {
                // While PCF works, generate the regular beam's timed root.
                // Only scoring and tactical protection depend on solver hints.
                if let Some(w) = work.as_deref_mut() {
                    let root = w.cache.get_or_insert_with(RootMoves::default);
                    if root.queue != q && w.budget.admit(1) {
                        root.moves.clear();
                        self.successors(q, Search { workers: 1, ..cfg }, |pos, t| {
                            root.moves.push((pos, t))
                        });
                        root.queue = q.to_vec();
                        primed = true;
                    }
                }
            })
        } else if matches!(cfg.policy, Policy::Tactical | Policy::Triple) {
            opening::route(self, q, cfg)
        } else {
            opening::Route::default()
        };
        let root = Node {
            basis: Basis::default(),
            pos: self.clone(),
            track: seed.root(),
            cursor: 0,
            gain: 0,
            evidence: 0,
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
            let control = review.as_deref().and_then(|d| d.control.as_ref());
            // Reserve before dispatch so the number of workers cannot change
            // which parents participate in a committed layer.
            let batch = if work.is_some() { 32 } else { parents.len() };
            let mut root_moves = None;
            if let Some(w) = work.as_deref_mut() {
                if ply == 0
                    && let Some(root) = &mut w.cache
                {
                    if root.queue == q {
                        w.root_reuses += usize::from(!primed);
                    } else {
                        if !w.budget.admit(1) {
                            return Step::Stop;
                        }
                        root.moves.clear();
                        self.successors(q, cfg, |pos, turn| root.moves.push((pos, turn)));
                        if cfg.expired() {
                            return Step::Stop;
                        }
                        root.queue = q.to_vec();
                    }
                    root_moves = Some(root.moves.as_slice());
                } else if !w.budget.admit(parents.len()) {
                    return Step::Stop;
                }
            }
            let mut children = Vec::new();
            // Consume ordered batches to release intermediate vectors early.
            // The stable sort below preserves parent order on equal scores.
            for group in parents.chunks(batch) {
                let expanded = parallel_map(group, cfg.workers, |node| {
                    if cfg.expired() {
                        vec![]
                    } else {
                        node.expand(q, cfg, &route, control, root_moves)
                    }
                });
                if cfg.expired() {
                    return Step::Stop;
                }
                children.extend(expanded.into_iter().flatten());
            }
            if ply == 0
                && let Some(c) = review.as_deref_mut().and_then(|d| d.control.as_mut())
            {
                c.training_roots(&children);
            }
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
                if let Some(c) = d.control.as_mut() {
                    fixed = c.protect(&mut children, layer.width, fixed);
                }
                fixed
            } else {
                1
            };
            let (pc, combo) = review
                .as_deref()
                .and_then(|d| d.control.as_ref())
                .map_or((cfg.policy.tactical(), cfg.policy.tactical()), |c| {
                    (c.tactics.pc.enabled(), c.tactics.combo.enabled())
                });
            if pc || combo {
                tactics::prune(
                    &mut children,
                    layer.width,
                    layer.remaining,
                    fixed,
                    pc,
                    combo,
                    review.as_deref().and_then(|d| d.control.as_ref()),
                );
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
                if let Some(c) = d.control.as_mut() {
                    c.record(&children, self, q);
                }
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
        let pick = review.map_or(0, |d| {
            let proposal = work.as_ref().and_then(|w| w.proposal.as_deref());
            let i = d.choose(self, &beam, cfg, proposal);
            if let Some(c) = d.control.as_mut() {
                c.proof(&beam[i], self, q, cfg, &route);
                c.prove_campaign(&beam, i, self, q, cfg, &route);
            }
            i
        });
        let n = beam.into_iter().nth(pick)?;
        Some(Plan {
            turns: n.turns,
            after: n.pos,
            score: n.score,
        })
    }
}

struct Node<Path = Vec<Turn>> {
    basis: Basis,
    pos: Position,
    track: Option<Box<campaign::Track>>,
    cursor: usize,
    gain: i64,
    on_route: bool,
    evidence: u8,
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
            basis: self.basis,
            pos: self.pos,
            track: self.track,
            cursor: self.cursor,
            gain: self.gain,
            on_route: self.on_route,
            evidence: self.evidence,
            score: self.score,
            turns,
        }
    }
}

impl Node {
    fn expand(
        &self,
        q: &[Piece],
        cfg: Search,
        route: &opening::Route,
        control: Option<&control::Control>,
        root_moves: Option<&[(Position, Turn)]>,
    ) -> Vec<Child<'_>> {
        let mut children = vec![];
        let scoring = control.filter(|c| c.scoring_enabled());
        let odds = control
            .map(|c| c.odds(&self.pos, &q[self.cursor..], cfg))
            .unwrap_or_default();
        let mut score_child = |pos: Position, turn: Turn| {
            let cursor = self.cursor + turn.consumed;
            let out = &turn.outcome;
            let on_route = self.on_route
                && control.is_none_or(|c| c.active(&self.pos).opening.enabled())
                && (route.turns.get(self.turns.len()).is_none_or(|t| t == &turn)
                    || (self.turns.is_empty() && control.is_some_and(|c| c.on_book_move(&turn))));
            let mut gain = self.gain + turn.gain(self.pos.frame);
            if self.turns.is_empty()
                && let Some(c) = control
            {
                gain += c.four_prior(&turn);
            }
            let mut position = evaluate(&pos, out, cfg.policy);
            let mut basis = Basis::default();
            if let Some(c) = control.filter(|c| c.condition.active) {
                let edge =
                    conditional_edge(c.condition, &self.pos, &pos, &turn, &q[cursor..], position);
                basis = self.basis.extend(edge, 100);
                position += i64::from(c.condition.score(basis));
            }
            if let Some(c) = scoring {
                // on_route retains a completion prior even after the template
                // ends. Only actual template moves suppress the wait penalty.
                let opening = on_route && self.turns.len() < route.turns.len();
                let delta = c.adjust(&self.pos, &pos, &turn, &q[self.cursor..], opening);
                gain += i64::from(delta.gain());
                position += i64::from(delta.terrain());
            }
            if let Some(c) = control.filter(|c| c.strategic) {
                let extra = c.tactical(&self.pos, &pos, &turn, self.turns.last(), &q[cursor..]);
                gain += i64::from(extra.gain());
                position += i64::from(extra.terrain() + c.odds_value(&odds, &turn));
            }
            let track = control.and_then(|c| {
                c.track(
                    self.track.as_deref(),
                    &self.pos,
                    &pos,
                    &turn,
                    &q[cursor..],
                    campaign::Step {
                        ply: self.turns.len(),
                        opening: on_route && self.turns.len() < route.turns.len(),
                    },
                )
            });
            if let Some(branch) = &track {
                gain += i64::from(branch.plan.gain);
                position += i64::from(branch.plan.terrain);
            }
            let mut score = gain + position;
            let tee = control.map_or(cfg.policy.tactical(), |c| c.tee);
            if cfg.policy.tactical() || tee || on_route {
                score += tactics::potential(
                    pos.field.board,
                    pos.hold,
                    &q[cursor..],
                    pos.duel.pending()[0],
                    cfg.policy.tactical(),
                    tee,
                    control.map_or(15, |c| c.danger()),
                );
                // Keep the continuation prior at the frontier even when
                // this horizon straddles the bag boundary. Never add it to gain.
                if on_route {
                    score += route.value(self.turns.len() + 1);
                }
            }
            // Every other bit records an event that actually occurred in
            // this projected prefix. Opening depends on still following it.
            let mut evidence =
                self.evidence & !control::bit(aotaka_engine::policy::Tactic::Opening);
            if let Some(c) = control {
                evidence |= c.evidence(&self.pos, &pos, &turn, on_route, &mut score);
            }
            children.push(Child {
                basis,
                track,
                evidence,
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
        };
        if let Some(moves) = root_moves {
            for (pos, turn) in moves {
                score_child(pos.clone(), turn.clone());
            }
        } else {
            self.pos.successors(&q[self.cursor..], cfg, score_child);
        }
        if let Some(c) = control {
            c.finish_family(&mut children, self.turns.len());
        }
        children
    }
}
