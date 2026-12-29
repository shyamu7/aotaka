//! Compare the legal sets on the same pre-lock board. The colors marking
//! incoming garbage are available to the reviewer only, not the planner.
use super::*;
use crate::{Piece, Spin, moves::Rotations};
use std::collections::{BTreeMap, BTreeSet};

type Outcome = ([(u8, u8); 4], Spin);

#[derive(Default)]
struct Options {
    ordinary_clear: bool,
    ordinary_dig: bool,
    ordinary_attack: u8,
    extra: Vec<(bool, Piece, Outcome)>,
}

fn garbage_rows(me: &Player) -> u64 {
    let mut garbage = 0u64;
    for (y, row) in me.cells.iter().enumerate() {
        if row.contains(&Some('G')) {
            garbage |= 1u64 << y;
        }
    }
    garbage
}

/// For each rotation button separately, is *any* dig or continuation
/// still possible? Both active and Hold options stay available, with all
/// remaining inputs and any number of moves. No planner or future data.
pub(in crate::arena) fn essential(
    me: &Player,
    action: &str,
    cells: &[(u8, u8); 4],
    half: bool,
) -> (String, String) {
    let mut dig = String::new();
    let mut ren = String::new();
    let mut board = me.board;
    let rows = board.lock_rows(cells);
    if rows == 0 {
        return (dig, ren);
    }
    let garbage = garbage_rows(me);
    let dug = rows & garbage != 0;
    let continued = me.chain.streak > 0;
    if !dug && !continued {
        return (dig, ren);
    }
    let queue = me.supply.visible();
    let swap = me.supply.held.unwrap_or(queue[1]);
    let policy = if half {
        Rotations::Jstris180
    } else {
        Rotations::Quarter
    };
    for &key in b"ACF" {
        // An unused key cannot be necessary. The logged move is a witness.
        if !action.as_bytes().contains(&key) {
            continue;
        }
        let (mut need_dig, mut need_ren) = (dug, continued);
        for piece in [queue[0], swap] {
            for mv in policy.omitting(&me.board, piece, key) {
                let mut board = me.board;
                let clear = board.lock_rows(&mv.cells);
                need_ren &= clear == 0;
                need_dig &= clear & garbage == 0;
                if !need_dig && !need_ren {
                    break;
                }
            }
            if (!need_dig && !need_ren) || swap == queue[0] {
                break;
            }
        }
        if need_dig {
            dig.push(char::from(key));
        }
        if need_ren {
            ren.push(char::from(key));
        }
    }
    (dig, ren)
}

fn opportunities(me: &Player) -> Options {
    let mut result = Options::default();
    let queue = me.supply.visible();
    let current = queue[0];
    let swap = me.supply.held.unwrap_or(queue[1]);
    let garbage = garbage_rows(me);
    for (held, piece) in [(false, current), (true, swap)] {
        if held && piece == current {
            continue;
        }
        let mut ordinary = BTreeSet::new();
        moves::for_each_lock(&me.board, piece, |cells, spin| {
            ordinary.insert((cells, spin));
            let mut board = me.board;
            let rows = board.lock_rows(&cells);
            if rows != 0 {
                result.ordinary_clear = true;
                result.ordinary_dig |= rows & garbage != 0;
                let mut chain = me.chain;
                let attack = chain.score(rows.count_ones() as u8, spin, board == Board::default());
                result.ordinary_attack = result.ordinary_attack.max(attack.total());
            }
        });
        Rotations::Jstris180.for_each_lock(&me.board, piece, |cells, spin| {
            if !ordinary.contains(&(cells, spin)) {
                result.extra.push((held, piece, (cells, spin)));
            }
        });
    }
    result
}

fn paths(me: &Player, added: &Options) -> Result<Vec<(String, Lock, bool)>, String> {
    let mut out = Vec::new();
    for &(hold, piece, (cells, spin)) in &added.extra {
        let mv = Rotations::Jstris180
            .generate(&me.board, piece)
            .into_iter()
            .find(|m| m.cells == cells && m.spin == spin && m.path.contains('F'))
            .ok_or("后续层 180° 落点缺少首手动作")?;
        let action = format!("{}{}", if hold { 'S' } else { 'P' }, mv.path);
        let mut after = me.clone();
        let lock = after.lock(me.next, &action)?;
        out.push((action, lock, after.dead));
    }
    Ok(out)
}

pub(super) struct Probe {
    pub kind: &'static str,
    pub alternatives: Vec<(String, String, Value)>,
}

/// Pick all *new* clearing placements. Garbage color labels the stratum
/// offline but cannot affect ranking or the ordinary planner's decision.
pub(super) fn clear_probe(me: &Player) -> Result<Option<Probe>, String> {
    let options = opportunities(me);
    let mut clears = paths(me, &options)?;
    clears.retain(|(_, lock, _)| lock.lines > 0);
    if clears.is_empty() {
        return Ok(None);
    }
    clears.sort_by(|(a, l, _), (b, r, _)| {
        (r.raw, r.lines)
            .cmp(&(l.raw, l.lines))
            .then_with(|| (a.len(), a).cmp(&(b.len(), b)))
    });
    let only_dig = !options.ordinary_dig && clears.iter().any(|(_, e, _)| e.dug > 0);
    let ren = me.chain.streak > 0;
    let kind = match (only_dig, ren && !options.ordinary_clear) {
        (true, true) => "only-both",
        (true, false) => "only-dig",
        (false, true) => "only-ren",
        _ if clears[0].1.raw > options.ordinary_attack => "higher-attack",
        _ if ren => "extra-ren",
        _ => "extra-clear",
    };
    let alternatives = clears
        .into_iter()
        .enumerate()
        .map(|(i, (action, l, _))| {
            let name = if i == 0 {
                "flip".into()
            } else {
                format!("flip-{}", i + 1)
            };
            let detail = json!({"action":action,"forced":true,"first":super::first_lock(&l)});
            (name, action, detail)
        })
        .collect();
    Ok(Some(Probe { kind, alternatives }))
}

pub(super) fn same_placement(p: &Player, left: &str, right: &str) -> bool {
    if left == right {
        return true;
    }
    if left.as_bytes().first() != right.as_bytes().first() {
        return false;
    }
    let queue = p.supply.visible();
    let piece = if left.starts_with('P') {
        queue[0]
    } else {
        p.supply.held.unwrap_or(queue[1])
    };
    let outcome = |a: &str| moves::replay(&p.board, piece, &a[1..]).map(|m| (m.cells, m.spin));
    outcome(left).is_some_and(|l| Some(l) == outcome(right))
}

#[derive(Default)]
struct Audit {
    totals: BTreeMap<&'static str, u32>,
    events: Vec<Value>,
    critical: Vec<Value>,
}

impl Audit {
    fn count(&mut self, key: &'static str, when: bool) {
        *self.totals.entry(key).or_default() += u32::from(when);
    }

    fn observe(&mut self, p: &Player, action: &str, enabled: bool) -> Result<(), String> {
        let available = opportunities(p);
        let extra = paths(p, &available)?;
        let played = p.clone().lock(p.next, action)?;
        let ren = p.chain.streak > 0;
        let clear = played.lines > 0;
        let half = action.contains('F');
        let piece = played.piece.unwrap();
        let mv = moves::replay(&p.board, piece, &action[1..]).ok_or("无效旋转路径")?;
        let required = half
            && available
                .extra
                .iter()
                .any(|&(_, t, result)| t == piece && result == (mv.cells, mv.spin));
        let (dig, combo) = essential(p, action, &mv.cells, enabled);
        if !dig.is_empty() || !combo.is_empty() {
            self.critical.push(json!({"turn":p.locks+1,"now":p.next,
                "piece":format!("{piece:?}"),"action":action,"streak":p.chain.streak,
                "lines":played.lines,"dug":played.dug,"attack":played.raw,"sent":played.sent,
                "dig_needs":dig,"ren_needs":combo}));
        }
        let more_clear = extra.iter().any(|(_, e, _)| e.lines != 0);
        let more_dig = extra.iter().any(|(_, e, _)| e.dug != 0);
        let only_clear = more_clear && !available.ordinary_clear;
        let only_dig = more_dig && !available.ordinary_dig;
        let attack = extra
            .iter()
            .any(|(_, e, _)| e.raw > available.ordinary_attack);
        self.count("locks", true);
        self.count("ren_in", ren);
        self.count("continued", ren && clear);
        self.count("dug", played.dug != 0);
        self.count("used_cw", action.contains('C'));
        self.count("used_ccw", action.contains('A'));
        self.count("used_half", half);
        self.count("cw_dig", action.contains('C') && played.dug > 0);
        self.count("ccw_dig", action.contains('A') && played.dug > 0);
        self.count("half_dig", half && played.dug > 0);
        self.count("cw_ren", action.contains('C') && ren && clear);
        self.count("ccw_ren", action.contains('A') && ren && clear);
        self.count("half_ren", half && ren && clear);
        self.count("used_only_cw_dig", dig.contains('C'));
        self.count("used_only_ccw_dig", dig.contains('A'));
        self.count("used_only_cw_ren", combo.contains('C'));
        self.count("used_only_ccw_ren", combo.contains('A'));
        self.count("required", required);
        self.count("required_clear", required && clear);
        self.count("required_dig", required && played.dug > 0);
        self.count("required_ren", required && ren && clear);
        self.count("extra", !extra.is_empty());
        self.count("extra_clear", more_clear);
        self.count("extra_dig", more_dig);
        self.count("extra_ren", more_clear && ren);
        self.count("higher_attack", attack);
        self.count("only_clear", only_clear);
        self.count("only_dig", only_dig);
        self.count("only_ren", only_clear && ren);
        self.count("used_only_clear", only_clear && clear);
        self.count("used_only_dig", only_dig && played.dug != 0);
        self.count("used_only_ren", only_clear && ren && clear);
        if dig.contains('F') != (only_dig && played.dug > 0)
            || combo.contains('F') != (only_clear && ren && clear)
        {
            return Err("首手与后续层对挖掘或续连的判断不一致".into());
        }
        if !extra.is_empty() {
            let choices: Vec<_> = extra.iter().map(|(a,e,dead)| json!({
                "action":a,"piece":format!("{:?}", e.piece.unwrap()),"spin":e.spin.map(|s|format!("{s:?}")),
                "lines":e.lines,"dug":e.dug,"attack":e.raw,"sent":e.sent,"rise":e.rise,"dead":dead
            })).collect();
            self.events.push(json!({
                "turn":p.locks+1,"now":p.next,"streak":p.chain.streak,"pending":p.meter.pending(),
                "due":p.meter.due(p.next),"height":height(&p.board),"b2b":p.chain.b2b,
                "action":action,"lines":played.lines,"dug":played.dug,"attack":played.raw,"sent":played.sent,
                "requires_180":required,"quarter_clear":available.ordinary_clear,"quarter_dig":available.ordinary_dig,
                "quarter_attack":available.ordinary_attack,"extra":choices
            }));
        }
        Ok(())
    }
}

/// Compare both input sets at each real lock, including a possible Hold.
/// `only_ren` asks if *no* quarter-turn clear was available with either piece.
pub fn rotation_windows(log: &str) -> Result<Value, String> {
    let (seed, clock, events) = recorded(log)?;
    let mut pair = clock.players(seed)?;
    let mut audit = [Audit::default(), Audit::default()];
    for line in events.take_while(|l| !l.starts_with("end ")) {
        let actions = recorded_actions(line);
        for i in 0..2 {
            if actions[i] != "-" {
                audit[i].observe(&pair[i], actions[i], clock.half_turns & (1 << i) != 0)?;
            }
        }
        let now = pair[0].next.min(pair[1].next);
        advance(&mut pair, now, actions)?;
    }
    Ok(
        json!({"seed":seed, "mode":"rotations", "periods":clock.periods_ms(),
        "phase_ms":clock.phase,"half_turns":clock.half_turns,
        "sides":audit.map(|a|json!({"totals":a.totals,"events":a.events,"critical":a.critical}))}),
    )
}
