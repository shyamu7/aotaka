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
    Coach,
    Rescue,
    Nnue,
    Tree,
    Nova,
}
impl std::str::FromStr for Style {
    type Err = String;
    fn from_str(s: &str) -> Result<Self, String> {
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

#[derive(Clone)]
pub(crate) struct View {
    pub board: Board,
    pub queue: [Piece; 6],
    pub held: Option<Piece>,
    pub chain: Chain,
    pub bag: crate::supply::Bag,
    // FIFO packet sizes only. Actual holes stay inside the arena.
    pub packets: Vec<u8>,
    pub period: u32,
    pub delayed: Vec<(u8, u32)>,
}
impl View {
    pub fn due(&self) -> u32 {
        self.packets.iter().copied().map(u32::from).sum()
    }
}

pub(crate) struct Planner {
    pub(super) graph: Graph,
    pub(super) deadline: Option<Instant>,
    pub(super) style: Style,
    // Number of queued lines still delayed at each future lock. FIFO means
    // cancellations always remove the front of the queue, never the tail.
    pub(super) deferred: [u32; 7],
    pub(super) pc_limits: Option<pc::Limits>,
    pub(super) pc_selected: bool,
    pub(super) bank: bool,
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
    pub info: (usize, usize),
    pub width_override: Option<usize>,
    pub(super) roots: Vec<(Node, String)>,
    pub rescored: usize,
    pub switched: usize,
    pub iterations: usize,
    pub last_iterations: usize,
    pub predicted: usize,
    pub overrides: usize,
    forecast_log: Vec<([u8; 3], u8)>,
    pub route: tactics::Route,
    pub coach: tree::coach::Coach,
    pub last_threat: [u8; 3],
}
impl Planner {
    pub fn new(style: Style, weights: Weights) -> Self {
        Self {
            style,
            weights,
            graph: Graph::default(),
            pc_limits: None,
            pc_selected: false,
            bank: false,
            pressure: 0,
            deferred: [0; 7],
            deadline: None,
            passes: 0,
            threads: thread_count(),
            accepted_nodes: 0,
            width_sum: 0,
            turns: 0,
            overruns: 0,
            max_us: 0,
            book_hits: 0,
            info: (0, 0),
            width_override: None,
            roots: vec![],
            rescored: 0,
            switched: 0,
            iterations: 0,
            last_iterations: 0,
            predicted: 0,
            overrides: 0,
            forecast_log: vec![],
            route: Default::default(),
            coach: Default::default(),
            last_threat: [0; 3],
        }
    }
    pub fn observe(&mut self, sent: u8) {
        if matches!(
            self.style,
            Style::Nova | Style::Tactics | Style::App | Style::Power | Style::Chain | Style::Coach
        ) {
            self.forecast_log.push((self.last_threat, sent));
        }
    }

    pub fn stats(&self) -> String {
        let mut error = 0;
        let mut zero = 0;
        for window in self.forecast_log.windows(3) {
            let estimated = window[0].0.iter().map(|&n| i32::from(n)).sum::<i32>();
            let actual = window.iter().map(|&(_, n)| i32::from(n)).sum::<i32>();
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
            self.forecast_log.len().saturating_sub(2),
            error,
            zero
        )
    }
    pub(super) fn expired(&self) -> bool {
        self.deadline.is_some_and(|d| Instant::now() >= d)
    }
    pub(super) fn neural(&self) -> u8 {
        match self.style {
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
        // The standalone wasm32 worker has no wall clock.
        let start = (!cfg!(target_arch = "wasm32")).then(Instant::now);
        self.info = (0, 0);
        self.pc_selected = false;
        self.last_threat = [0; 3];
        self.last_iterations = 0;
        self.turns += 1;
        self.deadline = deadline.map(|d| {
            // Leave time for the last branch, reduction and scheduling jitter.
            let reserve = (d.saturating_duration_since(start.unwrap_or(d)) / 12)
                .min(std::time::Duration::from_micros(700));
            d.checked_sub(reserve).unwrap_or(d)
        });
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
        let peak = *heights(&me.board).iter().max().unwrap();
        let coach = self.style == Style::Coach;
        let tactics = coach
            || matches!(
                self.style,
                Style::Tactics | Style::App | Style::Power | Style::Chain
            );
        if coach {
            self.coach.report = serde_json::Value::Null;
            self.last_threat = self.coach.predict(enemy.as_ref(), me.period, &self.weights);
            self.predicted += self.last_threat.iter().map(|&n| n as usize).sum::<usize>();
        }
        self.route = Default::default();
        if tactics
            && !coach
            && !self.expired()
            && let Some(opp) = enemy.as_ref()
        {
            self.last_threat = tree::predict(opp, &self.weights);
            self.predicted += self.last_threat.iter().map(|&n| n as usize).sum::<usize>();
        }
        if tactics || self.style == Style::Tempo {
            self.deferred = std::array::from_fn(|ply| {
                me.delayed
                    .iter()
                    .filter(|(_, ms)| *ms > me.period * ply as u32)
                    .map(|&(lines, _)| u32::from(lines))
                    .sum()
            });
        }
        let pending = me.due() + self.deferred[0];
        // A large packet can provide a well. Its future hole is unknown.
        // Reconsider on every observation, including delayed packet updates.
        self.bank = !ATTACK
            && matches!(self.style, Style::Power | Style::Chain)
            && (4..=8).contains(&pending)
            && me.chain.streak < 3
            && if me.period <= 250 {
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
                    && tactics::app_window(&me.board, pending, me.chain.streak, self.last_threat)
            };
        let danger = peak + me.due().min(40) as i32;
        self.pressure = 0;
        let use_bag = matches!(
            self.style,
            Style::Pc
                | Style::Tempo
                | Style::Tactics
                | Style::App
                | Style::Power
                | Style::Chain
                | Style::Coach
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
        let mut accepted_width = 0;
        let mut chosen = None;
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
                n == 2 && (matches!(cavity(&b, &heights(&b)), Some((_, 2))) || triple(&b).is_some())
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
        } else if matches!(self.style, Style::App | Style::Power | Style::Chain)
            && tactics::app_window(&me.board, pending, me.chain.streak, self.last_threat)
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
        self.pc_limits = matches!(
            self.style,
            Style::Tempo
                | Style::Pc
                | Style::Tactics
                | Style::App
                | Style::Power
                | Style::Chain
                | Style::Coach
        )
        .then(|| pc::Limits {
            ceiling: if self.style == Style::Chain { 6 } else { 4 },
            deadline: self.deadline,
            clear_from: if me.chain.streak >= 3 || me.due() > 0 {
                0
            } else {
                me.delayed
                    .iter()
                    .map(|&(_, ms)| ms.div_ceil(me.period) as usize)
                    .min()
                    .unwrap_or(usize::MAX)
            },
        });
        if chosen.is_none() {
            loop {
                let config = Config {
                    weights: self.weights,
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
            let mut tree = super::tree::Tree::new(&me, opponent, original, self.weights);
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
        if let Some(start) = start {
            self.max_us = self.max_us.max(start.elapsed().as_micros());
        }
        self.width_sum += accepted_width;
        self.accepted_nodes += self.info.0;
        self.overruns += usize::from(deadline.is_some_and(|d| Instant::now() >= d));
        chosen.ok_or_else(|| "没有可用落点".into())
    }
}

#[test]
fn reroot_preserves_fixed_search_and_isolates_meter() {
    use Piece::*;
    let mut planner = Planner::new(Style::Fixed, Weights::default());
    let mut view = View {
        board: Board::default(),
        held: Some(I),
        queue: [J, T, Z, L, O, S],
        chain: Chain::default(),
        bag: Default::default(),
        packets: vec![],
        period: 500,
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
