//! What the people at the table saw, measured and agreed on.
//!
//! Some results come from outside the game: how far a marker rolled, whether a
//! tower still stands. An `observe` step has somebody write such a result down,
//! lets others agree with it or object, and has a judge settle what they cannot.
//! The table keeps who said what, so that a result that a person vouched for never
//! passes for one that the rules worked out. A later `observe` step can correct
//! what was written down, and the steps after it read both the old and the new.

use serde_json::{json, Map, Value};

/// The fields of an `observe` step.
pub const KEYS: [&str; 10] = [
    "as", "prompt", "type", "unit", "range", "by", "agree", "judge", "corrects", "reason",
];
pub const KINDS: [&str; 2] = ["number", "boolean"];
/// Who settles a result that not everybody agrees on.
pub const JUDGES: [&str; 5] = ["gm", "self", "target", "next", "previous"];
/// What a judge can be called where no seat is meant.
pub const GM: &str = "gm";
/// The most characters in a reason.
pub const MOST_WORDS: i64 = 200;
/// How often a result is taken again before a rule that names no judge gives up.
pub const MOST_TRIES: i64 = 5;
pub const NOTHING: &str = "Nothing has been written down yet";

/// Under which name a step keeps its result.
pub fn name(step: &Value) -> &str {
    let corrected = step["corrects"].as_str().filter(|name| !name.is_empty());
    corrected.or(step["as"].as_str()).unwrap_or("")
}

pub fn says(step: &Value, value: &Value) -> String {
    match value {
        Value::Bool(true) => "yes".into(),
        Value::Bool(false) => "no".into(),
        value => {
            let unit = step["unit"].as_str().unwrap_or("").trim();
            format!("{value} {unit}").trim_end().to_string()
        }
    }
}

/// What a seat may answer when it is asked for the result itself.
pub fn open(step: &Value, range: [i64; 2]) -> Value {
    match step["type"] == "boolean" {
        true => json!({"options": [
            {"id": "yes", "label": "Yes", "value": true},
            {"id": "no", "label": "No", "value": false}]}),
        false => json!({"from": range[0], "to": range[1]}),
    }
}

/// What a seat may answer when it is asked whether a result is right.
pub fn verdict() -> Value {
    json!({"options": [
        {"id": "agree", "label": "I agree", "value": true},
        {"id": "object", "label": "I do not agree", "value": false}]})
}

/// One result, and everything the table has to know about where it came from.
pub fn record(step: &Value, notes: &Value, before: &Value) -> Value {
    let mut row = json!({"value": notes["value"], "unit": step["unit"], "said": notes["said"],
        "agreed": notes["agreed"], "objected": notes["objected"]});
    for key in ["judge", "why"] {
        if !notes[key].is_null() {
            row[key] = notes[key].clone();
        }
    }
    if before.is_object() {
        // The result before this one, with its own sources. Nothing is rubbed out.
        row["before"] = before.clone();
    }
    row
}

/// What somebody is asked, with what the others said so far. `about` is what the
/// open question is about.
pub fn prompt(about: &Value, name: impl Fn(&str) -> String) -> String {
    let words = |key: &str| about[key].as_str().unwrap_or("").trim().to_string();
    let mut lines = vec![words("words")];
    if !about["was"].is_null() {
        lines.push(format!("It was {}.", says(about, &about["was"])));
    }
    for (seat, value) in about["said"].as_object().into_iter().flatten() {
        lines.push(format!(
            "{} says {}.",
            called(seat, &name),
            says(about, value)
        ));
    }
    if let Some(why) = about["why"].as_str() {
        lines.push(format!("\u{201c}{why}\u{201d}"));
    }
    lines.push(words("ask"));
    lines.retain(|line| !line.is_empty());
    lines.join(" ")
}

fn called(seat: &str, name: &impl Fn(&str) -> String) -> String {
    match seat {
        GM => "The GM".into(),
        seat => name(seat),
    }
}

/// Put the names of the people at the table into an open question.
pub fn name_prompt(pause: &mut Value, name: impl Fn(&str) -> String) {
    if pause["talk"].is_object() {
        pause["prompt"] = json!(prompt(&pause["talk"], name));
    }
}

/// The line that the table hears when a result is settled.
pub fn told(event: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    let said = event["payload"].as_object().map(|_| &event["payload"])?;
    let what = said["what"].as_str().unwrap_or("The result");
    let words = |value: &Value| says(said, value);
    let list = |rows: &Value| {
        let rows = rows.as_array().into_iter().flatten();
        let names = rows.filter_map(Value::as_str);
        let names: Vec<String> = names.map(|seat| called(seat, &name)).collect();
        names.join(", ")
    };
    let mut line = match said["was"].is_null() {
        true => format!("{what}: {}.", words(&said["value"])),
        false if said["was"] == said["value"] => {
            format!("{what} stays at {}.", words(&said["value"]))
        }
        false => {
            let (was, now) = (words(&said["was"]), words(&said["value"]));
            format!("{what} is corrected from {was} to {now}.")
        }
    };
    let sources = said["said"].as_object().into_iter().flatten();
    let sources: Vec<String> = sources
        .map(|(seat, value)| format!("{} says {}", called(seat, &name), words(value)))
        .collect();
    if !sources.is_empty() {
        line.push_str(&format!(" {}.", sources.join(", ")));
    }
    for (key, one, many) in [
        ("agreed", "agrees", "agree"),
        ("objected", "objects", "object"),
    ] {
        let who = list(&said[key]);
        if !who.is_empty() {
            let verb = if who.contains(", ") { many } else { one };
            line.push_str(&format!(" {who} {verb}."));
        }
    }
    if let Some(judge) = said["judge"].as_str() {
        line.push_str(&format!(" {} settles it.", called(judge, &name)));
    }
    if let Some(why) = said["why"].as_str() {
        line.push_str(&format!(" \u{201c}{why}\u{201d}"));
    }
    Some(line)
}

/// Every step under this node that writes down a new result.
pub fn writers(node: &Value) -> Vec<&Value> {
    fn look<'a>(node: &'a Value, found: &mut Vec<&'a Value>) {
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| look(row, found)),
            Value::Object(map) => {
                if node["op"] == "observe" && node["corrects"].is_null() {
                    found.push(node);
                }
                if !map.contains_key("lit") {
                    map.values().for_each(|row| look(row, found));
                }
            }
            _ => {}
        }
    }
    let mut found = vec![];
    look(node, &mut found);
    found
}

/// Whether the actions of this seat can correct something already, and if not why.
pub fn blocked(kept: &Value, procedure: &Value, subject: &str) -> Option<String> {
    let steps = procedure["steps"].as_array().into_iter().flatten();
    let missing = steps
        .filter(|step| step["op"] == "observe" && step["corrects"].is_string())
        .any(|step| !kept[name(step)][subject].is_object());
    missing.then(|| NOTHING.to_string())
}

/// What is wrong with an `observe` step, and where.
pub fn faults(step: &Value, known: &[&Value]) -> Vec<(String, &'static str)> {
    let mut out = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name the result so later steps can read it");
    }
    if step["prompt"]
        .as_str()
        .is_none_or(|words| words.trim().is_empty())
    {
        fault("prompt", "say what somebody has to measure or look at");
    }
    let kind = step["type"].as_str().unwrap_or("number");
    if !KINDS.contains(&kind) {
        fault("type", "a result is a number, or yes or no");
    }
    if kind == "number" && !step["range"].is_object() {
        fault(
            "range",
            "give the lowest and the highest result that can be true",
        );
    }
    for key in ["by", "agree"] {
        let ask = &step[key];
        let who = ask["who"].as_str().unwrap_or("");
        let gm = who == GM;
        if !ask.is_null() && !gm && !crate::seats::WHO.contains(&who) {
            fault(&format!("{key}.who"), "choose which seats are asked");
        }
        if gm && !ask["when"].is_null() {
            fault(
                &format!("{key}.when"),
                "the GM has no character to ask about",
            );
        }
    }
    let judge = step["judge"].as_str();
    if !step["judge"].is_null() && !judge.is_some_and(|who| JUDGES.contains(&who)) {
        fault("judge", "choose who settles a result that is disputed");
    }
    let several = crate::seats::several(step["by"]["who"].as_str().unwrap_or(""));
    if judge.is_some() && step["agree"].is_null() && !several {
        fault("judge", "nobody can object, so there is nothing to settle");
    }
    if let Some(name) = step["corrects"].as_str() {
        match known.iter().find(|row| row["as"] == name) {
            None => fault("corrects", "choose a result that another step writes down"),
            Some(first) if first["type"].as_str().unwrap_or("number") != kind => {
                fault("type", "a correction gives the same kind of result")
            }
            _ => {}
        }
    }
    if !step["reason"].is_null() && !step["reason"].is_boolean() {
        fault("reason", "this is on or off");
    }
    out
}

/// The value of a question's row, and the seat that gave it.
pub fn given(rows: &Value) -> Map<String, Value> {
    let rows = rows.as_array().into_iter().flatten();
    rows.filter_map(|row| {
        let seat = row["seat"].as_str()?.to_string();
        Some((seat, row["picks"][0]["value"].clone()))
    })
    .collect()
}

/// The lines the table hears about results that were settled just now.
pub fn lines(applied: &Value, heard: usize, name: impl Fn(&str) -> String) -> Vec<String> {
    let rows = applied["events"].as_array().into_iter().flatten();
    rows.skip(heard)
        .filter(|event| event["id"] == "observed")
        .filter_map(|event| told(event, &name))
        .collect()
}
