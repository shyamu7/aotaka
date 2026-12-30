//! Export the bound values, never the input document, paths, or layer history.
use super::*;

fn style(seat: &Bound) -> Value {
    let policy = &seat.policy;
    let mut out = json!({
        "schema_version": 1, "kind": "bot", "base": policy.base, "for_rules": policy.rules
    });
    for (name, group) in editable(policy).as_object().unwrap() {
        if !editable_group(name) || (name == "forecast" && policy.rules != Rules::TetrioS2) {
            continue;
        }
        for (field, value) in group.as_object().unwrap() {
            // Omitted opening.allowed uses the book order. [] disables every family.
            if !value.is_null() {
                out[name][field] = value.clone();
            }
        }
    }
    if policy.rules == Rules::Jstris {
        out["evaluation"]["inline"] = seat.weights.json();
    }
    out
}

fn document(value: &Value) -> Result<String, String> {
    let text = toml::to_string_pretty(value).map_err(|e| format!("导出 TOML 失败 {e}"))?;
    if text.len() as u64 > files::MAX_FILE {
        return Err("导出文件超过 256 KiB".into());
    }
    Ok(text)
}

pub(super) fn output(
    target: Option<&str>,
    mut snapshot: Value,
    seats: &[Bound],
) -> Result<(), String> {
    match (target, seats) {
        (None, _) => println!("{snapshot}"),
        (Some("bot"), [seat]) => print!("{}", document(&style(seat))?),
        (Some("left"), [seat, _]) | (Some("right"), [_, seat]) => {
            print!("{}", document(&style(seat))?)
        }
        (Some(mode @ ("match" | "preview")), [left, right]) => {
            let game = json!({
                "schema_version": 1, "kind": "match", "game": snapshot["game"],
                "limits": snapshot["limits"], "left": {"style":style(left)}, "right":{"style":style(right)}
            });
            if mode == "match" {
                print!("{}", document(&game)?);
            } else {
                // Local HTTP views must never expose custom weight files.
                if seats.iter().all(|seat| seat.weights == Weights::default()) {
                    snapshot["portable"] = json!({
                        "match":document(&game)?,
                        "left":document(&game["left"]["style"])?,
                        "right":document(&game["right"]["style"])?,
                    });
                }
                println!("{snapshot}");
            }
        }
        (_, [_]) => return Err("--bot-config 仅支持 --export bot".into()),
        _ => return Err("--match-config 支持 --export match、left 或 right".into()),
    }
    Ok(())
}
