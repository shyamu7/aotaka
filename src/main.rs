use std::{
    env,
    fs::{self, OpenOptions},
    io::Write,
    process::ExitCode,
};
use tetrisbot::arena::{battle, duel_with_weights, selfplay, verify};

const USAGE: &str = "tetrisbot · 本地 1v1 实验场
  tetrisbot battle [种子] [回放文件] [P2 相位毫秒 0..499]
  tetrisbot duel <greedy|self|TBP可执行文件> [种子] [回放文件或-] [束宽] [深度]
  tetrisbot solo <种子> <落块数>
  tetrisbot weights
  tetrisbot selfplay <种子> <P1.json> <P2.json>
  tetrisbot [--weights 文件.json] tbp 或 duel ...
  tetrisbot replay <回放文件> [查看时刻毫秒]
默认种子为 42。省略回放文件时只输出赛果。回放会验证整局。";

fn run() -> Result<(), String> {
    let read = |path: &str| {
        tetrisbot::Weights::parse(&fs::read_to_string(path).map_err(|e| format!("{path} {e}"))?)
    };
    let mut args: Vec<_> = env::args().skip(1).collect();
    let weights = if args.first().is_some_and(|s| s == "--weights") {
        if !matches!(
            args.get(2).map(String::as_str),
            Some("duel" | "tbp" | "solo")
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
        Some("weights") if args.len() == 1 => println!("{}", weights.json()),
        Some("selfplay") if args.len() == 4 => {
            let report = selfplay(
                args[1].parse().map_err(|_| "种子应为非负整数")?,
                [read(&args[2])?, read(&args[3])?],
            )?;
            verify(&report.log, None)?;
            println!("{}", report.summary);
        }
        Some("tbp") if args.len() == 1 => return tetrisbot::tbp::serve_with_weights(weights),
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
                duel_with_weights(seed, width, depth, opponent, weights)?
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
