//! An editor's changes to a scenario: merged, checked and written back.
//!
//! The scenario board and a running table's design sheet both save through here,
//! so a field either one may change is the same field, refused for the same
//! reason. Keys an editor does not know stay in the file.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::content;
use crate::scenario_check;
use crate::scenario_file::Source;

/// What an editor may replace. Everything else on the file is kept.
const EDITABLE: &[&str] = &[
    "title",
    "description",
    "genre",
    "setup",
    "voice",
    "art",
    "starting_location",
    "ending_location",
    "designer",
    "author",
    "publisher",
    "developer",
    "built_in",
    "npcs",
    "locations",
    "items",
    "facts",
    "objectives",
    "encounters",
    "journal",
    "reactions",
    "play",
    "variant",
    "modules",
];

pub const RULES_STAY: &str =
    "A game in play keeps its rule set. Change it in Studio, then start a new game.";
pub const READ_ONLY: &str = "Catalog scenario — make a copy to edit.";

/// `current` with the fields an editor posted. An empty party is an editor that
/// does not hold the sheets, so it cannot take them away.
pub fn merge(current: &Value, posted: &Value) -> Value {
    let mut merged = current.clone();
    let Some(object) = merged.as_object_mut() else {
        return merged;
    };
    for key in EDITABLE {
        if let Some(value) = posted.get(*key) {
            object.insert((*key).to_string(), value.clone());
        }
    }
    if let Some(ruleset) = posted.get("ruleset").and_then(Value::as_str) {
        let next = ruleset.trim().to_ascii_lowercase();
        if !next.is_empty() {
            object.insert("ruleset".into(), json!(next));
        }
    }
    if let Some(party) = posted.get("party").and_then(Value::as_array) {
        if !party.is_empty() {
            object.insert("party".into(), json!(party));
        }
    }
    merged
}

/// The reader's refusals end with what became of an import. A check imports
/// nothing, so it leaves that out.
fn as_checked(issue: &str) -> String {
    issue.replace(" This file was not imported.", "")
}

/// The lists that a list of edits may add to, change or take from, by id.
const LISTS: &[&str] = &[
    "locations",
    "items",
    "npcs",
    "facts",
    "objectives",
    "encounters",
];

/// What a list of edits may set whole.
const WORDS: &[&str] = &[
    "variant",
    "modules",
    "title",
    "description",
    "setup",
    "voice",
    "starting_location",
    "ending_location",
    "journal",
    "ruleset",
    "designer",
    "author",
    "publisher",
    "developer",
    "built_in",
];

/// What an editor would post after these edits to `current`, or what is wrong
/// with them. Each names one row by its id, or sets one field.
pub fn posted(current: &Value, edits: &Value) -> Result<Value, Vec<String>> {
    let Some(edits) = edits.as_array() else {
        return Err(vec!["ops must be a list".into()]);
    };
    let mut out = Map::new();
    let mut issues = Vec::new();
    for (index, edit) in edits.iter().enumerate() {
        if let Err(why) = one_edit(current, &mut out, edit) {
            issues.push(format!("op {index}: {why}"));
        }
    }
    if issues.is_empty() {
        Ok(Value::Object(out))
    } else {
        Err(issues)
    }
}

fn one_edit(current: &Value, out: &mut Map<String, Value>, edit: &Value) -> Result<(), String> {
    if !edit.is_object() {
        return Err("must be a mapping".into());
    }
    let word = |key: &str| edit[key].as_str().unwrap_or_default().trim().to_string();
    let kind = word("op").to_lowercase();
    if kind == "set" {
        let path = word("path");
        if !WORDS.contains(&path.as_str()) {
            return Err(format!(
                "set path '{path}' is not allowed (use upsert/patch/remove for collections)"
            ));
        }
        let value = edit.get("value").ok_or("set requires value")?;
        out.insert(path, value.clone());
        return Ok(());
    }
    if !["upsert", "patch", "remove"].contains(&kind.as_str()) {
        return Err(format!("unknown op '{kind}'"));
    }
    let list = word("collection");
    if !LISTS.contains(&list.as_str()) {
        return Err(format!("collection '{list}' is not allowed"));
    }
    let id = edit["id"].as_str().filter(|id| !id.is_empty());
    let id = id.ok_or_else(|| format!("{kind} requires a string id"))?;
    let rows = out.entry(list.clone()).or_insert_with(|| {
        let held = current[&list].as_array().cloned();
        json!(held.unwrap_or_default())
    });
    let Some(rows) = rows.as_array_mut() else {
        return Ok(());
    };
    let at = rows.iter().position(|row| row["id"] == id);
    let mut row = match kind.as_str() {
        "remove" => {
            if let Some(at) = at {
                rows.remove(at);
            }
            return Ok(());
        }
        "upsert" => edit["value"]
            .as_object()
            .cloned()
            .ok_or("upsert requires a mapping value")?,
        _ => {
            let fields = edit["fields"]
                .as_object()
                .ok_or("patch requires a mapping fields")?;
            let held = at.and_then(|at| rows[at].as_object().cloned());
            let mut row = held.ok_or_else(|| format!("no {list} row with id '{id}'"))?;
            row.extend(fields.clone());
            row
        }
    };
    row.insert("id".into(), json!(id));
    match at {
        Some(at) => rows[at] = Value::Object(row),
        None => rows.push(Value::Object(row)),
    }
    Ok(())
}

/// `{ok, issues, warnings, document}`. An issue stops the save.
pub fn check(document: &Value) -> Value {
    let text = crate::yaml_out::to_string(document).unwrap_or_default();
    let report: Value = serde_json::from_str(&content::import_scenario(&text)).unwrap_or(json!({}));
    let (warnings, issues): (Vec<String>, Vec<String>) = if report["ok"] == json!(true) {
        scenario_check::issues(&report["document"])
            .into_iter()
            .partition(|issue| issue.starts_with("warning:"))
    } else {
        (
            Vec::new(),
            refusals(&report)
                .iter()
                .map(|issue| as_checked(issue))
                .collect(),
        )
    };
    json!({"ok": issues.is_empty(), "issues": issues, "warnings": warnings, "document": document})
}

/// [`check`] a file that may be a table file, with the journal beside it.
#[cfg(not(target_arch = "wasm32"))]
pub fn check_file(path: &std::path::Path) -> Result<Value, String> {
    let held = crate::scenario_file::read(path)
        .map_err(|err| format!("{} could not be read: {err}", path.display()))?;
    let journal = held.journal.as_ref().map(|(_, text)| text.as_str());
    let (scenario, _) =
        content::table_text(&held.text, journal).map_err(|issue| as_checked(&issue))?;
    Ok(check(&scenario.ok_or(
        "The file has no places, so it is not a scenario.",
    )?))
}

/// What an import refused, one line for each problem.
pub fn refusals(report: &Value) -> Vec<String> {
    report["diagnostics"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            let path = row["path"].as_str().unwrap_or("");
            let message = row["message"].as_str().unwrap_or("Not imported.");
            if path.is_empty() || path == "/" {
                message.to_string()
            } else {
                format!("{path}: {message}")
            }
        })
        .collect()
}

/// The files that hold `merged`. A journal kept in its own file goes back there,
/// and only when it changed. `beside` is what a table file carries that is not
/// part of its scenario.
pub fn written(
    held: &Source,
    current: &Value,
    merged: &Value,
    beside: &Map<String, Value>,
) -> Result<Source, String> {
    let yaml = |value: &Value| crate::yaml_out::to_string(value);
    let mut main = merged.clone();
    let name = merged["journal_file"].as_str().unwrap_or("").trim();
    let mut journal = None;
    if !name.is_empty() {
        // Entries written in the scenario itself move to the journal's file too.
        let split =
            crate::yaml_out::read(&held.text).is_ok_and(|file| file.get("journal").is_some());
        if let Some(rows) = merged.get("journal") {
            if split || current.get("journal") != Some(rows) {
                journal = Some((
                    name.to_string(),
                    format!(
                        "# Written by the scenario editor (journal).\n{}",
                        yaml(&json!({"journal": rows}))?
                    ),
                ));
            }
        }
        if let Some(object) = main.as_object_mut() {
            object.remove("journal");
        }
    }
    if let Some(object) = main.as_object_mut() {
        object.extend(beside.clone());
    }
    Ok(Source {
        text: format!("# Written by the scenario editor.\n{}", yaml(&main)?),
        journal,
    })
}

/// A campaign in play, moved onto an edited scenario. `old` and `new` are the
/// campaigns that a fresh start would give before and after the edit. What play
/// changed stays, and the rest follows the edit. The rules are left alone.
pub fn follow(live: &Value, old: &Value, new: &Value) -> Result<Value, String> {
    if old["ruleset"] != new["ruleset"] {
        return Err(RULES_STAY.into());
    }
    let places = ids(&new["locations"]);
    if let Some(here) = live["current_location"]
        .as_str()
        .filter(|id| !id.is_empty())
    {
        if !places.contains(here) {
            return Err(format!(
                "The table is at \"{here}\". Move it somewhere else before you remove that place."
            ));
        }
    }
    let seats = ids(&new["seats"]);
    if let Some(seat) = ids(&live["seats"]).difference(&seats).next() {
        return Err(format!("\"{seat}\" is in this game and cannot be removed."));
    }
    for section in ["locations", "npcs", "items", "facts", "encounters"] {
        let kept = ids(&new["scenario"][section]);
        for id in ids(&old["scenario"][section]).difference(&kept) {
            if mentions(&live["progress"], id) {
                return Err(format!(
                    "This game already uses \"{id}\", so it cannot be removed. Nothing was saved."
                ));
            }
        }
    }
    let mut next = live.clone();
    for key in [
        "title",
        "locations",
        "facts",
        "seats",
        "turn_order",
        "progress",
    ] {
        match three_way(old.get(key), new.get(key), live.get(key)) {
            Some(value) => next[key] = value,
            None => {
                if let Some(object) = next.as_object_mut() {
                    object.remove(key);
                }
            }
        }
    }
    next["scenario"] = new["scenario"].clone();
    next["scenario_revision"] = new["scenario_revision"].clone();
    Ok(next)
}

/// What the edit made of a value that play may have changed too. Where both
/// changed the same thing, play keeps it.
fn three_way(old: Option<&Value>, new: Option<&Value>, live: Option<&Value>) -> Option<Value> {
    if old == new || new == live {
        return live.cloned();
    }
    if live == old {
        return new.cloned();
    }
    match (new, live) {
        (Some(Value::Object(new)), Some(Value::Object(live))) => {
            let empty = Map::new();
            let old = old.and_then(Value::as_object).unwrap_or(&empty);
            let keys: BTreeSet<&String> = new.keys().chain(live.keys()).collect();
            let merged: Map<String, Value> = keys
                .into_iter()
                .filter_map(|key| {
                    three_way(old.get(key), new.get(key), live.get(key))
                        .map(|value| (key.clone(), value))
                })
                .collect();
            Some(Value::Object(merged))
        }
        (Some(Value::Array(new)), Some(Value::Array(live))) if named(new) && named(live) => {
            let old = old.and_then(Value::as_array);
            let was = |id: &Value| old.and_then(|rows| rows.iter().find(|row| row["id"] == *id));
            let mut rows: Vec<Value> = new
                .iter()
                .filter_map(|row| {
                    let held = live.iter().find(|held| held["id"] == row["id"]);
                    match held {
                        Some(held) => three_way(was(&row["id"]), Some(row), Some(held)),
                        None => Some(row.clone()),
                    }
                })
                .collect();
            // A row that play added belongs to no scenario, so the edit keeps it.
            rows.extend(
                live.iter()
                    .filter(|held| {
                        was(&held["id"]).is_none() && !new.iter().any(|row| row["id"] == held["id"])
                    })
                    .cloned(),
            );
            Some(Value::Array(rows))
        }
        _ => live.cloned(),
    }
}

fn named(rows: &[Value]) -> bool {
    rows.iter().all(|row| row["id"].is_string())
}

fn ids(rows: &Value) -> BTreeSet<&str> {
    rows.as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().or_else(|| row["id"].as_str()))
        .collect()
}

fn mentions(value: &Value, name: &str) -> bool {
    match value {
        Value::String(text) => text == name,
        Value::Array(rows) => rows.iter().any(|row| mentions(row, name)),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| key == name || mentions(value, name)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seed(scenario: Value) -> Value {
        json!({
            "ruleset": "tide", "title": scenario["title"], "seats": ["ada"], "turn_order": ["ada"],
            "locations": scenario["locations"], "facts": scenario["facts"],
            "progress": {"found": {}, "met": [], "objectives": {"Leave": "open"}},
            "scenario": scenario, "scenario_revision": "r",
        })
    }

    #[test]
    fn an_edit_reaches_play_and_play_keeps_what_happened() {
        let old = seed(
            json!({"title": "Quay", "npcs": [{"id": "mara"}, {"id": "tam"}],
            "locations": [{"id": "quay", "name": "Quay"}, {"id": "lane", "name": "Lane"}],
            "facts": [{"id": "tide", "text": "Nine.", "known_by": []}]}),
        );
        let mut live = old.clone();
        live["current_location"] = json!("quay");
        live["facts"][0]["known_by"] = json!(["ada"]);
        live["facts"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "said", "text": "At the table."}));
        live["progress"]["met"] = json!(["mara"]);
        let new = seed(json!({"title": "The Quay", "npcs": [{"id": "mara"}],
            "locations": [{"id": "quay", "name": "Old Quay"}, {"id": "pier", "name": "Pier"}],
            "facts": [{"id": "tide", "text": "Ten.", "known_by": []}]}));

        let next = follow(&live, &old, &new).unwrap();
        assert_eq!(next["title"], "The Quay");
        assert_eq!(next["locations"], new["locations"]);
        assert_eq!(
            next["facts"],
            json!([{"id": "tide", "text": "Ten.", "known_by": ["ada"]},
                   {"id": "said", "text": "At the table."}])
        );
        assert_eq!(next["progress"]["met"], json!(["mara"]));

        let mut gone = new.clone();
        gone["scenario"]["npcs"] = json!([]);
        assert!(follow(&live, &old, &gone).unwrap_err().contains("mara"));
        live["current_location"] = json!("lane");
        assert!(follow(&live, &old, &new).unwrap_err().contains("lane"));
    }

    #[test]
    fn journal_entries_written_in_both_files_survive_a_save() {
        let held = Source {
            text: "id: a\njournal_file: j.yaml\njournal:\n- {id: one, text: One}\n".into(),
            journal: Some(("j.yaml".into(), "journal:\n- {id: two, text: Two}\n".into())),
        };
        let current = json!({"id": "a", "journal_file": "j.yaml",
            "journal": [{"id": "one", "text": "One"}, {"id": "two", "text": "Two"}]});
        let next = written(&held, &current, &current, &Map::new()).unwrap();
        assert!(!next.text.contains("One"));
        let (_, journal) = next.journal.unwrap();
        assert!(journal.contains("One") && journal.contains("Two"));
    }
}
