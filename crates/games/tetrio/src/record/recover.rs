//! Replay-only route repair to the original cells and season-specific spin.
//! No search weights, alternate placements or future queue enter this query.
use super::{Observation, Value, command, decode, json, verify_with};
use crate::movement::physics::{Flight, MoveLimits, RouteBudget, Tick};
use crate::{battle::Input, planner::Search};

// s2-bot-lab 21cf3aa, engine-frame-move-generation.mjs. These ceilings
// control local Visit records, not the upstream JS engine's snapshot format.
const NODES: u32 = 50_000;
const BYTES: u32 = 256 * 1024 * 1024;

pub fn recover(
    log: &Value,
    index: usize,
    prefix: &str,
    nodes: Option<u32>,
    bytes: Option<u32>,
) -> Result<Value, String> {
    let mut budget = RouteBudget {
        nodes: nodes.unwrap_or(NODES) as usize,
        bytes: bytes.unwrap_or(BYTES) as usize,
        visited: 0,
        exhausted: None,
    };
    if !(1..=NODES as usize).contains(&budget.nodes)
        || !(1..=BYTES as usize).contains(&budget.bytes)
    {
        return Err(format!(
            "expected 1..{NODES} nodes and 1..{BYTES} snapshot bytes"
        ));
    }
    let mut result = None;
    let mut n = 0;
    verify_with(log, |cfg, obs, input| {
        if n == index {
            let input = input.ok_or("no recorded input to recover")?;
            result = Some(resume(
                obs,
                cfg.configs[obs.side],
                input,
                prefix,
                &mut budget,
            )?);
        }
        n += 1;
        Ok(())
    })?;
    result.ok_or_else(|| "unknown decision".into())
}

fn resume(
    obs: &Observation<'_>,
    cfg: Search,
    input: &Input,
    prefix: &str,
    budget: &mut RouteBudget,
) -> Result<Value, String> {
    let pos = obs.position;
    let target = pos
        .schedule(obs.visible, input.hold, &input.path, cfg)
        .ok_or("recorded target has no timed route")?;
    let period = cfg
        .pace
        .interval_at(pos.locks(), pos.frame)
        .saturating_sub(u32::from(input.hold));
    if prefix.len() > 1 + period as usize + usize::from(cfg.frame_budget) {
        return Err("prefix exceeds turn duration".into());
    }
    let actual = decode(prefix)?;
    if actual.hold != input.hold {
        return Err("prefix changes the recorded Hold decision".into());
    }
    let spent = actual.path.bytes().filter(|&k| k != b'.').count();
    if spent > usize::from(cfg.frame_budget) {
        return Err("prefix exceeds input budget".into());
    }
    let start = pos
        .frame
        .checked_add(u32::from(input.hold))
        .ok_or("turn overflow")?;
    let mut flight = Flight::new(pos.field, target.piece, cfg.handling, start, pos.last_clear)
        .ok_or("cannot spawn the recorded piece")?;
    for k in actual.path.bytes() {
        if let Tick::Locked(_) = flight.tick(k).ok_or("invalid prefix input")? {
            return Err("prefix already locked".into());
        }
    }
    let spin = target.landing.lock.spin();
    let mut report = json!({
        "side":obs.side, "ply":pos.locks()+1, "prefix":prefix, "current":flight.cells(),
        "target":target.landing.cells, "spin":format!("{spin:?}"), "original_frame":target.frame,
        "status":"not_found"
    });
    // The scheduled recording already proves this suffix. Keep its timing
    // even when another legal path could lock earlier.
    if let Some(suffix) = input.path.strip_prefix(actual.path.as_str()) {
        report["nodes"] = json!(0);
        report["status"] = json!("recovered");
        report["input"] = json!(command(input.hold, &input.path));
        report["suffix"] = json!(suffix);
        report["frame"] = json!(target.frame);
        return Ok(report);
    }
    let elapsed = actual.path.len() as u32;
    let wall_left = period + u32::from(cfg.frame_budget) - elapsed;
    let limits = MoveLimits {
        actions: u32::from(cfg.frame_budget - spent as u16).min(wall_left) as u16,
        period: period.saturating_sub(elapsed),
        reset_wait: cfg.reset_wait,
        ..Default::default()
    };
    let routes = flight.continuations(limits, budget);
    report["nodes"] = json!(budget.visited);
    if let Some(resource) = budget.exhausted {
        report["status"] = json!("unsupported_budget");
        report["resource"] = json!(resource);
        return Ok(report);
    }
    // When no manipulation remains, natural gravity may still lock the piece.
    let mut wait = String::new();
    for _ in 0..wall_left {
        wait.push('.');
        if !matches!(flight.tick(b'.'), Some(Tick::Falling)) {
            break;
        }
    }
    let paths = routes
        .into_iter()
        .filter(|m| {
            m.cells == target.landing.cells && pos.duel.season().normalize(m.lock).spin() == spin
        })
        .map(|m| m.path)
        .chain(std::iter::once(wait));
    for suffix in paths {
        let path = format!("{}{suffix}", actual.path);
        let Some(turn) = pos.schedule(obs.visible, input.hold, &path, cfg) else {
            continue;
        };
        if turn.landing.cells == target.landing.cells && turn.landing.lock.spin() == spin {
            report["status"] = json!("recovered");
            report["input"] = json!(command(input.hold, &path));
            report["suffix"] = json!(suffix);
            report["frame"] = json!(turn.frame);
            break;
        }
    }
    Ok(report)
}
