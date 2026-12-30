//! Opt-in, offline TETRA LEAGUE S1/S2 TBP client for a trusted local engine.
//! Only the live command accepts a program path. Replays use recorded keys.
use super::{
    battle::{Input, Observation},
    planner::Search,
};
use crate::{Board, Piece, Spin, movement::Landing};
use aotaka_protocol_tbp::{self as tbp, Client as Opponent, MAX_CANDIDATES, Validation};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path, time::Instant};

pub struct Rival {
    bot: Opponent,
    started: bool,
    cfg: Search,
    blind: bool,
    season: crate::Season,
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
    let delay = p.duel.assumptions.garbage_delay(p.duel.season());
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

// Keep the same bounded prefix as s2-bot-lab's final-placement selector.
// For a fixed observation there are at most two distinct timed move sets.

struct Accepted {
    input: Input,
    equivalent: bool,
    rank: usize,
    rejected: Vec<&'static str>,
    audit: Value,
}

type Cells = [(u8, u8); 4];
type Verdict = Result<(Input, bool), &'static str>;

// One immutable observation and one timing profile per reply. The complete
// position, including the clock, Hold and garbage queue, is fixed by the
// borrow. The memo never survives a subsequent suggestion, even at equal
// board heights. Only physical evidence is reusable, never rank or claims.
struct Verification<'a> {
    obs: Observation<'a>,
    cfg: Search,
    routes: [Option<BTreeMap<Cells, Vec<Landing>>>; 2],
    memo: BTreeMap<(bool, Piece, Cells, Spin), Verdict>,
    hits: usize,
}

impl<'a> Verification<'a> {
    fn new(obs: Observation<'a>, cfg: Search) -> Self {
        Self {
            obs,
            cfg,
            routes: [None, None],
            memo: BTreeMap::new(),
            hits: 0,
        }
    }

    fn stats(&self) -> Value {
        json!({"hits":self.hits,"entries":self.memo.len(),
            "route_sets":self.routes.iter().flatten().count()})
    }

    fn check(&mut self, suggestion: &Value) -> Verdict {
        let t = tbp::target(suggestion).ok_or("invalid target")?;
        let hold = tbp::hold_for(
            suggestion,
            t.piece,
            self.obs.visible,
            self.obs.position.hold,
        )?;
        let key = (hold, t.piece, t.cells, t.spin);
        if let Some(result) = self.memo.get(&key) {
            self.hits += 1;
            return result.clone();
        }
        let result = self.verify(hold, t);
        self.memo.insert(key, result.clone());
        result
    }

    fn verify(&mut self, hold: bool, t: tbp::Target) -> Verdict {
        let pos = self.obs.position;
        let routes = self.routes[usize::from(hold)].get_or_insert_with(|| {
            let mut index = BTreeMap::new();
            for mut landing in pos.moves(t.piece, hold, self.cfg) {
                // schedule() also normalizes the raw physics lock to the
                // active season. S1 only credits a genuine T-spin.
                landing.lock = pos.duel.season().normalize(landing.lock);
                index
                    .entry(landing.cells)
                    .or_insert_with(Vec::new)
                    .push(landing);
            }
            index
        });
        let choices = routes.get(&t.cells).ok_or("no timed route")?;
        let exact = choices.iter().find(|m| m.lock.spin() == t.spin);
        // S2 has no score or chain effect for spins without a clear.
        let m = exact
            .or_else(|| {
                choices
                    .iter()
                    .find(|m| pos.duel.season() == crate::Season::S2 && m.lock.lines == 0)
            })
            .ok_or("spin mismatch")?;
        // Replay from the actual spawn, including the Hold frame and cadence.
        let turn = pos
            .schedule(self.obs.visible, hold, &m.path, self.cfg)
            .ok_or("invalid timed input")?;
        if turn.landing != *m || turn.piece != t.piece {
            return Err("timed replay mismatch");
        }
        Ok((
            Input {
                hold,
                path: m.path.clone(),
            },
            exact.is_none(),
        ))
    }

    // Unknown fields and external text must never enter a diagnostic.
    fn incident(&self, moves: &[Value], info: &Value, rejected: &[&str]) -> Value {
        let p = self.obs.position;
        let player = &p.duel.players[0];
        let candidates: Vec<_> = moves
            .iter()
            .take(8)
            .map(|m| {
                tbp::target(m).map(|t| {
                    json!({"piece":format!("{:?}",t.piece),
                  "cells":t.cells,"spin":format!("{:?}",t.spin),"hold":m["hold"].as_bool()})
                })
            })
            .collect();
        let rules = match p.duel.season() {
            crate::Season::S1 => "tetrio-s1",
            crate::Season::S2 => "tetrio-s2",
        };
        json!({"rules":rules,"seat":self.obs.side,"ply":p.locks()+1,"frame":p.frame,
            "board":p.field.board.0,"garbage":p.field.garbage,"b2b":player.b2b,"combo":player.combo,
            "hold":p.hold.map(|piece|format!("{piece:?}")),
            "visible":self.obs.visible.iter().take(6).map(|piece|format!("{piece:?}")).collect::<String>(),
            "candidate_count":moves.len(),"candidates":candidates,"rejected":rejected,
            "depth":info["depth"].as_u64(),"nodes":info["nodes"].as_u64(),
            "root_visits":info["root_visits"].as_u64(),"verification":self.stats()})
    }

    fn reject(&self, moves: &[Value], info: &Value, rejected: &[&str]) {
        if aotaka_engine::debug::enabled() {
            aotaka_engine::debug::event("invalid_suggestion", self.incident(moves, info, rejected));
        }
    }

    #[cfg(test)]
    fn select(&mut self, moves: &[Value], info: &Value) -> Result<Option<Accepted>, String> {
        self.select_with(moves, info, Validation::First)
    }
    fn select_with(
        &mut self,
        moves: &[Value],
        info: &Value,
        mode: Validation,
    ) -> Result<Option<Accepted>, String> {
        if moves.is_empty() {
            return Ok(None);
        }
        if moves.len() > MAX_CANDIDATES {
            self.reject(moves, info, &["candidate limit exceeded"]);
            return Err(format!("TBP candidate limit exceeded ({MAX_CANDIDATES})"));
        }
        let batch = tbp::verify_candidates(moves, mode, |mv| self.check(mv))?;
        let rejected: Vec<_> = batch.rejected.iter().map(|&(_, reason)| reason).collect();
        if !rejected.is_empty() {
            self.reject(moves, info, &rejected)
        }
        if let Some(choice) = batch.selected()? {
            return Ok(Some(Accepted {
                input: choice.input.clone(),
                equivalent: choice.equivalent,
                rank: choice.rank,
                rejected,
                audit: batch.audit(),
            }));
        }
        let pos = self.obs.position;
        Err(format!(
            "{:?} TBP no valid candidate (interval={}): {}",
            pos.duel.season(),
            self.cfg.pace.interval_at(pos.locks(), pos.frame),
            batch
                .rejected
                .iter()
                .map(|(i, reason)| format!("#{i} {reason}"))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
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
        Self::launch_for_season(path, root, cfg, budget_us, blind, crate::Season::S2)
    }

    /// S1 is gated by an explicit peer capability. Existing S2 peers
    /// continue to use their exact original rules and profile.
    pub fn launch_for_season(
        path: &str,
        root: Option<&str>,
        cfg: Search,
        budget_us: u64,
        blind: bool,
        season: crate::Season,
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
            .ok_or("TBP requires numeric PPS in (0,60]")?;
        if !(1000..5_000_000).contains(&budget_us) || !budget_us.is_multiple_of(1000) {
            return Err(
                "TBP requires a whole millisecond --budget-us below the 5 s protocol timeout"
                    .into(),
            );
        }
        let ruleset = match season {
            crate::Season::S1 => "tetra-league-s1",
            crate::Season::S2 => "tetra-league-s2",
        };
        let rules = json!({"type":"rules","ruleset":ruleset,"randomizer":"seven_bag",
            "profile":{"pps":pps,"think_ms":budget_us/1000}});
        Ok(Self {
            bot: Opponent::launch_traced(
                path,
                rules,
                &args,
                aotaka_engine::debug::enabled().then_some(aotaka_engine::debug::event),
            )?,
            started: false,
            season,
            cfg,
            blind,
        })
    }

    pub fn choose(&mut self, obs: &Observation<'_>) -> Result<(Option<Input>, Value), String> {
        if obs.position.duel.season() != self.season {
            return Err("TBP cannot play a different season".into());
        }
        let begin = Instant::now();
        let restarted = self.bot.restarted;
        let update = if self.started {
            tbp::SyncPosition::Reset
        } else {
            tbp::SyncPosition::Start
        };
        self.bot
            .synchronize(start(obs, self.cfg, self.blind), update)?;
        self.started = true;
        let asked = Instant::now();
        let reply = self.bot.suggest()?;
        let roundtrip = asked.elapsed().as_micros() as u64;
        let info = &reply["move_info"];
        let mut verification = Verification::new(*obs, self.cfg);
        let Some(moves) = reply["moves"].as_array() else {
            verification.reject(&[], info, &["invalid TBP moves"]);
            return Err("invalid TBP moves".into());
        };
        let choice = verification.select_with(moves, info, self.bot.validation())?;
        let rank = choice.as_ref().map(|c| c.rank);
        let equivalent = choice.as_ref().is_some_and(|c| c.equivalent);
        let rejected = choice
            .as_ref()
            .map(|c| c.rejected.as_slice())
            .unwrap_or_default();
        // Kill/spike/target belong to the original first suggestion.
        let selected_info = if rank == Some(0) { info } else { &Value::Null };
        let detail = json!({
            "us":begin.elapsed().as_micros() as u64, "suggest_us":roundtrip, "external":true,"restarted":self.bot.restarted!=restarted,
            "zero_spin_equivalent":equivalent,
            "candidate_count":moves.len(),"selected_rank":rank,"rejected":rejected,
            "kill":selected_info["kill"].as_bool(), "spike":selected_info["spike"].as_u64(),
            "target":selected_info["target"].as_u64(),
            "verification":verification.stats(),"candidate_audit":choice.as_ref().map(|c|&c.audit),
            "depth":info["depth"].as_u64(),"expanded":info["nodes"].as_u64()
        });
        Ok((choice.map(|c| c.input), detail))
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

    fn select(
        obs: &Observation<'_>,
        cfg: Search,
        moves: &[Value],
    ) -> Result<Option<Accepted>, String> {
        Verification::new(*obs, cfg).select(moves, &Value::Null)
    }

    fn validate(
        obs: &Observation<'_>,
        cfg: Search,
        value: &Value,
    ) -> Result<(Input, bool), String> {
        let c = select(obs, cfg, std::slice::from_ref(value))?.unwrap();
        Ok((c.input, c.equivalent))
    }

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
    fn memo_reuses_physics_only_and_expires_with_the_observation() {
        let mut pos = Position::default();
        pos.field.board = Board([1, 1, 1, 0, 0, 0, 0, 1, 1, 1]);
        let visible = [Z, I, T, O, S, L, J];
        let obs = Observation {
            side: 1,
            position: &pos,
            visible: &visible,
            opponent: Default::default(),
        };
        let mut check = Verification::new(obs, Search::default());
        let good = json!({"location":{"type":"I","orientation":"north","x":4,"y":0},"spin":"none","hold":true});
        let mut bad = good.clone();
        bad["spin"] = json!("mini");
        let mut annotated = bad.clone();
        annotated["label"] = json!("private-text");
        let moves = [bad, annotated, good.clone()];
        let info = json!({"root_visits":"private-text","nodes":23});
        let chosen = check.select(&moves, &info).unwrap().unwrap();
        assert_eq!(chosen.rank, 2);
        assert_eq!(chosen.rejected, ["spin mismatch"; 2]);
        assert_eq!(check.stats(), json!({"entries":2,"hits":1,"route_sets":1}));
        let event = check.incident(&moves, &info, &chosen.rejected);
        assert_eq!(event["visible"], "ZITOSL");
        assert_eq!(event["nodes"], 23);
        assert!(event["root_visits"].is_null());
        assert!(!event.to_string().contains("private-text"));
        let mut derived = good.clone();
        derived.as_object_mut().unwrap().remove("hold");
        let fresh = check.select(&[derived], &Value::Null).unwrap().unwrap();
        assert_eq!(fresh.rank, 0);
        assert_eq!(fresh.input, chosen.input);
        assert!(fresh.rejected.is_empty());
        assert_eq!(check.hits, 2);
        let mut changed = pos.clone();
        changed.field.board = Board([1; 10]);
        let mut next = Verification::new(
            Observation {
                position: &changed,
                ..obs
            },
            Search::default(),
        );
        assert_eq!(next.check(&good), Err("no timed route"));
        assert_eq!(next.hits, 0);
        let malformed = vec![json!("private-text"); MAX_CANDIDATES + 1];
        let limited = next.incident(&malformed, &Value::Null, &[]);
        assert_eq!(
            limited["candidates"],
            json!([null, null, null, null, null, null, null, null])
        );
        assert!(!limited.to_string().contains("private-text"));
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
        let mut bad_spin = m.clone();
        bad_spin["spin"] = json!("mini");
        let mut wrong_piece = m.clone();
        wrong_piece["hold"] = json!(false);
        let suggestions = [Value::Null, wrong_piece, bad_spin, m.clone()];
        let picked = select(&obs, cfg, &suggestions).unwrap().unwrap();
        assert_eq!(picked.rank, 3);
        assert_eq!(
            picked.rejected,
            ["invalid target", "wrong piece or hold", "spin mismatch"]
        );
        assert!(select(&obs, cfg, &suggestions[..3]).is_err());
        assert!(select(&obs, cfg, &[]).unwrap().is_none());
        assert!(select(&obs, cfg, &vec![m.clone(); MAX_CANDIDATES + 1]).is_err());
        let (a, equiv) = validate(&obs, cfg, &m).unwrap();
        assert_eq!(a, picked.input);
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

    #[test]
    fn s1_rules_and_full_batch_validation_preserve_exact_witnesses() {
        let mut pos = Position {
            duel: crate::Duel::for_season(crate::Season::S1),
            ..Position::default()
        };
        pos.duel.players[0].queue.push_back(Packet {
            frame: 8,
            index: 0,
            lines: 1,
        });
        pos.frame = 9;
        let obs = Observation {
            side: 0,
            position: &pos,
            visible: &[I, T, Z, O, L, S],
            opponent: Default::default(),
        };
        let cfg = Search {
            pace: Pace::new(3.75).unwrap(),
            ..Default::default()
        };
        let header = start(&obs, cfg, true);
        assert_eq!(header["incoming"][0]["ready_frame"], 8);
        assert!(header.get("opponents").is_none());
        let mut verify = Verification::new(obs, cfg);
        let first =
            json!({"location":{"type":"I","orientation":"north","x":4,"y":0},"spin":"none"});
        let mut bad = first.clone();
        bad["spin"] = json!("mini");
        let moves = [bad, first.clone(), first];
        let accepted = verify
            .select_with(&moves, &Value::Null, Validation::All)
            .unwrap()
            .unwrap();
        assert_eq!(accepted.rank, 1);
        assert_eq!(accepted.audit["accepted"], json!([1]));
        assert_eq!(accepted.rejected, ["spin mismatch", "duplicate input"]);
        assert!(
            verify
                .select_with(&moves, &Value::Null, Validation::Strict)
                .is_err()
        );
        let turn = pos
            .schedule(obs.visible, false, &accepted.input.path, cfg)
            .unwrap();
        assert_eq!(turn.landing.lock.spin(), Spin::None);
        assert_eq!(turn.piece, I);
        assert_eq!(
            verify.incident(&moves, &Value::Null, &[])["rules"],
            "tetrio-s1"
        );
    }
}
