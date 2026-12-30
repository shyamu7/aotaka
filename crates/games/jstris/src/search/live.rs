//! Native experimental search. Only the arena supplies observations, never RNG state.
use super::graph::Graph;
use super::*;
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Style {
    Fixed,
    Adaptive,
    Pressure,
    Book,
    Neural,
    Full,
    Bag,
    Pc,
    Tempo,
    Tactics,
    App,
    Power,
    Chain,
    Spin,
    Spin180,
    Spin180Gate,
    Spin180Dig,
    Spin180Cover,
    Tdpc,
    PcWatch,
    PcScout,
    PcRush,
    PcGuard,
    PcForecast,
    SpinFifo,
    SpinClean,
    SpinRen,
    SpinFlow,
    SpinCheck,
    SpinTie,
    PcRisk,
    Coach,
    Rescue,
    Nnue,
    Tree,
    Nova,
}
impl Style {
    pub(crate) fn rotations(self) -> moves::Rotations {
        if matches!(
            self,
            Self::Spin180 | Self::Spin180Gate | Self::Spin180Dig | Self::Spin180Cover
        ) && !ATTACK
        {
            moves::Rotations::Jstris180
        } else {
            moves::Rotations::Quarter
        }
    }

    // Resolve the whole search once per real lock, including PC, setup
    // and later plies. Shorter paths alone must not change beam ties.
    fn for_turn(self, me: &View) -> Self {
        if self != Self::Spin180Gate {
            return self;
        }
        let current = me.queue[0];
        let swap = me.held.unwrap_or(me.queue[1]);
        if !ATTACK
            && (moves::half_adds_lock(&me.board, current)
                || (swap != current && moves::half_adds_lock(&me.board, swap)))
        {
            Self::Spin180
        } else {
            Self::Spin
        }
    }

    pub(crate) fn spin(self) -> bool {
        matches!(
            self,
            Self::Spin
                | Self::Spin180
                | Self::Spin180Gate
                | Self::Spin180Dig
                | Self::Tdpc
                | Self::SpinFifo
                | Self::SpinClean
                | Self::SpinRen
                | Self::SpinFlow
                | Self::SpinCheck
                | Self::SpinTie
                | Self::PcRisk
        ) || self.scouts()
    }
    // The native CLI rejects these in the attack build, while TBP can
    // explicitly signal that it used the Power fallback.
    pub(crate) fn spin_named(name: &str) -> Option<Self> {
        Some(match name {
            "spin" => Self::Spin,
            "spin-180" => Self::Spin180,
            "spin-180-gate" => Self::Spin180Gate,
            "spin-180-dig" => Self::Spin180Dig,
            "spin-180-cover" => Self::Spin180Cover,
            "tdpc" => Self::Tdpc,
            "pc-watch" => Self::PcWatch,
            "pc-scout" => Self::PcScout,
            "pc-rush" => Self::PcRush,
            "pc-guard" => Self::PcGuard,
            "pc-forecast" => Self::PcForecast,
            "spin-fifo" => Self::SpinFifo,
            "spin-clean" => Self::SpinClean,
            "spin-ren" => Self::SpinRen,
            "spin-flow" => Self::SpinFlow,
            "spin-check" => Self::SpinCheck,
            "spin-tie" => Self::SpinTie,
            "pc-risk" => Self::PcRisk,
            _ => return None,
        })
    }
    pub(crate) fn scouts(self) -> bool {
        matches!(
            self,
            Self::PcWatch
                | Self::PcScout
                | Self::PcRush
                | Self::PcGuard
                | Self::PcForecast
                | Self::Spin180Cover
        )
    }

    pub(crate) fn efficiency(self) -> bool {
        self.spin() || matches!(self, Self::App | Self::Power | Self::Chain)
    }

    pub(crate) fn dynamic(self) -> bool {
        self == Self::Tactics || self.efficiency()
    }
}
impl std::str::FromStr for Style {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
        if let Some(style) = Self::spin_named(s) {
            return if ATTACK {
                Err(format!("{s} 需要默认构建，进攻版未启用 T 槽搜索"))
            } else {
                Ok(style)
            };
        }
        match s {
            "fixed" => Ok(Self::Fixed),
            "adaptive" => Ok(Self::Adaptive),
            "pressure" => Ok(Self::Pressure),
            "book" => Ok(Self::Book),
            "neural" => Ok(Self::Neural),
            "full" => Ok(Self::Full),
            "bag" => Ok(Self::Bag),
            "pc" => Ok(Self::Pc),
            "tempo" => Ok(Self::Tempo),
            "coach" => Ok(Self::Coach),
            "chain" => Ok(Self::Chain),
            "power" => Ok(Self::Power),
            "app" => Ok(Self::App),
            "tactics" => Ok(Self::Tactics),
            "rescue" => Ok(Self::Rescue),
            "nnue" => Ok(Self::Nnue),
            "tree" => Ok(Self::Tree),
            "nova" => Ok(Self::Nova),
            _ => Err(format!("未知策略 {s}")),
        }
    }
}

#[derive(Clone, Eq, PartialEq)]
pub struct View {
    pub board: Board,
    // Public movement rules for a PC witness, independent of the observer's style.
    pub rotations: moves::Rotations,
    pub queue: [Piece; 6],
    pub held: Option<Piece>,
    pub chain: Chain,
    pub bag: crate::supply::Bag,
    // FIFO packet sizes only. Actual holes stay inside the arena.
    pub packets: Vec<u8>,
    pub cadence: crate::Cadence,
    pub delayed: Vec<(u8, u32)>,
}
impl View {
    // A public forecast lasts at most four enemy locks. Even after four
    // maximum attacks, this FIFO prefix still holds over 40 rows.
    pub(crate) const PUBLIC_PACKETS: usize = 128;
    pub(crate) fn public_opponent(mut self) -> Self {
        self.board.0 = self.board.0.map(|col| col & threat::VISIBLE);
        self.bag = Default::default();
        self.packets.truncate(Self::PUBLIC_PACKETS);
        self.delayed
            .truncate(Self::PUBLIC_PACKETS - self.packets.len());
        self
    }

    pub fn due(&self) -> u32 {
        self.packets.iter().copied().map(u32::from).sum()
    }
}

pub(crate) struct Planner {
    pub(super) graph: Graph,
    pub(super) deadline: Option<Instant>,
    configured: Style,
    pub(super) style: Style,
    // Number of queued lines still delayed at each future lock. FIFO means
    // cancellations always remove the front of the queue, never the tail.
    pub(super) deferred: [u32; 7],
    pub(super) schedule: threat::Schedule,
    pub(super) pc_limits: Option<pc::Limits>,
    pub(super) pc_selected: bool,
    pub(super) pc_witness: Vec<pc::Step>,
    pub(super) proposal: Vec<pc::Step>,
    pub(super) bank: bool,
    pub(super) packet: spin::Packet,
    pub(super) pressure: i32,
    weights: Weights,
    pub passes: usize,
    pub threads: usize,
    pub accepted_nodes: usize,
    pub width_sum: usize,
    pub turns: usize,
    pub overruns: usize,
    pub max_us: u128,
    pub book_hits: usize,
    pub setup: Option<&'static str>,
    pub info: (usize, usize),
    pub width_override: Option<usize>,
    // Browser workers partition only the first lock, then search freely.
    pub partition: Option<(usize, usize)>,
    pub comparison: Option<(i32, usize)>,
    pub(super) roots: Vec<(Node, String)>,
    pub trace: Option<Vec<serde_json::Value>>,
    // First-move restriction only for a diagnostic or a comparison pass.
    pub avoid_dry_root: bool,
    pub rescored: usize,
    pub switched: usize,
    pub iterations: usize,
    pub last_iterations: usize,
    pub predicted: usize,
    pub overrides: usize,
    forecast_log: Vec<(usize, [u8; 3])>,
    enemy_sends: Vec<u8>,
    pub route: tactics::Route,
    pub coach: tree::coach::Coach,
    pub last_threat: [u8; 3],
    pub alert: Option<threat::Alert>,
    pub(super) response: threat::Response,
}
impl Planner {
    pub(crate) fn restart(&mut self) {
        *self = Self::new(self.configured, self.weights);
    }

    pub fn new(style: Style, weights: Weights) -> Self {
        Self {
            configured: style,
            style,
            weights,
            graph: Graph::default(),
            pc_limits: None,
            pc_selected: false,
            pc_witness: vec![],
            proposal: vec![],
            bank: false,
            packet: spin::Packet::default(),
            pressure: 0,
            deferred: [0; 7],
            schedule: Default::default(),
            deadline: None,
            passes: 0,
            threads: thread_count(),
            accepted_nodes: 0,
            width_sum: 0,
            turns: 0,
            overruns: 0,
            max_us: 0,
            book_hits: 0,
            setup: None,
            info: (0, 0),
            width_override: None,
            partition: None,
            comparison: None,
            roots: vec![],
            trace: None,
            avoid_dry_root: false,
            rescored: 0,
            switched: 0,
            iterations: 0,
            last_iterations: 0,
            predicted: 0,
            overrides: 0,
            forecast_log: vec![],
            enemy_sends: vec![],
            route: Default::default(),
            coach: Default::default(),
            last_threat: [0; 3],
            alert: None,
            response: Default::default(),
        }
    }
    pub fn observe(&mut self, forecast: bool, sent: Option<u8>) {
        if self.style.dynamic() || matches!(self.style, Style::Coach | Style::Nova) {
            // Each forecast starts at the next opposing lock, including
            // a simultaneous lock. Neither side's waits count as locks.
            if forecast {
                self.forecast_log
                    .push((self.enemy_sends.len(), self.last_threat));
            }
            if let Some(n) = sent {
                self.enemy_sends.push(n);
            }
        }
    }

    pub fn alert_report(&self) -> serde_json::Value {
        let Some(a) = self.alert else {
            return serde_json::Value::Null;
        };
        let mut result = a.report();
        let eta = a
            .target
            .filter(|_| self.schedule.known)
            .map(|k| self.schedule.times[k - 1]);
        result["timing_known"] = serde_json::json!(self.schedule.known);
        result["eta_ms"] = serde_json::json!(eta);
        result["active"] = serde_json::json!(self.response != threat::Response::Normal);
        result
    }

    pub fn stats(&self) -> String {
        let mut error = 0;
        let mut zero = 0;
        let mut forecasts = 0;
        for &(i, prediction) in &self.forecast_log {
            let Some(window) = self.enemy_sends.get(i..i + 3) else {
                break;
            };
            let estimated = prediction.iter().map(|&n| i32::from(n)).sum::<i32>();
            let actual = window.iter().map(|&n| i32::from(n)).sum::<i32>();
            forecasts += 1;
            error += (estimated - actual).abs();
            zero += actual;
        }
        format!(
            "turns={} passes={} reused={} overruns={} max_us={} book_hits={} rescored={} switched={} threads={} batches={} accepted_nodes={} width_sum={} iterations={} predicted={} overrides={} forecasts={} abs_error={} zero_error={}",
            self.turns,
            self.passes,
            self.graph.reused,
            self.overruns,
            self.max_us,
            self.book_hits,
            self.rescored,
            self.switched,
            self.threads,
            self.graph.batches,
            self.accepted_nodes,
            self.width_sum,
            self.iterations,
            self.predicted,
            self.overrides,
            forecasts,
            error,
            zero
        )
    }
    pub(super) fn expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }
    pub(super) fn neural(&self) -> u8 {
        match self.style {
            s if s.spin() => 1,
            Style::Nnue | Style::Tree | Style::Nova => 2,
            Style::Neural
            | Style::Full
            | Style::Pc
            | Style::Tempo
            | Style::Tactics
            | Style::App
            | Style::Power
            | Style::Chain
            | Style::Coach
            | Style::Bag
            | Style::Rescue => 1,
            _ => 0,
        }
    }
    pub fn choose(
        &mut self,
        me: View,
        enemy: Option<View>,
        deadline: Option<Instant>,
    ) -> Result<String, String> {
        let offset = enemy
            .as_ref()
            .filter(|v| v.cadence == me.cadence)
            .map(|_| 0);
        self.choose_at(me, enemy, offset, deadline)
    }

    pub fn choose_at(
        &mut self,
        me: View,
        enemy: Option<View>,
        offset: Option<u32>,
        deadline: Option<Instant>,
    ) -> Result<String, String> {
        // The standalone wasm32 worker has no wall clock.
        let start = (!cfg!(target_arch = "wasm32")).then(Instant::now);
        self.style = self.configured.for_turn(&me);
        self.info = (0, 0);
        self.comparison = None;
        self.pc_selected = false;
        self.last_threat = [0; 3];
        self.setup = None;
        self.last_iterations = 0;
        self.turns += 1;
        self.deadline = deadline.map(|d| {
            // Leave time for the last branch, reduction and scheduling jitter.
            let reserve = (d.saturating_duration_since(start.unwrap_or(d)) / 12)
                .min(std::time::Duration::from_micros(700));
            d.checked_sub(reserve).unwrap_or(d)
        });
        let enemy = enemy.map(View::public_opponent);
        self.alert = enemy.as_ref().filter(|_| self.style.scouts()).map(|v| {
            threat::scan(
                v,
                offset.is_some() && self.style != Style::PcWatch,
                self.deadline,
            )
        });
        self.schedule = threat::Schedule::new(
            me.cadence,
            enemy.as_ref().map_or(me.cadence, |v| v.cadence),
            offset,
        );
        self.response = self.schedule.response(self.style, self.alert);
        let selective = matches!(self.style, Style::Tree | Style::Nova);
        let finish = self.deadline;
        if selective && let (Some(begin), Some(end)) = (start, finish) {
            self.deadline = Some(
                begin
                    + (end.saturating_duration_since(begin) / 3)
                        .min(std::time::Duration::from_millis(18)),
            );
        }
        self.graph.reroot();
        self.roots.clear();
        if let Some(trace) = self.trace.as_mut() {
            trace.clear()
        }
        let peak = *heights(&me.board).iter().max().unwrap();
        let coach = self.style == Style::Coach;
        let tactics = coach || self.style.dynamic();
        if coach {
            self.coach.report = serde_json::Value::Null;
            // Coach used to bucket its own forecast. Keep enemy lock
            // indices intact whenever we know their actual phase.
            let basis = if self.schedule.known {
                enemy.as_ref().map_or(me.cadence, |v| v.cadence)
            } else {
                self.schedule = threat::Schedule::new(me.cadence, me.cadence, None);
                me.cadence
            };
            self.last_threat = self
                .coach
                .predict(enemy.as_ref(), basis.rounded(), &self.weights);
            self.predicted += self.last_threat.iter().map(|&n| n as usize).sum::<usize>();
        }
        self.route = Default::default();
        if tactics
            && !coach
            && !self.expired()
            && let Some(opp) = enemy.as_ref()
        {
            // Do not add the PC on top of an overlapping attack forecast.
            self.last_threat = if self.response == threat::Response::Normal {
                let projection = tree::project(opp, &self.weights);
                if self.style == Style::SpinFifo {
                    self.schedule.quiet = projection.quiet;
                }
                projection.sends
            } else {
                self.alert
                    .and_then(|a| a.sends)
                    .expect("response requires a witness")
            };
            self.predicted += self.last_threat.iter().map(|&n| n as usize).sum::<usize>();
        }
        if tactics || self.style == Style::Tempo {
            self.deferred = std::array::from_fn(|ply| {
                me.delayed
                    .iter()
                    .filter(|(_, ms)| *ms > me.cadence.elapsed(ply))
                    .map(|&(lines, _)| u32::from(lines))
                    .sum()
            });
        }
        let pending = me.due() + self.deferred[0];
        if self.style == Style::Spin180Cover
            && pending == 0
            && self.schedule.check_spawn(self.alert, self.last_threat)
        {
            let center = me.board.0[3..7].iter().copied().max().unwrap();
            let exposure =
                (64 - center.leading_zeros()) + u32::from(*self.last_threat.iter().max().unwrap());
            if exposure > 20 {
                self.response = threat::Response::Cover;
            }
        }
        if self.style.spin() {
            self.packet = spin::Packet::largest(&me);
        }
        // A large packet can provide a well. Its future hole is unknown.
        // Reconsider on every observation, including delayed packet updates.
        self.bank = !ATTACK
            && (self.style.spin() || matches!(self.style, Style::Power | Style::Chain))
            && (4..=8).contains(&pending)
            && me.chain.streak < 3
            && if me.cadence.elapsed(2) <= crate::rules::GARBAGE_DELAY_MS {
                // At least two decision intervals per 500 ms garbage delay.
                peak + pending as i32 <= 12
                    && me
                        .packets
                        .iter()
                        .copied()
                        .chain(me.delayed.iter().map(|p| p.0))
                        .any(|n| n >= 4)
            } else {
                me.packets.len() + me.delayed.len() == 1
                    && (tactics::app_window(&me.board, pending, me.chain.streak, self.last_threat)
                        || (self.style.spin()
                            && peak + pending as i32 <= 12
                            && self.last_threat.iter().copied().sum::<u8>() <= 3
                            && entry_cost(&me.board) == 0
                            && (me.held == Some(Piece::I) || me.queue[..3].contains(&Piece::I))))
            };
        let danger = peak + me.due().min(40) as i32;
        self.pressure = 0;
        let use_bag = tactics
            || matches!(
                self.style,
                Style::Pc
                    | Style::Tempo
                    | Style::Bag
                    | Style::Rescue
                    | Style::Nnue
                    | Style::Tree
                    | Style::Nova
            );
        let use_pressure = use_bag || matches!(self.style, Style::Pressure | Style::Full);
        let use_book = (use_bag && !tactics) || matches!(self.style, Style::Book | Style::Full);
        if use_pressure {
            // Target a vulnerable opponent but discount speculative bursts
            // when our own safety margin is narrow.
            self.pressure = if danger >= 15 {
                0
            } else if let Some(opp) = enemy.as_ref() {
                let h = heights(&opp.board);
                let risk = h[3..7].iter().max().unwrap() + opp.due().min(40) as i32;
                let ready = opp.held == Some(Piece::T) || opp.queue[0] == Piece::T;
                (10 + 4 * (risk - 9).max(0)
                    - 6 * i32::from(ready)
                    - 2 * opp.chain.streak.min(5) as i32)
                    .clamp(0, 40)
            } else {
                12
            };
        }
        self.proposal.clear();
        let mut accepted_width = 0;
        let mut chosen = None;
        if !ATTACK
            && self.style.spin()
            && !self.avoid_dry_root
            && pending == 0
            && self.last_threat == [0; 3]
            && let Some((stage, d)) = spin::donation(
                &me,
                self.deadline,
                &mut self.proposal,
                self.style.rotations(),
            )
            .map(|d| ("donation", d))
            .or_else(|| setups::choose(&me, self.style, self.deadline))
        {
            self.setup = Some(stage);
            self.info = (d.nodes, d.depth);
            self.book_hits += 1;
            chosen = Some(d.action);
        }
        if use_book
            && pending == 0
            && self.turns <= 7
            && let Some(action) = super::book::lookup(&me)
        {
            self.book_hits += 1;
            chosen = Some(action);
        }
        // Give existing double/triple projections more search budget when
        // the visible T can start a back-to-back sequence.
        let continuation = use_pressure
            && (me.held == Some(Piece::T) || me.queue.contains(&Piece::T))
            && cavity(&me.board, &heights(&me.board)).is_some_and(|(b, n)| {
                n == 2
                    && (matches!(cavity(&b, &heights(&b)), Some((_, 2)))
                        || triple(&b, self.style.rotations()).is_some())
            });
        let tactical = (tactics && tactics::urgent(&me, self.last_threat))
            || continuation
            || me.chain.streak >= 3
            || me.due() > 0
            || danger >= 12;
        let mut width = if self.style == Style::Fixed {
            24
        } else if deadline.is_some() {
            12
        } else if self.style.efficiency()
            && ((self.style.spin() && !ATTACK)
                || tactics::app_window(&me.board, pending, me.chain.streak, self.last_threat))
        {
            96
        } else if tactical {
            56
        } else {
            24
        };
        if let Some(w) = self.width_override {
            width = w;
        }
        let limit = if tactical { 256 } else { 128 };
        // Widening the beam does not change a PC problem. Check once,
        // with a fresh deadline and activation boundary on every observation.
        self.pc_witness.clear();
        self.pc_limits =
            (tactics || matches!(self.style, Style::Tempo | Style::Pc)).then(|| pc::Limits {
                rotations: self.style.rotations(),
                ceiling: if self.style.spin() || self.style == Style::Chain {
                    6
                } else {
                    4
                },
                deadline: self.deadline,
                clear_from: if me.chain.streak >= 3 || me.due() > 0 {
                    0
                } else {
                    me.delayed
                        .iter()
                        .map(|&(_, ms)| {
                            (0..=7)
                                .find(|&ply| me.cadence.elapsed(ply) >= ms)
                                .unwrap_or(usize::MAX)
                        })
                        .min()
                        .unwrap_or(usize::MAX)
                },
            });
        if chosen.is_none() {
            loop {
                let config = Config {
                    weights: if self.style.spin() {
                        spin::weights(self.weights)
                    } else {
                        self.weights
                    },
                    width,
                    ..Default::default()
                };
                let accepted_route = self.route;
                let result = search_bag(
                    if use_bag { me.bag } else { Default::default() },
                    &me.board,
                    &me.queue,
                    me.held,
                    me.chain,
                    pending,
                    config,
                    Some(self),
                );
                let Some(d) = result else { break };
                if chosen.is_some() && self.expired() {
                    self.route = accepted_route;
                    break;
                }
                self.passes += 1;
                accepted_width = width;
                self.info = (d.nodes, d.depth);
                chosen = Some(d.action);
                if deadline.is_none()
                    || self.pc_selected
                    || self.style == Style::Fixed
                    || self.expired()
                    || width >= limit
                {
                    break;
                }
                width = (width * 2).min(limit);
            }
        }
        self.deadline = finish;
        if selective
            && !self.expired()
            && let Some(ref original) = chosen
        {
            let opponent = if self.style == Style::Nova {
                enemy.as_ref()
            } else {
                None
            };
            let mut tree = super::tree::Tree::new(&me, opponent, offset, original, self.weights);
            self.last_threat = tree.threat;
            self.predicted += tree.threat.iter().map(|&n| n as usize).sum::<usize>();
            let cap = if finish.is_some() { usize::MAX } else { 64 };
            while tree.count < cap && !self.expired() {
                tree.step();
            }
            self.iterations += tree.count;
            self.last_iterations = tree.count;
            if let Some(action) = tree.answer() {
                self.overrides += usize::from(action != *original);
                chosen = Some(action);
            }
        }
        if coach
            && !self.expired()
            && let Some(original) = chosen.as_ref()
        {
            let w = self.weights;
            let mut model = std::mem::take(&mut self.coach);
            if let Some(action) = model.review(self, &me, original, &w) {
                self.switched += usize::from(action != *original);
                chosen = Some(action);
            }
            self.coach = model;
        }
        if self.style == Style::Rescue
            && me.due() > 0
            && let Some(original) = chosen.as_ref()
            && let Some(action) = super::rescue::pick(self, &me, original, &self.weights)
        {
            self.rescored += 1;
            self.switched += usize::from(&action != original);
            chosen = Some(action);
        }
        if self.response == threat::Response::Cover
            && !self.avoid_dry_root
            && self.partition.is_none()
            && self.route.needs_cover()
            && !self.expired()
            && let Some(action) = chosen.as_mut()
        {
            self.check_cover(&me, accepted_width, action);
        }
        if let Some(start) = start {
            self.max_us = self.max_us.max(start.elapsed().as_micros());
        }
        self.width_sum += accepted_width;
        self.accepted_nodes += self.info.0;
        self.overruns += usize::from(deadline.is_some_and(|d| Instant::now() >= d));
        chosen.ok_or_else(|| "没有可用落点".into())
    }

    /// A zero-attack single may prune the only prefix that can respond
    /// after a PC. Reopen that beam once, with the same inputs, width,
    /// opponent forecast and time limit. Never charge a hypothetical
    /// top-out as if it had really happened.
    fn check_cover(&mut self, me: &View, width: usize, action: &mut String) {
        let horizon = me.queue.len() + usize::from(me.bag.forced().is_some())
            - usize::from(me.held.is_none());
        if width == 0 || self.info.1 != horizon {
            return;
        }
        let original = self.route;
        let trace = self.trace.take();
        self.avoid_dry_root = true;
        let other = search_bag(
            me.bag,
            &me.board,
            &me.queue,
            me.held,
            me.chain,
            0,
            Config {
                weights: spin::weights(self.weights),
                width,
                ..Default::default()
            },
            Some(self),
        );
        self.avoid_dry_root = false;
        self.trace = trace;
        let alternate = std::mem::replace(&mut self.route, original);
        let Some(d) = other else { return };
        self.rescored += 1;
        self.passes += 1;
        self.info.0 += d.nodes;
        self.width_sum += width;
        let replace = d.depth == horizon && alternate.improves_cover(original) && !self.expired();
        if let Some(last) = self.trace.as_mut().and_then(|trace| trace.last_mut()) {
            last["cover_check"] = serde_json::json!({
                "original": action, "alternate": d.action, "depth":d.depth,
                "chosen":replace, "route":alternate.report()
            });
        }
        if replace {
            self.switched += 1;
            self.route = alternate;
            *action = d.action;
        }
    }
}

#[test]
fn enemy_windows_ignore_waits_and_rejected_moves() {
    let mut p = Planner::new(Style::Tactics, Weights::default());
    p.last_threat = [2, 0, 0];
    p.observe(true, None);
    p.last_threat = [2, 3, 1];
    p.observe(true, Some(2));
    p.observe(false, Some(3));
    p.observe(false, None);
    p.observe(true, Some(1));
    // Two predictions share the same first opposing lock. The last one
    // has only one of three observations and must be excluded.
    assert!(p.stats().contains("forecasts=2 abs_error=4 zero_error=12"));
}

#[test]
fn reroot_preserves_fixed_search_and_isolates_meter() {
    use Piece::*;
    let mut planner = Planner::new(Style::Fixed, Weights::default());
    let mut view = View {
        rotations: Default::default(),
        board: Board::default(),
        held: Some(I),
        queue: [J, T, Z, L, O, S],
        chain: Chain::default(),
        bag: Default::default(),
        packets: vec![],
        cadence: 500u32.into(),
        delayed: vec![],
    };
    for due in [0, 0, 8, 0] {
        view.packets = vec![due as u8];
        let expected = suggest(
            &view.board,
            &view.queue,
            view.held,
            view.chain,
            due,
            Config::default(),
        )
        .unwrap();
        assert_eq!(
            planner.choose(view.clone(), None, None).unwrap(),
            expected.action
        );
    }
    assert!(planner.graph.reused > 0);
}

#[cfg(all(test, not(feature = "attack")))]
#[test]
fn bag_expands_only_revealed_possibilities() {
    use crate::supply::Bag;
    use Piece::*;
    let mut p = Planner::new(Style::Bag, Weights::default());
    let mut run = |left: &[Piece], held, pending| {
        let d = search_bag(
            Bag::remaining(left),
            &Board([31, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            &[I, J, L, Z, O, S],
            held,
            Chain::default(),
            pending,
            Config {
                width: 3,
                ..Default::default()
            },
            Some(&mut p),
        )
        .unwrap();
        (d.depth, d.nodes, d.action)
    };
    let all = [I, O, T, S, Z, J, L];
    assert_eq!(run(&[T], Some(O), 0).0, 7);
    assert_eq!(run(&all, None, 0), run(&[], None, 0));
    assert_eq!(run(&all, Some(O), 2), run(&[], Some(O), 2));
    assert!(run(&all, Some(O), 0).1 > run(&[], Some(O), 0).1);
}
