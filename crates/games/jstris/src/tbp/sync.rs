//! Optional sequenced extensions. Standard TBP mutations still have no
//! reply. Revision checks precede invalidation, so retries are harmless.
use super::*;
use crate::supply::Bag;

fn parse_pieces(v: &Value) -> Result<Vec<Piece>, String> {
    let list = v
        .as_array()
        .filter(|a| (1..=6).contains(&a.len()))
        .ok_or("expected 1..6 pieces")?;
    list.iter()
        .map(|v| piece(v).ok_or_else(|| "invalid piece".into()))
        .collect()
}

/// Undo just the replaced suffix. FULL is the immediate result of revealing
/// the last piece in a bag, not evidence for a second copy in the old bag.
fn rewind(mut bag: Bag, suffix: &[Piece]) -> Result<Bag, String> {
    if bag == Bag::default() {
        return Ok(bag);
    }
    for &p in suffix.iter().rev() {
        let mut remaining: Vec<_> = if bag == Bag::FULL {
            vec![]
        } else {
            bag.draws().collect()
        };
        remaining.push(p);
        bag = Bag::remaining(&remaining);
        if bag == Bag::default() {
            return Err("inconsistent previous bag".into());
        }
    }
    Ok(bag)
}

impl Session {
    pub(super) fn handle(&mut self, msg: &Value) -> Option<Value> {
        let op = msg["type"].as_str()?;
        let extension = matches!(op, "tm_state" | "tm_preview" | "tm_prepare_preview");
        let guarded =
            msg.get("tm_revision").is_some() || matches!(op, "tm_preview" | "tm_prepare_preview");
        let stale = guarded && msg["tm_revision"].as_u64() != Some(self.revision);
        let mut reply = if stale && op == "suggest" {
            json!({"type":"suggestion","moves":[],"move_info":{"error":"stale revision"}})
        } else if extension {
            let status = if stale {
                Err("stale revision".to_string())
            } else {
                self.preview_message(msg, op)
            };
            match status {
                Ok(detail) => json!({"type":"tm_status","ok":true,"detail":detail}),
                Err(error) => json!({"type":"tm_status","ok":false,"error":error}),
            }
        } else {
            if stale {
                return None;
            }
            if matches!(
                op,
                "start" | "play" | "new_piece" | "tm_update" | "rules" | "stop" | "quit"
            ) {
                self.advance(msg)?
            } else {
                let mut result = self.apply(msg)?;
                if op == "suggest" {
                    self.prepared.clear();
                    if let Some(cost) = msg.get("tm_route")
                        && let Some(mv) = result["moves"].get(0)
                    {
                        let report = self
                            .route_for(mv, cost)
                            .unwrap_or_else(|e| json!({"error":e}));
                        result["move_info"]["execution"] = report;
                    }
                }
                result
            }
        };
        if let Some(id) = msg["tm_request_id"].as_u64() {
            reply["tm_request_id"] = json!(id)
        }
        if extension || guarded || msg["tm_status"] == true {
            reply["tm_revision"] = json!(self.revision)
        }
        Some(reply)
    }

    fn advance(&mut self, msg: &Value) -> Option<Value> {
        let mut prepared = std::mem::take(&mut self.prepared);
        self.revision = self.revision.wrapping_add(1);
        let reply = self.apply(msg);
        if matches!(msg["type"].as_str(), Some("new_piece" | "tm_preview"))
            && !prepared.is_empty()
            && let Some(pos) = self.state.as_ref()
            && let Some(&last) = pos.queue.last()
            && let Some(i) = prepared.iter().position(|(p, _)| *p == last)
            && let Ok(obs) = self.observe(&json!({}))
        {
            let (_, trial) = prepared.swap_remove(i);
            if trial.covers(obs, pos.garbage, self.observed_meter) {
                self.configured = Some(trial)
            }
        }
        reply
    }

    fn preview_message(&mut self, msg: &Value, op: &str) -> Result<Value, String> {
        if op == "tm_state" {
            let Some(p) = &self.state else {
                return Ok(json!({"active":false}));
            };
            let queue: String = p.queue.iter().map(|v| format!("{v:?}")).collect();
            return Ok(json!({"active":true,"locks":self.locks,"queue":queue,
                "bag_known":p.bag!=Bag::default(),"prepared":self.prepared.len()}));
        }
        let pos = self.state.as_ref().ok_or("missing start")?;
        if Self::has_meter(msg) && !Self::valid_meter(msg) {
            return Err("incomplete meter".into());
        }
        if op == "tm_prepare_preview" {
            let seat = self.configured.as_ref().ok_or("requires configured seat")?;
            if pos.queue.len() != 5
                || pos.bag == Bag::default()
                || seat.policy.exploration.background
            {
                return Err("requires five visible pieces, known bag and synchronous seat".into());
            }
            let min = msg.get("min_depth").map_or(Ok(1), |v| {
                v.as_u64()
                    .filter(|n| (1..=6).contains(n))
                    .ok_or("invalid min_depth")
            })? as usize;
            let mut ready = vec![];
            let mut count = 0;
            for draw in pos.bag.draws() {
                let mut known = pos.clone();
                known.queue.push(draw);
                known.bag.reveal(draw);
                let (me, opponent) = self
                    .projected_views(&known, msg, self.cadence.unwrap_or_default())
                    .ok_or("invalid view")?;
                let obs = Observation {
                    me,
                    opponent,
                    opponent_offset_ms: self.offset(msg),
                };
                count += 1;
                if let Some(trial) = seat.preview(obs, pos.garbage, Self::valid_meter(msg), min) {
                    ready.push((draw, trial))
                }
            }
            self.prepared = ready;
            return Ok(json!({"possible":count,"prepared":self.prepared.len(),"min_depth":min}));
        }
        let (mut q, mut bag) = (pos.queue.clone(), pos.bag);
        match (msg.get("pieces"), msg.get("queue")) {
            (Some(raw), None) => q.extend(parse_pieces(raw)?),
            (None, Some(raw)) => {
                q = parse_pieces(raw)?;
                if q.first() != pos.queue.first() {
                    return Err("current piece changed; send a full start".into());
                }
            }
            _ => return Err("provide pieces to append or queue to reconcile".into()),
        }
        if q.len() > 6 {
            return Err("preview exceeds six pieces".into());
        }
        let common = q.iter().zip(&pos.queue).take_while(|(a, b)| a == b).count();
        if q == pos.queue {
            return Ok(json!({"unchanged":true,"visible":q.len()}));
        }
        bag = rewind(bag, &pos.queue[common..])?;
        if bag != Bag::default() {
            for &p in &q[common..] {
                bag.reveal(p);
                if bag == Bag::default() {
                    return Err("piece contradicts remaining bag".into());
                }
            }
        }
        let replaced = pos.queue.len() - common;
        let added = q.len() - common;
        let pos = self.state.as_mut().unwrap();
        pos.queue = q;
        pos.bag = bag;
        // One transaction, one revision, one invalidation. The standard
        // new_piece handler is deliberately not called for each element.
        self.advance(msg);
        Ok(json!({"retained":common,"replaced":replaced,"added":added}))
    }

    // With too few visible pieces the configured six-piece search cannot
    // run. Provide a checked geometric reserve only when explicitly asked.
    pub(super) fn short_suggestion(&self) -> Result<Value, String> {
        let pos = self.state.as_ref().ok_or("missing start")?;
        let p = pos.queue[0];
        let mut request = json!({"board":pos.board.0,"piece":format!("{p:?}"),"cost":"inputs"});
        if let Some(next) = pos.queue.get(1) {
            request["next_piece"] = json!(format!("{next:?}"))
        }
        let plan = moves::execute(&request)?;
        let path = plan["path"].as_str().ok_or("no short preview reserve")?;
        let code = format!("P{path}");
        let mut result = pos.encode_choice(p, &code, 0, 1).ok_or("invalid reserve")?;
        result["move_info"]["action"] = json!(code);
        result["move_info"]["reason"] = json!("short_preview_reserve");
        result["move_info"]["visible"] = json!(pos.queue.len());
        Ok(result)
    }

    fn route_for(&self, mv: &Value, cost: &Value) -> Result<Value, String> {
        let pos = self.state.as_ref().ok_or("missing start")?;
        let t = target(mv).ok_or("invalid proposed placement")?;
        let plan = moves::execute(&json!({"piece":format!("{:?}",t.piece),"board":pos.board.0,
            "allow_180":self.suggested_rotations==moves::Rotations::Jstris180,
            "cost":cost,"target":{"cells":t.cells,"spin":mv["spin"]}}))?;
        if plan["matched"] != true {
            return Err("target could not be reproduced".into());
        }
        Ok(plan)
    }
}
