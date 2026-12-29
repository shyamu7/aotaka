//! Package verified timelines for the standalone offline viewer.
use super::{Value, record};

pub(super) fn html(log: &Value, other: Option<&Value>) -> Result<String, String> {
    let data = record::timeline(log, other)?;
    let safe = data.to_string().replace('<', "\\u003c");
    Ok(include_str!("../../browser/s2-watch.html").replace("__REPLAY__", &safe))
}
