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
            out.push("a fact has no text".into());
        }
    }
    aims(document, &mut out);
    journal(document, &mut out);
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

fn encounters(document: &Value, out: &mut Vec<String>) {
    for fight in rows(document, "encounters") {
        if rows(fight, "enemies").next().is_none() && !truthy(fight.get("trigger")) {
            out.push(format!(
                "encounter {} has no enemies and no trigger",
                quoted(text(fight, "name"))
            ));
        }
    }
}

/// An aim's reworded text must wait on a fact that something teaches.
fn aims(document: &Value, out: &mut Vec<String>) {
    let mut taught = BTreeSet::new();
    for table in ["items", "locations", "npcs", "encounters"] {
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
    let mut seen = BTreeSet::new();
    for entry in rows(document, "journal").filter(|row| row.is_object()) {
        let id = text(entry, "id").trim();
        if id.is_empty() {
            out.push("journal entry without an id".into());
            continue;
        }
        let name = quoted(id);
        seen.insert(id);
        if text(entry, "text").trim().is_empty() {
            out.push(format!("journal entry {name} has no text"));
        }
        let Some(unlock) = entry
            .get("unlock")
            .filter(|unlock| unlock.as_object().is_some_and(|map| !map.is_empty()))
        else {
            out.push(format!("journal entry {name} has no unlock trigger"));
            continue;
        };
        if let Some(problem) = trigger(document, unlock) {
            match problem.strip_prefix("warning: ") {
                Some(rest) => out.push(format!("warning: journal entry {name} {rest}")),
                None => out.push(format!("journal entry {name} {problem}")),
            }
        }
    }
    for entry in rows(document, "journal") {
        let parent = text(entry, "expands").trim();
        if !parent.is_empty() && !seen.contains(parent) {
            out.push(format!(
                "journal entry {} expands unknown entry {}",
                quoted(text(entry, "id")),
                quoted(parent)
            ));
        }
    }
}

fn trigger(document: &Value, unlock: &Value) -> Option<String> {
    let on = text(unlock, "on").trim();
    let names = |field: &str| text(unlock, field).trim().to_string();
    let (field, known, found) = match on {
        "start" => return None,
        "enter" => {
            let place = names("location");
            let found = find(document, "locations", &place).is_some();
            ("location", place, found)
        }
        "read" => {
            let item = names("item");
            let found = find(document, "items", &item).is_some();
            ("item", item, found)
        }
        "talk" => {
            let person = names("npc");
            let found = find(document, "npcs", &person).is_some();
            ("npc", person, found)
        }
        "examine" | "recall" => {
            let feature = names("feature");
            let found = rows(document, "locations")
                .flat_map(|place| rows(place, "features"))
                .any(|row| text(row, "id") == feature);
            ("feature", feature, found)
        }
        "learn" => {
            let fact = names("fact");
            let found = rows(document, "facts").any(|row| text(row, "id") == fact);
            ("fact", fact, found)
        }
        "see_enemy" | "defeat" => {
            let enemy = names("enemy");
            if enemy.is_empty() {
                return Some(format!("{on} trigger names no enemy"));
            }
            return (!fights(document, &enemy)).then(|| {
                format!(
                    "warning: {on} trigger names enemy {}, which no encounter holds",
                    quoted(&enemy)
                )
            });
        }
        // The importer refuses any other trigger.
        _ => return None,
    };
    (known.is_empty() || !found)
        .then(|| format!("{on} trigger names unknown {field} {}", quoted(&known)))
}

/// Whether an encounter, or an enemy in one, goes by this name.
fn fights(document: &Value, enemy: &str) -> bool {
    rows(document, "encounters").any(|fight| {
        key(fight) == enemy
            || rows(fight, "enemies").any(|foe| {
                ["id", "name", "template_id"].iter().any(|field| {
                    let name = text(foe, field);
                    !name.is_empty()
                        && (name == enemy || name.to_lowercase().replace(' ', "-") == enemy)
                })
            })
    })
}

/// A row by its id, or by its name in any case.
fn find<'a>(document: &'a Value, table: &str, wanted: &str) -> Option<&'a Value> {
    if wanted.is_empty() {
        return None;
    }
    let lower = wanted.to_lowercase();
    rows(document, table)
        .find(|row| key(row) == wanted)
        .or_else(|| {
            rows(document, table).find(|row| {
                key(row).to_lowercase() == lower || text(row, "name").to_lowercase() == lower
            })
        })
}

fn key(row: &Value) -> &str {
    match text(row, "id") {
        "" => text(row, "name"),
        id => id,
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
            "starting_location": "quay",
            "locations": [
                {"id": "quay", "name": "The Quay", "exits": ["The Loft"],
                 "features": [{"id": "crate", "learn": ["tide"]}]},
                {"id": "loft", "name": "The Loft", "exits": []}
            ],
            "facts": [{"id": "tide", "text": "The tide turns at nine."}],
            "encounters": [{"id": "rats", "name": "Rats", "location": "loft",
                            "enemies": [{"name": "Big Rat"}]}],
            "objectives": [{"name": "Leave", "updates": [
                {"requires_fact": "tide", "description": "Leave by nine."}]}],
            "journal": [
                {"id": "a", "text": "It began.", "unlock": {"on": "start"}},
                {"id": "b", "text": "Rope.", "expands": "a", "unlock": {"on": "examine", "feature": "crate"}},
                {"id": "c", "text": "A rat.", "unlock": {"on": "defeat", "enemy": "big-rat"}}
            ]
        })
    }

    #[test]
    fn a_whole_scenario_has_no_issues() {
        assert_eq!(issues(&harbour()), Vec::<String>::new());
    }

    #[test]
    fn each_broken_reference_is_named() {
        let mut document = harbour();
        document["encounters"][0]["enemies"] = json!([]);
        document["objectives"][0]["updates"][0]["requires_fact"] = json!("moon");
        document["journal"][1]["expands"] = json!("z");
        document["journal"][1]["unlock"]["feature"] = json!("chest");
        document["journal"][2]["unlock"]["enemy"] = json!("shark");
        assert_eq!(
            issues(&document),
            [
                "encounter 'Rats' has no enemies and no trigger",
                "aim 'Leave' update waits on unknown fact 'moon'",
                "journal entry 'b' examine trigger names unknown feature 'chest'",
                "warning: journal entry 'c' defeat trigger names enemy 'shark', which no encounter holds",
                "journal entry 'b' expands unknown entry 'z'",
            ]
        );
    }
}
