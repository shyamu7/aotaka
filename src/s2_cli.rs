//! Offline S2 commands. No Jstris speed conversion or nested thread pool.
use crate::USAGE;
use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
};
use tetrisbot::games::tetrio::{
    planner::{Pace, Search},
    record::{self, Settings},
    solo,
};
mod watch;

fn option(args: &mut Vec<String>, key: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|v| v == key) else {
        return Ok(None);
    };
    if i + 1 == args.len() {
        return Err(format!("missing {key} value"));
    }
    args.remove(i);
    Ok(Some(args.remove(i)))
}
fn number(s: &str) -> Result<u32, String> {
    s.parse()
        .map_err(|_| format!("expected a nonnegative 32-bit integer, got {s}"))
}
fn numeric(args: &mut Vec<String>, key: &str) -> Result<Option<u32>, String> {
    option(args, key)?.map(|s| number(&s)).transpose()
}

pub fn applies(mut a: &[String]) -> bool {
    while let Some(key) = a.first() {
        match key.as_str() {
            "--blind" => a = &a[1..],
            "--threads" | "--pps" | "--width" | "--depth" | "--budget-us" | "--phase-frames"
            | "--rival" | "--rival-root"
                if a.len() >= 2 =>
            {
                a = &a[2..]
            }
            _ => break,
        }
    }
    matches!(
        a.first().map(String::as_str),
        Some("tetrio-s2" | "s2-duel" | "s2-replay" | "s2-fork" | "s2-probe" | "s2-watch")
    )
}

pub fn run(mut args: Vec<String>) -> Result<(), String> {
    if let Some("s2-replay" | "s2-probe" | "s2-fork" | "s2-watch") =
        args.first().map(String::as_str)
    {
        return review(args);
    }
    let workers = numeric(&mut args, "--threads")?;
    let rate = option(&mut args, "--pps")?.unwrap_or_else(|| "raw".to_string());
    if let [cmd, seed, n] = args.as_slice()
        && cmd == "tetrio-s2"
    {
        let workers = workers.unwrap_or(Search::default().workers as u32);
        if !(1..=8).contains(&workers) {
            return Err(USAGE.into());
        }
        return solo::compare_at(
            number(seed)?,
            number(n)? as usize,
            workers as usize,
            rate.parse()?,
            io::stdout().lock(),
        )
        .map_err(|e| e.to_string());
    }
    let width = numeric(&mut args, "--width")?.unwrap_or(24);
    let depth = numeric(&mut args, "--depth")?.unwrap_or(5);
    let budget = numeric(&mut args, "--budget-us")?.unwrap_or(0);
    let phase = numeric(&mut args, "--phase-frames")?.unwrap_or(0);
    let rival = option(&mut args, "--rival")?;
    let root = option(&mut args, "--rival-root")?;
    let blind = args
        .iter()
        .position(|v| v == "--blind")
        .map(|i| args.remove(i))
        .is_some();
    let [cmd, a, b, seed, frames, output @ ..] = args.as_slice() else {
        return Err(USAGE.into());
    };
    if cmd != "s2-duel" || output.len() > 1 || output.first().is_some_and(|p| p.starts_with("--")) {
        return Err(USAGE.into());
    }
    let rates = Pace::pair(&rate)?;
    let cfg = Settings::read(
        &json!({"styles":[a,b],"seed":number(seed)?,"limit":number(frames)?,
        "pps":rates.map(Pace::pps),"average":rates.map(Pace::is_average),"workers":workers.unwrap_or(1),
        "width":width,"depth":depth,"budget_us":budget,"blind":blind,"phase_frames":phase,"future":null}),
    )?;
    let log = record::play(&cfg, rival.as_deref(), root.as_deref())?;
    save(&log, output.first())
}

fn write_new(path: &str, content: impl std::fmt::Display) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|e| format!("{path} {e}"))?;
    writeln!(file, "{content}").map_err(|e| e.to_string())
}

fn save(log: &Value, path: Option<&String>) -> Result<(), String> {
    record::verify(log)?;
    if let Some(path) = path.filter(|p| p.as_str() != "-") {
        write_new(path, log)?;
    }
    println!("{}", log["summary"]);
    Ok(())
}

fn read_log(path: &str) -> Result<Value, String> {
    let contents = fs::read_to_string(path).map_err(|e| format!("{path} {e}"))?;
    serde_json::from_str(&contents).map_err(|e| format!("invalid S2 JSON {e}"))
}

fn review(mut args: Vec<String>) -> Result<(), String> {
    let routes = args[0] == "s2-probe"
        && args
            .iter()
            .position(|v| v == "--routes")
            .map(|i| args.remove(i))
            .is_some();
    let depth = if args[0] == "s2-probe" {
        match numeric(&mut args, "--depth")? {
            Some(depth @ 1..=6) => Some(depth as usize),
            Some(_) => return Err("expected probe depth 1..6".into()),
            None => None,
        }
    } else {
        None
    };
    let fork = args[0] == "s2-fork";
    let rival = if fork {
        option(&mut args, "--rival")?
    } else {
        None
    };
    let root = if fork {
        option(&mut args, "--rival-root")?
    } else {
        None
    };
    let future = if fork {
        numeric(&mut args, "--future")?
    } else {
        None
    };
    let window = if fork {
        numeric(&mut args, "--window")?
    } else {
        None
    };
    let log = read_log(args.get(1).ok_or(USAGE)?)?;
    if args[0] == "s2-watch" {
        let (other, output) = match args.as_slice() {
            [_, _, out] => (None, out),
            [_, _, path, out] => (Some(read_log(path)?), out),
            _ => return Err(USAGE.into()),
        };
        write_new(output, watch::html(&log, other.as_ref())?)?;
        if let Some(other) = other {
            println!("{}", json!([log["summary"], other["summary"]]));
        } else {
            println!("{}", log["summary"]);
        }
        return Ok(());
    }
    let replay = record::verify(&log)?;
    match args.as_slice() {
        [cmd, _] if cmd == "s2-replay" => println!("{}", log["summary"]),
        [cmd, _, i, w, style @ ..] if cmd == "s2-probe" && style.len() <= 1 => {
            let index = number(i)? as usize;
            let width = number(w)? as usize;
            if !(1..=256).contains(&width) {
                return Err(USAGE.into());
            }
            println!(
                "{}",
                replay.probe(
                    index,
                    width,
                    depth,
                    style.first().map(String::as_str),
                    routes,
                )?
            );
        }
        [cmd, _, i, action, out] if cmd == "s2-fork" => {
            let branch = replay.fork(
                number(i)? as usize,
                action,
                window,
                future,
                rival.as_deref(),
                root.as_deref(),
            )?;
            save(&branch, Some(out))?;
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}
