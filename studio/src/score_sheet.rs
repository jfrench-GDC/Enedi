//! The score as the rules send it: who has how many points, what each came from,
//! and how the game ended. The rules decide what this seat may read.
use rune::{El, col, row};
use rune_kit::Kit;
use serde_json::Value;

use crate::shell;

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

/// What one player's points came from, such as "Grain 6 · The pact 1".
fn parts(player: &Value) -> String {
    let told = rows(player, "parts").map(|part| {
        let mut line = format!(
            "{} {}",
            part["label"].as_str().unwrap_or(""),
            part["points"]
        );
        if part["spare"] == true {
            line += " (a better one counts)";
        } else if part["hidden"] == true {
            line += " (only you see this)";
        }
        line
    });
    told.collect::<Vec<_>>().join(" · ")
}

fn standing(player: &Value, over: bool) -> String {
    let name = player["name"].as_str().unwrap_or("");
    let total = &player["total"];
    match over {
        true if player["won"] == true => format!("{}. {name}, winner: {total}", player["place"]),
        true => format!("{}. {name}: {total}", player["place"]),
        false => format!("{name}: {total}"),
    }
}

/// Where a game of several hands stands, and how the last one ended.
fn hands(score: &Value) -> Vec<String> {
    let series = &score["series"];
    let lists = ["told", "now", "stand"].into_iter();
    let told = lists.flat_map(|key| rows(series, key));
    told.filter_map(Value::as_str).map(str::to_string).collect()
}

/// The score in plain lines, for a page that lists what a seat sees.
pub fn lines(score: &Value) -> Vec<String> {
    let over = score["over"] == true;
    let mut out: Vec<String> = score["says"]
        .as_str()
        .map(str::to_string)
        .into_iter()
        .collect();
    out.extend(hands(score));
    if score["scored"] != true {
        return out;
    }
    for player in rows(score, "rows") {
        let from = parts(player);
        let line = standing(player, over);
        out.push(match from.is_empty() {
            true => line,
            false => format!("{line} ({from})"),
        });
    }
    out
}

/// The score on the play table, or nothing for a game that keeps none.
pub fn panel(k: &Kit, score: &Value) -> Option<El> {
    if !score.is_object() {
        return None;
    }
    let over = score["over"] == true;
    let scored = score["scored"] == true;
    let says = score["says"].as_str();
    let hands = hands(score);
    if !scored && says.is_none() && hands.is_empty() {
        return None;
    }
    let mut body = col().w_full().min_w(0.0).gap(6.0).key("score-sheet");
    if let Some(says) = says {
        body = body.child(shell::stack_title(k, says).key("score-says"));
    }
    for (at, line) in hands.iter().enumerate() {
        body = body.child(shell::prose(k, line).key(format!("score-hands-{at}")));
    }
    if !scored {
        return Some(body);
    }
    body = body.child(shell::kicker(k, if over { "Final score" } else { "Score" }));
    for player in rows(score, "rows") {
        let from = parts(player);
        let mut told = col()
            .w_full()
            .min_w(0.0)
            .gap(2.0)
            .child(shell::stack_title(k, &standing(player, over)));
        if !from.is_empty() {
            told = told.child(shell::prose(k, &from));
        }
        body = body.child(row().w_full().min_w(0.0).child(told));
    }
    Some(body)
}
