//! Offline development pairs. Time only the second, deterministic suggest pass.
use std::{env, error::Error, time::Instant};
use tgm::{Config, Mode, Policy, Style, replay, suggest};
type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn audit(trace: &replay::Trace) -> Result<(usize, Vec<u128>)> {
    let mut state = trace.initial_position()?;
    let mut times = Vec::new();
    let mut hits = 0;
    for turn in &trace.turns {
        hits += usize::from(state.sprint_window());
        let start = Instant::now();
        let choice = suggest(&state, &turn.visible, trace.config())?;
        times.push(start.elapsed().as_micros());
        let choice = choice.ok_or("missing decision")?;
        if choice.action != turn.action || choice.event != turn.event || choice.truncated {
            return Err("decision changed or truncated".into());
        }
        state = state.play(&turn.visible, &turn.action)?.0;
    }
    times.sort_unstable();
    Ok((hits, times))
}

fn pair(seed: u64, style: Style, scenario: &str, reverse: bool) -> Result<()> {
    let mode = match scenario {
        "master" | "exam" => Mode::TiMaster,
        "target" | "race" => Mode::Shirase,
        _ => return Err("unknown scenario".into()),
    };
    let mut policies = if scenario == "race" {
        [Policy::Race, Policy::SprintRace]
    } else {
        [Policy::Target, Policy::Sprint]
    };
    if reverse {
        policies.reverse();
    }
    let run = |policy| {
        replay::run(
            mode,
            style,
            seed,
            3000,
            scenario == "exam",
            Config {
                policy,
                ..Config::adaptive()
            },
        )
    };
    let traces = [run(policies[0])?, run(policies[1])?];
    let prefix = traces[0].paired_prefix(&traces[1])?;
    for trace in traces {
        let (hits, times) = audit(&trace)?;
        let n = times.len();
        let p = |q: usize| {
            times
                .get((n * q).div_ceil(100).saturating_sub(1))
                .copied()
                .unwrap_or_default()
        };
        let end = &trace.end;
        println!(
            "{seed},{style:?},{scenario},{:?},{:?},{},{},{},{},{n},{hits},{prefix},{},{},{},{},{}",
            trace.config().policy,
            end.phase,
            end.grade(),
            end.level,
            end.frames,
            end.roll,
            p(50),
            p(95),
            p(99),
            p(100),
            times.iter().filter(|&&us| us >= 16_667).count()
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    println!(
        "seed,style,scenario,policy,phase,grade,level,frames,roll,n,eligible,prefix,p50_us,p95_us,p99_us,max_us,over"
    );
    let mut args = env::args().skip(1);
    let scenarios = args
        .next()
        .ok_or("expected comma separated scenarios then seeds")?;
    for (i, seed) in args.enumerate() {
        for scenario in scenarios.split(',') {
            for (j, style) in [Style::Ars, Style::Srs].into_iter().enumerate() {
                pair(seed.parse()?, style, scenario, (i + j) % 2 == 1)?;
            }
        }
    }
    Ok(())
}
