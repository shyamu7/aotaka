//! Browser frames for local duels. The authoritative replay has already
//! supplied both actions. No engine is consulted during frame reconstruction.
use super::*;
use serde_json::{Value, json};

fn snapshot(p: &Player, pending: u32) -> Value {
    let board: String = p.cells.iter().flatten().map(|c| c.unwrap_or('.')).collect();
    json!({"board":board.trim_end_matches('.'), "hold":p.supply.held.map(|v|format!("{v:?}")),
        "queue":p.supply.visible().map(|v|format!("{v:?}")), "attack":p.raw,"sent":p.sent,
        "locks":p.locks, "b2b":p.chain.b2b,"streak":p.chain.streak,"pending":pending})
}

// Each entry is (input, repetitions, kick test, final cells). Keep
// rotations separate, including a flip that changes only the orientation.
type Step = (char, u32, usize, [(u8, u8); 4]);

fn route(
    board: &Board,
    piece: crate::Piece,
    path: &str,
) -> Result<(moves::Landing, Vec<Step>), String> {
    let mut steps: Vec<Step> = Vec::new();
    let landing = moves::replay_traced(board, piece, path, |k, kick, cells| {
        let key = char::from(k);
        if matches!(key, 'D' | 'L' | 'R')
            && let Some(last) = steps.last_mut()
            && last.0 == key
        {
            last.1 += 1;
            last.3 = cells;
        } else {
            steps.push((key, 1, kick, cells));
        }
    })
    .ok_or("无法重放落点")?;
    Ok((landing, steps))
}

/// Produce a verified timeline with physical landing coordinates and block colors.
pub fn watch(log: &str) -> Result<Value, String> {
    use crate::engine::Arena;
    let mut replay = Match::replay(log, None)?;
    let (seed, clock) = Clock::parse(log.lines().next().ok_or("缺失回放头")?)?;
    let p1 = clock.periods[0];
    let period = (clock.synchronous() && !p1.fractional()).then_some(p1.rounded());
    let mut times = vec![0];
    let mut frames = vec![json!(replay.players().each_ref().map(|p| snapshot(p, 0)))];
    loop {
        // Only the animation needs pre-lock poses. Settlements and packets
        // always come from the referee, including both sides of a tied tick.
        let before = replay.players().clone();
        let Some(Event::Locks {
            time_ms: now,
            actions: inputs,
            outcomes,
        }) = replay.step()?
        else {
            break;
        };
        times.push(now);
        let players = replay.players();
        let mut actions = Vec::new();
        for (i, p) in before.iter().enumerate() {
            let Some(input) = &inputs[i] else {
                actions.push(Value::Null);
                continue;
            };
            let event = &outcomes[i];
            let piece = event.piece.ok_or("落块记录缺失")?;
            let action = input.command();
            let (mv, steps) = route(&p.board, piece, &input.path)?;
            let quarter = moves::quarter_match(&mv, &p.board, piece);
            let (dig, ren) = review::rotations::essential(
                p,
                &action,
                &mv.cells,
                clock.half_turns & (1 << i) != 0,
            );
            let b2b = p.chain.b2b;
            // Cancelled rows have already left the queue. Only the
            // remaining mature rows were held back by this clear.
            let blocked = players[i].meter.due(now);
            actions.push(
                json!({"action":action,"piece":format!("{piece:?}"),"cells":mv.cells,"steps":steps,
                "requires_180":!quarter.same_result,"quarter_same_cells":quarter.same_cells,
                "dig_needs":dig,"ren_needs":ren,
                "spin":format!("{:?}",mv.spin),"lines":event.lines,"pc":event.pc,
                "attack":event.raw,"bonus":event.b2b_bonus,"sent":event.sent,
                "rise":event.rise,"dug":event.dug,"blocked":blocked,"broke_b2b":b2b && !players[i].chain.b2b}),
            );
        }
        let frame: Vec<_> = players
            .iter()
            .zip(actions)
            .map(|(p, m)| {
                let mut v = snapshot(p, p.meter.pending());
                v["move"] = m;
                v
            })
            .collect();
        frames.push(json!(frame));
    }
    let report = replay.result().ok_or("回放未结束")?;
    Ok(
        json!({"period":period,"phase_ms":clock.phase,"periods":clock.periods_ms(),"times":times,"seed":seed.to_string(),"version":env!("CARGO_PKG_VERSION"),"frames":frames,"half_turns":clock.half_turns,
        "result":report.summary.split_whitespace().next().unwrap().trim_start_matches("winner="),
        "forfeit":report.summary.contains("forfeit")}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pose_trace_keeps_the_stationary_half_turn_before_a_kick() {
        let board = Board([1023, 527, 240, 255, 255, 1023, 1023, 255, 255, 255]);
        let (landed, steps) = route(&board, crate::Piece::I, "ADDDDDDDDDDAFCH").unwrap();
        let sequence = steps.iter().map(|s| (s.0, s.1, s.2)).collect::<Vec<_>>();
        assert_eq!(
            sequence,
            [
                ('B', 1, 0),
                ('A', 1, 1),
                ('D', 10, 0),
                ('A', 1, 4),
                ('F', 1, 2),
                ('C', 1, 4),
                ('H', 1, 0)
            ]
        );
        assert_eq!(steps[3].3, steps[4].3);
        assert_eq!(steps[6].3, landed.cells);
        for step in &steps {
            assert!(
                step.3
                    .iter()
                    .all(|&(x, y)| !board.occupied(x as usize, y as usize))
            );
        }
    }
    #[test]
    fn frames_match_scoring_and_reject_invalid_replays() {
        let report = battle(17, 0).unwrap();
        let data = watch(&report.log).unwrap();
        let labels = single_windows(&report.log).unwrap();
        let frames = data["frames"].as_array().unwrap();
        assert_eq!(frames.len() + 1, report.log.lines().count());
        for i in 0..2 {
            assert_eq!(frames[0][i]["board"], "");
            let (mut total, mut rise) = (0, 0);
            for f in &frames[1..] {
                total += f[i]["move"]["attack"].as_u64().unwrap();
                rise += f[i]["move"]["rise"].as_u64().unwrap();
                assert_eq!(total, f[i]["attack"]);
                let cancelled = total - f[i]["sent"].as_u64().unwrap();
                let pending = f[i]["pending"].as_u64().unwrap();
                assert_eq!(cancelled + rise + pending, f[1 - i]["sent"]);
            }
            for single in labels["sides"][i]["events"].as_array().unwrap() {
                let k = single["turn"].as_u64().unwrap() as usize;
                let m = &frames[k][i]["move"];
                assert_eq!(m["piece"], single["piece"]);
                assert_eq!(m["dug"], single["dug"]);
                assert_eq!(m["blocked"], single["blocked"]);
                if single["dry"] == true {
                    assert_eq!(m["broke_b2b"], single["b2b"]);
                }
            }
        }
        assert!(watch(&report.log.replace("500 ", "501 ")).is_err());
    }
}
