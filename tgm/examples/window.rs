//! Single-turn counterfactuals only. Never feed the shorter path into later turns.
use std::{env, fs::File};
use tgm::{
    Action, Lock, Motion, Position,
    replay::{Trace, Turn},
};

fn faster(mut candidate: Lock, mut target: Lock) -> bool {
    candidate.cells.sort_unstable();
    target.cells.sort_unstable();
    candidate.cells == target.cells
        && candidate.spin == target.spin
        && candidate.active < target.active
}

fn opportunity(state: &Position, turn: &Turn) -> Result<(bool, bool), String> {
    let m = Motion::new(&state.board, turn.visible[0], state.physics());
    let target = turn.event.lock;
    let mut early = false;
    for (lock, path) in m.partial_landings(0, false)? {
        if path.entry.x == 0 || !faster(lock, target) {
            continue;
        }
        let mut action = Action { hold: false, path };
        let (_, event) = state.play(&turn.visible, &action)?;
        if event.expired || event.lock != lock {
            return Err("on-time prediction mismatch".into());
        }
        early = true;
        action.path.entry.late += 1;
        if let Ok((_, delayed)) = state.play(&turn.visible, &action)
            && !delayed.expired
            && faster(delayed.lock, target)
        {
            return Ok((true, true));
        }
    }
    Ok((early, false))
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("trace,eligible,early,both");
    for file in env::args().skip(1) {
        let trace: Trace = serde_json::from_reader(File::open(&file)?)?;
        trace.verify()?;
        let mut state = trace.initial_position()?;
        let mut cleared = false;
        let (mut eligible, mut early, mut both) = (0, 0, 0);
        for turn in &trace.turns {
            if !cleared
                && !turn.action.hold
                && !turn.event.expired
                && state.entry > 1
                && state.entry <= state.physics().speed.das
            {
                eligible += 1;
                let (a, b) = opportunity(&state, turn)?;
                early += i32::from(a);
                both += i32::from(b);
            }
            cleared = turn.event.lines > 0;
            state = state.play(&turn.visible, &turn.action)?.0;
        }
        println!("{file},{eligible},{early},{both}");
    }
    Ok(())
}
