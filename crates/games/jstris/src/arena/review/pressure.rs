//! Sample from the pre-lock observation, then label outcomes separately.
//! The last ten locks are a case study, never added to the cohort a second time.
use super::*;
use crate::Piece;
use std::collections::VecDeque;

const SPAN: usize = 10;

fn center(b: &Board) -> u32 {
    64 - b.0[3..7].iter().max().unwrap().leading_zeros()
}

// Only the referee has colors. A full nine cells around a hole may also
// be a well built entirely by the player.
fn entry(p: &Player) -> Value {
    let mut holes = p
        .cells
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, row)| row.contains(&Some('G')))
        .filter_map(|(y, row)| Some((y, row.iter().position(Option::is_none)?)));
    let Some((top, gap)) = holes.next() else {
        return Value::Null;
    };
    let mut changes = 0;
    let mut count = 1;
    let mut run = 1;
    let mut last = gap;
    for (_, x) in holes {
        count += 1;
        changes += i32::from(last != x);
        run += i32::from(changes == 0);
        last = x;
    }
    let cover = (p.board.0[gap] >> (top + 1)).count_ones();
    json!({"rows":count,"gap":gap,"run":run,"changes":changes,"cover":cover})
}

struct Step<'a> {
    before: Player,
    action: &'a str,
    lock: Lock,
    dead: bool,
    anchor: bool,
}

impl Step<'_> {
    fn label(&self) -> Result<Value, String> {
        let p = &self.before;
        let q = p.supply.visible();
        let swap = p.supply.held.unwrap_or(q[1]);
        let options = diagnose::surviving_locks(p, p.rotations)?;
        let maximum = |score: fn(&Lock) -> u8| options.iter().map(|(_, l)| score(l)).max();
        let used_hold = self.action.starts_with('S');
        let other = options
            .iter()
            .filter(|(path, _)| path.starts_with('S') != used_hold);
        let other_max = |score: fn(&Lock) -> u8| other.clone().map(|(_, l)| score(l)).max();
        // Each maximum is independent. They need not be attainable together.
        // The other Hold choice can play the same piece on a bag boundary.
        Ok(
            json!({"turn":p.locks+1,"now":p.next,"center":center(&p.board),"height":height(&p.board),
            "pending":p.meter.pending(),"due":p.meter.due(p.next),
            "packets":p.meter.entries().count(),"garbage":entry(p),
            "queue":q.map(|v|format!("{v:?}")),"hold":p.supply.held.map(|v|format!("{v:?}")),
            "piece":self.lock.piece.map(|v|format!("{v:?}")),
            "other":{"piece":format!("{:?}", if used_hold {q[0]} else {swap}),
                "safe":other.clone().count(),"max_lines":other_max(|l|l.lines),
                "max_dug":other_max(|l|l.dug),"max_attack":other_max(|l|l.raw)},
            "i_now":q[0]==Piece::I || swap==Piece::I,"i_visible":swap==Piece::I || q.contains(&Piece::I),
            "streak":p.chain.streak,"b2b":p.chain.b2b,"action":self.action,
            "first":first_lock(&self.lock),"dead":self.dead,
            "safe":options.len(),"max_lines":maximum(|l|l.lines),"max_dug":maximum(|l|l.dug),
            "max_attack":maximum(|l|l.raw)}),
        )
    }
}

fn window(steps: &VecDeque<Step<'_>>) -> Result<Value, String> {
    let mut v = steps[0].label()?;
    let sum = |amount: fn(&Lock) -> u32| steps.iter().map(|s| amount(&s.lock)).sum::<u32>();
    v["outcome"] = json!({"locks":steps.len(),"dead":steps.back().unwrap().dead,
        "rise":sum(|l|l.rise),"rises":sum(|l|u32::from(l.rise>0)),
        "dry":sum(|l|u32::from(l.dry_single())),"dug":sum(|l|l.dug.into()),
        "attack":sum(|l|l.raw.into()),"sent":sum(|l|l.sent.into())});
    Ok(v)
}

/// At most one observation per ten own locks. Count wait events in the
/// opponent's clock and FIFO only. Keep short, right-censored windows.
pub fn pressure_windows(log: &str, seat: usize) -> Result<Value, String> {
    if !(1..=2).contains(&seat) {
        return Err("观察席只能为 1 或 2".into());
    }
    let me = seat - 1;
    let (seed, clock, events) = recorded(log)?;
    let mut pair = clock.players(seed)?;
    let mut steps = VecDeque::with_capacity(SPAN);
    let mut eligible = 0;
    let mut windows = vec![];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let now = pair[0].next.min(pair[1].next);
        let actions = recorded_actions(line);
        let p = &pair[me];
        let before = (now == p.next).then(|| p.clone());
        let mut locks = advance(&mut pair, now, actions)?;
        if let Some(before) = before {
            let pending = before.meter.pending();
            let anchor =
                before.locks >= eligible && pending > 0 && center(&before.board) + pending >= 16;
            if anchor {
                eligible = before.locks + SPAN as u32;
            }
            if steps.len() == SPAN {
                steps.pop_front();
            }
            steps.push_back(Step {
                before,
                action: actions[me],
                lock: std::mem::take(&mut locks[me]),
                dead: pair[me].dead,
                anchor,
            });
            if steps.len() == SPAN && steps[0].anchor {
                windows.push(window(&steps)?);
            }
        }
    }
    let p = &pair[me];
    let mut ending = vec![];
    if p.dead {
        for step in &steps {
            ending.push(step.label()?);
        }
    }
    // One incomplete window can remain. Do not duplicate a full final window.
    if steps.len() == SPAN {
        steps.pop_front();
    }
    while steps.front().is_some_and(|s| !s.anchor) {
        steps.pop_front();
    }
    if !steps.is_empty() {
        windows.push(window(&steps)?);
    }
    Ok(
        json!({"mode":"pressure","seed":seed,"periods":clock.periods_ms(),"phase_ms":clock.phase,
        "half_turns":clock.half_turns,"seat":seat,"locks":p.locks,"dead":p.dead,
        "windows":windows,"ending":ending}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_built_well_is_not_another_garbage_segment() {
        let mut p = Player::new(0, 0, 500);
        p.board.0.fill(31);
        p.board.0[5] = 0;
        assert_eq!(entry(&p), Value::Null);
        for (y, x) in [2, 3, 2, 2].into_iter().enumerate() {
            p.cells[y].fill(Some('G'));
            p.cells[y][x] = None;
            p.board.0[x] &= !(1 << y);
            p.board.0[5] |= 1 << y;
        }
        assert_eq!(
            entry(&p),
            json!({"rows":4,"gap":2,"run":2,"changes":2,"cover":1})
        );
    }

    #[test]
    fn rotation_permissions_change_the_last_safe_clear() {
        let mut p = super::super::tests::roofed_j();
        p.meter.push(p.next - 500, 32, 3);
        let mut step = Step {
            before: p,
            action: "PH",
            dead: true,
            lock: Lock::default(),
            anchor: true,
        };
        let no = step.label().unwrap();
        assert_eq!(no["safe"], 0);
        assert_eq!(no["max_lines"], Value::Null);
        step.before.rotations = moves::Rotations::Jstris180;
        let yes = step.label().unwrap();
        assert_eq!(yes["safe"], 1);
        assert_eq!(yes["max_lines"], 1);
        assert_eq!(yes["max_dug"], 1);
    }

    #[test]
    fn waits_neither_trigger_nor_consume_pressure_windows() {
        let rates = [
            Cadence::from_pps(3.25).unwrap(),
            Cadence::from_pps(1.55).unwrap(),
        ];
        let log = battle_with_clock(42, rates, 105).unwrap().log;
        assert!(pressure_windows(&log, 0).is_err());
        assert!(pressure_windows(&log.replacen("send=0", "send=1", 1), 1).is_err());
        let timeline = watch(&log).unwrap();
        let mut sampled = 0;
        for i in 0..2 {
            let report = pressure_windows(&log, i + 1).unwrap();
            let frames = timeline["frames"].as_array().unwrap();
            let own: Vec<_> = frames
                .windows(2)
                .filter(|pair| pair[1][i]["move"].is_object())
                .collect();
            assert_eq!(report["locks"], own.len());
            let mut windows = report["windows"].as_array().unwrap().iter();
            let mut k = 0;
            while k < own.len() {
                let before = &own[k][0][i];
                let center = before["board"]
                    .as_str()
                    .unwrap()
                    .bytes()
                    .enumerate()
                    .filter(|&(j, b)| b != b'.' && (3..7).contains(&(j % 10)))
                    .map(|(j, _)| j / 10 + 1)
                    .max()
                    .unwrap_or(0);
                let n = before["pending"].as_u64().unwrap() as usize;
                if n == 0 || center + n < 16 {
                    k += 1;
                    continue;
                }
                let w = windows.next().unwrap();
                let end = (k + 10).min(own.len());
                let rises: u64 = own[k..end]
                    .iter()
                    .map(|pair| pair[1][i]["move"]["rise"].as_u64().unwrap())
                    .sum();
                assert_eq!(w["turn"], k + 1);
                assert_eq!(w["center"], center);
                assert_eq!(w["pending"], n);
                assert_eq!(w["queue"], before["queue"]);
                assert_eq!(w["hold"], before["hold"]);
                assert_eq!(w["piece"], own[k][1][i]["move"]["piece"]);
                let spare = if w["action"].as_str().unwrap().starts_with('S') {
                    &before["queue"][0]
                } else if before["hold"].is_null() {
                    &before["queue"][1]
                } else {
                    &before["hold"]
                };
                assert_eq!(&w["other"]["piece"], spare);
                assert!(w["safe"].as_u64().unwrap() >= w["other"]["safe"].as_u64().unwrap());
                assert_eq!(w["other"]["safe"] == 0, w["other"]["max_lines"].is_null());
                assert_eq!(w["i_now"], w["piece"] == "I" || spare == "I");
                assert_eq!(w["outcome"]["rise"], rises);
                assert_eq!(w["outcome"]["locks"], end - k);
                assert_eq!(
                    w["outcome"]["dead"],
                    end == own.len() && report["dead"] == true
                );
                k = end;
                sampled += 1;
            }
            assert!(windows.next().is_none());
            let ending = report["ending"].as_array().unwrap();
            if report["dead"] == true {
                assert_eq!(ending.len(), own.len().min(10));
                assert_eq!(ending.last().unwrap()["dead"], true);
            } else {
                assert!(ending.is_empty());
            }
        }
        assert!(sampled > 0);
    }
}
