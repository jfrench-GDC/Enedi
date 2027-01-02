//! What the people at the table saw, measured and agreed on.
//!
//! Some results come from outside the game: how far a marker rolled, whether a
//! tower still stands. An `observe` step has somebody write such a result down,
//! lets others agree with it or object, and has a judge settle what they cannot.
//! The table keeps who said what, so that a result that a person vouched for never
//! passes for one that the rules worked out. A later `observe` step can correct
//! what was written down, and the steps after it read both the old and the new.
//!
//! A `choice` step with a `tell` is a message: only the seats it is for learn what
//! was picked or written, and the author limits what may be said.

use serde_json::{json, Map, Value};

/// What a session keeps of what people said, showed and did at a real table.
pub const STAYS: [&str; 5] = ["observed", "signals", "pushed", "drawings", "physical"];

/// The fields of an `observe` step.
pub const KEYS: [&str; 13] = [
    "as",
    "prompt",
    "type",
    "unit",
    "range",
    "by",
    "agree",
    "judge",
    "corrects",
    "takes_back",
    "whose",
    "reason",
    "shown",
];
/// Whose result a correction is about.
pub const WHOSE: [&str; 2] = ["self", "target"];
/// Who can read a result: everybody, or only those who had a say in it.
pub const SHOWN: [&str; 2] = ["all", "asked"];
/// How many earlier results are kept behind the one that counts.
pub const MOST_BEFORE: usize = 20;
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
pub const NOT_CORRECTED: &str = "There is no correction to take back";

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
        "agreed": notes["agreed"], "objected": notes["objected"],
        "what": step["label"].as_str().map_or(&step["prompt"], |_| &step["label"])});
    if step["takes_back"] == true {
        row["takes_back"] = json!(true);
    }
    for key in ["judge", "why"] {
        if !notes[key].is_null() {
            row[key] = notes[key].clone();
        }
    }
    if before.is_object() {
        // The result before this one, with its own sources. Nothing is rubbed out.
        row["before"] = before.clone();
        let mut last = &mut row;
        for _ in 0..MOST_BEFORE {
            if !last["before"].is_object() {
                return row;
            }
            last = &mut last["before"];
        }
        if let Some(last) = last.as_object_mut() {
            last.remove("before");
        }
    }
    row
}

/// The record that the value now rests on. A correction that was refused changed
/// nothing, and one that was taken back gave way to the one before it.
fn standing(row: &Value) -> Option<&Value> {
    let before = &row["before"];
    if !before.is_object() {
        return (row["takes_back"] != true).then_some(row);
    }
    if before["value"] == row["value"] {
        return standing(before);
    }
    match row["takes_back"] == true {
        true => earlier(before),
        false => Some(row),
    }
}

/// What counted before the last correction that still stands.
pub fn earlier(row: &Value) -> Option<&Value> {
    let last = standing(row)?;
    standing(Some(&last["before"]).filter(|before| before.is_object())?)
}

/// Everything that was written down for this seat to read, the latest first within
/// each result, with who said what and what was corrected.
pub fn log(kept: &Value, seat: Option<&str>, name: impl Fn(&str) -> String) -> Vec<Value> {
    let mut out = vec![];
    for rows in kept.as_object().into_iter().flat_map(Map::values) {
        for (of, row) in rows.as_object().into_iter().flatten() {
            if seat.is_some_and(|seat| !readable(row, seat)) {
                continue;
            }
            let (mut lines, mut at) = (vec![], row);
            while at.is_object() {
                let mut said = at.clone();
                said["was"] = at["before"]["value"].clone();
                lines.extend(line(&said, &name));
                at = &at["before"];
            }
            out.push(json!({"of": name(of), "lines": lines}));
        }
    }
    out
}

/// Whether this seat had a say in a result that only those seats may read.
pub(crate) fn readable(row: &Value, seat: &str) -> bool {
    let to = row["to"].as_array();
    to.is_none_or(|to| to.iter().any(|name| name == seat))
}

/// What somebody is asked, with what the others said so far. `about` is what the
/// open question is about.
pub fn prompt(about: &Value, name: impl Fn(&str) -> String) -> String {
    let words = |key: &str| about[key].as_str().unwrap_or("").trim().to_string();
    let mut lines = vec![words("words")];
    if !about["again"].is_null() {
        lines.push(format!(
            "Take back the last correction? It is {} and would be {} again.",
            says(about, &about["was"]),
            says(about, &about["again"])
        ));
    } else if !about["was"].is_null() {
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
    if let Some(to) = said["to"].as_array() {
        // Everybody hears this line, so it gives nothing away.
        let names: Vec<String> = to.iter().filter_map(Value::as_str).map(&name).collect();
        let what = said["what"].as_str().unwrap_or("A result");
        return Some(format!(
            "{what}: settled. Only {} can read it.",
            names.join(", ")
        ));
    }
    line(said, &name)
}

/// One result in words: what it is, who said so and who settled it.
fn line(said: &Value, name: &impl Fn(&str) -> String) -> Option<String> {
    let what = said["what"].as_str().unwrap_or("The result");
    let words = |value: &Value| says(said, value);
    let list = |rows: &Value| {
        let rows = rows.as_array().into_iter().flatten();
        let names = rows.filter_map(Value::as_str);
        let names: Vec<String> = names.map(|seat| called(seat, name)).collect();
        names.join(", ")
    };
    let mut line = match said["was"].is_null() {
        true => format!("{what}: {}.", words(&said["value"])),
        false if said["was"] == said["value"] => {
            format!("{what} stays at {}.", words(&said["value"]))
        }
        false => {
            let (was, now) = (words(&said["was"]), words(&said["value"]));
            match said["takes_back"] == true {
                true => format!("{what} is {now} again. The correction to {was} is taken back."),
                false => format!("{what} is corrected from {was} to {now}."),
            }
        }
    };
    let sources = said["said"].as_object().into_iter().flatten();
    let sources: Vec<String> = sources
        .map(|(seat, value)| format!("{} says {}", called(seat, name), words(value)))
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
        line.push_str(&format!(" {} settles it.", called(judge, name)));
    }
    if let Some(why) = said["why"].as_str() {
        line.push_str(&format!(" \u{201c}{why}\u{201d}"));
    }
    Some(line)
}

/// Whether any step under this node is like that.
pub fn any_step(node: &Value, like: impl Fn(&Value) -> bool + Copy) -> bool {
    match node {
        Value::Object(map) => {
            (map.contains_key("op") && like(node))
                || map.values().any(|child| any_step(child, like))
        }
        Value::Array(rows) => rows.iter().any(|row| any_step(row, like)),
        _ => false,
    }
}

/// Whether somebody this step asks or tells is whoever the action is aimed at.
pub fn needs_aim(step: &Value) -> bool {
    let target = |who: &Value| who == "target";
    let asks = |step: &Value| ["by", "agree"].iter().any(|key| target(&step[*key]["who"]));
    match step["op"].as_str() {
        Some("observe") => asks(step) || target(&step["whose"]) || target(&step["judge"]),
        Some("sketch" | "physical") => asks(step),
        Some("choice") => target(&step["tell"]["who"]),
        _ => false,
    }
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
        .find_map(|step| {
            let rows = &kept[name(step)];
            let rows: Vec<&Value> = match step["whose"] == "target" {
                true => rows.as_object().into_iter().flat_map(Map::values).collect(),
                false => vec![&rows[subject]],
            };
            if !rows.iter().any(|row| row.is_object()) {
                return Some(NOTHING);
            }
            let back = step["takes_back"] == true && rows.iter().all(|row| earlier(row).is_none());
            back.then_some(NOT_CORRECTED)
        });
    missing.map(str::to_string)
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
    for key in ["reason", "takes_back"] {
        if !step[key].is_null() && !step[key].is_boolean() {
            fault(key, "this is on or off");
        }
    }
    if step["corrects"].is_null() {
        for key in ["takes_back", "whose"] {
            if !step[key].is_null() {
                fault(
                    key,
                    "only a correction has this, so choose what it corrects",
                );
            }
        }
    }
    for (key, allowed, words) in [
        ("whose", WHOSE, "choose whose result is corrected"),
        ("shown", SHOWN, "choose who can read the result"),
    ] {
        if !step[key].is_null() && !allowed.iter().any(|one| step[key] == *one) {
            fault(key, words);
        }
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

/// The lines the table hears about results that were settled, and about messages
/// that were sent, just now.
pub fn lines(applied: &Value, heard: usize, name: impl Fn(&str) -> String) -> Vec<String> {
    let rows = applied["events"].as_array().into_iter().flatten();
    rows.skip(heard)
        .filter_map(|event| match event["id"].as_str()? {
            "observed" => told(event, &name),
            "launched" => crate::skill_tests::told(event, &name),
            "sketched" => crate::sketches::told(event, &name),
            "stood" => crate::props::told(event, &name),
            "signalled" => {
                let to = event["payload"]["to"].as_array()?.iter();
                let to: Vec<String> = to.filter_map(Value::as_str).map(&name).collect();
                let from = name(event["payload"]["from"].as_str()?);
                Some(format!("{from} sends a message to {}.", to.join(", ")))
            }
            _ => None,
        })
        .collect()
}

/// The fields of `tell`.
pub const TELL_KEYS: [&str; 5] = ["who", "when", "never", "most", "seen"];
/// What the others learn: that a message was sent, or nothing at all.
pub const SEEN: [&str; 2] = ["that", "nothing"];
/// How many messages a table keeps. The oldest go first.
pub const KEPT: usize = 40;
pub const NOBODY: &str = "There is nobody to tell";

pub fn tells(node: &Value) -> bool {
    node["tell"].is_object()
}

/// Why a message may not say this, if it may not. `never` holds the words that
/// are not allowed.
pub fn unsaid(words: &str, never: &[String], most: Option<i64>) -> Result<(), String> {
    let count = words.split_whitespace().count() as i64;
    if let Some(most) = most.filter(|most| count > *most) {
        let word = if most == 1 { "word" } else { "words" };
        return Err(format!("Say it in at most {most} {word}"));
    }
    // Spaces and marks do not make another word of it.
    let plain = |words: &str| -> String {
        let letters = words.chars().filter(|one| one.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let said = plain(words);
    let found = never.iter().find(|word| {
        let word = plain(word);
        !word.is_empty() && said.contains(&word)
    });
    found.map_or(Ok(()), |word| {
        Err(format!("You may not say \u{201c}{word}\u{201d}"))
    })
}

/// The messages that this seat sent or got, with names, the latest last.
pub fn shown(kept: &Value, seat: &str, name: impl Fn(&str) -> String) -> Vec<String> {
    let rows = kept.as_array().into_iter().flatten();
    rows.filter(|row| meant_for(row, seat))
        .map(|row| {
            let words = row["words"].as_str().unwrap_or("");
            let to = row["to"].as_array().into_iter().flatten();
            let to: Vec<String> = to.filter_map(Value::as_str).map(&name).collect();
            match row["from"] == seat {
                true => format!("You told {}: {words}", to.join(", ")),
                false => format!(
                    "{} told you: {words}",
                    name(row["from"].as_str().unwrap_or(""))
                ),
            }
        })
        .collect()
}

fn meant_for(row: &Value, seat: &str) -> bool {
    let to = row["to"].as_array().into_iter().flatten();
    row["from"] == seat || to.into_iter().any(|name| name == seat)
}

/// Take out of a view the messages that are for others.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            if let Some(all) = map.get_mut("observed").and_then(Value::as_object_mut) {
                for rows in all.values_mut().filter_map(Value::as_object_mut) {
                    rows.retain(|_, row| readable(row, seat));
                }
            }
            if map.get("id").is_some_and(|id| id == "observed") && !readable(&map["payload"], seat)
            {
                let all = &map["payload"];
                let left = json!({"what": all["what"], "to": all["to"]});
                map.insert("payload".into(), left);
            }
            crate::sketches::hide(map, seat);
            if map.get("talk").is_some_and(|talk| !readable(talk, seat)) {
                map.insert("talk".into(), Value::Null);
                map.insert(
                    "prompt".into(),
                    json!("Others settle something between them."),
                );
            }
            if let Some(rows) = map.get_mut("signals").and_then(Value::as_array_mut) {
                rows.retain(|row| meant_for(row, seat));
            }
            let private: Vec<String> = (map.get("locals_meta").and_then(Value::as_object))
                .into_iter()
                .flatten()
                .filter(|(_, meta)| meta["told"].is_object() && !meant_for(&meta["told"], seat))
                .map(|(name, _)| name.clone())
                .collect();
            for part in ["locals", "locals_meta", "outputs"] {
                if let Some(rows) = map.get_mut(part).and_then(Value::as_object_mut) {
                    rows.retain(|name, _| !private.contains(name));
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

/// What is wrong with the `tell` on a question, and where.
pub fn tell_faults(step: &Value) -> Vec<(String, &'static str)> {
    let tell = &step["tell"];
    let mut out = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((format!("tell{field}"), text));
    let Some(map) = tell.as_object() else {
        fault("", "say who hears the answer");
        return out;
    };
    for key in map.keys().filter(|key| !TELL_KEYS.contains(&key.as_str())) {
        fault(&format!(".{key}"), "a message has no such field");
    }
    if !crate::seats::WHO.contains(&tell["who"].as_str().unwrap_or("")) {
        fault(".who", "choose who hears the answer");
    }
    if !tell["seen"].is_null() && !SEEN.iter().any(|seen| tell["seen"] == *seen) {
        fault(".seen", "choose what the others learn");
    }
    let written = step["write"].is_i64();
    if !tell["most"].is_null() && !(written && tell["most"].as_i64().is_some_and(|n| n > 0)) {
        fault(
            ".most",
            "only a written message has a number of words, from 1 up",
        );
    }
    if !tell["never"].is_null() && !(written && tell["never"].is_array()) {
        fault(
            ".never",
            "only a written message has words that are not allowed",
        );
    }
    let one = ["participant", "participants", "external", "sealed"];
    let several = crate::seats::several(step["ask"]["who"].as_str().unwrap_or(""));
    if several || one.iter().any(|key| !step[*key].is_null()) {
        fault(
            "",
            "a message comes from one player, so ask one player for it",
        );
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault(
            "",
            "name this question, so that the table can keep the message",
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_keeps_to_the_words_it_may_use() {
        let never = ["Ship".to_string(), "two words".into(), "!".into()];
        let may = |words: &str, most| unsaid(words, &never, most);
        assert_eq!(may("sail", Some(1)), Ok(()));
        for words in ["SHIP", "s-h-i-p", "steamships", "s h i p", "Two  Words"] {
            assert!(may(words, None).is_err(), "{words}");
        }
        assert_eq!(may("a b", Some(1)).unwrap_err(), "Say it in at most 1 word");
    }

    #[test]
    fn only_who_it_is_for_reads_a_message() {
        let told = json!({"from": "ada", "to": ["bo"], "words": "Red"});
        let kept = json!({"signals": [told], "frames": [{"locals": {"hint": "red", "x": 1},
            "locals_meta": {"hint": {"told": told, "value": "red"}, "x": {"value": 1}}}]});
        for (seat, reads) in [("ada", true), ("bo", true), ("cy", false)] {
            let mut view = kept.clone();
            hide(&mut view, seat);
            assert_eq!(
                view.to_string().to_lowercase().contains("red"),
                reads,
                "{seat}: {view}"
            );
            assert_eq!(view["frames"][0]["locals"]["x"], 1);
        }
        let said = |seat: &str| shown(&kept["signals"], seat, str::to_uppercase);
        assert_eq!(said("ada"), ["You told BO: Red"]);
        assert_eq!(said("bo"), ["ADA told you: Red"]);
        assert!(said("cy").is_empty());
    }
}
