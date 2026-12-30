//! One bounded recovery query. The caller selects the active piece (including
//! any Hold) and supplies either the clock snapshot or its actual prefix.
use super::*;
use crate::movement::Cells;
use crate::{Board, Season, Spin};
use aotaka_engine::features::{holes, peak};
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, HashMap},
    time::Instant,
};

#[path = "suffix.rs"]
mod suffix;
#[cfg(test)]
#[path = "execution_tests.rs"]
mod tests;

fn integer<T: TryFrom<i64>>(v: &Value, key: &str, default: T) -> Result<T, String> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x
            .as_i64()
            .and_then(|n| T::try_from(n).ok())
            .ok_or_else(|| format!("invalid {key}")),
    }
}
fn flag(v: &Value, key: &str, default: bool) -> Result<bool, String> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_bool().ok_or_else(|| format!("invalid {key}")),
    }
}
fn text<'a>(v: &'a Value, key: &str, default: &'a str) -> Result<&'a str, String> {
    match v.get(key) {
        None => Ok(default),
        Some(x) => x.as_str().ok_or_else(|| format!("invalid {key}")),
    }
}

fn field(v: &Value) -> Result<Field, String> {
    let f = Field {
        board: Board(serde_json::from_value(v.clone()).map_err(|_| "expected 10 columns")?),
        garbage: 0,
    };
    if !f.valid() {
        return Err("board exceeds 40 rows or contains a full row".into());
    }
    Ok(f)
}

fn handling(v: &Value) -> Result<Handling, String> {
    let mut result = Handling::default();
    if v["rules"] == "tetrio-s1" {
        result.fixed_gravity = Some(crate::s1::GRAVITY);
    }
    let Some(h) = v.get("handling") else {
        return Ok(result);
    };
    for (k, value) in h.as_object().ok_or("invalid handling")? {
        match k.as_str() {
            "das" => result.das = integer(h, k, 0)?,
            "arr" => result.arr = integer(h, k, 0)?,
            "dcd" => result.dcd = integer(h, k, 0)?,
            "sdf" => result.sdf = integer(h, k, 0)?,
            "lock_delay" => result.lock_delay = integer(h, k, 0)?,
            "reset_limit" => result.reset_limit = integer(h, k, 0)?,
            "allow_180" => result.allow_180 = flag(h, k, true)?,
            "inclusive_delay" => result.inclusive_delay = flag(h, k, false)?,
            "fixed_gravity" => {
                if !value.is_null() {
                    result.fixed_gravity = Some(integer(h, k, 0)?)
                }
            }
            _ => return Err(format!("unknown handling field {k}")),
        }
    }
    if !(1..=41).contains(&result.sdf) || result.fixed_gravity.is_some_and(|g| g > 20000) {
        return Err("invalid soft drop or gravity".into());
    }
    Ok(result)
}

fn active(v: &Value) -> Result<Piece, String> {
    aotaka_protocol_tbp::piece(&v["piece"]).ok_or_else(|| "invalid piece".into())
}

/// Validate the original spawn before an outer controller considers Hold.
pub fn can_start(request: &Value) -> Result<bool, String> {
    Ok(Flight::new(
        field(&request["board"])?,
        active(request)?,
        handling(request)?,
        integer(request, "start_frame", 0)?,
        flag(request, "clutch", false)?,
    )
    .is_some())
}

// Do not infer a vertical translation from stack height alone. Every old
// cell must survive, and each new garbage row must have exactly one hole.
fn uplift(old: Board, new: Board) -> Option<u8> {
    let diff = peak(&new).checked_sub(peak(&old))?;
    if !(0..40).contains(&diff) || old.0.iter().zip(new.0).any(|(a, b)| *a != b >> diff) {
        return None;
    }
    (0..diff)
        .all(|y| new.0.iter().filter(|c| *c & (1 << y) != 0).count() == 9)
        .then_some(diff as u8)
}

fn snapshot(s: State, soft: bool) -> Value {
    let p = s.last.pose;
    json!({"x":p.x,"y":p.y,"r":p.r,"frame":s.frame,"fall":s.fall,"lowest":s.lowest,
        "direction":match s.direction{b'l'=>-1,b'r'=>1,_=>0},"held":s.held,"contact":s.contact,
        "resets":s.resets,"rotations":s.rotations,"rotation_resets":s.rotation_resets,
        "kicks":s.kicks,"last":s.last.rotation_input(),"soft":soft})
}

fn restore(w: &World, v: &Value) -> Result<(State, bool), String> {
    for k in v.as_object().ok_or("invalid pose")?.keys() {
        if !matches!(
            k.as_str(),
            "x" | "y"
                | "r"
                | "frame"
                | "fall"
                | "lowest"
                | "direction"
                | "held"
                | "contact"
                | "resets"
                | "rotations"
                | "rotation_resets"
                | "kicks"
                | "last"
                | "soft"
        ) {
            return Err(format!("unknown pose field {k}"));
        }
    }
    for k in [
        "x", "y", "r", "frame", "fall", "lowest", "contact", "resets",
    ] {
        if v.get(k).is_none() {
            return Err(format!("pose requires {k}"));
        }
    }
    let p = Pose {
        x: integer(v, "x", 0)?,
        y: integer(v, "y", 0)?,
        r: integer(v, "r", 0)?,
    };
    if !(-1..=9).contains(&p.x)
        || p.r > 3
        || (w.shape.piece == Piece::O && p.r != 0)
        || !w.masks.test(p)
    {
        return Err("invalid or obstructed pose".into());
    }
    let mut s = State {
        last: Step::moved(p),
        frame: integer(v, "frame", 0)?,
        fall: integer(v, "fall", 0)?,
        lowest: integer(v, "lowest", p.y)?,
        direction: match integer(v, "direction", 0i8)? {
            -1 => b'l',
            1 => b'r',
            0 => 0,
            _ => return Err("invalid direction".into()),
        },
        held: integer(v, "held", 0)?,
        contact: integer(v, "contact", 0)?,
        resets: integer(v, "resets", 0)?,
        rotations: integer(v, "rotations", 0)?,
        rotation_resets: integer(v, "rotation_resets", 0)?,
        kicks: integer(v, "kicks", 0)?,
    };
    let soft = flag(v, "soft", false)?;
    if s.fall >= UNIT
        || !(0..=HEIGHT).contains(&s.lowest)
        || s.contact > u32::from(w.h.lock_delay) * 10
        || s.rotation_resets > 63
        || u16::from(s.rotation_resets) > s.rotations
        || s.kicks > s.rotations
        || (s.direction == 0 && s.held != 0)
        || (s.direction != 0 && soft)
        || s.rotation_resets > s.resets
        || s.held < (i64::from(w.h.das) - i64::from(w.h.dcd)).min(0)
        || s.held > i64::from(u32::MAX) * 10
    {
        return Err("invalid flight clock".into());
    }
    if !v["last"].is_null() {
        let (key, (dx, dy)): (char, (i8, i8)) =
            serde_json::from_value(v["last"].clone()).map_err(|_| "invalid rotation evidence")?;
        let turn = match key {
            'C' => 1,
            'A' => 3,
            'F' if w.h.allow_180 => 2,
            _ => return Err("invalid rotation key".into()),
        };
        if s.rotations == 0
            || !(-2..=2).contains(&dx)
            || !(-2..=2).contains(&dy)
            || ((dx, dy) != (0, 0) && s.kicks == 0)
        {
            return Err("invalid kick".into());
        }
        let from = Pose {
            x: p.x - dx,
            y: p.y - dy,
            r: if w.shape.piece == Piece::O {
                0
            } else {
                (p.r + 4 - turn) % 4
            },
        };
        let mut prev = s;
        prev.last = Step::moved(from);
        if !w.masks.test(from) || !w.manipulate(&mut prev, key as u8) || prev.last.pose != p {
            return Err("rotation evidence does not match first legal kick".into());
        }
        s.last = prev.last;
    }
    Ok((s, soft))
}

fn current(
    v: &Value,
    now: Field,
    old: Field,
    piece: Piece,
    h: Handling,
) -> Result<(Flight, bool), String> {
    let prefix = text(v, "prefix", "")?;
    if prefix.len() > 4096 || !prefix.is_ascii() {
        return Err("invalid prefix".into());
    }
    if let Some(pose) = v.get("pose") {
        if !prefix.is_empty() {
            return Err("supply either pose or prefix".into());
        }
        let shape = Shape::new(piece);
        let world = World {
            field: now,
            masks: Fits::new(now, &shape),
            shape,
            h,
        };
        let (state, soft) = restore(&world, pose)?;
        return Ok((
            Flight {
                world,
                state,
                path: String::new(),
                done: false,
            },
            soft,
        ));
    }
    let board = if prefix.is_empty() { now } else { old };
    let mut f = Flight::new(
        board,
        piece,
        h,
        integer(v, "start_frame", 0)?,
        flag(v, "clutch", false)?,
    )
    .ok_or("piece cannot spawn")?;
    for k in prefix.bytes() {
        if let Tick::Locked(_) = f.tick(k).ok_or("invalid prefix input")? {
            return Err("prefix already locked".into());
        }
    }
    if board != now {
        f.world.field = now;
        f.world.masks = Fits::new(now, &f.world.shape);
        if !f.world.masks.test(f.state.last.pose) {
            return Err("piece overlaps changed board; supply actual pose".into());
        }
        // A new board cannot authenticate the old rotation.
        f.state.last.kick = None;
    }
    f.path.clear();
    Ok((f, prefix.ends_with('S')))
}

type Target = (Cells, Spin);
fn target(v: &Value) -> Result<Target, String> {
    let mut cells: Cells =
        serde_json::from_value(v["cells"].clone()).map_err(|_| "invalid target cells")?;
    cells.sort_unstable();
    if cells.windows(2).any(|w| w[0] == w[1]) || cells.iter().any(|&(x, y)| x >= 10 || y >= 40) {
        return Err("invalid target geometry".into());
    }
    let spin = match text(v, "spin", "none")? {
        "none" => Spin::None,
        "mini" => Spin::Mini,
        "full" => Spin::Full,
        _ => return Err("invalid target spin".into()),
    };
    Ok((cells, spin))
}
fn spin_name(spin: Spin) -> &'static str {
    match spin {
        Spin::None => "none",
        Spin::Mini => "mini",
        Spin::Full => "full",
    }
}

/// Return a verified suffix under the selected season and visible clock.
/// A budget stop never claims that the target is unreachable.
pub fn execute(request: &Value) -> Result<Value, String> {
    let micros = integer(request, "budget_us", 0u64)?;
    let end = if micros == 0 {
        None
    } else {
        #[cfg(target_arch = "wasm32")]
        return Err("WASM execution requires a fixed node budget".into());
        #[cfg(not(target_arch = "wasm32"))]
        Some(
            Instant::now()
                .checked_add(std::time::Duration::from_micros(micros))
                .ok_or("invalid time budget")?,
        )
    };
    let season = match request["rules"].as_str() {
        Some("tetrio-s1") => Season::S1,
        Some("tetrio-s2") => Season::S2,
        _ => return Err("invalid TETR.IO rules".into()),
    };
    let now = field(&request["board"])?;
    let old = request.get("before").map(field).transpose()?.unwrap_or(now);
    let (flight, soft) = current(request, now, old, active(request)?, handling(request)?)?;
    let delta = uplift(old.board, now.board);
    let original = request.get("target").map(target).transpose()?;
    let adjusted = original.and_then(|(mut cells, spin)| {
        let n = delta?;
        for (_, y) in &mut cells {
            *y += n;
            if *y >= HEIGHT as u8 {
                return None;
            }
        }
        Some((cells, spin))
    });
    let enumerate = flag(request, "enumerate", false)?;
    let mut search = suffix::Search::new(request, &flight, soft, season, end)?;
    search.run(text(request, "mode", "auto")?, adjusted, enumerate)?;
    let mut report = search.report(
        adjusted,
        enumerate,
        original.is_some(),
        delta.is_some_and(|n| n != 0),
    )?;
    report["pose"] = snapshot(flight.state, soft);
    report["rise"] = json!(delta);
    report["current"] = json!(flight.cells());
    Ok(report)
}
