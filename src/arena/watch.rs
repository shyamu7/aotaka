//! Browser frames for synchronous duels. The authoritative replay has already
//! supplied both actions. No engine is consulted during frame reconstruction.
use super::*;
use serde_json::{Value, json};

fn snapshot(p: &Player, pending: u32) -> Value {
    let board: String = p.cells.iter().flatten().map(|c| c.unwrap_or('.')).collect();
    json!({"board":board.trim_end_matches('.'), "hold":p.supply.held.map(|v|format!("{v:?}")),
        "queue":p.supply.visible().map(|v|format!("{v:?}")), "attack":p.raw,"sent":p.sent,
        "locks":p.locks, "b2b":p.chain.b2b,"streak":p.chain.streak,"pending":pending})
}

/// Produce a verified timeline with physical landing coordinates and block colors.
pub fn watch(log: &str) -> Result<Value, String> {
    let report = verify(log, None)?;
    let mut events = report.log.lines();
    let header = events
        .next()
        .ok_or("缺失回放头")?
        .split_whitespace()
        .collect::<Vec<_>>();
    if header[2] != "0" {
        return Err("观战仅支持同步对战".into());
    }
    let seed: u64 = header[1].parse().map_err(|_| "种子无效")?;
    let period = log
        .lines()
        .next()
        .unwrap()
        .split_whitespace()
        .nth(3)
        .map_or(PERIOD, |v| v.parse().unwrap());
    let mut players = [
        Player::new(seed, 0, period),
        Player::new(seed ^ 0xd1b54a32d192ed03, 0, period),
    ];
    let mut frames = vec![json!([snapshot(&players[0], 0), snapshot(&players[1], 0)])];
    for event in events {
        if event.starts_with("end ") {
            break;
        }
        let mut parts = event.split_whitespace();
        let now = parts.next().unwrap().parse().unwrap();
        if event.contains(" forfeit ") {
            break;
        }
        let mut outgoing = [0; 2];
        let mut actions = Vec::new();
        for (i, p) in players.iter_mut().enumerate() {
            let action = parts.next().unwrap();
            let piece = p.supply.clone().take(action.starts_with('S'));
            let mv = moves::replay(&p.board, piece, &action[1..]).ok_or("无法重放落点")?;
            let mut board = p.board;
            let lines = board.lock(&mv);
            let mut chain = p.chain;
            let atk = chain.score(lines, mv.spin, board == Board::default());
            let (sent, _) = p.lock(now, action)?;
            outgoing[i] = sent;
            actions.push(json!({"piece":format!("{piece:?}"),"cells":mv.cells,
                "spin":format!("{:?}",mv.spin),"lines":lines,"pc":atk.pc,
                "attack":atk.total(),"bonus":atk.chain,"sent":sent}));
        }
        for (i, p) in players.iter_mut().enumerate() {
            if outgoing[1 - i] > 0 {
                p.meter.push(now, outgoing[1 - i], p.holes.below(10));
            }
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
    Ok(
        json!({"period":period,"seed":seed.to_string(),"version":env!("CARGO_PKG_VERSION"),"frames":frames,
        "result":report.summary.split_whitespace().next().unwrap().trim_start_matches("winner="),
        "forfeit":report.summary.contains("forfeit")}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frames_match_scoring_and_reject_invalid_replays() {
        let report = battle(17, 0).unwrap();
        let data = watch(&report.log).unwrap();
        let frames = data["frames"].as_array().unwrap();
        assert_eq!(frames.len() + 1, report.log.lines().count());
        for i in 0..2 {
            assert_eq!(frames[0][i]["board"], "");
            let mut total = 0;
            for f in &frames[1..] {
                total += f[i]["move"]["attack"].as_u64().unwrap();
                assert_eq!(total, f[i]["attack"]);
            }
        }
        assert!(watch(&report.log.replace("500 ", "501 ")).is_err());
    }
}
