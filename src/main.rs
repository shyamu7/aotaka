use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    process::ExitCode,
};
use tetrisbot::arena::{battle, duel_at, selfplay, verify};

const USAGE: &str = "tetrisbot · 本地 1v1 实验场
  tetrisbot battle [种子] [回放文件] [P2 相位毫秒 0..499]
  tetrisbot duel <greedy|self|TBP可执行文件> [种子] [回放文件或-] [束宽] [深度]
  tetrisbot diagnose <P1败局回放> [束宽 1..256]
  tetrisbot [--threads N] [--pps 速度] tbp [--ponder]
  tetrisbot timed <TBP程序> <策略> <窗口毫秒或auto> <种子> [回放文件]
  tetrisbot lab <策略1> <策略2> <种子> [回放文件或-] [P2权重.json]
  策略 fixed/adaptive/pressure/book/neural/full/bag/rescue/nnue/tree/nova/pc/tempo/tactics/coach/app/power/chain
  tetrisbot solo <种子> <落块数>
  tetrisbot weights [tactics]
  tetrisbot selfplay <种子> <P1.json> <P2.json>
  tetrisbot [--threads 1..8] [--pps 速度] [--weights 文件.json] tbp / duel / timed / lab ...
  tetrisbot replay <回放文件> [查看时刻毫秒]
默认种子为 42。省略回放文件时只输出赛果。回放会验证整局。";

fn run() -> Result<(), String> {
    let mut args: Vec<_> = env::args().skip(1).collect();
    let mut period = 500;
    if let Some(i) = args.iter().position(|v| v == "--pps") {
        let pps = args
            .get(i + 1)
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|v| v.is_finite() && (1.0..=180000.0).contains(&(1000.0 / *v)))
            .ok_or("PPS 对应的落块间隔应在 1–180000 毫秒内")?;
        period = (1000. / pps).round() as u32;
        args.drain(i..i + 2);
        let mut command = args.as_slice();
        for option in ["--threads", "--weights"] {
            if let [key, _, tail @ ..] = command
                && key == option
            {
                command = tail;
            }
        }
        if !matches!(
            command.first().map(String::as_str),
            Some("timed" | "lab" | "tbp" | "duel")
        ) {
            return Err("PPS 适用于 duel、lab、timed、tbp".into());
        }
    }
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
            return execute(args, period, threads);
        }
        if threads > 1 {
            let pool = rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .map_err(|e| format!("无法启动搜索线程池 {e}"))?;
            return pool.install(|| execute(args, period, 1));
        }
    }
    execute(args, period, 1)
}

fn execute(mut args: Vec<String>, period: u32, threads: usize) -> Result<(), String> {
    let read = |path: &str| {
        tetrisbot::Weights::parse(&fs::read_to_string(path).map_err(|e| format!("{path} {e}"))?)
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
        tetrisbot::Weights::default()
    };
    match args.first().map(String::as_str) {
        Some("lab" | "timed")
            if (args[0] == "lab" && (4..=6).contains(&args.len()))
                || (args[0] == "timed" && (5..=6).contains(&args.len())) =>
        {
            let ix = if args[0] == "lab" { 3 } else { 4 };
            let seed = args[ix].parse().map_err(|_| "种子应为非负整数")?;
            let report = if ix == 3 {
                tetrisbot::arena::lab_at(
                    seed,
                    [args[1].parse()?, args[2].parse()?],
                    [
                        weights,
                        args.get(5)
                            .map(|p| read(p))
                            .transpose()?
                            .unwrap_or_default(),
                    ],
                    period,
                )?
            } else {
                tetrisbot::arena::timed_at(
                    seed,
                    &args[1],
                    args[2].parse()?,
                    if args[3] == "auto" {
                        u64::from(period - period / 20)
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
            println!("{}", tetrisbot::arena::diagnose(&log, width)?);
        }
        Some("solo") if args.len() == 3 => {
            println!(
                "{}",
                tetrisbot::solo::run(
                    args[1].parse().map_err(|_| "无效种子")?,
                    args[2].parse().map_err(|_| "无效落块数")?,
                    tetrisbot::SearchConfig {
                        weights,
                        ..Default::default()
                    }
                )?
            );
        }
        Some("weights") if args.len() == 2 && args[1] == "tactics" => {
            println!("{}", tetrisbot::Weights::tactics_space())
        }
        Some("weights") if args.len() == 1 => println!("{}", weights.json()),
        Some("selfplay") if args.len() == 4 => {
            let report = selfplay(
                args[1].parse().map_err(|_| "种子应为非负整数")?,
                [read(&args[2])?, read(&args[3])?],
            )?;
            verify(&report.log, None)?;
            println!("{}", report.summary);
        }
        #[cfg(not(target_arch = "wasm32"))]
        Some("tbp") if args.len() == 1 || (args.len() == 2 && args[1] == "--ponder") => {
            return tetrisbot::tbp::serve_at(weights, period, args.len() == 2, threads);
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
                    .map_or(Ok(tetrisbot::SearchConfig::default().width), |s| s.parse())
                    .map_err(|_| "无效束宽")?;
                let depth = args
                    .get(4)
                    .map_or(Ok(tetrisbot::SearchConfig::default().depth), |s| s.parse())
                    .map_err(|_| "无效深度")?;
                duel_at(seed, width, depth, opponent, weights, period)?
            } else {
                let phase = args
                    .get(3)
                    .map_or(Ok(0), |s| s.parse())
                    .map_err(|_| "相位应为非负整数")?;
                battle(seed, phase)?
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
    if let Err(e) = run() {
        eprintln!("{e}");
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
