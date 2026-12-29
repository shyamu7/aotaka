//! Offline audit of observed S2 locks. See docs/tetrio-s2-allspin.md.
//! Reads one side of a round per line on stdin. No unseen queue or opponent.
//! The observed lock frame fixes the multiplier for hypothetical raw attacks.
//! Candidate paths use local unpaced handling, not the player's input settings.
//! With --plans PPS, compare local searches from the previous placement.
#[path = "s2_terrain/lookahead.rs"]
mod lookahead;
use serde_json::{Value, json};
use std::io::{self, BufRead};
use tetrisbot::{
    Board, Piece, Spin,
    games::tetrio::{
        Duel, Lock, Rotation,
        movement::{Field, physics::Handling},
        planner::Pace,
    },
};

fn piece(s: &str) -> Piece {
    match s {
        "I" => Piece::I,
        "O" => Piece::O,
        "T" => Piece::T,
        "S" => Piece::S,
        "Z" => Piece::Z,
        "J" => Piece::J,
        "L" => Piece::L,
        _ => panic!("invalid piece {s:?}"),
    }
}

fn field(rows: &Value) -> Field {
    let rows = rows.as_array().unwrap();
    assert!(rows.len() <= 40);
    let mut board = Board::default();
    let mut garbage = 0;
    for (y, row) in rows.iter().enumerate() {
        let row = row.as_str().unwrap();
        assert_eq!(row.len(), 10);
        for (x, c) in row.bytes().enumerate() {
            assert!(b".#IOTSZJL".contains(&c));
            if c != b'.' {
                board.0[x] |= 1 << y;
            }
            if c == b'#' {
                garbage |= 1 << y;
            }
        }
    }
    Field { board, garbage }
}

fn observed(m: &Value, p: Piece) -> Lock {
    let spin = match m["spin"].as_str().unwrap() {
        "normal" => Spin::Full,
        "mini" => Spin::Mini,
        "none" => Spin::None,
        x => panic!("invalid spin {x}"),
    };
    Lock {
        lines: m["lines"].as_u64().unwrap().try_into().unwrap(),
        garbage_lines: m["dig"].as_u64().unwrap().try_into().unwrap(),
        perfect_clear: m["pc"].as_bool().unwrap(),
        rotation: (spin != Spin::None).then_some(Rotation {
            piece: p,
            immobile: spin == Spin::Mini,
            t_spin: if p == Piece::T { spin } else { Spin::None },
        }),
    }
}

fn audit(round: &Value, plans: Option<Pace>) {
    let mut judge = Duel::default();
    let mut clutch = false;
    let moves = round["locks"].as_array().unwrap();
    let mut previous = None;
    for (i, m) in moves.iter().enumerate() {
        let chosen = piece(m["piece"].as_str().unwrap());
        let lock = observed(m, chosen);
        let start = u32::try_from(m["frame"].as_u64().unwrap()).unwrap();
        let frame = u32::try_from(m["fr"].as_u64().unwrap()).unwrap();
        let before = judge.clone();
        let out = judge.step(frame, [Some(lock), None]).unwrap()[0]
            .take()
            .unwrap();
        // Without the opponent's incoming packets we cannot check sends here.
        let equal = m["raw"] == json!(out.raw)
            && m["released"] == out.released
            && m["btb"] == out.b2b.map_or(-1_i64, i64::from)
            && m["ren"] == out.combo.map_or(-1_i64, i64::from);
        let mut cells: [(u8, u8); 4] = serde_json::from_value(m["cells"].clone()).unwrap();
        cells.sort_unstable();
        let b = field(&m["board"]);
        let visible = m["visible"].as_str().unwrap();
        let held = m["held"].as_str().unwrap_or(&visible[1..2]);
        let mut witness = None;
        let mut options = Vec::new();
        for (hold, name) in [(false, &visible[..1]), (true, held)] {
            let p = piece(name);
            let moves = b.timed_moves(p, Handling::default(), start + u32::from(hold), clutch, 48);
            for a in moves {
                let mut result = a.cells;
                result.sort_unstable();
                if m["swap"] == hold
                    && p == chosen
                    && result == cells
                    && a.lock.lines == lock.lines
                    && a.lock.garbage_lines == lock.garbage_lines
                    && a.lock.perfect_clear == lock.perfect_clear
                    && a.lock.spin() == lock.spin()
                {
                    witness = Some(a.path.clone());
                }
                if a.lock.lines == 0 || a.lock.spin() == Spin::None {
                    continue;
                }
                let alt = before.clone().step(frame, [Some(a.lock), None]).unwrap()[0]
                    .take()
                    .unwrap();
                let holes: u32 = a
                    .after
                    .board
                    .0
                    .into_iter()
                    .map(|n| 64 - n.leading_zeros() - n.count_ones())
                    .sum();
                options.push(json!({
                    "piece": name,"hold":hold,"lines":a.lock.lines,"dig":a.lock.garbage_lines,
                    "spin": if a.lock.spin() == Spin::Full {"normal"} else {"mini"},
                    "pc":a.lock.perfect_clear,"key":a.rotation_input.map(|x|x.0),
                    "cells":result,"path":a.path,"raw":alt.raw,"holes":holes,
                }));
            }
        }
        let mut record = json!({
                "who":round["who"],"file":round["file"],"round":round["round"],"ply":m["ply"],
                "equal":equal,"witness":witness,"options":options,
        });
        if let Some(value) = previous.take() {
            record["plans"] = value;
        }
        previous = plans.and_then(|pace| lookahead::compare(&moves[i..], &before, clutch, pace));
        println!("{record}");
        clutch = lock.lines > 0;
    }
}
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let plans = match args.as_slice() {
        [] => None,
        [flag, pps] if flag == "--plans" => Some(pps.parse::<Pace>().unwrap()),
        _ => panic!("usage: s2_terrain [--plans PPS] < rounds.jsonl"),
    };
    for line in io::stdin().lock().lines() {
        let round: Value = serde_json::from_str(&line.unwrap()).unwrap();
        audit(&round, plans);
    }
}
