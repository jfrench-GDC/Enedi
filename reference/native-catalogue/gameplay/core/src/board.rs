//! Native Studio board save.
//!
//! The board sends the projection it already showed. This writer keeps unknown
//! rows and unknown fields, edits only the identities the board tracked, and
//! refuses a stale source, a catalog file, or a hard problem. The revision is
//! the same hash the table already uses for the loaded document.

use crate::store::python_stored_json;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

const EDITABLE: &[&str] = &[
    "title",
    "description",
    "setup",
    "voice",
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
    "ruleset",
    "party",
    "art",
];

/// Apply one board request to a scenario file.
pub fn apply_board(path: &Path, request: &Value, kit: &Value) -> Result<Value, String> {
    let source = request
        .get("source")
        .and_then(Value::as_str)
        .ok_or("This scenario changed on disk. Reload it before applying this draft.")?;
    let on_disk = fs::read_to_string(path).map_err(|err| err.to_string())?;
    if on_disk != source {
        return Err("This scenario changed on disk. Reload it before applying this draft.".into());
    }
    let current = read_document(path, kit)?;
    let again = fs::read_to_string(path).map_err(|err| err.to_string())?;
    if again != source {
        return Err("This scenario changed on disk. Reload it before applying this draft.".into());
    }
    let dry = request.get("dry").and_then(Value::as_bool).unwrap_or(false);
    let as_owner = request
        .get("as_owner")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if current.get("built_in").and_then(Value::as_bool) == Some(true) && !dry && !as_owner {
        return Err("Catalog scenario — make a copy to edit.".into());
    }
    let before = request.get("before").cloned().unwrap_or(json!({}));
    let after = request.get("after").cloned().unwrap_or(json!({}));
    let posted = board_changes(&current, &before, &after)?;
    if dry || posted.as_object().is_some_and(|map| map.is_empty()) {
        let merged = merge(&current, &posted);
        let mut checked = crate::scenario_check::check_document(&merged, kit);
        checked["document"] = merged;
        return Ok(checked);
    }
    save_document(path, &current, &posted, source, kit)
}

/// Save the document the classic editor posted. A dry check writes nothing.
pub fn save_editor_document(
    path: &Path,
    posted: &Value,
    expected_revision: &str,
    dry: bool,
    kit: &Value,
) -> Result<Value, String> {
    if !posted.is_object() {
        return Err("the editor sent no scenario".into());
    }
    let current = read_document(path, kit)?;
    let revision = document_revision(path, &current)?;
    if !expected_revision.is_empty() && expected_revision != revision {
        return Err("The scenario changed. Copy any unsaved edits, then reopen the editor.".into());
    }
    let merged = merge(&current, posted);
    if dry {
        let mut checked = crate::scenario_check::check_document(&merged, kit);
        checked["document"] = merged;
        return Ok(checked);
    }
    let source = fs::read_to_string(path).map_err(|err| err.to_string())?;
    save_document(path, &current, posted, &source, kit)
}

/// Load a scenario the way play already does: parse the file, merge a sibling
/// journal, and fill kit templates. Stats hashes this document for the live revision.
pub fn load_scenario_document(path: &Path, kit: &Value) -> Result<Value, String> {
    read_document(path, kit)
}

/// Fill kit templates on a scenario document that is already parsed.
pub fn fill_kit_templates(data: &Value, kit: &Value) -> Value {
    resolve_scenario_tables(data, crate::scenario_check::kit_tables(kit))
}

fn read_document(path: &Path, kit: &Value) -> Result<Value, String> {
    let text = fs::read_to_string(path).map_err(|err| err.to_string())?;
    let mut data = parse_text(path, &text)?;
    merge_journal_file(&mut data, path)?;
    Ok(resolve_scenario_tables(
        &data,
        crate::scenario_check::kit_tables(kit),
    ))
}

fn parse_text(path: &Path, text: &str) -> Result<Value, String> {
    let json = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("json"));
    let value: Value = if json {
        serde_json::from_str(text).map_err(|err| err.to_string())?
    } else {
        let yaml: serde_yaml::Value = serde_yaml::from_str(text).map_err(|err| err.to_string())?;
        serde_json::to_value(yaml).map_err(|err| err.to_string())?
    };
    if !value.is_object() {
        return Err(format!(
            "Scenario file {:?} did not parse to a mapping",
            path.display()
        ));
    }
    Ok(value)
}

fn merge_journal_file(data: &mut Value, path: &Path) -> Result<(), String> {
    let rel = data
        .get("journal_file")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if rel.is_empty() {
        return Ok(());
    }
    let journal_path = journal_file_path(path, &rel);
    if !journal_path.is_file() {
        return Err(format!(
            "journal_file {rel:?} not found next to {:?}",
            path.display()
        ));
    }
    let blob = fs::read_to_string(&journal_path).map_err(|err| err.to_string())?;
    let extra = parse_text(&journal_path, &blob)?;
    let entries = if let Some(rows) = extra.get("journal").and_then(Value::as_array) {
        rows.clone()
    } else if let Some(rows) = extra.as_array() {
        rows.clone()
    } else {
        Vec::new()
    };
    let mut journal = data
        .get("journal")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    journal.extend(entries);
    data["journal"] = Value::Array(journal);
    Ok(())
}

fn journal_file_path(scenario_path: &Path, rel: &str) -> PathBuf {
    let candidate = PathBuf::from(rel);
    if candidate.is_absolute() {
        candidate
    } else {
        scenario_path
            .parent()
            .unwrap_or_else(|| Path::new("."))
            .join(rel)
    }
}

fn resolve_scenario_tables(data: &Value, kit: &Value) -> Value {
    let mut out = data.clone();
    for (table_key, kind) in [("items", "items"), ("npcs", "npcs")] {
        let Some(rows) = out.get(table_key).and_then(Value::as_array).cloned() else {
            continue;
        };
        let filled: Vec<Value> = rows
            .into_iter()
            .map(|row| fill_template(row, kit, kind))
            .collect();
        out[table_key] = Value::Array(filled);
    }
    if let Some(encounters) = out.get("encounters").and_then(Value::as_array).cloned() {
        let filled: Vec<Value> = encounters
            .into_iter()
            .map(|mut enc| {
                if let Some(enemies) = enc.get("enemies").and_then(Value::as_array).cloned() {
                    enc["enemies"] = Value::Array(
                        enemies
                            .into_iter()
                            .map(|enemy| fill_template(enemy, kit, "enemies"))
                            .collect(),
                    );
                }
                enc
            })
            .collect();
        out["encounters"] = Value::Array(filled);
    }
    out
}

fn fill_template(row: Value, kit: &Value, kind: &str) -> Value {
    let Some(map) = row.as_object() else {
        return row;
    };
    let tid = map
        .get("template_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if tid.is_empty() {
        return row;
    }
    match lookup_kit(kit, kind, tid) {
        Some(template) => merge_template(map, &template),
        None => row,
    }
}

fn lookup_kit(kit: &Value, kind: &str, template_id: &str) -> Option<Map<String, Value>> {
    let key = template_id.trim().to_ascii_lowercase();
    kit.get(kind)
        .and_then(Value::as_object)
        .and_then(|table| table.get(&key))
        .and_then(Value::as_object)
        .cloned()
}

fn merge_template(instance: &Map<String, Value>, template: &Map<String, Value>) -> Value {
    let mut out = template.clone();
    out.remove("id");
    for (key, value) in instance {
        if key == "id" && !blank(value) {
            out.insert(key.clone(), value.clone());
            continue;
        }
        if blank(value) {
            continue;
        }
        out.insert(key.clone(), value.clone());
    }
    if let Some(tid) = template.get("id").and_then(Value::as_str).map(str::trim) {
        if !tid.is_empty() {
            out.insert("template_id".into(), json!(tid));
        }
    }
    Value::Object(out)
}

fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(rows) => rows.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

fn board_changes(current: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut posted = Map::new();
    let skip: HashSet<&str> = [
        "places",
        "items",
        "people",
        "facts",
        "threats",
        "sheets",
        "file",
        "id",
        "source_yaml",
        "credit",
        "built_in",
        "aims",
    ]
    .into_iter()
    .collect();
    let before_top = filter_keys(before, &skip);
    let after_top = filter_keys(after, &skip);
    apply_fields(
        &mut posted,
        &before_top,
        &after_top,
        &[
            ("title", "title", None),
            ("description", "description", None),
            ("setup", "setup", None),
            ("voice", "voice", None),
            ("art", "art", None),
            ("ruleset", "ruleset", None),
            ("starting", "starting_location", None),
            ("ending", "ending_location", None),
        ],
    )?;
    for (field, label) in [
        ("title", "a title"),
        ("starting", "a starting location"),
        ("ruleset", "a ruleset"),
    ] {
        if before.get(field) != after.get(field)
            && after
                .get(field)
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .is_empty()
        {
            return Err(format!("Choose {label} before saving."));
        }
    }
    for field in ["description", "setup", "voice", "art"] {
        if before.get(field).and_then(Value::as_str).unwrap_or("")
            != after.get(field).and_then(Value::as_str).unwrap_or("")
        {
            posted.insert(
                field.into(),
                json!(after.get(field).and_then(Value::as_str).unwrap_or("")),
            );
        }
    }
    let before_credit = before.get("credit").cloned().unwrap_or(json!({}));
    let after_credit = after.get("credit").cloned().unwrap_or(json!({}));
    if before_credit != after_credit {
        for key in ["designer", "author", "publisher", "developer"] {
            posted.insert(
                key.into(),
                json!(after_credit
                    .get(key)
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()),
            );
        }
    }
    if before.get("built_in") != after.get("built_in") {
        posted.insert(
            "built_in".into(),
            json!(after
                .get("built_in")
                .and_then(Value::as_bool)
                .unwrap_or(false)),
        );
    }
    if before.get("places") != after.get("places") {
        posted.insert(
            "locations".into(),
            rows(
                current.get("locations"),
                before.get("places"),
                after.get("places"),
                "id",
                apply_place,
            )?,
        );
    }
    if before.get("items") != after.get("items") {
        posted.insert(
            "items".into(),
            rows(
                current.get("items"),
                before.get("items"),
                after.get("items"),
                "id",
                apply_item,
            )?,
        );
    }
    if before.get("people") != after.get("people") {
        posted.insert(
            "npcs".into(),
            rows(
                current.get("npcs"),
                before.get("people"),
                after.get("people"),
                "id",
                apply_person,
            )?,
        );
    }
    if before.get("facts") != after.get("facts") {
        posted.insert(
            "facts".into(),
            rows(
                current.get("facts"),
                before.get("facts"),
                after.get("facts"),
                "id",
                apply_fact,
            )?,
        );
    }
    if before.get("threats") != after.get("threats") {
        posted.insert(
            "encounters".into(),
            rows(
                current.get("encounters"),
                before.get("threats"),
                after.get("threats"),
                "id",
                apply_threat,
            )?,
        );
    }
    if before.get("sheets") != after.get("sheets") {
        posted.insert(
            "party".into(),
            rows(
                current.get("party"),
                before.get("sheets"),
                after.get("sheets"),
                "id",
                apply_sheet,
            )?,
        );
    }
    if before.get("aims") != after.get("aims") {
        posted.insert(
            "objectives".into(),
            aims(
                current.get("objectives"),
                before.get("aims"),
                after.get("aims"),
            )?,
        );
    }
    if posted
        .get("party")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.is_empty())
    {
        return Err("Keep at least one default character.".into());
    }
    Ok(Value::Object(posted))
}

fn filter_keys(value: &Value, skip: &HashSet<&str>) -> Map<String, Value> {
    value
        .as_object()
        .map(|map| {
            map.iter()
                .filter(|(key, _)| !skip.contains(key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

type ApplyRow = fn(&Value, &Value, &Value) -> Result<Value, String>;

fn rows(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
    key: &str,
    apply: ApplyRow,
) -> Result<Value, String> {
    let before_rows = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after_rows = after.and_then(Value::as_array).cloned().unwrap_or_default();
    if before_rows == after_rows {
        return Ok(raw.cloned().unwrap_or(json!([])));
    }
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This collection uses a format the Board cannot edit yet.".into());
    }
    let raw_rows = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let originals = index_rows(&before_rows, key)?;
    let edited = index_rows(&after_rows, key)?;
    let mut known = HashMap::new();
    for row in &raw_rows {
        let Some(id) = row.get(key).and_then(Value::as_str) else {
            continue;
        };
        if originals.contains_key(id) {
            if known.contains_key(id) {
                return Err(format!("Duplicate authored {key}: {id}"));
            }
            known.insert(id.to_string(), row.clone());
        }
    }
    if known.len() != originals.len() || originals.keys().any(|id| !known.contains_key(id)) {
        return Err("The Board's rows no longer match the source.".into());
    }
    for row in &raw_rows {
        if let Some(id) = row.get(key).and_then(Value::as_str) {
            if edited.contains_key(id) && !originals.contains_key(id) {
                return Err(format!("An added {key} already exists in the source."));
            }
        }
    }
    let mut pending = Vec::new();
    for row in &after_rows {
        let id = row.get(key).and_then(Value::as_str).unwrap_or("");
        let base = known.get(id).cloned().unwrap_or(json!({}));
        let old = originals.get(id).cloned().unwrap_or(json!({}));
        pending.push(apply(&base, &old, row)?);
    }
    let mut pending = pending.into_iter();
    let mut result = Vec::new();
    for row in &raw_rows {
        if row
            .get(key)
            .and_then(Value::as_str)
            .is_some_and(|id| originals.contains_key(id))
        {
            if let Some(replacement) = pending.next() {
                result.push(replacement);
            }
        } else {
            result.push(row.clone());
        }
    }
    result.extend(pending);
    Ok(Value::Array(result))
}

fn index_rows(rows: &[Value], key: &str) -> Result<HashMap<String, Value>, String> {
    let mut out = HashMap::new();
    for row in rows {
        let id = row.get(key).and_then(Value::as_str).unwrap_or("");
        if id.is_empty() || out.contains_key(id) {
            return Err(format!("Each edited row needs a unique {key}."));
        }
        out.insert(id.to_string(), row.clone());
    }
    Ok(out)
}

fn apply_fields(
    row: &mut Map<String, Value>,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    spec: &[(&str, &str, Option<Convert>)],
) -> Result<(), String> {
    let mut fields: HashSet<String> = before.keys().cloned().collect();
    fields.extend(after.keys().cloned());
    for field in fields {
        if before.get(&field) == after.get(&field) {
            continue;
        }
        let Some((_, name, convert)) = spec.iter().find(|(key, _, _)| *key == field) else {
            return Err(format!(
                "{} is not writable on the Board yet.",
                capitalize(&field.replace('_', " "))
            ));
        };
        set_field(row, name, after.get(&field), *convert)?;
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Convert {
    Csv,
    Lines,
    Integer,
    Number,
    Json,
    Light,
    Lit,
    Kindles,
    GmOnly,
}

fn set_field(
    row: &mut Map<String, Value>,
    key: &str,
    value: Option<&Value>,
    convert: Option<Convert>,
) -> Result<(), String> {
    let empty = match value {
        None | Some(Value::Null) => true,
        Some(Value::String(text)) => text.is_empty(),
        _ => false,
    };
    if empty {
        row.remove(key);
        return Ok(());
    }
    let converted = match convert {
        Some(Convert::Csv) => json!(csv(value.and_then(Value::as_str).unwrap_or(""))),
        Some(Convert::Lines) => json!(lines(value.and_then(Value::as_str).unwrap_or(""))),
        Some(Convert::Integer) => json!(integer(value)?),
        Some(Convert::Number) => json!(number(value)?),
        Some(Convert::Json) => parse_json_field(value)?,
        Some(Convert::Light) => {
            let n = integer(value)?;
            if n == 0 {
                row.remove(key);
                return Ok(());
            }
            json!(n)
        }
        Some(Convert::Lit) => {
            if value == Some(&Value::Bool(false)) {
                json!(false)
            } else {
                row.remove(key);
                return Ok(());
            }
        }
        Some(Convert::Kindles) => {
            if value == Some(&Value::Bool(true)) {
                json!(true)
            } else {
                row.remove(key);
                return Ok(());
            }
        }
        Some(Convert::GmOnly) => {
            if value.and_then(Value::as_bool).unwrap_or(false) {
                json!("gm_secret")
            } else {
                json!("fact")
            }
        }
        None => value.cloned().unwrap_or(Value::Null),
    };
    if converted.is_null() {
        row.remove(key);
    } else {
        row.insert(key.into(), converted);
    }
    Ok(())
}

fn csv(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn lines(value: &str) -> Vec<String> {
    value
        .lines()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn integer(value: Option<&Value>) -> Result<i64, String> {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .ok_or_else(|| format!("{number} is not a whole number.")),
        Some(Value::String(text)) => text
            .trim()
            .parse::<i64>()
            .map_err(|_| format!("{text:?} is not a whole number.")),
        _ => Err("That value is not a whole number.".into()),
    }
}

fn number(value: Option<&Value>) -> Result<f64, String> {
    match value {
        Some(Value::Number(number)) => number
            .as_f64()
            .ok_or_else(|| format!("{number} is not a number.")),
        Some(Value::String(text)) => text
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("{text:?} is not a number.")),
        _ => Err("That value is not a number.".into()),
    }
}

fn parse_json_field(value: Option<&Value>) -> Result<Value, String> {
    match value {
        Some(Value::String(text)) => serde_json::from_str(text).map_err(|err| err.to_string()),
        Some(other) => Ok(other.clone()),
        None => Ok(Value::Null),
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn apply_place(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let skip = [
        "features",
        "clock",
        "clocks",
        "layers",
        "doors",
        "ambience_triggers",
        "exits",
    ];
    apply_fields(
        &mut row,
        &filter_keys(before, &skip.into_iter().collect()),
        &filter_keys(after, &skip.into_iter().collect()),
        &[
            ("id", "id", None),
            ("name", "name", None),
            ("description", "description", None),
            ("ambience", "ambience", None),
            ("music", "music", None),
            ("surface", "surface", None),
            ("ambience_gain", "ambience_gain", Some(Convert::Number)),
            ("music_gain", "music_gain", Some(Convert::Number)),
            ("climate", "environment", None),
            ("environment", "modifies", Some(Convert::Json)),
        ],
    )?;
    if before.get("ambience_triggers").unwrap_or(&json!([]))
        != after.get("ambience_triggers").unwrap_or(&json!([]))
    {
        return Err("Ambience triggers are a Studio preview.".into());
    }
    if before.get("exits") != after.get("exits") {
        let mut old_exits = row.get("exits").cloned().unwrap_or(json!([]));
        if let Some(text) = old_exits.as_str() {
            old_exits = json!(csv(text));
        }
        let Some(old_list) = old_exits.as_array() else {
            return Err("This exits collection uses a format the Board cannot edit yet.".into());
        };
        let before_exits: HashSet<String> = before
            .get("exits")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        let mut known = HashMap::new();
        let mut extras = Vec::new();
        for exit in old_list {
            let identity = exit
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| exit.as_str());
            if let Some(id) = identity.filter(|id| before_exits.contains(*id)) {
                if known.contains_key(id) {
                    return Err(format!("Duplicate exit: {id}"));
                }
                known.insert(id.to_string(), exit.clone());
            } else {
                extras.push(exit.clone());
            }
        }
        let mut next = Vec::new();
        if let Some(exits) = after.get("exits").and_then(Value::as_array) {
            for exit in exits {
                let id = exit.as_str().unwrap_or("");
                next.push(known.get(id).cloned().unwrap_or(json!(id)));
            }
        }
        next.extend(extras);
        row.insert("exits".into(), Value::Array(next));
    }
    if before.get("features") != after.get("features") {
        row.insert(
            "features".into(),
            rows(
                row.get("features"),
                before.get("features"),
                after.get("features"),
                "id",
                apply_feature,
            )?,
        );
    }
    if before.get("doors") != after.get("doors") {
        row.insert(
            "doors".into(),
            rows(
                row.get("doors"),
                before.get("doors"),
                after.get("doors"),
                "to",
                apply_door,
            )?,
        );
        sync_exit_locks(&mut row, after.get("doors").unwrap_or(&json!([])));
    }
    if before.get("clock") != after.get("clock") {
        row.insert(
            "clock".into(),
            sequence(
                row.get("clock"),
                before.get("clock"),
                after.get("clock"),
                apply_clock,
            )?,
        );
    }
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(|rows| rows.is_empty()) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    if before.get("layers") != after.get("layers") {
        row.insert(
            "ambience_layers".into(),
            sequence(
                row.get("ambience_layers"),
                before.get("layers"),
                after.get("layers"),
                apply_layer,
            )?,
        );
    }
    Ok(Value::Object(row))
}

fn apply_feature(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let skip = [
        "check",
        "prose",
        "fail_sound",
        "partial_sound",
        "open_sound",
        "cost",
    ];
    apply_fields(
        &mut row,
        &filter_keys(before, &skip.into_iter().collect()),
        &filter_keys(after, &skip.into_iter().collect()),
        &[
            ("id", "id", None),
            ("name", "name", None),
            ("text", "text", None),
            ("hidden", "hidden", None),
            ("requires_item", "requires_item", None),
            ("blocked_by", "blocked_by", None),
            ("text_unblocked", "text_unblocked", None),
            ("wake_encounter", "wake_encounter", None),
            ("words", "words", Some(Convert::Csv)),
        ],
    )?;
    for (key, spec) in [
        (
            "check",
            &[
                ("ability", "ability", None),
                ("tag", "tag", None),
                ("dc", "dc", Some(Convert::Integer)),
                ("partial", "partial", Some(Convert::Integer)),
            ][..],
        ),
        (
            "prose",
            &[
                ("fail", "fail", None),
                ("partial", "partial", None),
                ("open", "open", None),
            ][..],
        ),
    ] {
        if before.get(key) != after.get(key) {
            let mut nested = row
                .get(key)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            apply_fields(
                &mut nested,
                before
                    .get(key)
                    .and_then(Value::as_object)
                    .unwrap_or(&Map::new()),
                after
                    .get(key)
                    .and_then(Value::as_object)
                    .unwrap_or(&Map::new()),
                spec,
            )?;
            if nested.is_empty() {
                row.remove(key);
            } else {
                row.insert(key.into(), Value::Object(nested));
            }
        }
    }
    if before.get("cost") != after.get("cost") {
        match after.get("cost") {
            Some(Value::Object(cost)) if !cost.is_empty() => {
                let mut next = Map::new();
                for (key, value) in cost {
                    next.insert(key.clone(), json!(integer(Some(value))?));
                }
                row.insert("cost".into(), Value::Object(next));
            }
            _ => {
                row.remove("cost");
            }
        }
    }
    apply_sounds(
        &mut row,
        before,
        after,
        &[
            ("fail_sound", "fail"),
            ("partial_sound", "partial"),
            ("open_sound", "open"),
        ],
    )?;
    Ok(Value::Object(row))
}

fn apply_sounds(
    row: &mut Map<String, Value>,
    before: &Value,
    after: &Value,
    fields: &[(&str, &str)],
) -> Result<(), String> {
    let mut sounds = row
        .get("sounds")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (key, name) in fields {
        if before.get(*key) != after.get(*key) {
            set_sound(&mut sounds, name, after.get(*key))?;
        }
    }
    if sounds.is_empty() {
        row.remove("sounds");
    } else {
        row.insert("sounds".into(), Value::Object(sounds));
    }
    Ok(())
}

fn set_sound(
    sounds: &mut Map<String, Value>,
    key: &str,
    value: Option<&Value>,
) -> Result<(), String> {
    let Some(sound) = value else {
        sounds.remove(key);
        return Ok(());
    };
    let file = sound.get("file").and_then(Value::as_str).unwrap_or("");
    if file.is_empty() {
        sounds.remove(key);
        return Ok(());
    }
    let gain = sound
        .get("gain")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if gain.is_empty() {
        sounds.insert(key.into(), json!(file));
    } else {
        sounds.insert(
            key.into(),
            json!({"file": file, "gain": gain.parse::<f64>().unwrap_or(0.0)}),
        );
    }
    Ok(())
}

fn apply_door(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    apply_fields(
        &mut row,
        before.as_object().unwrap_or(&Map::new()),
        after.as_object().unwrap_or(&Map::new()),
        &[
            ("to", "to", None),
            ("locked", "locked", None),
            ("force", "force", None),
            ("template_id", "template_id", None),
            ("opens_with", "opens_with", None),
            ("opens_with_feature", "opens_with_feature", None),
            ("requires_fact", "requires_fact", None),
            ("hint", "hint", None),
            ("force_label", "force_label", None),
            ("force_ability", "force_ability", None),
            ("force_tag", "force_tag", None),
            ("force_dc", "force_dc", None),
            ("force_partial", "force_partial", None),
            ("force_cost_ability", "force_cost_ability", None),
            ("force_cost", "force_cost", None),
            ("force_fail", "force_fail", None),
            ("force_partial_line", "force_partial_line", None),
            ("force_success", "force_success", None),
            ("force_partial_damage", "force_partial_damage", None),
            ("force_fail_damage", "force_fail_damage", None),
        ],
    )?;
    Ok(Value::Object(row))
}

fn apply_clock(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    apply_fields(
        &mut row,
        before.as_object().unwrap_or(&Map::new()),
        after.as_object().unwrap_or(&Map::new()),
        &[
            ("text", "text", None),
            ("encounter", "encounter", None),
            ("climate", "climate", None),
            ("stinger", "stinger", None),
            ("sfx", "sfx", None),
            ("miss_text", "miss_text", None),
            ("ability", "ability", None),
            ("status", "status", None),
            ("event", "event", None),
            ("verb", "do", None),
            ("after_round", "after_round", Some(Convert::Integer)),
            ("chance", "chance", None),
            ("chance_die", "chance_die", None),
            ("chance_refund", "chance_refund", None),
        ],
    )?;
    Ok(Value::Object(row))
}

fn apply_layer(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    if before.get("triggers").unwrap_or(&json!([])) != after.get("triggers").unwrap_or(&json!([])) {
        return Err("Layer triggers are a Studio preview.".into());
    }
    let mut existing = if let Some(file) = row.as_str() {
        json!({"file": file})
    } else {
        row.clone()
    };
    let mut map = existing.as_object().cloned().unwrap_or_default();
    let skip: HashSet<&str> = ["triggers"].into_iter().collect();
    apply_fields(
        &mut map,
        &filter_keys(before, &skip),
        &filter_keys(after, &skip),
        &[
            ("file", "file", None),
            ("gain", "gain", Some(Convert::Number)),
        ],
    )?;
    existing = Value::Object(map);
    Ok(existing)
}

fn apply_item(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let skip = ["read_sound", "take_sound", "clocks"];
    apply_fields(
        &mut row,
        &filter_keys(before, &skip.into_iter().collect()),
        &filter_keys(after, &skip.into_iter().collect()),
        &[
            ("id", "id", None),
            ("name", "name", None),
            ("template_id", "template_id", None),
            ("at", "at", None),
            ("feature", "feature", None),
            ("kind", "kind", None),
            ("tucked", "tucked", None),
            ("text", "text", None),
            ("journal", "journal", None),
            ("note", "found", None),
            ("discovers", "discovers", Some(Convert::Csv)),
            ("effect", "effect", Some(Convert::Json)),
            ("abilities", "abilities", Some(Convert::Json)),
            ("light", "light", Some(Convert::Light)),
            ("lit", "lit", Some(Convert::Lit)),
            ("kindles", "kindles", Some(Convert::Kindles)),
        ],
    )?;
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(|rows| rows.is_empty()) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    apply_sounds(
        &mut row,
        before,
        after,
        &[("read_sound", "read"), ("take_sound", "take")],
    )?;
    Ok(Value::Object(row))
}

fn apply_person(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    if before.get("knife") != after.get("knife") {
        if let Some(knife) = after.get("knife") {
            let block = knife_block(knife)?;
            if block.as_object().is_some_and(|map| map.is_empty()) {
                row.remove("knife");
            } else {
                row.insert("knife".into(), block);
            }
        }
    }
    let skip = ["lines", "sounds", "plea_dc", "knife_dc", "clocks", "knife"];
    apply_fields(
        &mut row,
        &filter_keys(before, &skip.into_iter().collect()),
        &filter_keys(after, &skip.into_iter().collect()),
        &[
            ("id", "id", None),
            ("name", "name", None),
            ("template_id", "template_id", None),
            ("personality", "personality", None),
            ("motivations", "motivations", None),
            ("portrait", "portrait", None),
            ("place", "location", None),
            ("knowledge", "knowledge", Some(Convert::Lines)),
            ("relationships", "relationships", Some(Convert::Lines)),
            ("reacts_to", "reacts_to", Some(Convert::Csv)),
        ],
    )?;
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(|rows| rows.is_empty()) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    for source in ["lines", "sounds"] {
        let mut raw = row
            .get(source)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut old = pairs(before.get(source));
        let mut new = pairs(after.get(source));
        if source == "lines" {
            old.insert(
                "plea_dc".into(),
                before.get("plea_dc").cloned().unwrap_or(json!("")),
            );
            old.insert(
                "knife_dc".into(),
                before.get("knife_dc").cloned().unwrap_or(json!("")),
            );
            new.insert(
                "plea_dc".into(),
                after.get("plea_dc").cloned().unwrap_or(json!("")),
            );
            new.insert(
                "knife_dc".into(),
                after.get("knife_dc").cloned().unwrap_or(json!("")),
            );
        }
        let mut keys: HashSet<String> = old.keys().cloned().collect();
        keys.extend(new.keys().cloned());
        for key in keys {
            if old.get(&key) != new.get(&key) {
                if source == "sounds" {
                    set_sound(&mut raw, &key, new.get(&key))?;
                } else if key.ends_with("_dc") {
                    set_field(&mut raw, &key, new.get(&key), Some(Convert::Integer))?;
                } else {
                    set_field(&mut raw, &key, new.get(&key), None)?;
                }
            }
        }
        if raw.is_empty() {
            row.remove(source);
        } else {
            row.insert(source.into(), Value::Object(raw));
        }
    }
    Ok(Value::Object(row))
}

fn pairs(value: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(rows) = value.and_then(Value::as_array) {
        for row in rows {
            if let Some(pair) = row.as_array() {
                if pair.len() >= 2 {
                    if let Some(key) = pair[0].as_str() {
                        out.insert(key.to_string(), pair[1].clone());
                    }
                }
            }
        }
    }
    out
}

fn knife_block(after: &Value) -> Result<Value, String> {
    fn whole(value: Option<&Value>) -> Result<i64, String> {
        let text = value.and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            return Ok(0);
        }
        text.parse::<i64>()
            .map(|n| n.max(0))
            .map_err(|_| format!("{text:?} is not a whole number."))
    }
    fn route(ability: &str, cost: i64, dc: i64, needs_refusal: bool) -> Value {
        let mut out = Map::new();
        if !ability.is_empty() {
            out.insert("ability".into(), json!(ability));
        }
        if cost != 0 && !ability.is_empty() {
            out.insert("cost".into(), json!({ ability: cost }));
        }
        if dc != 0 {
            out.insert("dc".into(), json!(dc));
        }
        if needs_refusal {
            out.insert("needs_refusal".into(), json!(true));
        }
        Value::Object(out)
    }
    let mut block = Map::new();
    let revealed = after
        .get("revealed_by")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if !revealed.is_empty() {
        block.insert("revealed_by".into(), json!(revealed));
    }
    let ask = route(
        after
            .get("ask_ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim(),
        whole(after.get("ask_cost"))?,
        0,
        false,
    );
    let force = route(
        after
            .get("force_ability")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim(),
        whole(after.get("force_cost"))?,
        whole(after.get("force_dc"))?,
        after
            .get("force_needs_refusal")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    );
    if ask.as_object().is_some_and(|map| !map.is_empty()) {
        block.insert("ask".into(), ask);
    }
    if force.as_object().is_some_and(|map| !map.is_empty()) {
        block.insert("force".into(), force);
    }
    Ok(Value::Object(block))
}

fn apply_fact(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    apply_fields(
        &mut row,
        before.as_object().unwrap_or(&Map::new()),
        after.as_object().unwrap_or(&Map::new()),
        &[
            ("id", "id", None),
            ("text", "text", None),
            ("gm_only", "kind", Some(Convert::GmOnly)),
            ("known_by", "known_by", Some(Convert::Csv)),
        ],
    )?;
    Ok(Value::Object(row))
}

fn apply_threat(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    apply_fields(
        &mut row,
        before.as_object().unwrap_or(&Map::new()),
        after.as_object().unwrap_or(&Map::new()),
        &[
            ("id", "id", None),
            ("name", "name", None),
            ("trigger", "trigger", None),
            ("note", "note", None),
            ("place", "location", None),
            ("enemies", "enemies", Some(Convert::Json)),
            ("reward", "reward", Some(Convert::Json)),
        ],
    )?;
    Ok(Value::Object(row))
}

fn apply_sheet(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let mut before_ids = Map::new();
    let mut after_ids = Map::new();
    for key in ["id", "name"] {
        if let Some(value) = before.get(key) {
            before_ids.insert(key.into(), value.clone());
        }
        if let Some(value) = after.get(key) {
            after_ids.insert(key.into(), value.clone());
        }
    }
    apply_fields(
        &mut row,
        &before_ids,
        &after_ids,
        &[("id", "id", None), ("name", "name", None)],
    )?;
    if before.get("note") != after.get("note")
        && before.as_object().is_some_and(|map| !map.is_empty())
    {
        return Err(
            "Change the underlying character fields to update its generated summary.".into(),
        );
    }
    let old: HashMap<String, Value> = before
        .get("fields")
        .and_then(Value::as_array)
        .map(|fields| {
            fields
                .iter()
                .filter_map(|field| {
                    Some((
                        field.get("key")?.as_str()?.to_string(),
                        field.get("value")?.clone(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(fields) = after.get("fields").and_then(Value::as_array) {
        for field in fields {
            let key = field.get("key").and_then(Value::as_str).unwrap_or("");
            let value = field.get("value").cloned().unwrap_or(json!(""));
            if key == "id" || key == "name" || old.get(key) == Some(&value) {
                continue;
            }
            let existing = row.get(key).cloned();
            let convert = match existing {
                Some(Value::Array(_)) | Some(Value::Object(_)) | Some(Value::Bool(_)) => {
                    Some(Convert::Json)
                }
                Some(Value::Number(number)) if number.is_i64() || number.is_u64() => {
                    Some(Convert::Integer)
                }
                Some(Value::Number(_)) => Some(Convert::Number),
                _ => None,
            };
            set_field(&mut row, key, Some(&value), convert)?;
        }
    }
    Ok(Value::Object(row))
}

fn sequence(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
    apply: ApplyRow,
) -> Result<Value, String> {
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This collection uses a format the Board cannot edit yet.".into());
    }
    let raw_rows = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let before_rows = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after_rows = after.and_then(Value::as_array).cloned().unwrap_or_default();
    if raw_rows.len() != before_rows.len() {
        return Err("The Board cannot map every authored row in this collection.".into());
    }
    let mut out = Vec::new();
    for (index, edit) in after_rows.iter().enumerate() {
        out.push(apply(
            raw_rows.get(index).unwrap_or(&json!({})),
            before_rows.get(index).unwrap_or(&json!({})),
            edit,
        )?);
    }
    Ok(Value::Array(out))
}

fn aims(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
) -> Result<Value, String> {
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This objective collection cannot be edited on the Board.".into());
    }
    let raw_rows = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let before_rows = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after_rows = after.and_then(Value::as_array).cloned().unwrap_or_default();
    let mut originals = HashMap::new();
    for row in &before_rows {
        let origin = row
            .get("origin")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let Some(index) = origin else {
            return Err("The Board's objectives no longer match the source.".into());
        };
        if originals.contains_key(&index) || index >= raw_rows.len() || !raw_rows[index].is_object()
        {
            return Err("The Board's objectives no longer match the source.".into());
        }
        originals.insert(index, row.clone());
    }
    let retained: Vec<usize> = after_rows
        .iter()
        .filter_map(|row| {
            row.get("origin")
                .and_then(Value::as_u64)
                .map(|n| n as usize)
        })
        .collect();
    let unique: HashSet<usize> = retained.iter().copied().collect();
    if unique.len() != retained.len() || retained.iter().any(|index| !originals.contains_key(index))
    {
        return Err("The draft has an unknown or duplicate objective.".into());
    }
    let mut pending = Vec::new();
    for row in &after_rows {
        let origin = row
            .get("origin")
            .and_then(Value::as_u64)
            .map(|n| n as usize);
        let base = origin
            .and_then(|index| raw_rows.get(index).cloned())
            .unwrap_or(json!({}));
        let old = origin
            .and_then(|index| originals.get(&index).cloned())
            .unwrap_or(json!({}));
        pending.push(apply_aim(&base, &old, row)?);
    }
    let mut pending = pending.into_iter();
    let mut revised = Vec::new();
    for (index, row) in raw_rows.iter().enumerate() {
        if !originals.contains_key(&index) {
            revised.push(row.clone());
        } else if let Some(replacement) = pending.next() {
            revised.push(replacement);
        }
    }
    revised.extend(pending);
    Ok(Value::Array(revised))
}

fn apply_aim(row: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let skip = ["update_fact", "update_text"];
    apply_fields(
        &mut row,
        &filter_keys(before, &skip.into_iter().collect()),
        &filter_keys(after, &skip.into_iter().collect()),
        &[
            ("name", "name", None),
            ("description", "description", None),
            ("when", "when", None),
            ("requires_fact", "requires_fact", None),
        ],
    )?;
    if before.get("update_fact") != after.get("update_fact")
        || before.get("update_text") != after.get("update_text")
    {
        let fact = after
            .get("update_fact")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        let text = after
            .get("update_text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        if fact.is_empty() != text.is_empty() {
            return Err(
                "A reworded aim needs both the fact it waits on and its new wording.".into(),
            );
        }
        let rest: Vec<Value> = row
            .get("updates")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter(|item| item.is_object())
                    .skip(1)
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        let mut updates = Vec::new();
        if !fact.is_empty() {
            updates.push(json!({"requires_fact": fact, "description": text}));
        }
        updates.extend(rest);
        if updates.is_empty() {
            row.remove("updates");
        } else {
            row.insert("updates".into(), Value::Array(updates));
        }
    }
    Ok(Value::Object(row))
}

fn lock_from_door(door: &Value) -> Option<Value> {
    if door.get("locked").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let hint = door
        .get("hint")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let hint = if hint.is_empty() {
        "that way is barred"
    } else {
        hint
    };
    let item = door
        .get("opens_with")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let feature = door
        .get("opens_with_feature")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let fact = door
        .get("requires_fact")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let mut force_body = None;
    if door.get("force").and_then(Value::as_bool) == Some(true) {
        let ability = door
            .get("force_ability")
            .and_then(Value::as_str)
            .or_else(|| door.get("force_cost_ability").and_then(Value::as_str))
            .unwrap_or("")
            .trim();
        let cost_ability = door
            .get("force_cost_ability")
            .and_then(Value::as_str)
            .unwrap_or(ability)
            .trim();
        let mut check = Map::new();
        if !ability.is_empty() {
            check.insert("ability".into(), json!(ability));
        }
        let tag = door
            .get("force_tag")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !tag.is_empty() {
            check.insert("tag".into(), json!(tag));
        }
        for (key, src) in [("dc", "force_dc"), ("partial", "force_partial")] {
            if let Some(raw) = door.get(src) {
                if raw.as_str() != Some("") && !raw.is_null() {
                    if let Ok(n) = integer(Some(raw)) {
                        check.insert(key.into(), json!(n));
                    }
                }
            }
        }
        let mut body = Map::new();
        if !check.is_empty() {
            body.insert("check".into(), Value::Object(check));
        }
        if !cost_ability.is_empty() {
            if let Some(raw) = door.get("force_cost") {
                if raw.as_str() != Some("") && !raw.is_null() {
                    if let Ok(n) = integer(Some(raw)) {
                        body.insert("cost".into(), json!({ cost_ability: n }));
                    }
                }
            }
        }
        let label = door
            .get("force_label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if !label.is_empty() {
            body.insert("label".into(), json!(label));
        }
        let mut prose = Map::new();
        for (dst, src) in [
            ("fail", "force_fail"),
            ("partial", "force_partial_line"),
            ("success", "force_success"),
        ] {
            let text = door.get(src).and_then(Value::as_str).unwrap_or("").trim();
            if !text.is_empty() {
                prose.insert(dst.into(), json!(text));
            }
        }
        if !prose.is_empty() {
            body.insert("prose".into(), Value::Object(prose));
        }
        for (effect, src) in [
            ("partial_effect", "force_partial_damage"),
            ("fail_effect", "force_fail_damage"),
        ] {
            if let Some(raw) = door.get(src) {
                if raw.as_str() != Some("") && !raw.is_null() {
                    if let Ok(n) = integer(Some(raw)) {
                        body.insert(effect.into(), json!({"damage": n}));
                    }
                }
            }
        }
        force_body = Some(Value::Object(body));
    }
    let mut lock = json!({"hint": hint});
    if let Some(force) = force_body.clone() {
        lock["force"] = force;
    }
    let use_any = force_body.is_some() || !feature.is_empty();
    if use_any {
        let mut branches = Vec::new();
        if !item.is_empty() {
            branches.push(json!({"requires_item": item}));
        }
        if !feature.is_empty() {
            branches.push(json!({"requires_feature_open": feature}));
        }
        if !fact.is_empty() {
            branches.push(json!({"requires_fact": fact}));
        }
        if force_body.is_some() {
            branches.push(json!({"requires_forced": true}));
        }
        if !branches.is_empty() {
            lock["any"] = Value::Array(branches);
        }
    } else {
        if !item.is_empty() {
            lock["requires_item"] = json!(item);
        }
        if !fact.is_empty() {
            lock["requires_fact"] = json!(fact);
        }
    }
    Some(lock)
}

fn sync_exit_locks(row: &mut Map<String, Value>, doors: &Value) {
    let mut next = Map::new();
    if let Some(doors) = doors.as_array() {
        for door in doors {
            if door.get("locked").and_then(Value::as_bool) != Some(true) {
                continue;
            }
            let dest = door.get("to").and_then(Value::as_str).unwrap_or("");
            if dest.is_empty() {
                continue;
            }
            if let Some(lock) = lock_from_door(door) {
                next.insert(dest.to_string(), lock);
            }
        }
    }
    if next.is_empty() {
        row.remove("exit_locks");
    } else {
        row.insert("exit_locks".into(), Value::Object(next));
    }
}

fn merge(current: &Value, posted: &Value) -> Value {
    let mut merged = current.as_object().cloned().unwrap_or_default();
    if let Some(posted) = posted.as_object() {
        for key in EDITABLE {
            if let Some(value) = posted.get(*key) {
                merged.insert((*key).into(), value.clone());
            }
        }
        if let Some(ruleset) = posted.get("ruleset") {
            let text = ruleset.as_str().unwrap_or("").trim().to_ascii_lowercase();
            if text.is_empty() {
                if let Some(current) = current.get("ruleset") {
                    merged.insert("ruleset".into(), current.clone());
                }
            } else {
                merged.insert("ruleset".into(), json!(text));
            }
        }
        if let Some(party) = posted.get("party").and_then(Value::as_array) {
            if !party.is_empty() {
                merged.insert("party".into(), Value::Array(party.clone()));
            }
        }
        if let Some(reactions) = posted.get("reactions").and_then(Value::as_array) {
            merged.insert("reactions".into(), Value::Array(reactions.clone()));
        }
    }
    strip_layout(&Value::Object(merged))
}

fn strip_layout(doc: &Value) -> Value {
    let mut cleaned = doc.as_object().cloned().unwrap_or_default();
    for key in [
        "locations",
        "items",
        "npcs",
        "facts",
        "objectives",
        "encounters",
    ] {
        if let Some(rows) = cleaned.get(key).and_then(Value::as_array) {
            cleaned.insert(
                key.into(),
                Value::Array(rows.iter().map(clean_row).collect()),
            );
        }
    }
    if let Some(locations) = cleaned.get("locations").and_then(Value::as_array).cloned() {
        let next: Vec<Value> = locations
            .into_iter()
            .map(|mut loc| {
                if let Some(map) = loc.as_object_mut() {
                    for key in ["features", "doors"] {
                        if let Some(rows) = map.get(key).and_then(Value::as_array) {
                            map.insert(
                                key.into(),
                                Value::Array(rows.iter().map(clean_row).collect()),
                            );
                        }
                    }
                }
                loc
            })
            .collect();
        cleaned.insert("locations".into(), Value::Array(next));
    }
    Value::Object(cleaned)
}

fn clean_row(row: &Value) -> Value {
    let Some(map) = row.as_object() else {
        return row.clone();
    };
    let mut next = map.clone();
    for key in ["pos", "pool_pos", "_virtual", "_loc"] {
        next.remove(key);
    }
    Value::Object(next)
}

fn save_document(
    path: &Path,
    current: &Value,
    posted: &Value,
    expected_source: &str,
    kit: &Value,
) -> Result<Value, String> {
    let on_disk = fs::read_to_string(path).map_err(|err| err.to_string())?;
    if on_disk != expected_source {
        return Err("The scenario changed on disk. Reload it before applying this draft.".into());
    }
    let merged = merge(current, posted);
    let mut checked = crate::scenario_check::check_document(&merged, kit);
    checked["document"] = merged.clone();
    if checked.get("ok").and_then(Value::as_bool) != Some(true) {
        return Ok(checked);
    }
    let bak = PathBuf::from(format!("{}.bak", path.display()));
    if !bak.exists() {
        fs::copy(path, &bak).map_err(|err| err.to_string())?;
    }
    let journal_rel = merged
        .get("journal_file")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    let mut main = merged.clone();
    if !journal_rel.is_empty() {
        if let Some(rows) = merged.get("journal").and_then(Value::as_array) {
            let current_journal = current.get("journal").and_then(Value::as_array);
            let journal_path = journal_file_path(path, &journal_rel);
            if current_journal != Some(rows) || !journal_path.is_file() {
                write_journal(&journal_path, rows)?;
            }
            if let Some(map) = main.as_object_mut() {
                map.remove("journal");
            }
        }
    }
    let yaml = dump_yaml(&main)?;
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    fs::write(&tmp, yaml).map_err(|err| err.to_string())?;
    fs::rename(&tmp, path).map_err(|err| err.to_string())?;
    let document = read_document(path, kit)?;
    checked["document"] = document.clone();
    checked["revision"] = json!(document_revision(path, &document)?);
    Ok(checked)
}

fn write_journal(path: &Path, entries: &[Value]) -> Result<(), String> {
    let bak = PathBuf::from(format!("{}.bak", path.display()));
    if path.is_file() && !bak.exists() {
        fs::copy(path, &bak).map_err(|err| err.to_string())?;
    }
    let body = dump_yaml(&json!({"journal": entries}))?.replacen(
        "# Written by the scenario editor.\n",
        "# Written by the scenario editor (journal).\n",
        1,
    );
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    fs::write(&tmp, body).map_err(|err| err.to_string())?;
    fs::rename(&tmp, path).map_err(|err| err.to_string())?;
    Ok(())
}

fn dump_yaml(doc: &Value) -> Result<String, String> {
    let yaml = serde_yaml::to_value(doc).map_err(|err| err.to_string())?;
    let body = serde_yaml::to_string(&yaml).map_err(|err| err.to_string())?;
    Ok(format!("# Written by the scenario editor.\n{body}"))
}

/// Bind the loaded document, including its journal and kit fill, to its file.
pub fn document_revision(path: &Path, document: &Value) -> Result<String, String> {
    let real = fs::canonicalize(path).map_err(|err| err.to_string())?;
    let mut digest = Sha256::new();
    digest.update(real.to_string_lossy().as_bytes());
    digest.update([0]);
    digest.update(python_stored_json(document).as_bytes());
    Ok(format!("{:x}", digest.finalize()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("enedi-board-{stamp}"));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn a_title_change_saves_and_a_stale_source_is_refused() {
        let dir = temp_dir();
        let path = dir.join("dock.yaml");
        fs::write(
            &path,
            "id: dock\ntitle: Dock\nruleset: lantern\nstarting_location: quay\nlocations:\n  - id: quay\n    name: Quay\n    description: Wet boards.\n    exits: []\nparty:\n  - id: pc\n    name: Ada\n",
        )
        .unwrap();
        let source = fs::read_to_string(&path).unwrap();
        let before = json!({
            "title": "Dock",
            "description": "",
            "setup": "",
            "voice": "",
            "art": "",
            "starting": "quay",
            "ruleset": "lantern",
            "aims": [],
            "sheets": [],
            "places": [{
                "id": "quay",
                "name": "Quay",
                "description": "Wet boards.",
                "features": [],
                "clock": [],
                "layers": [],
                "doors": [],
                "ambience_triggers": [],
                "exits": []
            }],
            "people": [],
            "items": [],
            "facts": [],
            "threats": []
        });
        let mut after = before.clone();
        after["title"] = json!("Studio playtest");
        after["places"][0]["description"] = json!("Edited from the Board.");
        let dry = apply_board(
            &path,
            &json!({"source": source, "before": before, "after": after, "dry": true}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(dry["ok"], true);
        assert_eq!(fs::read_to_string(&path).unwrap(), source);
        let saved = apply_board(
            &path,
            &json!({"source": source, "before": before, "after": after, "dry": false}),
            &json!({}),
        )
        .unwrap();
        assert_eq!(saved["ok"], true);
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("Studio playtest"));
        assert!(text.contains("Edited from the Board."));
        assert!(saved["revision"].as_str().unwrap().len() == 64);
        let err = apply_board(
            &path,
            &json!({"source": source, "before": before, "after": after, "dry": false}),
            &json!({}),
        )
        .unwrap_err();
        assert!(err.contains("changed on disk"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dicebound_title_save_keeps_the_journal_and_party() {
        let dir = temp_dir();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/nightmare_dicebound.yaml");
        let journal = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/minster_journal.yaml");
        let path = dir.join("dock.yaml");
        let mut text = fs::read_to_string(&source).unwrap();
        text = text.replacen("built_in: true\n", "", 1);
        fs::write(&path, &text).unwrap();
        fs::copy(&journal, dir.join("minster_journal.yaml")).unwrap();
        let before = json!({
            "title": "x",
            "starting": "the-dock",
            "ruleset": "lantern",
            "aims": [],
            "sheets": [],
            "places": [],
            "people": [],
            "items": [],
            "facts": [],
            "threats": []
        });
        let mut after = before.clone();
        after["title"] = json!("Studio playtest");
        let saved = apply_board(
            &path,
            &json!({
                "source": text,
                "before": before,
                "after": after,
                "dry": false
            }),
            &json!({}),
        )
        .unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(saved["document"]["title"], "Studio playtest");
        assert!(saved["document"]["journal"].as_array().unwrap().len() > 1);
        assert!(!saved["document"]["party"].as_array().unwrap().is_empty());
        let journal_text = fs::read_to_string(dir.join("minster_journal.yaml")).unwrap();
        assert!(journal_text.contains("journal"));
        let _ = fs::remove_dir_all(&dir);
    }
}
