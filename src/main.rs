use aotaka::arena::{battle_with_clock, duel_at, selfplay_with_clock, verify};
use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    process::ExitCode,
};

#[cfg(not(target_arch = "wasm32"))]
mod config;
#[cfg(not(target_arch = "wasm32"))]
mod execution;
mod s2_cli;
#[cfg(not(target_arch = "wasm32"))]
mod tgm_cli;

const USAGE: &str = "aotaka · 本地 1v1 实验场
  aotaka config --batch-matches 文件.toml ... (1..32 个模板，每行一个结果)
  aotaka config --match-config 文件.toml [--set right.tactics.pc=off] [--export match|left|right] [--expect-config 摘要]
  aotaka play --match-config 文件.toml --out 回放 [--seed N] [--pps 左[,右]] [--frames N] [--set 字段=值] [--expect-config 摘要] [--rival 本地绝对路径 --rival-seat left|right]
  aotaka config --bot-config 文件.toml [--host tbp|wasm|duel] [--set tactics.pc=off] [--export bot] [--expect-config 摘要]
  aotaka duel --bot-config 文件.toml --rival 可信本地TBP程序绝对路径 --out 回放 [--seed N] [--pps 速度] [--rival-window-ms N]
  aotaka tbp --bot-config 文件.toml [--pps 速度] [--set 字段=值]
  aotaka [--pps 速度] [--p2-pps 速度] battle [种子] [回放文件] [P2 相位毫秒]
  aotaka duel <greedy|self|TBP可执行文件> [种子] [回放文件或-] [束宽] [深度]
  aotaka diagnose <P1败局回放> [束宽 1..256]
  aotaka [--threads N] [--pps 速度] tbp [--ponder]
  aotaka timed <TBP程序> <策略> <窗口毫秒或auto> <种子> [回放文件]
  aotaka [--pps 速度] [--p2-pps 速度] [--lab-ms 毫秒] lab <策略1> <策略2> <种子> [回放文件或-] [P2权重.json]
  策略 fixed/adaptive/pressure/book/neural/full/bag/rescue/nnue/tree/nova/pc/tempo/tactics/coach/app/power/chain/spin/spin-180/spin-180-gate/spin-180-dig/spin-180-cover/tdpc/pc-watch/pc-scout/pc-rush/pc-guard/pc-forecast/spin-fifo/spin-clean/spin-ren/spin-flow/spin-check/spin-tie/pc-risk
  aotaka solo <种子> <落块数> [策略]
  aotaka [--threads 1..8] [--pps N] tetrio-s2 <种子> <落块数 1..10000> (离线对照，无对手)
  aotaka execute   每行读写一个 JSON，按规则恢复路径或逐键确认
  aotaka [--threads N] [--pps 左[,右]] s1-duel|s2-duel <左策略> <右策略> <种子> <帧数> [记录.json] [--width N] [--depth N] [--budget-us N] [--phase-frames P2首手目标延后帧数] [--blind] [--rival 可信本地绝对路径，限一席 tbp] [--rival-root 外部配置目录绝对路径]
  aotaka s1-replay | s2-replay <记录.json>
  s1-watch、s1-fork、s1-probe、s1-recover 与下列 S2 复盘命令同参数，限本季记录
  aotaka s2-watch <记录.json> [同一位置的换招记录.json] <离线复盘.html>
  aotaka s2-fork <记录.json> <动作序号> <替代输入或 same> <新记录.json> [--window 帧数] [--future 种子] [--rival 可信本地绝对路径] [--rival-root 外部配置目录绝对路径]
  aotaka s2-recover <记录.json> <动作序号> <已执行输入含 P 或 S> [--max-nodes N] [--max-bytes N]
  aotaka s2-probe <记录.json> <动作序号> <束宽> [替代策略] [--depth N] [--routes]
  S1 策略 immediate/free/tactical/triple，禁用 :lanes/:bank/:release/:allspin/:timing/:cadence 和 @sample/@median，外部对手需声明 aotaka_tetrio_s1
  S2 策略 immediate/surge/free/tactical/triple，选填 :lanes/:bank/:release/:dig/:timing/:cadence/:shelter/:horizon/:horizon16/:roof/:allspin/:swift/:steady，洞位可加 @frame/@sample/@median。PPS 逐手用正数，平均用 avg:正数，不限速用 raw
  aotaka tgm --help                 Steam 规则离线决策、复验与对战
  aotaka weights [tactics]
  aotaka [--pps 速度] [--p2-pps 速度] selfplay <种子> <P1.json> <P2.json>
  aotaka [--threads 1..8] [--pps 速度] [--weights 文件.json] tbp / duel / timed / lab ...
  aotaka frames <回放文件>            验证 Jstris 记录并导出 JSON 帧
  aotaka replay <回放文件> [查看时刻毫秒]
默认种子为 42。省略回放文件时只输出赛果。回放会验证整局。";

fn option(args: &mut Vec<String>, key: &str) -> Result<Option<String>, String> {
    let Some(i) = args.iter().position(|v| v == key) else {
        return Ok(None);
    };
    if i + 1 == args.len() {
        return Err(format!("{key} 缺少数值"));
    }
    Ok(args.drain(i..i + 2).nth(1))
}

fn pace(s: String) -> Result<aotaka::Cadence, String> {
    aotaka::Cadence::from_pps(s.parse().map_err(|_| "无效 PPS")?)
}

fn run() -> Result<(), String> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    #[cfg(not(target_arch = "wasm32"))]
    if args.as_slice() == ["execute"] {
        return execution::serve();
    }
    #[cfg(not(target_arch = "wasm32"))]
    if args.first().is_some_and(|s| s == "tgm") {
        return tgm_cli::run(&args[1..]);
    }
    #[cfg(not(target_arch = "wasm32"))]
    if args
        .first()
        .is_some_and(|v| matches!(v.as_str(), "config" | "play"))
        || args
            .iter()
            .any(|v| matches!(v.as_str(), "--match-config" | "--bot-config"))
    {
        return config::dispatch(args);
    }
    if s2_cli::applies(&args) {
        return s2_cli::run(args);
    }
    let pps = option(&mut args, "--pps")?.map(pace).transpose()?;
    let p2 = option(&mut args, "--p2-pps")?.map(pace).transpose()?;
    let budget = option(&mut args, "--lab-ms")?
        .map(|v| v.parse::<u32>().map_err(|_| "无效思考窗口"))
        .transpose()?;
    let mut command = args.as_slice();
    for option in ["--threads", "--weights"] {
        if let [key, _, tail @ ..] = command
            && key == option
        {
            command = tail;
        }
    }
    let mode = command.first().map(String::as_str);
    if pps.is_some()
        && !matches!(
            mode,
            Some("timed" | "lab" | "tbp" | "duel" | "battle" | "selfplay")
        )
    {
        return Err("PPS 适用于 battle、selfplay、duel、lab、timed、tbp".into());
    }
    if p2.is_some() && !matches!(mode, Some("lab" | "battle" | "selfplay")) {
        return Err("--p2-pps 适用于 lab、battle、selfplay".into());
    }
    if budget.is_some() && mode != Some("lab") {
        return Err("--lab-ms 仅适用于 lab".into());
    }
    let period = pps.unwrap_or_default();
    let periods = [period, p2.unwrap_or(period)];
    #[cfg(not(target_arch = "wasm32"))]
    if args.first().is_some_and(|s| s == "--threads") {
        let threads = args
            .get(1)
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| (1..=8).contains(n))
            .ok_or("搜索线程数应为 1..8")?;
        args.drain(..2);
        let index = if args.first().is_some_and(|s| s == "--weights") {
            2
        } else {
            0
        };
        if !matches!(
            args.get(index).map(String::as_str),
            Some("timed" | "lab" | "duel" | "tbp" | "diagnose" | "selfplay")
        ) {
            return Err(USAGE.into());
        }
        if args.last().is_some_and(|s| s == "--ponder") {
            return execute(args, periods, budget, threads);
        }
        if threads > 1 {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .map_err(|e| format!("无法启动搜索线程池 {e}"))?;
            return pool.install(|| execute(args, periods, budget, 1));
        }
    }
    execute(args, periods, budget, 1)
}

fn execute(
    mut args: Vec<String>,
    periods: [aotaka::Cadence; 2],
    budget: Option<u32>,
    threads: usize,
) -> Result<(), String> {
    let period = periods[0];
    let read = |path: &str| {
        aotaka::Weights::parse(&fs::read_to_string(path).map_err(|e| format!("{path} {e}"))?)
    };
    let weights = if args.first().is_some_and(|s| s == "--weights") {
        if !matches!(
            args.get(2).map(String::as_str),
            Some("duel" | "tbp" | "solo" | "lab" | "timed")
        ) {
            return Err(USAGE.into());
        }
        let w = read(&args[1])?;
        args.drain(..2);
        w
    } else {
        aotaka::Weights::default()
    };
    match args.first().map(String::as_str) {
        Some("lab" | "timed")
            if (args[0] == "lab" && (4..=6).contains(&args.len()))
                || (args[0] == "timed" && (5..=6).contains(&args.len())) =>
        {
            let ix = if args[0] == "lab" { 3 } else { 4 };
            let seed = args[ix].parse().map_err(|_| "种子应为非负整数")?;
            let report = if ix == 3 {
                aotaka::arena::lab_with_clock(
                    seed,
                    [args[1].parse()?, args[2].parse()?],
                    [
                        weights,
                        args.get(5)
                            .map(|p| read(p))
                            .transpose()?
                            .unwrap_or_default(),
                    ],
                    periods,
                    budget,
                )?
            } else {
                aotaka::arena::timed_at(
                    seed,
                    &args[1],
                    args[2].parse()?,
                    if args[3] == "auto" {
                        u64::from(period.floor() - period.floor() / 20)
                    } else {
                        args[3].parse().map_err(|_| "无效窗口")?
                    },
                    weights,
                    period,
                )?
            };
            verify(&report.log, None)?;
            if let Some(path) = args.get(ix + 1).filter(|s| s.as_str() != "-") {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .and_then(|mut f| f.write_all(report.log.as_bytes()))
                    .map_err(|e| format!("无法保存回放 {e}"))?;
            }
            println!("{}", report.summary);
        }
        Some("diagnose") if (2..=3).contains(&args.len()) => {
            let width = args
                .get(2)
                .map_or(Ok(96), |s| s.parse())
                .map_err(|_| "无效束宽")?;
            let log = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
            println!("{}", aotaka::arena::diagnose(&log, width)?);
        }
        Some("solo") if (3..=4).contains(&args.len()) => {
            let seed = args[1].parse().map_err(|_| "无效种子")?;
            let limit = args[2].parse().map_err(|_| "无效落块数")?;
            let result = if let Some(style) = args.get(3) {
                aotaka::solo::with_style(seed, limit, weights, style.parse()?)?
            } else {
                aotaka::solo::run(
                    seed,
                    limit,
                    aotaka::SearchConfig {
                        weights,
                        ..Default::default()
                    },
                )?
            };
            println!("{result}");
        }
        Some("weights") if args.len() == 2 && args[1] == "tactics" => {
            println!("{}", aotaka::Weights::tactics_space())
        }
        Some("weights") if args.len() == 1 => println!("{}", weights.json()),
        Some("selfplay") if args.len() == 4 => {
            let report = selfplay_with_clock(
                args[1].parse().map_err(|_| "种子应为非负整数")?,
                [read(&args[2])?, read(&args[3])?],
                periods,
            )?;
            verify(&report.log, None)?;
            println!("{}", report.summary);
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some("tbp") if args.len() == 1 || (args.len() == 2 && args[1] == "--ponder") => {
            return aotaka::tbp::serve_at(weights, period, args.len() == 2, threads);
        }
        Some("battle" | "duel")
            if (args[0] == "battle" && args.len() <= 4)
                || (args[0] == "duel" && (2..=6).contains(&args.len())) =>
        {
            let is_duel = args[0] == "duel";
            let opponent = if is_duel && args[1] != "greedy" {
                Some(args[1].as_str())
            } else {
                None
            };
            let args = &args[usize::from(is_duel)..];
            let seed = args
                .get(1)
                .map_or(Ok(42), |s| s.parse())
                .map_err(|_| "种子应为非负整数")?;
            let report = if is_duel {
                let width = args
                    .get(3)
                    .map_or(Ok(aotaka::SearchConfig::default().width), |s| s.parse())
                    .map_err(|_| "无效束宽")?;
                let depth = args
                    .get(4)
                    .map_or(Ok(aotaka::SearchConfig::default().depth), |s| s.parse())
                    .map_err(|_| "无效深度")?;
                duel_at(seed, width, depth, opponent, weights, period)?
            } else {
                let phase = args
                    .get(3)
                    .map_or(Ok(0), |s| s.parse())
                    .map_err(|_| "相位应为非负整数")?;
                battle_with_clock(seed, periods, phase)?
            };
            if let Some(path) = args.get(2).filter(|p| *p != "-") {
                let mut file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(path)
                    .map_err(|e| format!("无法新建 {path}，不会覆盖已有文件 ({e})"))?;
                file.write_all(report.log.as_bytes())
                    .map_err(|e| e.to_string())?;
                println!("已保存 {path}");
            }
            println!("{}", report.summary);
        }
        Some("frames") if args.len() == 2 => {
            let log = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
            let data = aotaka::arena::watch(&log)?;
            println!("{data}");
        }
        Some("replay") if (2..=3).contains(&args.len()) => {
            let at = args
                .get(2)
                .map(|s| s.parse())
                .transpose()
                .map_err(|_| "时刻应为非负整数")?;
            let log = fs::read_to_string(&args[1]).map_err(|e| e.to_string())?;
            let report = verify(&log, at)?;
            if let Some(frame) = report.frame {
                print!("{frame}")
            }
            println!("整局校验通过  {}", report.summary);
        }
        None | Some("-h" | "--help") => println!("{USAGE}"),
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    #[cfg(not(target_arch = "wasm32"))]
    let session = match env::var_os("AOTAKA_DEBUG_LOG") {
        None => None,
        Some(path) => match aotaka::engine::debug::start(std::path::Path::new(&path)) {
            Ok(session) => Some(session),
            Err(error) => {
                eprintln!("无法新建调试日志 {error}");
                return ExitCode::FAILURE;
            }
        },
    };
    let result = run();
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(log) = session
        && let Err(error) = log.finish(result.is_ok())
    {
        eprintln!("调试日志未能完整写入 {error}");
        if result.is_ok() {
            return ExitCode::FAILURE;
        }
    }
    if let Err(e) = result {
        eprintln!("{e}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
