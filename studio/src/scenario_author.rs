//! Merge the Scenario Board into the YAML file.
//!
//! Unknown keys stay. A refused check leaves the file unchanged. A catalog
//! scenario stays read-only unless the owner is saving.

#[cfg(not(target_arch = "wasm32"))]
use std::fs;
#[cfg(not(target_arch = "wasm32"))]
use std::path::{Path, PathBuf};

use enedi_core::{scenario_edit, scenario_file};
use serde_json::{Map, Value, json};

#[cfg(not(target_arch = "wasm32"))]
pub fn apply_board(path: &Path, request: &Value) -> Result<Value, String> {
    let source = request
        .get("source")
        .and_then(Value::as_str)
        .ok_or("Reopen the scenario to recover its source document.")?;
    let held = scenario_file::read(path)?;
    if held.text != source {
        return Err(scenario_file::CHANGED.into());
    }
    let current = read_document_text(&held.text, journal_text(&held))?;
    apply_merged(path, request, &held, &current)
}

#[cfg(not(target_arch = "wasm32"))]
fn journal_text(source: &scenario_file::Source) -> Option<&str> {
    source.journal.as_ref().map(|(_, text)| text.as_str())
}

/// Merge a board draft against scenario text the host already read.
pub fn apply_from_source(
    current_text: &str,
    journal: Option<&str>,
    request: &Value,
) -> Result<Value, String> {
    let source = request
        .get("source")
        .and_then(Value::as_str)
        .ok_or("Reopen the scenario to recover its source document.")?;
    if current_text != source {
        return Err(scenario_file::CHANGED.into());
    }
    let current = read_document_text(current_text, journal)?;
    let dry = request.get("dry").and_then(Value::as_bool).unwrap_or(false);
    let as_owner = request
        .get("as_owner")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if current.get("built_in").and_then(Value::as_bool) == Some(true) && !dry && !as_owner {
        return Err(scenario_edit::READ_ONLY.into());
    }
    let before = request.get("before").cloned().unwrap_or(json!({}));
    let after = request.get("after").cloned().unwrap_or(json!({}));
    let posted = board_changes(&current, &before, &after)?;
    let merged = scenario_edit::merge(&current, &posted);
    if dry || posted.as_object().is_some_and(Map::is_empty) {
        return Ok(scenario_edit::check(&merged));
    }
    let mut checked = scenario_edit::check(&merged);
    if checked.get("ok") != Some(&json!(true)) {
        return Ok(checked);
    }
    let held = scenario_file::Source {
        text: current_text.into(),
        journal: None,
    };
    let written = scenario_edit::written(&held, &current, &merged, &Map::new())?;
    checked["text"] = json!(written.text);
    if let Some(journal) = written.journal {
        checked["journal_file"] = json!(journal.0);
        checked["journal_text"] = json!(journal.1);
    }
    checked["document"] = merged;
    Ok(checked)
}

#[cfg(not(target_arch = "wasm32"))]
fn apply_merged(
    path: &Path,
    request: &Value,
    held: &scenario_file::Source,
    current: &Value,
) -> Result<Value, String> {
    let dry = request.get("dry").and_then(Value::as_bool).unwrap_or(false);
    let as_owner = request
        .get("as_owner")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if current.get("built_in").and_then(Value::as_bool) == Some(true) && !dry && !as_owner {
        return Err(scenario_edit::READ_ONLY.into());
    }
    let before = request.get("before").cloned().unwrap_or(json!({}));
    let after = request.get("after").cloned().unwrap_or(json!({}));
    let posted = board_changes(&current, &before, &after)?;
    let merged = scenario_edit::merge(current, &posted);
    if dry || posted.as_object().is_some_and(Map::is_empty) {
        return Ok(scenario_edit::check(&merged));
    }
    save_document(path, held, current, &merged)
}

fn read_document_text(text: &str, journal: Option<&str>) -> Result<Value, String> {
    let report: Value =
        serde_json::from_str(&enedi_core::content::import_scenario_parts(text, journal))
            .map_err(|err| err.to_string())?;
    if report.get("ok") != Some(&json!(true)) {
        return Err(issues(&report));
    }
    report
        .get("document")
        .cloned()
        .ok_or_else(|| "The scenario reader returned no document.".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn save_document(
    path: &Path,
    held: &scenario_file::Source,
    current: &Value,
    merged: &Value,
) -> Result<Value, String> {
    let mut checked = scenario_edit::check(merged);
    if checked.get("ok") != Some(&json!(true)) {
        return Ok(checked);
    }
    let next = scenario_edit::written(held, current, merged, &Map::new())?;
    // The first save keeps the file as it was before the editor touched it.
    let changed = std::iter::once(path.to_path_buf()).chain(
        next.journal
            .iter()
            .map(|(name, _)| path.with_file_name(name)),
    );
    for file in changed.filter(|file| file.is_file()) {
        let bak = PathBuf::from(format!("{}.bak", file.display()));
        if !bak.exists() {
            fs::copy(&file, &bak).map_err(|err| err.to_string())?;
        }
    }
    scenario_file::write(
        path,
        &next,
        scenario_file::Expect::Revision(&held.revision()),
    )?;
    let saved = scenario_file::read(path)?;
    let document = read_document_text(&saved.text, journal_text(&saved))?;
    pin_saved_version(&document);
    checked["document"] = document;
    Ok(checked)
}

#[cfg(not(target_arch = "wasm32"))]
fn pin_saved_version(document: &Value) {
    let Some(id) = document
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return;
    };
    let db = crate::hold::data_root().join("studio.sqlite");
    if !db.is_file() {
        return;
    }
    let Ok(mut store) = enedi_core::store::Store::open(db.to_str().unwrap_or("")) else {
        return;
    };
    let _ = store.upsert_scenario_version(id, document, "save", None);
}

fn board_changes(current: &Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut posted = Map::new();
    let skip = [
        "places",
        "items",
        "people",
        "facts",
        "threats",
        "sheets",
        "reactions",
        "aims",
        "file",
        "id",
        "source_yaml",
        "source_journal",
        "credit",
        "built_in",
        "play",
        "modules",
    ];
    fields(
        &mut posted,
        &without(before, &skip),
        &without(after, &skip),
        &[
            ("title", "title", Convert::Text),
            ("description", "description", Convert::Text),
            ("setup", "setup", Convert::Text),
            ("voice", "voice", Convert::Text),
            ("art", "art", Convert::Text),
            ("ruleset", "ruleset", Convert::Text),
            ("starting", "starting_location", Convert::Text),
            ("ending", "ending_location", Convert::Text),
            ("variant", "variant", Convert::Text),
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
    for field in ["description", "setup", "voice", "art", "variant"] {
        if before.get(field) != after.get(field) {
            posted.insert(
                field.into(),
                json!(after.get(field).and_then(Value::as_str).unwrap_or("")),
            );
        }
    }
    if before.get("modules") != after.get("modules") {
        let held = after.get("modules").cloned().unwrap_or(json!([]));
        posted.insert("modules".into(), held);
    }
    if before.get("credit") != after.get("credit") {
        let credit = after.get("credit").cloned().unwrap_or(json!({}));
        for key in ["designer", "author", "publisher", "developer"] {
            posted.insert(
                key.into(),
                json!(credit.get(key).and_then(Value::as_str).unwrap_or("").trim()),
            );
        }
    }
    if before.get("built_in") != after.get("built_in") {
        posted.insert(
            "built_in".into(),
            json!(
                after
                    .get("built_in")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            ),
        );
    }
    if before.get("play") != after.get("play") {
        posted.insert(
            "play".into(),
            after.get("play").cloned().unwrap_or(json!({})),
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
                place,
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
                item,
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
                person,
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
                fact,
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
                threat,
            )?,
        );
    }
    if before.get("reactions") != after.get("reactions") {
        posted.insert(
            "reactions".into(),
            rows(
                current.get("reactions"),
                before.get("reactions"),
                after.get("reactions"),
                "id",
                reaction,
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
                sheet,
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
        .is_some_and(Vec::is_empty)
    {
        return Err("Keep at least one default character.".into());
    }
    Ok(Value::Object(posted))
}

fn without(value: &Value, skip: &[&str]) -> Value {
    let mut object = value.as_object().cloned().unwrap_or_default();
    for key in skip {
        object.remove(*key);
    }
    Value::Object(object)
}

#[derive(Clone, Copy)]
enum Convert {
    Text,
    Csv,
    Lines,
    Integer,
    Number,
    Json,
    Light,
    Lit,
    Kindles,
    Secret,
}

fn fields(
    row: &mut Map<String, Value>,
    before: &Value,
    after: &Value,
    spec: &[(&str, &str, Convert)],
) -> Result<(), String> {
    let before = before.as_object().cloned().unwrap_or_default();
    let after = after.as_object().cloned().unwrap_or_default();
    let mut keys: Vec<String> = before.keys().chain(after.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    for field in keys {
        if before.get(&field) == after.get(&field) {
            continue;
        }
        let Some((_, name, convert)) = spec.iter().find(|(key, _, _)| *key == field) else {
            return Err(format!(
                "{} is not writable on the Board yet.",
                field.replace('_', " ")
            ));
        };
        set(
            row,
            name,
            after.get(&field).unwrap_or(&Value::Null),
            *convert,
        )?;
    }
    Ok(())
}

fn set(
    row: &mut Map<String, Value>,
    key: &str,
    value: &Value,
    convert: Convert,
) -> Result<(), String> {
    if value.is_null() || value.as_str() == Some("") {
        row.remove(key);
        return Ok(());
    }
    let converted = match convert {
        Convert::Text => value.clone(),
        Convert::Csv => json!(csv(value)),
        Convert::Lines => json!(lines(value)),
        Convert::Integer => json!(integer(value)?),
        Convert::Number => json!(number(value)?),
        Convert::Json => parse_json(value)?,
        Convert::Light => {
            let light = integer(value)?;
            if light == 0 {
                row.remove(key);
                return Ok(());
            }
            json!(light)
        }
        Convert::Lit => {
            if value.as_bool() == Some(false) {
                json!(false)
            } else {
                row.remove(key);
                return Ok(());
            }
        }
        Convert::Kindles => {
            if value.as_bool() == Some(true) {
                json!(true)
            } else {
                row.remove(key);
                return Ok(());
            }
        }
        Convert::Secret => json!(if value.as_bool() == Some(true) {
            "gm_secret"
        } else {
            "world"
        }),
    };
    row.insert(key.into(), converted);
    Ok(())
}

fn csv(value: &Value) -> Vec<String> {
    value
        .as_str()
        .unwrap_or("")
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn lines(value: &Value) -> Vec<String> {
    value
        .as_str()
        .unwrap_or("")
        .lines()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn integer(value: &Value) -> Result<i64, String> {
    if let Some(number) = value.as_i64() {
        return Ok(number);
    }
    value
        .as_str()
        .unwrap_or("")
        .trim()
        .parse()
        .map_err(|_| format!("{value} is not a whole number."))
}

fn number(value: &Value) -> Result<f64, String> {
    if let Some(number) = value.as_f64() {
        return Ok(number);
    }
    value
        .as_str()
        .unwrap_or("")
        .trim()
        .parse()
        .map_err(|_| format!("{value} is not a number."))
}

fn parse_json(value: &Value) -> Result<Value, String> {
    if !value.is_string() {
        return Ok(value.clone());
    }
    let text = value.as_str().unwrap_or("").trim();
    if text.is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(text).map_err(|err| err.to_string())
}

fn rows(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
    key: &str,
    apply: fn(Value, &Value, &Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let before = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after = after.and_then(Value::as_array).cloned().unwrap_or_default();
    if before == after {
        return Ok(raw.cloned().unwrap_or(json!([])));
    }
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This collection uses a format the Board cannot edit yet.".into());
    }
    let raw = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let originals = index_rows(&before, key)?;
    let edited = index_rows(&after, key)?;
    let mut known = Map::new();
    for row in &raw {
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
    for row in &raw {
        if let Some(id) = row.get(key).and_then(Value::as_str) {
            if edited.contains_key(id) && !originals.contains_key(id) {
                return Err(format!("An added {key} already exists in the source."));
            }
        }
    }
    let mut pending = after
        .iter()
        .map(|row| {
            let id = row.get(key).and_then(Value::as_str).unwrap_or("");
            apply(
                known.get(id).cloned().unwrap_or(json!({})),
                originals.get(id).unwrap_or(&json!({})),
                row,
            )
        })
        .collect::<Result<Vec<_>, _>>()?
        .into_iter();
    let mut result = Vec::new();
    for row in &raw {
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

fn index_rows(rows: &[Value], key: &str) -> Result<Map<String, Value>, String> {
    let mut out = Map::new();
    for row in rows {
        let id = row
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| format!("Each edited row needs a unique {key}."))?;
        if out.insert(id.to_string(), row.clone()).is_some() {
            return Err(format!("Each edited row needs a unique {key}."));
        }
    }
    Ok(out)
}

/// A row that is new has no lists yet, which is the same as empty ones.
fn list_changed(before: &Value, after: &Value, key: &str) -> bool {
    let list = |row: &Value| row.get(key).filter(|rows| !rows.is_null()).cloned();
    list(before).unwrap_or(json!([])) != list(after).unwrap_or(json!([]))
}

fn place(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let special = [
        "features",
        "clock",
        "clocks",
        "layers",
        "doors",
        "ambience_triggers",
        "exits",
    ];
    fields(
        &mut row,
        &without(before, &special),
        &without(after, &special),
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("description", "description", Convert::Text),
            ("ambience", "ambience", Convert::Text),
            ("music", "music", Convert::Text),
            ("surface", "surface", Convert::Text),
            ("ambience_gain", "ambience_gain", Convert::Number),
            ("music_gain", "music_gain", Convert::Number),
            ("climate", "environment", Convert::Text),
            ("environment", "modifies", Convert::Json),
        ],
    )?;
    if list_changed(before, after, "ambience_triggers") {
        return Err(format!(
            "The table does not play ambience triggers yet. Remove them from {} to save.",
            after["name"].as_str().unwrap_or("the place"),
        ));
    }
    if list_changed(before, after, "exits") {
        row.insert("exits".into(), exits(row.get("exits"), before, after)?);
    }
    if list_changed(before, after, "features") {
        row.insert(
            "features".into(),
            rows(
                row.get("features"),
                before.get("features"),
                after.get("features"),
                "id",
                feature,
            )?,
        );
    }
    if list_changed(before, after, "doors") {
        row.insert(
            "doors".into(),
            rows(
                row.get("doors"),
                before.get("doors"),
                after.get("doors"),
                "to",
                door,
            )?,
        );
        sync_exit_locks(&mut row, after.get("doors"));
    }
    if list_changed(before, after, "clock") {
        row.insert(
            "clock".into(),
            sequence(
                row.get("clock"),
                before.get("clock"),
                after.get("clock"),
                clock_beat,
            )?,
        );
    }
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(Vec::is_empty) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    if list_changed(before, after, "layers") {
        row.insert(
            "ambience_layers".into(),
            sequence(
                row.get("ambience_layers"),
                before.get("layers"),
                after.get("layers"),
                layer,
            )?,
        );
    }
    Ok(Value::Object(row))
}

fn exits(raw: Option<&Value>, before: &Value, after: &Value) -> Result<Value, String> {
    let mut old = raw.cloned().unwrap_or(json!([]));
    if let Some(text) = old.as_str() {
        old = json!(csv(&json!(text)));
    }
    let old = old
        .as_array()
        .ok_or("This exits collection uses a format the Board cannot edit yet.")?;
    let before_exits = before
        .get("exits")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut known = Map::new();
    let mut extras = Vec::new();
    for exit in old {
        let identity = exit
            .get("id")
            .and_then(Value::as_str)
            .or_else(|| exit.as_str());
        if let Some(id) = identity {
            if before_exits.iter().any(|row| row.as_str() == Some(id)) {
                if known.contains_key(id) {
                    return Err(format!("Duplicate exit: {id}"));
                }
                known.insert(id.to_string(), exit.clone());
                continue;
            }
        }
        extras.push(exit.clone());
    }
    let mut next = Vec::new();
    for id in after
        .get("exits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let id = id.as_str().unwrap_or("");
        next.push(known.get(id).cloned().unwrap_or(json!(id)));
    }
    next.extend(extras);
    Ok(Value::Array(next))
}

fn feature(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    let special = [
        "check",
        "prose",
        "fail_sound",
        "partial_sound",
        "open_sound",
        "cost",
    ];
    fields(
        &mut row,
        &without(before, &special),
        &without(after, &special),
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("text", "text", Convert::Text),
            ("hidden", "hidden", Convert::Text),
            ("requires_item", "requires_item", Convert::Text),
            ("blocked_by", "blocked_by", Convert::Text),
            ("text_unblocked", "text_unblocked", Convert::Text),
            ("wake_encounter", "wake_encounter", Convert::Text),
            ("words", "words", Convert::Csv),
        ],
    )?;
    nested(
        &mut row,
        before,
        after,
        "check",
        &[
            ("ability", "ability", Convert::Text),
            ("tag", "tag", Convert::Text),
            ("dc", "dc", Convert::Integer),
            ("partial", "partial", Convert::Integer),
        ],
    )?;
    nested(
        &mut row,
        before,
        after,
        "prose",
        &[
            ("fail", "fail", Convert::Text),
            ("partial", "partial", Convert::Text),
            ("open", "open", Convert::Text),
        ],
    )?;
    sounds(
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

fn nested(
    row: &mut Map<String, Value>,
    before: &Value,
    after: &Value,
    key: &str,
    spec: &[(&str, &str, Convert)],
) -> Result<(), String> {
    if before.get(key) == after.get(key) {
        return Ok(());
    }
    let mut nested = row
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    fields(
        &mut nested,
        before.get(key).unwrap_or(&json!({})),
        after.get(key).unwrap_or(&json!({})),
        spec,
    )?;
    if nested.is_empty() {
        row.remove(key);
    } else {
        row.insert(key.into(), Value::Object(nested));
    }
    Ok(())
}

fn sounds(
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
            set_sound(&mut sounds, name, after.get(*key).unwrap_or(&json!({})))?;
        }
    }
    if sounds.is_empty() {
        row.remove("sounds");
    } else {
        row.insert("sounds".into(), Value::Object(sounds));
    }
    Ok(())
}

fn set_sound(row: &mut Map<String, Value>, key: &str, value: &Value) -> Result<(), String> {
    let file = value.get("file").and_then(Value::as_str).unwrap_or("");
    if file.is_empty() {
        row.remove(key);
        return Ok(());
    }
    let gain = value.get("gain").and_then(Value::as_str).unwrap_or("");
    if gain.is_empty() {
        row.insert(key.into(), json!(file));
    } else {
        row.insert(
            key.into(),
            json!({"file": file, "gain": number(&json!(gain))?}),
        );
    }
    Ok(())
}

fn door(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        before,
        after,
        &[
            ("to", "to", Convert::Text),
            ("locked", "locked", Convert::Text),
            ("force", "force", Convert::Text),
            ("template_id", "template_id", Convert::Text),
            ("opens_with", "opens_with", Convert::Text),
            ("opens_with_feature", "opens_with_feature", Convert::Text),
            ("requires_fact", "requires_fact", Convert::Text),
            ("hint", "hint", Convert::Text),
            ("force_label", "force_label", Convert::Text),
            ("force_ability", "force_ability", Convert::Text),
            ("force_tag", "force_tag", Convert::Text),
            ("force_dc", "force_dc", Convert::Text),
            ("force_partial", "force_partial", Convert::Text),
            ("force_cost_ability", "force_cost_ability", Convert::Text),
            ("force_cost", "force_cost", Convert::Text),
            ("force_fail", "force_fail", Convert::Text),
            ("force_partial_line", "force_partial_line", Convert::Text),
            ("force_success", "force_success", Convert::Text),
            (
                "force_partial_damage",
                "force_partial_damage",
                Convert::Text,
            ),
            ("force_fail_damage", "force_fail_damage", Convert::Text),
        ],
    )?;
    Ok(Value::Object(row))
}

fn sync_exit_locks(row: &mut Map<String, Value>, doors: Option<&Value>) {
    let mut next = Map::new();
    for door in doors.and_then(Value::as_array).into_iter().flatten() {
        if door.get("locked").and_then(Value::as_bool) != Some(true) {
            continue;
        }
        let Some(dest) = door
            .get("to")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if let Some(lock) = lock_from_door(door) {
            next.insert(dest.to_string(), lock);
        }
    }
    if next.is_empty() {
        row.remove("exit_locks");
    } else {
        row.insert("exit_locks".into(), Value::Object(next));
    }
}

fn lock_from_door(door: &Value) -> Option<Value> {
    if door.get("locked").and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let hint = door
        .get("hint")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("that way is barred");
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
    let force = door.get("force").and_then(Value::as_bool) == Some(true);
    let mut lock = json!({"hint": hint});
    if force {
        lock["force"] = force_body(door);
    }
    if force || !feature.is_empty() {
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
        if force {
            branches.push(json!({"requires_forced": true}));
        }
        if !branches.is_empty() {
            lock["any"] = json!(branches);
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

fn force_body(door: &Value) -> Value {
    let mut body = json!({});
    let ability = door
        .get("force_ability")
        .and_then(Value::as_str)
        .or_else(|| door.get("force_cost_ability").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    let mut check = json!({});
    if !ability.is_empty() {
        check["ability"] = json!(ability);
    }
    if let Some(tag) = door
        .get("force_tag")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        check["tag"] = json!(tag);
    }
    for (key, src) in [("dc", "force_dc"), ("partial", "force_partial")] {
        if let Some(raw) = door
            .get(src)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            if let Ok(number) = raw.parse::<i64>() {
                check[key] = json!(number);
            }
        }
    }
    if check.as_object().is_some_and(|map| !map.is_empty()) {
        body["check"] = check;
    }
    let typed = |key: &str| door.get(key).and_then(Value::as_str).unwrap_or("").trim();
    let paid = match typed("force_cost_ability") {
        "" => ability,
        named => named,
    };
    if let (false, Ok(cost)) = (paid.is_empty(), typed("force_cost").parse::<i64>()) {
        body["cost"] = json!({ paid: cost });
    }
    if !typed("force_label").is_empty() {
        body["label"] = json!(typed("force_label"));
    }
    for (outcome, from) in [
        ("fail", "force_fail"),
        ("partial", "force_partial_line"),
        ("success", "force_success"),
    ] {
        if !typed(from).is_empty() {
            body["prose"][outcome] = json!(typed(from));
        }
    }
    for (effect, from) in [
        ("partial_effect", "force_partial_damage"),
        ("fail_effect", "force_fail_damage"),
    ] {
        if let Ok(damage) = typed(from).parse::<i64>() {
            body[effect] = json!({ "damage": damage });
        }
    }
    body
}

fn clock_beat(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        before,
        after,
        &[
            ("text", "text", Convert::Text),
            ("encounter", "encounter", Convert::Text),
            ("climate", "climate", Convert::Text),
            ("stinger", "stinger", Convert::Text),
            ("sfx", "sfx", Convert::Text),
            ("miss_text", "miss_text", Convert::Text),
            ("ability", "ability", Convert::Text),
            ("status", "status", Convert::Text),
            ("event", "event", Convert::Text),
            ("verb", "do", Convert::Text),
            ("after_round", "after_round", Convert::Integer),
            ("chance", "chance", Convert::Text),
            ("chance_die", "chance_die", Convert::Text),
            ("chance_refund", "chance_refund", Convert::Text),
            ("rounds", "rounds", Convert::Text),
        ],
    )?;
    Ok(Value::Object(row))
}

fn layer(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    if list_changed(before, after, "triggers") {
        return Err("The table does not play layer triggers yet. Remove them to save.".into());
    }
    let mut existing = if let Some(file) = row.as_str() {
        json!({"file": file})
    } else {
        row
    };
    let mut object = existing.as_object().cloned().unwrap_or_default();
    fields(
        &mut object,
        &without(before, &["triggers"]),
        &without(after, &["triggers"]),
        &[
            ("file", "file", Convert::Text),
            ("gain", "gain", Convert::Number),
        ],
    )?;
    existing = Value::Object(object);
    Ok(existing)
}

fn sequence(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
    apply: fn(Value, &Value, &Value) -> Result<Value, String>,
) -> Result<Value, String> {
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This collection uses a format the Board cannot edit yet.".into());
    }
    let raw = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let before = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after = after.and_then(Value::as_array).cloned().unwrap_or_default();
    if raw.len() != before.len() {
        return Err("The Board cannot map every authored row in this collection.".into());
    }
    let mut out = Vec::new();
    for (index, edit) in after.iter().enumerate() {
        out.push(apply(
            raw.get(index).cloned().unwrap_or(json!({})),
            before.get(index).unwrap_or(&json!({})),
            edit,
        )?);
    }
    Ok(Value::Array(out))
}

fn fact(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        before,
        after,
        &[
            ("id", "id", Convert::Text),
            ("text", "text", Convert::Text),
            ("gm_only", "kind", Convert::Secret),
            ("known_by", "known_by", Convert::Csv),
        ],
    )?;
    Ok(Value::Object(row))
}

fn reaction(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        before,
        after,
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("cost", "cost", Convert::Json),
            ("defence", "defence", Convert::Integer),
            ("text", "text", Convert::Text),
        ],
    )?;
    Ok(Value::Object(row))
}

fn threat(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        before,
        after,
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("trigger", "trigger", Convert::Text),
            ("note", "note", Convert::Text),
            ("place", "location", Convert::Text),
            ("enemies", "enemies", Convert::Json),
            ("reward", "reward", Convert::Json),
        ],
    )?;
    Ok(Value::Object(row))
}

fn item(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        &without(before, &["read_sound", "take_sound", "clocks"]),
        &without(after, &["read_sound", "take_sound", "clocks"]),
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("template_id", "template_id", Convert::Text),
            ("at", "at", Convert::Text),
            ("feature", "feature", Convert::Text),
            ("kind", "kind", Convert::Text),
            ("tucked", "tucked", Convert::Text),
            ("text", "text", Convert::Text),
            ("journal", "journal", Convert::Text),
            ("note", "found", Convert::Text),
            ("discovers", "discovers", Convert::Csv),
            ("effect", "effect", Convert::Json),
            ("abilities", "abilities", Convert::Json),
            ("light", "light", Convert::Light),
            ("lit", "lit", Convert::Lit),
            ("kindles", "kindles", Convert::Kindles),
        ],
    )?;
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(Vec::is_empty) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    sounds(
        &mut row,
        before,
        after,
        &[("read_sound", "read"), ("take_sound", "take")],
    )?;
    Ok(Value::Object(row))
}

fn character_sheet(
    row: &mut Map<String, Value>,
    before: &Value,
    after: &Value,
) -> Result<(), String> {
    use enedi_core::content::{SHEET_LINES, SHEET_ROWS, SHEET_TEXTS};
    for (keys, convert) in [(SHEET_TEXTS, Convert::Text), (SHEET_LINES, Convert::Lines)] {
        for key in keys {
            let words = &after["words"][*key];
            if before["words"][*key] != *words {
                set(row, key, words, convert)?;
            }
        }
    }
    for (key, _, _) in SHEET_ROWS {
        if before["rows"][*key] == after["rows"][*key] {
            continue;
        }
        let rows = after["rows"][*key].as_array().into_iter().flatten();
        let rows: Vec<Value> = rows.filter_map(|row| sheet_row(key, row)).collect();
        if rows.is_empty() {
            row.remove(*key);
        } else {
            row.insert((*key).into(), json!(rows));
        }
    }
    Ok(())
}

/// A row as the file holds it. One that the author has only added, and not said
/// anything in, is left out.
fn sheet_row(list: &str, row: &Value) -> Option<Value> {
    let said = |value: &Value| value.as_str().is_some_and(|words| !words.trim().is_empty());
    let cells: Map<String, Value> = row
        .as_object()?
        .iter()
        .filter(|(_, value)| said(value))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    // A place says nothing by itself: how well they know it, or what they think of it, does.
    let says: &[&str] = match list {
        "known_places" if cells.contains_key("place") => &["how", "note"],
        "known_places" => &["note"],
        "hidden_things" => &["item", "name", "note"],
        "knows" => &["person", "tie", "feels"],
        _ => &["text", "needs"],
    };
    let said = says.iter().any(|key| cells.contains_key(*key));
    said.then_some(Value::Object(cells))
}

/// The scenario as it would be saved now, read back by the engine's own reader.
pub fn drafted(
    source: &str,
    journal: Option<&str>,
    before: &Value,
    after: &Value,
) -> Result<Value, String> {
    let current = read_document_text(source, journal)?;
    let merged = scenario_edit::merge(&current, &board_changes(&current, before, after)?);
    read_document_text(&merged.to_string(), journal)
}

fn person(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    if before.get("knife") != after.get("knife") {
        if let Some(knife) = after.get("knife") {
            let block = knife_block(knife)?;
            if block.as_object().is_some_and(Map::is_empty) {
                row.remove("knife");
            } else {
                row.insert("knife".into(), block);
            }
        }
    }
    fields(
        &mut row,
        &without(
            before,
            &[
                "lines", "sounds", "plea_dc", "knife_dc", "clocks", "knife", "sheet",
            ],
        ),
        &without(
            after,
            &[
                "lines", "sounds", "plea_dc", "knife_dc", "clocks", "knife", "sheet",
            ],
        ),
        &[
            ("id", "id", Convert::Text),
            ("name", "name", Convert::Text),
            ("template_id", "template_id", Convert::Text),
            ("personality", "personality", Convert::Text),
            ("motivations", "motivations", Convert::Text),
            ("portrait", "portrait", Convert::Text),
            ("place", "location", Convert::Text),
            ("knowledge", "knowledge", Convert::Lines),
            ("relationships", "relationships", Convert::Lines),
            ("reacts_to", "reacts_to", Convert::Csv),
        ],
    )?;
    character_sheet(&mut row, &before["sheet"], &after["sheet"])?;
    if before.get("clocks") != after.get("clocks") && after.get("clocks").is_some() {
        let clocks = after.get("clocks").cloned().unwrap_or(json!([]));
        if clocks.as_array().is_some_and(Vec::is_empty) {
            row.remove("clocks");
        } else {
            row.insert("clocks".into(), clocks);
        }
    }
    pair_map(&mut row, before, after, "lines", true)?;
    pair_map(&mut row, before, after, "sounds", false)?;
    Ok(Value::Object(row))
}

fn pair_map(
    row: &mut Map<String, Value>,
    before: &Value,
    after: &Value,
    key: &str,
    lines: bool,
) -> Result<(), String> {
    let mut raw = row
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut old = pairs(before.get(key));
    let mut new = pairs(after.get(key));
    if lines {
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
    let mut keys: Vec<String> = old.keys().chain(new.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    for field in keys {
        if old.get(&field) == new.get(&field) {
            continue;
        }
        if lines {
            if field.ends_with("_dc") {
                set(
                    &mut raw,
                    &field,
                    new.get(&field).unwrap_or(&Value::Null),
                    Convert::Integer,
                )?;
            } else {
                set(
                    &mut raw,
                    &field,
                    new.get(&field).unwrap_or(&Value::Null),
                    Convert::Text,
                )?;
            }
        } else {
            set_sound(&mut raw, &field, new.get(&field).unwrap_or(&json!({})))?;
        }
    }
    if raw.is_empty() {
        row.remove(key);
    } else {
        row.insert(key.into(), Value::Object(raw));
    }
    Ok(())
}

fn pairs(value: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    match value {
        Some(Value::Object(map)) => return map.clone(),
        Some(Value::Array(rows)) => {
            for row in rows {
                if let Some(pair) = row.as_array() {
                    if pair.len() == 2 {
                        if let Some(key) = pair[0].as_str() {
                            out.insert(key.to_string(), pair[1].clone());
                        }
                    }
                }
            }
        }
        _ => {}
    }
    out
}

fn knife_block(after: &Value) -> Result<Value, String> {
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
    let ask = knife_route(after, "ask_ability", "ask_cost", None, "Insight")?;
    let force = knife_route(
        after,
        "force_ability",
        "force_cost",
        Some("force_dc"),
        "Finesse",
    )?;
    if !ask.as_object().is_some_and(Map::is_empty) {
        block.insert("ask".into(), ask);
    }
    if !force.as_object().is_some_and(Map::is_empty) {
        let mut force = force;
        if after.get("force_needs_refusal").and_then(Value::as_bool) == Some(true) {
            force["needs_refusal"] = json!(true);
        }
        block.insert("force".into(), force);
    }
    Ok(Value::Object(block))
}

fn knife_route(
    after: &Value,
    ability_key: &str,
    cost_key: &str,
    dc_key: Option<&str>,
    default: &str,
) -> Result<Value, String> {
    let ability = after
        .get(ability_key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let mut out = Map::new();
    if !ability.is_empty() {
        out.insert("ability".into(), json!(ability));
    }
    let cost = whole(after.get(cost_key))?;
    if cost > 0 {
        out.insert(
            "cost".into(),
            json!({ if ability.is_empty() { default } else { ability }: cost }),
        );
    }
    if let Some(dc_key) = dc_key {
        let dc = whole(after.get(dc_key))?;
        if dc > 0 {
            out.insert("dc".into(), json!(dc));
        }
    }
    Ok(Value::Object(out))
}

fn whole(value: Option<&Value>) -> Result<i64, String> {
    let text = value.and_then(Value::as_str).unwrap_or("").trim();
    if text.is_empty() {
        return Ok(0);
    }
    text.parse::<i64>()
        .map(|number| number.max(0))
        .map_err(|_| format!("{text:?} is not a whole number."))
}

fn sheet(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        &json!({"id": before.get("id"), "name": before.get("name")}),
        &json!({"id": after.get("id"), "name": after.get("name")}),
        &[("id", "id", Convert::Text), ("name", "name", Convert::Text)],
    )?;
    let old = field_map(before.get("fields"));
    for field in after
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = field.get("key").and_then(Value::as_str).unwrap_or("");
        let value = field.get("value").cloned().unwrap_or(json!(""));
        if key == "id" || key == "name" || old.get(key) == Some(&value) {
            continue;
        }
        let existing = row.get(key);
        let typed = field.get("json").and_then(Value::as_bool) == Some(true);
        let convert = match existing {
            None if typed => Convert::Json,
            Some(Value::Array(_)) | Some(Value::Object(_)) | Some(Value::Bool(_)) => Convert::Json,
            Some(Value::Number(number)) if number.is_i64() => Convert::Integer,
            Some(Value::Number(_)) => Convert::Number,
            _ => Convert::Text,
        };
        set(&mut row, key, &value, convert)?;
    }
    Ok(Value::Object(row))
}

fn field_map(fields: Option<&Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for field in fields.and_then(Value::as_array).into_iter().flatten() {
        if let Some(key) = field.get("key").and_then(Value::as_str) {
            out.insert(
                key.to_string(),
                field.get("value").cloned().unwrap_or(json!("")),
            );
        }
    }
    out
}

fn aims(
    raw: Option<&Value>,
    before: Option<&Value>,
    after: Option<&Value>,
) -> Result<Value, String> {
    if raw.is_some_and(|value| !value.is_array() && !value.is_null()) {
        return Err("This objective collection cannot be edited on the Board.".into());
    }
    let raw = raw.and_then(Value::as_array).cloned().unwrap_or_default();
    let before = before
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let after = after.and_then(Value::as_array).cloned().unwrap_or_default();
    let mut originals = Map::new();
    for row in &before {
        let origin =
            row.get("origin")
                .and_then(Value::as_u64)
                .ok_or("The Board's objectives no longer match the source.")? as usize;
        if origin >= raw.len()
            || !raw[origin].is_object()
            || originals.contains_key(&origin.to_string())
        {
            return Err("The Board's objectives no longer match the source.".into());
        }
        originals.insert(origin.to_string(), row.clone());
    }
    let mut retained = Vec::new();
    for row in &after {
        if let Some(origin) = row.get("origin").and_then(Value::as_u64) {
            if !originals.contains_key(&origin.to_string()) || retained.contains(&origin) {
                return Err("The draft has an unknown or duplicate objective.".into());
            }
            retained.push(origin);
        }
    }
    let mut pending = Vec::new();
    for row in &after {
        let origin = row
            .get("origin")
            .and_then(Value::as_u64)
            .map(|value| value as usize);
        let current = origin
            .and_then(|index| raw.get(index))
            .cloned()
            .unwrap_or(json!({}));
        let previous = origin
            .and_then(|index| originals.get(&index.to_string()))
            .cloned()
            .unwrap_or(json!({}));
        pending.push(aim(current, &previous, row)?);
    }
    let mut pending = pending.into_iter();
    let mut revised = Vec::new();
    for (index, row) in raw.iter().enumerate() {
        if !originals.contains_key(&index.to_string()) {
            revised.push(row.clone());
        } else if let Some(replacement) = pending.next() {
            revised.push(replacement);
        }
    }
    revised.extend(pending);
    Ok(Value::Array(revised))
}

fn aim(row: Value, before: &Value, after: &Value) -> Result<Value, String> {
    let mut row = row.as_object().cloned().unwrap_or_default();
    fields(
        &mut row,
        &without(before, &["update_fact", "update_text", "origin"]),
        &without(after, &["update_fact", "update_text", "origin"]),
        &[
            ("name", "name", Convert::Text),
            ("description", "description", Convert::Text),
            ("when", "when", Convert::Text),
            ("requires_fact", "requires_fact", Convert::Text),
        ],
    )?;
    if before.get("update_fact") != after.get("update_fact")
        || before.get("update_text") != after.get("update_text")
    {
        let fact = after
            .get("update_fact")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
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
        let rest = row
            .get("updates")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .skip(1)
                    .filter(|row| row.is_object())
                    .cloned()
                    .collect::<Vec<_>>()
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
            row.insert("updates".into(), json!(updates));
        }
    }
    Ok(Value::Object(row))
}

fn issues(report: &Value) -> String {
    scenario_edit::refusals(report).join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_change_writes_the_scenario_and_a_dry_check_leaves_the_file() {
        let root = std::env::temp_dir().join(format!(
            "studio-author-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let source =
            crate::hold::source_tree().join("../engine/scenarios/nightmare_dicebound.yaml");
        let fixture = root.join("nightmare_dicebound.yaml");
        fs::copy(&source, &fixture).unwrap();
        let journal = crate::hold::source_tree().join("../engine/scenarios/minster_journal.yaml");
        if journal.is_file() {
            fs::copy(journal, root.join("minster_journal.yaml")).unwrap();
        }
        let scene = crate::catalog::read_scenario(&fixture).unwrap();
        let before = fs::read(&fixture).unwrap();
        let mut after = scene.clone();
        after.title = "Dicebound Studio parity playtest".into();
        let request = json!({
            "file": scene.file,
            "source": scene.source_yaml,
            "before": scene,
            "after": after,
            "dry": true,
        });
        let checked = apply_board(&fixture, &request).unwrap();
        assert_eq!(checked["ok"], true, "{checked}");
        assert_eq!(fs::read(&fixture).unwrap(), before);
        let refused = apply_board(
            &fixture,
            &json!({
                "file": scene.file,
                "source": scene.source_yaml,
                "before": scene,
                "after": after,
                "dry": false,
            }),
        )
        .unwrap_err();
        assert!(refused.contains("make a copy"), "{refused}");
        assert_eq!(fs::read(&fixture).unwrap(), before);
        let mut save = request.clone();
        save["dry"] = json!(false);
        save["as_owner"] = json!(true);
        let saved = apply_board(&fixture, &save).unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        let reloaded = crate::catalog::read_scenario(&fixture).unwrap();
        assert_eq!(reloaded.title, "Dicebound Studio parity playtest");
        let from_text = apply_from_source(
            &scene.source_yaml,
            fs::read_to_string(root.join("minster_journal.yaml"))
                .ok()
                .as_deref(),
            &json!({
                "file": scene.file,
                "source": scene.source_yaml,
                "before": scene,
                "after": after,
                "dry": true,
            }),
        )
        .unwrap();
        assert_eq!(from_text["ok"], true, "{from_text}");
        let _ = fs::remove_dir_all(&root);
    }

    /// Every ruleset's new character is a complete one, and what the board writes
    /// is what the board reads back.
    #[test]
    fn a_new_character_has_its_rulesets_own_fields_and_is_saved_as_typed() {
        let root = std::env::temp_dir().join(format!("studio-sheets-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let path = root.join("quay.yaml");
        let mut s = crate::model::Studio::sample();
        s.books = crate::catalog::rules().1;
        let shipped: Vec<(String, Value)> = s
            .books
            .iter()
            .filter(|book| book.character_library["shipped"][0].is_object())
            .map(|book| {
                (
                    book.id.clone(),
                    book.character_library["shipped"][0]["sheet"].clone(),
                )
            })
            .collect();
        assert!(shipped.len() >= 19, "{}", shipped.len());
        for (ruleset, sheet) in shipped {
            fs::write(
                &path,
                format!(
                    "id: quay\ntitle: Quay\nruleset: {ruleset}\nstarting_location: quay\n\
                     locations:\n- {{id: quay, name: Quay, exits: []}}\n\
                     party:\n- {{id: pc, name: Ada}}\n"
                ),
            )
            .unwrap();
            let before = crate::catalog::read_scenario(&path).unwrap();
            s.scenarios = vec![before.clone()];
            s.open_scenario_board("quay");
            s.add_sheet();
            s.set_draft("name", "Bram");
            let after = s.scenarios[0].clone();
            let saved = apply_board(
                &path,
                &json!({"source": before.source_yaml, "before": before, "after": after}),
            )
            .unwrap();
            assert_eq!(saved["ok"], true, "{ruleset}: {saved}");
            let mut written = saved["document"]["party"][1].clone();
            assert_eq!(written["name"], "Bram");
            let mut wanted = sheet;
            for row in [&mut written, &mut wanted] {
                row.as_object_mut().unwrap().remove("id");
                row.as_object_mut().unwrap().remove("name");
            }
            // The importer writes a whole number such as 6.0 as 6.
            let wanted: Value =
                serde_json::from_str(&wanted.to_string().replace(".0,", ",")).unwrap();
            // A rulebook that builds characters works out the numbers too.
            let blank = |typed: &Value| *typed == json!("") || *typed == json!([]);
            let typed = wanted.as_object().unwrap().iter();
            for (field, typed) in typed.filter(|(_, typed)| !blank(typed)) {
                assert_eq!(written[field], *typed, "{ruleset} {field}");
            }
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_reaction_is_added_changed_and_saved_on_the_board() {
        let root = std::env::temp_dir().join(format!("studio-reactions-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let path = root.join("quay.yaml");
        fs::write(
            &path,
            "id: quay\ntitle: Quay\nruleset: dicebound\nstarting_location: quay\n\
             locations:\n- {id: quay, name: Quay, exits: []}\n\
             reactions:\n- {id: block, name: Block, cost: {Brawn: 1}, defence: 2, tier: kept}\n",
        )
        .unwrap();
        let before = crate::catalog::read_scenario(&path).unwrap();
        let mut s = crate::model::Studio::sample();
        s.scenarios = vec![before.clone()];
        s.open_scenario_board("quay");
        assert!(s.scenario_has_reactions());
        s.select_reaction("block");
        s.set_draft("cost", "Brawn 1 + Vision 2");
        s.set_draft("cost", "Brawn 1 + Vis");
        s.set_draft("defence", "3");
        s.add_reaction();
        let saved = apply_board(
            &path,
            &json!({"source": before.source_yaml, "before": before, "after": s.scenarios[0]}),
        )
        .unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        assert_eq!(
            saved["document"]["reactions"],
            json!([
                {"id": "block", "name": "Block", "cost": {"Brawn": 1, "Vision": 2}, "defence": 3, "tier": "kept"},
                {"id": "reaction-2", "name": "New reaction", "cost": {"Brawn": 1}, "defence": 2},
            ])
        );
        fs::remove_dir_all(&root).unwrap();
    }

    /// The board's own scene, with one of each list to change.
    fn board(place: &Value, people: Value) -> Value {
        json!({"title": "Test", "starting": "dock", "ruleset": "dicebound",
               "description": "", "setup": "", "voice": "", "art": "", "places": [place],
               "people": people, "items": [], "facts": [], "threats": [], "sheets": [],
               "aims": []})
    }

    fn quay() -> Value {
        json!({"id": "quay", "name": "Quay", "description": "", "features": [], "clock": [],
               "layers": [], "ambience_triggers": [], "exits": ["kiosk"], "doors": []})
    }

    fn skiffman(knife: Value) -> Value {
        json!([{"id": "captain", "name": "The Skiffman", "lines": [], "sounds": [],
                "plea_dc": "", "knife_dc": "", "knife": knife}])
    }

    fn no_knife() -> Value {
        json!({"ask_ability": "", "ask_cost": "", "force_ability": "", "force_dc": "",
               "force_cost": "", "force_needs_refusal": false})
    }

    fn kiosk_door() -> Value {
        json!({"to": "kiosk", "locked": true, "opens_with": "kiosk-door-key",
               "opens_with_feature": "", "requires_fact": "", "hint": "Barred.", "force": true,
               "force_label": "Shoulder the door", "force_ability": "Brawn",
               "force_tag": "smash", "force_dc": "12", "force_partial": "2",
               "force_cost_ability": "Brawn", "force_cost": "2",
               "force_fail": "The frame holds.", "force_partial_line": "",
               "force_success": "", "force_partial_damage": "1", "force_fail_damage": "1"})
    }

    #[test]
    fn a_draft_of_an_older_file_is_refused_and_the_file_stays() {
        let root = std::env::temp_dir().join(format!("studio-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir(&root).unwrap();
        let path = root.join("quay.yaml");
        fs::write(
            &path,
            "id: quay\ntitle: Quay\nruleset: dicebound\nstarting_location: quay\n\
             locations:\n- {id: quay, name: Quay, exits: []}\n",
        )
        .unwrap();
        let before = crate::catalog::read_scenario(&path).unwrap();
        let mut after = before.clone();
        after.title = "Low water".into();
        let request = json!({"source": before.source_yaml, "before": before, "after": after});
        assert_eq!(apply_board(&path, &request).unwrap()["ok"], true);
        let saved = fs::read(&path).unwrap();
        let refused = apply_board(&path, &request).unwrap_err();
        assert!(refused.contains("changed on disk"), "{refused}");
        assert_eq!(fs::read(&path).unwrap(), saved);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_scenarios_variant_is_written_and_cleared() {
        let current = json!({"title": "Test", "starting_location": "dock", "ruleset": "dicebound"});
        let plain = board(&quay(), json!([]));
        let mut quick = plain.clone();
        quick["variant"] = json!("quick");
        let changed = board_changes(&current, &plain, &quick).unwrap();
        assert_eq!(changed["variant"], "quick");
        let cleared = board_changes(&current, &quick, &plain).unwrap();
        assert_eq!(cleared["variant"], "");
    }

    #[test]
    fn a_scenarios_modules_are_written_and_cleared() {
        let current = json!({"title": "Test", "starting_location": "dock", "ruleset": "dicebound"});
        let plain = board(&quay(), json!([]));
        let mut more = plain.clone();
        more["modules"] = json!(["storm"]);
        let changed = board_changes(&current, &plain, &more).unwrap();
        assert_eq!(changed["modules"], json!(["storm"]));
        let cleared = board_changes(&current, &more, &plain).unwrap();
        assert_eq!(cleared["modules"], json!([]));
    }

    #[test]
    fn a_scenarios_picture_is_written_and_cleared() {
        let current = json!({"title": "Test", "starting_location": "dock", "ruleset": "dicebound"});
        let before = board(&quay(), json!([]));
        let mut after = before.clone();
        after["art"] = json!("library.yaml|KEYART_Temp_01.jpg");
        let changed = board_changes(&current, &before, &after).unwrap();
        assert_eq!(changed["art"], "library.yaml|KEYART_Temp_01.jpg");
        let cleared = board_changes(&current, &after, &before).unwrap();
        assert_eq!(cleared["art"], "");
    }

    #[test]
    fn moving_and_removing_rows_keeps_the_ones_and_the_fields_the_board_never_showed() {
        let mut current = json!({"npcs": [
            {"id": "first", "name": "First", "sheet_extra": {"unprojected": true}},
            {"id": "hidden", "name": "Not on the Board"},
            {"id": "second", "name": "Second"},
            {"id": "removed", "name": "Remove me"},
        ]});
        let shown = |id: &str, name: &str| json!({"id": id, "name": name, "lines": [], "sounds": [], "plea_dc": "", "knife_dc": ""});
        let (first, second) = (shown("first", "First"), shown("second", "Second"));
        let mut before = board(
            &quay(),
            json!([first, second, shown("removed", "Remove me")]),
        );
        let mut after = board(&quay(), json!([second, first]));
        let npcs = board_changes(&current, &before, &after).unwrap()["npcs"].clone();
        let ids: Vec<_> = npcs
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["id"])
            .collect();
        assert_eq!(ids, ["second", "hidden", "first"]);
        assert_eq!(npcs[2]["sheet_extra"], json!({"unprojected": true}));
        current["objectives"] = json!([
            {"name": "First", "requires_fact": "first-fact"},
            {"name": "Second", "requires_fact": "second-fact"},
        ]);
        before["aims"] = json!([{"name": "First", "origin": 0}, {"name": "Second", "origin": 1}]);
        after["aims"] =
            json!([{"name": "Renamed Second", "origin": 1}, {"name": "First", "origin": 0}]);
        assert_eq!(
            board_changes(&current, &before, &after).unwrap()["objectives"],
            json!([
                {"name": "Renamed Second", "requires_fact": "second-fact"},
                {"name": "First", "requires_fact": "first-fact"},
            ])
        );
    }

    #[test]
    fn a_door_needs_both_its_key_and_its_fact_and_force_is_another_way_in() {
        let both = lock_from_door(&json!({
            "locked": true, "opens_with": "booth-key", "requires_fact": "knows-code",
            "hint": "Need the key and the code.",
        }))
        .unwrap();
        assert_eq!(
            both,
            json!({"hint": "Need the key and the code.", "requires_item": "booth-key",
                   "requires_fact": "knows-code"})
        );
        let forced = lock_from_door(&kiosk_door()).unwrap();
        assert_eq!(
            forced["any"],
            json!([{"requires_item": "kiosk-door-key"}, {"requires_forced": true}])
        );
        let force = &forced["force"];
        assert_eq!(force["label"], "Shoulder the door");
        assert_eq!(
            force["check"],
            json!({"ability": "Brawn", "tag": "smash", "dc": 12, "partial": 2})
        );
        assert_eq!(force["cost"], json!({"Brawn": 2}));
        assert_eq!(force["prose"], json!({"fail": "The frame holds."}));
        assert_eq!(force["partial_effect"], json!({"damage": 1}));
        assert_eq!(force["fail_effect"], json!({"damage": 1}));
    }

    #[test]
    fn a_door_changes_its_exits_lock_and_an_open_way_has_none() {
        let current = json!({"locations": [{
            "id": "quay", "name": "Quay", "exits": ["kiosk"],
            "exit_locks": {"kiosk": {"hint": "old", "requires_item": "stale"}},
        }]});
        let before = board(&quay(), json!([]));
        let mut barred = quay();
        barred["doors"] = json!([kiosk_door()]);
        let after = board(&barred, json!([]));
        let changed = board_changes(&current, &before, &after).unwrap();
        let lock = &changed["locations"][0]["exit_locks"]["kiosk"];
        assert_eq!(lock["hint"], "Barred.");
        assert_eq!(
            lock["any"],
            json!([{"requires_item": "kiosk-door-key"}, {"requires_forced": true}])
        );
        let opened = board_changes(&changed, &after, &before).unwrap();
        assert!(
            opened["locations"][0].get("exit_locks").is_none(),
            "{opened}"
        );
    }

    #[test]
    fn a_persons_knife_is_written_cleared_and_costs_whole_numbers() {
        let blank = board(&quay(), skiffman(no_knife()));
        let current = json!({"npcs": [
            {"id": "captain", "name": "The Skiffman", "lines": {"knife_dc": 12}},
        ]});
        let typed = board(
            &quay(),
            skiffman(
                json!({"ask_ability": "Insight", "ask_cost": "1", "force_ability": "Brawn",
                            "force_dc": "12", "force_cost": "1", "force_needs_refusal": true}),
            ),
        );
        let npc = board_changes(&current, &blank, &typed).unwrap()["npcs"][0].clone();
        assert_eq!(
            npc["knife"],
            json!({"ask": {"ability": "Insight", "cost": {"Insight": 1}},
                   "force": {"ability": "Brawn", "cost": {"Brawn": 1}, "dc": 12,
                             "needs_refusal": true}})
        );
        assert_eq!(npc["lines"], json!({"knife_dc": 12}));
        assert_eq!(board_changes(&current, &typed, &typed).unwrap(), json!({}));
        let cleared = board_changes(&json!({"npcs": [npc]}), &typed, &blank).unwrap();
        assert!(cleared["npcs"][0].get("knife").is_none(), "{cleared}");
        let mut lots = no_knife();
        lots["force_cost"] = json!("lots");
        let refused = board_changes(&current, &blank, &board(&quay(), skiffman(lots)));
        assert!(refused.unwrap_err().contains("whole number"));
    }

    #[test]
    fn an_aims_second_wording_is_written_cleared_and_never_half_filled() {
        let aim = |extra: Value| {
            let mut row = json!({"origin": 0, "name": "Lodgings", "description": "Find his room.",
                                 "when": "start", "requires_fact": "", "update_fact": "",
                                 "update_text": ""});
            row.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            json!([row])
        };
        let write =
            |raw: &Value, before: &Value, after: &Value| aims(Some(raw), Some(before), Some(after));
        let raw = json!([{"name": "Lodgings", "description": "Find his room."}]);
        let plain = aim(json!({}));
        let worded = aim(json!({"update_fact": "address", "update_text": "Go to  the Inn."}));
        let written = write(&raw, &plain, &worded).unwrap();
        assert_eq!(
            written[0]["updates"],
            json!([{"requires_fact": "address", "description": "Go to the Inn."}])
        );
        assert_eq!(written[0]["description"], "Find his room.");
        let cleared = write(&written, &worded, &plain).unwrap();
        assert!(cleared[0].get("updates").is_none(), "{cleared}");
        assert!(write(&raw, &plain, &aim(json!({"update_fact": "address"}))).is_err());

        // A second rewording that the board does not show stays where it was.
        let raw = json!([{"name": "Lodgings", "description": "Find his room.", "updates": [
            {"requires_fact": "f1", "description": "one"},
            {"requires_fact": "f2", "description": "two"},
        ]}]);
        let written = write(
            &raw,
            &aim(json!({"update_fact": "f1", "update_text": "one"})),
            &aim(json!({"requires_fact": "notes", "update_fact": "f3", "update_text": "three"})),
        )
        .unwrap();
        assert_eq!(written[0]["requires_fact"], "notes");
        assert_eq!(written[0]["updates"][0]["requires_fact"], "f3");
        assert_eq!(written[0]["updates"][1]["requires_fact"], "f2");
    }
}
