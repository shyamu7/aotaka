//! TBP wire geometry and transport. Reachability and spin checks stay with each game.
use aotaka_core::{Landing, Piece, Spin, srs};
use serde_json::{Value, json};
mod client;
pub use client::{Client, SyncPosition};

pub const ORIENTATIONS: [&str; 4] = ["north", "east", "south", "west"];

pub fn piece(v: &Value) -> Option<Piece> {
    Some(match v.as_str()? {
        "I" => Piece::I,
        "O" => Piece::O,
        "T" => Piece::T,
        "L" => Piece::L,
        "J" => Piece::J,
        "S" => Piece::S,
        "Z" => Piece::Z,
        _ => return None,
    })
}

// TBP rotates about a mino even for I and O. Our move generator uses the
// half-cell SRS pivot internally. Compare physical cells, not pivot locations.
fn offsets(p: Piece, orientation: usize) -> [(i8, i8); 4] {
    let mut cells = srs::shapes(p)[0];
    for _ in 0..orientation {
        cells = cells.map(|(x, y)| (y, -x));
    }
    cells.sort_unstable();
    cells
}

pub fn encode(p: Piece, mv: &Landing) -> Value {
    let r = mv.path.bytes().fold(0, |r, k| match k {
        b'C' => (r + 1) % 4,
        b'A' => (r + 3) % 4,
        b'F' => (r + 2) % 4,
        _ => r,
    });
    let (dx, dy) = offsets(p, r)[0];
    // Translation preserves the lexicographically smallest cell.
    let &(x, y) = mv.cells.iter().min().unwrap();
    let spin = match mv.spin {
        Spin::None => "none",
        Spin::Mini => "mini",
        Spin::Full => "full",
    };
    json!({"location":{"type":format!("{p:?}"),"orientation":ORIENTATIONS[r],
           "x":x as i8-dx,"y":y as i8-dy},"spin":spin})
}

pub struct Target {
    pub piece: Piece,
    pub cells: [(u8, u8); 4],
    pub spin: Spin,
}

// Only parse the wire geometry here. Each rule set validates the actual path.
pub fn target(v: &Value) -> Option<Target> {
    let loc = &v["location"];
    let p = piece(&loc["type"])?;
    let x = loc["x"].as_u64()?;
    let y = loc["y"].as_u64()?;
    if x >= 10 || y >= 40 {
        return None;
    }
    let orientation = loc["orientation"].as_str()?;
    let r = ORIENTATIONS.iter().position(|&s| s == orientation)?;
    let cells = offsets(p, r).map(|(dx, dy)| ((x as i8 + dx) as u8, (y as i8 + dy) as u8));
    let spin = match v["spin"].as_str()? {
        "none" => Spin::None,
        "mini" => Spin::Mini,
        "full" => Spin::Full,
        _ => return None,
    };
    if cells.iter().any(|&(x, y)| x >= 10 || y >= 40) {
        return None;
    }
    Some(Target {
        piece: p,
        cells,
        spin,
    })
}
mod candidates;
pub use candidates::{Batch, Candidate, MAX_CANDIDATES, Validation, verify_candidates};

/// Respect an explicitly selected Hold even at a bag boundary where swapping
/// does not change the piece identity. A malformed flag must not imply false.
pub fn hold_for(
    mv: &Value,
    p: Piece,
    visible: &[Piece],
    held: Option<Piece>,
) -> Result<bool, &'static str> {
    let current = *visible.first().ok_or("empty current queue")?;
    let hold = match mv.get("hold") {
        Some(v) => v.as_bool().ok_or("invalid hold")?,
        None => p != current,
    };
    let expected = if hold {
        held.or_else(|| visible.get(1).copied())
    } else {
        Some(current)
    };
    if expected != Some(p) {
        return Err("wrong piece or hold");
    }
    Ok(hold)
}
