//! Reroute an already active piece under the local Jstris geometric model.
//! Inputs are atomic, with no implicit gravity or lock timer. The caller owns
//! Hold, the packet clock and the decision to commit a replacement target.

use super::route::{Cost, add, index};
use super::*;
use serde_json::{Value, json};
use std::{
    cmp::Reverse,
    collections::{BTreeMap, BinaryHeap},
    time::{Duration, Instant},
};

type Lock = ([(u8, u8); 4], Spin);
#[derive(Clone, Copy, Debug, PartialEq)]
enum Priority {
    Inputs,
    Soft,
    Segments,
}

impl Priority {
    fn order(self, cost: Cost) -> Cost {
        let [stops, sections, keys, soft] = cost;
        match self {
            Self::Inputs => [keys + soft, 0, 0, 0],
            Self::Soft => [soft, keys, stops, sections],
            Self::Segments => cost,
        }
    }
}

#[derive(Clone, Copy)]
struct Active {
    pose: Pose,
    kick: usize,
    dropping: bool,
}

fn advance(
    start: Active,
    key: u8,
    board: &Board,
    piece: Piece,
    forms: &[Shape; 4],
) -> Option<Active> {
    let (pose, kick) = step(piece, start.pose, key, |p| fits_cells(board, forms, p))?;
    Some(Active {
        pose,
        kick: spin_kick(key, kick),
        dropping: key == b'D',
    })
}

fn origin(pose: Pose) -> Active {
    Active {
        pose,
        kick: 0,
        dropping: false,
    }
}
fn position(pose: Pose) -> Value {
    json!({"x":pose.x,"y":pose.y,"r":pose.r})
}
fn label(spin: Spin) -> &'static str {
    match spin {
        Spin::None => "none",
        Spin::Mini => "mini",
        Spin::Full => "full",
    }
}
fn board(v: &Value) -> Result<Board, String> {
    let columns: [u64; 10] = serde_json::from_value(v.clone()).map_err(|_| "board 需要十列整数")?;
    if columns.iter().any(|c| c >> 40 != 0) {
        return Err("棋盘列超过 40 行".into());
    }
    if columns.into_iter().fold(u64::MAX, |rows, c| rows & c) != 0 {
        return Err("棋盘含未消除的满行".into());
    }
    Ok(Board(columns))
}

// Only accept an exact upward translation with one open cell per added
// row. Do not infer a rise from stack height or strip old garbage by shape.
fn rise(before: &Board, now: &Board) -> Option<u8> {
    if now == before {
        return Some(0);
    }
    for n in 1..=40u8 {
        if now.0.iter().filter(|&&c| c >> (n - 1) & 1 == 1).count() != 9 {
            break;
        }
        if now.0.map(|c| c >> n) == before.0 {
            return Some(n);
        }
    }
    None
}

fn target(v: &Value) -> Result<Lock, String> {
    let mut cells: [(u8, u8); 4] =
        serde_json::from_value(v["cells"].clone()).map_err(|_| "target.cells 需要四对坐标")?;
    cells.sort_unstable();
    if cells.iter().any(|&(x, y)| x >= 10 || y >= 40) || cells.windows(2).any(|p| p[0] == p[1]) {
        return Err("目标格越界或重复".into());
    }
    let spin = match v["spin"].as_str() {
        Some("none") => Spin::None,
        Some("mini") => Spin::Mini,
        Some("full") => Spin::Full,
        _ => return Err("target.spin 需要 none、mini 或 full".into()),
    };
    Ok((cells, spin))
}

fn observed(v: &Value) -> Result<Pose, String> {
    let x = v["x"]
        .as_i64()
        .filter(|x| (-1..=9).contains(x))
        .ok_or("pose.x 超出范围")?;
    let y = v["y"]
        .as_i64()
        .filter(|y| (0..=40).contains(y))
        .ok_or("pose.y 超出范围")?;
    let r = v["r"]
        .as_u64()
        .filter(|&r| r < 4)
        .ok_or("pose.r 应为 0..3")?;
    Ok(Pose {
        x: x as i8,
        y: y as i8,
        r: r as usize,
    })
}

struct Task {
    now: Board,
    piece: Piece,
    forms: [Shape; 4],
    rotations: Rotations,
    start: Active,
    priority: Priority,
    requested: bool,
    goal: Option<Lock>,
    shift: Option<u8>,
    mismatch: bool,
    next: Option<Piece>,
    enumerate: bool,
    trace: bool,
    fast: bool,
    max_nodes: usize,
    end: Option<Instant>,
}
impl Task {
    fn parse(v: &Value) -> Result<Self, String> {
        let flag = |name: &str| {
            v.get(name).map_or(Ok(false), |x| {
                x.as_bool().ok_or_else(|| format!("{name} 需为布尔值"))
            })
        };
        let number = |name: &str, default| {
            v.get(name).map_or(Ok(default), |x| {
                x.as_u64().ok_or_else(|| format!("{name} 需为非负整数"))
            })
        };
        let option = |name: &str| {
            v.get(name).map_or(Ok("auto"), |x| {
                x.as_str().ok_or_else(|| format!("{name} 需为字符串"))
            })
        };
        let budget = number("budget_us", 0)?;
        let end = if budget == 0 {
            None
        } else if cfg!(target_arch = "wasm32") {
            return Err("WASM 仅支持 max_nodes".into());
        } else {
            Some(
                Instant::now()
                    .checked_add(Duration::from_micros(budget))
                    .ok_or("budget_us 超出范围")?,
            )
        };
        let max_nodes = number("max_nodes", u64::MAX)?.min(route::STATES as u64) as usize;
        let mode = option("mode")?;
        if !matches!(mode, "auto" | "fast" | "complete") {
            return Err("mode 需要 auto、fast 或 complete".into());
        }
        let priority = match option("cost")? {
            "fast" | "inputs" | "auto" => Priority::Inputs,
            "soft" => Priority::Soft,
            "segments" => Priority::Segments,
            _ => return Err("cost 需要 fast、inputs、soft 或 segments".into()),
        };
        let piece = aotaka_protocol_tbp::piece(&v["piece"]).ok_or("piece 无效")?;
        let next = v
            .get("next_piece")
            .map(|x| aotaka_protocol_tbp::piece(x).ok_or("next_piece 无效"))
            .transpose()?;
        let now = board(&v["board"])?;
        let before = v.get("before").map(board).transpose()?.unwrap_or(now);
        let rotations = if flag("allow_180")? {
            Rotations::Jstris180
        } else {
            Rotations::Quarter
        };
        let forms = shapes(piece);
        let prefix = v
            .get("prefix")
            .map_or(Ok(""), |x| x.as_str().ok_or("prefix 需要按键字符串"))?;
        if prefix.len() > 4096 || !prefix.bytes().all(|k| rotations.actions().contains(&k)) {
            return Err("prefix 过长或含未许可输入".into());
        }
        let pose = v.get("pose").map(observed).transpose()?;
        let mut start = origin(SPAWN);
        if !prefix.is_empty() {
            if !fits_cells(&before, &forms, SPAWN) {
                return Err("原棋盘出生受阻".into());
            }
            for k in prefix.bytes() {
                start = advance(start, k, &before, piece, &forms).ok_or("prefix 在原盘不可执行")?
            }
        }
        let mismatch = pose.is_some_and(|p| p != start.pose) && !prefix.is_empty();
        if mismatch || before != now || prefix.is_empty() {
            // No carry-over rotation credit from an unrelated observation.
            start = origin(pose.unwrap_or(start.pose))
        }
        if !fits_cells(&now, &forms, start.pose) {
            return Err("当前姿态越界或已与棋盘重叠".into());
        }
        let shift = rise(&before, &now);
        let requested = v.get("target").is_some();
        let goal = v
            .get("target")
            .map(target)
            .transpose()?
            .and_then(|(mut cells, spin)| {
                for (_, y) in &mut cells {
                    *y += shift?;
                    if *y >= 40 {
                        return None;
                    }
                }
                Some((cells, spin))
            });
        let enumerate = flag("list")? | flag("enumerate")?;
        let fast = mode != "complete"
            && priority == Priority::Inputs
            && prefix.is_empty()
            && pose.is_none()
            && end.is_none()
            && v.get("max_nodes").is_none();
        Ok(Self {
            now,
            piece,
            forms,
            rotations,
            start,
            priority,
            requested,
            goal,
            shift,
            mismatch,
            next,
            enumerate,
            trace: flag("trace")?,
            fast,
            max_nodes,
            end,
        })
    }
}

struct Batch {
    routes: Vec<Landing>,
    nodes: usize,
    stop: &'static str,
}

impl Task {
    /// All costs are monotone. The retained incoming key distinguishes
    /// whether a D continues a section. Always test the last rotation
    /// before throwing away a duplicate geometric state.
    fn search(&self) -> Batch {
        if self.fast {
            let (routes, nodes) = generate_counted(&self.now, self.piece, self.rotations.actions());
            return Batch {
                routes,
                nodes,
                stop: "complete",
            };
        }
        let map = masks(&self.now, &self.forms);
        let fits = |p: Pose| (0..=40).contains(&p.y) && column(&map, p) >> p.y & 1 != 0;
        let lock = |pose, kick| lock_result(&self.now, self.piece, &self.forms, &map, pose, kick);
        let start = self.start;
        let mut found = BTreeMap::from([(lock(start.pose, start.kick), ([0; 4], 0usize, 0u8))]);
        let mut nodes = vec![Node {
            pose: start.pose,
            parent: 0,
            key: if start.dropping { b'D' } else { 0 },
        }];
        let mut best = vec![[u16::MAX; 4]; route::STATES];
        best[index(start.pose, start.dropping)] = [0; 4];
        let mut queue = BinaryHeap::from([Reverse(([0; 4], 0usize, [0; 4]))]);
        let mut work = 0;
        let mut stop = "complete";
        while let Some(Reverse((rank, i, cost))) = queue.pop() {
            let p = nodes[i].pose;
            let dropping = nodes[i].key == b'D';
            if best[index(p, dropping)] != rank {
                continue;
            }
            if !self.enumerate
                && self.next.is_none()
                && self
                    .goal
                    .is_some_and(|key| found.get(&key).is_some_and(|t| t.0 <= rank))
            {
                stop = "optimal";
                break;
            }
            if work >= self.max_nodes {
                stop = "max_nodes";
                break;
            }
            if self.end.is_some_and(|t| Instant::now() >= t) {
                stop = "deadline";
                break;
            }
            work += 1;
            let airborne = fits(p.offset(0, -1));
            for &key in self.rotations.actions() {
                let Some((to, kick)) = step(self.piece, p, key, fits) else {
                    continue;
                };
                let new = add(cost, dropping, airborne, key);
                let next = self.priority.order(new);
                let slot = &mut best[index(to, key == b'D')];
                if next < *slot || self.piece == Piece::T && !fits(to.offset(0, -1)) {
                    let outcome = lock(to, spin_kick(key, kick));
                    let item = found.entry(outcome).or_insert((next, i, key));
                    if next < item.0 {
                        *item = (next, i, key)
                    }
                }
                if next < *slot {
                    *slot = next;
                    queue.push(Reverse((next, nodes.len(), new)));
                    nodes.push(Node {
                        pose: to,
                        parent: i,
                        key,
                    })
                }
            }
        }
        let routes = found
            .into_iter()
            .map(|((cells, spin), (_, i, key))| Landing {
                cells,
                spin,
                path: if key == 0 {
                    "H".to_string()
                } else {
                    path(&nodes, i, key)
                },
            })
            .collect();
        Batch {
            routes,
            nodes: work,
            stop,
        }
    }
}

fn outcome(m: &Landing) -> Value {
    json!({"path":m.path,"cells":m.cells,"spin":label(m.spin)})
}

impl Task {
    /// Recheck a suffix against cells only. This must not rely on the
    /// planner's masks, hard drop shortcut, costs or dominance relation.
    fn verify(&self, m: &Landing, trace: bool) -> Result<(Pose, Cost, Vec<Value>), String> {
        let mut flight = self.start;
        let mut cost = [0; 4];
        let mut steps = vec![];
        for key in m.path.strip_suffix('H').ok_or("缺少硬降")?.bytes() {
            if !self.rotations.actions().contains(&key) {
                return Err("路径含未许可按键".into());
            }
            let airborne = fits_cells(&self.now, &self.forms, flight.pose.offset(0, -1));
            cost = add(cost, flight.dropping, airborne, key);
            flight =
                advance(flight, key, &self.now, self.piece, &self.forms).ok_or("逐格复验失败")?;
            if trace {
                steps.push(json!({"key":char::from(key),"pose":position(flight.pose)}))
            }
        }
        while fits_cells(&self.now, &self.forms, flight.pose.offset(0, -1)) {
            flight.pose.y -= 1;
            flight.kick = 0
        }
        if cells(&self.forms, flight.pose) != m.cells
            || classify(&self.now, self.piece, flight.pose, flight.kick) != m.spin
        {
            return Err("逐格复验的落点或旋消不符".into());
        }
        if trace {
            steps.push(json!({"key":"H","pose":position(flight.pose)}))
        }
        Ok((flight.pose, cost, steps))
    }

    fn result(&self, batch: Batch) -> Result<Value, String> {
        use crate::engine::features::{holes, peak};
        let same = |m: &Landing| self.goal == Some((m.cells, m.spin));
        // If the target is no longer reachable, choose only among newly
        // generated witnesses. Protect a known next spawn before preferring
        // a target, then prioritize a low, clearable surface.
        let limits = matches!(batch.stop, "deadline" | "max_nodes");
        let m = batch
            .routes
            .iter()
            .min_by_key(|m| {
                let mut after = self.now;
                let lines = after.lock(m);
                (
                    self.next.is_some_and(|p| !can_spawn(&after, p)),
                    !same(m),
                    peak(&after),
                    holes(&after, None),
                    Reverse(lines),
                    m.path.len(),
                    m.cells,
                    m.spin,
                )
            })
            .ok_or("找不到可执行输入")?;
        let (locked, [stops, sections, inputs, soft], steps) = self.verify(m, self.trace)?;
        let mut after = self.now;
        let lines = after.judge(m)?;
        let next_safe = self.next.map(|piece| can_spawn(&after, piece));
        let matched = same(m);
        let reason = if matched {
            if self.shift.is_some_and(|n| n > 0) {
                "rise"
            } else {
                "target"
            }
        } else if limits && m.path == "H" {
            "hard_drop"
        } else if self.requested {
            "replan"
        } else {
            "surface"
        };
        let cost = match self.priority {
            Priority::Inputs => "inputs",
            Priority::Soft => "soft",
            Priority::Segments => "segments",
        };
        let mut result = json!({
            "path":m.path,"cells":m.cells,"spin":label(m.spin),"matched":matched,"reason":reason,
            "pose":position(self.start.pose),"locked_pose":position(locked),"pose_mismatch":self.mismatch,
            "rise":self.shift,"lines":lines,"next_safe":next_safe,"verified":true,
            "mode":if self.fast{"fast"}else{"complete"},"cost":cost,
            "metrics":{"inputs":m.path.len(),"soft":soft,"sections":sections,"stops":stops,"non_drop":inputs},
            "complete":batch.stop=="complete","stop":batch.stop,"nodes":batch.nodes,
            "candidates":batch.routes.len(),"optimal":!limits && matched
        });
        if self.trace {
            result["trace"] = Value::Array(steps)
        }
        if self.enumerate {
            let mut landings = Vec::with_capacity(batch.routes.len());
            for landing in &batch.routes {
                let (_, [stops, sections, inputs, soft], _) = self.verify(landing, false)?;
                let mut row = outcome(landing);
                row["metrics"] = json!({"inputs":landing.path.len(),"soft":soft,"sections":sections,"stops":stops,"non_drop":inputs});
                landings.push(row)
            }
            result["landings"] = Value::Array(landings);
        }
        Ok(result)
    }
}

/// Plan and replay the remaining input for an active Jstris piece. The
/// optional prefix excludes the Hold decision and may not include a lock.
pub fn execute(request: &Value) -> Result<Value, String> {
    let task = Task::parse(request)?;
    task.result(task.search())
}

#[cfg(test)]
mod tests;
