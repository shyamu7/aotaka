//! Apply the same visible-queue constraint to each recorded sequence.
//! Compare openings without importing opponent attacks or inferring intent.
use serde_json::{Value, json};
use std::io::{self, BufRead};
use tetrisbot::{
    Piece::*,
    games::tetrio::planner::{Policy, Position, Search},
};

fn main() -> Result<(), String> {
    let cfg = Search {
        policy: match std::env::args().nth(1).as_deref() {
            None | Some("tactical") => Policy::Tactical,
            Some("triple") => Policy::Triple,
            _ => return Err("expected tactical or triple".into()),
        },
        ..Search::default()
    };
    for line in io::stdin().lock().lines() {
        let input: Value =
            serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let bag = input["bag"].as_str().ok_or("missing bag")?;
        let queue = bag
            .bytes()
            .map(|b| {
                b"iotszjl"
                    .iter()
                    .position(|&c| c == b)
                    .map(|i| [I, O, T, S, Z, J, L][i])
                    .ok_or("invalid piece")
            })
            .collect::<Result<Vec<_>, _>>()?;
        if queue.len() < 27 {
            return Err("need 27 pieces".into());
        }
        let mut pos = Position::default();
        let mut cursor = 0;
        let mut locks = Vec::new();
        for _ in 0..21 {
            let visible = &queue[cursor..cursor + 6];
            let plan = pos.plan(visible, cfg).ok_or("no plan")?;
            let turn = &plan.turns[0];
            let t = pos
                .play_path(visible, turn.hold, &turn.landing.path, cfg)
                .ok_or("invalid path")?;
            if t != *turn {
                return Err("plan/replay mismatch".into());
            }
            cursor += t.consumed;
            locks.push(
                json!({"piece":format!("{:?}",t.piece),"hold":t.hold,"path":t.landing.path,
                "lines":t.landing.lock.lines,"spin":format!("{:?}",t.landing.lock.spin()),
                "sent":t.outcome.sent,"board":pos.field.board.0}),
            );
        }
        println!(
            "{}",
            json!({"file":input["file"],"round":input["round"],"locks":locks})
        );
    }
    Ok(())
}
