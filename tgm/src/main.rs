use std::{env, io};
use tgm::{Config, Mode, Style, replay};

const HELP: &str = "tgm run <ti-master|shirase> <ars|srs> <seed> <limit> [--gm-exam [--poochy] | --poochy | --race]\ntgm verify < trace.json";

fn main() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [op, mode, style, seed, limit, flags @ ..] if op == "run" => {
            let mode = match mode.as_str() {
                "ti-master" => Mode::TiMaster,
                "shirase" => Mode::Shirase,
                _ => return Err(HELP.into()),
            };
            let style = match style.as_str() {
                "ars" => Style::Ars,
                "srs" => Style::Srs,
                _ => return Err(HELP.into()),
            };
            let seed = seed.parse().map_err(|_| "invalid seed")?;
            let limit = limit.parse().map_err(|_| "invalid limit")?;
            if !(1..=10000).contains(&limit) {
                return Err("limit must be 1..10000".into());
            }
            let (exam, cfg) = scenario(mode, flags)?;
            let trace = replay::run(mode, style, seed, limit, exam, cfg)?;
            serde_json::to_writer(io::stdout().lock(), &trace).map_err(|e| e.to_string())
        }
        [op] if op == "verify" => {
            let trace: replay::Trace =
                serde_json::from_reader(io::stdin().lock()).map_err(|e| e.to_string())?;
            trace.verify()?;
            let s = trace.end;
            println!(
                "verified {:?} {:?} locks={} level={} phase={:?} grade={}",
                s.mode,
                s.style,
                s.locks,
                s.level,
                s.phase,
                s.grade()
            );
            Ok(())
        }
        [op] if op == "--help" => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(HELP.into()),
    }
}

fn scenario(mode: Mode, flags: &[String]) -> Result<(bool, Config), String> {
    let mut cfg = Config::adaptive();
    let flags = if flags.last().is_some_and(|s| s == "--poochy") {
        cfg.policy = tgm::Policy::Poochy;
        &flags[..flags.len() - 1]
    } else {
        flags
    };
    let exam = match flags {
        [] => false,
        [flag] if flag == "--gm-exam" && mode == Mode::TiMaster => true,
        [flag]
            if flag == "--race" && mode == Mode::Shirase && cfg.policy == tgm::Policy::Target =>
        {
            cfg.policy = tgm::Policy::Race;
            false
        }
        _ => return Err(HELP.into()),
    };
    Ok((exam, cfg))
}
