//! Simulation time is independent of the CPU time spent finding moves.
use crate::{
    Board, bot, moves,
    opponent::Opponent,
    rules::{Chain, Meter},
    search,
    supply::{Stream, Supply},
};
use std::fmt::Write;

const PERIOD: u32 = 500;
const LIMIT: u32 = 180_000;
const VERSION: &str = "tm-local-v1";

struct Player {
    board: Board,
    cells: [[Option<char>; 10]; 40],
    supply: Supply,
    holes: Stream,
    chain: Chain,
    meter: Meter,
    next: u32,
    dead: bool,
    locks: u32,
    raw: u32,
    sent: u32,
}

impl Player {
    fn new(seed: u64, offset: u32) -> Self {
        Self {
            board: Board::default(),
            cells: [[None; 10]; 40],
            supply: Supply::new(seed),
            holes: Stream(seed ^ 0xa51b_13ca_c788_b443),
            chain: Chain::default(),
            meter: Meter::default(),
            next: PERIOD + offset,
            dead: false,
            locks: 0,
            raw: 0,
            sent: 0,
        }
    }
    fn choose(
        &self,
        now: u32,
        config: Option<search::Config>,
        use_meter: bool,
    ) -> Result<String, String> {
        if self.next != now {
            return Ok("-".into());
        }
        if let Some(config) = config {
            return search::with_bag(
                self.supply.bag,
                &self.board,
                &self.supply.visible(),
                self.supply.held,
                self.chain,
                if use_meter { self.meter.pending() } else { 0 },
                config,
            )
            .map(|d| d.action)
            .ok_or_else(|| "搜索没有合法候选".into());
        }
        bot::choose(
            &self.board,
            self.supply.visible(),
            self.supply.held,
            self.chain,
        )
        .ok_or_else(|| "可出生但无候选落点".to_string())
    }
    fn lock(&mut self, now: u32, action: &str) -> Result<(u8, String), String> {
        if self.next != now {
            if action != "-" {
                return Err("非落块时刻存在动作".into());
            }
            return Ok((0, "wait".into()));
        }
        let hold = match action.as_bytes().first() {
            Some(b'P') => false,
            Some(b'S') => true,
            _ => return Err("动作前缀应为 P 或 S".into()),
        };
        let piece = self.supply.take(hold);
        let mv = moves::replay(&self.board, piece, &action[1..])
            .ok_or_else(|| format!("非法路径 {piece:?} {action}"))?;
        let lines = self.board.judge(&mv)?;
        let atk = self
            .chain
            .score(lines, mv.spin, self.board == Board::default());
        let raw = atk.total();
        let sent = self.meter.cancel(raw);
        let (up, overflow) = self.meter.insert(&mut self.board, now, lines > 0);
        // Preserve piece provenance for TBP start snapshots after a garbage rise.
        let label = format!("{piece:?}").chars().next();
        for &(x, y) in &mv.cells {
            self.cells[y as usize][x as usize] = label;
        }
        if lines > 0 {
            let mut dst = 0;
            for y in 0..40 {
                if self.cells[y].iter().any(Option::is_none) {
                    self.cells[dst] = self.cells[y];
                    dst += 1;
                }
            }
            self.cells[dst..].fill([None; 10]);
        }
        let shift = (up as usize).min(40);
        if shift > 0 {
            self.cells.copy_within(..40 - shift, shift);
            for y in 0..shift {
                self.cells[y] = std::array::from_fn(|x| self.board.occupied(x, y).then_some('G'));
            }
        }
        debug_assert!(
            (0..40)
                .all(|y| (0..10).all(|x| self.cells[y][x].is_some() == self.board.occupied(x, y)))
        );
        self.dead = overflow || !moves::can_spawn(&self.board, self.supply.visible()[0]);
        self.next += PERIOD;
        self.locks += 1;
        self.raw += u32::from(raw);
        self.sent += u32::from(sent);
        Ok((
            sent,
            format!(
                "{piece:?}/{:?} lines={lines} base={} b2b_bonus={} combo_bonus={} pc={} atk={raw} cancel={} send={sent} rise={up} dead={}",
                mv.spin,
                atk.base,
                atk.chain,
                atk.combo,
                atk.pc,
                raw - sent,
                self.dead
            ),
        ))
    }

    fn snapshot(&self) -> String {
        let mut s = format!(
            "held={:?} queue={:?} streak={} b2b={} pending={} packets={:?} cols=",
            self.supply.held,
            self.supply.visible(),
            self.chain.streak,
            self.chain.b2b,
            self.meter.pending(),
            self.meter.schedule()
        );
        for col in self.board.0 {
            write!(s, "{col:010x}").unwrap()
        }
        s
    }
}

/// Kept separate from the action log so the viewer can inspect a frame without
/// changing the replay result.
pub struct Report {
    pub log: String,
    pub summary: String,
    pub frame: Option<String>,
}

pub fn battle(seed: u64, phase_ms: u32) -> Result<Report, String> {
    run(seed, phase_ms, None, None, [None, None], None)
}

/// Beam on seat one against the frozen greedy policy or a TBP executable.
pub fn duel(seed: u64, width: usize, depth: usize, path: Option<&str>) -> Result<Report, String> {
    duel_with_weights(seed, width, depth, path, crate::Weights::default())
}

/// Both players get identical visibility and search limits, including no meter.
pub fn selfplay(seed: u64, profiles: [crate::Weights; 2]) -> Result<Report, String> {
    let configs = profiles.map(|weights| {
        Some(search::Config {
            weights,
            ..Default::default()
        })
    });
    run(seed, 0, None, None, configs, None)
}

pub fn duel_with_weights(
    seed: u64,
    width: usize,
    depth: usize,
    path: Option<&str>,
    weights: crate::Weights,
) -> Result<Report, String> {
    if !(1..=256).contains(&width) || !(1..=6).contains(&depth) {
        return Err("束宽 1–256，深度 1–6".into());
    }
    let mut remote = path.map(Opponent::launch).transpose()?;
    let result = run(
        seed,
        0,
        None,
        None,
        [
            Some(search::Config {
                width,
                depth,
                weights,
            }),
            None,
        ],
        remote.as_mut(),
    );
    if let Some(bot) = remote {
        eprintln!("P2={} resync={}", bot.name, bot.resets)
    }
    result
}

pub fn verify(log: &str, at_ms: Option<u32>) -> Result<Report, String> {
    let mut lines = log.lines();
    let header = lines.next().ok_or("空回放")?;
    let fields: Vec<_> = header.split_whitespace().collect();
    let [VERSION, seed, phase] = fields.as_slice() else {
        return Err("无效的回放版本或文件头".into());
    };
    let seed = seed.parse().map_err(|_| "无效种子")?;
    let phase = phase.parse().map_err(|_| "无效相位")?;
    run(seed, phase, Some(lines), at_ms, [None, None], None)
}

fn run(
    seed: u64,
    phase: u32,
    mut input: Option<std::str::Lines<'_>>,
    at_ms: Option<u32>,
    beam: [Option<search::Config>; 2],
    mut remote: Option<&mut Opponent>,
) -> Result<Report, String> {
    if phase >= PERIOD {
        return Err("相位必须在 0..=499 ms 之间".into());
    }
    let mut players = [
        Player::new(seed, 0),
        Player::new(seed ^ 0xd1b54a32d192ed03, phase),
    ];
    let mut log = format!("{VERSION} {seed} {phase}\n");
    let mut frame = at_ms.map(|_| render(&players, 0, "开局"));
    let mut now = 0;
    let winner = loop {
        let time = players[0].next.min(players[1].next);
        if time > LIMIT {
            break "draw-limit";
        }
        now = time;
        let expected = match input.as_mut() {
            Some(lines) => Some(lines.next().ok_or_else(|| format!("{now}ms 回放缺失"))?),
            None => None,
        };
        let forfeit = format!("{now} forfeit P2");
        if expected == Some(forfeit.as_str()) {
            writeln!(log, "{forfeit}").unwrap();
            break "P1 reason=P2-forfeit";
        }
        let actions = if let Some(line) = expected {
            let mut items = line.split_whitespace().skip(1);
            [
                items.next().unwrap_or("").to_string(),
                items.next().unwrap_or("").to_string(),
            ]
        } else {
            if let Some(bot) = remote.as_deref_mut() {
                let p = &players[1];
                bot.prepare(
                    &p.board,
                    p.supply.visible(),
                    p.supply.held,
                    p.chain,
                    &p.cells,
                )?;
            }
            let first = players[0].choose(now, beam[0], remote.is_none() && beam[1].is_none())?;
            let p = &players[1];
            let second = if let Some(bot) = remote.as_deref_mut() {
                let Some(action) = bot
                    .choose(&p.board, p.supply.visible(), p.supply.held)
                    .map_err(|e| format!("{now}ms {e}"))?
                else {
                    writeln!(log, "{forfeit}").unwrap();
                    break "P1 reason=P2-forfeit";
                };
                action
            } else {
                p.choose(now, beam[1], false)?
            };
            [first, second]
        };
        // No same-tick attack can affect the other player's choice or cancellation.
        let mut sent = [0; 2];
        let mut detail = [String::new(), String::new()];
        for (i, p) in players.iter_mut().enumerate() {
            (sent[i], detail[i]) = p
                .lock(now, &actions[i])
                .map_err(|e| format!("{now}ms P{} {e}", i + 1))?;
        }
        for (i, p) in players.iter_mut().enumerate() {
            if sent[1 - i] > 0 {
                p.meter.push(now, sent[1 - i], p.holes.below(10));
            }
        }
        let line = format!(
            "{now} {} {} | P1 {} {} | P2 {} {}",
            actions[0],
            actions[1],
            detail[0],
            players[0].snapshot(),
            detail[1],
            players[1].snapshot()
        );
        if expected.is_some_and(|e| e != line) {
            return Err(format!("{now}ms 事件或盘面与回放不符"));
        }
        writeln!(log, "{line}").unwrap();
        if at_ms.is_some_and(|t| t >= now) {
            frame = Some(render(
                &players,
                now,
                &format!(
                    "P1 {} {}\nP2 {} {}",
                    actions[0], detail[0], actions[1], detail[1]
                ),
            ))
        }
        match (players[0].dead, players[1].dead) {
            (true, true) => break "draw-double",
            (false, true) => break "P1",
            (true, false) => break "P2",
            _ => {}
        }
    };
    let mut summary = format!("winner={winner} time={now}ms");
    for (i, p) in players.iter().enumerate() {
        write!(
            summary,
            " | P{} locks={} attack={} sent={}",
            i + 1,
            p.locks,
            p.raw,
            p.sent
        )
        .unwrap();
    }
    let footer = format!("end {summary}");
    if let Some(mut lines) = input {
        if lines.next() != Some(&footer) || lines.next().is_some() {
            return Err("结束记录缺失、不一致或含额外数据".into());
        }
    }
    writeln!(log, "{footer}").unwrap();
    Ok(Report {
        log,
        summary,
        frame,
    })
}

fn render(players: &[Player; 2], now: u32, details: &str) -> String {
    let mut out = format!("t={now}ms\n{details}\n    P1            P2\n");
    let height = players
        .iter()
        .flat_map(|p| p.board.0)
        .map(|v| 64 - v.leading_zeros() as usize)
        .max()
        .unwrap()
        .max(20);
    for y in (0..height).rev() {
        for p in players {
            out.push('|');
            for x in 0..10 {
                out.push(if p.board.occupied(x, y) { '#' } else { '.' });
            }
            out.push_str("|  ");
        }
        out.push('\n');
    }
    writeln!(out, "+----------+  +----------+").unwrap();
    for (i, p) in players.iter().enumerate() {
        writeln!(
            out,
            "P{} hold={:?} current+next={:?} pending={} packets={:?} streak={} b2b={}",
            i + 1,
            p.supply.held,
            p.supply.visible(),
            p.meter.pending(),
            p.meter.schedule(),
            p.chain.streak,
            p.chain.b2b
        )
        .unwrap();
    }
    out
}

mod watch;
pub use watch::watch;
