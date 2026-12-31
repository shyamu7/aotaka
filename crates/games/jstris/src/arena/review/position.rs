//! Export a single public TBP start, or judge an independently obtained
//! suggestion. Sending a position never discloses the recorded action.
use super::*;
use crate::{opponent, tbp};

fn question(p: &Player) -> Result<Value, String> {
    opponent::start_message(
        p.supply.visible(),
        p.supply.held,
        p.supply.bag,
        p.chain,
        &p.cells,
    )
}

fn outcome(p: &Player, action: &str) -> Result<Value, String> {
    let mut after = p.clone();
    let lock = after.lock(p.next, action)?;
    Ok(
        json!({"action":action, "first":first_lock(&lock), "dead":after.dead,
        "height":height(&after.board), "hold":after.supply.held.map(|v|format!("{v:?}"))}),
    )
}

// Offline upper bound only. Stop at three further locks, retaining actual
// same-tick packets but never assuming any later opponent attacks.
fn reach(p: &Player, choices: &[(String, Lock)], depth: u8) -> Result<u8, String> {
    let mut best = 0;
    for (action, _) in choices {
        if depth == 1 {
            return Ok(1);
        }
        let mut next = p.clone();
        next.lock(p.next, action)?;
        let options = diagnose::surviving_locks(&next, next.rotations)?;
        best = best.max(1 + reach(&next, &options, depth - 1)?);
        if best == depth {
            break;
        }
    }
    Ok(best)
}

fn followup(p: &Player, label: &mut Value) -> Result<u8, String> {
    let survivors = if p.dead {
        vec![]
    } else {
        diagnose::surviving_locks(p, p.rotations)?
    };
    let horizon = reach(p, &survivors, 3)?;
    label["next_survivors"] = json!(survivors.len());
    label["next_clears"] = json!(survivors.iter().filter(|(_, lock)| lock.lines > 0).count());
    label["survival_cap3"] = json!(horizon);
    Ok(if p.dead { 0 } else { horizon + 1 })
}

fn grade(p: &Player, recorded: &str, reply: &Value) -> Result<Value, String> {
    if reply["type"] != "suggestion" {
        return Err("需要 TBP suggestion".into());
    }
    let choices = reply["moves"].as_array().ok_or("建议缺少 moves 数组")?;
    let q = p.supply.visible();
    let mut result =
        json!({"recorded":outcome(p, recorded)?, "count":choices.len(), "accepted":null});
    for (index, mv) in choices.iter().enumerate() {
        if let Some(action) = tbp::decode_with(mv, &p.board, &q, p.supply.held, p.rotations) {
            // Match the first executable suggestion, even if it tops out.
            let mut scored = outcome(p, &action)?;
            scored["rank"] = json!(index + 1);
            scored["same"] = json!(rotations::same_placement(p, recorded, &action));
            scored["same_location_as_first"] = json!(mv["location"] == choices[0]["location"]);
            scored["needs_half"] = json!(
                action.contains('F') && tbp::decode(mv, &p.board, &q, p.supply.held).is_none()
            );
            result["accepted"] = scored;
            break;
        }
    }
    Ok(result)
}

fn audit(pair: &[Player; 2], i: usize, actions: [&str; 2], reply: &Value) -> Result<Value, String> {
    let me = &pair[i];
    let evaluate = |action: &str, label: &mut Value| {
        let mut branch = pair.clone();
        let mut inputs = actions;
        inputs[i] = action;
        advance(&mut branch, me.next, inputs)?;
        followup(&branch[i], label)
    };
    let mut labels = grade(me, actions[i], reply)?;
    let mut best = evaluate(actions[i], &mut labels["recorded"])?;
    if let Some(action) = labels["accepted"]["action"].as_str().map(str::to_owned) {
        evaluate(&action, &mut labels["accepted"])?;
    }
    // Only enumerate alternative first moves if the recorded line falls short.
    if best < 4 {
        for (action, _) in diagnose::surviving_locks(me, me.rotations)? {
            let mut candidate = json!({});
            let span = evaluate(&action, &mut candidate)?;
            if span > best {
                best = span;
                labels["escape"] = json!(action);
            }
            if best == 4 {
                break;
            }
        }
    }
    labels["best_survival_cap4"] = json!(best);
    Ok(labels)
}

/// Without a reply this returns only a standard TBP start. With a reply
/// this returns post-hoc labels. The referee never starts another process.
pub fn tbp_position(
    log: &str,
    seat: usize,
    turn: u32,
    reply: Option<&Value>,
) -> Result<Value, String> {
    if !(1..=2).contains(&seat) || turn == 0 {
        return Err("席位只能为 1 或 2，手数从 1 开始".into());
    }
    let i = seat - 1;
    let (seed, clock, events) = recorded(log)?;
    let mut pair = clock.players(seed)?;
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let now = pair[0].next.min(pair[1].next);
        let actions = recorded_actions(line);
        let me = &pair[i];
        if me.next == now && me.locks + 1 == turn {
            return match reply {
                Some(r) => audit(&pair, i, actions, r),
                None => question(me),
            };
        }
        advance(&mut pair, now, actions)?;
    }
    Err("指定落块超出对局".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Piece;

    #[test]
    fn exported_start_is_public_and_seat_relative() {
        let rates = [
            Cadence::from_pps(3.25).unwrap(),
            Cadence::from_pps(1.875).unwrap(),
        ];
        let log = battle_with_clock(42, rates, 75).unwrap().log;
        let frames = watch(&log).unwrap()["frames"].as_array().unwrap().clone();
        for i in 0..2 {
            let public = tbp_position(&log, i + 1, 5, None).unwrap();
            let w = frames
                .windows(2)
                .find(|w| w[1][i]["locks"] == 5 && w[1][i]["move"].is_object())
                .unwrap();
            let before = &w[0][i];
            assert_eq!(public.as_object().unwrap().len(), 7);
            assert_eq!(public["type"], "start");
            assert_eq!(public["queue"], before["queue"]);
            assert_eq!(public["hold"], before["hold"]);
            assert_eq!(public["combo"], before["streak"]);
            assert_eq!(public["back_to_back"], before["b2b"]);
            assert_eq!(public["randomizer"]["type"], "seven_bag");
            assert_eq!(public["randomizer"].as_object().unwrap().len(), 2);
            let rows: Vec<Vec<Option<char>>> =
                serde_json::from_value(public["board"].clone()).unwrap();
            assert_eq!(rows.len(), 40);
            let cells: String = rows
                .into_iter()
                .flatten()
                .map(|v| v.unwrap_or('.'))
                .collect();
            assert_eq!(
                cells.trim_end_matches('.'),
                before["board"].as_str().unwrap()
            );
        }
        let empty = json!({"type":"suggestion","moves":[]});
        let audit = tbp_position(&log, 2, 5, Some(&empty)).unwrap();
        assert!(audit["accepted"].is_null());
        assert_eq!(audit["recorded"]["survival_cap3"], 3);
        assert_eq!(audit["best_survival_cap4"], 4);
        assert!(tbp_position(&log, 1, 0, None).is_err());
        assert!(tbp_position(&log, 0, 1, None).is_err());
        assert!(tbp_position(&log, 2, 9999, None).is_err());
        assert!(tbp_position(&log.replacen("send=0", "send=1", 1), 1, 1, None).is_err());
    }

    #[test]
    fn only_the_judge_can_see_incoming_holes() {
        let mut p = super::super::tests::roofed_j();
        let before = question(&p).unwrap();
        p.meter.push(p.next - 500, 32, 6);
        assert_eq!(question(&p).unwrap(), before);
        let half = moves::replay(&p.board, Piece::J, "LLDDDDDDDDDDDDDDRFH").unwrap();
        let choice = tbp::encode(Piece::J, &half);
        let mut wrong = choice.clone();
        wrong["spin"] = json!("full");
        let reply = json!({"type":"suggestion","moves":[wrong,choice]});
        assert!(grade(&p, "PH", &json!({})).is_err());
        assert!(grade(&p, "PH", &reply).unwrap()["accepted"].is_null());
        p.rotations = moves::Rotations::Jstris180;
        let result = grade(&p, "PH", &reply).unwrap();
        assert_eq!(result["recorded"]["dead"], true);
        p.lock(p.next, "PH").unwrap();
        let mut label = json!({});
        followup(&p, &mut label).unwrap();
        assert_eq!(label["next_survivors"], 0);
        assert_eq!(label["survival_cap3"], 0);
        let chosen = &result["accepted"];
        assert_eq!(chosen["rank"], 2);
        assert_eq!(chosen["same_location_as_first"], true);
        assert_eq!(chosen["needs_half"], true);
        assert_eq!(chosen["first"]["dug"], 1);
        assert_eq!(chosen["dead"], false);
    }
}
