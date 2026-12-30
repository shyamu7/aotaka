//! Tactical evidence belongs to a single continuation. Two lines sharing
//! an input must not pool their claims, attack or safety margins.
use super::{Child, Decision, Node, Position, Search, Selection, Turn, opening};
use crate::{Piece, Spin, battle::Opponent};
use aotaka_engine::policy::{Mode, Policy, Tactic, Tactics, four_wide};
use aotaka_engine::resources::{self, Hint};
use aotaka_engine::scoring::{Delta, Step};
use serde_json::{Value, json};
pub(in crate::planner) mod campaign;
mod dispatch;

pub(super) fn matches(h: &Hint, t: &Turn) -> bool {
    if h.piece != t.piece || h.hold != t.hold || !t.outcome.risen.is_empty() {
        return false;
    }
    let mut cells = t.landing.cells;
    cells.sort_unstable();
    cells == h.cells
}

pub(super) fn bit(t: Tactic) -> u8 {
    1 << t as u8
}

fn labels(bits: u8) -> Vec<&'static str> {
    Tactic::ALL
        .into_iter()
        .filter(|&t| bits & bit(t) != 0)
        .map(Tactic::as_str)
        .collect()
}

#[derive(Debug)]
pub(super) struct Control {
    pub(super) condition: super::Condition,
    policy: Policy,
    pub(super) campaign: campaign::Review,
    pub tactics: Tactics,
    pub tee: bool,
    pub unconditional_response: bool,
    extra_dig: bool,
    family: Option<&'static str>,
    imported: Vec<Hint>,
    solver: Vec<Hint>,
    four: Option<resources::FourLine>,
    reset: Option<resources::Reset>,
    comparison: Option<aotaka_engine::strategy::Comparison>,
    pub pc_tail: Option<aotaka_engine::strategy::Carry>,
    reused: bool,
    pc_parallel: bool,
    pc_overlap: bool,
    pub strategic: bool,
    bag: aotaka_core::supply::Bag,
    solver_matched: usize,
    solver_selected: bool,
    pc_phase: &'static str,
    visible_enemy: Option<Opponent>,
    proposed: u8,
    retained: u8,
    compared: u8,
    selected: u8,
    ordinary: usize,
    reason: &'static str,
    rejected_unsafe: u8,
    // Hold the chosen turns only. JSON rendering must not spend clock
    // budget that could otherwise complete another width pass.
    pub(super) proof: Vec<Turn>,
    available: u32,
    evaluation: Option<Value>,
    exploration: Option<Value>,
    arbitration: dispatch::Arbitration,
    training: Option<aotaka_engine::training::Roots>,
    features: Option<Value>,
}

// This cache lives for one lookup. Each edge key includes the real active
// piece as well as the played piece so that an empty Hold consumes two draws.
type BookEdge = (Piece, Piece, bool, [(u8, u8); 4]);
#[derive(Default)]
struct BookPaths(std::collections::HashMap<Vec<BookEdge>, Option<Position>>);

impl BookPaths {
    #[allow(clippy::too_many_arguments)]
    fn reachable(
        &mut self,
        c: &Control,
        root: &Position,
        cfg: Search,
        prefix: &[Hint],
        board: &crate::Board,
        goal: &Hint,
        queue: &[Piece],
    ) -> bool {
        let mut pos = root.clone();
        let mut key = Vec::with_capacity(prefix.len() + 1);
        let mut rest = queue;
        for (i, h) in prefix.iter().chain(std::iter::once(goal)).enumerate() {
            if i == prefix.len() && &pos.field.board != board {
                return false;
            }
            let active = c.active(&pos);
            if !active.opening.enabled()
                || (h.pc && !active.pc.enabled())
                || !pos.valid_start(rest, cfg)
            {
                return false;
            }
            let Some(draw) = pos.draw(rest, h.hold) else {
                return false;
            };
            if draw.piece != h.piece || h.hold && pos.hold == Some(rest[0]) {
                return false;
            }
            key.push((rest[0], h.piece, h.hold, h.cells));
            let next = self.0.entry(key.clone()).or_insert_with(|| {
                pos.moves(h.piece, h.hold, cfg).into_iter().find_map(|m| {
                    let mut cells = m.cells;
                    cells.sort_unstable();
                    if cells != h.cells {
                        return None;
                    }
                    let (after, t) = pos.resolve(draw, m, cfg)?;
                    matches(h, &t).then_some(after)
                })
            });
            let Some(next) = next else {
                return false;
            };
            pos = next.clone();
            rest = &rest[draw.consumed..];
        }
        rest.is_empty() || pos.valid_start(rest, cfg)
    }
}

impl Control {
    fn phase(pos: &Position, p: &Policy) -> (&'static str, Tactics) {
        let mut tactics = p.tactics;
        let carry = pos.duel.players[0].dpc_start.is_some();
        let (pc_phase, enabled) = if carry || (pos.locks() > 0 && pos.field.board.0 == [0; 10]) {
            ("continuation", p.pc.allow_continuation)
        } else if pos.locks() < 10 {
            ("opening", p.pc.allow_opening)
        } else {
            ("midgame", p.pc.allow_midgame)
        };
        if !enabled {
            tactics.pc = Mode::Off
        }
        if (!carry && (pos.locks() >= 14 || pc_phase == "continuation")) || pos.field.garbage != 0 {
            tactics.opening = Mode::Off
        }
        if pos.locks() >= 14 && !p.four_wide.allow_midgame {
            tactics.four_wide = Mode::Off
        }
        (pc_phase, tactics)
    }

    pub(super) fn order(&self) -> aotaka_engine::strategy::PcOrder {
        self.policy.strategy.pc_order
    }

    // Only opt-in campaigns may change legacy ordering at a phase boundary.
    pub(super) fn active(&self, before: &Position) -> Tactics {
        if self.policy.strategy.campaign.enabled {
            let mut t = Self::phase(before, &self.policy).1;
            // Re-evaluating phase may enable a future continuation. It must
            // not restore an opener or well vetoed for this entire search.
            if self.policy.decision.adaptive {
                self.arbitration.apply_veto(&mut t);
            }
            t
        } else {
            self.tactics
        }
    }

    // PCF routes end at their first PC. Re-evaluate permission at each
    // intermediate lock, including the end of an active DPC window.
    pub(super) fn permitted_pc(&self, root: &Position, route: &[resources::PcStep]) -> bool {
        if !self.policy.strategy.campaign.enabled {
            return self.tactics.pc.enabled();
        }
        let mut pos = root.clone();
        for step in route {
            if !self.active(&pos).pc.enabled() {
                return false;
            }
            let own = &mut pos.duel.players[0];
            own.locks += 1;
            if own
                .dpc_start
                .is_some_and(|start| own.locks.saturating_sub(start) >= 15)
            {
                own.dpc_start = None;
            }
            pos.field.board = step.board;
        }
        true
    }

    pub(super) fn danger(&self) -> u8 {
        let o = self.policy.strategy.campaign;
        if o.enabled { o.danger } else { 15 }
    }

    pub fn new(
        pos: &Position,
        p: &Policy,
        cfg: Search,
        mode: Selection,
        enemy: Option<Opponent>,
    ) -> Self {
        let (pc_phase, tactics) = Self::phase(pos, p);
        // In a non-tactical legacy Roof preset the only T prior is the
        // separate half bonus. Do not also apply the full slot prior.
        let tee = tactics.tspin.enabled()
            && (cfg.policy.tactical() || !matches!(mode, Selection::Roof | Selection::AllSpin));
        Self {
            condition: super::condition(p, enemy),
            policy: p.clone(),
            campaign: Default::default(),
            tactics,
            tee,
            // Only an inherited legacy timing/cadence preset requires charge.
            // A plain base plus an explicit response works on uncharged turns.
            unconditional_response: !matches!(
                crate::record::settings::strategy(&p.base),
                Ok((_, Selection::Timing | Selection::Cadence, _))
            ),
            family: None,
            imported: Vec::new(),
            solver: Vec::new(),
            four: None,
            reset: None,
            comparison: None,
            pc_tail: None,
            reused: false,
            pc_parallel: false,
            pc_overlap: false,
            strategic: !p.strategy.is_default(),
            bag: Default::default(),
            solver_matched: 0,
            solver_selected: false,
            pc_phase,
            visible_enemy: enemy,
            extra_dig: p.base == "native"
                || !matches!(
                    mode,
                    Selection::Timing
                        | Selection::Cadence
                        | Selection::Dig
                        | Selection::Lanes
                        | Selection::Bank
                        | Selection::Release
                ),
            proposed: 0,
            retained: 0,
            compared: 0,
            selected: 0,
            ordinary: 0,
            reason: "no_completed_layer",
            rejected_unsafe: 0,
            proof: vec![],
            available: 0,
            evaluation: None,
            exploration: None,
            arbitration: Default::default(),
            training: None,
            features: None,
        }
    }

    fn request(pos: &Position, q: &[Piece], cfg: Search, p: &Policy) -> resources::PcRequest {
        let dpc = p.tactics.opening.enabled()
            && p.opening
                .allowed
                .as_ref()
                .is_none_or(|names| names.iter().any(|s| s == "cc-dpc"));
        resources::PcRequest::new(
            &pos.field.board,
            pos.hold,
            q,
            pos.bag_after_preview(q),
            cfg.depth,
            8,
            dpc,
        )
        .expectimax(p.strategy.pc_expectimax)
        .four_line(p.strategy.pc_four_line, p.strategy.pc_samples)
    }

    pub(super) fn early(
        pos: &Position,
        q: &[Piece],
        cfg: Search,
        p: &Policy,
    ) -> Option<super::EarlyPc> {
        if !p.strategy.pc_overlap
            || !p.strategy.pc_chain
            || !p.pc.allow_continuation
            || !Self::phase(pos, p).1.pc.enabled()
            || cfg.deadline.is_some()
            || p.search.max_expansions != 0
            || pos.duel.pending()[0] != 0
            || cfg.workers < 2
        {
            return None;
        }
        let r = Self::request(pos, &q[..q.len().min(6)], cfg, p);
        r.launch(cfg.workers).map(|task| (r, task))
    }

    pub fn opening(
        &mut self,
        pos: &Position,
        q: &[Piece],
        cfg: Search,
        early: Option<super::EarlyPc>,
        prepare_root: impl FnOnce(),
    ) -> opening::Route {
        self.arbitration.book =
            self.tactics.opening.enabled() && pos.field.board.0.iter().all(|&v| v < 1 << 10);
        self.available = 0;
        self.family = None;
        self.imported.clear();
        self.proposed = 0;
        self.retained = 0;
        self.solver_matched = 0;
        self.solver_selected = false;
        self.solver.clear();
        self.four = None;
        self.reset = None;
        self.comparison = None;
        let tail = self.pc_tail.take();
        let enhanced = cfg.deadline.is_none() && self.policy.search.max_expansions == 0;
        let chain = enhanced && self.policy.strategy.pc_chain && self.policy.pc.allow_continuation;
        self.reused = false;
        self.bag = pos.bag_after_preview(q);
        let pc_allowed =
            self.tactics.pc.enabled() && cfg.deadline.is_none() && pos.duel.pending()[0] == 0;
        let cached = tail
            .filter(|_| pc_allowed && self.policy.strategy.pc_reuse)
            .and_then(|t| t.resume(pos.locks(), &pos.field.board, pos.hold, q, cfg.depth))
            .filter(|r| self.permitted_pc(pos, r));
        let request = (chain && pc_allowed && cached.is_none())
            .then(|| Self::request(pos, q, cfg, &self.policy));
        let task = request.as_ref().and_then(|r| {
            early
                .filter(|(key, _)| key == r)
                .map(|(_, job)| job)
                .or_else(|| r.launch(cfg.workers))
        });
        self.pc_parallel = task.is_some();
        let book_cfg = if self.pc_parallel {
            Search { workers: 1, ..cfg }
        } else {
            cfg
        };
        let opening = self.book(pos, q, book_cfg, enhanced);
        self.pc_overlap = self.policy.strategy.pc_overlap && self.pc_parallel;
        if self.pc_overlap {
            prepare_root();
        }
        let routes = request.map(|r| {
            let (routes, plans) = r.advice(task);
            self.four = plans.into_iter().find(|plan| {
                let h = &plan.first;
                let end = pos.locks().saturating_add(plan.locks as u64);
                if !self.policy.pc.allow_midgame
                    && end > 10
                    && pos.duel.players[0]
                        .dpc_start
                        .is_none_or(|start| end > start.saturating_add(15))
                {
                    return false;
                }
                let Some(draw) = pos.draw(q, h.hold) else {
                    return false;
                };
                draw.piece == h.piece
                    && pos.moves(h.piece, h.hold, cfg).into_iter().any(|m| {
                        let mut cells = m.cells;
                        cells.sort_unstable();
                        cells == h.cells
                            && pos.resolve(draw, m, cfg).is_some_and(|(after, t)| {
                                matches(h, &t) && after.valid_start(&q[draw.consumed..], cfg)
                            })
                    })
            });
            routes
        });
        if pc_allowed
            && let Some(route) = if let Some(rest) = cached {
                self.reused = true;
                Some(rest)
            } else if !chain
                && self.policy.strategy.pc_order == aotaka_engine::strategy::PcOrder::First
            {
                resources::pc_route(&pos.field.board, pos.hold, q, cfg.depth)
                    .filter(|r| self.permitted_pc(pos, r))
            } else {
                let (best, stats) = super::strategy::compare(pos, q, cfg, self, routes);
                self.comparison = Some(stats);
                best
            }
        {
            if self.policy.strategy.pc_reuse {
                self.pc_tail = aotaka_engine::strategy::Carry::after(pos.locks(), q, &route);
            }
            self.reset = route.first().and_then(|s| s.reset);
            self.solver.extend(route.into_iter().map(|s| s.hint));
        }
        opening
    }

    fn book(&mut self, pos: &Position, q: &[Piece], cfg: Search, enhanced: bool) -> opening::Route {
        if !self.tactics.opening.enabled() {
            return opening::Route::default();
        }
        let allowed = self.policy.opening.allowed.as_deref();
        let local = allowed.map(|names| {
            names
                .iter()
                .filter(|s| !resources::FAMILIES.contains(&s.as_str()))
                .cloned()
                .collect::<Vec<_>>()
        });
        let carry = self.pc_phase == "continuation";
        let mut route = if carry {
            opening::Route::default()
        } else {
            opening::ordered(pos, q, cfg, local.as_deref())
        };
        if !cfg.expired() && q.len() == 6 && pos.duel.pending()[0] == 0 {
            // The local catalogue wins on an implicit tie. An explicit
            // list orders local and imported families together.
            let before = match (allowed, route.family) {
                (Some(list), Some(id)) => Some(&list[..list.iter().position(|s| s == id).unwrap()]),
                (None, Some(_)) => Some(&[][..]),
                (order, None) => order,
            };
            let depth = if cfg.deadline.is_none() {
                self.policy.strategy.book_depth
            } else {
                0
            };
            let hints: Vec<_> = if enhanced && self.policy.strategy.book_mirror {
                let mut witness = BookPaths::default();
                resources::checked_opening_lines(
                    &pos.field.board,
                    pos.hold,
                    q,
                    self.bag,
                    before,
                    &self.policy.strategy.exclude,
                    depth,
                    |prefix, board, h, queue| {
                        witness.reachable(self, pos, cfg, prefix, board, h, queue)
                    },
                )
            } else {
                resources::ranked_opening_hints(
                    &pos.field.board,
                    pos.hold,
                    q,
                    self.bag,
                    before,
                    &self.policy.strategy.exclude,
                    depth,
                )
            }
            .into_iter()
            .filter(|h| (h.source == "cc-dpc") == carry && (!h.pc || self.tactics.pc.enabled()))
            .collect();
            if !hints.is_empty() {
                let mut matched = None;
                pos.successors(q, cfg, |_, turn| {
                    if let Some(i) = hints.iter().position(|h| matches(h, &turn))
                        && matched.as_ref().is_none_or(|(best, _)| i < *best)
                    {
                        matched = Some((i, turn));
                    }
                });
                if let Some((i, turn)) = matched
                    && !cfg.expired()
                {
                    let source = hints[i].source;
                    self.imported = if self.policy.strategy.book_depth > 0 && cfg.deadline.is_none()
                    {
                        vec![hints[i]]
                    } else {
                        hints.into_iter().filter(|h| h.source == source).collect()
                    };
                    route = opening::Route {
                        turns: vec![turn],
                        family: Some(source),
                        finish: 0,
                    };
                }
            }
        }
        self.family = route.family;
        route
    }

    pub(super) fn four_prior(&self, t: &Turn) -> i64 {
        self.four
            .filter(|p| matches(&p.first, t))
            .map_or(0, |p| i64::from(p.prior()))
    }

    pub fn on_book_move(&self, turn: &Turn) -> bool {
        self.imported.iter().any(|h| matches(h, turn))
    }

    fn mask(&self, mode: Mode) -> u8 {
        Tactic::ALL
            .into_iter()
            .filter(|&t| self.tactics.get(t) == mode)
            .fold(0, |mask, t| mask | bit(t))
    }

    pub fn evidence(
        &self,
        before: &Position,
        after: &Position,
        t: &Turn,
        on_route: bool,
        score: &mut i64,
    ) -> u8 {
        let lock = t.landing.lock;
        let active = self.active(before);
        let mut bits = 0;
        if active.pc.enabled() && lock.perfect_clear {
            bits |= bit(Tactic::Pc)
        }
        if active.opening.enabled() && on_route {
            bits |= bit(Tactic::Opening)
        }
        if active.combo.enabled() && t.outcome.combo.is_some_and(|n| n > 0) {
            bits |= bit(Tactic::Combo)
        }
        if active.tspin.enabled()
            && t.piece == Piece::T
            && lock.lines > 0
            && lock.spin() != Spin::None
        {
            bits |= bit(Tactic::Tspin);
        }
        if active.dig.enabled() && lock.garbage_lines > 0 {
            bits |= bit(Tactic::Dig)
        }
        if active.four_wide.enabled() && t.outcome.risen.is_empty() {
            let cfg = self.policy.four_wide;
            let from = four_wide(&before.field.board, cfg);
            let to = four_wide(&after.field.board, cfg);
            let low = after.field.board.0.iter().all(|&c| c < 1 << self.danger())
                && after.duel.pending()[0] == 0;
            // A well is only a search prior. A clearing input must actually
            // fit its mouth before a line can claim the four-wide tactic.
            if low
                && let Some(w) = to
                && w.depth >= 2
                && w.residue <= 6
                && lock.lines == 0
                && from.is_none_or(|f| f.start != w.start || f.depth < w.depth)
            {
                *score += i64::from(w.potential.min(4)) * 24;
            }
            if (!self.policy.strategy.campaign.enabled
                || aotaka_engine::features::peak(&after.field.board) as u64
                    + after.duel.pending()[0]
                    < u64::from(self.danger()))
                && let Some(w) = from
                && lock.lines > 0
                && w.residue <= 6
                && t.landing
                    .cells
                    .iter()
                    .all(|&(x, _)| (w.start..w.start + 4).contains(&(x as usize)))
                && (to.is_some_and(|next| next.start == w.start && next.residue <= 6)
                    || t.outcome.combo.is_some_and(|n| n > 0))
            {
                bits |= bit(Tactic::FourWide);
            }
        }
        // Without predictive Timing, a public high stack can still make
        // immediate pressure matter. Never infer their queue or hold.
        if let Some(enemy) = self.visible_enemy
            && self.policy.opponent.response == aotaka_engine::policy::Response::Off
        {
            let height = enemy
                .board
                .0
                .iter()
                .map(|x| 64 - x.leading_zeros())
                .max()
                .unwrap();
            let exposure = (u64::from(height) + enemy.pending.min(8)).saturating_sub(14);
            *score += (exposure * t.outcome.sent.iter().sum::<u64>().min(8)) as i64;
        }
        bits
    }

    pub fn protect(&mut self, children: &mut [Child<'_>], width: usize, mut fixed: usize) -> usize {
        self.proposed |= children.iter().fold(0, |n, c| n | c.evidence);
        // Retain only a continuous, executable prefix. A matching last
        // placement reached from a different history is not a PCF route.
        // The final lock needs independent evidence from the local judge.
        let depth = children.first().map_or(0, |n| n.turns.prefix.len() + 1);
        let prefix = self.solver.get(..depth).filter(|p| !p.is_empty());
        let follows = |n: &Child<'_>| {
            prefix.is_some_and(|route| {
                matches(&route[depth - 1], &n.turns.last)
                    && n.turns.prefix.iter().zip(route).all(|(t, h)| matches(h, t))
                    && (depth < self.solver.len() || n.turns.last.landing.lock.perfect_clear)
            })
        };
        let reachable = prefix.is_some() && children.iter().any(follows);
        if reachable {
            self.solver_matched = self.solver_matched.max(depth);
        }
        // Always retain the ordinary leader. A single representative can
        // satisfy several permissions, but wins no cumulative bonus.
        for priority in [Mode::Force, Mode::Prefer, Mode::Auto] {
            let mut mask = self.mask(priority);
            if priority == Mode::Auto {
                mask &= (if self.extra_dig { bit(Tactic::Dig) } else { 0 }) | bit(Tactic::FourWide);
            }
            // First honor a proven tactic, then consider a hint of the
            // same priority. Rotations can move the solver's candidate.
            if mask != 0
                && (fixed < width || (priority == Mode::Force && width > 1))
                && let Some(i) = children.iter().position(|n| n.evidence & mask != 0)
                && i >= fixed.min(width)
            {
                let slot = fixed.min(width - 1);
                children[slot..=i].rotate_right(1);
                fixed = slot + 1;
            }
            if self.tactics.pc == priority
                && fixed < width.min(children.len())
                && reachable
                && self.solver.len() > 1
                && let Some(i) = children.iter().position(follows)
                && i >= fixed
            {
                children[fixed..=i].rotate_right(1);
                fixed += 1;
            }
        }
        if self.policy.decision.book_first
            && self.arbitration.book
            && fixed < width
            && let Some(i) = children
                .iter()
                .position(|n| n.evidence & bit(Tactic::Opening) != 0)
            && i >= fixed
        {
            children[fixed..=i].rotate_right(1);
            fixed += 1;
        }
        self.campaign
            .protect(children, width, fixed, self.policy.strategy.campaign)
    }

    pub fn odds(&self, pos: &Position, q: &[Piece], cfg: Search) -> Vec<aotaka_engine::odds::Odds> {
        if self.active(pos).pc.enabled()
            && self.policy.strategy.pc_odds != 0
            && cfg.deadline.is_none()
            && pos.duel.pending()[0] == 0
        {
            aotaka_engine::odds::next(&pos.field.board, pos.hold, q, self.bag, 4)
        } else {
            vec![]
        }
    }
    pub fn odds_value(&self, odds: &[aotaka_engine::odds::Odds], t: &Turn) -> i32 {
        aotaka_engine::odds::value(
            odds,
            t.hold,
            t.piece,
            t.landing.cells,
            self.policy.strategy.pc_odds,
        )
    }
    pub fn tactical(
        &self,
        before: &Position,
        after: &Position,
        t: &Turn,
        prev: Option<&Turn>,
        remaining: &[Piece],
    ) -> aotaka_engine::strategy::Adjustment {
        let edge = self.edge(before, after, t, remaining);
        self.policy.strategy.adjust(
            self.active(before),
            self.policy.four_wide,
            prev.map(|p| super::strategy::history(p, before)),
            &edge,
        )
    }

    fn edge<'a>(
        &self,
        before: &'a Position,
        after: &'a Position,
        t: &'a Turn,
        remaining: &'a [Piece],
    ) -> aotaka_engine::strategy::Edge<'a> {
        let lock = t.landing.lock;
        aotaka_engine::strategy::Edge {
            before: &before.field.board,
            after: &after.field.board,
            held: after.hold,
            remaining,
            bag: self.bag,
            piece: t.piece,
            spin: lock.spin(),
            lines: u32::from(lock.lines),
            cells: &t.landing.cells,
            pc: lock.perfect_clear,
            streak: t.outcome.combo.map_or(0, |n| n.saturating_add(1)),
            before_streak: before.duel.players[0]
                .combo
                .map_or(0, |n| n.saturating_add(1)),
            b2b: t.outcome.b2b.is_some(),
            pending: before.duel.players[0].pending(),
            rise: t.outcome.risen.iter().map(|p| p.lines).sum(),
            virtual_rise: 0,
        }
    }

    pub fn scoring_enabled(&self) -> bool {
        self.policy.scoring.enabled()
    }

    pub fn adjust(
        &self,
        before: &Position,
        after: &Position,
        t: &Turn,
        remaining: &[Piece],
        opening: bool,
    ) -> Delta {
        self.policy
            .scoring
            .evaluate(&self.step(before, after, t, remaining, opening))
    }

    fn step<'a>(
        &'a self,
        before: &'a Position,
        after: &'a Position,
        t: &Turn,
        remaining: &[Piece],
        opening: bool,
    ) -> Step<'a> {
        let has_i = [false, true].into_iter().any(|hold| {
            aotaka_engine::preview::draw(remaining, before.hold, hold)
                .is_some_and(|d| d.piece == Piece::I)
        });
        let lock = t.landing.lock;
        let rows = |n: u64| u32::try_from(n).unwrap_or(u32::MAX);
        Step {
            before: &before.field.board,
            after: &after.field.board,
            incoming: rows(before.duel.players[0].pending()),
            // Projection has already inserted all risen rows into the board.
            rise_before: 0,
            rise_after: 0,
            has_i,
            placed: t.piece,
            lines: u32::from(lock.lines),
            full_spin: lock.spin() == Spin::Full,
            pc: lock.perfect_clear,
            opening,
            sent: rows(t.outcome.sent.iter().sum()),
            cancelled: rows(t.outcome.cancelled),
            enemy: self
                .visible_enemy
                .as_ref()
                .map(|o| (&o.board, rows(o.pending))),
            time: t.frame - before.frame,
        }
    }

    // Reconstruct the last edge of the chosen line from its saved landings.
    // This keeps diagnostics out of every node in the beam. No new search,
    // physics or future draws are involved.
    fn evaluation(
        &self,
        selected: &Node,
        root: &Position,
        mut q: &[Piece],
        cfg: Search,
        route: &opening::Route,
    ) -> Option<Value> {
        let (last, prefix) = selected.turns.split_last()?;
        let mut before = root.clone();
        for t in prefix {
            let draw = before.draw(q, t.hold)?;
            before = before.resolve(draw, t.landing.clone(), cfg)?.0;
            q = &q[t.consumed..];
        }
        let opening = selected.on_route && prefix.len() < route.turns.len();
        let delta = self.adjust(&before, &selected.pos, last, q, opening);
        // Same beam score as the selected alternative. Opponent reranking
        // is reported separately and does not accrue to the next lock.
        let mut report = json!({
            "delta":delta,"reward":selected.gain,
            "position":selected.score-selected.gain,"score":selected.score,
            "time_unit":"frames",
        });
        if self.strategic {
            let mut extra = self.tactical(
                &before,
                &selected.pos,
                last,
                prefix.last(),
                &q[last.consumed..],
            );
            extra.pc_odds = self.odds_value(&self.odds(&before, q, cfg), last);
            report["strategy"] = json!({"last":extra,"pc":self.comparison,"pc_reused":self.reused});
        }
        Some(report)
    }

    pub fn proof(
        &mut self,
        selected: &Node,
        root: &Position,
        q: &[Piece],
        cfg: Search,
        route: &opening::Route,
    ) {
        if self.scoring_enabled() || self.strategic {
            self.evaluation = self.evaluation(selected, root, q, cfg, route);
        }
        if self.training.is_some() {
            let first = &selected.turns[0];
            // Same projected board and actual clock as the scored root edge.
            let opening = route
                .turns
                .first()
                .is_some_and(|t| t == first || self.on_book_move(first));
            self.features = root
                .draw(q, first.hold)
                .and_then(|draw| root.resolve(draw, first.landing.clone(), cfg))
                .map(|(after, _)| {
                    let step = self.step(root, &after, first, q, opening);
                    self.policy.scoring.features(&step)
                });
        }
    }
    // Include all viable first inputs, even those pruned before layer one.
    pub fn training_roots(&mut self, children: &[Child<'_>]) {
        if self.policy.training_trace {
            let mut roots = aotaka_engine::training::Roots::default();
            for node in children {
                let t = node.first();
                roots.insert(
                    crate::record::command(t.hold, &t.landing.path),
                    0,
                    None,
                    node.gain,
                );
            }
            self.training = Some(roots);
        }
    }
    pub fn record(&mut self, children: &[Child<'_>], root: &Position, q: &[Piece]) {
        // Compare the plan with uninterrupted clears actually retained at
        // a completed depth. Do not add the incoming combo to either count.
        if let Some(first) = children.first()
            && children.iter().any(|n| {
                n.turns.last.landing.lock.lines > 0
                    && n.turns.prefix.iter().all(|t| t.landing.lock.lines > 0)
            })
        {
            self.available = first.turns.prefix.len() as u32 + 1;
        }
        if let Some(roots) = &mut self.training {
            roots.layer(children.iter().map(|n| {
                let t = n.first();
                (
                    crate::record::command(t.hold, &t.landing.path),
                    (n.score, n.gain),
                )
            }));
        }
        self.record_visits(children, root, q);
        self.retained = children.iter().fold(0, |n, c| n | c.evidence)
    }
}

fn safety(root: &Position, n: &Node) -> (u64, u64) {
    let risk = |board: &crate::Board, pending: u64| {
        let center = board.0[3..=6]
            .iter()
            .map(|c| 64 - c.leading_zeros())
            .max()
            .unwrap();
        (u64::from(center) + pending).saturating_sub(13)
    };
    let first = &n.turns[0];
    let unseen = root.duel.pending()[0].saturating_sub(first.outcome.cancelled);
    let immediate = risk(&first.landing.after.board, unseen);
    (immediate, risk(&n.pos.field.board, n.pos.duel.pending()[0]))
}

impl Decision {
    pub(super) fn choose(
        &mut self,
        root: &Position,
        beam: &[Node],
        cfg: Search,
        proposal: Option<&str>,
    ) -> usize {
        let leader = self.before_arbitration(root, beam, cfg);
        let winner = proposal
            .and_then(|proposal| self.explore(root, beam, cfg, leader, proposal))
            .unwrap_or(leader);
        self.arbitrate(root, beam, cfg, winner)
    }

    // Do not displace an explicit tactical or response selector. Only a
    // complete beam line with the exact Hold and timed input may be promoted.
    fn explore(
        &mut self,
        root: &Position,
        beam: &[Node],
        cfg: Search,
        leader: usize,
        proposal: &str,
    ) -> Option<usize> {
        let c = self.control.as_mut()?;
        if self.fallback
            || cfg.expired()
            || c.reason != "ordinary"
            || leader != 0
            || self.reply_frames.is_some()
            || matches!(
                self.mode,
                Selection::Shelter
                    | Selection::Swift
                    | Selection::Dig
                    | Selection::Release
                    | Selection::Bank
            )
        {
            return None;
        }
        let index = beam.iter().position(|n| {
            let first = &n.turns[0];
            crate::record::matches_command(proposal, first.hold, &first.landing.path)
        })?;
        let n = &beam[index];
        let base = &beam[leader];
        let limit = safety(root, base);
        let risk = safety(root, n);
        let solved = c.solver.first().is_some_and(|h| matches(h, &n.turns[0]));
        if index == leader
            || risk.0 > limit.0
            || risk.1 > limit.1
            || n.evidence & base.evidence != base.evidence
            || (c.solver_selected && !solved)
            || n.turns[0].outcome.cancelled < base.turns[0].outcome.cancelled
            || cfg.expired()
        {
            return None;
        }
        c.reason = "exploration";
        c.selected = n.evidence;
        c.solver_selected = solved;
        self.select_line(n, [0; 3]);
        Some(index)
    }

    pub(crate) fn set_exploration(&mut self, mut report: Value) {
        if let Some(c) = self.control.as_mut() {
            report["applied"] = json!(c.reason == "exploration");
            c.exploration = Some(report);
        }
    }

    fn before_arbitration(&mut self, root: &Position, beam: &[Node], cfg: Search) -> usize {
        let leader = self.rank(root, beam, cfg);
        let Some(c) = self.control.as_mut() else {
            return leader;
        };
        c.ordinary = self.selected;
        c.selected = beam[leader].evidence;
        c.solver_selected = c
            .solver
            .first()
            .is_some_and(|h| matches(h, &beam[leader].turns[0]));
        c.reason = "ordinary";
        if cfg.expired() {
            c.reason = "deadline";
            return leader;
        }
        let force = c.mask(Mode::Force);
        let prefer = c.mask(Mode::Prefer);
        let limit = safety(root, &beam[leader]);
        let pressure = |n: &Node| {
            if let (Some(enemy), Some(at)) = (self.opponent, self.reply_frames)
                && (c.unconditional_response || crate::attack::charge(root.b2b()) > 0)
            {
                super::decision::scenarios(root, &n.turns, enemy, at)
            } else {
                [0; 3]
            }
        };
        let value = |n: &Node, p: [i64; 3]| {
            n.score
                + ((p.iter().sum::<i64>() + 3 * p.into_iter().min().unwrap()) / 6).clamp(-500, 250)
        };
        let ordinary = value(&beam[leader], self.alternatives[self.selected].pressure);
        let mut best = None;
        for (i, n) in beam.iter().enumerate() {
            if n.evidence == 0 {
                continue;
            }
            let (first, last) = safety(root, n);
            if first > limit.0 || last > limit.1 {
                c.rejected_unsafe |= n.evidence;
                continue;
            }
            c.compared |= n.evidence;
            let mandatory = n.evidence & force != 0;
            if !mandatory && n.evidence & prefer == 0 {
                continue;
            }
            if cfg.expired() {
                c.reason = "deadline";
                return leader;
            }
            let p = pressure(n);
            let merit = value(n, p);
            if !mandatory && merit != ordinary {
                continue;
            }
            let key = (mandatory, merit, i == leader);
            if best.is_none_or(|(old, _, _)| key > old) {
                best = Some((key, i, p));
            }
        }
        if cfg.expired() {
            c.reason = "deadline";
            return leader;
        }
        let Some(((mandatory, _, _), i, p)) = best else {
            if force != 0 {
                c.reason = "no_safe_forced_line"
            }
            return leader;
        };
        let n = &beam[i];
        c.selected = n.evidence;
        c.solver_selected = c.solver.first().is_some_and(|h| matches(h, &n.turns[0]));
        c.reason = if mandatory { "force" } else { "prefer_tie" };
        self.select_line(n, p);
        i
    }

    fn select_line(&mut self, n: &Node, p: [i64; 3]) {
        let candidate = super::Alternative {
            first: n.turns[0].clone(),
            score: n.score,
            gain: n.gain,
            pressure: p,
        };
        if let Some(j) = self.alternatives.iter().position(|a| {
            a.first == candidate.first
                && a.score == candidate.score
                && a.gain == candidate.gain
                && a.pressure == candidate.pressure
        }) {
            self.selected = j;
        } else {
            self.selected = self.alternatives.len();
            self.alternatives.push(candidate);
        }
    }

    pub(crate) fn pc_tail(&self) -> Option<aotaka_engine::strategy::Carry> {
        let c = self.control.as_ref()?;
        if self.fallback || !c.solver_selected || self.input.is_none() {
            return None;
        }
        c.pc_tail.clone()
    }

    pub(crate) fn evaluation_report(&self) -> Option<&Value> {
        self.control.as_ref()?.evaluation.as_ref()
    }

    pub(crate) fn training_report(&self, exhausted: bool) -> Option<Value> {
        if self.fallback {
            return None;
        }
        let c = self.control.as_ref()?;
        let roots = c.training.as_ref()?;
        let input = self.input.as_ref()?;
        let best = self.alternatives.get(self.selected)?;
        roots.report(
            &crate::record::command(input.hold, &input.path),
            (best.score, best.gain),
            c.features.clone()?,
            self.depth,
            exhausted || self.expired,
        )
    }

    pub(crate) fn policy_report(&self) -> Value {
        let Some(c) = &self.control else {
            return Value::Null;
        };
        let plan = (!c.proof.is_empty()).then(|| {
            let source = if c.selected & bit(Tactic::Opening) != 0 {
                "book"
            } else if c.selected & bit(Tactic::Pc) != 0 {
                "pc"
            } else {
                "ordinary"
            };
            let steps = c.proof.iter().map(crate::record::plan_step).collect();
            aotaka_engine::debug::plan(source, steps, c.available)
        });
        let mut report = json!({
            "eligible":c.tactics,
            "pc_phase":c.pc_phase,
            "opening_proposal":c.family,
            "opening":c.family.filter(|_| c.selected & bit(Tactic::Opening) != 0),
            "pc_hint":c.solver.first().map(|hint|json!({"source":hint.source,"locks":hint.locks,
                "reachable":c.solver_matched>0,"matched":c.solver_matched,"selected":c.solver_selected})),
            "selection":format!("{:?}",self.mode),
            "meter_known":c.policy.binding().meter,
            "enemy_known":c.visible_enemy.is_some(),
            "proposed":labels(c.proposed),
            "retained":labels(c.retained),
            "compared":labels(c.compared),
            "rejected_unsafe":labels(c.rejected_unsafe),
            "line":c.proof.iter().map(|t| (t.hold,&t.landing.path)).collect::<Vec<_>>(),
            "plan":plan,
            "selected":labels(c.selected),
            "ordinary":c.ordinary,
            "force_unavailable":Tactic::ALL.into_iter().find(|&t| c.policy.tactics.get(t)==Mode::Force && !c.tactics.get(t).enabled()).map(Tactic::as_str),
            "reason":c.reason,
        });
        if c.policy.strategy.pc_chain {
            report["pc_reset"] = json!(c.reset);
            if let Some(mut plan) = c.four {
                plan.selected =
                    !self.fallback && c.proof.first().is_some_and(|t| matches(&plan.first, t));
                report["four_line"] = json!(plan);
            }
            report["pc_parallel"] = json!(c.pc_parallel);
            if c.policy.strategy.pc_overlap {
                report["pc_overlap"] = json!(c.pc_overlap);
            }
        }
        if c.policy.strategy.campaign.enabled {
            report["campaign"] = c.campaign.report(self.fallback);
        }
        if let Some(exploration) = &c.exploration {
            report["exploration"] = exploration.clone();
        }
        report
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::configured;
    use Piece::*;
    use aotaka_engine::policy::{Rules, Visibility};

    #[test]
    fn real_hold_options_and_projected_packets_drive_edge_adjustments() {
        let mut root = Position::default();
        root.field.board.0[..9].fill(15);
        root.field.board.0[0] |= 1 << 11;
        root.duel.players[0].queue.push_back(crate::Packet {
            frame: 0,
            index: 0,
            lines: 1,
        });
        let cfg = Search::default();
        let mut p = configured::defaults("immediate", Rules::TetrioS2).unwrap();
        p.scoring.tetris_wait = -7;
        p.scoring.jeopardy = -10;
        p.scoring.rush_sent = 20;
        p.scoring.counter_cancel = 12;
        let mut enemy = Opponent::default();
        enemy.board.0[4] = 1 << 14;
        let hidden = Control::new(&root, &p, cfg, Selection::Base, None);
        let c = Control::new(&root, &p, cfg, Selection::Base, Some(enemy));
        let q = [O, I, J, Z, T, L];
        let mut seen = [false; 3];
        root.successors(&q, cfg, |after, t| {
            let d = c.adjust(&root, &after, &t, &q, false);
            let frames = (t.frame - root.frame) as i32;
            let danger = (aotaka_engine::features::peak(&after.field.board) - 10).max(0);
            assert_eq!(d.jeopardy, -frames * danger);
            if t.landing.lock.lines == 4 {
                assert!(t.hold);
                assert_eq!(d.tetris_wait, 0);
                assert_eq!(d.counter_cancel, 12);
                let sent = t.outcome.sent.iter().sum::<u64>() as i32;
                assert!(sent > 0);
                assert_eq!(d.rush_sent, 15 * sent);
                assert_eq!(hidden.adjust(&root, &after, &t, &q, false).rush_sent, 0);
                seen[0] = true;
            } else if t.hold {
                assert_eq!(d.tetris_wait, -14);
                seen[1] = true;
            } else {
                assert_eq!(d.tetris_wait, -7);
                assert_eq!(c.adjust(&root, &after, &t, &q, true).tetris_wait, 0);
                assert_eq!(c.adjust(&root, &after, &t, &q[..1], false).tetris_wait, 0);
                let mut occupied = root.clone();
                occupied.hold = Some(J);
                assert_eq!(c.adjust(&occupied, &after, &t, &q, false).tetris_wait, 0);
                seen[2] = true;
            }
        });
        assert_eq!(seen, [true; 3]);
    }

    #[test]
    fn forced_evidence_keeps_the_last_seat_ahead_of_automatic_pc_hints() {
        let root = Position::default();
        let cfg = Search::default();
        let mut children = vec![];
        root.successors(&[I, T, O, J, L, Z], cfg, |pos, t| {
            if children.len() < 3 {
                children.push(Child {
                    pos,
                    track: None,
                    cursor: t.consumed,
                    basis: Default::default(),
                    gain: 0,
                    score: 0,
                    on_route: false,
                    evidence: 0,
                    turns: super::super::Extension {
                        prefix: &[],
                        last: Box::new(t),
                    },
                });
            }
        });
        let mut p = configured::defaults("native", Rules::TetrioS2).unwrap();
        p.offline = true;
        p.tactics.dig = Mode::Force;
        let mut c = Control::new(&root, &p, cfg, Selection::Base, None);
        let t = children[1].first();
        let mut cells = t.landing.cells;
        cells.sort_unstable();
        c.solver = vec![
            Hint {
                source: "pcf",
                piece: t.piece,
                hold: t.hold,
                cells,
                locks: 2,
                pc: true,
            };
            2
        ];
        let first = children[0].first().clone();
        children[2].evidence = bit(Tactic::Dig);
        assert_eq!(c.protect(&mut children, 2, 1), 2);
        assert_eq!(c.solver_matched, 1);
        assert_eq!(children[0].first(), &first);
        assert_eq!(children[1].evidence, bit(Tactic::Dig));
        children.swap(1, 2);
        assert_eq!(c.protect(&mut children, 2, 2), 2);
        assert_eq!(children[1].evidence, bit(Tactic::Dig));
    }

    #[test]
    fn only_inherited_timing_presets_require_charge() {
        for (base, unconditional) in [
            ("native", true),
            ("tactical", true),
            ("tactical:cadence", false),
        ] {
            let mut p = configured::defaults(base, Rules::TetrioS2).unwrap();
            p.opponent.enabled = true;
            p.opponent.response = aotaka_engine::policy::Response::Cadence;
            p.visibility = Visibility::Both;
            configured::validate(&p).unwrap();
            let c = Control::new(
                &Position::default(),
                &p,
                Search::default(),
                Selection::Cadence,
                None,
            );
            assert_eq!(c.unconditional_response, unconditional);
        }
    }

    #[test]
    fn preference_is_a_tie_break_and_force_cannot_raise_exposure() {
        let root = Position::default();
        let cfg = Search::default();
        let mut beam = vec![];
        root.successors(&[I, T, O, J, L, Z], cfg, |pos, t| {
            if beam.len() < 2 {
                beam.push(Node {
                    pos,
                    track: None,
                    cursor: t.consumed,
                    basis: Default::default(),
                    gain: 0,
                    on_route: false,
                    score: 20,
                    turns: vec![t],
                    evidence: 0,
                });
            }
        });
        assert_eq!(beam.len(), 2);
        // Isolate final arbitration using two real, timed paths. Generator
        // evidence is exercised independently by the configured game tests.
        beam[1].evidence = bit(Tactic::Dig);
        let pick = |mode, beam: &[Node], proposal: Option<&str>| {
            let mut p = configured::defaults("native", Rules::TetrioS2).unwrap();
            p.offline = true;
            p.tactics.dig = mode;
            let control = Control::new(&root, &p, cfg, Selection::Base, None);
            let mut d = Decision {
                control: Some(control),
                ..Default::default()
            };
            d.choose(&root, beam, cfg, proposal)
        };
        let command = |t: &Turn| crate::record::command(t.hold, &t.landing.path);
        let lead = command(&beam[0].turns[0]);
        let next = command(&beam[1].turns[0]);
        assert_eq!(pick(Mode::Auto, &beam, None), 0);
        assert_eq!(pick(Mode::Auto, &beam, Some(&next)), 1);
        assert_eq!(pick(Mode::Auto, &beam, Some(&format!("{next}."))), 0);
        assert_eq!(pick(Mode::Prefer, &beam, Some(&lead)), 1);
        assert_eq!(pick(Mode::Prefer, &beam, None), 1);
        beam[1].score -= 1;
        assert_eq!(pick(Mode::Prefer, &beam, None), 0);
        assert_eq!(pick(Mode::Force, &beam, None), 1);
        assert_eq!(pick(Mode::Force, &beam, Some(&lead)), 1);
        beam[1].pos.field.board.0[4] |= 1 << 18;
        assert_eq!(pick(Mode::Force, &beam, None), 0);
        assert_eq!(pick(Mode::Auto, &beam, Some(&next)), 0);
        // Two different continuations may start with exactly the same move.
        // Selecting the second must not overwrite the ordinary score.
        beam[1].pos = beam[0].pos.clone();
        beam[1].turns[0] = beam[0].turns[0].clone();
        let mut p = configured::defaults("native", Rules::TetrioS2).unwrap();
        p.offline = true;
        p.tactics.dig = Mode::Force;
        let mut d = Decision {
            control: Some(Control::new(&root, &p, cfg, Selection::Base, None)),
            ..Default::default()
        };
        assert_eq!(d.choose(&root, &beam, cfg, None), 1);
        let ordinary = d.policy_report()["ordinary"].as_u64().unwrap() as usize;
        assert_ne!(ordinary, d.selected);
        assert_eq!(d.alternatives[ordinary].score, 20);
        assert_eq!(d.alternatives[d.selected].score, 19);
    }
}
