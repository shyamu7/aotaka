//! One JSON object per match, optionally including the lock trace.
use serde_json::json;
use tetrisbot::{
    Spin,
    games::tetrio::{
        battle::{Stop, play},
        planner::{Pace, Policy, Search},
    },
};
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let usage = "s2_duel <seed> <frames> <workers 1..8> <surge|tactical|triple|immediate> <policy> [trace] [--pps N[,M] (positive, avg:positive or raw)]";
    let seed = args.next().and_then(|s| s.parse().ok()).ok_or(usage)?;
    let frames = args.next().and_then(|s| s.parse().ok()).ok_or(usage)?;
    let workers = args
        .next()
        .and_then(|s| s.parse().ok())
        .filter(|n| (1..=8).contains(n))
        .ok_or(usage)?;
    let mut config = || {
        Ok::<_, String>(Search {
            workers,
            policy: match args.next().as_deref() {
                Some("immediate") => Policy::Immediate,
                Some("surge") => Policy::Surge,
                Some("tactical") => Policy::Tactical,
                Some("triple") => Policy::Triple,
                _ => return Err(usage.into()),
            },
            ..Search::default()
        })
    };
    let mut configs = [config()?, config()?];
    let mut trace = false;
    let mut paced = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "trace" if !trace => trace = true,
            "--pps" if !paced => {
                let rates = Pace::pair(&args.next().ok_or(usage)?)?;
                for (cfg, rate) in configs.iter_mut().zip(rates) {
                    cfg.pace = rate;
                }
                paced = true;
            }
            _ => return Err(usage.into()),
        }
    }
    let game = play(seed, frames, configs)?;
    let result = match game.stopped {
        [Some(Stop::Limit), Some(Stop::Limit)] => "limit",
        [Some(Stop::NoPlan), _] | [_, Some(Stop::NoPlan)] => "no_plan",
        [Some(_), Some(_)] => "double_ko",
        [Some(_), None] => "p2",
        [None, Some(_)] => "p1",
        _ => unreachable!(),
    };
    let stats = [0, 1].map(|side| {
        let (mut sent, mut raw, mut cancelled, mut crossed, mut risen) = (0, 0, 0, 0, 0);
        let (mut pcs, mut peak, mut released, mut ren, mut locks) = (0, 0, 0, 0, 0);
        let mut full = [0; 3];
        for e in game.events.iter().filter(|e| e.side == side) {
            let out = &e.turn.outcome;
            let lock = e.turn.landing.lock;
            locks += 1;
            sent += out.sent.iter().sum::<u64>();
            raw += out.raw.iter().sum::<u64>();
            cancelled += out.cancelled;
            crossed += out.crossed;
            risen += out.risen.iter().map(|p| p.lines).sum::<u64>();
            pcs += usize::from(lock.perfect_clear);
            if lock.spin() == Spin::Full && lock.lines > 0 {
                full[lock.lines as usize - 1] += 1;
            }
            peak = peak.max(out.charge());
            released += out.released;
            ren = ren.max(out.combo.unwrap_or(0));
        }
        json!({
            "policy": format!("{:?}", configs[side].policy),
            "stop": game.stopped[side].map(|s|format!("{s:?}")),
            "locks": locks, "sent": sent, "raw": raw, "cancelled": cancelled,
            "crossed": crossed, "risen": risen, "pc": pcs, "full": full,
            "peak": peak, "released": released, "ren": ren
        })
    });
    let mut summary = json!({"seed":seed,"frames":game.frame,"result":result,"sides":stats});
    if paced {
        for (i, cfg) in configs.iter().enumerate() {
            summary["sides"][i]["target_pps"] = json!(cfg.pace.pps());
            if cfg.pace.is_average() {
                summary["sides"][i]["average"] = json!(true);
            }
            summary["sides"][i]["pps"] =
                json!(stats[i]["locks"].as_f64().unwrap() * 60.0 / f64::from(game.frame.max(1)));
        }
    }
    if trace {
        summary["events"] = game
            .events
            .iter()
            .map(|e| {
                let t = &e.turn;
                let out = &t.outcome;
                json!({
                    "side": e.side, "frame": t.frame, "piece": format!("{:?}", t.piece),
                    "hold": t.hold, "path": t.landing.path, "lines": t.landing.lock.lines,
                    "spin": format!("{:?}", t.landing.lock.spin()),
                    "pc": t.landing.lock.perfect_clear, "combo": out.combo,
                    "b2b": out.b2b, "released": out.released, "raw": out.raw,
                    "sent": out.sent, "cancelled": out.cancelled, "crossed": out.crossed,
                    "board": e.field.board.0, "garbage": e.field.garbage
                })
            })
            .collect();
    }
    println!("{summary}");
    Ok(())
}
