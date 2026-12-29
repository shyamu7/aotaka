//! Opt-in, offline TETRA LEAGUE S2 TBP client for a trusted local engine.
//! Only the live command accepts a program path. Replays use recorded keys.
use super::{
    battle::{Input, Observation},
    planner::Search,
};
use crate::{Board, Piece};
use serde_json::{Value, json};
use std::{path::Path, time::Instant};
use tetrisbot_protocol_tbp::{self as tbp, Client as Opponent};

pub struct Rival {
    bot: Opponent,
    started: bool,
    cfg: Search,
    blind: bool,
}

fn rows(board: Board, garbage: u64) -> Vec<[Option<&'static str>; 10]> {
    let height = board
        .0
        .iter()
        .map(|c| 64 - c.leading_zeros())
        .max()
        .unwrap();
    (0..height)
        .map(|y| {
            let filled = if garbage & (1 << y) == 0 { "X" } else { "G" };
            board.0.map(|c| (c & (1 << y) != 0).then_some(filled))
        })
        .collect()
}

fn start(obs: &Observation<'_>, cfg: Search, blind: bool) -> Value {
    let p = obs.position;
    let player = &p.duel.players[0];
    let frame = p
        .frame
        .saturating_add(cfg.pace.interval_at(p.locks(), p.frame));
    let combo = |n: Option<u32>| n.map_or(0, |n| n + 1);
    let level = |n: Option<u32>| n.map_or(-1, i64::from);
    let delay = 20 + u32::from(p.duel.assumptions.activate_after_boundary);
    let incoming: Vec<_> = p
        .incoming()
        .map(|packet| {
            json!({
                "amount":packet.lines, "ready_frame":packet.frame.saturating_add(delay), "sender":0
            })
        })
        .collect();
    let name = |piece: Piece| format!("{piece:?}");
    let mut msg = json!({
        "type":"start","board": rows(p.field.board,p.field.garbage),
        "queue":obs.visible.iter().take(6).copied().map(name).collect::<Vec<_>>(),
        "hold":p.hold.map(name), "combo":combo(player.combo),
        "b2b":level(player.b2b),"back_to_back":player.b2b.is_some(),
        "frame":frame,"pieces":p.locks(),"sent_total":player.sent,
        "last_cleared":p.last_clear,"incoming":incoming
    });
    let remaining: Vec<_> = p.bag_after_preview(obs.visible).draws().map(name).collect();
    if !remaining.is_empty() {
        msg["randomizer"] = json!({"type":"seven_bag","bag_state":remaining});
    }
    if !blind {
        let o = obs.opponent;
        msg["opponents"] = json!([{
            "board":rows(o.board,0), "pending":o.pending, "combo":combo(o.combo),
            "b2b":level(o.b2b), "back_to_back":o.b2b.is_some(), "targets_me":true,
            "pps":if o.last_interval==0 {0.0} else {60./f64::from(o.last_interval)}
        }]);
    }
    msg
}

fn validate(
    obs: &Observation<'_>,
    cfg: Search,
    suggestion: &Value,
) -> Result<(Input, bool), String> {
    let t = tbp::target(suggestion).ok_or("invalid S2 TBP move")?;
    let current = obs.visible.first().ok_or("empty current queue")?;
    let hold = match suggestion.get("hold") {
        Some(value) => value.as_bool().ok_or("invalid TBP hold")?,
        None => t.piece != *current,
    };
    let expected = if hold {
        obs.position.hold.or_else(|| obs.visible.get(1).copied())
    } else {
        Some(*current)
    };
    if expected != Some(t.piece) {
        return Err("wrong S2 TBP piece or hold".into());
    }
    // A non-clearing placement has no spin effect in S2. Prefer a matching
    // classification and count the harmless equivalents separately.
    let mut equivalent = None;
    let mut seen = false;
    for m in obs.position.moves(t.piece, hold, cfg) {
        if m.cells != t.cells {
            continue;
        }
        seen = true;
        let input = Input { hold, path: m.path };
        if m.lock.spin() == t.spin {
            return Ok((input, false));
        }
        if m.lock.lines == 0 && equivalent.is_none() {
            equivalent = Some((input, true));
        }
    }
    equivalent.ok_or_else(|| {
        let p = obs.position;
        format!(
            "S2 TBP {} for {:?} {:?} {:?}, hold={hold}, interval={}, last_clear={}, board={:?}, garbage={}",
            if seen {
                "spin mismatch"
            } else {
                "no timed route"
            },
            t.piece,
            t.cells,
            t.spin,
            cfg.pace.interval_at(p.locks(),p.frame),
            p.last_clear,
            p.field.board.0,
            p.field.garbage,
        )
    })
}

impl Rival {
    /// Uses the S2 extensions in tetrio-bot 31da396. The protocol's own
    /// profile accepts 0 < PPS <= 60, with an integer thinking time in ms.
    pub fn launch(
        path: &str,
        root: Option<&str>,
        cfg: Search,
        budget_us: u64,
        blind: bool,
    ) -> Result<Self, String> {
        let file = Path::new(path);
        if !file.is_absolute() || !file.is_file() {
            return Err("provide an absolute path to a trusted local TBP executable".into());
        }
        let mut args = vec![];
        if let Some(dir) = root {
            if !Path::new(dir).is_absolute() || !Path::new(dir).is_dir() {
                return Err("--rival-root needs an absolute configuration directory".into());
            }
            args.extend(["--root", dir]);
        }
        let pps = cfg
            .pace
            .pps()
            .filter(|p| *p <= 60. && (*p as f32) > 0.)
            .ok_or("S2 TBP requires numeric PPS in (0,60]")?;
        if !(1000..5_000_000).contains(&budget_us) || !budget_us.is_multiple_of(1000) {
            return Err(
                "S2 TBP requires a whole millisecond --budget-us below the 5 s protocol timeout"
                    .into(),
            );
        }
        let rules = json!({"type":"rules","ruleset":"tetra-league-s2","randomizer":"seven_bag",
            "profile":{"pps":pps,"think_ms":budget_us/1000}});
        Ok(Self {
            bot: Opponent::launch_with(path, rules, &args)?,
            started: false,
            cfg,
            blind,
        })
    }

    pub fn choose(&mut self, obs: &Observation<'_>) -> Result<(Option<Input>, Value), String> {
        let begin = Instant::now();
        if self.started {
            self.bot.send(json!({"type":"stop"}))?;
        }
        self.bot.send(start(obs, self.cfg, self.blind))?;
        self.started = true;
        let asked = Instant::now();
        self.bot.send(json!({"type":"suggest"}))?;
        let reply = self.bot.recv("suggestion")?;
        let roundtrip = asked.elapsed().as_micros() as u64;
        let moves = reply["moves"].as_array().ok_or("invalid TBP moves")?;
        let (input, equivalent) = match moves.as_slice() {
            [] => (None, false),
            [m] => {
                let (input, equiv) = validate(obs, self.cfg, m)?;
                (Some(input), equiv)
            }
            _ => return Err("expected one S2 TBP suggestion".into()),
        };
        let info = &reply["move_info"];
        Ok((
            input,
            json!({
                "us":begin.elapsed().as_micros() as u64, "suggest_us":roundtrip, "external":true,
                "zero_spin_equivalent":equivalent,
                "kill":info["kill"].as_bool(), "spike":info["spike"].as_u64(),
                "target":info["target"].as_u64(),
                "depth":info["depth"].as_u64().unwrap_or(0),"expanded":info["nodes"].as_u64().unwrap_or(0)
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Packet,
        planner::{Pace, Position},
    };
    use Piece::*;

    #[test]
    fn only_the_visible_state_reaches_the_child() {
        let mut p = Position {
            frame: 100,
            hold: Some(Z),
            last_clear: true,
            ..Default::default()
        };
        p.field.board = Board([1, 3, 1, 1, 0, 1, 1, 1, 1, 1]);
        p.field.garbage = 1;
        let a = &mut p.duel.players[0];
        a.b2b = Some(7);
        a.combo = Some(0);
        a.sent = 8;
        a.locks = 12;
        a.queue.push_back(Packet {
            frame: 98,
            index: 1,
            lines: 3,
        });
        let obs = Observation {
            side: 1,
            position: &p,
            visible: &[I, L, O, J, S, T, Z],
            opponent: Default::default(),
        };
        let cfg = Search {
            pace: Pace::new(3.75).unwrap(),
            ..Default::default()
        };
        let msg = start(&obs, cfg, false);
        assert_eq!(msg["queue"], json!(["I", "L", "O", "J", "S", "T"]));
        assert_eq!(msg["frame"], 116);
        assert_eq!(msg["pieces"], 12);
        assert_eq!(msg["hold"], "Z");
        assert_eq!(msg["combo"], 1);
        assert_eq!(msg["b2b"], 7);
        assert_eq!(msg["sent_total"], 8);
        assert_eq!(msg["board"][0][1], "G");
        assert_eq!(msg["board"][1][1], "X");
        assert_eq!(msg["board"][0][4], Value::Null);
        assert_eq!(
            msg["incoming"],
            json!([{"amount":3,"ready_frame":118,"sender":0}])
        );
        assert!(msg["opponents"][0].get("queue").is_none() && msg.get("seed").is_none());
        assert!(start(&obs, cfg, true).get("opponents").is_none());
    }

    #[test]
    fn recover_the_unordered_suffix_for_every_bag_offset_and_hold_state() {
        for seed in [0, 42, 1873459076] {
            let supply = crate::solo::bags(seed, 56);
            for locks in 0..32 {
                for hold in [None, Some(O)] {
                    let mut pos = Position {
                        hold,
                        ..Default::default()
                    };
                    pos.duel.players[0].locks = locks;
                    let cursor = locks as usize + usize::from(hold.is_some());
                    let end = cursor + 6;
                    let mut expected = supply[end..end + 7 - end % 7].to_vec();
                    let mut actual = pos
                        .bag_after_preview(&supply[cursor..end])
                        .draws()
                        .collect::<Vec<_>>();
                    expected.sort();
                    actual.sort();
                    assert_eq!(actual, expected);
                    // Even a longer caller-provided slice must not expose
                    // anything from the hidden suffix.
                    assert_eq!(
                        pos.bag_after_preview(&supply[cursor..])
                            .draws()
                            .collect::<Vec<_>>(),
                        actual
                    );
                }
            }
        }
        let p = Position::default();
        assert!(p.bag_after_preview(&[I, L, Z]).draws().next().is_none());
        assert_eq!(p.bag_after_preview(&[I, O, L, J, S, Z]).forced(), Some(T));
    }

    #[test]
    fn an_external_mini_can_use_a_slower_timed_path() {
        // The original suggestion used both kinds of soft drop. Require
        // an exact local route under SDF 41, including the cost of waiting.
        let mut p = Position {
            frame: 427,
            hold: Some(S),
            last_clear: true,
            ..Default::default()
        };
        p.field.board = Board([3, 0, 21, 29, 31, 31, 31, 15, 7, 15]);
        p.field.garbage = 1;
        let a = &mut p.duel.players[0];
        a.b2b = Some(3);
        a.combo = Some(0);
        a.sent = 6;
        a.locks = 24;
        for (index, lines) in [(0, 1), (1, 2)] {
            a.queue.push_back(Packet {
                frame: 416,
                index,
                lines,
            });
        }
        let visible = [L, Z, J, J, T, L];
        let obs = Observation {
            side: 0,
            position: &p,
            visible: &visible,
            opponent: Default::default(),
        };
        let cfg = Search {
            pace: Pace::new(3.375).unwrap(),
            workers: 1,
            ..Default::default()
        };
        let target = json!({"hold":false,"location":{"orientation":"south","type":"L","x":2,"y":1},"spin":"mini"});
        let short = Search {
            frame_budget: 18,
            ..cfg
        };
        let err = validate(&obs, short, &target).unwrap_err();
        assert!(err.contains("no timed route") && err.contains("interval=18"));
        let (m, alt) = validate(&obs, cfg, &target).unwrap();
        assert!(!alt && !m.hold);
        let t = p.play_path(&visible, false, &m.path, cfg).unwrap();
        assert!(t.frame > 445);
        assert_eq!(t.outcome.combo, Some(1));
        assert_eq!(t.outcome.b2b, Some(4));
        assert_eq!(t.outcome.raw, [3]);
        assert_eq!(t.outcome.cancelled, 3);
        assert!(t.outcome.sent.is_empty());
    }

    #[test]
    fn require_correct_piece_hold_cells_and_clearing_spin() {
        let mut p = Position::default();
        p.field.board = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        let obs = Observation {
            side: 0,
            position: &p,
            visible: &[Z, I, T],
            opponent: Default::default(),
        };
        let cfg = Search {
            pace: Pace::new(3.75).unwrap(),
            ..Default::default()
        };
        let mut m = json!({"location":{"type":"I","orientation":"north","x":4,"y":0},"spin":"none","hold":true});
        let (a, equiv) = validate(&obs, cfg, &m).unwrap();
        assert!(a.hold && !equiv);
        let t = p
            .clone()
            .play_path(obs.visible, true, &a.path, cfg)
            .unwrap();
        assert_eq!(t.landing.lock.lines, 1);
        m["hold"] = json!(false);
        assert!(validate(&obs, cfg, &m).is_err());
        m["hold"] = json!(true);
        m["spin"] = json!("mini");
        assert!(validate(&obs, cfg, &m).is_err());
        m["spin"] = json!("none");
        m["location"]["y"] = json!(10);
        assert!(validate(&obs, cfg, &m).is_err());
        m["location"]["x"] = json!(0);
        assert!(tbp::target(&m).is_none());
    }
}
