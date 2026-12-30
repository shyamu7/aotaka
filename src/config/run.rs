use super::*;
use aotaka::engine::turn::Backend;
use aotaka::{
    Cadence, arena,
    games::tetrio::{planner::Pace, record},
};
use std::{fs::File, io::Write};

#[derive(Default)]
struct Args {
    command: String,
    opts: BTreeMap<String, String>,
    overrides: Vec<String>,
}
impl Args {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        let mut parsed = Self::default();
        let mut iter = args.into_iter();
        while let Some(key) = iter.next() {
            if matches!(key.as_str(), "config" | "tbp" | "play" | "duel")
                && parsed.command.is_empty()
            {
                parsed.command = key;
                continue;
            }
            if !matches!(
                key.as_str(),
                "--set"
                    | "--export"
                    | "--match-config"
                    | "--bot-config"
                    | "--seed"
                    | "--out"
                    | "--frames"
                    | "--pps"
                    | "--expect-config"
                    | "--rival"
                    | "--rival-window-ms"
                    | "--rival-seat"
                    | "--host"
            ) {
                return Err(format!("无法与显式配置共用的参数 {key}"));
            }
            let value = iter
                .next()
                .filter(|s| !s.starts_with("--") && !s.is_empty())
                .ok_or_else(|| format!("{key} 缺少值"))?;
            if key == "--set" {
                parsed.overrides.push(value)
            } else if parsed.opts.insert(key.clone(), value).is_some() {
                return Err(format!("重复参数 {key}"));
            }
        }
        let single = parsed.opts.contains_key("--bot-config");
        if single == parsed.opts.contains_key("--match-config") {
            return Err("需要且只能选择 --bot-config 或 --match-config".into());
        }
        let allowed: &[&str] = match (parsed.command.as_str(), single) {
            ("config", false) => &["--match-config", "--export", "--expect-config"],
            ("config", true) => &["--bot-config", "--host", "--export", "--expect-config"],
            ("tbp", true) => &["--bot-config", "--pps", "--expect-config"],
            ("duel", true) => &[
                "--bot-config",
                "--rival",
                "--rival-window-ms",
                "--seed",
                "--out",
                "--pps",
                "--expect-config",
            ],
            ("play", false) => &[
                "--rival",
                "--rival-seat",
                "--rival-window-ms",
                "--match-config",
                "--seed",
                "--out",
                "--frames",
                "--pps",
                "--expect-config",
            ],
            _ => {
                return Err(
                    "config 接受两类配置，tbp 与 duel 只接受 --bot-config，play 只接受 --match-config"
                        .into(),
                );
            }
        };
        if let Some(key) = parsed.opts.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(format!("{} 不接受 {key}", parsed.command));
        }
        Ok(parsed)
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.opts.get(key).map(String::as_str)
    }
    fn window(&self) -> Result<Option<u64>, &'static str> {
        self.get("--rival-window-ms")
            .map(|s| {
                s.parse::<u64>()
                    .ok()
                    .filter(|v| (1..=5000).contains(v))
                    .ok_or("--rival-window-ms 必须是 1 至 5000 的整数")
            })
            .transpose()
    }
    fn check(&self, cfg: &Value) -> Result<(), String> {
        if self
            .get("--expect-config")
            .is_some_and(|digest| cfg["digest"] != digest)
        {
            return Err("预览后生效配置已变化，请重新预览".into());
        }
        Ok(())
    }
}

// A catalog refresh must see the same files as individual config requests.
// Resolve each template independently so a bad sibling cannot hide valid matches.
fn catalog(paths: &[String]) -> Result<(), String> {
    if !(1..=32).contains(&paths.len()) {
        return Err("配置错误 批量读取需要 1..32 个模板路径".into());
    }
    for path in paths {
        match resolve_match(path, &[]) {
            Ok(resolved) => println!("{}", resolved.snapshot),
            Err(error) => println!("{}", json!({"error":config_error(error)})),
        }
    }
    Ok(())
}

pub fn dispatch(args: Vec<String>) -> Result<(), String> {
    if matches!(args.as_slice(), [cmd, mode, ..] if cmd == "config" && mode == "--batch-matches") {
        return catalog(&args[2..]);
    }
    let args = Args::parse(args).map_err(config_error)?;
    if let Some(path) = args.get("--bot-config") {
        let duel = args.command == "duel" || args.get("--host") == Some("duel");
        let resolved = resolve_bot(path, &args.overrides, duel).map_err(config_error)?;
        let [seat] = resolved.seats;
        if duel || args.get("--host") == Some("wasm") {
            seat.require_synchronous().map_err(config_error)?;
        }
        args.check(&resolved.snapshot).map_err(config_error)?;
        aotaka::engine::debug::event(
            "configured",
            json!({"command":args.command,
            "digest":resolved.snapshot["digest"],"rules":seat.policy.rules}),
        );
        if args.command == "config" {
            match args.get("--host") {
                Some("wasm") if seat.policy.search.budget_us != 0 => {
                    return Err(config_error(
                        "WASM 缺少墙钟预算，search.budget_us 必须为 0".into(),
                    ));
                }
                None | Some("wasm" | "tbp" | "duel") => {}
                _ => return Err(config_error("--host 仅支持 tbp、wasm 或 duel".into())),
            }
            return portable::output(args.get("--export"), resolved.snapshot, &[seat])
                .map_err(config_error);
        }
        let period = args.get("--pps").map(rate).transpose()?.unwrap_or_default();
        if duel {
            let path = args.get("--out").ok_or("duel 需要 --out 回放路径")?;
            let rival = args
                .get("--rival")
                .ok_or("duel 需要 --rival 可信本地 TBP 程序绝对路径")?;
            let seed = seed(&args)?;
            let window = args.window()?;
            let identity = rival_digest(rival)?;
            let (report, mut trace) =
                jstris::configured::duel(seed, seat.policy, seat.weights, period, rival, window)?;
            if rival_digest(rival)? != identity {
                return Err("对局期间对手程序已改变，未保存记录".into());
            }
            trace["rival"]["sha256"] = json!(identity);
            arena::verify(&report.log, None)?;
            let pps = args.get("--pps").unwrap_or("2");
            export(
                path,
                &report.log,
                &resolved.snapshot,
                seed,
                pps,
                None,
                trace,
            )?;
            println!("{}", report.summary);
            return Ok(());
        }
        return jstris::configured::serve(seat.policy, seat.weights, period);
    }
    let resolved = resolve_match(args.get("--match-config").unwrap(), &args.overrides)
        .map_err(config_error)?;
    args.check(&resolved.snapshot).map_err(config_error)?;
    if args.command == "config" {
        return portable::output(args.get("--export"), resolved.snapshot, &resolved.seats)
            .map_err(config_error);
    }
    play(args, resolved)
}

fn rival_digest(path: &str) -> Result<String, String> {
    let path = std::path::Path::new(path);
    if !path.is_absolute() || !path.is_file() {
        return Err("对手必须是可信本地 TBP 程序的绝对路径".into());
    }
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    std::io::copy(&mut file, &mut hash).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}

fn rate(s: &str) -> Result<Cadence, String> {
    Cadence::from_pps(s.parse().map_err(|_| "PPS 无效")?)
}
fn config_error(e: String) -> String {
    format!("配置错误 {e}")
}

fn seed(args: &Args) -> Result<u64, String> {
    args.get("--seed")
        .unwrap_or("42")
        .parse()
        .map_err(|_| "种子应为非负整数".into())
}

fn play(args: Args, resolved: Resolved<2>) -> Result<(), String> {
    let seed = seed(&args)?;
    let path = args.get("--out").ok_or("play 需要 --out 回放路径")?;
    let pps = args.get("--pps").unwrap_or("2");
    let seats = resolved.seats;
    let mut policies = seats.each_ref().map(|s| s.policy.clone());
    aotaka::engine::debug::event(
        "match",
        json!({
            "digest":resolved.snapshot["digest"],"rules":policies[0].rules,
            "workers":resolved.limits.workers
        }),
    );
    if std::env::var_os("AOTAKA_TRAINING_TRACE").as_deref() == Some(std::ffi::OsStr::new("1")) {
        for p in &mut policies {
            if p.search.budget_us != 0 {
                return Err(
                    "采集训练记录需要两席 search.budget_us=0，可用 max_expansions 限制工作量"
                        .into(),
                );
            }
            p.training_trace = true;
        }
    }
    let rival = match (args.get("--rival"), args.get("--rival-seat")) {
        (Some(path), Some(seat @ ("left" | "right"))) => {
            Some((usize::from(seat == "right"), path, rival_digest(path)?))
        }
        (None, None) if args.get("--rival-window-ms").is_none() => None,
        _ => return Err("外部对战需要 --rival 可信程序绝对路径 和 --rival-seat left|right".into()),
    };
    if rival.is_some() && policies.iter().any(|p| p.training_trace) {
        return Err("外部对局不采集双席训练标签".into());
    }
    let (log, summary, mut diagnostics, frames) = match policies[0].binding().backend {
        Backend::JstrisBeam => {
            if args.get("--frames").is_some() {
                return Err("Jstris 不使用 --frames".into());
            }
            let (a, b) = pps.split_once(',').unwrap_or((pps, pps));
            let (report, trace) = if let Some((i, program, _)) = &rival {
                if resolved.allow_180 || resolved.limits.workers != 1 || a != b {
                    return Err("Jstris 外部对战需要单线程、同速且禁用 180°".into());
                }
                let local = 1 - *i;
                jstris::configured::duel_at(
                    seed,
                    policies[local].clone(),
                    seats[local].weights,
                    rate(a)?,
                    program,
                    args.window()?,
                    *i,
                )?
            } else {
                jstris::configured::play_with_motion(
                    seed,
                    &policies,
                    seats.map(|s| s.weights),
                    [rate(a)?, rate(b)?],
                    resolved.limits.workers,
                    resolved.allow_180,
                )?
            };
            arena::verify(&report.log, None)?;
            (report.log, report.summary, trace, None)
        }
        Backend::TetrioPlanner => {
            let seed = u32::try_from(seed).map_err(|_| "TETR.IO 种子超出 u32 范围")?;
            let limit = args
                .get("--frames")
                .unwrap_or("1200")
                .parse::<u32>()
                .map_err(|_| "--frames 需要正整数")?;
            if args.get("--rival-window-ms").is_some() {
                return Err("TETR.IO TBP 使用 search.budget_us".into());
            }
            let log = tetrio::configured::play_against(
                seed,
                limit,
                &policies,
                Pace::pair(pps)?,
                resolved.limits.workers,
                rival.as_ref().map(|(i, path, _)| (*i, *path)),
            )?;
            record::verify(&log)?;
            let summary = log["summary"].to_string();
            (
                log.to_string(),
                summary,
                json!({"source":"record"}),
                Some(limit),
            )
        }
    };
    if let Some((i, path, hash)) = rival {
        if rival_digest(path)? != hash {
            return Err("对局期间对手程序已改变，未保存记录".into());
        }
        diagnostics["rival"]["seat"] = json!(["left", "right"][i]);
        diagnostics["rival"]["sha256"] = json!(hash);
    }
    export(
        path,
        &log,
        &resolved.snapshot,
        seed,
        pps,
        frames,
        diagnostics,
    )?;
    println!("{summary}");
    Ok(())
}

fn export(
    path: &str,
    log: &str,
    config: &Value,
    seed: u64,
    pps: &str,
    frames: Option<u32>,
    diagnostics: Value,
) -> Result<(), String> {
    let manifest = json!({"schema_version":1,"config":config,"seed":seed,
        "pps":pps,"frames":frames,"record_sha256":digest(log.as_bytes()),"diagnostics":diagnostics});
    save_pair(path, log.as_bytes(), manifest.to_string().as_bytes())?;
    if aotaka::engine::debug::enabled() {
        aotaka::engine::debug::event(
            "recorded",
            json!({
                "seed":seed, "record_sha256":manifest["record_sha256"],"digest":config["digest"]
            }),
        );
    }
    Ok(())
}

/// Never replace a replay or its companion. Roll back only files this invocation created.
fn save_pair(path: &str, log: &[u8], manifest: &[u8]) -> Result<(), String> {
    let sidecar = format!("{path}.config.json");
    let mut record = File::create_new(path).map_err(|e| format!("{path} {e}"))?;
    let mut receipt = File::create_new(&sidecar).map_err(|e| {
        let _ = std::fs::remove_file(path);
        format!("{sidecar} {e}")
    })?;
    if let Err(e) = record
        .write_all(log)
        .and_then(|_| receipt.write_all(manifest))
    {
        let _ = std::fs::remove_file(&sidecar);
        let _ = std::fs::remove_file(path);
        return Err(format!("写入回放与配置失败 {e}"));
    }
    Ok(())
}
