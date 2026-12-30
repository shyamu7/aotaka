//! Rebuild per-frame paths from recorded inputs only.
use super::{Value, json, verify_with};
use crate::{
    battle::{Input, Observation},
    movement::physics::{Flight, Handling, Tick},
};

#[derive(Default)]
struct Motion {
    frames: Vec<[(u8, u8); 4]>,
    rotation: Option<(char, (i8, i8))>,
}

fn trace(o: &Observation<'_>, input: &Input, h: Handling) -> Option<Motion> {
    let p = o.position;
    let spawn = |piece, at| Flight::new(p.field, piece, h, at, p.last_clear);
    let mut frames = vec![];
    let mut flight = spawn(o.visible[0], p.frame)?;
    if input.hold {
        frames.push(flight.cells());
        flight = spawn(p.hold.unwrap_or(o.visible[1]), p.frame + 1)?;
    }
    for (i, key) in input.path.bytes().enumerate() {
        frames.push(flight.cells());
        if let Tick::Locked(m) = flight.tick(key)? {
            return (i + 1 == input.path.len()).then_some(Motion {
                frames,
                rotation: m.rotation_input,
            });
        }
    }
    None
}

fn checked_data(log: &Value) -> Result<Value, String> {
    let mut moves = vec![];
    verify_with(log, |cfg, o, input| {
        let i = moves.len();
        let a = &log["actions"][i];
        let d = &log["decisions"][i];
        let motion = match input {
            Some(m) => trace(o, m, cfg.configs[o.side].handling)
                .ok_or_else(|| format!("invalid motion at action {i}"))?,
            None => Motion::default(),
        };
        // Whitelist numeric annotations. Never include arbitrary diagnostic
        // strings in a generated document, even from a physically valid log.
        let prediction = d["reply_frames"][0]
            .as_u64()
            .filter(|&at| {
                !cfg.blind_at(o.side) && o.opponent.locks > 0 && at > u64::from(o.position.frame)
            })
            .map(|at| {
                json!({
                    "at": at, "index": o.opponent.locks,
                    "fitted": d["cadence_fitted"].as_bool().unwrap_or_default(),
                })
            });
        let pace = cfg.configs[o.side].pace;
        // A wait beyond the match can be capped inside the planner. Never
        // present that bound as an exact count of frames ahead of schedule.
        let target = pace.target(o.position.locks(), o.position.frame);
        moves.push(json!({
            "side":o.side, "start":o.position.frame, "visible":a["visible"],
            "held":a["held"], "input":a["input"], "frames":motion.frames,
            "rotation":motion.rotation,
            "interval":pace.interval_at(o.position.locks(),o.position.frame),
            "target":target.filter(|&f| f <= cfg.limit),
            "beyond_limit":target.is_some_and(|f| f > cfg.limit),
            "us":d["us"].as_u64(), "selected":d["selected"].as_u64(),
            "suggest_us":d["suggest_us"].as_u64().filter(|_| cfg.names[o.side]=="tbp"),
            "expired":d["expired"].as_bool(), "depth":d["depth"].as_u64(),
            "prediction":prediction,
        }));
        Ok(())
    })?;
    let branch = log["branch"]["index"].as_u64().map(|index| {
        // Record verification checked that the referenced move exists.
        let action = &log["actions"][index as usize];
        json!({
            "frame": action["start"], "side": action["side"], "ply": action["ply"],
            "same": log["branch"]["input"] == "same",
        })
    });
    Ok(json!({
        "format":log["format"], "settings":log["settings"], "summary":log["summary"],
        "events":log["events"], "moves":moves, "branch":branch,
    }))
}

// Both logs have already passed physical replay. Compare actual inputs and
// observations as well as branch labels, including the other seat at the fork.
fn check_pair(base: &Value, alt: &Value) -> Result<(), String> {
    let a = &base["branch"];
    let b = &alt["branch"];
    if a["input"] != "same"
        || b["input"] == "same"
        || a["index"] != b["index"]
        || a["frame"] != b["frame"]
        || base["format"] != alt["format"]
        || base["settings"] != alt["settings"]
    {
        return Err(
            "expected a same branch and a replacement with identical settings and fork".into(),
        );
    }
    let index = a["index"].as_u64().unwrap() as usize;
    let frame = a["frame"].as_u64().unwrap();
    let prefix = |log: &Value| {
        log["actions"]
            .as_array()
            .unwrap()
            .partition_point(|m| m["start"].as_u64().unwrap() <= frame)
    };
    let end = prefix(base);
    let left = base["actions"].as_array().unwrap();
    let right = alt["actions"].as_array().unwrap();
    let mut edited = left[index].clone();
    edited["input"] = right[index]["input"].clone();
    if end != prefix(alt)
        || left[..index] != right[..index]
        || left[index + 1..end] != right[index + 1..end]
        || edited != right[index]
        || edited == left[index]
    {
        return Err(
            "paired replays must differ first and only at the specified input before replanning"
                .into(),
        );
    }
    Ok(())
}

pub fn timeline(log: &Value, other: Option<&Value>) -> Result<Value, String> {
    let mut data = checked_data(log)?;
    if let Some(alt) = other {
        let alternate = checked_data(alt)?;
        check_pair(log, alt)?;
        data["alternate"] = alternate;
    }
    Ok(data)
}
