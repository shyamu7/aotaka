//! Tetris Bot Protocol MVP, plus optional move_info.
//! https://github.com/tetris-bot-protocol/tbp-spec/tree/main/text
use crate::{Board, Piece, Spin, moves, rules::Chain, search};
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

    fn suggestion(&self, weights: crate::Weights) -> Option<Value> {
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
            0,
            search::Config {
                weights,
                ..Default::default()
            },
        )?;
        let p = match choice.action.as_bytes().first()? {
            b'P' => current,
            b'S' => self.held.or_else(|| self.queue.get(1).copied())?,
            _ => return None,
        };
        let mv = moves::replay(&self.board, p, &choice.action[1..])?;
        Some(
            json!({"type":"suggestion","moves":[encode(p,&mv)],"move_info":{"nodes":choice.nodes,"depth":choice.depth}}),
        )
    }
}

fn info() -> Value {
    json!({"type":"info","name":"Tetrisbot","version":env!("CARGO_PKG_VERSION"),
        "author":"Tetrisbot contributors","features":["move_info","randomizer"]})
}

#[derive(Default)]
struct Session {
    weights: crate::Weights,
    state: Option<Position>,
    seven_bag: bool,
}
impl Session {
    fn handle(&mut self, msg: &Value) -> Option<Value> {
        let reply = match msg["type"].as_str() {
            Some("rules") => {
                self.seven_bag = msg["randomizer"] == "seven_bag";
                json!({"type":"ready"})
            }
            Some("start") => {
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
                self.state = None;
                return None;
            }
            Some("play") => {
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
            Some("suggest") => self
                .state
                .as_ref()
                .and_then(|p| p.suggestion(self.weights))
                .unwrap_or_else(|| json!({"type":"suggestion","moves":[]})),
            _ => return None,
        };

        Some(reply)
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm;

fn run(input: impl BufRead, mut output: impl Write, weights: crate::Weights) -> io::Result<()> {
    let mut session = Session {
        weights,
        ..Default::default()
    };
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
