//! The opponents in play as the rules send them: what each is called, and the
//! numbers its author shows.
use rune::{El, col};
use rune_kit::Kit;
use serde_json::Value;

use crate::shell;

fn line(row: &Value) -> String {
    let name = row["name"].as_str().unwrap_or("");
    let numbers = row["numbers"].as_array().into_iter().flatten();
    let told: Vec<String> = numbers
        .map(|number| {
            let label = number["label"].as_str().unwrap_or("");
            format!("{label} {}", number["value"])
        })
        .collect();
    match told.is_empty() {
        true => name.to_string(),
        false => format!("{name}: {}", told.join(", ")),
    }
}

/// Each opponent on a line, for a page that lists what a seat sees.
pub fn lines(opponents: &Value) -> Vec<String> {
    opponents
        .as_array()
        .into_iter()
        .flatten()
        .map(line)
        .collect()
}

/// The opponents on the play table, or nothing where there are none.
pub fn panel(k: &Kit, opponents: &Value) -> Option<El> {
    let lines = lines(opponents);
    if lines.is_empty() {
        return None;
    }
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key("opponent-list")
        .child(shell::kicker(k, "Opponents"));
    for line in &lines {
        body = body.child(shell::prose(k, line));
    }
    Some(body)
}
