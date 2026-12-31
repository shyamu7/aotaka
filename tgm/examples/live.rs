//! Plan from a verified lock boundary or an uncharged active spawn.
use serde::Deserialize;
use std::io::{self, BufRead};
use tgm::{Block, Board, Config, Controls, Mode, Phase, Piece, Position, Style, suggest};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    board: Board,
    visible: Vec<Piece>,
    held: Option<Piece>,
    level: u16,
    cools: u8,
    entry: u8,
    #[serde(default)]
    roll: Option<u32>,
    #[serde(default)]
    shirase: bool,
    #[serde(default)]
    classic: bool,
    #[serde(default)]
    rise: u8,
    #[serde(default)]
    frames: u32,
}

fn plan(req: Request) -> Result<serde_json::Value, String> {
    if !(2..=4).contains(&req.visible.len()) || req.entry > 67 {
        return Err("invalid observation".into());
    }
    let (mode, limit) = if req.shirase {
        (Mode::Shirase, 1300)
    } else {
        (Mode::TiMaster, 999)
    };
    if req.level > limit || (req.level == limit) != req.roll.is_some() {
        return Err("invalid level or roll".into());
    }
    let style = if req.classic { Style::Ars } else { Style::Srs };
    let mut state = Position::new(mode, style, req.level);
    if req.shirase {
        state.rise = req.rise;
        state.frames = req.frames;
    }
    if let Some(elapsed) = req.roll {
        // The live adapter does not infer the grade or claim an invisible roll.
        state.phase = if req.shirase {
            state.centered_big = true;
            Phase::Big
        } else {
            Phase::Fading
        };
        state.roll = elapsed;
    }
    state.controls = Some(Controls::default());
    state.ti.cools = req.cools;
    state.entry = req.entry;
    state.hold = req.held.map(Block::from);
    state.board = req.board;
    let visible: Vec<_> = req.visible.into_iter().map(Block::from).collect();
    let choice = suggest(&state, &visible, Config::adaptive())?.ok_or("no placement")?;
    let (next, event, poses) = state.play_with_frames(&visible, &choice.action)?;
    if event.expired {
        return Ok(serde_json::json!({"expired":true}));
    }
    let schedule = state.button_schedule(&visible, &choice.action)?;
    let (entry, active) = schedule.split_at(state.entry as usize);
    let speed = state.physics().speed;
    Ok(serde_json::json!({
        "classic":req.classic, "big":event.lock.big,"rise":next.rise,"raised":event.raised,"das":speed.das,"gravity":speed.gravity,
        "after":next.board, "level":next.level, "delay":next.entry,
        "cells":event.lock.cells, "piece":event.block.piece, "held":next.hold.map(|h| h.piece),
        "hold":choice.action.hold, "consumed":event.consumed,
        "entry":entry.last().map(|f| &f.down), "active":active,
        "poses":poses, "lines":event.lines
    }))
}

fn main() -> Result<(), String> {
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        let reply = serde_json::from_str(&line)
            .map_err(|e| e.to_string())
            .and_then(plan)
            .unwrap_or_else(|error| serde_json::json!({"error":error}));
        println!("{reply}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(level: u16, roll: Option<u32>) -> Request {
        Request {
            board: Board::default(),
            visible: vec![Piece::T, Piece::J, Piece::Z, Piece::I],
            held: None,
            level,
            cools: 9,
            entry: 0,
            roll,
            shirase: false,
            classic: false,
            rise: 0,
            frames: 0,
        }
    }

    #[test]
    fn roll_is_separate_from_main_play() {
        assert!(plan(request(998, Some(0))).is_err());
        assert!(plan(request(999, None)).is_err());
        let reply = plan(request(999, Some(0))).unwrap();
        assert_eq!(reply["level"], 999);
        assert!(!reply["active"].as_array().unwrap().is_empty());
        assert_eq!(reply["gravity"], 5120);
    }

    #[test]
    fn regular_request_still_accepts_missing_roll() {
        let req: Request = serde_json::from_str(
            r#"{"board":[0,0,0,0,0,0,0,0,0,0],"visible":["T","I","J"],"held":null,"level":0,"cools":0,"entry":0}"#,
        ).unwrap();
        assert_eq!(req.roll, None);
        assert!(plan(req).is_ok());
    }

    #[test]
    fn shirase_rise_and_big_are_separate_from_master() {
        let mut req = request(500, None);
        req.shirase = true;
        req.cools = 0;
        req.rise = 19;
        req.frames = 4100;
        let reply = plan(req).unwrap();
        assert_eq!(reply["raised"], true);
        assert_eq!(reply["rise"], 0);
        assert_eq!(reply["big"], false);
        let mut req = request(1300, Some(0));
        req.shirase = true;
        req.cools = 0;
        let reply = plan(req).unwrap();
        assert_eq!(reply["big"], true);
        assert_eq!(reply["level"], 1300);
        assert_eq!(
            reply["after"]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_u64().unwrap().count_ones())
                .sum::<u32>(),
            16
        );
    }

    #[test]
    fn classic_schedules_down_to_lock_and_accepts_both_rolls() {
        for shirase in [false, true] {
            let mut req = request(0, None);
            req.classic = true;
            req.shirase = shirase;
            req.cools = 0;
            let reply = plan(req).unwrap();
            assert_eq!(reply["classic"], true);
            let inputs = reply["active"].as_array().unwrap();
            assert!(
                inputs.last().unwrap()["down"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|k| k == "Down")
            );
            let mut roll = request(if shirase { 1300 } else { 999 }, Some(0));
            roll.classic = true;
            roll.shirase = shirase;
            if shirase {
                roll.cools = 0;
            }
            let reply = plan(roll).unwrap();
            assert_eq!(reply["big"], shirase);
            assert_eq!(reply["classic"], true);
        }
    }

    #[test]
    fn world_big_spawns_above_the_observed_surface() {
        // 211349, samples 845, 893, 898, 904. A post-spawn left tap was blocked.
        for (piece, board, cells) in [
            (
                Piece::L,
                [15, 15, 0, 0, 3, 3, 0, 0, 0, 0],
                [[2, 2], [4, 2], [6, 2], [6, 4]],
            ),
            (
                Piece::Z,
                [3, 3, 15, 15, 3, 3, 3, 3, 0, 0],
                [[2, 4], [4, 2], [4, 4], [6, 2]],
            ),
            (
                Piece::O,
                [15, 15, 15, 15, 0, 0, 3, 3, 0, 0],
                [[4, 2], [4, 4], [6, 2], [6, 4]],
            ),
            (
                Piece::Z,
                [0, 0, 15, 15, 3, 3, 3, 3, 0, 0],
                [[2, 4], [4, 2], [4, 4], [6, 2]],
            ),
        ] {
            let mut req = request(1300, Some(0));
            req.shirase = true;
            req.cools = 0;
            req.board = Board(board);
            req.visible[0] = piece;
            let reply = plan(req).unwrap();
            assert_eq!(reply["poses"][0]["cells"], serde_json::json!(cells));
        }
    }
}
