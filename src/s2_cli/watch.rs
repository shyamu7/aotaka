//! Package verified timelines for the standalone offline viewer.
use super::{Value, record};

pub(super) fn html(log: &Value, other: Option<&Value>) -> Result<String, String> {
    let data = record::timeline(log, other)?;
    let safe = data.to_string().replace('<', "\\u003c");
    let season = if log["settings"]["rules"] == "tetrio-s1" {
        "S1"
    } else {
        "S2"
    };
    Ok(include_str!("../../browser/s2-watch.html")
        .replace("__SEASON__", season)
        .replace("__REPLAY__", &safe))
}
