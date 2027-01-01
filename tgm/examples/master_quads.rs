//! Run the same visible-information MASTER workload against two builds.
use std::{env, fs::File, path::Path, time::Instant};
use tgm::{Config, Mode, Phase, Style, replay, suggest};

fn run(dir: &Path, seed: u64, style: Style) -> Result<(), String> {
    let scenario = replay::Scenario {
        mode: Mode::TiMaster,
        style,
        seed,
        gm_exam: true,
    };
    let mut counts = [0usize; 5];
    let mut times = Vec::new();
    let trace = replay::run_with(scenario, 3000, Config::adaptive(), |obs, cfg| {
        let low = obs.state.phase == Phase::Playing && obs.state.physics().speed.gravity < 256;
        let start = Instant::now();
        let plan = suggest(obs.state, obs.visible, cfg)?;
        if low && let Some(choice) = &plan {
            times.push(start.elapsed().as_micros());
            counts[choice.event.lines as usize] += 1;
        }
        Ok(plan)
    })?;
    trace.verify()?;
    let file =
        File::create_new(dir.join(format!("{seed}-{style:?}.json"))).map_err(|e| e.to_string())?;
    serde_json::to_writer(file, &trace).map_err(|e| e.to_string())?;
    times.sort_unstable();
    let p95 = times[(times.len() * 95).div_ceil(100) - 1];
    let end = trace.end;
    println!(
        "{seed},{style:?},{:?},{},{},{},{},{},{},{},{},{p95}",
        end.phase,
        end.grade(),
        end.ti.cools,
        end.frames,
        times.len(),
        counts[1],
        counts[2],
        counts[3],
        counts[4]
    );
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let dir = args.next().ok_or("expected new output directory")?;
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    println!("seed,style,phase,grade,cools,frames,low_locks,single,double,triple,quad,low_p95_us");
    for arg in args {
        let seed = arg.parse::<u64>().map_err(|e| e.to_string())?;
        for style in [Style::Ars, Style::Srs] {
            run(Path::new(&dir), seed, style)?;
        }
    }
    Ok(())
}
