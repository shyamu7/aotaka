use std::{env, io};
use tgm::{Config, Mode, Policy, Style, replay};

const HELP: &str = "tgm run <ti-master|shirase> <ars|srs> <seed> <limit> [--gm-exam [--poochy] | --poochy | --race | --target]\ntgm verify < trace.json";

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
    let flags: Vec<_> = flags.iter().map(String::as_str).collect();
    let (exam, policy) = match (mode, flags.as_slice()) {
        (Mode::TiMaster, []) => (false, Policy::Target),
        (Mode::TiMaster, ["--gm-exam"]) => (true, Policy::Target),
        (Mode::TiMaster, ["--gm-exam", "--poochy"]) => (true, Policy::Poochy),
        (_, ["--poochy"]) => (false, Policy::Poochy),
        (Mode::Shirase, []) => (false, Policy::default()),
        (Mode::Shirase, ["--target"]) => (false, Policy::Target),
        (Mode::Shirase, ["--race"]) => (false, Policy::Race),
        _ => return Err(HELP.into()),
    };
    Ok((
        exam,
        Config {
            policy,
            ..Config::adaptive()
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_and_explicit_overrides() -> Result<(), String> {
        assert_eq!(scenario(Mode::Shirase, &[])?.1.policy, Policy::Quad);
        assert_eq!(scenario(Mode::TiMaster, &[])?.1.policy, Policy::Target);
        assert_eq!(
            scenario(Mode::TiMaster, &["--gm-exam".into()])?.1.policy,
            Policy::Target
        );
        for (flag, expected) in [
            ("--race", Policy::Race),
            ("--target", Policy::Target),
            ("--poochy", Policy::Poochy),
        ] {
            assert_eq!(scenario(Mode::Shirase, &[flag.into()])?.1.policy, expected);
        }
        assert!(scenario(Mode::Shirase, &["--race".into(), "--poochy".into()]).is_err());
        Ok(())
    }
}
