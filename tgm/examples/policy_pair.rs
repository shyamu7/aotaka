//! Compare SHIRASE policies on development cases, alternating execution order.
use std::{env, error::Error, fs, time::Instant};
use tgm::{Config, Mode, Policy, Style, replay};

fn measure(dir: &str, style: Style, seed: u64, policy: Policy) -> Result<(), Box<dyn Error>> {
    let cfg = Config {
        policy,
        ..Config::adaptive()
    };
    let start = Instant::now();
    let trace = replay::run(Mode::Shirase, style, seed, 3000, false, cfg)?;
    let us = start.elapsed().as_micros();
    let name = format!("{style:?}-{seed}-{policy:?}");
    let path = format!("{dir}/{name}.json");
    fs::write(&path, serde_json::to_vec(&trace)?)?;
    let saved: replay::Trace = serde_json::from_slice(&fs::read(path)?)?;
    saved.verify()?;
    let end = saved.end;
    println!(
        "{name},{:?},{},{},{},{},{us}",
        end.phase,
        end.grade(),
        end.frames,
        end.roll,
        end.locks
    );
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = env::args().skip(1);
    let dir = args.next().ok_or("expected a new output directory")?;
    let mut cases = Vec::new();
    for case in args {
        let (style, seed) = case
            .split_once('-')
            .ok_or("expected ars-SEED or srs-SEED")?;
        let style = match style {
            "ars" => Style::Ars,
            "srs" => Style::Srs,
            _ => return Err("unknown style".into()),
        };
        cases.push((style, seed.parse()?));
    }
    if cases.is_empty() {
        for seed in [731058, 731050, 731051, 731052] {
            cases.extend([(Style::Ars, seed), (Style::Srs, seed)]);
        }
    }
    fs::create_dir(&dir)?;
    for (i, (style, seed)) in cases.into_iter().enumerate() {
        let mut policies = [Policy::Target, Policy::AvoidDoubleWell];
        policies.rotate_left((i / 2) % 2);
        for policy in policies {
            measure(&dir, style, seed, policy)?;
        }
    }
    Ok(())
}
