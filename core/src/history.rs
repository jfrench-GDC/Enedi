//! What has been done so far, counted from a moment the author chooses.
//!
//! A `done` rule counts finished actions: every one or some by name, by one player
//! or by anyone, over this turn, this phase, this round, the whole game, or since
//! another action was last played. An action such as "New scene" so begins a
//! window of its author's own. A count can take each action only once.
//!
//! Only the counts some rule in the book reads are kept, and each starts again
//! when its window does, so the record does not grow with the game.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

/// Whose actions count.
pub const BY: [&str; 3] = ["self", "others", "anyone"];
/// Moments every game with turns has. Another is `{"played": action}`.
pub const SINCE: [&str; 4] = ["turn", "phase", "round", "game"];
/// Actions of a player, whatever they are.
pub const ANY: &str = "any";

/// The name a window is kept under.
pub fn window(node: &Value) -> String {
    match &node["since"] {
        Value::Object(since) => {
            let id = since.get("played").and_then(Value::as_str);
            format!("played.{}", id.unwrap_or(""))
        }
        since => since.as_str().unwrap_or("game").to_string(),
    }
}

/// Every window the rules of a book count over.
pub fn windows(document: &Value) -> BTreeSet<String> {
    fn find(node: &Value, out: &mut BTreeSet<String>) {
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| find(row, out)),
            Value::Object(map) => {
                if map.contains_key("done") {
                    out.insert(window(node));
                }
                map.values().for_each(|child| find(child, out));
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    // A switch or a limit that always holds can count too, not only an action.
    find(document, &mut out);
    out
}

/// Where a table keeps its counts, beside the values of its rules.
pub fn key() -> String {
    crate::executor::py_key(&[json!("history")])
}

/// How many turns have ended.
pub fn clock(kept: &Value) -> u64 {
    kept["clock"].as_u64().unwrap_or(0)
}

/// What names the turn, the phase or the round that a table is in. A count kept
/// under another name belongs to one that is over. `book` is a document or a
/// seat's view of one.
pub fn stamp(window: &str, book: &Value, seating: &Value, clock: u64) -> Value {
    if !matches!(window, "turn" | "phase" | "round") {
        return Value::Null;
    }
    if !crate::turns::used(book) {
        // A book that sets no turns has one clock for all of them.
        return json!(clock);
    }
    let (round, phase) = (seating["turn"]["round"].as_u64(), &seating["turn"]["phase"]);
    let phases = book["turns"]["phases"].as_array().into_iter().flatten();
    let mut phases = phases
        .clone()
        .filter(|row| row["id"] == *phase)
        .chain(phases);
    let phase = phases.next().unwrap_or(&Value::Null);
    let round = round.unwrap_or(1);
    match window {
        "round" => json!(round),
        // Everybody's turn lasts as long as a phase they all act in.
        "turn" if phase["who"] != "everyone" => json!([round, phase["id"], clock]),
        _ => json!([round, phase["id"]]),
    }
}

/// The seats whose actions a rule counts, or nobody in particular.
pub fn whose(node: &Value, me: &str, seats: &[String]) -> Option<Vec<String>> {
    match node["by"].as_str().unwrap_or("self") {
        "anyone" => None,
        "others" => Some(seats.iter().filter(|seat| *seat != me).cloned().collect()),
        _ => Some(vec![me.to_string()]),
    }
}

/// What a count comes to at this table.
pub fn read(
    kept: &Value,
    node: &Value,
    seats: Option<&[String]>,
    book: &Value,
    seating: &Value,
) -> Value {
    let now = stamp(&window(node), book, seating, clock(kept));
    let own = |action: &str| {
        let mut rows = book["procedures"].as_array().into_iter().flatten();
        let row = rows.find(|row| row["id"] == action);
        row.is_some_and(|row| row["player_action"] == true || row["responds"].is_object())
    };
    json!(count(&kept["counts"], node, seats, &now, own))
}

/// Count an action that has just finished.
pub fn add(
    kept: &mut Value,
    windows: &BTreeSet<String>,
    (who, action): (&str, &str),
    stamp: impl Fn(&str) -> Value,
) {
    if windows.is_empty() {
        return;
    }
    if !kept.is_object() {
        *kept = json!({});
    }
    for window in windows {
        let now = stamp(window);
        let row = &mut kept[window];
        if row["at"] != now || !row["by"].is_object() {
            *row = json!({"at": now, "by": {}});
        }
        if *window == format!("played.{action}") {
            // This action begins the window, and is not in it.
            row["by"] = json!({});
            continue;
        }
        let count = row["by"][who][action].as_u64().unwrap_or(0);
        row["by"][who][action] = json!(count.saturating_add(1));
    }
}

/// How often something was done. `seats` are the ones whose actions count, and
/// `own` says whether an action is a player's own to take.
pub fn count(
    kept: &Value,
    node: &Value,
    seats: Option<&[String]>,
    now: &Value,
    own: impl Fn(&str) -> bool,
) -> i64 {
    let row = &kept[window(node)];
    if row["at"] != *now {
        return 0;
    }
    let named: Vec<&str> = match &node["done"] {
        Value::Array(rows) => rows.iter().filter_map(Value::as_str).collect(),
        one => one.as_str().into_iter().collect(),
    };
    let every = named.contains(&ANY);
    let mut found: Map<String, Value> = Map::new();
    for (seat, actions) in row["by"].as_object().into_iter().flatten() {
        if seats.is_some_and(|seats| !seats.contains(seat)) {
            continue;
        }
        for (action, times) in actions.as_object().into_iter().flatten() {
            if named.contains(&action.as_str()) || (every && own(action)) {
                let so_far = found.get(action).and_then(Value::as_i64).unwrap_or(0);
                let sum = so_far.saturating_add(times.as_i64().unwrap_or(0));
                found.insert(action.clone(), json!(sum));
            }
        }
    }
    if node["distinct"] == true {
        return found.len() as i64;
    }
    found.values().filter_map(Value::as_i64).sum()
}

/// What is wrong with a count, whatever it is used for.
pub fn faults(node: &Value, known: &BTreeSet<&str>, turns: bool) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut fault = |field: &str, text: &str| out.push((field.to_string(), text.to_string()));
    let named: Vec<&Value> = match &node["done"] {
        Value::Array(rows) => rows.iter().collect(),
        one => vec![one],
    };
    if named.is_empty() {
        fault("done", "choose the actions to count");
    }
    for id in named {
        let id = id.as_str().unwrap_or("");
        if id != ANY && !known.contains(id) {
            fault("done", "choose an action of this book");
        }
    }
    let by = node["by"].as_str().unwrap_or("self");
    if !BY.contains(&by) {
        fault("by", "choose whose actions count");
    }
    match &node["since"] {
        Value::Object(since) => {
            let id = since.get("played").and_then(Value::as_str).unwrap_or("");
            if !known.contains(id) {
                fault("since", "choose the action that starts the count again");
            }
        }
        Value::Null => {}
        since => {
            let since = since.as_str().unwrap_or("");
            if !SINCE.contains(&since) {
                fault("since", "choose when the count starts again");
            } else if since == "phase" && !turns {
                fault("since", "this book has no phases");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        json!({"procedures": [
            {"id": "dig", "available": {"calc": "lt", "of": [
                {"done": ["dig"], "since": "round"}, {"lit": 1}]}},
            {"id": "sing", "steps": [{"op": "branch", "when": {"calc": "eq", "of": [
                {"done": "any", "distinct": true, "since": {"played": "scene"}}, {"lit": 1}]}}]},
        ]})
    }

    #[test]
    fn only_the_windows_a_rule_reads_are_kept() {
        let windows = windows(&doc());
        let names: Vec<_> = windows.iter().map(String::as_str).collect();
        assert_eq!(names, ["played.scene", "round"]);
        let mut kept = Value::Null;
        add(&mut kept, &BTreeSet::new(), ("ada", "dig"), |_| Value::Null);
        assert!(kept.is_null());
    }

    #[test]
    fn a_count_starts_again_with_its_window() {
        let windows = windows(&doc());
        let mut kept = Value::Null;
        let at = |round: i64| {
            move |window: &str| match window {
                "round" => json!(round),
                _ => Value::Null,
            }
        };
        for action in ["dig", "dig", "sing"] {
            add(&mut kept, &windows, ("ada", action), at(1));
        }
        let round = json!({"done": "any", "since": "round"});
        let scene = json!({"done": "any", "distinct": true, "since": {"played": "scene"}});
        let own = |_: &str| true;
        assert_eq!(count(&kept, &round, None, &json!(1), own), 3);
        assert_eq!(count(&kept, &round, None, &json!(2), own), 0);
        assert_eq!(count(&kept, &scene, None, &Value::Null, own), 2);
        let bo = ["bo".to_string()];
        assert_eq!(count(&kept, &round, Some(&bo), &json!(1), own), 0);
        add(&mut kept, &windows, ("bo", "scene"), at(2));
        assert_eq!(count(&kept, &scene, None, &Value::Null, own), 0);
        assert_eq!(count(&kept, &round, Some(&bo), &json!(2), own), 1);
        assert_eq!(count(&kept, &round, Some(&bo), &json!(2), |_| false), 0);
    }

    #[test]
    fn a_count_that_cannot_work_says_why() {
        let known = BTreeSet::from(["dig"]);
        let fields = |node: Value, turns| -> Vec<String> {
            let rows = faults(&node, &known, turns).into_iter();
            rows.map(|(field, _)| field).collect()
        };
        assert!(fields(json!({"done": "any"}), false).is_empty());
        assert_eq!(fields(json!({"done": []}), true), ["done"]);
        assert_eq!(
            fields(json!({"done": ["gone"], "by": "me"}), true),
            ["done", "by"]
        );
        assert_eq!(
            fields(json!({"done": "any", "since": "phase"}), false),
            ["since"]
        );
        assert_eq!(
            fields(json!({"done": "any", "since": {"played": "gone"}}), true),
            ["since"]
        );
    }
}
