//! Offline algorithm comparison. No hardware, controller or frontend changes.
use replay::Scenario;
use std::{env, fs::File, path::Path, time::Instant};
use tgm::{Config, Mode, Phase, Policy, Style, replay, suggest};

fn measure(dir: &Path, scenario: Scenario, policy: Policy) -> Result<(), String> {
    let cfg = Config {
        policy,
        ..Config::adaptive()
    };
    let mut times = Vec::new();
    let mut clears = [0usize; 5];
    let trace = replay::run_with(scenario, 3000, cfg, |obs, cfg| {
        let start = Instant::now();
        let answer = suggest(obs.state, obs.visible, cfg)?;
        let elapsed = start.elapsed().as_micros();
        if let Some(choice) = &answer {
            times.push(elapsed);
            if obs.state.phase == Phase::Playing {
                clears[choice.event.lines as usize] += 1;
            }
        }
        Ok(answer)
    })?;
    trace.verify()?;
    let file = dir.join(format!(
        "{}-{:?}-{policy:?}.json",
        scenario.seed, scenario.style
    ));
    let output = File::create_new(file).map_err(|e| e.to_string())?;
    serde_json::to_writer(output, &trace).map_err(|e| e.to_string())?;
    times.sort_unstable();
    let n = times.len();
    if n == 0 {
        return Err("no decisions".into());
    }
    let p = |q: usize| times[(n * q).div_ceil(100) - 1];
    let end = &trace.end;
    println!(
        "{},{:?},{policy:?},{:?},{},{},{},{},{},{},{n},{},{},{},{}",
        scenario.seed,
        scenario.style,
        end.phase,
        end.grade(),
        end.frames,
        clears[1],
        clears[2],
        clears[3],
        clears[4],
        p(50),
        p(95),
        p(99),
        times.iter().filter(|&&t| t >= 16667).count()
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let dir = args
        .next()
        .ok_or("expected new output directory and seeds")?;
    let seeds = args
        .map(|s| s.parse::<u64>().map_err(|e| e.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    if seeds.is_empty() {
        return Err("missing seeds".into());
    }
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    println!(
        "seed,style,policy,phase,grade,frames,singles,doubles,triples,quads,decisions,p50_us,p95_us,p99_us,over_16667"
    );
    for (i, seed) in seeds.into_iter().enumerate() {
        for (j, style) in [Style::Ars, Style::Srs].into_iter().enumerate() {
            let mut policies = [
                Policy::Target,
                Policy::Quad,
                Policy::MultiClear,
                Policy::Adaptive,
            ];
            policies.rotate_left((2 * i + j) % 4);
            for policy in policies {
                measure(
                    Path::new(&dir),
                    Scenario {
                        mode: Mode::Shirase,
                        style,
                        seed,
                        gm_exam: false,
                    },
                    policy,
                )?;
            }
        }
    }
    Ok(())
}
