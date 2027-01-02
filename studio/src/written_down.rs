//! What was written down at the table, as the rules tell it to this seat: the result
//! that counts now, and under it what it was before and who said so.
use crate::shell;
use rune::*;
use rune_kit::*;
use serde_json::Value;

/// How many earlier results are shown with the one that counts.
const EARLIER: usize = 3;

/// One line for each result, and one for each that it replaced.
pub fn lines(log: &Value) -> Vec<String> {
    let rows = log.as_array().into_iter().flatten();
    rows.flat_map(|row| {
        let of = row["of"].as_str().unwrap_or("").to_owned();
        let said = row["lines"].as_array().into_iter().flatten();
        let said = said.filter_map(Value::as_str).take(EARLIER + 1);
        said.enumerate().map(move |(n, line)| match n {
            0 => format!("{of}: {line}"),
            _ => format!("Before that: {line}"),
        })
    })
    .collect()
}

pub fn panel(k: &Kit, log: &Value) -> Option<El> {
    let lines = lines(log);
    if lines.is_empty() {
        return None;
    }
    let mut panel = col()
        .key("authored-written-down")
        .w_full()
        .gap(4.0)
        .child(shell::kicker(k, "Written down"));
    for line in &lines {
        panel = panel.child(shell::prose(k, line));
    }
    Some(panel)
}
