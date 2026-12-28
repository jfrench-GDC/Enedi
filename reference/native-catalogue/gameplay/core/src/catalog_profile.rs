//! Studio ruleset profile revision and built-in overlay merge.
//!
//! The revision is the SHA-256 of the profile JSON with `revision` removed,
//! using the same key order and separators Python already stores. A built-in
//! overlay is merged onto the shipped base the same way the rules editor reads it.

use crate::store::python_stored_json;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};

/// Hash a merged profile the way the rules editor already does.
pub fn revision(profile: &Value) -> String {
    let mut body = profile.clone();
    if let Some(map) = body.as_object_mut() {
        map.remove("revision");
    }
    format!("{:x}", Sha256::digest(python_stored_json(&body).as_bytes()))
}

/// A ruleset that has not been saved yet. The family names the sheet and the
/// starter book. The revision stays empty until the first save.
pub fn fresh_custom(snapshot: &Value, id: &str, name: &str, family: &str) -> Result<Value, String> {
    let families = snapshot
        .get("family_sheet")
        .and_then(Value::as_object)
        .ok_or("The profile snapshot has no family list.")?;
    if !families.contains_key(family) {
        return Err("Pick a family for the ruleset.".into());
    }
    let sheet = families
        .get(family)
        .and_then(Value::as_str)
        .unwrap_or("written");
    let overlay = json!({
        "id": id,
        "name": name,
        "family": family,
        "sheet": sheet,
    });
    let mut profile = merge_custom(snapshot, id, Some(&overlay))?;
    if let Some(map) = profile.as_object_mut() {
        map.insert("revision".into(), json!(""));
        map.insert("name".into(), json!(clip(name, 80)));
        map.insert("family".into(), json!(family));
        map.insert("sheet".into(), json!(sheet));
    }
    Ok(profile)
}

/// Merge a ruleset overlay and return the profile the rules editor hashes.
/// A built-in uses its shipped base. A copy uses the custom base. A missing
/// snapshot field is an error.
pub fn merge_profile(snapshot: &Value, id: &str, overlay: Option<&Value>) -> Result<Value, String> {
    let builtins = snapshot
        .get("builtins")
        .and_then(Value::as_array)
        .ok_or("The profile snapshot has no built-in list.")?;
    if builtins.iter().any(|row| row.as_str() == Some(id)) {
        merge_builtin(snapshot, id, overlay)
    } else {
        merge_custom(snapshot, id, overlay)
    }
}

/// Merge a built-in ruleset with an optional overlay and return the profile
/// the rules editor hashes. A missing snapshot field is an error.
pub fn merge_builtin(snapshot: &Value, id: &str, overlay: Option<&Value>) -> Result<Value, String> {
    let builtins = snapshot
        .get("builtins")
        .and_then(Value::as_array)
        .ok_or("The profile snapshot has no built-in list.")?;
    if !builtins.iter().any(|row| row.as_str() == Some(id)) {
        return Err("Only built-in rules profiles have defaults to restore.".into());
    }
    let shipped = snapshot
        .get("profiles")
        .and_then(|rows| rows.get(id))
        .cloned()
        .ok_or("The built-in ruleset is missing from the profile snapshot.")?;
    if overlay.is_none() {
        let mut profile = shipped;
        let rev = revision(&profile);
        if let Some(map) = profile.as_object_mut() {
            map.insert("revision".into(), json!(rev));
        }
        return Ok(profile);
    }
    let overlay = overlay.unwrap();
    let mut base = snapshot
        .get("bases")
        .and_then(|rows| rows.get(id))
        .cloned()
        .ok_or("The built-in base is missing from the profile snapshot.")?;
    apply_overlay(&mut base, overlay, snapshot)?;
    finish_base(&mut base, id, overlay, snapshot)?;
    let mut merged = base;
    copy_lists(&mut merged, snapshot);
    let sheet = text(merged.get("sheet"));
    let overlay_book = overlay.get("book");
    let rules = merge_rules(snapshot, &sheet, overlay.get("rules"))?;
    let rules = sync_authored_rules(&sheet, rules, overlay_book, snapshot);
    merged
        .as_object_mut()
        .ok_or("The merged profile is not an object.")?
        .insert("rules".into(), rules.clone());
    apply_rule_attributes(&mut merged, overlay, &rules);
    apply_rule_labels(&mut merged, overlay, &rules);
    attach_procedures(&mut merged, overlay)?;
    let layout = normalize_layout(&merged, overlay.get("layout"), snapshot)?;
    merged
        .as_object_mut()
        .unwrap()
        .insert("layout".into(), layout);
    apply_rail(&mut merged, overlay);
    apply_journal(&mut merged, overlay, snapshot);
    let family = text(merged.get("family"));
    let mut help = snapshot
        .get("helps")
        .and_then(|rows| rows.get(&family).or_else(|| rows.get("blank")))
        .cloned()
        .unwrap_or_else(|| json!({"play": [], "run": []}));
    let engine = true;
    let book = compose_book(snapshot, &family, &sheet, engine, overlay_book)?;
    let chapter_order = chapter_order(&book, overlay.get("chapter_order"), snapshot);
    help_from_book(&mut help, &book);
    {
        let map = merged.as_object_mut().unwrap();
        map.insert("book".into(), book.clone());
        map.insert("chapter_order".into(), json!(chapter_order));
        map.insert("help".into(), help);
    }
    if let Some(groups) = overlay.get("ruling_sections").and_then(Value::as_array) {
        if !groups.is_empty() {
            merged
                .as_object_mut()
                .unwrap()
                .insert("ruling_sections".into(), json!(groups));
        }
    }
    attach_procedures(&mut merged, overlay)?;
    if let Some(history) = overlay.get("procedures_history").and_then(Value::as_array) {
        merged
            .as_object_mut()
            .unwrap()
            .insert("procedures_history".into(), json!(history));
    }
    stamp_procedure_origin(&mut merged, overlay);
    let catalogue = catalogue_for(&merged);
    merged
        .as_object_mut()
        .unwrap()
        .insert("mechanic_catalogue".into(), catalogue);
    let plan = plan_for(&book);
    merged
        .as_object_mut()
        .unwrap()
        .insert("book_plan".into(), plan);
    let rev = revision(&merged);
    merged
        .as_object_mut()
        .unwrap()
        .insert("revision".into(), json!(rev));
    Ok(merged)
}

/// Merge a copy or other overlay that is not a built-in ruleset.
fn merge_custom(snapshot: &Value, id: &str, overlay: Option<&Value>) -> Result<Value, String> {
    let overlay = overlay.ok_or("A copy needs its saved overlay.")?;
    let mut spec = None;
    let mut runtime_error = String::new();
    if let Some(candidate) = overlay.get("kernels").filter(|row| !row.is_null()) {
        match crate::kernel_check::validate(candidate) {
            Ok(valid) => spec = Some(valid),
            Err(err) => runtime_error = err,
        }
    }
    let protocol_host = text(snapshot.get("protocol_host"));
    let protocol = spec
        .as_ref()
        .is_some_and(|row| text(row.get("host")) == protocol_host);
    let mut base = if protocol {
        let protocol_id = text(snapshot.get("protocol_id"));
        let mut builtin = snapshot
            .get("bases")
            .and_then(|rows| rows.get(&protocol_id))
            .cloned()
            .ok_or("The protocol base is missing from the profile snapshot.")?;
        if let Some(map) = builtin.as_object_mut() {
            map.insert("id".into(), json!(id));
            map.insert("name".into(), json!(id));
        }
        builtin
    } else {
        let mut custom = snapshot
            .get("custom_base")
            .cloned()
            .ok_or("The profile snapshot has no custom base.")?;
        if let Some(map) = custom.as_object_mut() {
            map.insert("id".into(), json!(id));
            map.insert("name".into(), json!(id));
            if map.get("sheet").is_none() {
                map.insert("sheet".into(), json!(text(snapshot.get("custom_sheet"))));
            }
        }
        custom
    };
    apply_overlay(&mut base, overlay, snapshot)?;
    finish_custom_base(&mut base, id, overlay, snapshot)?;
    {
        let map = base
            .as_object_mut()
            .ok_or("The custom base is not an object.")?;
        map.insert("engine".into(), json!(false));
        map.insert("runtime_status".into(), json!("book_only"));
        if let Some(spec) = spec.as_ref() {
            map.insert("kernels".into(), spec.clone());
            map.insert("kernel_host".into(), json!(text(spec.get("host"))));
            map.insert("runtime_status".into(), json!("declarative"));
            map.insert("engine".into(), json!(true));
        } else if !runtime_error.is_empty() {
            map.insert("runtime_status".into(), json!("invalid"));
            map.insert("runtime_error".into(), json!(runtime_error.clone()));
        }
        if protocol {
            let protocol_id = text(snapshot.get("protocol_id"));
            let builtin = snapshot
                .get("profiles")
                .and_then(|rows| rows.get(&protocol_id))
                .ok_or("The protocol profile is missing from the snapshot.")?;
            map.insert("sheet".into(), json!(text(builtin.get("sheet"))));
            map.insert("family".into(), json!(text(builtin.get("family"))));
            for flag in string_list(snapshot.get("bool_keys")) {
                map.insert(flag.clone(), json!(truthy(builtin.get(&flag))));
            }
        } else {
            let families = snapshot
                .get("family_sheet")
                .and_then(Value::as_object)
                .ok_or("The profile snapshot has no family list.")?;
            let family = overlay.get("family").and_then(Value::as_str).unwrap_or("");
            let family = if families.contains_key(family) {
                family.to_string()
            } else {
                let sheet = text(map.get("sheet"));
                snapshot
                    .get("family_for_sheet")
                    .and_then(|rows| rows.get(&sheet))
                    .and_then(Value::as_str)
                    .unwrap_or("blank")
                    .to_string()
            };
            map.insert("family".into(), json!(family));
        }
        let authored = snapshot
            .get("authored_families")
            .and_then(Value::as_object)
            .and_then(|rows| rows.get(&text(map.get("family"))))
            .and_then(Value::as_str)
            == Some(text(map.get("sheet")).as_str());
        if !truthy(map.get("engine")) && spec.is_none() && runtime_error.is_empty() && authored {
            map.insert("engine".into(), json!(true));
            map.insert("runtime_status".into(), json!("authored"));
        }
    }
    let mut merged = base;
    copy_lists(&mut merged, snapshot);
    let sheet = text(merged.get("sheet"));
    let overlay_book = overlay.get("book");
    let rules = merge_rules(snapshot, &sheet, overlay.get("rules"))?;
    let rules = sync_authored_rules(&sheet, rules, overlay_book, snapshot);
    merged
        .as_object_mut()
        .ok_or("The merged profile is not an object.")?
        .insert("rules".into(), rules.clone());
    apply_rule_attributes(&mut merged, overlay, &rules);
    apply_rule_labels(&mut merged, overlay, &rules);
    attach_procedures(&mut merged, overlay)?;
    let layout = normalize_layout(&merged, overlay.get("layout"), snapshot)?;
    merged
        .as_object_mut()
        .unwrap()
        .insert("layout".into(), layout);
    apply_rail(&mut merged, overlay);
    apply_journal(&mut merged, overlay, snapshot);
    let family = text(merged.get("family"));
    let mut help = snapshot
        .get("helps")
        .and_then(|rows| rows.get(&family).or_else(|| rows.get("blank")))
        .cloned()
        .unwrap_or_else(|| json!({"play": [], "run": []}));
    let book = compose_book(snapshot, &family, &sheet, protocol, overlay_book)?;
    let chapter_order = chapter_order(&book, overlay.get("chapter_order"), snapshot);
    help_from_book(&mut help, &book);
    {
        let map = merged.as_object_mut().unwrap();
        map.insert("book".into(), book.clone());
        map.insert("chapter_order".into(), json!(chapter_order));
        map.insert("help".into(), help);
    }
    if let Some(groups) = overlay.get("ruling_sections").and_then(Value::as_array) {
        if !groups.is_empty() {
            merged
                .as_object_mut()
                .unwrap()
                .insert("ruling_sections".into(), json!(groups));
        }
    }
    attach_procedures(&mut merged, overlay)?;
    if let Some(history) = overlay.get("procedures_history").and_then(Value::as_array) {
        merged
            .as_object_mut()
            .unwrap()
            .insert("procedures_history".into(), json!(history));
    }
    stamp_procedure_origin(&mut merged, overlay);
    if overlay.get("procedures").is_some_and(Value::is_object) && !truthy(merged.get("engine")) {
        let map = merged.as_object_mut().unwrap();
        map.insert("engine".into(), json!(true));
        map.insert("runtime_status".into(), json!("procedures"));
    }
    let layout = normalize_layout(&merged, overlay.get("layout"), snapshot)?;
    merged
        .as_object_mut()
        .unwrap()
        .insert("layout".into(), layout);
    let catalogue = catalogue_for(&merged);
    merged
        .as_object_mut()
        .unwrap()
        .insert("mechanic_catalogue".into(), catalogue);
    let plan = plan_for(&book);
    merged
        .as_object_mut()
        .unwrap()
        .insert("book_plan".into(), plan);
    let rev = revision(&merged);
    merged
        .as_object_mut()
        .unwrap()
        .insert("revision".into(), json!(rev));
    Ok(merged)
}

fn finish_custom_base(
    base: &mut Value,
    id: &str,
    overlay: &Value,
    snapshot: &Value,
) -> Result<(), String> {
    let map = base
        .as_object_mut()
        .ok_or("The custom base is not an object.")?;
    map.insert("notes".into(), json!(text(map.get("notes"))));
    map.insert("voice".into(), json!(text(map.get("voice"))));
    map.insert("art".into(), json!(cover_art(map.get("art"))));
    map.insert("credit".into(), normalize_credit(map.get("credit"), ""));
    map.insert("wait".into(), wait_map(map.get("wait"), snapshot));
    let kit = if overlay.get("kit").is_some() {
        fold_catalog_kit(
            id,
            overlay.get("kit").cloned().unwrap_or_else(|| json!({})),
            snapshot,
        )
    } else {
        snapshot
            .get("empty_kit")
            .cloned()
            .unwrap_or_else(|| json!({}))
    };
    map.insert("kit".into(), fill_kit_checks(kit));
    if overlay.get("world").is_some() {
        map.insert(
            "world".into(),
            normalize_world(overlay.get("world"), snapshot),
        );
    } else {
        map.insert(
            "world".into(),
            snapshot
                .get("normalized_world")
                .cloned()
                .unwrap_or_else(|| normalize_world(map.get("world"), snapshot)),
        );
    }
    Ok(())
}

fn apply_overlay(base: &mut Value, overlay: &Value, snapshot: &Value) -> Result<(), String> {
    let sheets = string_set(snapshot.get("sheets"));
    let flags = string_list(snapshot.get("bool_keys"));
    let map = base
        .as_object_mut()
        .ok_or("The built-in base is not an object.")?;
    if let Some(name) = overlay.get("name").and_then(Value::as_str) {
        if !name.is_empty() {
            map.insert("name".into(), json!(clip(name, 80)));
        }
    }
    if let Some(sheet) = overlay.get("sheet").and_then(Value::as_str) {
        if sheets.contains(sheet) {
            map.insert("sheet".into(), json!(sheet));
        }
    }
    for flag in flags {
        if overlay.get(&flag).is_some() {
            map.insert(flag.clone(), json!(truthy(overlay.get(&flag))));
        }
    }
    if let Some(rows) = overlay.get("attributes").and_then(Value::as_array) {
        let attributes: Vec<String> = rows
            .iter()
            .map(|row| {
                clip(row.as_str().unwrap_or(&row.to_string()), 24)
                    .trim()
                    .to_string()
            })
            .filter(|row| !row.is_empty())
            .take(12)
            .collect();
        map.insert("attributes".into(), json!(attributes));
    }
    if let Some(labels) = overlay.get("labels").and_then(Value::as_object) {
        let mut current = map
            .get("labels")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (label, text) in labels {
            let name = clip(label.trim(), 32);
            if !name.is_empty() {
                current.insert(name, json!(clip(&value_text(text), 80)));
            }
        }
        map.insert("labels".into(), Value::Object(current));
    }
    if let Some(notes) = overlay.get("notes").and_then(Value::as_str) {
        map.insert("notes".into(), json!(clip(notes, 500)));
    }
    if let Some(voice) = overlay.get("voice").and_then(Value::as_str) {
        map.insert("voice".into(), json!(clip(voice, 2000)));
    }
    if overlay.get("art").and_then(Value::as_str).is_some() {
        map.insert("art".into(), json!(cover_art(overlay.get("art"))));
    }
    if let Some(from) = overlay.get("forked_from").and_then(Value::as_str) {
        if !from.is_empty() {
            map.insert("forked_from".into(), json!(clip(from, 80)));
        }
    }
    if let Some(rows) = overlay.get("characters").and_then(Value::as_array) {
        let characters: Vec<Value> = rows.iter().filter(|row| row.is_object()).cloned().collect();
        map.insert("characters".into(), json!(characters));
    }
    if overlay.get("character").is_some_and(Value::is_object) {
        map.insert(
            "character".into(),
            overlay.get("character").cloned().unwrap(),
        );
    }
    if overlay.get("credit").is_some() {
        map.insert(
            "credit".into(),
            normalize_credit(overlay.get("credit"), "Enedi"),
        );
    }
    if let Some(wait) = overlay.get("wait").and_then(Value::as_object) {
        let mut current = map
            .get("wait")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for (key, value) in wait {
            current.insert(key.clone(), value.clone());
        }
        map.insert(
            "wait".into(),
            wait_map(Some(&Value::Object(current)), snapshot),
        );
    }
    if overlay.get("kit").is_some() {
        map.insert(
            "kit".into(),
            overlay.get("kit").cloned().unwrap_or(json!({})),
        );
    }
    if overlay.get("world").is_some() {
        map.insert(
            "world".into(),
            overlay.get("world").cloned().unwrap_or(json!({})),
        );
    }
    Ok(())
}

fn finish_base(
    base: &mut Value,
    id: &str,
    overlay: &Value,
    snapshot: &Value,
) -> Result<(), String> {
    let shipped_kit = snapshot
        .get("profiles")
        .and_then(|rows| rows.get(id))
        .and_then(|profile| profile.get("kit"))
        .cloned();
    let shipped_world = snapshot
        .get("profiles")
        .and_then(|rows| rows.get(id))
        .and_then(|profile| profile.get("world"))
        .cloned();
    let map = base
        .as_object_mut()
        .ok_or("The built-in base is not an object.")?;
    map.insert("notes".into(), json!(text(map.get("notes"))));
    map.insert("voice".into(), json!(text(map.get("voice"))));
    map.insert("art".into(), json!(cover_art(map.get("art"))));
    map.insert("credit".into(), normalize_credit(map.get("credit"), ""));
    map.insert("wait".into(), wait_map(map.get("wait"), snapshot));
    let kit = if overlay.get("kit").is_some() {
        fold_catalog_kit(
            id,
            overlay.get("kit").cloned().unwrap_or(json!({})),
            snapshot,
        )
    } else {
        shipped_kit.unwrap_or_else(|| json!({}))
    };
    map.insert("kit".into(), kit);
    let world_src = if overlay.get("world").is_some() {
        overlay.get("world").cloned()
    } else if map.get("world").is_some() {
        map.get("world").cloned()
    } else {
        overlay.get("world").cloned()
    };
    let world = if overlay.get("world").is_some() {
        normalize_world(world_src.as_ref(), snapshot)
    } else {
        shipped_world.unwrap_or_else(|| normalize_world(world_src.as_ref(), snapshot))
    };
    map.insert("world".into(), world);
    map.insert("engine".into(), json!(true));
    map.insert("runtime_status".into(), json!("builtin"));
    Ok(())
}

fn copy_lists(merged: &mut Value, snapshot: &Value) {
    let sheet = text(merged.get("sheet"));
    let attributes = merged
        .get("attributes")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let labels = merged.get("labels").cloned().unwrap_or_else(|| json!({}));
    let wait = merged.get("wait").cloned().unwrap_or_else(|| json!({}));
    let kit = apply_engine_sheet(
        merged.get("kit").cloned().unwrap_or_else(|| json!({})),
        &sheet,
        snapshot,
    );
    let world = merged.get("world").cloned().unwrap_or_else(|| json!({}));
    if let Some(map) = merged.as_object_mut() {
        map.insert("attributes".into(), attributes);
        map.insert("labels".into(), labels);
        map.insert("wait".into(), wait);
        map.insert("kit".into(), kit);
        map.insert("world".into(), world);
    }
}

fn apply_rule_attributes(merged: &mut Value, overlay: &Value, rules: &Value) {
    let overlay_attrs = overlay.get("attributes").and_then(Value::as_array);
    let tuned = rules
        .get("attributes")
        .or_else(|| rules.get("abilities"))
        .and_then(Value::as_array);
    if let (Some(tuned), None) = (tuned, overlay_attrs) {
        merged
            .as_object_mut()
            .unwrap()
            .insert("attributes".into(), json!(tuned));
    }
    if let Some(posted) = overlay.get("rules").and_then(Value::as_object) {
        if posted.get("attributes").and_then(Value::as_array).is_some() {
            if let Some(rows) = rules.get("attributes") {
                merged
                    .as_object_mut()
                    .unwrap()
                    .insert("attributes".into(), rows.clone());
            }
        } else if posted.get("abilities").and_then(Value::as_array).is_some() {
            if let Some(rows) = rules.get("abilities") {
                merged
                    .as_object_mut()
                    .unwrap()
                    .insert("attributes".into(), rows.clone());
            }
        }
    }
}

fn apply_rule_labels(merged: &mut Value, overlay: &Value, rules: &Value) {
    let Some(posted) = overlay
        .get("rules")
        .and_then(|rules| rules.get("labels"))
        .and_then(Value::as_object)
    else {
        return;
    };
    if posted.is_empty() && overlay.get("rules").is_none() {
        return;
    }
    let mut labels = merged
        .get("labels")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(rule_labels) = rules.get("labels").and_then(Value::as_object) {
        for (key, value) in rule_labels {
            labels.insert(key.clone(), value.clone());
        }
    }
    merged
        .as_object_mut()
        .unwrap()
        .insert("labels".into(), Value::Object(labels));
}

fn attach_procedures(merged: &mut Value, overlay: &Value) -> Result<(), String> {
    if overlay.get("procedures").is_some_and(Value::is_object) {
        let document = overlay.get("procedures").cloned().unwrap();
        merged
            .as_object_mut()
            .unwrap()
            .insert("procedures".into(), document);
        return Ok(());
    }
    if let Some(procedures) = crate::procedure_sets::for_profile(merged) {
        merged
            .as_object_mut()
            .unwrap()
            .insert("procedures".into(), procedures);
        return Ok(());
    }
    merged.as_object_mut().unwrap().remove("procedures");
    Ok(())
}

fn stamp_procedure_origin(merged: &mut Value, overlay: &Value) {
    let stored = overlay.get("procedures").is_some_and(Value::is_object);
    let document = merged.get("procedures").cloned();
    let map = merged.as_object_mut().unwrap();
    if stored {
        if let Some(document) = document.as_ref().filter(|row| row.is_object()) {
            let rev = text(document.get("revision"));
            map.insert(
                "procedures_origin".into(),
                json!(if rev.starts_with("book-plan") {
                    "book"
                } else {
                    "authored"
                }),
            );
            map.insert("procedures_revision".into(), json!(rev));
            return;
        }
    }
    if let Some(document) = document.as_ref().filter(|row| row.is_object()) {
        map.insert("procedures_origin".into(), json!("generated"));
        map.insert(
            "procedures_revision".into(),
            json!(text(document.get("revision"))),
        );
    } else {
        map.insert("procedures_origin".into(), json!("none"));
        map.insert("procedures_revision".into(), json!(""));
    }
}

fn catalogue_for(merged: &Value) -> Value {
    crate::procedure_sets::mechanic_catalogue(merged)
}

fn plan_for(book: &Value) -> Value {
    crate::book_plan::compile(book)
}

fn merge_rules(snapshot: &Value, sheet: &str, posted: Option<&Value>) -> Result<Value, String> {
    let defaults = snapshot
        .get("defaults")
        .and_then(Value::as_object)
        .ok_or("The profile snapshot has no rule defaults.")?;
    let sample = defaults
        .get(sheet)
        .or_else(|| defaults.values().next())
        .cloned()
        .ok_or("The profile snapshot has no rule defaults.")?;
    let mut base = sample;
    let Some(posted) = posted.and_then(Value::as_object) else {
        return Ok(base);
    };
    if let Some(map) = base.as_object_mut() {
        let keys: Vec<String> = map.keys().cloned().collect();
        for key in keys {
            if let Some(value) = posted.get(&key) {
                let sample = map.get(&key).cloned().unwrap_or(Value::Null);
                map.insert(key.clone(), coerce(&sample, value));
            }
        }
        if map.get("verb_phase").is_some_and(Value::is_object) {
            let mut phases = snapshot_verb_phase(defaults);
            if let Some(posted_phase) = map.get("verb_phase") {
                if let Some(normalized) = normalize_verb_phase(posted_phase) {
                    for (key, value) in normalized {
                        phases.insert(key, value);
                    }
                }
            }
            map.insert("verb_phase".into(), Value::Object(phases));
        }
        if let Some(count) = map.get("reactions_per_round").and_then(Value::as_i64) {
            map.insert("reactions_per_round".into(), json!(count.clamp(1, 9)));
        }
    }
    if sheet == "written" {
        if let Some(map) = base.as_object_mut() {
            for (key, value) in posted {
                if !map.contains_key(key) && author_value(value) {
                    map.insert(key.clone(), value.clone());
                }
            }
        }
    }
    Ok(base)
}

fn snapshot_verb_phase(defaults: &Map<String, Value>) -> Map<String, Value> {
    defaults
        .values()
        .find_map(|sheet| sheet.get("verb_phase").and_then(Value::as_object).cloned())
        .unwrap_or_default()
}

fn normalize_verb_phase(table: &Value) -> Option<Map<String, Value>> {
    let rows = table.as_object()?;
    let mut out = Map::new();
    for (key, value) in rows {
        let mut verb = key.trim().to_string();
        verb = match verb.as_str() {
            "study" => "study_mark".into(),
            "recall" => "recall_mark".into(),
            "resolve" => "resolve_pending".into(),
            _ => verb,
        };
        let phase = value_text(value).trim().to_ascii_lowercase();
        if !verb.is_empty() && matches!(phase.as_str(), "combat" | "noncombat" | "either") {
            out.insert(verb, json!(phase));
        }
    }
    Some(out)
}

fn coerce(sample: &Value, value: &Value) -> Value {
    match sample {
        Value::Bool(_) => json!(truthy(Some(value))),
        Value::Number(number) if number.is_i64() || number.is_u64() => {
            json!(as_int(value).unwrap_or_else(|| number.as_i64().unwrap_or(0)))
        }
        Value::Number(_) => json!(value
            .as_f64()
            .or_else(|| as_int(value).map(|n| n as f64))
            .unwrap_or(0.0)),
        Value::String(_) => json!(clip(&value_text(value), 80)),
        Value::Array(rows) if rows.first().is_some_and(Value::is_array) => {
            let mut kept = Vec::new();
            if let Some(posted) = value.as_array() {
                for row in posted {
                    let Some(cells) = row.as_array() else {
                        continue;
                    };
                    if cells.len() < 4 {
                        continue;
                    }
                    let (Some(a), Some(b), Some(d)) =
                        (as_int(&cells[0]), as_int(&cells[1]), as_int(&cells[3]))
                    else {
                        continue;
                    };
                    kept.push(json!([a, b, clip(&value_text(&cells[2]), 24), d]));
                }
            }
            if kept.is_empty() {
                sample.clone()
            } else {
                json!(kept)
            }
        }
        Value::Array(_) => {
            let Some(posted) = value.as_array() else {
                return sample.clone();
            };
            let kept: Vec<String> = posted
                .iter()
                .map(|item| clip(value_text(item).trim(), 40))
                .filter(|item| !item.is_empty())
                .take(64)
                .collect();
            if kept.is_empty() {
                sample.clone()
            } else {
                json!(kept)
            }
        }
        Value::Object(sample_map) => {
            let Some(posted) = value.as_object() else {
                return sample.clone();
            };
            if sample_map.values().next().is_some_and(Value::is_object) {
                let template = sample_map
                    .values()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let mut out = sample_map.clone();
                for (key, item) in posted {
                    let name = clip(key.trim(), 32);
                    let Some(item) = item.as_object() else {
                        continue;
                    };
                    if name.is_empty() {
                        continue;
                    }
                    let mut row = out.get(&name).cloned().unwrap_or_else(|| template.clone());
                    if let Some(row_map) = row.as_object_mut() {
                        for (field, raw) in item {
                            let field_name = clip(field.trim(), 32);
                            if field_name.is_empty() {
                                continue;
                            }
                            if let Some(sample_field) = row_map.get(&field_name).cloned() {
                                row_map.insert(field_name, coerce(&sample_field, raw));
                            } else if raw.is_string() || raw.is_number() || raw.is_boolean() {
                                row_map.insert(
                                    field_name,
                                    if raw.is_string() {
                                        json!(clip(&value_text(raw), 80))
                                    } else {
                                        raw.clone()
                                    },
                                );
                            }
                        }
                    }
                    out.insert(name, row);
                }
                return Value::Object(out);
            }
            let mut out = Map::new();
            let sample_int = sample_map
                .values()
                .next()
                .is_some_and(|value| value.as_i64().is_some());
            for (key, item) in posted {
                let name = clip(key.trim(), 32);
                if name.is_empty() {
                    continue;
                }
                let expect_int = sample_map
                    .get(&name)
                    .map(|value| value.as_i64().is_some())
                    .unwrap_or(sample_int);
                if expect_int {
                    if let Some(number) = as_int(item) {
                        out.insert(name, json!(number));
                    }
                } else {
                    out.insert(name, json!(clip(&value_text(item), 80)));
                }
            }
            if out.is_empty() {
                sample.clone()
            } else {
                Value::Object(out)
            }
        }
        _ => sample.clone(),
    }
}

fn author_value(value: &Value) -> bool {
    match value {
        Value::Bool(_) => true,
        Value::Number(number) => number.is_i64() || number.is_u64(),
        Value::Array(rows) => rows.iter().all(Value::is_string),
        Value::String(text) => {
            let mut parts = text.split('d');
            matches!(
                (parts.next(), parts.next(), parts.next()),
                (Some(count), Some(sides), None)
                    if count.chars().all(|ch| ch.is_ascii_digit())
                        && sides.chars().all(|ch| ch.is_ascii_digit())
                        && count.parse::<i64>().unwrap_or(0) >= 1
                        && sides.parse::<i64>().unwrap_or(0) >= 2
            )
        }
        Value::Object(map) => {
            !map.is_empty()
                && map
                    .values()
                    .all(|item| item.as_i64().is_some() || item.as_u64().is_some())
        }
        _ => false,
    }
}

fn sync_authored_rules(
    sheet: &str,
    mut rules: Value,
    book: Option<&Value>,
    snapshot: &Value,
) -> Value {
    if sheet != "pool" {
        return rules;
    }
    let names = stats_names(book, snapshot);
    let empty = rules
        .get("attributes")
        .and_then(Value::as_array)
        .is_none_or(|rows| rows.is_empty());
    if !names.is_empty() && empty {
        if let Some(map) = rules.as_object_mut() {
            map.insert("attributes".into(), json!(names));
        }
    }
    rules
}

fn stats_names(book: Option<&Value>, snapshot: &Value) -> Vec<String> {
    let Some(book) = book.and_then(Value::as_object) else {
        return Vec::new();
    };
    for chapter in string_list(snapshot.get("chapter_ids")) {
        let Some(rows) = book.get(&chapter).and_then(Value::as_array) else {
            continue;
        };
        for entry in rows {
            if entry.get("kind").and_then(Value::as_str) != Some("stats") {
                continue;
            }
            let names: Vec<String> = entry
                .get("names")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|name| clip(value_text(name).trim(), 24))
                .filter(|name| !name.is_empty())
                .take(12)
                .collect();
            if !names.is_empty() {
                return names;
            }
        }
    }
    Vec::new()
}

fn compose_book(
    snapshot: &Value,
    family: &str,
    sheet: &str,
    engine: bool,
    stored: Option<&Value>,
) -> Result<Value, String> {
    let templates = snapshot
        .get("templates")
        .ok_or("The family book template is missing from the profile snapshot.")?;
    let template = templates
        .get(format!("{family}:{sheet}:{}", if engine { 1 } else { 0 }))
        .or_else(|| templates.get(format!("{family}:{sheet}:1")))
        .cloned()
        .ok_or("The family book template is missing from the profile snapshot.")?;
    let chapters = string_list(snapshot.get("chapter_ids"));
    let mut known = HashMap::new();
    let mut fixed = HashMap::new();
    if let Some(map) = template.as_object() {
        for chapter in &chapters {
            for entry in map
                .get(chapter)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let id = text(entry.get("id"));
                known.insert(id.clone(), entry.clone());
                let bound = entry.get("kind").and_then(Value::as_str) == Some("bound");
                let runs = truthy(entry.get("runs"));
                if bound || (engine && runs) {
                    fixed.insert(id, chapter.clone());
                }
            }
        }
    }
    let mut book = if stored.and_then(Value::as_object).is_none() {
        template
    } else {
        let stored = stored.unwrap();
        let mut book = Map::new();
        for chapter in &chapters {
            book.insert(chapter.clone(), json!([]));
        }
        let mut seen = HashSet::new();
        let mut fresh = 0;
        for chapter in &chapters {
            let given = stored
                .get(chapter)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for raw in given.into_iter().take(60) {
                let Some(raw) = raw.as_object() else { continue };
                let refer = text(raw.get("ref").or_else(|| raw.get("id")));
                if fixed.contains_key(&refer) || raw.contains_key("ref") {
                    if let Some(entry) = known.get(&refer) {
                        if seen.insert(refer) {
                            book.get_mut(chapter)
                                .and_then(Value::as_array_mut)
                                .unwrap()
                                .push(entry.clone());
                        }
                    }
                    continue;
                }
                let Some(mut entry) = clean_entry(&Value::Object(raw.clone())) else {
                    continue;
                };
                let mut id = text(entry.get("id"));
                while !entry_id_ok(&id) || seen.contains(&id) || fixed.contains_key(&id) {
                    fresh += 1;
                    id = format!("e-{fresh}");
                    entry
                        .as_object_mut()
                        .unwrap()
                        .insert("id".into(), json!(id.clone()));
                }
                seen.insert(id);
                book.get_mut(chapter)
                    .and_then(Value::as_array_mut)
                    .unwrap()
                    .push(entry);
            }
        }
        for (entry_id, chapter) in &fixed {
            if !seen.contains(entry_id) {
                if let Some(entry) = known.get(entry_id) {
                    book.get_mut(chapter)
                        .and_then(Value::as_array_mut)
                        .unwrap()
                        .push(entry.clone());
                }
            }
        }
        Value::Object(book)
    };
    let catalog = snapshot.get("catalog").and_then(Value::as_array);
    if let Some(map) = book.as_object_mut() {
        for entries in map.values_mut() {
            let Some(rows) = entries.as_array_mut() else {
                continue;
            };
            for entry in rows {
                let id = text(entry.get("id"));
                let locked = fixed.contains_key(&id);
                let kind = text(entry.get("kind"));
                if let Some(row) = entry.as_object_mut() {
                    row.insert("locked".into(), json!(locked));
                    if kind == "bound" {
                        let section = text(row.get("section"));
                        let found = catalog.and_then(|rows| {
                            rows.iter().find(|item| {
                                item.get("id").and_then(Value::as_str) == Some(&section)
                            })
                        });
                        if let Some(found) = found {
                            row.insert("title".into(), json!(text(found.get("title"))));
                            let runs = engine
                                && found.get("runs").and_then(Value::as_bool).unwrap_or(true);
                            row.insert("runs".into(), json!(runs));
                        } else {
                            row.insert("runs".into(), json!(engine && locked));
                        }
                    } else {
                        row.insert("runs".into(), json!(engine && locked));
                    }
                }
            }
        }
        let family_help = snapshot
            .get("helps")
            .and_then(|rows| rows.get(family).or_else(|| rows.get("blank")));
        for chapter in ["play", "run"] {
            let empty = map
                .get(chapter)
                .and_then(Value::as_array)
                .is_none_or(|rows| rows.is_empty());
            if empty {
                if let Some(rows) = family_help
                    .and_then(|help| help.get(chapter))
                    .and_then(Value::as_array)
                {
                    let filled: Vec<Value> = rows
                        .iter()
                        .map(|entry| {
                            let mut row = entry.clone();
                            if let Some(map) = row.as_object_mut() {
                                map.insert("locked".into(), json!(false));
                                map.insert("runs".into(), json!(false));
                            }
                            row
                        })
                        .collect();
                    map.insert(chapter.into(), json!(filled));
                }
            }
        }
    }
    Ok(book)
}

fn clean_entry(raw: &Value) -> Option<Value> {
    let kind = raw.get("kind").and_then(Value::as_str)?;
    if kind == "bound" {
        let section = line(raw.get("section").or_else(|| raw.get("id")), 40);
        if section.is_empty() {
            return None;
        }
        return Some(json!({
            "id": raw.get("id").and_then(Value::as_str).unwrap_or(&section),
            "kind": "bound",
            "title": line(raw.get("title"), 80),
            "text": prose(raw.get("text"), 2000),
            "section": section,
        }));
    }
    if !matches!(
        kind,
        "rule" | "resolution" | "stats" | "track" | "clock" | "card" | "table"
    ) {
        return None;
    }
    let mut entry = json!({
        "id": text(raw.get("id")),
        "kind": kind,
        "title": line(raw.get("title"), 80),
        "text": prose(raw.get("text"), 2000),
    });
    let map = entry.as_object_mut().unwrap();
    match kind {
        "rule" => {
            if raw.get("procedure").is_some_and(Value::is_object) {
                map.insert(
                    "procedure".into(),
                    clean_procedure(raw.get("procedure").unwrap()),
                );
                if let Some(zones) = raw.get("zones").and_then(Value::as_array) {
                    map.insert(
                        "zones".into(),
                        json!(zones.iter().take(64).cloned().collect::<Vec<_>>()),
                    );
                }
            }
            if raw.get("adjudication").is_some_and(Value::is_object) {
                map.insert(
                    "adjudication".into(),
                    json!({
                        "resolution": line(raw.get("adjudication").and_then(|row| row.get("resolution")), 64),
                        "action": line(raw.get("adjudication").and_then(|row| row.get("action")), 64),
                    }),
                );
            }
        }
        "resolution" => {
            let shape = raw.get("shape").and_then(Value::as_str).unwrap_or("over");
            map.insert("shape".into(), json!(shape));
            if let Some(dice) = raw.get("dice") {
                if dice.is_object() {
                    map.insert("dice".into(), clean_dice(dice));
                } else {
                    map.insert("dice".into(), json!(line(Some(dice), 60)));
                }
            } else {
                map.insert("dice".into(), json!(""));
            }
            map.insert("job".into(), json!(line(raw.get("job"), 80)));
        }
        "stats" => {
            map.insert("rating".into(), json!(line(raw.get("rating"), 40)));
            let names: Vec<String> = raw
                .get("names")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|name| line(Some(name), 32))
                .filter(|name| !name.is_empty())
                .take(40)
                .collect();
            map.insert("names".into(), json!(names));
        }
        "track" => {
            map.insert("size".into(), json!(count(raw.get("size"), 0, 40, 0)));
        }
        "clock" => {
            map.insert("size".into(), json!(count(raw.get("size"), 2, 24, 4)));
        }
        "card" => {
            map.insert("type".into(), json!(line(raw.get("type"), 24)));
            let plays: Vec<Value> = raw
                .get("plays")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|play| play.is_object())
                .take(12)
                .cloned()
                .collect();
            map.insert("plays".into(), json!(plays));
            map.insert("cure".into(), json!(prose(raw.get("cure"), 200)));
        }
        "table" => {
            map.insert("die".into(), json!(line(raw.get("die"), 24)));
            map.insert("when".into(), json!(line(raw.get("when"), 120)));
            map.insert("ailments".into(), json!(truthy(raw.get("ailments"))));
            if let Some(lookup) = raw.get("lookup").and_then(Value::as_str) {
                if !lookup.trim().is_empty() {
                    map.insert("lookup".into(), json!(line(Some(&json!(lookup)), 64)));
                }
            }
            let rows: Vec<Value> = raw
                .get("rows")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|row| row.is_object())
                .take(40)
                .map(clean_omen_row)
                .collect();
            map.insert("rows".into(), json!(rows));
        }
        _ => {}
    }
    Some(entry)
}

fn clean_omen_row(item: &Value) -> Value {
    let mut kept = json!({
        "band": line(item.get("band"), 24),
        "name": line(item.get("name"), 60),
        "to": item.get("to").and_then(Value::as_str).unwrap_or(""),
        "effect": prose(item.get("effect"), 300),
        "cure": prose(item.get("cure"), 200),
    });
    let map = kept.as_object_mut().unwrap();
    for (key, limit) in [("does", 80), ("tier", 24), ("result", 60)] {
        let value = line(item.get(key), limit);
        if !value.is_empty() {
            map.insert(key.into(), json!(value));
        }
    }
    let line_text = prose(item.get("line"), 300);
    if !line_text.is_empty() {
        map.insert("line".into(), json!(line_text));
    }
    if let Some(start) = item.get("min").and_then(as_int) {
        map.insert("min".into(), json!(start));
    }
    if let Some(end) = item.get("max").and_then(as_int) {
        map.insert("max".into(), json!(end));
    }
    if let Some(output) = item.get("output") {
        if let Some(text_value) = output.as_str() {
            if !text_value.trim().is_empty() {
                map.insert("output".into(), json!(line(Some(output), 64)));
            }
        } else if output.get("ref").is_some() {
            map.insert("output".into(), json!({"ref": line(output.get("ref"), 64)}));
        }
    }
    if let Some(cost) = item.get("cost").and_then(Value::as_object) {
        let mut spent = Map::new();
        for (key, value) in cost {
            let name = line(Some(&json!(key)), 24);
            if let Some(amount) = as_int(value) {
                if !name.is_empty() && amount > 0 {
                    spent.insert(name, json!(amount));
                }
            }
        }
        if !spent.is_empty() {
            map.insert("cost".into(), Value::Object(spent));
        }
    }
    kept
}

fn clean_procedure(raw: &Value) -> Value {
    let mut kept = Map::new();
    if let Some(steps) = raw.get("steps").and_then(Value::as_array) {
        kept.insert(
            "steps".into(),
            json!(steps
                .iter()
                .filter(|step| step.is_object())
                .take(32)
                .cloned()
                .collect::<Vec<_>>()),
        );
    }
    for key in ["inputs", "outputs", "cost", "reads"] {
        if let Some(rows) = raw.get(key).and_then(Value::as_array) {
            kept.insert(
                key.into(),
                json!(rows.iter().take(32).cloned().collect::<Vec<_>>()),
            );
        }
    }
    Value::Object(kept)
}

fn clean_dice(dice: &Value) -> Value {
    let mut kept = Map::new();
    if dice.get("die").is_some() {
        kept.insert(
            "die".into(),
            as_int(dice.get("die").unwrap())
                .map(|n| json!(n))
                .unwrap_or_else(|| json!(line(dice.get("die"), 24))),
        );
    }
    if dice.get("count").is_some() {
        kept.insert(
            "count".into(),
            as_int(dice.get("count").unwrap())
                .map(|n| json!(n))
                .unwrap_or_else(|| json!(line(dice.get("count"), 24))),
        );
    }
    Value::Object(kept)
}

fn chapter_order(book: &Value, order: Option<&Value>, snapshot: &Value) -> Vec<String> {
    let chapters = string_list(snapshot.get("chapter_ids"));
    let mut present = Vec::new();
    if let Some(rows) = order.and_then(Value::as_array) {
        for chapter in rows {
            let name = text(Some(chapter));
            if chapters.contains(&name) && !present.contains(&name) {
                present.push(name);
            }
        }
    }
    for chapter in chapters {
        let filled = book
            .get(&chapter)
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty());
        if filled && !present.contains(&chapter) {
            present.push(chapter);
        }
    }
    present
}

fn help_from_book(help: &mut Value, book: &Value) {
    for chapter in ["play", "run"] {
        let Some(rows) = book.get(chapter).and_then(Value::as_array) else {
            continue;
        };
        if rows.is_empty() {
            continue;
        }
        let kept: Vec<Value> = rows
            .iter()
            .filter(|entry| {
                entry.get("kind").and_then(Value::as_str) == Some("rule")
                    || !text(entry.get("text")).is_empty()
                    || !text(entry.get("title")).is_empty()
            })
            .map(|entry| {
                json!({
                    "id": text(entry.get("id")),
                    "kind": entry.get("kind").and_then(Value::as_str).unwrap_or("rule"),
                    "title": text(entry.get("title")),
                    "text": text(entry.get("text")),
                    "runs": truthy(entry.get("runs")),
                })
            })
            .collect();
        if let Some(map) = help.as_object_mut() {
            map.insert(chapter.into(), json!(kept));
        }
    }
}

fn normalize_layout(
    profile: &Value,
    posted: Option<&Value>,
    snapshot: &Value,
) -> Result<Value, String> {
    let zones = snapshot
        .get("zones")
        .and_then(Value::as_object)
        .ok_or("The profile snapshot has no layout zones.")?;
    let components = snapshot
        .get("components")
        .and_then(Value::as_array)
        .ok_or("The profile snapshot has no screen components.")?;
    let mut result = Map::new();
    for (face, zone_names) in zones {
        let mut face_map = Map::new();
        for zone in zone_ids(zone_names) {
            face_map.insert(zone, json!([]));
        }
        result.insert(face.clone(), Value::Object(face_map));
    }
    let catalog = component_catalog(profile, components, zones, snapshot);
    let raw = posted.and_then(Value::as_object);
    for (face, zone_names) in zones {
        let zone_list = zone_ids(zone_names);
        let allowed: HashMap<String, Value> = catalog
            .iter()
            .filter(|block| {
                block
                    .get("faces")
                    .and_then(|faces| faces.get(face))
                    .is_some()
            })
            .map(|block| {
                (
                    text(block.get("id")),
                    block.get("faces").unwrap().get(face).cloned().unwrap(),
                )
            })
            .collect();
        let mut seen = HashSet::new();
        let given = raw.and_then(|row| row.get(face)).and_then(Value::as_object);
        for zone in &zone_list {
            let items = given
                .and_then(|row| row.get(zone))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for item in items {
                let block_id = text(Some(&item));
                let Some(placement) = allowed.get(&block_id) else {
                    continue;
                };
                if !seen.insert(block_id.clone()) {
                    continue;
                }
                let dest = if face == "player"
                    && zone == "play"
                    && (block_id == "hands" || block_id == "journal")
                {
                    block_id.clone()
                } else {
                    zone.clone()
                };
                let zones_ok = placement
                    .get("zones")
                    .and_then(Value::as_array)
                    .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(&dest)));
                if !zones_ok {
                    seen.remove(&block_id);
                    continue;
                }
                result
                    .get_mut(face)
                    .and_then(Value::as_object_mut)
                    .and_then(|row| row.get_mut(&dest))
                    .and_then(Value::as_array_mut)
                    .unwrap()
                    .push(json!(block_id));
            }
        }
        for block in &catalog {
            let block_id = text(block.get("id"));
            let Some(placement) = allowed.get(&block_id) else {
                continue;
            };
            if seen.contains(&block_id) {
                continue;
            }
            if face == "player"
                && (block_id == "authored_resources" || block_id == "authored_actions")
            {
                let home = zone_list.iter().find(|zone| {
                    result
                        .get(face)
                        .and_then(|row| row.get(*zone))
                        .and_then(Value::as_array)
                        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some("actions")))
                });
                if let Some(home) = home {
                    let items = result
                        .get_mut(face)
                        .and_then(Value::as_object_mut)
                        .and_then(|row| row.get_mut(home))
                        .and_then(Value::as_array_mut)
                        .unwrap();
                    let anchor = if block_id == "authored_actions"
                        && items
                            .iter()
                            .any(|row| row.as_str() == Some("authored_resources"))
                    {
                        "authored_resources"
                    } else {
                        "actions"
                    };
                    if let Some(index) = items.iter().position(|row| row.as_str() == Some(anchor)) {
                        items.insert(index + 1, json!(block_id));
                        continue;
                    }
                }
            }
            let dest = text(placement.get("default_zone"));
            result
                .get_mut(face)
                .and_then(Value::as_object_mut)
                .and_then(|row| row.get_mut(&dest))
                .and_then(Value::as_array_mut)
                .unwrap()
                .push(json!(block_id));
        }
    }
    Ok(Value::Object(result))
}

fn component_catalog(
    profile: &Value,
    components: &[Value],
    zones: &Map<String, Value>,
    snapshot: &Value,
) -> Vec<Value> {
    components
        .iter()
        .filter(|component| component_available(profile, component.get("requires"), snapshot))
        .map(|component| {
            let mut faces = Map::new();
            if let Some(defaults) = component.get("defaults").and_then(Value::as_object) {
                for (face, home) in defaults {
                    let zone_list = zone_ids(zones.get(face).unwrap_or(&Value::Null));
                    let id = text(component.get("id"));
                    let allowed: Vec<String> = zone_list
                        .into_iter()
                        .filter(|zone| {
                            !(face == "player"
                                && ((*zone == "play" && (id == "hands" || id == "journal"))
                                    || (*zone == "hands" && !truthy(profile.get("hands")))))
                        })
                        .collect();
                    faces.insert(
                        face.clone(),
                        json!({"default_zone": home, "zones": allowed}),
                    );
                }
            }
            json!({
                "id": component.get("id"),
                "title": component.get("title"),
                "group": component.get("group"),
                "requires": component.get("requires"),
                "faces": faces,
            })
        })
        .collect()
}

fn component_available(profile: &Value, capability: Option<&Value>, snapshot: &Value) -> bool {
    let Some(capability) = capability.and_then(Value::as_str) else {
        return capability.is_none() || capability == Some(&Value::Null);
    };
    if capability == "authored" {
        let status = text(profile.get("runtime_status"));
        let protocol = snapshot
            .get("protocol_flag")
            .and_then(Value::as_str)
            .is_some_and(|flag| truthy(profile.get(flag)));
        return (status == "declarative" || status == "procedures") && !protocol;
    }
    let pool_capability = snapshot
        .get("pool_capability")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !pool_capability.is_empty() && capability == pool_capability {
        return profile.get("id").and_then(Value::as_str) == Some(capability)
            && truthy(profile.get("pool"));
    }
    truthy(profile.get(capability))
}

fn apply_rail(merged: &mut Value, overlay: &Value) {
    let mut rail = merged.get("rail").cloned().unwrap_or_else(|| {
        json!({"play": "Play", "you": "You", "pack": "Pack", "journal": "Journal", "hands": Value::Null})
    });
    if let Some(posted) = overlay.get("rail").and_then(Value::as_object) {
        if let Some(map) = rail.as_object_mut() {
            for (key, value) in posted {
                map.insert(
                    key.clone(),
                    if value.is_null() {
                        Value::Null
                    } else {
                        json!(value_text(value))
                    },
                );
            }
        }
    }
    let hands = truthy(merged.get("hands"));
    if let Some(map) = rail.as_object_mut() {
        if hands
            && map
                .get("hands")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
        {
            let label = merged
                .get("labels")
                .and_then(|labels| labels.get("hands"))
                .and_then(Value::as_str)
                .unwrap_or("Hands");
            map.insert("hands".into(), json!(label));
        }
        if !hands {
            map.insert("hands".into(), Value::Null);
        }
    }
    merged.as_object_mut().unwrap().insert("rail".into(), rail);
}

fn apply_journal(merged: &mut Value, overlay: &Value, snapshot: &Value) {
    let allowed = string_list(snapshot.get("journal"));
    let source = overlay
        .get("journal")
        .and_then(Value::as_array)
        .cloned()
        .or_else(|| merged.get("journal").and_then(Value::as_array).cloned())
        .unwrap_or_else(|| allowed.iter().map(|name| json!(name)).collect());
    let mut out = Vec::new();
    for part in source {
        let name = text(Some(&part));
        if allowed.contains(&name) && !out.contains(&name) {
            out.push(name);
        }
    }
    if out.is_empty() {
        out = vec!["scenario".into(), "help".into()];
    }
    merged
        .as_object_mut()
        .unwrap()
        .insert("journal".into(), json!(out));
}

fn fold_catalog_kit(id: &str, kit: Value, snapshot: &Value) -> Value {
    let Some(shipped) = snapshot.get("catalog_kits").and_then(|rows| rows.get(id)) else {
        return kit;
    };
    let mut out = kit;
    if let Some(map) = out.as_object_mut() {
        for kind in ["items", "npcs", "enemies", "puzzles", "tokens"] {
            let Some(rows) = shipped.get(kind).and_then(Value::as_object) else {
                continue;
            };
            let bucket = map.entry(kind.to_string()).or_insert_with(|| json!({}));
            if let Some(bucket) = bucket.as_object_mut() {
                for (tid, row) in rows {
                    bucket.entry(tid.clone()).or_insert_with(|| row.clone());
                }
            }
        }
        if let Some(faces) = shipped.get("faces").and_then(Value::as_object) {
            let bucket = map.entry("faces".to_string()).or_insert_with(|| json!({}));
            if let Some(bucket) = bucket.as_object_mut() {
                for (fid, face) in faces {
                    bucket.entry(fid.clone()).or_insert_with(|| face.clone());
                }
            }
        }
    }
    out
}

fn fill_kit_checks(kit: Value) -> Value {
    let Some(map) = kit.as_object() else {
        return kit;
    };
    let mut out = map.clone();
    for kind in ["items", "npcs", "enemies", "puzzles", "tokens"] {
        let Some(rows) = out.get(kind).and_then(Value::as_object) else {
            continue;
        };
        let mut next = Map::new();
        for (id, row) in rows {
            next.insert(id.clone(), fill_row_checks(row));
        }
        out.insert(kind.into(), Value::Object(next));
    }
    Value::Object(out)
}

fn fill_row_checks(row: &Value) -> Value {
    let Some(map) = row.as_object() else {
        return row.clone();
    };
    let mut out = map.clone();
    if let Some(abilities) = map.get("abilities").and_then(Value::as_array) {
        let filled: Vec<Value> = abilities
            .iter()
            .map(|ability| {
                let Some(ability_map) = ability.as_object() else {
                    return ability.clone();
                };
                let mut next = ability_map.clone();
                if let Some(check) = ability_map.get("check").and_then(Value::as_object) {
                    next.insert(
                        "check".into(),
                        json!({
                            "ability": clip(&text(check.get("ability")), 40),
                            "dc": as_int(check.get("dc").unwrap_or(&json!(10))).unwrap_or(10),
                            "partial": as_int(check.get("partial").unwrap_or(&json!(0))).unwrap_or(0),
                            "tag": clip(&text(check.get("tag")), 40),
                        }),
                    );
                }
                Value::Object(next)
            })
            .collect();
        out.insert("abilities".into(), json!(filled));
    }
    Value::Object(out)
}

fn apply_engine_sheet(kit: Value, sheet: &str, snapshot: &Value) -> Value {
    let Some(fields) = snapshot
        .get("sheet_kit_fields")
        .and_then(|rows| rows.get(sheet))
        .and_then(Value::as_object)
    else {
        return kit;
    };
    let Some(kinds) = kit.get("kinds").and_then(Value::as_array) else {
        return kit;
    };
    let mut next = Vec::new();
    for row in kinds {
        let Some(map) = row.as_object() else {
            next.push(row.clone());
            continue;
        };
        let id = text(map.get("id"));
        if let Some(list) = fields.get(&id) {
            let mut copied = map.clone();
            copied.insert("fields".into(), list.clone());
            next.push(Value::Object(copied));
        } else {
            next.push(row.clone());
        }
    }
    let mut out = kit;
    if let Some(map) = out.as_object_mut() {
        map.insert("kinds".into(), json!(next));
    }
    out
}

fn normalize_world(raw: Option<&Value>, snapshot: &Value) -> Value {
    let mut out = snapshot
        .get("empty_world")
        .cloned()
        .unwrap_or_else(|| json!({}));
    let Some(raw) = raw.and_then(Value::as_object) else {
        return out;
    };
    if let Some(climates) = raw.get("climates").and_then(Value::as_object) {
        if !climates.is_empty() {
            let mut next = Map::new();
            for (key, value) in climates {
                let kid = world_slug(key);
                if kid.is_empty() {
                    continue;
                }
                next.insert(kid.clone(), climate_row(&kid, value));
            }
            if !next.is_empty() {
                out.as_object_mut()
                    .unwrap()
                    .insert("climates".into(), Value::Object(next));
            }
        }
    }
    if let Some(map) = out.as_object_mut() {
        for key in [
            "surfaces",
            "statuses",
            "damage_tags",
            "unlock_triggers",
            "npc_line_keys",
            "trigger_kinds",
            "clock_types",
            "clock_ops",
            "places",
            "conditions",
            "clocks",
            "tables",
        ] {
            if let Some(value) = raw.get(key) {
                map.insert(key.into(), value.clone());
            }
        }
    }
    out
}

fn climate_row(key: &str, raw: &Value) -> Value {
    let row = raw.as_object();
    let mut out = json!({
        "label": clip(&text(row.and_then(|row| row.get("label")).or(Some(&json!(key)))), 40),
        "severity": row.and_then(|row| as_int(row.get("severity").unwrap_or(&json!(0)))).unwrap_or(0),
        "vision": row.and_then(|row| as_int(row.get("vision").unwrap_or(&json!(0)))).unwrap_or(0),
        "sanity": row.and_then(|row| as_int(row.get("sanity").unwrap_or(&json!(0)))).unwrap_or(0),
        "entry_heal": row.and_then(|row| as_int(row.get("entry_heal").unwrap_or(&json!(0)))).unwrap_or(0).max(0),
    });
    if truthy(raw.get("weather")) {
        out.as_object_mut()
            .unwrap()
            .insert("weather".into(), json!(true));
    }
    out
}

fn wait_map(pack: Option<&Value>, snapshot: &Value) -> Value {
    let mut out = snapshot
        .get("wait_plain")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let keys = string_set(snapshot.get("wait_keys"));
    if let Some(pack) = pack.and_then(Value::as_object) {
        for (key, text_value) in pack {
            let name = key.trim();
            let line = value_text(text_value).trim().to_string();
            if keys.contains(name) && !line.is_empty() {
                out.insert(name.to_string(), json!(clip(&line, 160)));
            }
        }
    }
    Value::Object(out)
}

fn normalize_credit(value: Option<&Value>, default_developer: &str) -> Value {
    if let Some(map) = value.and_then(Value::as_object) {
        return json!({
            "designer": clip(&text(map.get("designer")), 80),
            "author": clip(&text(map.get("author")), 80),
            "publisher": clip(&text(map.get("publisher")), 80),
            "developer": clip(&{
                let developer = text(map.get("developer"));
                if developer.is_empty() { default_developer.to_string() } else { developer }
            }, 80),
        });
    }
    let text_value = text(value);
    if text_value.is_empty() {
        return json!({
            "designer": "",
            "author": "",
            "publisher": "",
            "developer": default_developer,
        });
    }
    if let Some((left, right)) = text_value.split_once(" · ") {
        return json!({
            "designer": clip(left, 80),
            "author": "",
            "publisher": clip(right, 80),
            "developer": default_developer,
        });
    }
    json!({
        "designer": clip(&text_value, 80),
        "author": "",
        "publisher": "",
        "developer": default_developer,
    })
}

fn cover_art(value: Option<&Value>) -> String {
    let text = text(value);
    if text.is_empty() || text.len() > 240 || !text.contains('|') {
        return String::new();
    }
    let Some((owner, name)) = text.split_once('|') else {
        return String::new();
    };
    let owner = owner.trim();
    let name = name.trim();
    if owner.is_empty()
        || name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains('|')
    {
        return String::new();
    }
    format!("{owner}|{name}")
}

/// Project a merged profile into the book Studio already reads.
pub fn project_book(snapshot: &Value, profile: &Value) -> Result<Value, String> {
    let family = text(profile.get("family"));
    let id = text(profile.get("id"));
    let says = snapshot
        .get("says")
        .and_then(|rows| rows.get(&family))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| text(profile.get("voice")));
    let components = {
        let rows = snapshot
            .get("components")
            .and_then(Value::as_array)
            .ok_or("The profile snapshot has no screen components.")?;
        let zones = snapshot
            .get("zones")
            .and_then(Value::as_object)
            .ok_or("The profile snapshot has no layout zones.")?;
        component_catalog(profile, rows, zones, snapshot)
    };
    let forked = text(profile.get("forked_from"));
    let own_stored = snapshot_book(snapshot, &id);
    let stored = own_stored.or_else(|| snapshot_book(snapshot, &forked));
    let characters = profile
        .get("characters")
        .cloned()
        .unwrap_or_else(|| json!([]));
    let character = profile.get("character").cloned();
    let library =
        character_library_of(profile, own_stored, stored, &characters, character.as_ref());
    let mut mechanics = profile
        .get("rules")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if let Some(procedures) = profile.get("procedures").filter(|row| row.is_object()) {
        mechanics.insert("procedures".into(), procedures.clone());
    }
    if let Some(catalogue) = profile
        .get("mechanic_catalogue")
        .filter(|row| row.is_array())
    {
        mechanics.insert("catalogue".into(), catalogue.clone());
    }
    let builtins = snapshot
        .get("builtins")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(&id)));
    let stored_revision = text(profile.get("revision"));
    let book_revision = if stored_revision.is_empty() {
        revision(profile)
    } else {
        stored_revision
    };
    let mut book = json!({
        "id": id,
        "name": text(profile.get("name")),
        "family": family,
        "says": says,
        "art": text(profile.get("art")),
        "credit": profile.get("credit").cloned().unwrap_or_else(|| json!({})),
        "runs": truthy(profile.get("engine")),
        "built_in": builtins,
        "chapters": project_chapters(snapshot, profile)?,
        "screens": screens_of(snapshot, profile, &components)?,
        "component_catalog": components,
        "revision": book_revision,
        "flags": capability_flags(profile),
        "mechanics": mechanics,
        "wait_lines": profile.get("wait").cloned().unwrap_or_else(|| json!({})),
        "kernels": profile.get("kernels").cloned().unwrap_or(Value::Null),
        "runtime_status": text(profile.get("runtime_status")),
        "procedures_origin": text(profile.get("procedures_origin")),
        "procedures_revision": text(profile.get("procedures_revision")),
        "kit": profile.get("kit").cloned().unwrap_or_else(|| json!({})),
        "world": profile.get("world").cloned().unwrap_or_else(|| json!({})),
        "forked_from": text(profile.get("forked_from")),
        "characters": characters,
        "character_library": library,
        "presentation": snapshot.get("presentation").cloned().unwrap_or_else(|| json!([])),
    });
    let groups = ruling_groups(snapshot, profile);
    if let Some(map) = book.as_object_mut() {
        for (key, value) in groups {
            map.insert(key, value);
        }
        if let Some(character) = character
            .filter(|row| row.is_object() && row.as_object().is_some_and(|map| !map.is_empty()))
        {
            map.insert("character".into(), character);
        }
    }
    Ok(book)
}

fn project_chapters(snapshot: &Value, profile: &Value) -> Result<Value, String> {
    let family = text(profile.get("family"));
    let book = profile.get("book").cloned().unwrap_or_else(|| json!({}));
    let chapters = snapshot
        .get("chapters")
        .and_then(Value::as_array)
        .ok_or("The profile snapshot has no chapters.")?;
    let order = profile
        .get("chapter_order")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            chapters
                .iter()
                .filter(|chapter| {
                    book.get(text(chapter.get("id")))
                        .and_then(Value::as_array)
                        .is_some_and(|rows| !rows.is_empty())
                })
                .map(|chapter| json!(text(chapter.get("id"))))
                .collect()
        });
    let help = snapshot
        .get("helps")
        .and_then(|rows| rows.get(&family).or_else(|| rows.get("blank")));
    let mut out = Vec::new();
    for chapter_id in order {
        let id = text(Some(&chapter_id));
        let meta = chapters
            .iter()
            .find(|chapter| chapter.get("id").and_then(Value::as_str) == Some(&id))
            .cloned()
            .unwrap_or_else(|| json!({"id": id}));
        let required = help
            .and_then(|pack| pack.get(&id))
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty());
        let entries: Vec<Value> = book
            .get(&id)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(studio_entry)
            .collect();
        let mut row = meta;
        if let Some(map) = row.as_object_mut() {
            map.insert("required".into(), json!(required));
            map.insert("entries".into(), json!(entries));
        }
        out.push(row);
    }
    Ok(json!(out))
}

fn studio_entry(entry: &Value) -> Value {
    let mut row = entry.clone();
    if let Some(map) = row.as_object_mut() {
        map.entry("text".to_string()).or_insert_with(|| json!(""));
        if let Some(dice) = map.get("dice").cloned() {
            if dice.is_object() {
                if let Some(die) = dice.get("die") {
                    map.insert("die_sides".into(), json!(value_text(die)));
                }
                if let Some(count) = dice.get("count") {
                    map.insert("die_count".into(), json!(value_text(count)));
                }
                if dice.get("rating").is_some() && text(map.get("rating")).trim().is_empty() {
                    map.insert(
                        "rating".into(),
                        json!(value_text(dice.get("rating").unwrap())),
                    );
                }
                map.insert("dice".into(), json!(""));
            }
        }
        if let Some(target) = map.get("target").cloned() {
            if target.is_i64() || target.is_u64() {
                map.insert("target".into(), json!(target.to_string()));
            } else if target.is_object() {
                map.insert("target".into(), json!(text(target.get("ref"))));
            }
        }
        if let Some(bands) = map.get("bands").and_then(Value::as_array).cloned() {
            let shown: Vec<Value> = bands
                .iter()
                .filter(|band| band.is_object())
                .map(|band| {
                    json!({
                        "name": text(band.get("name")),
                        "min": band.get("min").map(value_text).unwrap_or_default(),
                        "max": band.get("max").map(value_text).unwrap_or_default(),
                        "consumer": text(band.get("consumer")),
                    })
                })
                .collect();
            map.insert("bands".into(), json!(shown));
        }
    }
    row
}

fn screens_of(snapshot: &Value, profile: &Value, catalog: &[Value]) -> Result<Value, String> {
    let layout = profile.get("layout").cloned().unwrap_or_else(|| json!({}));
    let rail = profile.get("rail").and_then(Value::as_object);
    let icons = profile.get("rail_icons").and_then(Value::as_object);
    let mut tabs = Vec::new();
    let mut seen = HashSet::new();
    for pair in snapshot
        .get("rail_order")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = text(pair.get(0));
        let fallback = text(pair.get(1));
        let label = rail.and_then(|row| row.get(&key));
        if label.is_some_and(|value| !value.is_null() && !value_text(value).is_empty()) {
            tabs.push(json!({
                "id": key,
                "label": value_text(label.unwrap()),
                "icon": icons.and_then(|row| row.get(&key)).map(value_text).unwrap_or_default(),
            }));
            seen.insert(key);
        } else if key != "hands" {
            tabs.push(json!({
                "id": key,
                "label": fallback,
                "icon": icons.and_then(|row| row.get(&key)).map(value_text).unwrap_or_default(),
            }));
            seen.insert(key);
        }
    }
    if let Some(rail) = rail {
        for (key, label) in rail {
            if seen.contains(key) || label.is_null() || value_text(label).is_empty() {
                continue;
            }
            tabs.push(json!({
                "id": key,
                "label": value_text(label),
                "icon": icons.and_then(|row| row.get(key)).map(value_text).unwrap_or_default(),
            }));
            seen.insert(key.clone());
        }
    }
    let zones = snapshot
        .get("zones")
        .and_then(Value::as_object)
        .ok_or("The profile snapshot has no layout zones.")?;
    let mut faces = Map::new();
    faces.insert("rail".into(), json!(tabs.clone()));
    for (face, zone_names) in zones {
        let mut titles = Map::new();
        if let Some(rows) = zone_names.as_array() {
            // snapshot zones are lists of ids; titles come from the shipped layout names
            for zone in rows {
                let id = text(Some(zone));
                titles.insert(id.clone(), json!(id));
            }
        } else if let Some(map) = zone_names.as_object() {
            for (id, title) in map {
                titles.insert(id.clone(), title.clone());
            }
        }
        faces.insert(face.clone(), screen_zones(&layout, face, &titles, catalog));
    }
    Ok(Value::Object(faces))
}

fn screen_zones(
    layout: &Value,
    face: &str,
    zones: &Map<String, Value>,
    catalog: &[Value],
) -> Value {
    let source = layout.get(face).and_then(Value::as_object);
    let available: HashMap<String, &Value> = catalog
        .iter()
        .filter(|row| row.get("faces").and_then(|faces| faces.get(face)).is_some())
        .map(|row| (text(row.get("id")), row))
        .collect();
    let mut out = Vec::new();
    for (zone, title) in zones {
        let blocks: Vec<Value> = source
            .and_then(|row| row.get(zone))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|block_id| {
                let id = text(Some(block_id));
                let row = available.get(&id)?;
                Some(json!({
                    "id": id,
                    "title": row.get("title"),
                    "group": row.get("group"),
                    "zones": row.get("faces").and_then(|faces| faces.get(face)).and_then(|face| face.get("zones")),
                }))
            })
            .collect();
        out.push(json!({"id": zone, "title": title, "blocks": blocks}));
    }
    json!(out)
}

fn capability_flags(profile: &Value) -> Value {
    let rules = profile.get("rules").and_then(Value::as_object);
    let mut flags = Map::new();
    for key in ["hands", "reactions", "improvised", "sanity", "conditions"] {
        flags.insert(key.into(), json!(truthy(profile.get(key))));
    }
    if let Some(rules) = rules {
        for key in ["reactions", "improvised", "sanity", "conditions"] {
            if rules.contains_key(key) {
                flags.insert(key.into(), json!(truthy(rules.get(key))));
            }
        }
        if rules.contains_key("hand_slots") {
            let slots = rules.get("hand_slots").and_then(as_int).unwrap_or(0);
            flags.insert("hands".into(), json!(slots > 0));
        }
    }
    Value::Object(flags)
}

fn ruling_groups(snapshot: &Value, profile: &Value) -> Map<String, Value> {
    let mut out = Map::new();
    if let Some(stored) = profile.get("ruling_sections").and_then(Value::as_array) {
        if !stored.is_empty() {
            out.insert("ruling_sections".into(), json!(stored));
            out.insert("ruling_custom".into(), json!(true));
            return out;
        }
    }
    let sheet = text(profile.get("sheet"));
    let catalog = snapshot
        .get("rules_catalog")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(&sheet).or_else(|| rows.values().next()))
        .cloned()
        .unwrap_or_else(|| json!([]));
    out.insert("ruling_sections".into(), catalog);
    out.insert("ruling_custom".into(), json!(false));
    out
}

/// Apply a Studio rules draft to a built-in profile and return the overlay to write.
/// The caller merges that overlay and projects the book. A change this save cannot
/// yet rebuild is an error, so the caller can keep the previous Python path.
pub fn save_builtin(
    snapshot: &Value,
    draft: &Value,
    current: &Value,
    overlay: Option<&Value>,
) -> Result<Value, String> {
    let id = text(current.get("id"));
    let builtins = snapshot
        .get("builtins")
        .and_then(Value::as_array)
        .ok_or("The profile snapshot has no built-in list.")?;
    let builtin = builtins.iter().any(|row| row.as_str() == Some(&id));
    let expected = text(draft.get("revision"));
    let current_revision = {
        let stored = text(current.get("revision"));
        if stored.is_empty() {
            if builtin {
                revision(current)
            } else {
                String::new()
            }
        } else {
            stored
        }
    };
    if expected != current_revision || (expected.is_empty() && builtin) {
        return Err(
            "This ruleset changed on disk. Reopen Studio to load the latest version.".into(),
        );
    }
    if truthy(draft.get("built_in")) && !truthy(draft.get("as_owner")) {
        return Err("Catalog rulesets are read-only. Make a copy to edit.".into());
    }
    let mut posted = current.clone();
    if let Some(name) = draft.get("name").and_then(Value::as_str) {
        let name = name.trim();
        if !name.is_empty() {
            posted
                .as_object_mut()
                .unwrap()
                .insert("name".into(), json!(clip(name, 80)));
        }
    }
    let baseline = current.get("book").cloned().unwrap_or_else(|| json!({}));
    let chapters = draft.get("chapters").cloned().unwrap_or_else(|| json!([]));
    let written = written_book(
        snapshot,
        &chapters,
        &baseline,
        overlay.is_none() && !builtin,
    )?;
    posted
        .as_object_mut()
        .unwrap()
        .insert("book".into(), written.clone());
    posted.as_object_mut().unwrap().insert(
        "chapter_order".into(),
        json!(written
            .as_object()
            .map(|map| map.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default()),
    );
    if let Some(screens) = draft.get("screens").and_then(Value::as_object) {
        let player = screens.get("player").and_then(Value::as_array);
        let gm = screens.get("gm").and_then(Value::as_array);
        if player.is_some_and(|rows| !rows.is_empty()) || gm.is_some_and(|rows| !rows.is_empty()) {
            let mut layout = Map::new();
            for face in ["player", "gm"] {
                let mut zones = Map::new();
                for zone in screens
                    .get(face)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let zone_id = text(zone.get("id"));
                    let blocks: Vec<Value> = zone
                        .get("blocks")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|block| json!(text(block.get("id"))))
                        .collect();
                    zones.insert(zone_id, json!(blocks));
                }
                layout.insert(face.into(), Value::Object(zones));
            }
            posted
                .as_object_mut()
                .unwrap()
                .insert("layout".into(), Value::Object(layout));
        }
        if let Some(rail) = screens.get("rail") {
            let tabs = rail
                .as_array()
                .ok_or("screens.rail must be a list of tabs.")?;
            let mut posted_rail = Map::new();
            let mut icons = Map::new();
            for tab in tabs {
                if !tab.is_object() {
                    return Err("Each rail tab must be an object.".into());
                }
                let tab_id = text(tab.get("id")).trim().to_string();
                let label = text(tab.get("label")).trim().to_string();
                if tab_id.is_empty() || label.is_empty() {
                    continue;
                }
                posted_rail.insert(tab_id.clone(), json!(label));
                let icon = text(tab.get("icon")).trim().to_string();
                if !icon.is_empty() {
                    icons.insert(tab_id, json!(icon));
                }
            }
            for pair in snapshot
                .get("rail_order")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let key = text(pair.get(0));
                posted_rail.entry(key).or_insert(Value::Null);
            }
            if let Some(current_rail) = current.get("rail").and_then(Value::as_object) {
                let known: Vec<String> = snapshot
                    .get("rail_order")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|pair| text(pair.get(0)))
                    .collect();
                for key in current_rail.keys() {
                    if !posted_rail.contains_key(key) && !known.contains(key) {
                        posted_rail.insert(key.clone(), Value::Null);
                    }
                }
            }
            posted
                .as_object_mut()
                .unwrap()
                .insert("rail".into(), Value::Object(posted_rail));
            posted
                .as_object_mut()
                .unwrap()
                .insert("rail_icons".into(), Value::Object(icons));
        }
    }
    if let Some(flags) = draft.get("flags").and_then(Value::as_object) {
        for key in ["hands", "reactions", "improvised", "sanity", "conditions"] {
            if flags.contains_key(key) {
                posted
                    .as_object_mut()
                    .unwrap()
                    .insert(key.into(), json!(truthy(flags.get(key))));
            }
        }
    }
    apply_draft_map(snapshot, &mut posted, current, draft, "mechanics", "rules")?;
    apply_draft_map(snapshot, &mut posted, current, draft, "wait_lines", "wait")?;
    if let Some(intent) = draft.get("procedures_intent").and_then(Value::as_str) {
        let intent = intent.trim();
        if !intent.is_empty() {
            if !matches!(intent, "keep" | "replace" | "clear") {
                return Err("A procedures intent is keep, replace, or clear.".into());
            }
            posted
                .as_object_mut()
                .unwrap()
                .insert("procedures_intent".into(), json!(intent));
        }
    }
    if draft.get("kernels").is_some() && !draft.get("kernels").unwrap().is_null() {
        if builtin {
            return Err("Built-in rulesets cannot replace their engine".into());
        }
        posted.as_object_mut().unwrap().insert(
            "kernels".into(),
            crate::kernel_check::validate(draft.get("kernels").unwrap())?,
        );
    } else if current.get("kernels").is_some_and(|row| !row.is_null()) {
        posted
            .as_object_mut()
            .unwrap()
            .insert("kernels".into(), current.get("kernels").cloned().unwrap());
    }
    let protocol_host = text(snapshot.get("protocol_host"));
    if posted
        .get("kernels")
        .is_some_and(|spec| text(spec.get("host")) == protocol_host)
    {
        let protocol_id = text(snapshot.get("protocol_id"));
        posted
            .as_object_mut()
            .unwrap()
            .insert("family".into(), json!(protocol_id.clone()));
        posted
            .as_object_mut()
            .unwrap()
            .insert("sheet".into(), json!(protocol_id));
    }
    let protocol = posted
        .get("kernels")
        .is_some_and(|spec| text(spec.get("host")) == text(snapshot.get("protocol_host")));
    if !builtin && !protocol {
        if let Some(family) = draft.get("family").and_then(Value::as_str) {
            if snapshot
                .get("family_sheet")
                .and_then(Value::as_object)
                .is_some_and(|rows| rows.contains_key(family))
            {
                posted
                    .as_object_mut()
                    .unwrap()
                    .insert("family".into(), json!(family));
                if let Some(sheet) = snapshot
                    .get("family_sheet")
                    .and_then(|rows| rows.get(family))
                {
                    posted
                        .as_object_mut()
                        .unwrap()
                        .insert("sheet".into(), sheet.clone());
                }
            }
        }
        posted
            .as_object_mut()
            .unwrap()
            .insert("id".into(), json!(text(draft.get("id"))));
        if let Some(from) = draft.get("forked_from").and_then(Value::as_str) {
            if !from.is_empty() {
                posted
                    .as_object_mut()
                    .unwrap()
                    .insert("forked_from".into(), json!(clip(from, 80)));
            }
        }
    }
    let projected = project_book(snapshot, current)?;
    if let Some(kit) = draft.get("kit") {
        if !kit.is_object() {
            return Err("kit must be a mapping of template tables.".into());
        }
        let kept = if catalog_same(projected.get("kit"), Some(kit)) {
            current.get("kit").cloned().unwrap_or_else(|| kit.clone())
        } else {
            kit.clone()
        };
        posted.as_object_mut().unwrap().insert("kit".into(), kept);
    }
    if draft.get("world").is_some() {
        let world = draft.get("world").unwrap();
        if world.is_null() {
            posted.as_object_mut().unwrap().insert(
                "world".into(),
                snapshot
                    .get("empty_world")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            );
        } else if !world.is_object() {
            return Err("world must be a mapping.".into());
        } else if catalog_same(projected.get("world"), Some(world)) {
            posted.as_object_mut().unwrap().insert(
                "world".into(),
                current
                    .get("world")
                    .cloned()
                    .unwrap_or_else(|| world.clone()),
            );
        } else {
            posted
                .as_object_mut()
                .unwrap()
                .insert("world".into(), normalize_world(Some(world), snapshot));
        }
    }
    if let Some(art) = draft.get("art") {
        if !art.is_string() {
            return Err("art must be a string.".into());
        }
        posted
            .as_object_mut()
            .unwrap()
            .insert("art".into(), json!(cover_art(Some(art))));
    }
    if draft.get("credit").is_some() {
        posted
            .as_object_mut()
            .unwrap()
            .insert("credit".into(), normalize_credit(draft.get("credit"), ""));
    }
    if draft.get("characters").is_some() {
        let posted_characters = draft
            .get("characters")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if posted_characters.is_empty() {
            posted
                .as_object_mut()
                .unwrap()
                .insert("characters".into(), json!([]));
        } else {
            let checked = crate::creation::own_characters(&posted, &json!(posted_characters))?;
            posted
                .as_object_mut()
                .unwrap()
                .insert("characters".into(), checked);
        }
    }
    if draft.get("character").is_some_and(Value::is_object) {
        posted
            .as_object_mut()
            .unwrap()
            .insert("character".into(), draft.get("character").cloned().unwrap());
    }
    let sheet = text(current.get("sheet"));
    if truthy(draft.get("ruling_custom")) {
        posted.as_object_mut().unwrap().insert(
            "ruling_sections".into(),
            json!(normalize_ruling_sections(
                snapshot,
                draft.get("ruling_sections").unwrap_or(&json!([])),
                &sheet,
            )?),
        );
    } else if draft.get("ruling_custom").is_some() {
        posted
            .as_object_mut()
            .unwrap()
            .insert("ruling_sections".into(), Value::Null);
    }
    posted
        .as_object_mut()
        .unwrap()
        .insert("revision".into(), json!(expected));
    overlay_from_posted(snapshot, current, overlay, &posted)
}

fn overlay_from_posted(
    snapshot: &Value,
    current: &Value,
    overlay: Option<&Value>,
    posted: &Value,
) -> Result<Value, String> {
    let saved = overlay.cloned().unwrap_or_else(|| json!({}));
    let id = text(posted.get("id").or_else(|| current.get("id")));
    let family = text(posted.get("family").or_else(|| current.get("family")));
    let sheet = text(posted.get("sheet").or_else(|| current.get("sheet")));
    let mut out = json!({
        "id": id,
        "name": clip(&text(posted.get("name").or_else(|| current.get("name"))), 80),
        "family": family,
        "sheet": sheet,
        "notes": clip(&text(posted.get("notes").or_else(|| current.get("notes"))), 500),
        "voice": clip(
            &text(if posted.get("voice").is_some() {
                posted.get("voice")
            } else {
                current.get("voice")
            }),
            2000,
        ),
        "art": cover_art(if posted.get("art").is_some() {
            posted.get("art")
        } else {
            current.get("art")
        }),
        "credit": normalize_credit(
            if posted.get("credit").is_some() {
                posted.get("credit")
            } else {
                current.get("credit")
            },
            "Enedi",
        ),
    });
    let map = out.as_object_mut().unwrap();
    if saved.get("check_program").is_some() && saved.get("family") == Some(&json!(family.clone())) {
        map.insert(
            "check_program".into(),
            saved.get("check_program").cloned().unwrap(),
        );
    }
    for flag in string_list(snapshot.get("bool_keys")) {
        let value = if posted.get(&flag).is_some() {
            truthy(posted.get(&flag))
        } else {
            truthy(current.get(&flag))
        };
        map.insert(flag, json!(value));
    }
    let attributes = posted
        .get("attributes")
        .or_else(|| current.get("attributes"))
        .and_then(Value::as_array)
        .ok_or("attributes must be a list")?;
    map.insert(
        "attributes".into(),
        json!(attributes
            .iter()
            .map(|row| clip(value_text(row).trim(), 24))
            .filter(|row| !row.is_empty())
            .take(12)
            .collect::<Vec<_>>()),
    );
    let labels = posted
        .get("labels")
        .or_else(|| current.get("labels"))
        .and_then(Value::as_object)
        .ok_or("labels must be a map")?;
    let mut kept_labels = Map::new();
    for (key, value) in labels {
        let name = clip(key.trim(), 32);
        if !name.is_empty() {
            kept_labels.insert(name, json!(clip(&value_text(value), 80)));
        }
    }
    map.insert("labels".into(), Value::Object(kept_labels));
    let wait_src = posted
        .get("wait")
        .or_else(|| current.get("wait"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    if !wait_src.is_object() {
        return Err("wait must be a map".into());
    }
    map.insert("wait".into(), wait_map(Some(&wait_src), snapshot));
    let kit = if posted.get("kit").is_some() {
        posted.get("kit").cloned().unwrap()
    } else {
        current.get("kit").cloned().unwrap_or_else(|| json!({}))
    };
    map.insert("kit".into(), fold_catalog_kit(&id, kit, snapshot));
    let world = if posted.get("world").is_some() {
        posted.get("world").cloned().unwrap()
    } else {
        current.get("world").cloned().unwrap_or_else(|| json!({}))
    };
    map.insert("world".into(), normalize_world(Some(&world), snapshot));
    let rules = merge_rules(
        snapshot,
        &sheet,
        posted.get("rules").or_else(|| current.get("rules")),
    )?;
    map.insert("rules".into(), rules.clone());
    let tuned = rules
        .get("attributes")
        .or_else(|| rules.get("abilities"))
        .and_then(Value::as_array)
        .cloned();
    if let Some(tuned) = tuned.filter(|rows| !rows.is_empty()) {
        map.insert(
            "attributes".into(),
            json!(tuned
                .iter()
                .map(|row| clip(value_text(row).trim(), 24))
                .filter(|row| !row.is_empty())
                .take(12)
                .collect::<Vec<_>>()),
        );
    }
    if rules.get("hand_slots").is_some() && posted.get("hands").is_none() {
        let slots = rules.get("hand_slots").and_then(as_int).unwrap_or(0);
        map.insert("hands".into(), json!(slots > 0));
    }
    for flag in ["improvised", "reactions", "sanity", "conditions"] {
        if rules.get(flag).is_some() && posted.get(flag).is_none() {
            map.insert(flag.into(), json!(truthy(rules.get(flag))));
        }
    }
    if let Some(rule_labels) = rules.get("labels").and_then(Value::as_object) {
        let mut rule_labels = rule_labels.clone();
        let posted_rules = posted.get("rules").and_then(Value::as_object);
        let mut labels = map
            .get("labels")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if posted_rules.is_some_and(|rules| rules.get("labels").is_some_and(Value::is_object)) {
            for (key, value) in &rule_labels {
                labels.insert(key.clone(), value.clone());
            }
        } else {
            for key in rule_labels.keys().cloned().collect::<Vec<_>>() {
                if let Some(value) = labels.get(&key) {
                    rule_labels.insert(key, value.clone());
                }
            }
            let mut merged = rule_labels.clone();
            for (key, value) in labels {
                merged.insert(key, value);
            }
            labels = merged;
        }
        map.insert("labels".into(), Value::Object(labels));
        if let Some(rules_map) = map.get_mut("rules").and_then(Value::as_object_mut) {
            rules_map.insert("labels".into(), Value::Object(rule_labels));
        }
    }
    let mut rail = current.get("rail").cloned().unwrap_or_else(|| {
        json!({"play": "Play", "you": "You", "pack": "Pack", "journal": "Journal", "hands": Value::Null})
    });
    if let Some(posted_rail) = posted.get("rail").and_then(Value::as_object) {
        if let Some(rail_map) = rail.as_object_mut() {
            for (key, value) in posted_rail {
                rail_map.insert(key.clone(), value.clone());
            }
        }
    }
    let hands = truthy(map.get("hands"));
    if let Some(rail_map) = rail.as_object_mut() {
        if hands
            && rail_map
                .get("hands")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
        {
            let label = map
                .get("labels")
                .and_then(|labels| labels.get("hands"))
                .and_then(Value::as_str)
                .unwrap_or("Hands");
            rail_map.insert("hands".into(), json!(label));
        }
        if !hands {
            rail_map.insert("hands".into(), Value::Null);
        }
        let kept: Map<String, Value> = rail_map
            .iter()
            .filter(|(key, value)| {
                !value.is_null()
                    || matches!(key.as_str(), "play" | "you" | "pack" | "journal" | "hands")
            })
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        rail = Value::Object(kept);
    }
    map.insert("rail".into(), rail.clone());
    let icons_src = posted
        .get("rail_icons")
        .or_else(|| current.get("rail_icons"))
        .and_then(Value::as_object);
    let mut icons = Map::new();
    if let Some(icons_src) = icons_src {
        for (key, value) in icons_src {
            let name = key.trim();
            let icon = value_text(value).trim().to_string();
            if !name.is_empty()
                && !icon.is_empty()
                && rail.get(name).is_some_and(|label| !label.is_null())
            {
                icons.insert(name.to_string(), json!(icon));
            }
        }
    }
    map.insert("rail_icons".into(), Value::Object(icons));
    let journal_src = posted
        .get("journal")
        .or_else(|| current.get("journal"))
        .cloned()
        .unwrap_or_else(|| {
            snapshot
                .get("journal")
                .cloned()
                .unwrap_or_else(|| json!([]))
        });
    let allowed = string_list(snapshot.get("journal"));
    let mut journal = Vec::new();
    for part in journal_src.as_array().into_iter().flatten() {
        let name = text(Some(part));
        if allowed.contains(&name) && !journal.contains(&name) {
            journal.push(name);
        }
    }
    if journal.is_empty() {
        journal = vec!["scenario".into(), "help".into()];
    }
    map.insert("journal".into(), json!(journal));
    let written = posted.get("book").cloned().unwrap_or_else(|| json!({}));
    let builtins = snapshot
        .get("builtins")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let protocol_host = text(snapshot.get("protocol_host"));
    let kernels = posted
        .get("kernels")
        .or_else(|| current.get("kernels"))
        .filter(|row| !row.is_null())
        .cloned();
    let protocol = kernels
        .as_ref()
        .is_some_and(|spec| text(spec.get("host")) == protocol_host);
    if let Some(spec) = kernels {
        map.insert("kernels".into(), spec);
    }
    if protocol {
        let protocol_id = text(snapshot.get("protocol_id"));
        map.insert("family".into(), json!(protocol_id.clone()));
        map.insert("sheet".into(), json!(protocol_id));
    }
    let engine = builtins.iter().any(|row| row.as_str() == Some(&id)) || protocol;
    let composed = compose_book(snapshot, &family, &sheet, engine, Some(&written))?;
    map.insert("book".into(), store_book(snapshot, &composed));
    if let Some(order) = posted.get("chapter_order") {
        let chapters = string_list(snapshot.get("chapter_ids"));
        let rows = order
            .as_array()
            .ok_or("Chapter order must list known chapters without duplicates.")?;
        let mut seen = HashSet::new();
        for chapter in rows {
            let name = text(Some(chapter));
            if !chapters.contains(&name) || !seen.insert(name) {
                return Err("Chapter order must list known chapters without duplicates.".into());
            }
        }
        map.insert(
            "chapter_order".into(),
            json!(chapter_order(&composed, Some(order), snapshot)),
        );
    } else if let Some(order) = saved.get("chapter_order") {
        map.insert(
            "chapter_order".into(),
            json!(chapter_order(&composed, Some(order), snapshot)),
        );
    }
    let stored_rules = saved
        .get("procedures")
        .filter(|row| row.is_object())
        .cloned();
    let intent = posted
        .get("procedures_intent")
        .and_then(Value::as_str)
        .unwrap_or("keep");
    if posted.get("procedures_intent").is_some() && !matches!(intent, "keep" | "replace" | "clear")
    {
        return Err("A procedures intent is keep, replace, or clear.".into());
    }
    let mut stored_rules = stored_rules;
    if intent == "clear" {
        if let Some(document) = stored_rules.clone() {
            let mut history = saved
                .get("procedures_history")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            history.push(json!({
                "revision": text(saved.get("revision")),
                "document": document,
            }));
            let keep = history.len().saturating_sub(8);
            map.insert("procedures_history".into(), json!(history[keep..].to_vec()));
        }
        stored_rules = None;
        let _ = stored_rules;
    } else if intent == "replace" && posted.get("procedures").is_some_and(Value::is_object) {
        let document = posted.get("procedures").cloned().unwrap();
        map.insert("procedures".into(), document);
    } else if posted.get("procedures").is_some_and(Value::is_object) {
        let document = posted.get("procedures").cloned().unwrap();
        let generated = current.get("procedures");
        if stored_rules.as_ref() == Some(&document) {
            map.insert("procedures".into(), document);
        } else if generated == Some(&document) {
            if let Some(stored) = stored_rules.clone() {
                map.insert("procedures".into(), stored);
            } else if matches!(
                current.get("procedures_origin").and_then(Value::as_str),
                Some("authored" | "book")
            ) {
                map.insert("procedures".into(), document);
            }
        } else if let Some(stored) = stored_rules.clone() {
            map.insert("procedures".into(), stored);
        } else {
            map.insert("procedures".into(), document);
        }
    } else if let Some(stored) = stored_rules.clone() {
        map.insert("procedures".into(), stored);
    }
    if map.get("procedures_history").is_none() {
        if let Some(history) = saved.get("procedures_history").and_then(Value::as_array) {
            let keep = history.len().saturating_sub(8);
            map.insert("procedures_history".into(), json!(history[keep..].to_vec()));
        }
    }
    let layout_src = posted
        .get("layout")
        .or_else(|| current.get("layout"))
        .cloned();
    let mut layout_profile = current.clone();
    if let Some(profile) = layout_profile.as_object_mut() {
        for flag in string_list(snapshot.get("bool_keys")) {
            if let Some(value) = map.get(&flag) {
                profile.insert(flag, value.clone());
            }
        }
        profile.insert("runtime_status".into(), json!("builtin"));
    }
    map.insert(
        "layout".into(),
        normalize_layout(&layout_profile, layout_src.as_ref(), snapshot)?,
    );
    if let Some(from) = posted
        .get("forked_from")
        .or_else(|| current.get("forked_from"))
        .and_then(Value::as_str)
    {
        if !from.is_empty() && from != id {
            map.insert("forked_from".into(), json!(clip(from, 80)));
        }
    }
    if let Some(sections) = posted.get("ruling_sections").and_then(Value::as_array) {
        if !sections.is_empty() {
            map.insert("ruling_sections".into(), json!(sections));
        }
    } else if posted.get("ruling_sections") != Some(&Value::Null) {
        if let Some(sections) = saved.get("ruling_sections").and_then(Value::as_array) {
            if !sections.is_empty() {
                map.insert("ruling_sections".into(), json!(sections));
            }
        }
    }
    if posted.get("character").is_some_and(Value::is_object) {
        map.insert(
            "character".into(),
            posted.get("character").cloned().unwrap(),
        );
    } else if current.get("character").is_some_and(Value::is_object) {
        map.insert(
            "character".into(),
            current.get("character").cloned().unwrap(),
        );
    }
    if let Some(characters) = posted
        .get("characters")
        .or_else(|| current.get("characters"))
        .and_then(Value::as_array)
    {
        if !characters.is_empty() {
            map.insert("characters".into(), json!(characters));
        }
    }
    check_world_tables(map.get("world"))?;
    Ok(out)
}

fn apply_draft_map(
    snapshot: &Value,
    posted: &mut Value,
    current: &Value,
    draft: &Value,
    field: &str,
    target: &str,
) -> Result<(), String> {
    let Some(values) = draft.get(field) else {
        return Ok(());
    };
    let mut values = values
        .as_object()
        .cloned()
        .ok_or_else(|| format!("{field} must be a mapping."))?;
    if field == "mechanics" {
        if let Some(procedures) = values.remove("procedures") {
            if procedures.is_object() {
                posted
                    .as_object_mut()
                    .unwrap()
                    .insert("procedures".into(), procedures);
            }
        }
        values.remove("catalogue");
    }
    let mut defaults = current
        .get(target)
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if field == "mechanics" && !defaults.contains_key("die_kinds") {
        let sheet = text(current.get("sheet"));
        if let Some(sample) = snapshot
            .get("defaults")
            .and_then(|rows| rows.get(&sheet))
            .and_then(|row| row.get("die_kinds"))
        {
            if sample.is_object() && values.get("die_kinds").is_some_and(Value::is_object) {
                defaults.insert("die_kinds".into(), sample.clone());
            }
        }
    }
    let author_sheet = text(current.get("sheet"));
    for (key, value) in &values {
        if !defaults.contains_key(key) {
            if field == "mechanics" && author_sheet == "written" && author_setting(value) {
                continue;
            }
            return Err(format!("Unknown or incorrectly typed {field} field: {key}"));
        }
        if !same_json_type(value, defaults.get(key).unwrap()) {
            return Err(format!("Unknown or incorrectly typed {field} field: {key}"));
        }
    }
    if !values.is_empty() {
        let mut merged = defaults;
        for (key, value) in values {
            merged.insert(key, value);
        }
        posted
            .as_object_mut()
            .unwrap()
            .insert(target.into(), Value::Object(merged));
    }
    Ok(())
}

fn written_book(
    snapshot: &Value,
    chapters: &Value,
    current: &Value,
    fresh: bool,
) -> Result<Value, String> {
    let chapter_ids = string_list(snapshot.get("chapter_ids"));
    let mut fixed = HashMap::new();
    if let Some(book) = current.as_object() {
        for (chapter, rows) in book {
            for row in rows.as_array().into_iter().flatten() {
                if truthy(row.get("locked")) {
                    fixed.insert(text(row.get("id")), chapter.clone());
                }
            }
        }
    }
    let rows = chapters.as_array().ok_or("Expected a list of chapters.")?;
    let mut written = Map::new();
    let mut seen = HashSet::new();
    for chapter in rows {
        let chapter_id = text(chapter.get("id"));
        if !chapter_ids.contains(&chapter_id) || written.contains_key(&chapter_id) {
            return Err(format!("Unknown or repeated chapter: {chapter_id}"));
        }
        let entries = chapter
            .get("entries")
            .and_then(Value::as_array)
            .ok_or("A chapter can contain at most 60 entries.")?;
        if entries.len() > 60 {
            return Err("A chapter can contain at most 60 entries.".into());
        }
        let mut kept = Vec::new();
        for edit in entries {
            let entry_id = text(edit.get("id"));
            if !entry_id_ok(&entry_id) || !seen.insert(entry_id.clone()) {
                return Err(format!("Invalid or repeated entry ID: {entry_id}"));
            }
            if let Some(home) = fixed.get(&entry_id) {
                if home != &chapter_id {
                    return Err(format!(
                        "Cannot move protected entry {entry_id} to another chapter."
                    ));
                }
                kept.push(json!({"ref": entry_id}));
                continue;
            }
            let kind = text(edit.get("kind"));
            if !matches!(
                kind.as_str(),
                "rule" | "resolution" | "stats" | "track" | "clock" | "card" | "table"
            ) || truthy(edit.get("locked"))
                || truthy(edit.get("runs"))
                || edit.get("ref").is_some()
            {
                return Err(format!("Unknown or protected entry kind: {kind}"));
            }
            let mut entry = json!({
                "id": entry_id,
                "kind": kind,
            });
            copy_typed(edit, &mut entry, "title", JsonKind::String)?;
            copy_typed(edit, &mut entry, "text", JsonKind::String)?;
            match kind.as_str() {
                "resolution" => {
                    for key in [
                        "shape",
                        "dice",
                        "job",
                        "rating",
                        "die_sides",
                        "die_count",
                        "target",
                    ] {
                        copy_typed(edit, &mut entry, key, JsonKind::String)?;
                    }
                    copy_typed(edit, &mut entry, "bands", JsonKind::Array)?;
                    promote_resolution(entry.as_object_mut().unwrap())?;
                }
                "stats" => {
                    copy_typed(edit, &mut entry, "rating", JsonKind::String)?;
                    copy_typed(edit, &mut entry, "names", JsonKind::Array)?;
                    if let Some(names) = entry.get("names").and_then(Value::as_array) {
                        if names.iter().any(|name| !name.is_string()) {
                            return Err("Stat names must be strings.".into());
                        }
                    }
                }
                "track" | "clock" => {
                    copy_typed(edit, &mut entry, "size", JsonKind::Number)?;
                }
                "card" => {
                    copy_typed(edit, &mut entry, "type", JsonKind::String)?;
                    copy_typed(edit, &mut entry, "plays", JsonKind::Array)?;
                    copy_typed(edit, &mut entry, "cure", JsonKind::String)?;
                }
                "table" => {
                    copy_typed(edit, &mut entry, "die", JsonKind::String)?;
                    copy_typed(edit, &mut entry, "when", JsonKind::String)?;
                    copy_typed(edit, &mut entry, "ailments", JsonKind::Bool)?;
                    copy_typed(edit, &mut entry, "rows", JsonKind::Array)?;
                }
                _ => {}
            }
            if let Some(shape) = entry.get("shape").and_then(Value::as_str) {
                if !matches!(
                    shape,
                    "over"
                        | "under"
                        | "hits"
                        | "set"
                        | "highest"
                        | "spend"
                        | "rank"
                        | "table"
                        | "amount"
                        | "none"
                ) {
                    return Err("Pick a known resolution shape.".into());
                }
            }
            kept.push(entry);
        }
        written.insert(chapter_id, json!(kept));
    }
    if !fresh {
        for (entry_id, chapter_id) in &fixed {
            if !seen.contains(entry_id) {
                return Err(format!(
                    "Cannot remove protected entry {entry_id} from {chapter_id}."
                ));
            }
        }
    }
    Ok(Value::Object(written))
}

fn store_book(snapshot: &Value, book: &Value) -> Value {
    let mut out = Map::new();
    for chapter in string_list(snapshot.get("chapter_ids")) {
        let mut rows = Vec::new();
        for entry in book
            .get(&chapter)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if truthy(entry.get("locked")) {
                rows.push(json!({"ref": text(entry.get("id"))}));
            } else if let Some(map) = entry.as_object() {
                let kept: Map<String, Value> = map
                    .iter()
                    .filter(|(key, _)| *key != "locked" && *key != "runs")
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                rows.push(Value::Object(kept));
            }
        }
        if !rows.is_empty() {
            out.insert(chapter, json!(rows));
        }
    }
    Value::Object(out)
}

fn promote_resolution(entry: &mut Map<String, Value>) -> Result<(), String> {
    let sides = whole_text(entry.get("die_sides"));
    let count = whole_text(entry.get("die_count"));
    let rating = text(entry.get("rating")).trim().to_string();
    if let (Some(sides), Some(count)) = (sides, count) {
        let mut dice = json!({"die": sides, "count": count});
        if rating.chars().all(|ch| ch.is_ascii_digit() || ch == '-') && !rating.is_empty() {
            dice.as_object_mut()
                .unwrap()
                .insert("rating".into(), json!(rating.parse::<i64>().unwrap_or(0)));
        } else if !rating.is_empty() {
            dice.as_object_mut().unwrap().insert(
                "rating".into(),
                json!(rating
                    .trim()
                    .to_ascii_lowercase()
                    .chars()
                    .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
                    .collect::<String>()
                    .trim_matches('-')
                    .to_string()),
            );
        }
        entry.insert("dice".into(), dice);
    }
    entry.remove("die_sides");
    entry.remove("die_count");
    if let Some(target) = whole_text(entry.get("target")) {
        entry.insert("target".into(), json!(target));
    } else if entry
        .get("target")
        .and_then(Value::as_str)
        .is_some_and(|text| text.trim().is_empty())
    {
        entry.remove("target");
    }
    if let Some(bands) = entry.get("bands").and_then(Value::as_array).cloned() {
        let cleaned: Vec<Value> = bands
            .iter()
            .filter(|band| band.is_object())
            .map(|band| {
                json!({
                    "name": text(band.get("name")),
                    "consumer": text(band.get("consumer")),
                    "min": whole_text(band.get("min")).map(|n| json!(n)).unwrap_or_else(|| band.get("min").cloned().unwrap_or(Value::Null)),
                    "max": whole_text(band.get("max")).map(|n| json!(n)).unwrap_or_else(|| band.get("max").cloned().unwrap_or(Value::Null)),
                })
            })
            .collect();
        entry.insert("bands".into(), json!(cleaned));
    }
    Ok(())
}

fn normalize_ruling_sections(
    snapshot: &Value,
    posted: &Value,
    sheet: &str,
) -> Result<Vec<Value>, String> {
    let rows = posted
        .as_array()
        .ok_or("Engine value groups must be a list.")?;
    let catalog = snapshot
        .get("rules_catalog")
        .and_then(|rows| rows.get(sheet))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut known = HashMap::new();
    for section in &catalog {
        for field in section
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            known.insert(text(field.get("key")), field.clone());
        }
    }
    let mut used = HashSet::new();
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for raw in rows {
        if !raw.is_object() {
            continue;
        }
        let title = clip(text(raw.get("title")).trim(), 80);
        if title.is_empty() {
            continue;
        }
        let sid = section_id(&text(raw.get("id")).if_empty(&title), &mut used);
        let sentence = clip(text(raw.get("sentence")).trim(), 500);
        let mut fields = Vec::new();
        for field in raw
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if !field.is_object() {
                continue;
            }
            let key = clip(text(field.get("key")).trim(), 64);
            if key.is_empty() || key == "procedures" || !seen.insert(key.clone()) {
                continue;
            }
            let sample = known.get(&key);
            let mut kind = sample
                .map(|row| text(row.get("kind")))
                .unwrap_or_else(|| text(field.get("kind")));
            if kind.is_empty() {
                kind = "text".into();
            }
            if !matches!(
                kind.as_str(),
                "int"
                    | "bool"
                    | "lines"
                    | "map"
                    | "text"
                    | "bands"
                    | "levels"
                    | "attr"
                    | "ability"
                    | "verb_phase"
                    | "die_kinds"
            ) {
                kind = "text".into();
            }
            let label = clip(
                &{
                    let posted = text(field.get("label"));
                    if !posted.trim().is_empty() {
                        posted
                    } else {
                        sample
                            .map(|row| text(row.get("label")))
                            .unwrap_or_else(|| key.clone())
                    }
                },
                80,
            );
            fields.push(json!({
                "key": key,
                "label": if label.trim().is_empty() { key.clone() } else { label },
                "kind": kind,
            }));
        }
        out.push(json!({
            "id": sid,
            "title": title,
            "sentence": sentence,
            "fields": fields,
            "runs": raw.get("runs").and_then(Value::as_bool).unwrap_or(true),
        }));
    }
    if out.is_empty() {
        return Err("Keep at least one engine value group.".into());
    }
    Ok(out)
}

fn check_world_tables(world: Option<&Value>) -> Result<(), String> {
    let Some(world) = world.and_then(Value::as_object) else {
        return Ok(());
    };
    let tables = world.get("tables");
    let rows: Vec<&Value> = if let Some(list) = tables.and_then(Value::as_array) {
        list.iter().collect()
    } else if let Some(map) = tables.and_then(Value::as_object) {
        map.values().collect()
    } else {
        Vec::new()
    };
    for table in rows {
        let Some(table) = table.as_object() else {
            continue;
        };
        let (Some(low), Some(high)) = (
            table.get("min").and_then(Value::as_i64),
            table.get("max").and_then(Value::as_i64),
        ) else {
            continue;
        };
        let mut covered = vec![false; (high - low + 1).max(0) as usize];
        for row in table
            .get("rows")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let start = row
                .get("min")
                .and_then(Value::as_i64)
                .ok_or("every band needs a range")?;
            let end = row
                .get("max")
                .and_then(Value::as_i64)
                .ok_or("every band needs a range")?;
            for face in start.max(low)..=end.min(high) {
                let index = (face - low) as usize;
                if index < covered.len() {
                    if covered[index] {
                        return Err("A table covers the same face twice.".into());
                    }
                    covered[index] = true;
                }
            }
        }
        if covered.iter().any(|face| !face) {
            return Err("A table leaves a face uncovered.".into());
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum JsonKind {
    String,
    Array,
    Number,
    Bool,
}

fn copy_typed(source: &Value, entry: &mut Value, key: &str, kind: JsonKind) -> Result<(), String> {
    let Some(value) = source.get(key) else {
        return Ok(());
    };
    let ok = match kind {
        JsonKind::String => value.is_string(),
        JsonKind::Array => value.is_array(),
        JsonKind::Number => value.is_i64() || value.is_u64(),
        JsonKind::Bool => value.is_boolean(),
    };
    if !ok {
        return Err(format!("Incorrect rulebook field type: {key}"));
    }
    entry
        .as_object_mut()
        .unwrap()
        .insert(key.into(), value.clone());
    Ok(())
}

fn catalog_same(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (Some(left), Some(right)) => catalog_value_same(left, right),
        (None, None) => true,
        _ => false,
    }
}

fn catalog_value_same(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(a), Value::Number(b)) => {
            let left = a.as_f64().unwrap_or(f64::NAN);
            let right = b.as_f64().unwrap_or(f64::NAN);
            (left - right).abs() <= 1e-6
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len()
                && a.iter()
                    .zip(b)
                    .all(|(left, right)| catalog_value_same(left, right))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, value)| {
                    b.get(key)
                        .is_some_and(|other| catalog_value_same(value, other))
                })
        }
        _ => left == right,
    }
}

fn same_json_type(left: &Value, right: &Value) -> bool {
    matches!(
        (left, right),
        (Value::Bool(_), Value::Bool(_))
            | (Value::Number(_), Value::Number(_))
            | (Value::String(_), Value::String(_))
            | (Value::Array(_), Value::Array(_))
            | (Value::Object(_), Value::Object(_))
            | (Value::Null, Value::Null)
    ) && !(left.is_boolean() && right.is_number() || left.is_number() && right.is_boolean())
}

fn author_setting(value: &Value) -> bool {
    if value.is_boolean() || value.as_i64().is_some() {
        return true;
    }
    if let Some(rows) = value.as_array() {
        return rows.iter().all(Value::is_string);
    }
    if let Some(text) = value.as_str() {
        let Some((count, sides)) = text.split_once('d') else {
            return false;
        };
        return count.chars().all(|ch| ch.is_ascii_digit())
            && sides.chars().all(|ch| ch.is_ascii_digit())
            && count.parse::<i64>().unwrap_or(0) >= 1
            && sides.parse::<i64>().unwrap_or(0) >= 2;
    }
    value.as_object().is_some_and(|map| {
        !map.is_empty()
            && map
                .values()
                .all(|item| item.as_i64().is_some() && !item.is_boolean())
    })
}

fn whole_text(value: Option<&Value>) -> Option<i64> {
    let value = value?;
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    let text = value.as_str()?.trim();
    let digits = text.strip_prefix('-').unwrap_or(text);
    if digits.chars().all(|ch| ch.is_ascii_digit()) && !digits.is_empty() {
        text.parse().ok()
    } else {
        None
    }
}

fn section_id(text: &str, used: &mut HashSet<String>) -> String {
    let raw: String = text
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .chars()
        .take(32)
        .collect();
    let raw = if raw.is_empty() { "group".into() } else { raw };
    let mut sid = raw.clone();
    let mut n = 2;
    while !used.insert(sid.clone()) {
        sid = format!("{}-{n}", raw.chars().take(28).collect::<String>());
        n += 1;
    }
    sid
}

trait IfEmpty {
    fn if_empty(self, fallback: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: &str) -> String {
        if self.trim().is_empty() {
            fallback.to_string()
        } else {
            self
        }
    }
}

fn entry_id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(ch) if ch.is_ascii_lowercase() || ch.is_ascii_digit())
        && id.len() <= 40
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
}

fn world_slug(value: &str) -> String {
    value
        .trim()
        .to_ascii_lowercase()
        .replace(' ', "-")
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '-' || *ch == '_')
        .take(40)
        .collect()
}

fn zone_ids(value: &Value) -> Vec<String> {
    if let Some(rows) = value.as_array() {
        return rows.iter().map(|row| text(Some(row))).collect();
    }
    value
        .as_object()
        .map(|map| map.keys().cloned().collect())
        .unwrap_or_default()
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect()
}

fn string_set(value: Option<&Value>) -> HashSet<String> {
    string_list(value).into_iter().collect()
}

fn snapshot_book<'a>(snapshot: &'a Value, id: &str) -> Option<&'a Value> {
    if id.is_empty() {
        return None;
    }
    snapshot
        .get("merged_books")
        .and_then(|rows| rows.get(id))
        .or_else(|| snapshot.get("books").and_then(|rows| rows.get(id)))
}

fn character_library_of(
    profile: &Value,
    own_stored: Option<&Value>,
    source_stored: Option<&Value>,
    characters: &Value,
    character: Option<&Value>,
) -> Value {
    let same = own_stored.is_some_and(|book| {
        book.get("characters").cloned().unwrap_or_else(|| json!([])) == *characters
            && book.get("character") == character
    });
    if same {
        if let Some(library) = own_stored.and_then(|book| book.get("character_library").cloned()) {
            return library;
        }
    }
    let schema = source_stored
        .and_then(|book| book.get("character_library"))
        .and_then(|library| library.get("schema"))
        .cloned()
        .unwrap_or_else(|| json!({}));
    let shipped = own_stored
        .and_then(|book| book.pointer("/character_library/shipped"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let mut draft = row.get("draft").cloned().unwrap_or_else(|| json!({}));
                    if let Some(map) = draft.as_object_mut() {
                        if let Some(id) = row.get("id").cloned() {
                            map.insert("id".into(), id);
                        }
                    }
                    draft.is_object().then_some(draft)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    crate::creation::character_library(profile, &schema, &shipped)
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string().trim_matches('"').to_string(),
    }
}

fn value_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn clip(text: &str, limit: usize) -> String {
    text.chars().take(limit).collect()
}

fn line(value: Option<&Value>, limit: usize) -> String {
    clip(
        &text(value).split_whitespace().collect::<Vec<_>>().join(" "),
        limit,
    )
}

fn prose(value: Option<&Value>, limit: usize) -> String {
    clip(text(value).trim(), limit)
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

fn as_int(value: &Value) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    if let Some(number) = value.as_u64() {
        return Some(number as i64);
    }
    if let Some(text) = value.as_str() {
        return text.parse().ok();
    }
    value.as_f64().map(|number| number as i64)
}

fn count(value: Option<&Value>, low: i64, high: i64, default: i64) -> i64 {
    as_int(value.unwrap_or(&Value::Null))
        .map(|number| number.clamp(low, high))
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_profile_revision_ignores_the_stored_revision_field() {
        let profile = json!({
            "id": "sample",
            "name": "Sample",
            "revision": "old",
            "rules": {"need": 1},
        });
        let again = json!({
            "rules": {"need": 1},
            "name": "Sample",
            "id": "sample",
        });
        assert_eq!(revision(&profile), revision(&again));
        let changed = json!({
            "id": "sample",
            "name": "Renamed",
            "rules": {"need": 1},
        });
        assert_ne!(revision(&profile), revision(&changed));
    }
}
