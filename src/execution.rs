//! Local, line-delimited controller. A proposal has no side effects on a
//! match. Only an acknowledgement advances to the next key.
use aotaka::{
    Board, Piece,
    engine::preview,
    games::{jstris::moves, tetrio::movement},
};
use serde_json::{Value, json};
use std::io::{self, BufRead, Read, Write};

fn read_piece(v: &Value) -> Result<Piece, String> {
    serde_json::from_value(v.clone()).map_err(|_| "invalid piece".into())
}

fn route(request: &Value) -> Result<Value, String> {
    let j = match request["rules"].as_str() {
        Some("jstris") => true,
        Some("tetrio-s1" | "tetrio-s2") => false,
        _ => return Err("expected jstris, tetrio-s1 or tetrio-s2".into()),
    };
    let mut req = request.clone();
    let visible = if let Some(raw) = req.get("queue") {
        let q = raw
            .as_array()
            .filter(|q| (1..=6).contains(&q.len()))
            .ok_or("queue must contain 1..6 visible pieces")?;
        let pieces = q.iter().map(read_piece).collect::<Result<Vec<_>, _>>()?;
        if let Some(p) = req.get("piece")
            && read_piece(p)? != pieces[0]
        {
            return Err("current piece differs from queue".into());
        }
        pieces
    } else {
        vec![read_piece(&req["piece"])?]
    };
    let held = if req["hold"].is_null() {
        None
    } else {
        Some(read_piece(&req["hold"])?)
    };
    let swap = req
        .get("swap")
        .map(|b| b.as_bool().ok_or("swap must be boolean"))
        .transpose()?
        .unwrap_or(false);
    let draw =
        preview::draw(&visible, held, swap).ok_or("empty Hold needs a second visible piece")?;
    req["piece"] = json!(visible[0]);
    if swap {
        if req.get("pose").is_some()
            || req.get("before").is_some()
            || req.get("prefix").is_some_and(|p| p != "")
        {
            return Err("plan Hold at spawn; resume using the post-Hold active piece".into());
        }
        if req.get("allow_hold").is_some_and(|b| b != true) {
            return Err("Hold disabled".into());
        }
        let can_start = if j {
            let cols: [u64; 10] =
                serde_json::from_value(req["board"].clone()).map_err(|_| "invalid board")?;
            moves::can_spawn(&Board(cols), visible[0])
        } else {
            movement::can_start(&req)?
        };
        if !can_start {
            return Err("cannot Hold after a blocked spawn".into());
        }
        if !j {
            let start = req
                .get("start_frame")
                .map(|n| n.as_u64().ok_or("invalid start_frame"))
                .transpose()?
                .unwrap_or(0);
            req["start_frame"] = json!(start.checked_add(1).ok_or("frame overflow")?);
        }
    }
    req["piece"] = json!(draw.piece);
    if let Some(next) = visible.get(draw.consumed) {
        if req.get("next_piece").is_some_and(|p| p != &json!(next)) {
            return Err("next_piece differs from queue".into());
        }
        req["next_piece"] = json!(next);
    } else if request.get("queue").is_some() && request.get("next_piece").is_some() {
        return Err("next_piece outside visible queue".into());
    }
    let mut result = if j {
        moves::execute(&req)?
    } else {
        movement::execute(&req)?
    };
    result["rules"] = req["rules"].clone();
    result["piece"] = req["piece"].clone();
    result["hold"] = json!(draw.stored);
    result["consumed"] = json!(draw.consumed);
    result["swap"] = json!(swap);
    result["hold_frames"] = json!(usize::from(swap && !j));
    Ok(result)
}

#[derive(Default)]
struct Controller {
    revision: u64,
    active: Option<Pending>,
}
struct Pending {
    route: Value,
    context: Value,
    cursor: usize,
    waiting_hold: bool,
}
impl Pending {
    fn next(&self) -> &str {
        if self.waiting_hold {
            return "hold";
        }
        let route = self.route["path"].as_str().unwrap();
        &route[self.cursor..self.cursor + 1]
    }
}
impl Controller {
    fn check(&self, msg: &Value) -> Result<(), String> {
        if msg["revision"].as_u64() != Some(self.revision) {
            return Err("stale revision".into());
        }
        Ok(())
    }
    fn begin(&mut self, msg: &Value) -> Result<Value, String> {
        if self.active.is_some() {
            return Err("acknowledge or cancel the active route".into());
        }
        let route = route(msg)?;
        let path = route["path"]
            .as_str()
            .filter(|p| p.is_ascii() && !p.is_empty())
            .ok_or("no playable path")?;
        let mut data = json!({"target":{"cells":route["cells"],"spin":route["spin"]},
                    "piece":route["piece"],"reason":route["reason"],"steps":path.len()});
        let mut context = json!({"before":msg["board"]});
        for key in ["allow_180", "handling", "clutch", "cost", "mode"] {
            if let Some(value) = msg.get(key) {
                context[key] = value.clone();
            }
        }
        if msg["rules"] != "jstris" {
            let frame = msg["start_frame"].as_u64().unwrap_or(0);
            context["start_frame"] =
                json!(frame.saturating_add(route["hold_frames"].as_u64().unwrap_or(0)));
        }
        let active = Pending {
            context,
            waiting_hold: route["swap"] == true,
            route,
            cursor: 0,
        };
        data["key"] = json!(active.next());
        self.active = Some(active);
        Ok(data)
    }
    fn step(&mut self, msg: &Value) -> Result<Value, String> {
        let op = msg
            .get("type")
            .map(|k| k.as_str().ok_or("invalid type"))
            .transpose()?
            .unwrap_or("plan");
        let mut reply = match op {
            "plan" => return route(msg),
            "replan" => {
                self.check(msg)?;
                let old = self.active.take().ok_or("no active route")?;
                // A new observation supersedes every pending input even if
                // it is malformed. A failed replan requires a fresh begin.
                self.revision += 1;
                if old.waiting_hold
                    || msg["swap"] == true
                    || msg["rules"] != old.route["rules"]
                    || msg.get("piece").unwrap_or(&msg["queue"][0]) != &old.route["piece"]
                    || (msg.get("pose").is_none() && !msg["prefix"].is_string())
                {
                    return Err("expected same rules and active piece with observed prefix or pose after Hold".into());
                }
                let mut update = msg.clone();
                for (key, value) in old.context.as_object().unwrap() {
                    match update.get(key) {
                        Some(actual) if actual != value && key == "before" => {
                            return Err("before differs from the previous board".into());
                        }
                        None => update[key] = value.clone(),
                        _ => {}
                    }
                }
                if update.get("target").is_none() {
                    update["target"] = json!({"cells":old.route["cells"],"spin":old.route["spin"]});
                }
                let mut reply = self.begin(&update)?;
                reply["revision"] = json!(self.revision);
                return Ok(reply);
            }
            "begin" => self.begin(msg)?,
            "cancel" => {
                self.check(msg)?;
                self.active = None;
                json!({"status":"cancelled"})
            }
            "ack" => {
                self.check(msg)?;
                let active = self.active.as_mut().ok_or("no active route")?;
                if msg["key"] != active.next() {
                    return Err("unexpected key; cancel and replan from observation".into());
                }
                if active.waiting_hold {
                    if msg["piece"] != active.route["piece"] || msg["hold"] != active.route["hold"]
                    {
                        return Err("Hold has not been confirmed".into());
                    }
                    active.waiting_hold = false;
                } else {
                    active.cursor += 1
                }
                if active.cursor == active.route["path"].as_str().unwrap().len() {
                    self.active = None;
                    json!({"status":"await_lock"})
                } else {
                    json!({"key":active.next()})
                }
            }
            _ => return Err("expected plan, begin, replan, ack or cancel".into()),
        };
        self.revision += 1;
        reply["revision"] = json!(self.revision);
        Ok(reply)
    }
}

pub(crate) fn serve() -> Result<(), String> {
    let mut controller = Controller::default();
    let mut reader = io::stdin().lock();
    let mut writer = io::stdout().lock();
    const MAX: u64 = 256 * 1024;
    loop {
        let mut line = vec![];
        let n = reader
            .by_ref()
            .take(MAX + 1)
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        let response = if n as u64 > MAX {
            if line.last() != Some(&b'\n') {
                reader.skip_until(b'\n').map_err(|e| e.to_string())?;
            }
            Err("request exceeds 256 KiB".to_string())
        } else {
            serde_json::from_slice(&line)
                .map_err(|e| e.to_string())
                .and_then(|v| controller.step(&v))
        };
        let reply = response
            .unwrap_or_else(|reason| json!({"error":reason,"revision":controller.revision}));
        writeln!(writer, "{reply}")
            .and_then(|_| writer.flush())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
