//! Counterfactual defence drill. Freeze the opponent's recorded outgoing
//! packets. It is not a rematch: our alternative sends cannot change P2.
use super::*;
use serde_json::{Value, json};

fn receive(p: &mut Player, now: u32, lines: u8) {
    if lines > 0 {
        p.meter.push(now, lines, p.holes.below(10));
    }
}

fn legal_survivors(p: &Player, rotations: moves::Rotations) -> Result<Vec<String>, String> {
    Ok(surviving_locks(p, rotations)?
        .into_iter()
        .map(|(path, _)| path)
        .collect())
}

/// One lock only. The actual pending holes are known to the replay judge,
/// never to a planner. Include both empty and occupied Hold.
pub(super) fn surviving_locks(
    p: &Player,
    rotations: moves::Rotations,
) -> Result<Vec<(String, Lock)>, String> {
    let mut result = vec![];
    for (tag, swap) in [('P', false), ('S', true)] {
        let piece = p.supply.clone().take(swap);
        for mv in rotations.generate(&p.board, piece) {
            let mut copy = p.clone();
            let action = format!("{tag}{}", mv.path);
            let lock = copy.lock(p.next, &action)?;
            if !copy.dead {
                result.push((action, lock));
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
    let (seed, clock, events) = review::synchronized(log)?;
    if !log
        .lines()
        .last()
        .is_some_and(|end| end.starts_with("end winner=P2 "))
    {
        return Err("仅接受 P1 正常败局".into());
    }
    let mut players = clock.players(seed)?;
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
        let first = players[0].lock(now, a)?.sent;
        let second = players[1].lock(now, b)?.sent;
        receive(&mut players[0], now, second);
        receive(&mut players[1], now, first);
        sends.push(second);
        original.push(a);
    }
    let survivors = legal_survivors(starts.back().ok_or("缺少末手")?, clock.rotations(0))?;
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
        if !check.dead || check.snapshot(false) != players[0].snapshot(false) {
            return Err("历史对照重放失败".into());
        }
        windows.push(
            json!({"back":back,"position":start.snapshot(false),"original":actions,
            "blind":run_suffix(start,suffix,Style::Full,false,width)?,
            "meter":run_suffix(start,suffix,Style::Full,true,width)?,
            "bag":run_suffix(start,suffix,Style::Bag,true,width)?,
            "rescue":run_suffix(start,suffix,Style::Rescue,true,width)?,
            "tactics":run_suffix(start,suffix,Style::Tactics,true,width)?,
            "power":run_suffix(start,suffix,Style::Power,true,width)?,
            "spin":run_suffix(start,suffix,Style::Spin,true,width)?,
            "coach":run_suffix(start,suffix,Style::Coach,true,width)?}),
        );
    }
    Ok(
        json!({"seed":seed,"half_turns":clock.half_turns,"width":width,"last_survivors":survivors,"windows":windows}),
    )
}

#[test]
fn a_flip_can_be_the_only_way_to_hold_back_an_overflow() {
    let mut p = review::tests::roofed_j();
    for hole in 0..4 {
        p.meter.push(p.next - 500, 8, hole);
    }
    assert!(
        legal_survivors(&p, moves::Rotations::Quarter)
            .unwrap()
            .is_empty()
    );
    let paths = legal_survivors(&p, moves::Rotations::Jstris180).unwrap();
    assert_eq!(paths, ["SLLDDDDDDDDDDDDDDRFH"]);
}
