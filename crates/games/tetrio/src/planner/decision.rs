//! Experimental first-move comparisons. Search sees only the player's
//! observation. Opponent reactions are hypotheses, never queued live attacks.
use super::{Child, Node, Piece, Position, Search, SearchObserver, Turn};
use crate::{
    Board, Lock, Packet, Rotation, Spin,
    battle::{Input, Opponent},
    movement::physics::{Flight, Tick},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Selection {
    #[default]
    Base,
    /// Same protected branches, no reranking.
    Lanes,
    Bank,
    Release,
    Dig,
    Timing,
    /// Same response scenarios as Timing, with public cadence estimates.
    Cadence,
    /// Prefer a clearing move that frees the spawn columns at a high stack.
    Shelter,
    /// Reallocate existing search width to a longer survival horizon.
    Horizon,
    /// Horizon plus an extra T-slot estimate at low pressure (I31 comparator).
    Roof,
    /// Roof plus a protected, playable non-T spin setup before pruning.
    AllSpin,
    /// Same tradeoff, starting two rows earlier.
    EarlyHorizon,
    /// Trade a small score difference for fewer frames past the target.
    Swift,
    /// Use reversible inputs if a forced lock would precede the target.
    Steady,
}

#[derive(Debug)]
pub struct Alternative {
    pub first: Turn,
    /// Beam score before the optional pressure adjustment.
    pub score: i64,
    pub gain: i64,
    pub pressure: [i64; 3],
}

#[derive(Default, Debug)]
pub struct Decision {
    pub input: Option<Input>,
    pub alternatives: Vec<Alternative>,
    pub selected: usize,
    pub depth: usize,
    pub planned_depth: usize,
    pub planned_width: usize,
    pub expanded: usize,
    /// Number of viable nodes matching each first-move class before and
    /// after pruning. A garbage quad can both extend B2B and dig.
    pub generated: [usize; 4],
    pub kept: Vec<[usize; 4]>,
    /// Ordinary singles, doubles and triples releasing Surge at the root
    /// and in the last completed layer. A route can have many descendants.
    pub release_by_lines: [usize; 3],
    pub retained_release_by_lines: [usize; 3],
    /// Forecast available at decision time. Used for ranking only when charged.
    pub reply_frames: Option<[u32; 2]>,
    pub cadence_fitted: bool,
    pub expired: bool,
    pub fallback: bool,
    pub(super) mode: Selection,
    pub(super) control: Option<super::control::Control>,
    pub(super) opponent: Option<Opponent>,
}

impl Position {
    /// Fall back to the last completely searched layer on timeout. If even
    /// layer one missed the deadline, use a physically paced straight drop.
    pub fn decide(
        &self,
        q: &[Piece],
        cfg: Search,
        mode: Selection,
        opponent: Option<Opponent>,
    ) -> Decision {
        self.decide_observed(q, cfg, mode, opponent, None)
    }

    /// Inspection is intended for fixed-work reanalysis. The observer runs
    /// synchronously, so its cost would count against a wall-clock deadline.
    pub fn decide_observed(
        &self,
        q: &[Piece],
        cfg: Search,
        mode: Selection,
        opponent: Option<Opponent>,
        observer: Option<&mut dyn SearchObserver>,
    ) -> Decision {
        self.decide_bound(q, cfg, mode, opponent, observer, None)
    }

    pub(crate) fn decide_bound(
        &self,
        q: &[Piece],
        cfg: Search,
        mode: Selection,
        opponent: Option<Opponent>,
        mut observer: Option<&mut dyn SearchObserver>,
        configured: Option<(&aotaka_engine::policy::Policy, &mut super::MainWork)>,
    ) -> Decision {
        use aotaka_engine::policy::Response;
        let (policy, mut work) = configured.unzip();
        let response = policy.map_or(mode, |p| match p.opponent.response {
            Response::Timing => Selection::Timing,
            Response::Cadence => Selection::Cadence,
            Response::Off => Selection::Base,
        });
        let predicts = matches!(response, Selection::Timing | Selection::Cadence);
        let mode = if predicts && opponent.is_some() && mode == Selection::Base {
            response
        } else if predicts && opponent.is_none() {
            Selection::Base
        } else {
            mode
        };
        let cfg = match mode {
            Selection::Horizon | Selection::Roof | Selection::AllSpin => {
                self.pressure_horizon(cfg, q.len().min(6), 18)
            }
            Selection::EarlyHorizon => self.pressure_horizon(cfg, q.len().min(6), 16),
            Selection::Steady => Search {
                reset_wait: true,
                ..cfg
            },
            _ => cfg,
        };
        let mut d = Decision {
            mode,
            control: policy.map(|p| super::control::Control::new(self, p, cfg, mode, opponent)),
            opponent,
            planned_depth: cfg.depth,
            planned_width: cfg.width,
            ..Decision::default()
        };
        if predicts && let Some(enemy) = opponent {
            let fitted = enemy
                .estimated_locks
                .filter(|&[a, b]| response == Selection::Cadence && self.frame < a && a < b);
            d.cadence_fitted = fitted.is_some();
            d.reply_frames = Some(fitted.unwrap_or_else(|| enemy.recent_locks(self.frame)));
        }
        for (visible, depth) in [(q, cfg.depth), (q, 1), (&q[..q.len().min(1)], 1)] {
            if cfg.expired() || work.as_ref().is_some_and(|w| w.budget.exhausted()) {
                break;
            }
            if let Some(trace) = observer.as_deref_mut() {
                trace.begin();
            }
            if let Some(plan) = self.search(
                visible,
                Search { depth, ..cfg },
                Some(&mut d),
                &mut observer,
                work.as_deref_mut(),
            ) {
                if let Some(trace) = observer.as_deref_mut() {
                    trace.chosen(&plan.turns);
                }
                d.input = Some(Input::from(&plan.turns[0]));
                d.depth = plan.turns.len();
                if let Some(c) = &mut d.control {
                    c.proof = plan.turns;
                }
                break;
            }
            d.kept.clear();
            d.retained_release_by_lines = [0; 3];
            d.fallback = true;
        }
        if d.input.is_none()
            && let Some(&piece) = q.first()
        {
            d.fallback = true;
            d.input = self.straight_drop(piece, cfg);
        }
        d.expired = cfg.expired();
        d
    }

    // Forecast only existing packets that could mature by two target locks.
    // With raw inputs no next lock time is known; count only active garbage.
    // Leave one visible piece to check the next spawn on all hold branches.
    fn pressure_horizon(&self, cfg: Search, visible: usize, threshold: u64) -> Search {
        let depth = visible.saturating_sub(1 + usize::from(self.hold.is_none()));
        if cfg.depth < 2 || depth <= cfg.depth {
            return cfg;
        }
        let width = cfg.width.saturating_mul(cfg.depth - 1) / (depth - 1);
        if width == 0 {
            return cfg;
        }
        let first = self
            .frame
            .saturating_add(cfg.pace.interval_at(self.locks(), self.frame));
        let by = first.saturating_add(cfg.pace.interval_at(self.locks() + 1, first));
        let delay = self.duel.assumptions.garbage_delay(self.duel.season());
        let due: u64 = self
            .incoming()
            .take_while(|p| p.frame.saturating_add(delay) <= by)
            .map(|p| p.lines)
            .sum();
        let due = self
            .duel
            .season()
            .rise_cap()
            .map_or(due, |cap| due.min(cap));
        if u64::from(center(self.field.board)) + due < threshold {
            return cfg;
        }
        Search {
            width,
            depth,
            ..cfg
        }
    }

    fn straight_drop(&self, piece: Piece, cfg: Search) -> Option<Input> {
        let mut flight = Flight::new(self.field, piece, cfg.handling, self.frame, self.last_clear)?;
        let end = cfg.pace.interval_at(self.locks(), self.frame).max(1);
        for frame in 1..=end {
            let key = if frame == end { b'H' } else { b'.' };
            if let Tick::Locked(m) = flight.tick(key)? {
                return Some(Input {
                    hold: false,
                    path: m.path,
                });
            }
        }
        None
    }
}

fn classes(t: &Turn) -> [bool; 4] {
    let lock = t.landing.lock;
    [
        t.outcome.charge() > 0 && lock.lines > 0,
        t.outcome.charge() > 0 && lock.lines == 0,
        t.outcome.released > 0,
        lock.garbage_lines > 0,
    ]
}
fn counts(nodes: &[Child<'_>]) -> ([usize; 4], [usize; 3]) {
    let mut counts = [0; 4];
    let mut release = [0; 3];
    for node in nodes {
        let first = node.first();
        let kinds = classes(first);
        if kinds[2] {
            let lines = usize::from(first.landing.lock.lines);
            debug_assert!((1..=3).contains(&lines));
            release[lines - 1] += 1;
        }
        for (n, present) in counts.iter_mut().zip(kinds) {
            *n += usize::from(present);
        }
    }
    (counts, release)
}

impl Decision {
    /// Frontier-only score. Never add a possible slot to accumulated damage.
    pub(super) fn terrain(&self, root: &Position, q: &[Piece], children: &mut [Child<'_>]) {
        if self
            .control
            .as_ref()
            .is_some_and(|c| !c.tactics.tspin.enabled())
            || !matches!(self.mode, Selection::Roof | Selection::AllSpin)
            || root.incoming().next().is_some()
            || root.field.board.0.iter().any(|&c| c >= 1 << 12)
        {
            return;
        }
        for n in children {
            if n.pos.hold == Some(Piece::T) || q[n.cursor..].contains(&Piece::T) {
                n.score += super::tactics::potential(
                    n.pos.field.board,
                    Some(Piece::T),
                    &[],
                    0,
                    false,
                    true,
                    self.control.as_ref().map_or(15, |c| c.danger()),
                ) / 2;
            }
        }
    }

    pub(super) fn protect(
        &mut self,
        p: &Position,
        nodes: &mut [Child<'_>],
        ply: usize,
        width: usize,
    ) -> usize {
        self.expanded += nodes.len();
        if ply == 0 {
            (self.generated, self.release_by_lines) = counts(nodes);
        }
        let mut fixed = 1;
        if matches!(
            self.mode,
            Selection::Base
                | Selection::Shelter
                | Selection::Horizon
                | Selection::Roof
                | Selection::AllSpin
                | Selection::EarlyHorizon
                | Selection::Swift
                | Selection::Steady
        ) || p.duel.season == crate::Season::S1
            || crate::attack::charge(p.b2b()) == 0
        {
            return fixed;
        }
        // Preserve the original leader, then the best distinct representative
        // of each action within the same width. Prioritize actual clears.
        for class in [0, 2, 3, 1] {
            if fixed >= width || fixed >= nodes.len() {
                break;
            }
            if class == 3
                && self
                    .control
                    .as_ref()
                    .is_some_and(|c| !c.tactics.dig.enabled())
            {
                continue;
            }
            if let Some(i) = nodes.iter().position(|n| classes(n.first())[class])
                && i >= fixed
            {
                nodes[fixed..=i].rotate_right(1);
                fixed += 1;
            }
        }
        fixed
    }
    pub(super) fn record(&mut self, beam: &[Child<'_>]) {
        let (kept, release) = counts(beam);
        self.kept.push(kept);
        self.retained_release_by_lines = release;
    }

    pub(super) fn rank(&mut self, pos: &Position, beam: &[Node], cfg: Search) -> usize {
        let charged = pos.duel.season == crate::Season::S2 && crate::attack::charge(pos.b2b()) > 0;
        let mut indices = Vec::new();
        for (i, n) in beam.iter().enumerate() {
            if indices
                .iter()
                .any(|&j: &usize| beam[j].turns[0] == n.turns[0])
            {
                continue;
            }
            let pressure = if let (Some(enemy), Some(at)) = (self.opponent, self.reply_frames)
                && (charged
                    || self
                        .control
                        .as_ref()
                        .is_some_and(|c| c.unconditional_response))
                && !cfg.expired()
            {
                scenarios(pos, &n.turns, enemy, at)
            } else {
                [0; 3]
            };
            self.alternatives.push(Alternative {
                first: n.turns[0].clone(),
                score: n.score,
                gain: n.gain,
                pressure,
            });
            indices.push(i);
            if indices.len() >= 6 {
                break;
            }
        }
        if cfg.expired() {
            return 0;
        }
        // Apply the explicit response when an independent safety or speed
        // selector has not already found a necessary replacement.
        let preferred = match self.mode {
            Selection::Shelter => Some(shelter(pos, &self.alternatives)),
            Selection::Swift => Some(swift(pos, cfg, &self.alternatives)),
            _ => None,
        };
        if let Some(index) = preferred
            && (index != 0 || self.reply_frames.is_none())
        {
            self.selected = index;
            return indices[index];
        }
        let predictive = self.reply_frames.is_some()
            && self
                .control
                .as_ref()
                .is_some_and(|c| c.unconditional_response);
        let s1_dig = self.mode == Selection::Dig && pos.duel.season == crate::Season::S1;
        if !(charged || predictive || s1_dig) {
            return 0;
        }
        let by_class = |class: usize| {
            self.alternatives
                .iter()
                .position(|a| classes(&a.first)[class])
        };
        let by_mode = match self.mode {
            Selection::Bank => by_class(0).or_else(|| by_class(1)),
            Selection::Release => by_class(2),
            Selection::Dig => by_class(3),
            _ => None,
        };
        self.selected = match by_mode {
            None if self.reply_frames.is_some() => {
                // Break ties in favour of the original best. Bound how far
                // the uncertain response model can move a close decision.
                let score = |a: &Alternative| {
                    let worst = *a.pressure.iter().min().unwrap();
                    a.score + ((a.pressure.iter().sum::<i64>() + 3 * worst) / 6).clamp(-500, 250)
                };
                let mut best = 0;
                for (i, a) in self.alternatives.iter().enumerate().skip(1) {
                    if score(a) > score(&self.alternatives[best]) {
                        best = i;
                    }
                }
                best
            }
            index => index.unwrap_or(0),
        };
        indices[self.selected]
    }
}

fn center(board: Board) -> u32 {
    64 - board.0[3..=6].iter().fold(0, |a, &b| a | b).leading_zeros()
}

/// Compare only the existing shortlist. When garbage is pending the choice
/// between delaying a rise and taking it on purpose needs a different test.
fn shelter(pos: &Position, options: &[Alternative]) -> usize {
    let best = &options[0].first.landing;
    if best.lock.lines > 0 || pos.incoming().next().is_some() || center(pos.field.board) < 19 {
        return 0;
    }
    let height = center(best.after.board);
    options
        .iter()
        .position(|a| {
            let l = &a.first.landing;
            l.lock.lines > 0 && center(l.after.board) < height
        })
        .unwrap_or(0)
}

/// Compare real lock frames, including Hold. Only the part of the delay
/// beyond the clock's target earns credit. Keep the leader on a tie and
/// never trade a known cancellation, send, or charged reserve for speed.
fn swift(pos: &Position, cfg: Search, options: &[Alternative]) -> usize {
    let Some(due) = cfg.pace.target(pos.locks(), pos.frame) else {
        return 0;
    };
    let lead = &options[0].first;
    if lead.frame <= due || u64::from(center(pos.field.board)) + pos.duel.pending()[0].min(8) >= 16
    {
        return 0;
    }
    let base = &lead.outcome;
    let mut best = 0;
    let mut score = options[0].score;
    for (i, a) in options.iter().enumerate().skip(1) {
        let saved = lead.frame.saturating_sub(a.first.frame.max(due));
        let adjusted = a.score + 4 * i64::from(saved.min(6));
        let out = &a.first.outcome;
        if saved > 0
            && adjusted > score
            && out.sent.iter().sum::<u64>() >= base.sent.iter().sum::<u64>()
            && out.cancelled >= base.cancelled
            && out.charge() >= base.charge()
            && out.risen.iter().map(|p| p.lines).sum::<u64>()
                <= base.risen.iter().map(|p| p.lines).sum::<u64>()
        {
            best = i;
            score = adjusted;
        }
    }
    best
}

fn top(board: Board) -> i64 {
    i64::from(aotaka_engine::features::peak(&board))
}

/// Opponent releases on a single, extends by a mini then releases, or
/// spends the next placement without clearing. Replay up to two *visible*
/// planned locks, stopping as soon as a changed rise invalidates the path.
pub(super) fn scenarios(pos: &Position, turns: &[Turn], enemy: Opponent, at: [u32; 2]) -> [i64; 3] {
    let single = Lock {
        lines: 1,
        ..Lock::default()
    };
    let mini = Lock {
        rotation: Some(Rotation {
            piece: Piece::J,
            immobile: true,
            t_spin: Spin::None,
        }),
        ..single
    };
    let ours = &turns[..turns.len().min(2)];
    [
        [single, Lock::default()],
        [mini, single],
        [Lock::default(), single],
    ]
    .map(|replies| {
        let mut duel = pos.duel.clone();
        let other = &mut duel.players[1];
        *other = Default::default();
        other.b2b = enemy.b2b;
        other.combo = enemy.combo;
        other.locks = enemy.locks;
        // Only the meter total is observable. Conservatively assume it is
        // due. No actual opponent queue or hole data enters this simulation.
        if enemy.pending > 0 {
            other.queue.push_back(Packet {
                frame: pos.frame.saturating_sub(20),
                index: 0,
                lines: enemy.pending,
            });
        }
        let mut i = 0;
        let mut j = 0;
        let mut heights = [top(pos.field.board), top(enemy.board)];
        while i < ours.len() {
            let theirs = at.get(j).copied().unwrap_or(u32::MAX);
            let at = ours[i].frame.min(theirs);
            let mut locks = [None; 2];
            if at == ours[i].frame {
                locks[0] = Some(ours[i].landing.lock);
                heights[0] = top(ours[i].landing.after.board);
            }
            if at == theirs {
                locks[1] = Some(replies[j]);
                heights[1] = (heights[1] - i64::from(replies[j].lines)).max(0);
                j += 1;
            }
            let Ok(outcomes) = duel.step(at, locks) else {
                return 0;
            };
            for (height, outcome) in heights.iter_mut().zip(&outcomes) {
                if let Some(o) = outcome {
                    *height += o.risen.iter().map(|p| p.lines as i64).sum::<i64>();
                }
            }
            if let Some(o) = &outcomes[0] {
                if o.risen != ours[i].outcome.risen {
                    break;
                }
                i += 1;
            }
        }
        let pending = duel.pending();
        let exposure = |i: usize| (heights[i] + pending[i].min(8) as i64 - 13).max(0).pow(2);
        9 * exposure(1) - 15 * exposure(0)
    })
}
