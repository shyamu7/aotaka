//! Audit a pair without re-running either planner. Partial games remain partial.
use std::{env, fs::File};
use tgm::replay::Trace;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let [left, right] = args.as_slice() else {
        return Err("usage: pair baseline.json candidate.json".into());
    };
    let a: Trace = serde_json::from_reader(File::open(left)?)?;
    let b: Trace = serde_json::from_reader(File::open(right)?)?;
    let prefix = a.paired_prefix(&b)?;
    println!(
        "prefix={prefix} identical={} delta_frames={}",
        a.turns == b.turns && a.end == b.end,
        i64::from(b.end.frames) - i64::from(a.end.frames)
    );
    for t in [&a, &b] {
        let s = &t.end;
        println!(
            "{:?} {:?} {:?} {:?} {} frames={} roll={} locks={}",
            s.mode,
            s.style,
            t.config().policy,
            s.phase,
            s.grade(),
            s.frames,
            s.roll,
            s.locks
        );
    }
    Ok(())
}
