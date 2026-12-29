//! Native offline tools only. Keep the legacy TBP command and streams untouched.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
    str::FromStr,
    time::Instant,
};
use tetrisbot::tgm::{
    Action, Block, ButtonFrame, Config, Controls, Medals, Mode, Policy, Position, RoundsEstimate,
    Style, shiranui, suggest, trace,
};

const HELP: &str = "tetrisbot tgm · 离线决策实验
  run     <shirase|ti-master|ae-master> [--seed N] [--limit N] [--trace 新文件] [--samples]
  verify  <回放.jsonl|->   也可从标准输入读取
  versus-frames <回放.jsonl>   核验 SHIRANUI 并导出每个时刻的双人盘面和落块
  rounds  --rewind-level N [--finish-ice N]  按成功返场估算本篇 MASTER 称号
  suggest <模式>     stdin 读取 JSON，输出建议和逐帧路径。也支持 shiranui
  confirm <模式>     核对入场姿态 observed_spawn，确认后返回剩余的逐帧输入
                     --controls 核对 observed_buttons 和姿态，只返回下一帧
  recover <模式>     --controls 根据 observed_buttons 和 observed_frame 重算当前块
  stream  <模式>     常驻按键核对，每行 JSON 包含 id、op、data，可指定 window_us
  judge   <模式>     stdin 读取同一局面和 action，--frames 附带每帧朝向和坐标
  versus             SHIRANUI 配对 BO3，双方交换供给，可选 --trace 新文件
  通用      --style ars|srs  --level N  --state 局面.json
  按键      --controls [--das N] [--arr N] [--lead N] [--single-turn]  帧数 1..32
  搜索      --width 1..128  --depth 1..7  --nodes N  --budget-us N  --policy safe|target
            --adaptive 平时最多 8 × 3，危险或大块片尾默认最多 12 × 5
  供给      --previews N    Ti 0..3，AE 0..6
  AE        --legacy  --diagonals  --no-hold
  AE MASTER --practice  --medals AC,四消,旋消,Pikii
  对战      --seed N  --opponent safe|target  --opponent-style ars|srs
            --delay-frames N  --round-frames 1..7200
  观测示例  {\"visible\":[{\"piece\":\"T\"},{\"piece\":\"I\"}],\"position\":{\"level\":300}}
  详见 docs/tgm-steam.md。只使用本地数据，不连接游戏。";

struct Options(Vec<String>);
impl Options {
    fn flag(&mut self, k: &str) -> bool {
        if let Some(i) = self.0.iter().position(|a| a == k) {
            self.0.remove(i);
            true
        } else {
            false
        }
    }

    fn take(&mut self, k: &str) -> Result<Option<String>, String> {
        let Some(i) = self.0.iter().position(|a| a == k) else {
            return Ok(None);
        };
        if self.0.get(i + 1).is_none_or(|s| s.starts_with("--")) {
            return Err(format!("{k} 需要参数"));
        }
        self.0.remove(i);
        Ok(Some(self.0.remove(i)))
    }

    fn get<T: FromStr>(&mut self, k: &str, default: T) -> Result<T, String> {
        match self.take(k)? {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| format!("{k} 参数无效")),
        }
    }

    fn style(&mut self, k: &str, default: Style) -> Result<Style, String> {
        match self.take(k)?.as_deref() {
            Some("ars") => Ok(Style::Ars),
            Some("srs") => Ok(Style::Srs),
            None => Ok(default),
            _ => Err(format!("{k} 只支持 ars 或 srs")),
        }
    }

    fn policy(&mut self, k: &str, default: Policy) -> Result<Policy, String> {
        match self.take(k)?.as_deref() {
            Some("target") => Ok(Policy::Target),
            Some("safe") => Ok(Policy::Safe),
            None => Ok(default),
            _ => Err(format!("{k} 只支持 safe 或 target")),
        }
    }

    fn controls(&mut self, existing: Option<Controls>) -> Result<Option<Controls>, String> {
        if !self.flag("--controls") && existing.is_none() {
            return Ok(None);
        }
        let mut c = existing.unwrap_or_default();
        if let Some(value) = self.take("--das")? {
            c.das = Some(value.parse().map_err(|_| "--das 参数无效")?);
        }
        c.arr = self.get("--arr", c.arr)?;
        c.lead = self.get("--lead", c.lead)?;
        c.single |= self.flag("--single-turn");
        c.validate()?;
        Ok(Some(c))
    }

    fn config(&mut self) -> Result<Config, String> {
        let d = if self.flag("--adaptive") {
            Config::adaptive()
        } else {
            Config::default()
        };
        let c = Config {
            width: self.get("--width", d.width)?,
            depth: self.get("--depth", d.depth)?,
            adaptive: d.adaptive,
            nodes: self.get("--nodes", 0)?,
            budget_us: self.get("--budget-us", 0)?,
            policy: self.policy("--policy", d.policy)?,
        };
        c.validate()?;
        Ok(c)
    }

    fn finish(self) -> Result<(), String> {
        if let Some(v) = self.0.first() {
            return Err(format!("未知、重复或不适用的参数 {v}"));
        }
        Ok(())
    }
}

fn open(path: &str) -> Result<BufReader<File>, String> {
    File::open(path)
        .map(BufReader::new)
        .map_err(|e| format!("{path} {e}"))
}

fn emit<T: Serialize>(v: &T) -> Result<(), String> {
    let mut out = io::stdout().lock();
    serde_json::to_writer(&mut out, v).map_err(|e| e.to_string())?;
    writeln!(&mut out).map_err(|e| e.to_string())
}

fn versus(mut opts: Options) -> Result<(), String> {
    let cfg = opts.config()?;
    let other = Config {
        policy: opts.policy("--opponent", Policy::Safe)?,
        ..cfg
    };
    let style = opts.style("--style", Style::Srs)?;
    let styles = [style, opts.style("--opponent-style", style)?];
    let seed = opts.get("--seed", 42)?;
    let rules = shiranui::Rules {
        controls: opts.controls(None)?,
        previews: opts.get("--previews", 6)?,
        no_hold: opts.flag("--no-hold"),
        diagonals: opts.flag("--diagonals"),
        legacy: opts.flag("--legacy"),
        delay_frames: opts.get("--delay-frames", 0)?,
        round_frames: opts.get("--round-frames", 7200)?,
    };
    let path = opts.take("--trace")?;
    opts.finish()?;
    if let Some(path) = path {
        shiranui::validate(rules, [cfg, other])?;
        let mut out = BufWriter::new(File::create_new(&path).map_err(|e| format!("{path} {e}"))?);
        emit(&shiranui::record(
            seed,
            styles,
            [cfg, other],
            rules,
            &mut out,
        )?)
    } else {
        emit(&shiranui::paired(seed, styles, [cfg, other], rules)?)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    visible: Vec<Block>,
    position: Option<Value>,
    action: Option<Action>,
    observed_spawn: Option<ObservedSpawn>,
    observed_frame: Option<ObservedSpawn>,
    observed_buttons: Option<Vec<ButtonFrame>>,
}

// A missing orientation is not evidence of rotation zero. Even identical
// occupied cells can have different kick tables on the next frame.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObservedBlock {
    piece: tetrisbot::Piece,
    turn: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ObservedSpawn {
    frame: u32,
    block: ObservedBlock,
    cells: [(u8, u8); 4],
}

fn confirm(s: Position, data: Observation) -> Result<Value, String> {
    let action = data.action.ok_or("confirm 需要 action")?;
    let (_, event, frames) = s.play_with_frames(&data.visible, &action)?;
    if s.controls.is_some() {
        if data.observed_spawn.is_some() && data.observed_frame.is_some() {
            return Err("只提供一种姿态观测".into());
        }
        let schedule = s.button_schedule(&data.visible, &action)?;
        let spawn = data.observed_spawn.is_some();
        let observed = data.observed_spawn.or(data.observed_frame);
        let history = data.observed_buttons.as_deref();
        let n = history.map_or(0, <[ButtonFrame]>::len);
        let frame = if spawn {
            frames.first()
        } else {
            n.checked_sub(s.entry as usize)
                .and_then(|index| frames.get(index))
        };
        let status = match (observed, history) {
            _ if event.expired => "Expired",
            (Some(obs), Some(samples)) if obs.block.turn.is_some() => {
                let buttons_ok = (!spawn || n == s.entry as usize)
                    && n <= schedule.len()
                    && schedule.iter().zip(samples).all(|(a, b)| a.matches(b));
                if !buttons_ok || !obs.matches(frame) {
                    "Mismatch"
                } else if n == schedule.len() {
                    "Locked"
                } else {
                    "Match"
                }
            }
            _ => "Unknown",
        };
        let next = if status == "Match" {
            schedule.get(n)
        } else {
            None
        };
        return Ok(json!({"status":status,"expected":frame,"next":next,"inputs":null}));
    }
    if data.observed_buttons.is_some() || data.observed_frame.is_some() {
        return Err("按键与活动帧核对需要 --controls".into());
    }
    let expected = frames.get(usize::from(action.pre_hold_irs.is_some()));
    let status = match (expected, data.observed_spawn) {
        _ if event.expired => "Expired",
        (Some(pose), Some(observed)) if observed.block.turn.is_some() => {
            if observed.matches(Some(pose)) {
                "Match"
            } else {
                "Mismatch"
            }
        }
        _ => "Unknown",
    };
    let inputs = (status == "Match").then_some(&action.path.inputs);
    Ok(json!({"status":status,"expected":expected,"inputs":inputs}))
}

impl ObservedSpawn {
    fn matches(mut self, expected: Option<&tetrisbot::tgm::Frame>) -> bool {
        self.cells.sort_unstable();
        expected.is_some_and(|pose| {
            self.frame == pose.frame
                && self.block.piece == pose.block.piece
                && self.block.turn == Some(pose.block.turn)
                && self.cells == pose.cells
        })
    }
}

fn overlay(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(d), Value::Object(m)) => {
            for (key, value) in m {
                overlay(d.entry(key).or_insert(Value::Null), value);
            }
        }
        (out, value) => *out = value,
    }
}

fn position(
    mode: Mode,
    opts: &mut Options,
    input: Option<Value>,
    profile: Option<Controls>,
) -> Result<Position, String> {
    let ti = matches!(mode, Mode::TiMaster | Mode::Shirase);
    let base = Position::new(mode, if ti { Style::Ars } else { Style::Srs }, 0);
    let mut value = serde_json::to_value(base).map_err(|e| e.to_string())?;
    if let Some(path) = opts.take("--state")? {
        let data = serde_json::from_reader(open(&path)?).map_err(|e| format!("{path} {e}"))?;
        overlay(&mut value, data);
    }
    if let Some(data) = input {
        overlay(&mut value, data);
    }
    let mut s: Position = serde_json::from_value(value).map_err(|e| e.to_string())?;
    if s.mode != mode {
        return Err("局面与指定的模式不符".into());
    }
    s.style = opts.style("--style", s.style)?;
    s.controls = opts.controls(s.controls)?;
    if let Some(c) = profile {
        if s.controls.is_some_and(|settings| settings != c) {
            return Err("局面的按键设置与 stream 启动参数不一致".into());
        }
        s.controls = Some(c);
    }
    s.level = opts.get("--level", s.level)?;
    if mode == Mode::Shirase && s.level == 1300 && s.phase == tetrisbot::tgm::Phase::Playing {
        s.phase = tetrisbot::tgm::Phase::Big;
    }
    if !ti {
        s.no_hold |= opts.flag("--no-hold");
        s.legacy |= opts.flag("--legacy");
        s.diagonals |= opts.flag("--diagonals");
    }
    if mode == Mode::AeMaster {
        s.ae.practice |= opts.flag("--practice");
        if let Some(v) = opts.take("--medals")? {
            let parts: Vec<u16> = v
                .split(',')
                .map(|n| n.parse().map_err(|_| "奖章数无效"))
                .collect::<Result<_, _>>()?;
            let [ac, quads, spins, pikii] = parts[..] else {
                return Err("需要四种奖章数".into());
            };
            s.ae.medals = Medals {
                ac,
                quads,
                spins,
                pikii,
            };
        }
    }
    s.validate()?;
    Ok(s)
}

fn solo(mode: Mode, mut opts: Options) -> Result<(), String> {
    if mode == Mode::Shiranui {
        return Err("SHIRANUI 对战使用 tgm versus".into());
    }
    let s = position(mode, &mut opts, None, None)?;
    let seed = opts.get("--seed", 42)?;
    let cfg = opts.config()?;
    let max = if matches!(mode, Mode::Shirase | Mode::TiMaster) {
        3
    } else {
        6
    };
    let previews = opts.get("--previews", max)?;
    let limit = opts.get("--limit", 3000)?;
    let path = opts.take("--trace")?;
    let samples = opts.flag("--samples");
    opts.finish()?;
    if previews > max || !(1..=1_000_000).contains(&limit) || s.phase.terminal() {
        return Err("预览数、落块上限或初始阶段无效".into());
    }
    let mut writer = path
        .map(|p| {
            File::create_new(&p)
                .map(BufWriter::new)
                .map_err(|e| format!("{p} {e}"))
        })
        .transpose()?;
    let r = trace::run(
        s,
        seed,
        previews,
        cfg,
        limit,
        writer.as_mut().map(|w| w as &mut dyn Write),
    )?;
    if let Some(mut out) = writer {
        out.flush().map_err(|e| e.to_string())?;
    }
    report(&r, samples)
}

// Derived data belongs to the CLI response, not the recorded v1 footer.
fn report(r: &trace::Report, samples: bool) -> Result<(), String> {
    let estimate = r.position.rounds_estimate();
    if estimate.is_none() && !samples {
        return emit(r);
    }
    let mut v = serde_json::to_value(r).map_err(|e| e.to_string())?;
    if let Some(rank) = estimate {
        v["rounds_estimate"] = json!(rank);
    }
    if samples {
        v["latencies_us"] = json!(r.latencies_us);
    }
    emit(&v)
}

fn rounds(mut opts: Options) -> Result<(), String> {
    let level = opts
        .take("--rewind-level")?
        .ok_or("rounds 需要 --rewind-level")?
        .parse()
        .map_err(|_| "回退等级无效")?;
    let ice = opts
        .take("--finish-ice")?
        .map(|s| s.parse())
        .transpose()
        .map_err(|_| "冰格数无效")?;
    opts.finish()?;
    emit(&RoundsEstimate::for_clear(level, ice)?)
}

fn verify(reader: impl BufRead) -> Result<(), String> {
    let (version, input) = trace::inspect(reader)?;
    if version.starts_with("tgm-versus-") {
        emit(&shiranui::verify(input)?)
    } else {
        report(&trace::verify(input)?, false)
    }
}

pub fn run(args: &[String]) -> Result<(), String> {
    let Some((cmd, args)) = args.split_first() else {
        println!("{HELP}");
        return Ok(());
    };
    match cmd.as_str() {
        "--help" | "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        "verify" if args == ["-"] => return verify(io::stdin().lock()),
        "verify" if args.len() == 1 => return verify(open(&args[0])?),
        "versus-frames" if args.len() == 1 => {
            let (summary, ticks) = shiranui::timeline(open(&args[0])?)?;
            return emit(&json!({"seed":summary[0].seed, "summary": summary, "ticks": ticks}));
        }
        "rounds" => return rounds(Options(args.to_vec())),
        "versus" => return versus(Options(args.to_vec())),
        "suggest" | "confirm" | "recover" | "judge" | "run" | "stream" => {}
        _ => return Err(HELP.into()),
    }
    let (name, args) = args.split_first().ok_or(HELP)?;
    let mode = match name.as_str() {
        "shirase" => Mode::Shirase,
        "ti-master" => Mode::TiMaster,
        "ae-master" => Mode::AeMaster,
        "shiranui" => Mode::Shiranui,
        _ => return Err(HELP.into()),
    };
    let mut opts = Options(args.to_vec());
    if cmd == "run" {
        return solo(mode, opts);
    }
    if cmd == "stream" {
        return stream(mode, opts);
    }
    let mut data: Observation =
        serde_json::from_reader(io::stdin().lock()).map_err(|e| e.to_string())?;
    let s = position(mode, &mut opts, data.position.take(), None)?;
    let cfg = if matches!(cmd.as_str(), "suggest" | "recover") {
        opts.config()?
    } else {
        Config::default()
    };
    let frames = cmd == "judge" && opts.flag("--frames");
    opts.finish()?;
    emit(&query(cmd, s, data, cfg, frames)?)
}

fn query(
    cmd: &str,
    s: Position,
    data: Observation,
    cfg: Config,
    frames: bool,
) -> Result<Value, String> {
    if cmd == "recover" {
        use tetrisbot::tgm::{Frame, Recovery, recover};
        if s.controls.is_none() || data.action.is_some() || data.observed_spawn.is_some() {
            return Err("recover 需要 --controls、实际按键和当前姿态，不接受旧动作".into());
        }
        let stop = |status: &str| Ok(json!({"status":status,"next":null,"action":null}));
        let (Some(obs), Some(samples)) = (data.observed_frame, data.observed_buttons) else {
            return stop("Unknown");
        };
        let Some(turn) = obs.block.turn else {
            return stop("Unknown");
        };
        let pose = Frame {
            frame: obs.frame,
            block: Block {
                piece: obs.block.piece,
                turn,
            },
            cells: obs.cells,
        };
        return match recover(&s, &data.visible, cfg, &samples, pose)? {
            Recovery::Mismatch => stop("Mismatch"),
            Recovery::Locked => stop("Locked"),
            Recovery::Expired => stop("Expired"),
            Recovery::NoRoute => stop("NoRoute"),
            Recovery::Replanned(plan, next) => {
                let mut v = json!(plan);
                v["status"] = json!("Replanned");
                v["next"] = json!(next);
                Ok(v)
            }
        };
    }
    if cmd == "confirm" {
        return confirm(s, data);
    }
    if data.observed_spawn.is_some()
        || data.observed_buttons.is_some()
        || data.observed_frame.is_some()
    {
        return Err("观测数据仅用于 confirm 和 recover".into());
    }
    if cmd == "judge" {
        let action = data.action.ok_or("judge 需要 action")?;
        let (next, event, samples) = if frames {
            let (next, event, samples) = s.play_with_frames(&data.visible, &action)?;
            (next, event, Some(samples))
        } else {
            let (next, event) = s.play(&data.visible, &action)?;
            (next, event, None)
        };
        let mut result = json!({"position":next,"event":event});
        if s.controls.is_some() {
            result["schedule"] = json!(s.button_schedule(&data.visible, &action)?);
        }
        if let Some(samples) = samples {
            result["frames"] = json!(samples);
        }
        if let Some(rank) = next.rounds_estimate() {
            result["rounds_estimate"] = json!(rank);
        }
        Ok(result)
    } else {
        if data.action.is_some() {
            return Err("suggest 不接受预填的 action".into());
        }
        let suggestion = suggest(&s, &data.visible, cfg)?;
        if s.controls.is_some()
            && let Some(ref plan) = suggestion
        {
            let mut out = json!(plan);
            out["schedule"] = json!(s.button_schedule(&data.visible, &plan.action)?);
            return Ok(out);
        }
        Ok(json!(suggestion))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    id: u64,
    op: String,
    data: Observation,
    window_us: Option<u64>,
}

// No implicit last pose or last plan. A rejected row must never leak an
// executable command or poison the next observation.
fn reply(mode: Mode, controls: Controls, mut cfg: Config, line: &[u8]) -> Value {
    let start = Instant::now();
    let mut id = None;
    let mut window = None;
    let mut answer = || -> Result<Value, String> {
        let mut request: Request = serde_json::from_slice(line).map_err(|e| e.to_string())?;
        id = Some(request.id);
        if !matches!(
            request.op.as_str(),
            "suggest" | "confirm" | "recover" | "judge"
        ) {
            return Err("stream 只接受 suggest、confirm、recover 和 judge".into());
        }
        let s = position(
            mode,
            &mut Options(vec![]),
            request.data.position.take(),
            Some(controls),
        )?;
        window = request.window_us;
        if let Some(us) = window {
            let remaining = us.saturating_sub(start.elapsed().as_micros() as u64);
            if remaining == 0 {
                return Ok(Value::Null);
            }
            if cfg.budget_us == 0 || cfg.budget_us > remaining {
                cfg.budget_us = remaining;
            }
        }
        query(&request.op, s, request.data, cfg, true)
    };
    let result = answer();
    let elapsed = start.elapsed().as_micros() as u64;
    match result {
        Err(e) => json!({"id":id,"elapsed_us":elapsed,"error":e,"result":null}),
        Ok(_) if window.is_some_and(|us| elapsed >= us) => {
            json!({"id":id,"elapsed_us":elapsed,"result":{"status":"Late","next":null,"action":null}})
        }
        Ok(data) => json!({"id":id,"elapsed_us":elapsed,"result":data}),
    }
}

fn stream(mode: Mode, mut opts: Options) -> Result<(), String> {
    let cfg = opts.config()?;
    let controls = opts
        .controls(Some(Controls::default()))?
        .unwrap_or_default();
    opts.finish()?;
    let mut input = io::stdin().lock();
    let mut out = io::stdout().lock();
    let mut line = Vec::new();
    const LIMIT: u64 = 4 * 1024 * 1024;
    loop {
        line.clear();
        let n = input
            .by_ref()
            .take(LIMIT + 1)
            .read_until(b'\n', &mut line)
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        if n as u64 > LIMIT {
            return Err("stream 请求超过 4 MiB".into());
        }
        let row = reply(mode, controls, cfg, &line);
        serde_json::to_writer(&mut out, &row).map_err(|e| e.to_string())?;
        writeln!(out)
            .and_then(|_| out.flush())
            .map_err(|e| e.to_string())?;
    }
}
