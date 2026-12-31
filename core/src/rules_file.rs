//! The host's own rules files: one JSON overlay for each ruleset it changed.
//!
//! Studio decides what an overlay says. This module lists, saves and removes
//! the files for every host, so rules written in a browser reach the tables the
//! host runs. A save names the text it replaces and is refused when another
//! page or program has changed the file since.

use crate::scenario_file::replace_all;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const CHANGED: &str = "This ruleset changed on disk. Reopen Studio to load the latest version.";

static SAVING: Mutex<()> = Mutex::new(());

/// What a save must name to replace `text`.
pub fn revision(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

/// Every overlay as text, by ruleset id.
pub fn shelf(root: &Path) -> Value {
    let mut overlays = Map::new();
    for entry in fs::read_dir(root).into_iter().flatten().flatten() {
        let path = entry.path();
        let id = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .filter(|_| path.extension().is_some_and(|ext| ext == "json"));
        if let (Some(id), Ok(text)) = (id, fs::read_to_string(&path)) {
            overlays.insert(id.to_string(), json!(text));
        }
    }
    json!({ "overlays": overlays })
}

/// Save `text` as ruleset `id`. Without a `revision` the ruleset must have no
/// file yet.
pub fn save(root: &Path, body: &Value) -> Result<Value, String> {
    let _timed = crate::measure::span(crate::measure::Work::SaveFile);
    let _turn = SAVING.lock().unwrap_or_else(|err| err.into_inner());
    let path = unchanged(root, body)?;
    let text = body["text"].as_str().unwrap_or("");
    let rules: Value = serde_json::from_str(text)
        .map_err(|err| format!("The ruleset is not readable JSON: {err}. Nothing was saved."))?;
    if !rules.is_object() {
        return Err("The ruleset is not a document. Nothing was saved.".into());
    }
    if rules.get("id").is_some_and(|id| *id != body["id"]) {
        return Err("/id: the ruleset names another id. Nothing was saved.".into());
    }
    fs::create_dir_all(root).map_err(|err| err.to_string())?;
    replace_all(&[(path, text.to_string())])?;
    Ok(json!({"ok": true, "revision": revision(text)}))
}

/// Remove a ruleset's file, so the shipped rules apply again.
pub fn remove(root: &Path, body: &Value) -> Result<Value, String> {
    let _turn = SAVING.lock().unwrap_or_else(|err| err.into_inner());
    let path = unchanged(root, body)?;
    if path.is_file() {
        fs::remove_file(&path).map_err(|err| err.to_string())?;
    }
    Ok(json!({"ok": true}))
}

fn unchanged(root: &Path, body: &Value) -> Result<PathBuf, String> {
    let id = body["id"].as_str().unwrap_or("");
    let plain = id.len() <= 32
        && id.starts_with(|first: char| first.is_ascii_lowercase())
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-');
    if !plain {
        return Err("Name the ruleset with lower-case letters, digits and hyphens.".into());
    }
    let path = root.join(format!("{id}.json"));
    let held = fs::read_to_string(&path).ok().map(|text| revision(&text));
    if held.as_deref() != body["revision"].as_str() {
        return Err(CHANGED.into());
    }
    Ok(path)
}
