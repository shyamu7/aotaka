//! Tetris Bot Protocol MVP, plus optional move_info.
//! <https://github.com/tetris-bot-protocol/tbp-spec/tree/main/text>
use crate::{Board, Cadence, Piece, moves, rules::Chain, search};
use crate::{
    decision::{Budget, Jstris, Observation},
    engine::{Bot, Decision, GameAdapter},
};
use search::live::{Planner, Style, View};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

pub(crate) use aotaka_protocol_tbp::encode;
use aotaka_protocol_tbp::{Target, piece, target};
// At most one send per millisecond of the 180 s local simulation.
const MAX_PACKETS: usize = 180_000;

fn legal_move(
    v: &Value,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    rotations: moves::Rotations,
) -> Option<(bool, moves::Landing)> {
    let Target {
        piece: p,
        cells,
        spin,
    } = target(v)?;
    let current = *queue.first()?;
    let swap = p != current;
    if !moves::can_spawn(board, current)
        || (swap && Some(p) != held.or_else(|| queue.get(1).copied()))
    {
        return None;
    }
    let mv = rotations
        .generate(board, p)
        .into_iter()
        .find(|mv| mv.cells == cells && mv.spin == spin)?;
    Some((swap, mv))
}

pub(crate) fn decode(
    v: &Value,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
) -> Option<String> {
    decode_with(v, board, queue, held, moves::Rotations::Quarter)
}

pub(crate) fn decode_with(
    v: &Value,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
    rotations: moves::Rotations,
) -> Option<String> {
    let (swap, mv) = legal_move(v, board, queue, held, rotations)?;
    Some(format!("{}{}", if swap { 'S' } else { 'P' }, mv.path))
}

#[derive(Clone)]
struct Position {
    board: Board,
    garbage: u64,
    queue: Vec<Piece>,
    held: Option<Piece>,
    chain: Chain,
    bag: crate::supply::Bag,
}
impl Position {
    fn start(v: &Value) -> Option<Self> {
        let rows = v["board"].as_array()?;
        if rows.len() != 40 {
            return None;
        }
        let mut board = Board::default();
        let mut garbage = 0;
        for (y, row) in rows.iter().enumerate() {
            let row = row.as_array()?;
            // Between pieces no completed rows remain.
            if row.len() != 10 || !row.iter().any(Value::is_null) {
                return None;
            }
            for (x, c) in row.iter().enumerate() {
                if !c.is_null() {
                    if c == "G" {
                        garbage |= 1 << y;
                    } else {
                        piece(c)?;
                    }
                    board.0[x] |= 1 << y;
                }
            }
        }
        let queue = v["queue"]
            .as_array()?
            .iter()
            .map(piece)
            .collect::<Option<_>>()?;
        let held = if v["hold"].is_null() {
            None
        } else {
            Some(piece(&v["hold"])?)
        };
        let chain = Chain {
            // Beyond 12 clears every subsequent combo grants the same bonus.
            streak: v["combo"].as_u64()?.min(12) as u32,
            b2b: v["back_to_back"].as_bool()?,
        };
        Some(Self {
            board,
            garbage,
            queue,
            held,
            chain,
            bag: Default::default(),
        })
    }

    fn play(&mut self, v: &Value, rotations: moves::Rotations) -> Option<()> {
        let (swap, mv) = legal_move(v, &self.board, &self.queue, self.held, rotations)?;
        if self.garbage != 0 {
            let mut surface = self.board;
            let rows = surface.lock_rows(&mv.cells);
            self.garbage = search::configured::remaining_garbage(self.garbage, rows);
        }
        let lines = self.board.judge(&mv).ok()?;
        self.chain
            .score(lines, mv.spin, self.board == Board::default());
        if swap && self.held.replace(self.queue[0]).is_none() {
            self.queue.drain(..2);
        } else {
            self.queue.remove(0);
        }
        Some(())
    }

    fn suggestion(&self, weights: crate::Weights, due: u32) -> Option<Value> {
        let current = *self.queue.first()?;
        if !moves::can_spawn(&self.board, current) {
            return None;
        }
        let choice = search::with_bag(
            self.bag,
            &self.board,
            &self.queue,
            self.held,
            self.chain,
            due,
            search::Config {
                weights,
                ..Default::default()
            },
        )?;
        self.encode_choice(current, &choice.action, choice.nodes, choice.depth)
    }

    fn encode_choice(
        &self,
        current: Piece,
        action: &str,
        nodes: usize,
        depth: usize,
    ) -> Option<Value> {
        let p = match action.as_bytes().first()? {
            b'P' => current,
            b'S' => self.held.or_else(|| self.queue.get(1).copied())?,
            _ => return None,
        };
        let mv = moves::replay(&self.board, p, &action[1..])?;
        let mut info = json!({"nodes":nodes,"depth":depth});
        if mv.path.contains('F') {
            let quarter = moves::quarter_match(&mv, &self.board, p);
            info["requires_180"] = json!(!quarter.same_result);
            info["quarter_same_cells"] = json!(quarter.same_cells);
        }
        Some(json!({"type":"suggestion","moves":[encode(p,&mv)],"move_info":info}))
    }
}

fn info() -> Value {
    json!({"type":"info","name":"Aotaka","version":env!("CARGO_PKG_VERSION"),
        "author":"Aotaka contributors","features":["move_info","randomizer","aotaka_request_id","tm_preview","tm_route"]})
}

#[cfg(not(target_arch = "wasm32"))]
mod ponder;
mod sync;

#[derive(Default)]
struct Session {
    configured: Option<crate::configured::Seat>,
    started: bool,
    revision: u64,
    prepared: Vec<(Piece, crate::configured::Seat)>,
    suggested_rotations: moves::Rotations,
    cadence: Option<Cadence>,
    base_cadence: Option<Cadence>,
    observation: Option<(View, Option<View>)>,
    observed_meter: bool,
    enemy_offset: Option<u32>,
    #[cfg(target_arch = "wasm32")]
    active: Option<(search::tree::Tree, String, usize, usize)>,
    #[cfg(not(target_arch = "wasm32"))]
    worker: Option<ponder::Worker>,
    weights: crate::Weights,
    state: Option<Position>,
    seven_bag: bool,
    planner: Option<(Style, Planner)>,
    locks: usize,
}
// Only parse a fresh snapshot when supplied. Repeated suggestions otherwise
// see the last complete pair, including the relative opponent clock.
impl GameAdapter<Jstris> for Session {
    type Input = Value;
    type Output = Value;

    fn observe(&self, msg: &Value) -> Result<Observation, String> {
        let (views, offset) = if Self::has_meter(msg) || msg.get("tm_enemy").is_some() {
            (self.views(msg), self.offset(msg))
        } else {
            (self.observation.clone(), self.enemy_offset)
        };
        let (me, opponent) = views.ok_or("incomplete TBP snapshot")?;
        Ok(Observation {
            me,
            opponent,
            opponent_offset_ms: offset,
        })
    }

    fn encode(&self, decision: &Decision<Jstris>) -> Result<Value, String> {
        let pos = self.state.as_ref().ok_or("no TBP game")?;
        let current = *pos.queue.first().ok_or("missing current piece")?;
        let action = decision.plan.as_ref().ok_or("no legal move")?.command();
        let info = decision.diagnostics;
        let mut reply = pos
            .encode_choice(current, &action, info.nodes, info.depth)
            .ok_or("invalid TBP choice")?;
        if self.suggested_rotations == moves::Rotations::Jstris180 {
            reply["move_info"]["inputs"] = json!(action);
        }
        Ok(reply)
    }
}

impl Session {
    // A snapshot may supply a precise clock. Otherwise the game keeps
    // its configured rate, advancing only on play, including Hold.
    fn clock(msg: &Value, default: Option<Cadence>) -> Option<Cadence> {
        let period = match msg.get("tm_period_ms") {
            Some(ms) => match ms.as_u64()? {
                n @ 1..=180000 => Cadence::from(n as u32),
                _ => return None,
            },
            None => default?,
        };
        match (msg.get("tm_interval_ns"), msg.get("tm_lock_index")) {
            (Some(ns), Some(index)) => {
                let c = Cadence::at(ns.as_u64()?, u32::try_from(index.as_u64()?).ok()?)?;
                (c.rounded() == period.rounded()).then_some(c)
            }
            (None, None) => Some(period),
            _ => None,
        }
    }

    fn offset(&self, msg: &Value) -> Option<u32> {
        // A missing phase does not imply simultaneous locks, even at
        // equal PPS. Missing meter data cannot prove a ten-line net PC.
        self.cadence?;
        let enemy = &msg["tm_enemy"];
        let period = Self::clock(enemy, None)?;
        let offset = enemy["tm_next_ms"].as_u64()?;
        let phase = match enemy.get("tm_phase_ms") {
            Some(v) => v.as_u64()?,
            None => 0,
        };
        if phase >= u64::from(period.rounded()) || (phase != 0 && period.locks() != 0) {
            return None;
        }
        if offset >= u64::from(period.ceil()) + phase || !Self::valid_meter(enemy) {
            return None;
        }
        Some(offset as u32)
    }

    fn has_meter(msg: &Value) -> bool {
        ["tm_due", "tm_packets", "tm_delayed"]
            .iter()
            .any(|&k| msg.get(k).is_some())
    }

    // The ordinary search accepts a partial meter. A timed PC response
    // needs proof that the snapshot is complete, especially for zero rows.
    fn valid_meter(msg: &Value) -> bool {
        let (Some(due), Some(delayed)) = (msg["tm_due"].as_u64(), msg["tm_delayed"].as_array())
        else {
            return false;
        };
        if delayed.len() > MAX_PACKETS
            || delayed.iter().any(|r| {
                !matches!(r.as_array().map(Vec::as_slice),Some([n,t])
                if matches!(n.as_u64(),Some(1..=40)) && matches!(t.as_u64(),Some(1..=180000)))
            })
        {
            return false;
        }
        if let Some(packets) = msg.get("tm_packets") {
            packets.as_array().is_some_and(|rows| {
                rows.len() <= MAX_PACKETS
                    && rows.iter().all(|v| matches!(v.as_u64(), Some(1..=40)))
                    && rows.iter().filter_map(Value::as_u64).sum::<u64>() == due
            })
        } else {
            // A single aggregate above the field limit is not an exact FIFO.
            due <= 40
        }
    }

    fn view(pos: &Position, msg: &Value, cadence: Cadence) -> Option<View> {
        let queue = pos.queue.as_slice().try_into().ok()?;
        let due = msg["tm_due"].as_u64().unwrap_or(0);
        let packets = msg["tm_packets"]
            .as_array()
            .filter(|a| a.len() <= MAX_PACKETS)
            .and_then(|a| {
                a.iter()
                    .map(|v| {
                        u8::try_from(v.as_u64()?)
                            .ok()
                            .filter(|n| (1..=40).contains(n))
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|a| a.iter().map(|&n| u64::from(n)).sum::<u64>() == due)
            .unwrap_or_else(|| {
                if due == 0 {
                    vec![]
                } else {
                    vec![due.min(40) as u8]
                }
            });
        let mut delayed = Vec::new();
        if let Some(list) = msg["tm_delayed"].as_array() {
            for item in list.iter().take(MAX_PACKETS) {
                if let (Some(size @ 1..=40), Some(ms @ 1..=180000)) =
                    (item[0].as_u64(), item[1].as_u64())
                {
                    delayed.push((size as u8, ms as u32));
                }
            }
            delayed.sort_by_key(|p| p.1);
        }
        Some(View {
            board: pos.board,
            rotations: moves::Rotations::Quarter,
            queue,
            held: pos.held,
            chain: pos.chain,
            bag: pos.bag,
            packets,
            cadence,
            delayed,
        })
    }

    fn views(&self, msg: &Value) -> Option<(View, Option<View>)> {
        let cadence = self.cadence.unwrap_or_default();
        self.projected_views(self.state.as_ref()?, msg, cadence)
    }
    fn projected_views(
        &self,
        pos: &Position,
        msg: &Value,
        cadence: Cadence,
    ) -> Option<(View, Option<View>)> {
        let mut me = Self::view(pos, msg, cadence)?;
        // An enemy-only observation on this lock must not clear our known
        // packets. Never carry them across a play, refill or restart.
        if matches!(msg["type"].as_str(), Some("suggest" | "tm_update"))
            && msg.get("tm_enemy").is_some()
            && !Self::has_meter(msg)
            && let Some((old, _)) = &self.observation
        {
            me.packets.clone_from(&old.packets);
            me.delayed.clone_from(&old.delayed);
        }
        let data = &msg["tm_enemy"];
        let enemy = data
            .get("hold")
            .and_then(|_| Position::start(data))
            .and_then(|p| Self::view(&p, data, Self::clock(data, Some(cadence))?))
            .map(|mut v| {
                // An opponent capability never grants our seat new inputs.
                if data["tm_180"].as_bool() == Some(true) {
                    v.rotations = moves::Rotations::Jstris180;
                }
                v.public_opponent()
            });
        Some((me, enemy))
    }

    fn configured_suggest(&mut self, msg: &Value) -> Result<Value, String> {
        if [
            "tm_style",
            "tm_warm",
            "tm_max",
            "tm_partition",
            "tm_config",
            "tm_policy",
        ]
        .iter()
        .any(|name| msg.get(name).is_some())
        {
            return Err("策略已由宿主绑定，不允许局中改写".into());
        }
        if msg["tm_partial"] == true
            && self
                .state
                .as_ref()
                .is_some_and(|p| (1..6).contains(&p.queue.len()))
        {
            return self.short_suggestion();
        }
        let obs = self.observe(msg)?;
        let meter = if Self::has_meter(msg) {
            Self::valid_meter(msg)
        } else {
            self.observed_meter
        };
        let pos = self.state.as_ref().ok_or("尚未收到完整 start")?;
        let seat = self.configured.as_mut().ok_or("尚未绑定配置")?;
        let input = seat.decide(obs, pos.garbage, meter)?;
        let trace = seat.trace().ok_or("缺少决策信息")?;
        let current = *pos.queue.first().ok_or("缺少当前块")?;
        let mut reply = pos
            .encode_choice(current, &input.command(), 0, 0)
            .ok_or("动作无法转换为 TBP")?;
        reply["move_info"] = trace.clone();
        Ok(reply)
    }

    fn suggest(&mut self, msg: &Value) -> Option<Value> {
        if self.configured.is_some() {
            return Some(self.configured_suggest(msg).unwrap_or_else(|reason| {
                if let Some(seat) = self.configured.as_mut() {
                    seat.invalidate();
                }
                json!({"type":"suggestion","moves":[],"move_info":{"error":reason}})
            }));
        }
        self.suggested_rotations = moves::Rotations::Quarter;
        let pos = self.state.as_ref()?;
        let fresh = Self::has_meter(msg) || msg.get("tm_enemy").is_some();
        let cached = !fresh && msg.get("tm_style").is_none();
        #[cfg(target_arch = "wasm32")]
        if cached && let Some((tree, seed, nodes, depth)) = &self.active {
            let action = tree.answer().unwrap_or_else(|| seed.clone());
            let mut reply = pos.encode_choice(*pos.queue.first()?, &action, *nodes, *depth)?;
            reply["move_info"]["visits"] = json!(tree.count);
            reply["move_info"]["forecast"] = json!(tree.threat);
            return Some(reply);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if cached
            && let Some(worker) = self.worker.as_ref()
            && let Some(best) = worker.latest()
        {
            let mut reply =
                pos.encode_choice(*pos.queue.first()?, &best.action, best.nodes, best.depth)?;
            reply["move_info"]["visits"] = json!(best.visits);
            reply["move_info"]["forecast"] = json!(best.threat);
            return Some(reply);
        }
        let due = msg["tm_due"].as_u64().unwrap_or(0).min(40) as u32;
        let spin_request = msg["tm_style"].as_str().and_then(Style::spin_named);
        let style = match msg["tm_style"].as_str() {
            Some("bag") => Style::Bag,
            Some("pc") => Style::Pc,
            Some("tempo") => Style::Tempo,
            Some("coach") => Style::Coach,
            _ if spin_request.is_some() && cfg!(feature = "attack") => Style::Power,
            _ if spin_request.is_some() => spin_request?,
            Some("chain") => Style::Chain,
            Some("power") => Style::Power,
            Some("app") => Style::App,
            Some("tactics") => Style::Tactics,
            Some("rescue") => Style::Rescue,
            Some("nnue") => Style::Nnue,
            Some("tree") => Style::Tree,
            Some("nova") => Style::Nova,
            #[cfg(not(target_arch = "wasm32"))]
            None if self.worker.is_some() => Style::Nova,
            _ => return pos.suggestion(self.weights, due),
        };
        let Ok(observation) = self.observe(msg) else {
            return pos.suggestion(self.weights, due);
        };
        // Use the cached pair only for a plain request. Partial updates
        // cannot establish a fresh zero meter for a defensive switch.
        let unknown_meter = style == Style::Spin180Cover
            && !(if fresh {
                Self::valid_meter(msg)
            } else {
                self.observed_meter
            });
        let style = if unknown_meter { Style::Spin180 } else { style };
        if self.planner.as_ref().is_none_or(|(old, _)| *old != style) {
            self.planner = Some((style, Planner::new(style, self.weights)));
        }
        let (_, planner) = self.planner.as_mut()?;
        // Repeated suggestions without play must not advance the book.
        planner.turns = self.locks;
        if style == Style::Coach {
            planner.coach.warm = msg["tm_warm"] == true;
        }
        // A high-width request applies to this suggestion only. Never let
        // a host select an unbounded width or alter another strategy.
        let max = style.spin() && msg["tm_max"] == true;
        let split = msg["tm_partition"].as_array().and_then(|parts| {
            let [lane, count, width] = parts.as_slice() else {
                return None;
            };
            let (i, n, w) = (lane.as_u64()?, count.as_u64()?, width.as_u64()?);
            (max && i < n && n <= 6 && matches!(w, 256 | 512 | 1024 | 1536 | 2048))
                .then_some(((i as usize, n as usize), w as usize))
        });
        planner.partition = split.map(|s| s.0);
        planner.width_override = max.then_some(split.map_or(256, |s| s.1));
        let previous_width = planner.width_sum;
        let decision = planner.decide(observation, Budget::Policy).ok()?;
        self.suggested_rotations = style.rotations();
        let mut reply = self.encode(&decision).ok()?;
        let (_, planner) = self.planner.as_ref()?;
        if style == Style::Coach {
            reply["move_info"]["coach"] = planner.coach.report.clone();
            reply["move_info"]["forecast"] = json!(planner.last_threat);
        }
        if style.dynamic() {
            reply["move_info"]["forecast"] = json!(planner.last_threat);
            if style.scouts() {
                reply["move_info"]["pc_alert"] = planner.alert_report();
            } else if unknown_meter {
                reply["move_info"]["fallback"] = json!("unknown_meter");
                reply["move_info"]["pc_alert"] = json!({"active":false,"checked":false});
            }
            if let Some(stage) = planner.setup {
                reply["move_info"]["setup"] = json!(stage);
            } else {
                reply["move_info"]["tactics"] = planner.route.report();
            }
            if style.spin() {
                if planner.width_override.is_some() {
                    // A proven setup skips the beam altogether.
                    reply["move_info"]["width"] = json!(planner.width_sum - previous_width);
                    if let Some((score, extra)) = planner.comparison {
                        reply["move_info"]["score"] = json!(score);
                        reply["move_info"]["forecast_depth"] = json!(extra);
                    }
                }
                reply["move_info"]["spin"] = json!(true);
                reply["move_info"]["bag_known"] = json!(pos.bag.draws().next().is_some());
            }
            if style == Style::Chain {
                reply["move_info"]["chain"] = json!(true);
            }
            if style == Style::Power {
                reply["move_info"]["power"] = json!(true);
                if spin_request.is_some() {
                    reply["move_info"]["fallback"] = json!("attack");
                }
            }
            if style == Style::App {
                reply["move_info"]["app"] = json!(true);
            }
        }
        if matches!(style, Style::Tree | Style::Nova) {
            reply["move_info"]["forecast"] = json!(planner.last_threat);
            reply["move_info"]["visits"] = json!(planner.last_iterations);
        }
        Some(reply)
    }

    fn apply(&mut self, msg: &Value) -> Option<Value> {
        // A new piece or a changed meter invalidates the previous answer,
        // even if the next legal play happens to use the same input string.
        if matches!(
            msg["type"].as_str(),
            Some("new_piece" | "tm_preview" | "tm_update" | "stop" | "quit" | "rules")
        ) && let Some(seat) = self.configured.as_mut()
        {
            seat.invalidate();
        }
        let reply = self.process(msg);
        if matches!(
            msg["type"].as_str(),
            Some(
                "start"
                    | "new_piece"
                    | "tm_preview"
                    | "play"
                    | "tm_update"
                    | "stop"
                    | "quit"
                    | "rules"
            )
        ) {
            self.enemy_offset = self.offset(msg);
            // Cached packets can inform estimates, but only a complete
            // snapshot at this update proves the current total.
            self.observed_meter = Self::valid_meter(msg);
            self.observation = if matches!(msg["type"].as_str(), Some("stop" | "quit" | "rules")) {
                None
            } else {
                self.views(msg)
            };
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(seat) = self
                .configured
                .as_mut()
                .filter(|seat| seat.policy.exploration.background)
            {
                match (msg["type"].as_str(), &self.observation, &self.state) {
                    (
                        Some("start" | "new_piece" | "tm_preview" | "tm_update"),
                        Some((me, opponent)),
                        Some(pos),
                    ) => {
                        seat.prepare(
                            Observation {
                                me: me.clone(),
                                opponent: opponent.clone(),
                                opponent_offset_ms: self.enemy_offset,
                            },
                            pos.garbage,
                            self.observed_meter,
                        );
                    }
                    // A confirmed lock already advanced the explorer. Preserve
                    // it through a two-piece refill following empty Hold.
                    (Some("play" | "new_piece" | "tm_preview"), None, Some(pos))
                        if pos.queue.len() < 6 => {}
                    _ => seat.cancel(),
                }
            }
            #[cfg(target_arch = "wasm32")]
            {
                self.active = None;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(worker) = self.worker.as_ref() {
                if let Some((me, enemy)) = &self.observation {
                    worker.submit(me.clone(), enemy.clone(), self.enemy_offset, self.locks)
                } else {
                    worker.cancel()
                }
            }
        }
        reply
    }

    fn process(&mut self, msg: &Value) -> Option<Value> {
        let reply = match msg["type"].as_str() {
            Some("rules") => {
                self.seven_bag = msg["randomizer"] == "seven_bag";
                json!({"type":"ready"})
            }
            Some("start") => {
                self.suggested_rotations = moves::Rotations::Quarter;
                self.cadence = Self::clock(msg, self.base_cadence);
                self.locks = self.cadence.map_or(0, Cadence::locks);
                self.planner = None;
                let fresh = !self.started && self.locks == 0 && msg.get("tm_lock_index").is_none();
                self.state = Position::start(msg);
                self.started |= self.state.is_some();
                if let Some(seat) = self.configured.as_mut() {
                    let index = msg
                        .get("tm_lock_index")
                        .and(self.cadence)
                        .map(Cadence::locks);
                    seat.restart(self.state.as_ref().map(|p| &p.board), fresh, index);
                }
                if self.seven_bag
                    && msg["randomizer"]["type"] == "seven_bag"
                    && let Some(pos) = self.state.as_mut()
                    && let Some(raw) = msg["randomizer"]["bag_state"].as_array()
                    && let Some(left) = raw.iter().map(piece).collect::<Option<Vec<_>>>()
                {
                    pos.bag = crate::supply::Bag::after_preview(&pos.queue, &left);
                }
                return None;
            }
            Some("stop") => {
                self.planner = None;
                self.state = None;
                return None;
            }
            Some("play") => {
                let rotations = std::mem::take(&mut self.suggested_rotations);
                let matched = self.configured.as_ref().is_some_and(|seat| {
                    self.state
                        .as_ref()
                        .and_then(|p| {
                            decode_with(&msg["move"], &p.board, &p.queue, p.held, rotations)
                        })
                        .is_some_and(|code| seat.matches(&code))
                });
                // Accept the frontend's actual move, even if it wasn't suggested.
                // Fail closed on an invalid move until a fresh start arrives.
                if self
                    .state
                    .as_mut()
                    .and_then(|p| p.play(&msg["move"], rotations))
                    .is_none()
                {
                    self.state = None;
                    if let Some(seat) = self.configured.as_mut() {
                        seat.invalidate();
                    }
                    return None;
                }
                self.locks += 1;
                if let Some(c) = &mut self.cadence {
                    c.advance();
                }
                if let (Some(seat), Some(p)) = (&mut self.configured, &self.state) {
                    seat.confirm(matched, p.board == Board::default(), 0);
                }
                return None;
            }
            Some("new_piece") => {
                if let (Some(pos), Some(p)) = (&mut self.state, piece(&msg["piece"])) {
                    pos.bag.reveal(p);
                    pos.queue.push(p)
                } else {
                    self.state = None;
                }
                return None;
            }
            Some("tm_prepare") => {
                if self.configured.is_none()
                    && self.state.as_ref().is_some_and(|s| s.queue.len() == 6)
                {
                    let _ = self.suggest(&json!({"tm_style":"coach","tm_warm":true}));
                }
                return None;
            }
            Some("suggest") => self
                .suggest(msg)
                .unwrap_or_else(|| json!({"type":"suggestion","moves":[]})),
            _ => return None,
        };

        Some(reply)
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm;

fn run(input: impl BufRead, output: impl Write, weights: crate::Weights) -> io::Result<()> {
    dispatch(
        input,
        output,
        Session {
            weights,
            ..Default::default()
        },
    )
}
fn dispatch(input: impl BufRead, mut output: impl Write, mut session: Session) -> io::Result<()> {
    let hello = info();
    writeln!(output, "{hello}")?;
    output.flush()?;
    for line in input.lines() {
        let msg: Value = serde_json::from_str(&line?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if aotaka_engine::debug::enabled()
            && let Some(kind @ ("rules" | "start" | "play" | "suggest" | "stop" | "quit")) =
                msg["type"].as_str()
        {
            aotaka_engine::debug::event("tbp", json!({"message":kind,"locks":session.locks}));
        }
        if msg["type"] == "quit" {
            break;
        }
        let Some(reply) = session.handle(&msg) else {
            continue;
        };
        writeln!(output, "{reply}")?;
        output.flush()?;
    }
    Ok(())
}

pub(crate) fn serve_configured(
    seat: crate::configured::Seat,
    period: Cadence,
) -> Result<(), String> {
    dispatch(
        io::stdin().lock(),
        io::stdout().lock(),
        Session {
            base_cadence: Some(period),
            configured: Some(seat),
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}

pub fn serve() -> Result<(), String> {
    serve_with_weights(crate::Weights::default())
}
pub fn serve_with_weights(weights: crate::Weights) -> Result<(), String> {
    run(io::stdin().lock(), io::stdout().lock(), weights).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests;

#[cfg(not(target_arch = "wasm32"))]
pub fn serve_at(
    weights: crate::Weights,
    period: impl Into<Cadence>,
    ponder: bool,
    threads: usize,
) -> Result<(), String> {
    let worker = if ponder {
        Some(ponder::Worker::new(weights, threads).map_err(|e| e.to_string())?)
    } else {
        None
    };
    dispatch(
        io::stdin().lock(),
        io::stdout().lock(),
        Session {
            weights,
            base_cadence: Some(period.into()),
            worker,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}
