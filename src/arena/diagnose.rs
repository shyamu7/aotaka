//! Counterfactual defence drill. Freeze the opponent's recorded outgoing
//! packets. It is not a rematch: our alternative sends cannot change P2.
use super::*;
use serde_json::{Value, json};

fn receive(p: &mut Player, now: u32, lines: u8) {
    if lines > 0 {
        p.meter.push(now, lines, p.holes.below(10));
    }
}

fn legal_survivors(p: &Player) -> Result<Vec<String>, String> {
    let mut result = vec![];
    for (tag, swap) in [('P', false), ('S', true)] {
        let piece = p.supply.clone().take(swap);
        for mv in moves::generate(&p.board, piece) {
            let mut copy = p.clone();
            let action = format!("{tag}{}", mv.path);
            copy.lock(p.next, &action)?;
            if !copy.dead {
                result.push(action);
            }
        }
    }
    Ok(result)
}

fn run_suffix(
    start: &Player,
    sends: &[u8],
    style: Style,
    meter: bool,
    width: usize,
) -> Result<Value, String> {
    let mut p = start.clone();
    let mut plan = Planner::new(style, Default::default());
    plan.turns = p.locks as usize;
    plan.width_override = Some(width);
    let mut trace = vec![];
    for &lines in sends {
        let now = p.next;
        let action = plan.choose(p.view(meter), None, None)?;
        p.lock(now, &action)?;
        receive(&mut p, now, lines);
        trace.push(action);
        if p.dead {
            break;
        }
    }
    Ok(
        json!({"alive":!p.dead,"actions":trace,"attack":p.raw-start.raw,"sent":p.sent-start.sent,
        "pending":p.meter.pending(),"switched":plan.switched}),
    )
}

pub fn diagnose(log: &str, width: usize) -> Result<Value, String> {
    if !(1..=256).contains(&width) {
        return Err("束宽应为 1..256".into());
    }
    let report = verify(log, None)?;
    if !report.summary.starts_with("winner=P2 ") {
        return Err("仅接受 P1 正常败局".into());
    }
    let mut events = log.lines();
    let mut head = events.next().unwrap().split_whitespace().skip(1);
    let seed: u64 = head.next().unwrap().parse().unwrap();
    if head.next() != Some("0") {
        return Err("仅支持同步对局".into());
    }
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
    let mut starts = std::collections::VecDeque::new();
    let mut sends = vec![];
    let mut original = vec![];
    for event in events.take_while(|l| !l.starts_with("end ")) {
        let now = players[0].next;
        let mut words = event.split_whitespace().skip(1);
        let a = words.next().unwrap();
        let b = words.next().unwrap();
        if starts.len() == 20 {
            starts.pop_front();
        }
        starts.push_back(players[0].clone());
        let first = players[0].lock(now, a)?.0;
        let second = players[1].lock(now, b)?.0;
        receive(&mut players[0], now, second);
        receive(&mut players[1], now, first);
        sends.push(second);
        original.push(a);
    }
    let survivors = legal_survivors(starts.back().ok_or("缺少末手")?)?;
    let mut windows = vec![];
    for back in [1, 5, 10, 20] {
        if back > starts.len() {
            break;
        }
        let start = &starts[starts.len() - back];
        let suffix = &sends[sends.len() - back..];
        // Replay the actual suffix as a control for packet timing, RNG and hold.
        let mut check = start.clone();
        let actions = &original[original.len() - back..];
        for (&a, &lines) in actions.iter().zip(suffix) {
            let now = check.next;
            check.lock(now, a)?;
            receive(&mut check, now, lines);
        }
        if !check.dead || check.snapshot() != players[0].snapshot() {
            return Err("历史对照重放失败".into());
        }
        windows.push(
            json!({"back":back,"position":start.snapshot(),"original":actions,
            "blind":run_suffix(start,suffix,Style::Full,false,width)?,
            "meter":run_suffix(start,suffix,Style::Full,true,width)?,
            "bag":run_suffix(start,suffix,Style::Bag,true,width)?,
            "rescue":run_suffix(start,suffix,Style::Rescue,true,width)?,
            "tactics":run_suffix(start,suffix,Style::Tactics,true,width)?,
            "coach":run_suffix(start,suffix,Style::Coach,true,width)?}),
        );
    }
    Ok(json!({"seed":seed,"width":width,"last_survivors":survivors,"windows":windows}))
}
