//! Machine-readable offline experiments. One JSON result per verified replay.
use aotaka::arena;
use std::io::Write;
use std::{env, fs};
fn inspect_position(mode: &str, mut args: impl Iterator<Item = String>) -> Result<(), String> {
    if mode == "defense" {
        let usage = "defense 席位 起始手 结束手 输入.tmr";
        let seat = args.next().ok_or(usage)?.parse().map_err(|_| usage)?;
        let start = args.next().ok_or(usage)?.parse().map_err(|_| usage)?;
        let end = args.next().ok_or(usage)?.parse().map_err(|_| usage)?;
        let log = fs::read_to_string(args.next().ok_or(usage)?).map_err(|e| e.to_string())?;
        if args.next().is_some() {
            return Err(usage.into());
        }
        println!("{}", arena::defense_window(&log, seat, start, end)?);
        return Ok(());
    }
    let usage = "position 席位(1或2) 手数 输入.tmr [建议.json]";
    let seat = args.next().ok_or(usage)?.parse().map_err(|_| usage)?;
    let turn = args.next().ok_or(usage)?.parse().map_err(|_| usage)?;
    let read = |path: String| fs::read_to_string(path).map_err(|e| e.to_string());
    let log = read(args.next().ok_or(usage)?)?;
    let reply = args
        .next()
        .map(read)
        .transpose()?
        .map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
        .transpose()?;
    if args.next().is_some() {
        return Err(usage.into());
    }
    println!("{}", arena::tbp_position(&log, seat, turn, reply.as_ref())?);
    Ok(())
}

fn main() -> Result<(), String> {
    let mut args = env::args().skip(1);
    let mode = args.next().ok_or("需要实验名称")?;
    if matches!(mode.as_str(), "position" | "defense") {
        return inspect_position(&mode, args);
    }
    if mode == "change" {
        let fields = args.collect::<Vec<_>>();
        let [p1, p2, turn, action, source, destination] = fields.as_slice() else {
            return Err("change 原P1 原P2 手数 新动作 输入.tmr 新文件.tmr".into());
        };
        let report = arena::change_one(
            &fs::read_to_string(source).map_err(|e| e.to_string())?,
            [p1.parse()?, p2.parse()?],
            turn.parse().map_err(|_| "无效手数")?,
            action,
        )?;
        fs::File::create_new(destination)
            .and_then(|mut f| f.write_all(report.log.as_bytes()))
            .map_err(|e| e.to_string())?;
        println!(
            "{}",
            serde_json::json!({"file":destination,"result":report.summary})
        );
        return Ok(());
    }
    let config = match mode.as_str() {
        "alert" | "alert-90" | "singles" | "rotations" | "responses" | "responses-90"
        | "responses-p2" | "responses-p2-90" | "pressure" | "pressure-p2" => None,
        "fork" => {
            let mut next = || {
                args.next().ok_or(
                    "fork P1 P2 alerts|wide|doubles|singles|flips|t-singles|t-setup|input=按键|策略 窗口 额外样本 auto|手数 回放...",
                )
            };
            let styles = [next()?.parse()?, next()?.parse()?];
            let name = next()?;
            let span = next()?.parse().map_err(|_| "无效窗口")?;
            let samples = next()?.parse().map_err(|_| "无效样本数")?;
            let turn = match next()?.as_str() {
                "auto" => None,
                t => Some(t.parse().map_err(|_| "无效手数")?),
            };
            Some((styles, name, span, samples, turn))
        }
        _ => return Err("未知实验".into()),
    };
    if args.len() == 0 {
        return Err("需要回放路径".into());
    }
    for path in args {
        let log = fs::read_to_string(&path).map_err(|e| format!("{path} {e}"))?;
        let mut output = match &config {
            None if mode == "singles" => arena::single_windows(&log),
            None if mode == "rotations" => arena::rotation_windows(&log),
            None if mode == "pressure" => arena::pressure_windows(&log, 1),
            None if mode == "pressure-p2" => arena::pressure_windows(&log, 2),
            None if mode.starts_with("responses") => {
                let observer = if mode.starts_with("responses-p2") {
                    2
                } else {
                    1
                };
                arena::response_windows(&log, observer, mode.ends_with("-90"))
            }
            None => arena::pc_windows(&log, mode == "alert-90"),
            Some((styles, name, span, samples, turn)) => {
                arena::rematches(&log, *styles, name, *span, *samples, *turn)
            }
        }
        .map_err(|e| format!("{path} {e}"))?;
        output["file"] = path.into();
        println!("{output}");
    }
    Ok(())
}
