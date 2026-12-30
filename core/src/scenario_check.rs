//! Whether a scenario is ready to play, read from its imported document.
//!
//! The importer has already refused a file with a place nobody can reach or a
//! reference to nothing. These checks hold for any rules and find what would
//! import and then never happen, such as a journal entry nothing unlocks. What
//! a catalogue rule set asks of its own fields is checked where its builtins run.
//! An issue that starts with `warning:` does not stop a table.

use std::collections::BTreeSet;

use serde_json::Value;

pub fn issues(document: &Value) -> Vec<String> {
    let mut out = Vec::new();
    encounters(document, &mut out);
    for fact in rows(document, "facts") {
        if text(fact, "text").is_empty() {
            out.push("warning: a fact has no text".into());
        }
    }
    aims(document, &mut out);
    journal(document, &mut out);
    out.extend(crate::journeys::misshapen(document));
    unreachable(document, &mut out);
    if rows(document, "objectives").next().is_none() {
        out.push("warning: no objectives defined".into());
    }
    out
}

/// The line `--validate` ends with when nothing is wrong.
pub fn summary(document: &Value) -> String {
    let count = |key: &str| rows(document, key).count();
    format!(
        "{} NPC(s), {} location(s), {} encounter(s).",
        count("npcs"),
        count("locations"),
        count("encounters")
    )
}

/// A place no exit leads to. A draft may hold one, and a rule may send the party there.
pub(crate) fn unreachable(document: &Value, out: &mut Vec<String>) {
    let start = text(document, "starting_location");
    if start.is_empty() {
        return;
    }
    let mut reached = BTreeSet::from([start]);
    let mut pending = vec![start];
    while let Some(current) = pending.pop() {
        for place in rows(document, "locations").filter(|place| text(place, "id") == current) {
            for exit in rows(place, "exits").filter_map(Value::as_str) {
                if reached.insert(exit) {
                    pending.push(exit);
                }
            }
        }
    }
    let named = |place| match text(place, "name") {
        "" => quoted(text(place, "id")),
        name => quoted(name),
    };
    let from = rows(document, "locations")
        .find(|place| text(place, "id") == start)
        .map_or_else(|| quoted(start), named);
    for place in rows(document, "locations").filter(|place| !reached.contains(text(place, "id"))) {
        out.push(format!(
            "warning: no exits lead from {from} to {}. Players can only get there if a rule moves them.",
            named(place)
        ));
    }
}

fn encounters(document: &Value, out: &mut Vec<String>) {
    for fight in rows(document, "encounters") {
        if rows(fight, "enemies").next().is_none() && !truthy(fight.get("trigger")) {
            out.push(format!(
                "warning: encounter {} has no enemies and no trigger",
                quoted(text(fight, "name"))
            ));
        }
    }
}

/// An aim's reworded text must wait on a fact that something teaches.
fn aims(document: &Value, out: &mut Vec<String>) {
    let mut taught = BTreeSet::new();
    for table in ["items", "locations", "npcs", "encounters", "play"] {
        if let Some(rows) = document.get(table) {
            lessons(rows, &mut taught);
        }
    }
    for aim in rows(document, "objectives").filter(|aim| truthy(aim.get("updates"))) {
        let name = match text(aim, "name") {
            "" => quoted("?"),
            name => quoted(name),
        };
        let Some(steps) = aim.get("updates").and_then(Value::as_array) else {
            out.push(format!(
                "aim {name} updates must be a list of {{requires_fact, description}}"
            ));
            continue;
        };
        for step in steps {
            let fact = text(step, "requires_fact").trim();
            if fact.is_empty() || text(step, "description").trim().is_empty() {
                out.push(format!(
                    "aim {name} has an update missing its fact or wording"
                ));
            } else if !rows(document, "facts").any(|row| text(row, "id") == fact) {
                out.push(format!(
                    "aim {name} update waits on unknown fact {}",
                    quoted(fact)
                ));
            } else if !taught.contains(fact) {
                out.push(format!(
                    "warning: aim {name} update waits on fact {}, which no item teaches; the wording never changes",
                    quoted(fact)
                ));
            }
        }
    }
}

/// Every fact a `learn` list names, at any depth.
fn lessons(value: &Value, taught: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            // An adventure's own rule teaches with an effect.
            if map.get("do").and_then(Value::as_str) == Some("learn") {
                taught.extend(map.get("fact").and_then(Value::as_str).map(str::to_string));
            }
            for (name, child) in map {
                if name != "learn" {
                    lessons(child, taught);
                } else if let Some(one) = child.as_str() {
                    taught.insert(one.into());
                } else {
                    let many = child.as_array().into_iter().flatten();
                    taught.extend(many.filter_map(Value::as_str).map(str::to_string));
                }
            }
        }
        Value::Array(list) => list.iter().for_each(|child| lessons(child, taught)),
        _ => {}
    }
}

fn journal(document: &Value, out: &mut Vec<String>) {
    for entry in rows(document, "journal").filter(|entry| !truthy(entry.get("unlock"))) {
        out.push(format!(
            "journal entry {} has no unlock trigger",
            quoted(text(entry, "id"))
        ));
    }
}

fn rows<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(held)) => *held,
        Some(Value::String(words)) => !words.is_empty(),
        Some(Value::Array(list)) => !list.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        Some(Value::Number(number)) => number.as_f64() != Some(0.0),
    }
}

fn quoted(words: &str) -> String {
    if words.contains('\'') && !words.contains('"') {
        format!("\"{words}\"")
    } else {
        format!("'{}'", words.replace('\'', "\\'"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn harbour() -> Value {
        json!({
            "locations": [{"id": "quay", "features": [{"id": "crate", "learn": ["tide"]}]}],
            "facts": [{"id": "tide", "text": "The tide turns at nine."}],
            "encounters": [{"id": "rats", "name": "Rats", "enemies": [{"name": "Big Rat"}]}],
            "objectives": [{"name": "Leave", "updates": [
                {"requires_fact": "tide", "description": "Leave by nine."}]}],
            "journal": [{"id": "a", "text": "It began.", "unlock": {"on": "start"}}]
        })
    }

    #[test]
    fn a_whole_scenario_has_no_issues() {
        assert_eq!(issues(&harbour()), Vec::<String>::new());
    }

    #[test]
    fn a_fact_that_a_rule_teaches_can_be_waited_on() {
        let mut document = harbour();
        document["locations"][0]["features"] = json!([]);
        document["play"] = json!({"topics": [{"gives": [{"do": "learn", "fact": "tide"}]}]});
        assert_eq!(issues(&document), Vec::<String>::new());
    }

    #[test]
    fn a_place_no_exit_leads_to_is_a_warning() {
        let mut document = json!({
            "starting_location": "quay",
            "locations": [
                {"id": "quay", "name": "Quay", "exits": ["inn"]},
                {"id": "inn", "exits": ["quay"]},
                {"id": "loft", "name": "Loft", "exits": ["inn"]}],
            "objectives": [{"name": "Leave"}]
        });
        assert_eq!(
            issues(&document),
            ["warning: no exits lead from 'Quay' to 'Loft'. Players can only get there if a rule moves them."]
        );
        document["locations"][1]["exits"] = json!(["loft"]);
        assert_eq!(issues(&document), Vec::<String>::new());
    }

    #[test]
    fn what_would_never_happen_is_named() {
        let mut document = harbour();
        document["encounters"][0]["enemies"] = json!([]);
        document["locations"][0]["features"] = json!([]);
        document["facts"][0]["text"] = json!("");
        document["journal"][0]["unlock"] = json!({});
        assert_eq!(
            issues(&document),
            [
                "warning: encounter 'Rats' has no enemies and no trigger",
                "warning: a fact has no text",
                "warning: aim 'Leave' update waits on fact 'tide', which no item teaches; the wording never changes",
                "journal entry 'a' has no unlock trigger",
            ]
        );
        document["objectives"][0]["updates"][0]["requires_fact"] = json!("moon");
        assert!(
            issues(&document).contains(&"aim 'Leave' update waits on unknown fact 'moon'".into())
        );
    }
}
