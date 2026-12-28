//! Tetris Bot Protocol MVP, plus optional move_info.
//! https://github.com/tetris-bot-protocol/tbp-spec/tree/main/text
use crate::{Board, Piece, Spin, moves, rules::Chain, search};
use search::live::{Planner, Style, View};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};

const ORIENTATIONS: [&str; 4] = ["north", "east", "south", "west"];

fn piece(v: &Value) -> Option<Piece> {
    Some(match v.as_str()? {
        "I" => Piece::I,
        "O" => Piece::O,
        "T" => Piece::T,
        "L" => Piece::L,
        "J" => Piece::J,
        "S" => Piece::S,
        "Z" => Piece::Z,
        _ => return None,
    })
}

// TBP rotates about a mino even for I and O. Our move generator uses the
// half-cell SRS pivot internally. Compare physical cells, not pivot locations.
fn offsets(p: Piece, orientation: usize) -> [(i8, i8); 4] {
    let mut cells = moves::north_cells(p);
    for _ in 0..orientation {
        cells = cells.map(|(x, y)| (y, -x));
    }
    cells.sort_unstable();
    cells
}

pub(crate) fn encode(p: Piece, mv: &moves::Landing) -> Value {
    let r = mv.path.bytes().fold(0, |r, k| match k {
        b'C' => (r + 1) % 4,
        b'A' => (r + 3) % 4,
        _ => r,
    });
    let (dx, dy) = offsets(p, r)[0];
    // Translation preserves the lexicographically smallest cell.
    let &(x, y) = mv.cells.iter().min().unwrap();
    let spin = match mv.spin {
        Spin::None => "none",
        Spin::Mini => "mini",
        Spin::Full => "full",
    };
    json!({"location":{"type":format!("{p:?}"),"orientation":ORIENTATIONS[r],
           "x":x as i8-dx,"y":y as i8-dy},"spin":spin})
}

fn legal_move(
    v: &Value,
    board: &Board,
    queue: &[Piece],
    held: Option<Piece>,
) -> Option<(bool, moves::Landing)> {
    let loc = &v["location"];
    let p = piece(&loc["type"])?;
    let current = *queue.first()?;
    let swap = p != current;
    if !moves::can_spawn(board, current)
        || (swap && Some(p) != held.or_else(|| queue.get(1).copied()))
    {
        return None;
    }
    let x = loc["x"].as_u64()?;
    let y = loc["y"].as_u64()?;
    if x >= 10 || y >= 40 {
        return None;
    }
    let orientation = loc["orientation"].as_str()?;
    let r = ORIENTATIONS.iter().position(|&s| s == orientation)?;
    let cells = offsets(p, r).map(|(dx, dy)| ((x as i8 + dx) as u8, (y as i8 + dy) as u8));
    let spin = match v["spin"].as_str()? {
        "none" => Spin::None,
        "mini" => Spin::Mini,
        "full" => Spin::Full,
        _ => return None,
    };
    let mv = moves::generate(board, p)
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
    let (swap, mv) = legal_move(v, board, queue, held)?;
    Some(format!("{}{}", if swap { 'S' } else { 'P' }, mv.path))
}

struct Position {
    board: Board,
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
        for (y, row) in rows.iter().enumerate() {
            let row = row.as_array()?;
            // Between pieces no completed rows remain.
            if row.len() != 10 || !row.iter().any(Value::is_null) {
                return None;
            }
            for (x, c) in row.iter().enumerate() {
                if !c.is_null() {
                    if c != "G" {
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
            queue,
            held,
            chain,
            bag: Default::default(),
        })
    }

    fn play(&mut self, v: &Value) -> Option<()> {
        let (swap, mv) = legal_move(v, &self.board, &self.queue, self.held)?;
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
        Some(
            json!({"type":"suggestion","moves":[encode(p,&mv)],"move_info":{"nodes":nodes,"depth":depth}}),
        )
    }
}

fn info() -> Value {
    json!({"type":"info","name":"Tetrisbot","version":env!("CARGO_PKG_VERSION"),
        "author":"Tetrisbot contributors","features":["move_info","randomizer"]})
}

#[cfg(not(target_arch = "wasm32"))]
mod ponder;

#[derive(Default)]
struct Session {
    period: Option<u32>,
    base_period: Option<u32>,
    observation: Option<(View, Option<View>)>,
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
impl Session {
    fn view(pos: &Position, msg: &Value, period: u32) -> Option<View> {
        let queue = pos.queue.as_slice().try_into().ok()?;
        let due = msg["tm_due"].as_u64().unwrap_or(0).min(40) as u32;
        let packets = msg["tm_packets"]
            .as_array()
            .filter(|a| a.len() <= 40)
            .and_then(|a| {
                a.iter()
                    .map(|v| u8::try_from(v.as_u64()?).ok().filter(|n| *n > 0))
                    .collect::<Option<Vec<_>>>()
            })
            .filter(|a| a.iter().map(|&n| n as u32).sum::<u32>() == due)
            .unwrap_or_else(|| if due == 0 { vec![] } else { vec![due as u8] });
        let mut delayed = Vec::new();
        if let Some(list) = msg["tm_delayed"].as_array() {
            for item in list.iter().take(40) {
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
            queue,
            held: pos.held,
            chain: pos.chain,
            bag: pos.bag,
            packets,
            period,
            delayed,
        })
    }

    fn views(&self, msg: &Value) -> Option<(View, Option<View>)> {
        let period = self.period.unwrap_or(500);
        let me = Self::view(self.state.as_ref()?, msg, period)?;
        let enemy_period = msg["tm_enemy"]["tm_period_ms"]
            .as_u64()
            .filter(|v| (1..=180000).contains(v))
            .map_or(period, |v| v as u32);
        let enemy = Position::start(&msg["tm_enemy"])
            .and_then(|p| Self::view(&p, &msg["tm_enemy"], enemy_period));
        Some((me, enemy))
    }

    fn suggest(&mut self, msg: &Value) -> Option<Value> {
        let pos = self.state.as_ref()?;
        let fresh = ["tm_due", "tm_packets", "tm_delayed", "tm_enemy"]
            .iter()
            .any(|&k| msg.get(k).is_some());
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
        let style = match msg["tm_style"].as_str() {
            Some("bag") => Style::Bag,
            Some("pc") => Style::Pc,
            Some("tempo") => Style::Tempo,
            Some("coach") => Style::Coach,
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
        let views = if fresh {
            self.views(msg)
        } else {
            self.observation.clone()
        };
        let Some((view, enemy)) = views else {
            return pos.suggestion(self.weights, due);
        };
        let current = view.queue[0];
        if self.planner.as_ref().is_none_or(|(old, _)| *old != style) {
            self.planner = Some((style, Planner::new(style, self.weights)));
        }
        let (_, planner) = self.planner.as_mut()?;
        // Repeated suggestions without play must not advance the book.
        planner.turns = self.locks;
        if style == Style::Coach {
            planner.coach.warm = msg["tm_warm"] == true;
        }
        let action = planner.choose(view, enemy, None).ok()?;
        let mut reply = pos.encode_choice(current, &action, planner.info.0, planner.info.1)?;
        if style == Style::Coach {
            reply["move_info"]["coach"] = planner.coach.report.clone();
            reply["move_info"]["forecast"] = json!(planner.last_threat);
        }
        if matches!(
            style,
            Style::Tactics | Style::App | Style::Power | Style::Chain
        ) {
            reply["move_info"]["forecast"] = json!(planner.last_threat);
            reply["move_info"]["tactics"] = planner.route.report();
            if style == Style::Chain {
                reply["move_info"]["chain"] = json!(true);
            }
            if style == Style::Power {
                reply["move_info"]["power"] = json!(true);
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

    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let reply = self.process(msg);
        if matches!(
            msg["type"].as_str(),
            Some("start" | "new_piece" | "play" | "tm_update" | "stop" | "quit" | "rules")
        ) {
            self.observation = if matches!(msg["type"].as_str(), Some("stop" | "quit" | "rules")) {
                None
            } else {
                self.views(msg)
            };
            #[cfg(target_arch = "wasm32")]
            {
                self.active = None;
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(worker) = self.worker.as_ref() {
                if let Some((me, enemy)) = &self.observation {
                    worker.submit(me.clone(), enemy.clone(), self.locks)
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
                self.period = self.base_period;
                if let Some(ms @ 1..=180000) = msg["tm_period_ms"].as_u64() {
                    self.period = Some(ms as u32);
                }
                self.locks = 0;
                self.planner = None;
                self.state = Position::start(msg);
                if self.seven_bag
                    && msg["randomizer"]["type"] == "seven_bag"
                    && let Some(pos) = self.state.as_mut()
                    && let Some(raw) = msg["randomizer"]["bag_state"].as_array()
                    && let Some(left) = raw.iter().map(piece).collect::<Option<Vec<_>>>()
                {
                    pos.bag = crate::supply::Bag::remaining(&left);
                }
                return None;
            }
            Some("stop") => {
                self.planner = None;
                self.state = None;
                return None;
            }
            Some("play") => {
                self.locks += 1;
                // Accept the frontend's actual move, even if it wasn't suggested.
                // Fail closed on an invalid move until a fresh start arrives.
                if self
                    .state
                    .as_mut()
                    .and_then(|p| p.play(&msg["move"]))
                    .is_none()
                {
                    self.state = None;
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
                if self.state.as_ref().is_some_and(|s| s.queue.len() == 6) {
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
    period: u32,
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
            base_period: Some(period),
            worker,
            ..Default::default()
        },
    )
    .map_err(|e| e.to_string())
}
