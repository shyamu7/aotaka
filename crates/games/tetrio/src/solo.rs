//! Compare S2 policies with identical piece streams and no opponent.
use super::planner::{Pace, Policy, Position, Search};
use crate::Piece;
use std::io::{self, Write};

/// Deterministic S2 bag stream for offline experiments. Pass only the
/// visible slice to the planner.
pub fn bags(mut seed: u32, n: usize) -> Vec<Piece> {
    use Piece::*;
    let mut q = Vec::new();
    while q.len() < n {
        let mut bag = [I, O, T, S, Z, J, L];
        for i in (1..7).rev() {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            bag.swap(i, ((u64::from(seed) * (i + 1) as u64) >> 32) as usize);
        }
        q.extend(bag);
    }
    q
}

fn run(queue: &[Piece], length: usize, cfg: Search, out: &mut impl Write) -> io::Result<()> {
    let mut p = Position::default();
    let mut cursor = 0;
    let mut total = 0;
    let (mut pcs, mut spins, mut quads, mut ren) = (0, 0, 0, 0);
    let mut released = 0;
    let mut peak = 0;
    let mut played = 0;
    let start = std::time::Instant::now();
    for i in 1..=length {
        let visible = &queue[cursor..cursor + 6];
        let Some(plan) = p.plan(visible, cfg) else {
            writeln!(out, "No surviving plan at {i}")?;
            break;
        };
        let t = &plan.turns[0];
        let actual = p
            .play_path(visible, t.hold, &t.landing.path, cfg)
            .ok_or_else(|| io::Error::other(format!("手数 {i} 的路径无法重放")))?;
        if actual != *t {
            return Err(io::Error::other(format!("手数 {i} 的重放与搜索结果不一致")));
        }
        cursor += t.consumed;
        let lock = t.landing.lock;
        pcs += usize::from(lock.perfect_clear);
        spins += usize::from(lock.lines > 0 && lock.spin() == crate::Spin::Full);
        quads += usize::from(lock.lines == 4);
        ren = ren.max(t.outcome.combo.unwrap_or(0));
        total += t.outcome.sent.iter().sum::<u64>();
        peak = peak.max(t.outcome.charge());
        released += t.outcome.released;
        played = i;
        if t.landing.lock.lines > 0 {
            writeln!(
                out,
                "{i:3}  frame {:4}  {}{:?} {:12}  lines {}  {:?}  b2b {:?}  stored {}  released {}  sent {:?}",
                t.frame,
                if t.hold { "hold " } else { "     " },
                t.piece,
                t.landing.path,
                t.landing.lock.lines,
                t.landing.lock.spin(),
                t.outcome.b2b,
                t.outcome.charge(),
                t.outcome.released,
                t.outcome.sent
            )?;
        }
    }
    if let Some(target) = cfg.pace.pps() {
        let achieved = played as f64 * 60.0 / f64::from(p.frame.max(1));
        writeln!(
            out,
            "{}target {target} PPS  actual {achieved:.4} PPS  frames {}",
            if cfg.pace.is_average() {
                "average "
            } else {
                ""
            },
            p.frame
        )?;
    }
    writeln!(
        out,
        "{:?}  locks {played}/{length}  sent {total}  peak charge {peak}  released {released}  pc {pcs} full {spins} quad {quads} peak_ren {ren}  elapsed {:?}",
        cfg.policy,
        start.elapsed()
    )
}

/// Replay each chosen move before advancing the queue. The generator is kept
/// stable for comparisons with the original S2 example, independent of Jstris.
pub fn compare(seed: u32, length: usize, workers: usize, out: impl Write) -> io::Result<()> {
    compare_at(seed, length, workers, Pace::default(), out)
}

pub fn compare_at(
    seed: u32,
    length: usize,
    workers: usize,
    pace: Pace,
    mut out: impl Write,
) -> io::Result<()> {
    if !(1..=10_000).contains(&length) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "落块数应为 1..10000",
        ));
    }
    let queue = bags(seed, length + 7);
    for policy in [Policy::Immediate, Policy::Surge, Policy::Tactical] {
        run(
            &queue,
            length,
            Search {
                workers,
                policy,
                pace,
                ..Search::default()
            },
            &mut out,
        )?;
    }
    Ok(())
}
