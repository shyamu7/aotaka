//! Offline audit of visible continuous clears. Stop before the first rise:
//! a hole known only to the replay referee cannot guide the next action.
use super::*;
use serde_json::{Value, json};

#[derive(Default)]
struct Run {
    actions: Vec<String>,
    cancelled: u32,
    sent: u32,
}

impl Run {
    fn rank(&self) -> (u32, usize, u32) {
        (self.cancelled, self.actions.len(), self.sent)
    }

    fn report(&self) -> Value {
        json!({"actions":self.actions,"cancelled":self.cancelled,"sent":self.sent})
    }
}

fn continuation(p: &Player, action: &str, depth: usize) -> Result<Run, String> {
    let mut next = p.clone();
    let lock = next.lock(p.next, action)?;
    if next.dead || lock.lines == 0 {
        return Ok(Run::default());
    }
    let mut run = if depth > 1 {
        best_run(&next, depth - 1)?.0
    } else {
        Run::default()
    };
    run.actions.insert(0, action.to_owned());
    run.cancelled += u32::from(lock.raw - lock.sent);
    run.sent += u32::from(lock.sent);
    Ok(run)
}

fn best_run(p: &Player, depth: usize) -> Result<(Run, usize, usize), String> {
    let survivors = diagnose::surviving_locks(p, p.rotations)?;
    let mut clears = 0;
    let mut best = Run::default();
    for (action, lock) in &survivors {
        if lock.lines == 0 {
            continue;
        }
        clears += 1;
        let run = continuation(p, action, depth)?;
        if run.rank() > best.rank() {
            best = run;
        }
    }
    Ok((best, survivors.len(), clears))
}

fn setup_run(p: &Player, action: &str) -> Result<Run, String> {
    let mut next = p.clone();
    let lock = next.lock(p.next, action)?;
    if next.dead || lock.lines != 0 || lock.rise != 0 {
        return Ok(Run::default());
    }
    let mut run = best_run(&next, 3)?.0;
    if !run.actions.is_empty() {
        run.actions.insert(0, action.to_owned());
    }
    Ok(run)
}

// Allow one setup lock before a delayed packet. Never follow an insertion:
// its hole is not yet visible. A recorded input may use a noncanonical path.
fn delayed_setup(p: &Player, recorded: &str) -> Result<Value, String> {
    if p.meter.pending() == 0 || p.meter.due(p.next) != 0 {
        return Ok(Value::Null);
    }
    let mut best = Run::default();
    let mut options = 0;
    for (action, lock) in diagnose::surviving_locks(p, p.rotations)? {
        if lock.lines != 0 {
            continue;
        }
        let run = setup_run(p, &action)?;
        options += usize::from(!run.actions.is_empty());
        if run.rank() > best.rank() {
            best = run;
        }
    }
    let fixed = setup_run(p, recorded)?;
    Ok(json!({"options":options,"best":best.report(),"fixed_first":fixed.report()}))
}

/// Replay the recorded prefix for each question. Never add future opponent sends.
pub fn defense_window(log: &str, seat: usize, start: u32, end: u32) -> Result<Value, String> {
    if !(1..=2).contains(&seat) || start == 0 || start > end {
        return Err("需要席位 1 或 2 和有效手数区间".into());
    }
    let (seed, clock, events) = review::synchronized(log)?;
    let mut pair = clock.players(seed)?;
    let i = seat - 1;
    let mut rows = vec![];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let p = &pair[i];
        let turn = p.locks + 1;
        let now = p.next;
        let actions = review::recorded_actions(line);
        if turn >= start {
            let (best, survivors, clears) = best_run(p, 4)?;
            let fixed = continuation(p, actions[i], 4)?;
            rows.push(json!({"turn":turn, "pending":p.meter.pending(),
                "survivors":survivors,"clears":clears,"recorded":actions[i],
                "setup":delayed_setup(p, actions[i])?,
                "fixed_first":fixed.report(),"best":best.report()}));
        }
        if turn == end {
            return Ok(json!(rows));
        }
        advance(&mut pair, now, actions)?;
    }
    Err("手数超出回放".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Piece::*;

    #[test]
    fn setup_never_uses_an_unseen_hole_or_crosses_the_due_time() {
        let mut p = Player::new(42, 0, Cadence::from_pps(3.).unwrap());
        p.next = 1000;
        p.board = Board([15, 15, 15, 15, 15, 15, 15, 15, 15, 0]);
        for row in &mut p.cells[..4] {
            row[..9].fill(Some('G'));
        }
        p.supply.held = Some(I);
        assert!(delayed_setup(&p, "PH").unwrap().is_null());
        p.meter.push(501, 4, 2);
        let setup = delayed_setup(&p, "PH").unwrap();
        assert_eq!(setup["fixed_first"]["cancelled"], 4);
        let mut other = p.clone();
        other.meter = Meter::default();
        other.meter.push(501, 4, 9);
        assert_eq!(delayed_setup(&other, "PH").unwrap(), setup);
        p.next += 1;
        assert!(delayed_setup(&p, "PH").unwrap().is_null());
        assert!(setup_run(&p, "PH").unwrap().actions.is_empty());
    }

    #[test]
    fn delayed_counter_uses_the_visible_t_without_spending_hold() {
        let mut p = Player::new(31021 ^ clock::SWAP, 0, Cadence::from_pps(3.).unwrap());
        for turn in 1..216 {
            p.supply.take(turn == 1);
        }
        p.supply.held = Some(T);
        assert_eq!(p.supply.visible(), [Z, T, J, Z, O, I]);
        p.board = Board([4095, 4095, 3, 2047, 4095, 4095, 4095, 8191, 8191, 8188]);
        for y in 0..40 {
            p.cells[y] = std::array::from_fn(|x| p.board.occupied(x, y).then_some('G'));
        }
        p.next = 72000;
        p.chain.streak = 1;
        p.meter.push(71000, 5, 0);
        let fixed = continuation(&p, "SLLCH", 4).unwrap();
        assert_eq!(fixed.rank(), (1, 1, 0));
        let (best, _, clears) = best_run(&p, 4).unwrap();
        assert_eq!(clears, 3);
        assert_eq!(best.rank(), (2, 2, 0));
        p.supply.resample(7);
        assert_eq!(best_run(&p, 4).unwrap().0.actions, best.actions);
        assert_eq!(p.meter.pending(), 5);
    }

    #[test]
    fn window_uses_the_requested_seat_and_rejects_incomplete_ranges() {
        let log = battle_with_clock(7, [Cadence::from_pps(3.).unwrap(); 2], 0)
            .unwrap()
            .log;
        let rows = defense_window(&log, 2, 1, 2).unwrap();
        assert_eq!(
            rows[0]["recorded"],
            log.lines()
                .nth(1)
                .unwrap()
                .split_whitespace()
                .nth(2)
                .unwrap()
        );
        assert_eq!(rows[1]["turn"], 2);
        assert!(defense_window(&log, 0, 1, 2).is_err());
        assert!(defense_window(&log, 1, 2, 1).is_err());
        assert!(defense_window(&log, 1, 999, 999).is_err());
    }
}
