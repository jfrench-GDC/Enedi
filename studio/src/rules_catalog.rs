//! Rules shelf load, save, and checks.
//!
//! Built-in profiles are dumped at compile time. A saved overlay is read from
//! the rulesets folder and projected into the same book the editor already opens.

#[cfg(not(target_arch = "wasm32"))]
use enedi_core::rules_file;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
#[cfg(target_arch = "wasm32")]
use std::sync::Mutex;
use std::sync::OnceLock;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::model::{
    Book, EngineSpec, Family, KernelCatalog, KernelPreview, KernelSpec, QuorumKernel, QuorumPreview,
};

const CHAPTERS: &[(&str, &str, &str)] = &[
    ("sheet", "Sheet", "What a character is made of."),
    ("resolution", "Resolution", "How an attempt is rolled."),
    ("reading", "Reading", "What the result means."),
    ("price", "Price", "What it costs, and what gets hurt."),
    ("turn", "Turn", "Who acts, and how much they get."),
    ("clocks", "Other clocks", "What else is counting."),
    ("growth", "Growth", "How a character changes."),
    ("scene", "Scene", "What a room is made of."),
    ("play", "How to play", "Sitting at this table as a player."),
    ("run", "How to run", "Preparing and running the session."),
];

const RAIL: &[(&str, &str)] = &[
    ("play", "Play"),
    ("you", "You"),
    ("pack", "Pack"),
    ("journal", "Journal"),
    ("hands", "Hands"),
];

pub(crate) fn runtime() -> &'static Value {
    static HELD: OnceLock<Value> = OnceLock::new();
    HELD.get_or_init(|| {
        let mut rules: Value = serde_json::from_str(include_str!("../catalog/starting_rules.json"))
            .expect("starting_rules.json");
        rules["profiles"] = serde_json::from_str(include_str!("../catalog/starting_books.json"))
            .expect("starting_books.json");
        rules
    })
}

/// The files of `engine/rulesets` as this Studio was built with them, by ruleset id.
fn shipped_rules() -> &'static BTreeMap<String, String> {
    static HELD: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    HELD.get_or_init(|| {
        serde_json::from_str(include_str!(concat!(
            env!("OUT_DIR"),
            "/shipped_rules.json"
        )))
        .expect("shipped rules")
    })
}

#[cfg(all(test, not(target_arch = "wasm32")))]
thread_local! {
    static TEST_OVERLAY: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}

/// Run `then` with saved books kept in `dir`, away from the reader's own.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn in_overlay<T>(dir: &std::path::Path, then: impl FnOnce() -> T) -> T {
    keep_books_in(Some(dir));
    let done = then();
    keep_books_in(None);
    done
}

/// The same for the rest of this test. Other tests, which run beside it, keep theirs.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub fn keep_books_in(dir: Option<&std::path::Path>) {
    TEST_OVERLAY.set(dir.map(std::path::Path::to_path_buf));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn overlay_dir() -> PathBuf {
    #[cfg(test)]
    if let Some(dir) = TEST_OVERLAY.with_borrow(Clone::clone) {
        return dir;
    }
    crate::hold::rulesets_dir()
}

/// Every rulebook on the shelf. A file that no rulebook can be read from is left out,
/// so one broken file does not hide the others.
pub fn load() -> (Vec<Family>, Vec<Book>, KernelCatalog) {
    let held = runtime();
    let families = serde_json::from_value(held["families"].clone()).expect("families");
    let kernels = serde_json::from_value(held["kernel_catalog"].clone()).expect("kernel catalog");
    let read = |id: String| {
        let book = profile_for(&id).and_then(|profile| project(&profile));
        book.inspect_err(|why| eprintln!("The ruleset {id} was not read: {why}"))
            .ok()
    };
    let mut books: Vec<Book> = shelf_ids().into_iter().filter_map(read).collect();
    books.sort_by(|a, b| {
        b.runs
            .cmp(&a.runs)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    (families, books, kernels)
}

/// A shipped book's cards with the abilities they had before its steps replaced them.
#[cfg(test)]
pub fn kit_before_steps(id: &str) -> Option<crate::model::RulesKit> {
    serde_json::from_value(runtime()["profiles"][id].get("kit")?.clone()).ok()
}

/// Fits the rest of a book to the steps it plays by. Each number they name is listed
/// among the Engine values under its own id. An older card ability whose cost no step can
/// take is left out, since its step replaced it.
fn fit_steps(book: &mut Book) {
    let Some(steps) = book.mechanics.get("procedures").cloned() else {
        return;
    };
    for row in steps["values"].as_array().into_iter().flatten() {
        if let (Some(id), true) = (row["id"].as_str(), row["initial"].is_i64()) {
            let listed = book.mechanics.entry(id.to_string());
            listed.or_insert_with(|| row["initial"].clone());
        }
    }
    if steps["procedures"].as_array().is_none_or(Vec::is_empty) {
        return;
    }
    for item in book.kit.items.values_mut() {
        if let Some(rows) = item.get_mut("abilities").and_then(Value::as_array_mut) {
            rows.retain(|row| row["cost"]["resource"].is_string());
        }
    }
}

pub fn save(book: &Book, as_owner: bool) -> Result<Book, String> {
    let draft = serde_json::to_value(book).map_err(|err| err.to_string())?;
    save_draft(&draft, as_owner)
}

pub fn reset(book: &Book) -> Result<Book, String> {
    let id = book.id.trim().to_lowercase();
    if !builtin(&id) {
        return Err("Only built-in rules profiles have defaults to restore.".into());
    }
    let current = profile_for(&id)?;
    if current.get("revision").and_then(Value::as_str) != Some(book.revision.as_str()) {
        return Err("This ruleset changed on disk. Reload it before restoring defaults.".into());
    }
    // A shipped ruleset plays by its file, so its defaults are what that file held.
    match shipped_rules().get(&id) {
        Some(shipped) => write_text(&id, shipped)?,
        None => remove_overlay(&id)?,
    }
    project(&profile_for(&id)?)
}

pub fn check_character(request: &Value) -> Result<Value, String> {
    let id = request.get("id").and_then(Value::as_str).unwrap_or("");
    if read_overlay(id).is_none() && !builtin(id) {
        return Err("Save this ruleset before building characters for it.".into());
    }
    let profile = profile_for(id)?;
    let roll = request.get("roll").and_then(Value::as_str);
    let sheet = request.get("sheet").cloned().unwrap_or(json!({}));
    let (draft, result) = crate::creation_check::check_draft(id, &profile, &sheet, roll);
    Ok(json!({
        "rev": request.get("rev").and_then(Value::as_i64).unwrap_or(0),
        "rolled": roll.is_some(),
        "sheet": draft,
        "result": result,
    }))
}

pub fn light_reading(request: &Value) -> Result<Value, String> {
    let world = request.get("world").cloned().unwrap_or(json!({}));
    let (severity, vision, sanity, entry) = climate_tables(&world);
    let status = request
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let in_world = world
        .get("climates")
        .and_then(Value::as_object)
        .is_some_and(|map| map.contains_key(&status));
    if !in_world
        && !matches!(
            status.as_str(),
            "pitch" | "darkness" | "fog" | "dim" | "lit"
        )
    {
        return Err("Choose a climate from this ruleset's World.".into());
    }
    let weather: Vec<String> = request
        .get("weather")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str())
        .map(|text| text.trim().to_lowercase())
        .filter(|text| !text.is_empty())
        .collect();
    let held = request
        .get("held")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let sources = if held > 0 {
        vec![json!({"name": "Held light", "light": held, "held": true, "lit": true})]
    } else {
        Vec::new()
    };
    let reading = read_light(&status, &sources, &severity, &weather);
    let level = reading.get("level").and_then(Value::as_str).unwrap_or("");
    Ok(json!({
        "status": reading["status"],
        "weather": reading["weather"],
        "base": reading["base"],
        "place": reading["place"],
        "sources": reading["sources"],
        "source": reading["source"],
        "added": reading["added"],
        "parts": reading["parts"],
        "light": reading["light"],
        "level": reading["level"],
        "raw": {
            "vision": vision.get(&status).copied().unwrap_or(0),
            "sanity": sanity.get(&status).copied().unwrap_or(0),
            "entry_heal": entry.get(&status).copied().unwrap_or(0),
        },
        "effective": {
            "vision": vision.get(level).copied().unwrap_or(0),
            "sanity": sanity.get(level).copied().unwrap_or(0),
            "entry_heal": lit_entry_heal(&status, entry.get(&status).copied(), &weather, &severity),
        },
    }))
}

pub fn check_kernel(spec: &EngineSpec) -> Result<EngineSpec, String> {
    let value = serde_json::to_value(spec).map_err(|err| err.to_string())?;
    let checked = validate_kernel(&value)?;
    serde_json::from_value(checked).map_err(|err| err.to_string())
}

pub fn preview_kernel(spec: &KernelSpec, action: &str, face: i64) -> Result<KernelPreview, String> {
    let spec_value = serde_json::to_value(spec).map_err(|err| err.to_string())?;
    let spec_value = validate_kernel(&spec_value)?;
    if spec_value.get("host").and_then(Value::as_str) != Some("pool_spend_roll") {
        return Err("This host requires a campaign to play protocol moves".into());
    }
    let state = sample_kernel_state(&spec_value);
    let target = spec_value
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(action))
        .and_then(|row| row.get("target").and_then(Value::as_str))
        .unwrap_or("actor");
    let request = json!({
        "spec": spec_value,
        "action": action,
        "actor": "player",
        "target": if target == "self" { "player" } else { "sample_target" },
        "face": face,
        "state": state,
    });
    let before = state.get("balances").cloned().unwrap_or(json!({}));
    let applied: Value = serde_json::from_str(
        &enedi_core::kernel::resolve(&request.to_string()).map_err(|err| err.to_string())?,
    )
    .map_err(|err| err.to_string())?;
    let mut preview = json!({
        "target": request["target"],
        "roll": applied.get("roll").cloned().unwrap_or(Value::Null),
        "hit": applied.get("hit").cloned().unwrap_or(Value::Null),
        "outcome": applied.get("outcome").cloned().unwrap_or(Value::Null),
        "struggle": applied.get("struggle").cloned().unwrap_or(Value::Null),
        "before": before,
        "balances": applied.get("balances").cloned().unwrap_or(json!({})),
    });
    if let Some(tracks) = state.get("tracks") {
        preview["before_tracks"] = tracks.clone();
        preview["tracks"] = applied.get("tracks").cloned().unwrap_or(tracks.clone());
    }
    if let Some(hands) = state.get("hands") {
        preview["before_hands"] = hands.clone();
        preview["hands"] = applied.get("hands").cloned().unwrap_or(hands.clone());
    }
    serde_json::from_value(preview).map_err(|err| err.to_string())
}

pub fn preview_quorum(
    spec: &QuorumKernel,
    action: &str,
    role: &str,
) -> Result<QuorumPreview, String> {
    let wire = serde_json::to_value(spec).map_err(|err| err.to_string())?;
    validate_kernel(&wire)?;
    let protocol = wire.get("protocol").cloned().unwrap_or(json!({}));
    let roles = ["composer", "critic", "scout"];
    let named = protocol["moves"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row["id"] == action);
    let (Some(named), true) = (named, roles.contains(&role)) else {
        return Err("Choose a Quorum move and role to preview.".into());
    };
    // A book may rename a move. What it does is its operation.
    let op = named["op"]
        .as_str()
        .or_else(|| crate::model::legacy_move_op(action))
        .unwrap_or("");
    let cost = quorum_cost(&protocol, action, role);
    let before_challenges = if matches!(op, "add_cites" | "amend_warrant") {
        1
    } else {
        0
    };
    let before = json!({
        "attention": 3,
        "ticks": 6,
        "drift": 0,
        "seals": 0,
        "open_challenges": before_challenges,
        "status": "active",
    });
    if cost > 3 {
        return Ok(QuorumPreview {
            before: serde_json::from_value(before.clone()).map_err(|err| err.to_string())?,
            after: serde_json::from_value(before).map_err(|err| err.to_string())?,
            blocked: Some(format!("Sample seat needs {cost} Attention (has 3)")),
        });
    }
    let seals = if op == "seal_frame" { 1 } else { 0 };
    let open_challenges = match op {
        "open_challenge" => 1,
        "add_cites" | "amend_warrant" => 0,
        _ => before_challenges,
    };
    // Partner already acted, so this sample Pulse closes. Win is checked
    // before the tick is spent, matching the catalog engine.
    let (ticks, status) = if quorum_won(&protocol, seals, open_challenges, 6, 0) {
        (6, "won")
    } else {
        let ticks_lte = protocol
            .pointer("/lose/ticks_lte")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let drift_gte = protocol
            .pointer("/lose/drift_gte")
            .and_then(Value::as_i64)
            .unwrap_or(3);
        let status = if 5 <= ticks_lte || 0 >= drift_gte {
            "lost"
        } else {
            "active"
        };
        (5, status)
    };
    let after = json!({
        "attention": 3 - cost,
        "ticks": ticks,
        "drift": 0,
        "seals": seals,
        "open_challenges": open_challenges,
        "status": status,
    });
    Ok(QuorumPreview {
        before: serde_json::from_value(before).map_err(|err| err.to_string())?,
        after: serde_json::from_value(after).map_err(|err| err.to_string())?,
        blocked: None,
    })
}

fn quorum_won(protocol: &Value, seals: i64, open_challenges: i64, ticks: i64, drift: i64) -> bool {
    let ticks_lte = protocol
        .pointer("/lose/ticks_lte")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let drift_gte = protocol
        .pointer("/lose/drift_gte")
        .and_then(Value::as_i64)
        .unwrap_or(3);
    if ticks <= ticks_lte || drift >= drift_gte {
        return false;
    }
    if let Some(max_open) = protocol
        .pointer("/win/max_open_challenges")
        .and_then(Value::as_i64)
    {
        if open_challenges > max_open {
            return false;
        }
    }
    match protocol.pointer("/win/min_seals") {
        Some(Value::String(value)) if value == "all" => seals >= 2,
        Some(value) => seals >= value.as_i64().unwrap_or(i64::MAX),
        None => false,
    }
}

fn save_draft(draft: &Value, as_owner: bool) -> Result<Book, String> {
    let id = draft
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    if id.is_empty() {
        return Err("a ruleset needs a name".into());
    }
    if draft.get("built_in").and_then(Value::as_bool) == Some(true) && !as_owner {
        return Err("Catalog rulesets are read-only. Make a copy to edit.".into());
    }
    let current = profile_for(&id).ok();
    let current_missing = current.is_none();
    let expected = draft.get("revision").and_then(Value::as_str).unwrap_or("");
    let actual = current
        .as_ref()
        .and_then(|row| row.get("revision").and_then(Value::as_str))
        .unwrap_or("");
    if expected != actual {
        return Err(
            "This ruleset changed on disk. Reopen Studio to load the latest version.".into(),
        );
    }
    let mut profile = if let Some(current) = current {
        current
    } else if let Some(source_id) = draft.get("forked_from").and_then(Value::as_str) {
        let mut source = profile_for(source_id)?;
        if let Some(map) = source.as_object_mut() {
            map.remove("revision");
            map.remove("runtime_status");
            map.remove("engine");
            map.remove("kernels");
        }
        source["id"] = json!(id);
        source["name"] = draft.get("name").cloned().unwrap_or(json!(id));
        source["forked_from"] = json!(source_id);
        source
    } else {
        json!({
            "id": id,
            "name": draft.get("name").cloned().unwrap_or(json!(id)),
            "family": draft.get("family").cloned().unwrap_or(json!("blank")),
        })
    };
    if let Some(name) = draft.get("name").and_then(Value::as_str) {
        if !name.trim().is_empty() {
            profile["name"] = json!(name.trim().chars().take(80).collect::<String>());
        }
    }
    if let Some(family) = draft.get("family").and_then(Value::as_str) {
        if family_ids().contains(family) && !builtin(&id) {
            profile["family"] = json!(family);
            profile["sheet"] = json!(family_sheet(family));
        }
    }
    if let Some(chapters) = draft.get("chapters") {
        let empty = chapters.as_array().is_some_and(|rows| rows.is_empty());
        if current_missing && empty {
            let family = profile
                .get("family")
                .and_then(Value::as_str)
                .unwrap_or("blank");
            profile["book"] = runtime()["family_books"]
                .get(family)
                .cloned()
                .unwrap_or(json!({}));
        } else {
            profile["book"] = written_book(chapters, profile.get("book").unwrap_or(&json!({})))?;
        }
        let (order, words) = if current_missing && empty {
            let book = profile.get("book").unwrap_or(&Value::Null);
            (chapter_ids(book), Map::new())
        } else {
            chapter_words(chapters)?
        };
        profile["chapter_order"] = json!(order);
        profile["chapter_words"] = Value::Object(words);
    }
    if let Some(screens) = draft.get("screens") {
        profile["layout"] = layout_from_screens(screens);
        let (rail, icons) = rail_from_screens(screens)?;
        profile["rail"] = rail;
        profile["rail_icons"] = icons;
    }
    if let Some(flags) = draft.get("flags").and_then(Value::as_object) {
        for key in ["hands", "reactions", "improvised", "sanity", "conditions"] {
            if let Some(flag) = flags.get(key).and_then(Value::as_bool) {
                profile[key] = json!(flag);
            }
        }
    }
    if let Some(mechanics) = draft.get("mechanics").and_then(Value::as_object) {
        let mut rules = mechanics.clone();
        if let Some(procedures) = rules.remove("procedures") {
            if procedures.is_object() {
                profile["procedures"] = procedures;
            }
        }
        match rules.remove("pinned_check") {
            None => {}
            Some(Value::Null) => {
                if let Some(map) = profile.as_object_mut() {
                    map.remove("pinned_check");
                }
            }
            Some(check) if check["version"] == 1 => profile["pinned_check"] = check,
            Some(_) => return Err("The pinned check must be a version 1 program.".into()),
        }
        profile["rules"] = Value::Object(rules);
    }
    if let Some(rows) = draft.get("chapters").and(Some(&draft["advice"])) {
        profile["advice"] = match rows {
            Value::Null => json!([]),
            rows => rows.clone(),
        };
        // The tests of this book's rules. Nothing that plays a game reads them.
        if let Some(map) = profile.as_object_mut() {
            match draft["cases"].as_array().filter(|rows| !rows.is_empty()) {
                Some(rows) => map.insert("cases".into(), json!(rows)),
                None => map.remove("cases"),
            };
        }
    }
    if let Some(wait) = draft.get("wait_lines") {
        profile["wait"] = wait.clone();
    }
    if let Some(intent) = draft.get("procedures_intent").and_then(Value::as_str) {
        if !intent.is_empty() && !matches!(intent, "keep" | "replace" | "clear") {
            return Err("A procedures intent is keep, replace, or clear.".into());
        }
    }
    if let Some(kernels) = draft.get("kernels") {
        if !kernels.is_null() {
            if builtin(&id) {
                return Err("Built-in rulesets cannot replace their engine".into());
            }
            profile["kernels"] = validate_kernel(kernels)?;
            if profile["kernels"]["host"] == "quorum_v1" {
                // A protocol book runs Quorum's check and Frame program.
                let quorum = &runtime()["profiles"]["quorum"];
                for key in ["check_program", "frame_program"] {
                    if profile.get(key).is_none() {
                        profile[key] = quorum[key].clone();
                    }
                }
            }
        }
    }
    if let Some(kit) = draft.get("kit") {
        profile["kit"] = kit.clone();
    }
    if let Some(world) = draft.get("world") {
        profile["world"] = if world.is_null() {
            json!({})
        } else {
            world.clone()
        };
    }
    if let Some(art) = draft.get("art") {
        profile["art"] = art.clone();
    }
    if let Some(credit) = draft.get("credit") {
        profile["credit"] = credit.clone();
    }
    if let Some(characters) = draft.get("characters") {
        profile["characters"] = characters.clone();
    }
    if let Some(creation) = draft.get("creation").filter(|plan| plan.is_object()) {
        if creation["sections"].is_array() {
            if let Some(fault) = enedi_core::creation_plan::faults(creation).first() {
                return Err(format!("Characters: {} ({}).", fault.message, fault.path));
            }
        }
        profile["creation"] = creation.clone();
    }
    if let Some(character) = draft.get("character") {
        if character.is_object() {
            profile["character"] = character.clone();
        }
    }
    if draft.get("ruling_custom").and_then(Value::as_bool) == Some(true) {
        profile["ruling_sections"] = draft.get("ruling_sections").cloned().unwrap_or(json!([]));
    } else if draft.get("ruling_custom").is_some() {
        profile["ruling_sections"] = Value::Null;
    }
    write_overlay(&id, &profile)?;
    project(&profile_for(&id)?)
}

fn shelf_ids() -> Vec<String> {
    let mut ids: BTreeSet<String> = runtime()["builtin_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect();
    for stem in overlay_ids() {
        if valid_id(&stem) {
            ids.insert(stem);
        }
    }
    ids.into_iter().collect()
}

fn profile_for(id: &str) -> Result<Value, String> {
    let dump = runtime();
    let overlay = read_overlay(id);
    let mut profile = if let Some(base) = dump["profiles"].get(id) {
        base.clone()
    } else if overlay
        .as_ref()
        .and_then(|row| row.pointer("/kernels/host"))
        .and_then(Value::as_str)
        == Some("quorum_v1")
    {
        let mut quorum = dump["profiles"]
            .get("quorum")
            .cloned()
            .unwrap_or(json!({"id": id, "name": id, "family": "quorum", "sheet": "quorum"}));
        quorum["id"] = json!(id);
        quorum["name"] = json!(id);
        quorum
    } else if overlay.is_some() {
        json!({
            "id": id,
            "name": id,
            "family": "blank",
            "sheet": "written",
            "book": dump["family_books"].get("blank").cloned().unwrap_or(json!({})),
        })
    } else {
        return Err(format!("{id} is not a ruleset."));
    };
    let mut overlay = overlay;
    if let Some(overlay) = overlay.as_mut() {
        adopt_rules(overlay);
        merge_overlay(&mut profile, overlay);
    }
    finish_profile(&mut profile, overlay.as_ref());
    Ok(profile)
}

/// A book whose entries hold runnable rules, and that has no procedures yet,
/// becomes a procedure document linked to that wording.
fn adopt_rules(overlay: &mut Value) {
    let written = overlay["procedures"]["procedures"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty());
    let own_engine = overlay.get("kernels").is_some_and(|value| !value.is_null());
    if written || own_engine {
        return;
    }
    if let Some((document, book)) = enedi_core::book_plan::adopt(&overlay["book"]) {
        overlay["procedures"] = document;
        overlay["book"] = book;
    }
}

fn merge_overlay(profile: &mut Value, overlay: &Value) {
    for key in [
        "name",
        "family",
        "sheet",
        "notes",
        "voice",
        "art",
        "credit",
        "forked_from",
        "attributes",
        "labels",
        "wait",
        "kit",
        "world",
        "book",
        "chapter_order",
        "chapter_words",
        "advice",
        "cases",
        "layout",
        "rail",
        "rail_icons",
        "journal",
        "rules",
        "kernels",
        "pinned_check",
        "check_program",
        "frame_program",
        "procedures",
        "procedures_history",
        "characters",
        "creation",
        "character",
        "ruling_sections",
        "starter_party",
        "hands",
        "reactions",
        "improvised",
        "sanity",
        "conditions",
        "pool",
    ] {
        if let Some(value) = overlay.get(key) {
            profile[key] = value.clone();
        }
    }
}

/// What a ruleset has when its file leaves it out: its sheet's own rules, the words
/// shown while a player waits, a world, and the cards its shipped scenarios name.
fn fill_in(profile: &mut Value, id: &str) {
    let held = runtime();
    let usual = |value: &mut Value, start: &Value| {
        if !value.is_object() {
            *value = json!({});
        }
        for (key, start) in start.as_object().into_iter().flatten() {
            if value[key].is_null() {
                value[key] = start.clone();
            }
        }
    };
    let sheet = profile["sheet"].as_str().unwrap_or("d20").to_string();
    usual(&mut profile["rules"], &held["sheet_rules"][&sheet]);
    usual(&mut profile["wait"], &held["wait"]);
    usual(&mut profile["world"], &held["world"]);
    usual(
        &mut profile["kit"],
        &json!({"items": {}, "npcs": {}, "enemies": {}}),
    );
    let kit = &mut profile["kit"];
    for kind in ["items", "npcs", "enemies"] {
        usual(&mut kit[kind], &held["catalog_kits"][id][kind]);
    }
    let listed = &held["kit_kinds"][&sheet];
    let kinds = if listed.is_array() {
        listed
    } else {
        &held["kit_kinds"]["usual"]
    };
    if kit["kinds"].as_array().is_none_or(Vec::is_empty) {
        kit["kinds"] = kinds.clone();
    }
    if listed.is_array() {
        let rows = kit["kinds"].as_array_mut();
        for row in rows.into_iter().flatten() {
            let same = |kind: &&Value| kind["id"] == row["id"];
            if let Some(kind) = kinds.as_array().into_iter().flatten().find(same) {
                row["fields"] = kind["fields"].clone();
            }
        }
    }
}

/// Puts each block in a zone that shows it. A block the file does not place goes to
/// its own zone, and one the ruleset has no use for is left out.
fn fit_layout(profile: &mut Value) {
    let catalog = component_catalog(profile);
    let given = profile["layout"].take();
    let mut layout = json!({});
    for (face, zones) in runtime()["layout_zones"].as_object().into_iter().flatten() {
        let mut placed: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut seen = BTreeSet::new();
        let zones: Vec<&String> = zones
            .as_object()
            .into_iter()
            .flatten()
            .map(|z| z.0)
            .collect();
        let blocks = catalog.iter().filter(|row| row["faces"][face].is_object());
        let blocks: BTreeMap<&str, &Value> = blocks
            .filter_map(|row| Some((row["id"].as_str()?, &row["faces"][face])))
            .collect();
        for zone in &zones {
            for block in given[face][*zone].as_array().into_iter().flatten() {
                let Some(block) = block.as_str() else {
                    continue;
                };
                // The journal and the hands had no tab of their own at first.
                let moved = face == "player" && *zone == "play";
                let zone = match block {
                    "hands" | "journal" if moved => block,
                    _ => zone.as_str(),
                };
                let fits = |place: &&Value| {
                    let zones = place["zones"].as_array();
                    zones.is_some_and(|zones| zones.contains(&json!(zone)))
                };
                if blocks.get(block).filter(|place| fits(place)).is_some()
                    && seen.insert(block.to_string())
                {
                    placed.entry(zone.into()).or_default().push(block.into());
                }
            }
        }
        for row in &catalog {
            let Some(block) = row["id"].as_str().filter(|id| blocks.contains_key(id)) else {
                continue;
            };
            if seen.contains(block) {
                continue;
            }
            // These two were part of Actions, so they follow it where it was put.
            let authored = ["authored_resources", "authored_actions"].contains(&block);
            let beside = placed.values_mut().find(|blocks| {
                face == "player" && authored && blocks.iter().any(|held| held == "actions")
            });
            if let Some(blocks) = beside {
                let after = |name: &str| blocks.iter().position(|held| held == name);
                let resources = after("authored_resources").filter(|_| block == "authored_actions");
                let at = resources.or(after("actions")).unwrap_or(0) + 1;
                blocks.insert(at, block.into());
            } else {
                let home = blocks[block]["default_zone"].as_str().unwrap_or("off");
                placed.entry(home.into()).or_default().push(block.into());
            }
        }
        layout[face] = zones
            .iter()
            .map(|zone| {
                (
                    (*zone).clone(),
                    json!(placed.get(*zone).cloned().unwrap_or_default()),
                )
            })
            .collect::<Map<_, _>>()
            .into();
    }
    profile["layout"] = layout;
}

fn finish_profile(profile: &mut Value, overlay: Option<&Value>) {
    let id = profile
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    fill_in(profile, &id);
    let kernels = profile
        .get("kernels")
        .filter(|kernels| !kernels.is_null())
        .cloned();
    let procedures = profile
        .pointer("/procedures/procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty());
    let stored = overlay.is_some_and(|row| row["procedures"].is_object());
    if procedures && stored {
        let revision = profile["procedures"]["revision"].as_str().unwrap_or("");
        let origin = if revision.starts_with("book-plan") {
            "book"
        } else {
            "authored"
        };
        profile["procedures_origin"] = json!(origin);
        profile["procedures_revision"] = profile["procedures"]["revision"].clone();
    }
    // A written check is enough to open a table.
    let pinned = profile.pointer("/pinned_check/version") == Some(&json!(1));
    // A pool-spend book with its own procedures plays those. The old spec
    // stays on the book so tables already pinned to it still open.
    let generated = procedures
        && kernels
            .as_ref()
            .is_some_and(|kernels| kernels["host"] == "pool_spend_roll");
    let protocol = kernels
        .as_ref()
        .and_then(|row| row.get("host"))
        .and_then(Value::as_str)
        == Some("quorum_v1");
    // A book of one of these families, on that family's sheet, plays by the family's rules.
    let sheet = &runtime()["authored_families"][profile["family"].as_str().unwrap_or("")];
    let authored = kernels.is_none() && !sheet.is_null() && *sheet == profile["sheet"];
    let steps = procedures && stored;
    let runs = builtin(&id) || kernels.is_some() || authored || pinned || steps;
    profile["engine"] = json!(runs);
    profile["runtime_status"] = json!(if builtin(&id) && !(procedures && stored) {
        "builtin"
    } else if kernels.is_some() && !generated {
        "declarative"
    } else if procedures {
        "procedures"
    } else if pinned || authored {
        "authored"
    } else {
        "book_only"
    });
    if protocol {
        profile["family"] = json!("quorum");
        profile["sheet"] = json!("quorum");
        profile["engine"] = json!(true);
        profile["runtime_status"] = json!("declarative");
    }
    if profile.get("book").is_none_or(|book| *book == json!({})) {
        let family = profile
            .get("family")
            .and_then(Value::as_str)
            .unwrap_or("blank");
        profile["book"] = runtime()["family_books"]
            .get(family)
            .cloned()
            .unwrap_or(json!({}));
    }
    let stored = overlay.and_then(|row| row.get("book"));
    if let Some(stored) = stored.filter(|book| **book != json!({})) {
        let family = profile
            .get("family")
            .and_then(Value::as_str)
            .unwrap_or("blank");
        let template = if builtin(&id) {
            runtime()["profiles"]
                .get(&id)
                .and_then(|row| row.get("book"))
                .cloned()
                .unwrap_or_else(|| {
                    runtime()["family_books"]
                        .get(family)
                        .cloned()
                        .unwrap_or(json!({}))
                })
        } else {
            runtime()["family_books"]
                .get(family)
                .cloned()
                .unwrap_or(json!({}))
        };
        profile["book"] = compose_from(&template, stored);
    }
    fit_layout(profile);
    let revision = revision_of(profile);
    profile["revision"] = json!(revision);
}

fn compose_from(template: &Value, stored: &Value) -> Value {
    let mut book = Map::new();
    let written = stored.as_object().into_iter().flatten();
    let added = written
        .map(|(id, _)| id.as_str())
        .filter(|id| standard_chapter(id).is_none());
    for id in CHAPTERS.iter().map(|(id, _, _)| *id).chain(added) {
        let mut rows = Vec::new();
        if let Some(given) = stored.get(id).and_then(Value::as_array) {
            for raw in given {
                let refer = raw
                    .get("ref")
                    .or_else(|| raw.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if raw.get("ref").is_some() {
                    if let Some(found) = find_entry(&template, refer) {
                        rows.push(found);
                    }
                    continue;
                }
                rows.push(raw.clone());
            }
        }
        book.insert(id.into(), Value::Array(rows));
    }
    Value::Object(book)
}

fn find_entry(book: &Value, id: &str) -> Option<Value> {
    book.as_object()?.values().find_map(|rows| {
        rows.as_array()?
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .cloned()
    })
}

fn project(profile: &Value) -> Result<Book, String> {
    let family = profile
        .get("family")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let says = runtime()["families"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(family.as_str()))
        .and_then(|row| row.get("says").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    let catalog = component_catalog(profile);
    let screens = screens_of(profile, &catalog);
    let mut mechanics = profile.get("rules").cloned().unwrap_or(json!({}));
    if let Some(procedures) = profile.get("procedures") {
        mechanics["procedures"] = procedures.clone();
    }
    if let Some(check) = profile.get("pinned_check").filter(|row| row.is_object()) {
        mechanics["pinned_check"] = check.clone();
    }
    // A rule that says the same as a switch is the one the table reads.
    let flag = |key: &str| {
        let slots = || Some(profile["rules"]["hand_slots"].as_i64()? > 0);
        let ruled = match key {
            "hands" => slots(),
            _ => profile["rules"][key].as_bool(),
        };
        ruled.unwrap_or(profile[key] == true)
    };
    let book = json!({
        "id": profile.get("id").cloned().unwrap_or(json!("")),
        "name": profile.get("name").cloned().unwrap_or(json!("")),
        "family": family,
        "says": if says.is_empty() {
            profile.get("voice").cloned().unwrap_or(json!(""))
        } else {
            json!(says)
        },
        "art": profile.get("art").cloned().unwrap_or(json!("")),
        "credit": profile.get("credit").cloned().unwrap_or(json!({})),
        "runs": profile.get("engine").and_then(Value::as_bool).unwrap_or(false),
        "built_in": builtin(profile.get("id").and_then(Value::as_str).unwrap_or("")),
        "chapters": project_chapters(profile),
        "screens": screens,
        "component_catalog": catalog,
        "revision": profile.get("revision").cloned().unwrap_or(json!("")),
        "flags": {
            "hands": flag("hands"),
            "reactions": flag("reactions"),
            "improvised": flag("improvised"),
            "sanity": flag("sanity"),
            "conditions": flag("conditions"),
        },
        "mechanics": mechanics,
        "wait_lines": profile.get("wait").cloned().unwrap_or(json!({})),
        "ruling_custom": profile.get("ruling_sections").and_then(Value::as_array).is_some_and(|rows| !rows.is_empty()),
        "ruling_sections": profile
            .get("ruling_sections")
            .filter(|value| value.is_array())
            .cloned()
            .unwrap_or_else(|| {
                let sheet = profile.get("sheet").and_then(Value::as_str).unwrap_or("d20");
                runtime()["rulings"]
                    .get(sheet)
                    .cloned()
                    .unwrap_or(json!([]))
            }),
        "kernels": profile.get("kernels").cloned().unwrap_or(Value::Null),
        "runtime_status": profile.get("runtime_status").cloned().unwrap_or(json!("")),
        "procedures_origin": profile.get("procedures_origin").cloned().unwrap_or(json!("none")),
        "procedures_revision": profile.get("procedures_revision").cloned().unwrap_or(json!("")),
        "kit": profile.get("kit").cloned().unwrap_or(json!({})),
        "world": profile.get("world").cloned().unwrap_or(json!({})),
        "advice": profile.get("advice").cloned().unwrap_or(json!([])),
        "cases": profile.get("cases").cloned().unwrap_or(json!([])),
        "forked_from": profile.get("forked_from").cloned().unwrap_or(json!("")),
        "characters": profile.get("characters").cloned().unwrap_or(json!([])),
        "creation": profile.get("creation").cloned().unwrap_or(json!({})),
        "character_library": character_library(profile),
        "character": profile
            .get("character")
            .filter(|value| value.is_object())
            .cloned()
            .unwrap_or(json!({})),
    });
    let mut book: Book = serde_json::from_value(book).map_err(|err| err.to_string())?;
    fit_steps(&mut book);
    Ok(book)
}

fn project_chapters(profile: &Value) -> Vec<Value> {
    let book = profile.get("book").cloned().unwrap_or(json!({}));
    let order = profile
        .get("chapter_order")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| {
            CHAPTERS
                .iter()
                .filter(|(id, _, _)| {
                    book.get(*id)
                        .and_then(Value::as_array)
                        .is_some_and(|rows| !rows.is_empty())
                })
                .map(|(id, _, _)| json!(id))
                .collect()
        });
    let family = profile["family"].as_str().unwrap_or("");
    let families = runtime()["families"].as_array().into_iter().flatten();
    let family = families.clone().find(|row| row["id"] == family);
    let required = |id: &str| {
        let chapters = family.and_then(|row| row["chapters"].as_array());
        let mut chapters = chapters.into_iter().flatten();
        chapters.any(|chapter| chapter["id"] == id && chapter["required"] == true)
    };
    order
        .into_iter()
        .filter_map(|id| {
            let id = id.as_str()?;
            let words = &profile["chapter_words"][id];
            if words.is_null() && standard_chapter(id).is_none() {
                return None;
            }
            let (title, about) = standard_chapter(id).unwrap_or((id, ""));
            let entries = book
                .get(id)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .map(studio_entry)
                .collect::<Vec<_>>();
            Some(json!({
                "id": id,
                "title": words["title"].as_str().unwrap_or(title),
                "about": words["about"].as_str().unwrap_or(about),
                "audience": words["audience"].as_str().unwrap_or(""),
                "required": required(id),
                "entries": entries,
            }))
        })
        .collect()
}

fn studio_entry(entry: Value) -> Value {
    let mut row = entry;
    if row.get("text").is_none() {
        row["text"] = json!("");
    }
    if row.get("runs").is_none() {
        row["runs"] = json!(false);
    }
    if let Some(dice) = row.get("dice").filter(|dice| dice.is_object()).cloned() {
        if let Some(sides) = dice.get("die") {
            row["die_sides"] = json!(sides.to_string().trim_matches('"'));
        }
        if let Some(count) = dice.get("count") {
            row["die_count"] = json!(count.to_string().trim_matches('"'));
        }
        row["dice"] = json!("");
    }
    row
}

fn screens_of(profile: &Value, catalog: &[Value]) -> Value {
    let layout = profile.get("layout").cloned().unwrap_or(json!({}));
    let rail = profile.get("rail").cloned().unwrap_or(json!({}));
    let icons = profile.get("rail_icons").cloned().unwrap_or(json!({}));
    let mut tabs = Vec::new();
    let mut seen = BTreeSet::new();
    for (key, fallback) in RAIL {
        let label = rail.get(*key).and_then(Value::as_str).unwrap_or("");
        if !label.is_empty() {
            tabs.push(json!({"id": key, "label": label, "icon": icons.get(*key).and_then(Value::as_str).unwrap_or("")}));
            seen.insert((*key).to_string());
        } else if *key != "hands" {
            tabs.push(json!({"id": key, "label": fallback, "icon": icons.get(*key).and_then(Value::as_str).unwrap_or("")}));
            seen.insert((*key).to_string());
        }
    }
    if let Some(map) = rail.as_object() {
        for (key, label) in map {
            if seen.contains(key) {
                continue;
            }
            if let Some(label) = label.as_str().filter(|text| !text.is_empty()) {
                tabs.push(json!({"id": key, "label": label, "icon": icons.get(key).and_then(Value::as_str).unwrap_or("")}));
            }
        }
    }
    let zones = runtime()["layout_zones"].clone();
    let mut faces = Map::new();
    faces.insert("rail".into(), Value::Array(tabs));
    for face in ["player", "gm"] {
        let zone_map = zones.get(face).cloned().unwrap_or(json!({}));
        faces.insert(face.into(), screen_zones(&layout, face, &zone_map, catalog));
    }
    Value::Object(faces)
}

fn screen_zones(layout: &Value, face: &str, zones: &Value, catalog: &[Value]) -> Value {
    let source = layout.get(face).cloned().unwrap_or(json!({}));
    let available: BTreeMap<_, _> = catalog
        .iter()
        .filter(|row| row.pointer(&format!("/faces/{face}")).is_some())
        .filter_map(|row| Some((row.get("id")?.as_str()?.to_string(), row.clone())))
        .collect();
    let mut out = Vec::new();
    if let Some(map) = zones.as_object() {
        for (zone, title) in map {
            let blocks = source
                .get(zone)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|id| {
                    let id = id.as_str()?;
                    let row = available.get(id)?;
                    Some(json!({
                        "id": id,
                        "title": row.get("title").cloned().unwrap_or(json!(id)),
                    }))
                })
                .collect::<Vec<_>>();
            out.push(json!({
                "id": zone,
                "title": title.as_str().unwrap_or(zone),
                "blocks": blocks,
            }));
        }
    }
    Value::Array(out)
}

fn component_catalog(profile: &Value) -> Vec<Value> {
    runtime()["component_catalog"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| component_available(profile, row.get("requires").and_then(Value::as_str)))
        .map(|mut row| {
            let hands = profile["hands"] == true;
            let own_tab = row["id"] == "hands" || row["id"] == "journal";
            let zones = row.pointer_mut("/faces/player/zones");
            if let Some(zones) = zones.and_then(Value::as_array_mut) {
                zones.retain(|zone| (hands || zone != "hands") && !(own_tab && zone == "play"));
            }
            row
        })
        .collect()
}

fn component_available(profile: &Value, capability: Option<&str>) -> bool {
    match capability {
        None => true,
        Some("authored") => {
            matches!(
                profile.get("runtime_status").and_then(Value::as_str),
                Some("declarative" | "procedures")
            ) && profile["quorum"] != true
        }
        Some("dicebound") => {
            profile.get("id").and_then(Value::as_str) == Some("dicebound")
                && profile.get("pool").and_then(Value::as_bool) == Some(true)
        }
        Some(flag) => profile.get(flag).and_then(Value::as_bool).unwrap_or(false),
    }
}

fn character_library(profile: &Value) -> Value {
    let id = profile.get("id").and_then(Value::as_str).unwrap_or("");
    let schema = creation_schema(id, profile);
    let shipped = runtime()["shipped"]
        .get(id)
        .cloned()
        .or_else(|| {
            profile
                .get("forked_from")
                .and_then(Value::as_str)
                .and_then(|source| runtime()["shipped"].get(source).cloned())
        })
        .unwrap_or(json!([]));
    let own = profile.get("characters").cloned().unwrap_or(json!([]));
    json!({"schema": schema, "shipped": shipped, "own": own})
}

fn creation_schema(id: &str, profile: &Value) -> Value {
    if let Some(plan) = crate::creation_check::written_plan(profile) {
        return enedi_core::creation_plan::form(plan, &json!({}));
    }
    runtime()["creation"]
        .get(id)
        .cloned()
        .or_else(|| {
            profile
                .get("forked_from")
                .and_then(Value::as_str)
                .and_then(|source| runtime()["creation"].get(source).cloned())
        })
        .or_else(|| {
            profile
                .get("family")
                .and_then(Value::as_str)
                .and_then(|family| runtime()["creation"].get(family).cloned())
        })
        .unwrap_or(json!({"title": "Character", "sections": []}))
}

fn climate_tables(
    world: &Value,
) -> (
    BTreeMap<String, i64>,
    BTreeMap<String, i64>,
    BTreeMap<String, i64>,
    BTreeMap<String, i64>,
) {
    let climates = world
        .get("climates")
        .cloned()
        .unwrap_or_else(default_climates);
    let mut severity = BTreeMap::new();
    let mut vision = BTreeMap::new();
    let mut sanity = BTreeMap::new();
    let mut entry = BTreeMap::new();
    if let Some(map) = climates.as_object() {
        for (key, row) in map {
            let sev = row.get("severity").and_then(Value::as_i64).unwrap_or(0);
            if key != "lit" && sev >= 0 {
                severity.insert(key.clone(), sev);
            }
            vision.insert(
                key.clone(),
                row.get("vision").and_then(Value::as_i64).unwrap_or(0),
            );
            sanity.insert(
                key.clone(),
                row.get("sanity").and_then(Value::as_i64).unwrap_or(0),
            );
            entry.insert(
                key.clone(),
                row.get("entry_heal").and_then(Value::as_i64).unwrap_or(0),
            );
        }
    }
    if severity.is_empty() {
        severity.insert("darkness".into(), 2);
        severity.insert("fog".into(), 1);
        severity.insert("dim".into(), 0);
    }
    vision.entry("lit".into()).or_insert(0);
    (severity, vision, sanity, entry)
}

fn default_climates() -> Value {
    json!({
        "lit": {"severity": -1, "vision": 0, "sanity": 0, "entry_heal": 1},
        "dim": {"severity": 0, "vision": 0, "sanity": 0, "entry_heal": 0},
        "fog": {"severity": 1, "vision": 1, "sanity": -1, "entry_heal": 0, "weather": true},
        "darkness": {"severity": 2, "vision": 2, "sanity": -2, "entry_heal": 0},
        "pitch": {"severity": 3, "vision": 3, "sanity": -3, "entry_heal": 0},
    })
}

fn read_light(
    status: &str,
    sources: &[Value],
    severity: &BTreeMap<String, i64>,
    weather: &[String],
) -> Value {
    let base = light_value(status, severity);
    let layers: Vec<String> = weather
        .iter()
        .filter(|layer| severity.contains_key(layer.as_str()) || *layer == "fog")
        .cloned()
        .collect();
    let mut parts = Vec::new();
    if let Some(base) = base {
        let mut part = json!({"label": status, "light": base});
        if !layers.is_empty() && base > 0 {
            part["light"] = json!(0);
            part["note"] = json!("smothered");
        }
        parts.push(part);
    }
    for layer in &layers {
        parts.push(
            json!({"label": layer, "light": light_value(layer, severity).unwrap_or(0).min(0)}),
        );
    }
    let mut place = base.unwrap_or(0);
    if !layers.is_empty() {
        place = place.min(0);
    }
    for layer in &layers {
        place += light_value(layer, severity).unwrap_or(0).min(0);
    }
    let rows: Vec<Value> = sources
        .iter()
        .filter(|row| row.get("light").and_then(Value::as_i64).unwrap_or(0) > 0)
        .cloned()
        .collect();
    let strongest = rows
        .iter()
        .filter(|row| {
            row.get("held").and_then(Value::as_bool) != Some(true)
                && row.get("lit") != Some(&json!(false))
        })
        .max_by_key(|row| row.get("light").and_then(Value::as_i64).unwrap_or(0))
        .cloned();
    let mut added = 0;
    for row in &rows {
        let light = row.get("light").and_then(Value::as_i64).unwrap_or(0);
        let held = row.get("held").and_then(Value::as_bool).unwrap_or(false);
        let mut part = json!({"label": row.get("name").and_then(Value::as_str).unwrap_or("light"), "light": light, "held": held});
        if row.get("lit") == Some(&json!(false)) {
            part["light"] = json!(0);
            part["note"] = json!("unlit");
        } else if !held && strongest.as_ref() != Some(row) {
            part["light"] = json!(0);
            part["note"] = json!("outshone");
        } else {
            added += light;
        }
        parts.push(part);
    }
    let known = base.is_some() || !layers.is_empty();
    let light = if known { Some(place + added) } else { None };
    json!({
        "status": status,
        "weather": layers,
        "base": base,
        "place": if known { json!(place) } else { Value::Null },
        "sources": rows,
        "source": rows.iter().max_by_key(|row| row.get("light").and_then(Value::as_i64).unwrap_or(0)).cloned(),
        "added": added,
        "parts": parts,
        "light": light,
        "level": if known { json!(level_for(place, added, severity)) } else { json!("") },
    })
}

fn light_value(status: &str, severity: &BTreeMap<String, i64>) -> Option<i64> {
    if status == "lit" {
        return Some(1 - severity.values().copied().min().unwrap_or(0));
    }
    severity.get(status).map(|value| -*value)
}

fn level_for(place: i64, added: i64, severity: &BTreeMap<String, i64>) -> String {
    let lit = light_value("lit", severity).unwrap_or(1);
    if place >= lit {
        return "lit".into();
    }
    let mut by_light = BTreeMap::new();
    for (name, sev) in severity {
        by_light.insert(-*sev, name.clone());
    }
    let floor = by_light.keys().copied().min().unwrap_or(0);
    let top = by_light.keys().copied().max().unwrap_or(0);
    let mut total = (place + added.max(0)).clamp(floor, top);
    while !by_light.contains_key(&total) && total < top {
        total += 1;
    }
    by_light
        .get(&total)
        .cloned()
        .unwrap_or_else(|| "dim".into())
}

fn lit_entry_heal(
    status: &str,
    amount: Option<i64>,
    weather: &[String],
    severity: &BTreeMap<String, i64>,
) -> i64 {
    if status != "lit" {
        return 0;
    }
    let heal = amount.unwrap_or(1);
    let place = {
        let mut total = light_value(status, severity).unwrap_or(0);
        if !weather.is_empty() {
            total = total.min(0);
        }
        for layer in weather {
            total += light_value(layer, severity).unwrap_or(0).min(0);
        }
        total
    };
    if level_for(place, 0, severity) == "lit" {
        heal
    } else {
        0
    }
}

fn kernel_object<'a>(
    value: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{path}: expected an object"))?;
    for key in required {
        if !object.contains_key(*key) {
            return Err(format!("{path}.{key}: required"));
        }
    }
    for key in object.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(format!("{path}.{key}: unknown field"));
        }
    }
    Ok(object)
}

fn kernel_integer(value: &Value, path: &str, minimum: i64, maximum: i64) -> Result<i64, String> {
    let number = value
        .as_i64()
        .ok_or_else(|| format!("{path}: expected an integer from {minimum} to {maximum}"))?;
    if !(minimum..=maximum).contains(&number) {
        return Err(format!(
            "{path}: expected an integer from {minimum} to {maximum}"
        ));
    }
    Ok(number)
}

fn kernel_choice(value: &Value, path: &str, choices: &[&str]) -> Result<(), String> {
    let text = value.as_str().unwrap_or("");
    if !choices.contains(&text) {
        return Err(format!("{path}: expected one of {}", choices.join(", ")));
    }
    Ok(())
}

fn kernel_id(value: &str) -> bool {
    let mut chars = value.chars();
    matches!(chars.next(), Some(ch) if ch.is_ascii_lowercase())
        && value.len() <= 32
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

fn kernel_rows<'a>(
    rows: &'a Value,
    path: &str,
    minimum: usize,
) -> Result<Vec<(String, &'a Value)>, String> {
    let list = rows
        .as_array()
        .filter(|rows| (minimum..=32).contains(&rows.len()))
        .ok_or_else(|| format!("{path}: expected {minimum}–32 entries"))?;
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for (index, row) in list.iter().enumerate() {
        let where_ = format!("{path}[{index}]");
        let key = row.get("id").and_then(Value::as_str).unwrap_or("");
        if !kernel_id(key) {
            return Err(format!("{where_}.id: expected a lowercase identifier"));
        }
        if !seen.insert(key.to_string()) {
            return Err(format!("{where_}.id: duplicate identifier"));
        }
        let name = row.get("label").and_then(Value::as_str).unwrap_or("");
        if name.trim().is_empty() || name.len() > 80 {
            return Err(format!("{where_}.label: expected 1–80 characters"));
        }
        out.push((where_, row));
    }
    Ok(out)
}

fn kernel_limits(
    rows: &Value,
    path: &str,
    typed: bool,
    minimum: usize,
) -> Result<BTreeMap<String, i64>, String> {
    let mut limits = BTreeMap::new();
    for (path, row) in kernel_rows(rows, path, minimum)? {
        let required = if typed {
            &["id", "label", "initial", "maximum", "kind"][..]
        } else {
            &["id", "label", "initial", "maximum"][..]
        };
        kernel_object(row, &path, required, &[])?;
        if typed {
            kernel_choice(
                row.get("kind").unwrap_or(&Value::Null),
                &format!("{path}.kind"),
                &["track", "clock"],
            )?;
        }
        let maximum = kernel_integer(
            row.get("maximum").unwrap_or(&Value::Null),
            &format!("{path}.maximum"),
            1,
            1000,
        )?;
        kernel_integer(
            row.get("initial").unwrap_or(&Value::Null),
            &format!("{path}.initial"),
            0,
            maximum,
        )?;
        limits.insert(
            row.get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            maximum,
        );
    }
    Ok(limits)
}

fn kernel_amounts(
    value: &Value,
    path: &str,
    allowed: &BTreeMap<String, i64>,
    noun: &str,
) -> Result<(), String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{path}: expected a {noun} map"))?;
    for (key, amount) in object {
        let Some(limit) = allowed.get(key) else {
            return Err(format!("{path}.{key}: unknown {noun}"));
        };
        kernel_integer(amount, &format!("{path}.{key}"), 1, *limit)?;
    }
    Ok(())
}

fn kernel_effect(
    effect: &Value,
    path: &str,
    resources: &BTreeMap<String, i64>,
    tracks: &BTreeMap<String, i64>,
) -> Result<(), String> {
    kernel_object(effect, path, &["kind"], &["resource", "track", "amount"])?;
    let kind = effect.get("kind").and_then(Value::as_str).unwrap_or("");
    kernel_choice(
        effect.get("kind").unwrap_or(&Value::Null),
        &format!("{path}.kind"),
        &["none", "adjust", "adjust_track"],
    )?;
    if kind == "none" {
        kernel_object(effect, path, &["kind"], &[])?;
        return Ok(());
    }
    let (key, limits) = if kind == "adjust" {
        ("resource", resources)
    } else {
        ("track", tracks)
    };
    kernel_object(effect, path, &["kind", key, "amount"], &[])?;
    let name = effect.get(key).and_then(Value::as_str).unwrap_or("");
    if !limits.contains_key(name) {
        return Err(format!(
            "{path}.{key}: expected one of {}",
            limits.keys().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    kernel_integer(
        effect.get("amount").unwrap_or(&Value::Null),
        &format!("{path}.amount"),
        -1000,
        1000,
    )?;
    Ok(())
}

fn kernel_id_list(
    value: &Value,
    path: &str,
    allowed: &[&str],
    minimum: usize,
) -> Result<(), String> {
    let list = value
        .as_array()
        .ok_or_else(|| format!("{path}: expected {minimum}–{} entries", allowed.len()))?;
    if !(minimum..=allowed.len()).contains(&list.len()) {
        return Err(format!(
            "{path}: expected {minimum}–{} entries",
            allowed.len()
        ));
    }
    let mut seen = BTreeSet::new();
    for (index, key) in list.iter().enumerate() {
        kernel_choice(key, &format!("{path}[{index}]"), allowed)?;
        let text = key.as_str().unwrap_or("");
        if !seen.insert(text.to_string()) {
            return Err(format!("{path}[{index}]: duplicate identifier"));
        }
    }
    Ok(())
}

fn validate_struggle(
    value: &Value,
    resources: &BTreeMap<String, i64>,
    tracks: &BTreeMap<String, i64>,
    action_ids: &mut BTreeSet<String>,
) -> Result<(), String> {
    let path = "kernels.card_struggle";
    kernel_object(
        value,
        path,
        &["icons", "hand", "cards"],
        &["opposition_hand"],
    )?;
    let icons = ["skull", "elder_sign", "tentacle", "scroll"];
    kernel_id_list(
        value.get("icons").unwrap_or(&Value::Null),
        &format!("{path}.icons"),
        &icons,
        1,
    )?;
    let icon_names: Vec<&str> = value
        .get("icons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut card_ids = Vec::new();
    for (where_, card) in kernel_rows(
        value.get("cards").unwrap_or(&Value::Null),
        &format!("{path}.cards"),
        1,
    )? {
        kernel_object(card, &where_, &["id", "label", "icons", "plays"], &[])?;
        let card_id = card
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        card_ids.push(card_id);
        let icon_limits = icon_names
            .iter()
            .map(|icon| ((*icon).to_string(), 9))
            .collect::<BTreeMap<_, _>>();
        kernel_amounts(
            card.get("icons").unwrap_or(&Value::Null),
            &format!("{where_}.icons"),
            &icon_limits,
            "icon",
        )?;
        if card
            .get("icons")
            .and_then(Value::as_object)
            .is_none_or(|icons| icons.is_empty())
        {
            return Err(format!("{where_}.icons: expected at least one icon"));
        }
        for (at, play) in kernel_rows(
            card.get("plays").unwrap_or(&Value::Null),
            &format!("{where_}.plays"),
            0,
        )? {
            kernel_object(
                play,
                &at,
                &[
                    "id",
                    "label",
                    "icon",
                    "icon_cost",
                    "cost",
                    "win",
                    "tie",
                    "loss",
                ],
                &[],
            )?;
            let play_id = play.get("id").and_then(Value::as_str).unwrap_or("");
            if !action_ids.insert(play_id.to_string()) {
                return Err(format!("{at}.id: duplicate action identifier"));
            }
            let card_icons: Vec<&str> = card
                .get("icons")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(key, _)| key.as_str())
                .collect();
            kernel_choice(
                play.get("icon").unwrap_or(&Value::Null),
                &format!("{at}.icon"),
                &card_icons,
            )?;
            let icon = play.get("icon").and_then(Value::as_str).unwrap_or("");
            let icon_max = card
                .pointer(&format!("/icons/{icon}"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            kernel_integer(
                play.get("icon_cost").unwrap_or(&Value::Null),
                &format!("{at}.icon_cost"),
                1,
                icon_max,
            )?;
            kernel_amounts(
                play.get("cost").unwrap_or(&Value::Null),
                &format!("{at}.cost"),
                resources,
                "resource",
            )?;
            for branch in ["win", "tie", "loss"] {
                kernel_effect(
                    play.get(branch).unwrap_or(&Value::Null),
                    &format!("{at}.{branch}"),
                    resources,
                    tracks,
                )?;
            }
        }
    }
    let card_refs: Vec<&str> = card_ids.iter().map(String::as_str).collect();
    kernel_id_list(
        value.get("hand").unwrap_or(&Value::Null),
        &format!("{path}.hand"),
        &card_refs,
        1,
    )?;
    if let Some(hand) = value.get("opposition_hand") {
        kernel_id_list(hand, &format!("{path}.opposition_hand"), &card_refs, 0)?;
    }
    Ok(())
}

fn protocol_fields<'a>(
    value: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a Map<String, Value>, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("{path} must be an object"))?;
    let missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|key| !object.contains_key(*key))
        .collect();
    if !missing.is_empty() {
        return Err(format!("{path} is missing {}", missing.join(", ")));
    }
    let extra: Vec<String> = object
        .keys()
        .filter(|key| !required.contains(&key.as_str()) && !optional.contains(&key.as_str()))
        .cloned()
        .collect();
    if !extra.is_empty() {
        return Err(format!("{path} has unknown fields: {}", extra.join(", ")));
    }
    Ok(object)
}

fn protocol_integer(value: &Value, path: &str, minimum: i64) -> Result<i64, String> {
    let number = value
        .as_i64()
        .filter(|number| *number >= minimum)
        .ok_or_else(|| format!("{path} must be an integer >= {minimum}"))?;
    Ok(number)
}

fn validate_protocol(value: &Value) -> Result<(), String> {
    let path = "kernels.protocol";
    protocol_fields(value, path, &["id", "moves", "win", "lose"], &[])?;
    if value.get("id").and_then(Value::as_str) != Some("quorum_v1") {
        return Err(format!("{path}.id must be quorum_v1"));
    }
    let moves = value
        .get("moves")
        .and_then(Value::as_array)
        .ok_or_else(|| format!("{path}.moves must be a list"))?;
    let known = [
        "cite",
        "challenge",
        "revise",
        "propose",
        "retrieve",
        "seal",
        "pass",
    ];
    let mut seen = BTreeSet::new();
    let mut bound = BTreeSet::new();
    for (index, item) in moves.iter().enumerate() {
        let row_path = format!("{path}.moves[{index}]");
        protocol_fields(item, &row_path, &["id", "cost"], &["discounts", "op"])?;
        let move_id = item.get("id").and_then(Value::as_str).unwrap_or("");
        // A move that names its Frame operation may be called anything.
        let op = item.get("op").map(|op| op.as_str().unwrap_or(""));
        if let Some(op) = op {
            if !crate::model::quorum_move_key(move_id) || !seen.insert(move_id.to_string()) {
                return Err(format!("{row_path}.id must be a unique move key"));
            }
            if !crate::model::FRAME_OPS.contains(&op) {
                return Err(format!("{row_path}.op must be a Frame operation"));
            }
            bound.insert(op);
        } else if !known.contains(&move_id) || !seen.insert(move_id.to_string()) {
            return Err(format!("{row_path}.id must be a known, unique Quorum move"));
        }
        let cost_path = format!("{row_path}.cost");
        protocol_fields(
            item.get("cost").unwrap_or(&Value::Null),
            &cost_path,
            &["Attention"],
            &[],
        )?;
        let attention = protocol_integer(
            item.pointer("/cost/Attention").unwrap_or(&Value::Null),
            &format!("{cost_path}.Attention"),
            0,
        )?;
        if let Some(discounts) = item.get("discounts") {
            let discount_path = format!("{row_path}.discounts");
            let discounted = match op {
                Some(op) => crate::model::DISCOUNT_OPS.contains(&op),
                None => matches!(move_id, "challenge" | "propose"),
            };
            if !discounted {
                return Err(format!(
                    "{discount_path} is only supported for Challenge or Propose"
                ));
            }
            let roles = ["composer", "critic", "scout"];
            let object = protocol_fields(discounts, &discount_path, &[], &roles)?;
            for (role, amount) in object {
                let amount = protocol_integer(amount, &format!("{discount_path}.{role}"), 0)?;
                if amount > attention {
                    return Err(format!(
                        "{discount_path}.{role} must not exceed the move cost"
                    ));
                }
            }
        }
    }
    if !bound.is_empty() {
        if moves.iter().any(|row| row.get("op").is_none()) {
            return Err(format!("{path}.moves must bind an operation on every move"));
        }
        if bound.len() != moves.len() || bound.len() != crate::model::FRAME_OPS.len() {
            return Err(format!("{path}.moves must bind each Frame operation once"));
        }
    } else if seen.len() != known.len() {
        let missing: Vec<&str> = known
            .iter()
            .copied()
            .filter(|move_id| !seen.contains(*move_id))
            .collect();
        return Err(format!("{path}.moves is missing: {}", missing.join(", ")));
    }
    let win_path = format!("{path}.win");
    protocol_fields(
        value.get("win").unwrap_or(&Value::Null),
        &win_path,
        &["min_seals", "max_open_challenges"],
        &[],
    )?;
    let min_seals = value.pointer("/win/min_seals").unwrap_or(&Value::Null);
    if min_seals.as_str() != Some("all") {
        protocol_integer(min_seals, &format!("{win_path}.min_seals"), 1)?;
    }
    let max_open = value
        .pointer("/win/max_open_challenges")
        .unwrap_or(&Value::Null);
    if !max_open.is_null() {
        protocol_integer(max_open, &format!("{win_path}.max_open_challenges"), 0)?;
    }
    let lose_path = format!("{path}.lose");
    protocol_fields(
        value.get("lose").unwrap_or(&Value::Null),
        &lose_path,
        &["ticks_lte", "drift_gte"],
        &[],
    )?;
    protocol_integer(
        value.pointer("/lose/ticks_lte").unwrap_or(&Value::Null),
        &format!("{lose_path}.ticks_lte"),
        0,
    )?;
    protocol_integer(
        value.pointer("/lose/drift_gte").unwrap_or(&Value::Null),
        &format!("{lose_path}.drift_gte"),
        1,
    )?;
    Ok(())
}

fn validate_kernel(value: &Value) -> Result<Value, String> {
    kernel_object(
        value,
        "kernels",
        &["version", "host"],
        &[
            "resources",
            "actions",
            "tracks",
            "card_struggle",
            "protocol",
        ],
    )?;
    kernel_integer(
        value.get("version").unwrap_or(&Value::Null),
        "kernels.version",
        1,
        1,
    )?;
    kernel_choice(
        value.get("host").unwrap_or(&Value::Null),
        "kernels.host",
        &["pool_spend_roll", "quorum_v1"],
    )?;
    if value.get("host").and_then(Value::as_str) == Some("quorum_v1") {
        kernel_object(value, "kernels", &["version", "host", "protocol"], &[])?;
        validate_protocol(value.get("protocol").unwrap_or(&Value::Null))?;
        return Ok(value.clone());
    }
    kernel_object(
        value,
        "kernels",
        &["version", "host", "resources", "actions"],
        &["tracks", "card_struggle"],
    )?;
    let minimum = if value.get("card_struggle").is_some() {
        0
    } else {
        1
    };
    let resources = kernel_limits(
        value.get("resources").unwrap_or(&Value::Null),
        "kernels.resources",
        false,
        minimum,
    )?;
    let tracks = if let Some(rows) = value.get("tracks") {
        kernel_limits(rows, "kernels.tracks", true, 1)?
    } else {
        BTreeMap::new()
    };
    let mut action_ids = BTreeSet::new();
    for (path, row) in kernel_rows(
        value.get("actions").unwrap_or(&Value::Null),
        "kernels.actions",
        minimum,
    )? {
        kernel_object(
            row,
            &path,
            &["id", "label", "target", "cost"],
            &["hit", "roll", "miss"],
        )?;
        action_ids.insert(
            row.get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        );
        kernel_choice(
            row.get("target").unwrap_or(&Value::Null),
            &format!("{path}.target"),
            &["self", "actor"],
        )?;
        kernel_amounts(
            row.get("cost").unwrap_or(&Value::Null),
            &format!("{path}.cost"),
            &resources,
            "resource",
        )?;
        let roll = row.get("roll");
        if let Some(roll) = roll {
            kernel_object(
                roll,
                &format!("{path}.roll"),
                &["sides"],
                &["threshold", "outcomes"],
            )?;
            kernel_integer(
                roll.get("sides").unwrap_or(&Value::Null),
                &format!("{path}.roll.sides"),
                2,
                100,
            )?;
        }
        if let Some(roll) = roll.filter(|roll| roll.get("outcomes").is_some()) {
            kernel_object(roll, &format!("{path}.roll"), &["sides", "outcomes"], &[])?;
            kernel_object(row, &path, &["id", "label", "target", "cost", "roll"], &[])?;
            let sides = roll.get("sides").and_then(Value::as_i64).unwrap_or(0);
            let mut covered = BTreeSet::new();
            for (at, band) in kernel_rows(
                roll.get("outcomes").unwrap_or(&Value::Null),
                &format!("{path}.roll.outcomes"),
                1,
            )? {
                kernel_object(band, &at, &["id", "label", "min", "max", "effect"], &[])?;
                let min = kernel_integer(
                    band.get("min").unwrap_or(&Value::Null),
                    &format!("{at}.min"),
                    1,
                    sides,
                )?;
                let max = kernel_integer(
                    band.get("max").unwrap_or(&Value::Null),
                    &format!("{at}.max"),
                    min,
                    sides,
                )?;
                for face in min..=max {
                    if !covered.insert(face) {
                        return Err(format!("{at}: outcome ranges overlap"));
                    }
                }
                kernel_effect(
                    band.get("effect").unwrap_or(&Value::Null),
                    &format!("{at}.effect"),
                    &resources,
                    &tracks,
                )?;
            }
            if covered.len() as i64 != sides {
                return Err(format!(
                    "{path}.roll.outcomes: each die face needs an outcome"
                ));
            }
            continue;
        }
        if row.get("hit").is_none() {
            return Err(format!("{path}.hit: required"));
        }
        if let Some(roll) = roll {
            kernel_object(roll, &format!("{path}.roll"), &["sides", "threshold"], &[])?;
            let sides = roll.get("sides").and_then(Value::as_i64).unwrap_or(0);
            kernel_integer(
                roll.get("threshold").unwrap_or(&Value::Null),
                &format!("{path}.roll.threshold"),
                1,
                sides,
            )?;
        } else if row.get("miss").is_some() {
            return Err(format!("{path}.miss: requires a roll"));
        }
        for branch in ["hit", "miss"] {
            if let Some(effect) = row.get(branch) {
                kernel_effect(effect, &format!("{path}.{branch}"), &resources, &tracks)?;
            }
        }
    }
    if let Some(struggle) = value.get("card_struggle") {
        validate_struggle(struggle, &resources, &tracks, &mut action_ids)?;
    }
    if action_ids.is_empty() {
        return Err("kernels.actions: at least one action or card play is required".into());
    }
    Ok(value.clone())
}

fn sample_kernel_state(spec: &Value) -> Value {
    let mut balances = Map::new();
    let mut tracks = Map::new();
    for actor in ["player", "sample_target"] {
        let mut resources = Map::new();
        for row in spec
            .get("resources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                resources.insert(id.into(), row.get("initial").cloned().unwrap_or(json!(0)));
            }
        }
        balances.insert(actor.into(), Value::Object(resources));
        if let Some(rows) = spec.get("tracks").and_then(Value::as_array) {
            let mut values = Map::new();
            for row in rows {
                if let Some(id) = row.get("id").and_then(Value::as_str) {
                    values.insert(id.into(), row.get("initial").cloned().unwrap_or(json!(0)));
                }
            }
            tracks.insert(actor.into(), Value::Object(values));
        }
    }
    let mut state = json!({"balances": balances});
    if !tracks.is_empty() {
        state["tracks"] = Value::Object(tracks);
    }
    if let Some(struggle) = spec.get("card_struggle") {
        state["hands"] = json!({
            "player": struggle.get("hand").cloned().unwrap_or(json!([])),
            "sample_target": struggle.get("opposition_hand").cloned().unwrap_or(json!([])),
        });
    }
    state
}

fn quorum_cost(protocol: &Value, action: &str, role: &str) -> i64 {
    let Some(row) = protocol
        .get("moves")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(action))
    else {
        return 0;
    };
    let cost = row
        .pointer("/cost/Attention")
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let discount = row
        .pointer(&format!("/discounts/{role}"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    (cost - discount).max(0)
}

fn written_book(chapters: &Value, current: &Value) -> Result<Value, String> {
    let rows = chapters.as_array().ok_or("Expected a list of chapters.")?;
    let mut written = Map::new();
    let mut seen = BTreeSet::new();
    for chapter in rows {
        let chapter_id = chapter.get("id").and_then(Value::as_str).unwrap_or("");
        if !valid_id(chapter_id) || written.contains_key(chapter_id) {
            return Err(format!("Unknown or repeated chapter: {chapter_id}"));
        }
        let entries = chapter
            .get("entries")
            .and_then(Value::as_array)
            .ok_or("A chapter needs entries.")?;
        if entries.len() > 60 {
            return Err("A chapter can contain at most 60 entries.".into());
        }
        let mut out = Vec::new();
        for edit in entries {
            let entry_id = edit.get("id").and_then(Value::as_str).unwrap_or("");
            if entry_id.is_empty() || !seen.insert(entry_id.to_string()) {
                return Err(format!("Invalid or repeated entry ID: {entry_id}"));
            }
            if edit.get("locked").and_then(Value::as_bool) == Some(true)
                || edit.get("runs").and_then(Value::as_bool) == Some(true)
            {
                out.push(json!({"ref": entry_id}));
                continue;
            }
            out.push(edit.clone());
        }
        written.insert(chapter_id.into(), Value::Array(out));
    }
    let _ = current;
    Ok(Value::Object(written))
}

fn standard_chapter(id: &str) -> Option<(&'static str, &'static str)> {
    CHAPTERS
        .iter()
        .find(|(chapter, _, _)| *chapter == id)
        .map(|(_, title, about)| (*title, *about))
}

/// The order the author gave the chapters, and what they changed about each:
/// its title, its opening line, and who may read it.
fn chapter_words(chapters: &Value) -> Result<(Vec<String>, Map<String, Value>), String> {
    let mut order = Vec::new();
    let mut words = Map::new();
    for chapter in chapters.as_array().into_iter().flatten() {
        let text = |key: &str| chapter[key].as_str().unwrap_or("").trim();
        let id = text("id");
        let (title, about) = standard_chapter(id).unwrap_or_default();
        let audience = text("audience");
        if !matches!(audience, "" | "player" | "gm") {
            return Err(format!(
                "{id}: a chapter is for players, the GM, or everyone."
            ));
        }
        let mut row = Map::new();
        for (key, value, usual) in [
            ("title", text("title"), title),
            ("about", text("about"), about),
            ("audience", audience, ""),
        ] {
            if value != usual {
                row.insert(key.into(), json!(value));
            }
        }
        if text("title").is_empty() {
            return Err(format!("{id}: a chapter needs a title."));
        }
        if !row.is_empty() {
            words.insert(id.into(), Value::Object(row));
        }
        order.push(id.to_string());
    }
    Ok((order, words))
}

fn layout_from_screens(screens: &Value) -> Value {
    let mut layout = Map::new();
    for face in ["player", "gm"] {
        let mut zones = Map::new();
        for zone in screens
            .get(face)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = zone.get("id").and_then(Value::as_str).unwrap_or("");
            let blocks = zone
                .get("blocks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|block| block.get("id").and_then(Value::as_str).map(|id| json!(id)))
                .collect::<Vec<_>>();
            zones.insert(id.into(), Value::Array(blocks));
        }
        layout.insert(face.into(), Value::Object(zones));
    }
    Value::Object(layout)
}

fn rail_from_screens(screens: &Value) -> Result<(Value, Value), String> {
    let Some(tabs) = screens.get("rail") else {
        return Ok((json!({}), json!({})));
    };
    let tabs = tabs
        .as_array()
        .ok_or("screens.rail must be a list of tabs.")?;
    let mut rail = Map::new();
    let mut icons = Map::new();
    for tab in tabs {
        let id = tab.get("id").and_then(Value::as_str).unwrap_or("").trim();
        let label = tab
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if id.is_empty() || label.is_empty() {
            continue;
        }
        rail.insert(id.into(), json!(label));
        if let Some(icon) = tab
            .get("icon")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
        {
            icons.insert(id.into(), json!(icon));
        }
    }
    Ok((Value::Object(rail), Value::Object(icons)))
}

fn chapter_ids(book: &Value) -> Vec<String> {
    CHAPTERS
        .iter()
        .filter(|(id, _, _)| book.get(*id).is_some())
        .map(|(id, _, _)| (*id).to_string())
        .collect()
}

fn stored_overlay(profile: &Value) -> Result<String, String> {
    let mut stored = profile.clone();
    if let Some(map) = stored.as_object_mut() {
        map.remove("revision");
        map.remove("engine");
        map.remove("runtime_status");
        map.remove("help");
        map.remove("book_plan");
        map.remove("mechanic_catalogue");
    }
    let text = serde_json::to_string_pretty(&stored).map_err(|err| err.to_string())?;
    Ok(text + "\n")
}

/// The host's rules files, as this process or page last saw them.
#[cfg(not(target_arch = "wasm32"))]
fn overlays() -> BTreeMap<String, String> {
    texts(&rules_file::shelf(&overlay_dir()))
}

#[cfg(target_arch = "wasm32")]
fn overlays() -> BTreeMap<String, String> {
    held()
        .lock()
        .map(|held| held.clone())
        .unwrap_or_else(|held| held.into_inner().clone())
}

#[cfg(target_arch = "wasm32")]
fn held() -> &'static Mutex<BTreeMap<String, String>> {
    static HELD: OnceLock<Mutex<BTreeMap<String, String>>> = OnceLock::new();
    HELD.get_or_init(|| Mutex::new(host_overlays()))
}

/// A guest's page may not read the host's library. It gets the shipped rules.
#[cfg(target_arch = "wasm32")]
fn host_overlays() -> BTreeMap<String, String> {
    crate::net::table_json::<Value>("GET", "/api/studio/rules", None)
        .map(|shelf| texts(&shelf))
        .unwrap_or_else(|_| shipped_rules().clone())
}

fn texts(shelf: &Value) -> BTreeMap<String, String> {
    shelf["overlays"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, text)| Some((id.clone(), text.as_str()?.to_string())))
        .collect()
}

fn overlay_hashes() -> Map<String, Value> {
    overlays()
        .into_iter()
        .map(|(id, text)| (id, json!(digest(&text))))
        .collect()
}

fn digest(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn overlay_ids() -> Vec<String> {
    overlays().into_keys().collect()
}

fn write_overlay(id: &str, profile: &Value) -> Result<(), String> {
    write_text(id, &stored_overlay(profile)?)
}

fn write_text(id: &str, text: &str) -> Result<(), String> {
    let body = json!({"id": id, "text": text, "revision": overlay_hashes().get(id)});
    #[cfg(not(target_arch = "wasm32"))]
    rules_file::save(&overlay_dir(), &body)?;
    #[cfg(target_arch = "wasm32")]
    send_overlay("/api/studio/rules", &body)?;
    Ok(())
}

/// Take a ruleset's file away, when it has one.
pub fn forget(id: &str) -> Result<(), String> {
    if overlays().contains_key(id) {
        remove_overlay(id)?;
    }
    Ok(())
}

fn remove_overlay(id: &str) -> Result<(), String> {
    let body = json!({"id": id, "revision": overlay_hashes().get(id)});
    #[cfg(not(target_arch = "wasm32"))]
    rules_file::remove(&overlay_dir(), &body)?;
    #[cfg(target_arch = "wasm32")]
    send_overlay("/api/studio/rules-reset", &body)?;
    Ok(())
}

/// Whether the host accepts the change or refuses it, this page then holds what
/// the host holds.
#[cfg(target_arch = "wasm32")]
fn send_overlay(route: &str, body: &Value) -> Result<(), String> {
    let sent = crate::net::table_json::<Value>("POST", route, Some(body));
    if let Ok(mut held) = held().lock() {
        *held = host_overlays();
    }
    sent.map(|_| ())
}

fn read_overlay(id: &str) -> Option<Value> {
    if !valid_id(id) {
        return None;
    }
    #[cfg(not(target_arch = "wasm32"))]
    let text = std::fs::read_to_string(overlay_dir().join(format!("{id}.json"))).ok()?;
    #[cfg(target_arch = "wasm32")]
    let text = overlays().remove(id)?;
    serde_json::from_str(&text).ok()
}

fn revision_of(profile: &Value) -> String {
    let mut body = profile.clone();
    if let Some(map) = body.as_object_mut() {
        map.remove("revision");
    }
    let text = serde_json::to_string(&body).unwrap_or_default();
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn builtin(id: &str) -> bool {
    runtime()["builtin_ids"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| row.as_str() == Some(id))
}

fn family_ids() -> BTreeSet<String> {
    runtime()["families"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn family_sheet(family: &str) -> String {
    runtime()["families"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(family))
        .and_then(|row| row.get("sheet").and_then(Value::as_str))
        .unwrap_or("written")
        .to_string()
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    matches!(chars.next(), Some(ch) if ch.is_ascii_lowercase())
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        && id.len() <= 32
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Someone's own rulebook on the shelf changes nothing about the shipped ones.
    #[test]
    fn a_shipped_rulebook_is_whole_beside_one_of_your_own() {
        let dir = std::env::temp_dir().join(format!("studio-shelf-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (id, text) in shipped_rules() {
            std::fs::write(dir.join(format!("{id}.json")), text).unwrap();
        }
        in_overlay(&dir, || {
            let blank = json!({"id": "own-house", "name": "Own House", "family": "blank"});
            save_draft(&blank, false).unwrap();
            let (_, books, _) = load();
            let book = |id: &str| books.iter().find(|book| book.id == id).unwrap();
            assert_eq!(books.len(), shipped_rules().len() + 1);
            for id in shipped_rules().keys() {
                let book = book(id);
                let shown = serde_json::to_value(book).unwrap();
                let playable = shown["mechanics"]["procedures"].is_object();
                assert_eq!(book.runs, playable || book.built_in, "{id}");
                assert!(shown["world"]["climates"]["fog"].is_object(), "{id}");
                assert!(shown["wait_lines"]["look"].is_string(), "{id}");
                assert!(
                    !shown["kit"]["kinds"].as_array().unwrap().is_empty(),
                    "{id}"
                );
                let zones = shown["screens"]["player"].as_array().unwrap();
                let journal = zones.iter().find(|zone| zone["id"] == "journal").unwrap();
                assert_eq!(journal["blocks"][0]["id"], "journal", "{id}");
            }
            // Cards that only a shipped scenario names, and a sheet with its own fields.
            assert!(book("dicebound").kit.items.contains_key("harbour-chart"));
            assert!(book("ember-lite").kit.npcs.contains_key("wren"));
            assert!(book("vampire-masquerade").kit.npcs.contains_key("witness"));
            let vampire = serde_json::to_value(book("vampire-masquerade")).unwrap();
            assert_eq!(vampire["mechanics"]["ones_cancel"], true);
            let foes = &vampire["kit"]["kinds"].as_array().unwrap()[2]["fields"];
            assert!(foes.as_array().unwrap().contains(&json!("soak")), "{foes}");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saved_tests_of_a_rule_stay_with_the_book_and_can_be_cleared() {
        let dir = std::env::temp_dir().join(format!("studio-cases-{}", std::process::id()));
        in_overlay(&dir, || {
            let blank = json!({"id": "case-house", "name": "Case House", "family": "blank"});
            let made = save_draft(&blank, false).unwrap();
            assert!(made.cases.is_empty());
            let mut draft = serde_json::to_value(&made).unwrap();
            let case = json!({"id": "one", "rule": "procedures.search",
                "last": {"status": "passed", "basis": "abc"}});
            draft["cases"] = json!([case]);
            save_draft(&draft, false).unwrap();
            let opened = || {
                let (_, books, _) = load();
                books
                    .into_iter()
                    .find(|book| book.id == "case-house")
                    .unwrap()
            };
            assert_eq!(opened().cases, [case]);
            let mut draft = serde_json::to_value(opened()).unwrap();
            draft["cases"] = json!([]);
            save_draft(&draft, false).unwrap();
            assert!(opened().cases.is_empty());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_written_check_survives_saving_and_makes_a_blank_book_playable() {
        let dir = std::env::temp_dir().join(format!("studio-pinned-check-{}", std::process::id()));
        in_overlay(&dir, || {
            let blank = json!({"id": "pin-house", "name": "Pin House", "family": "blank"});
            let made = save_draft(&blank, false).unwrap();
            assert_eq!(made.runtime_status, "book_only");
            assert!(!made.runs);
            let mut draft = serde_json::to_value(&made).unwrap();
            draft["mechanics"]["pinned_check"] = json!({"version": 1, "setup": [["target", 4]]});
            let saved = save_draft(&draft, false).unwrap();
            assert_eq!(saved.runtime_status, "authored");
            assert!(saved.runs);
            let (_, books, _) = load();
            let opened = books.iter().find(|book| book.id == "pin-house").unwrap();
            let mut draft = serde_json::to_value(opened).unwrap();
            assert_eq!(draft["mechanics"]["pinned_check"]["setup"][0][1], 4);
            draft["mechanics"]["pinned_check"] = json!({"version": 2});
            assert!(save_draft(&draft, false).is_err());
            draft["mechanics"]["pinned_check"] = Value::Null;
            let cleared = save_draft(&draft, false).unwrap();
            assert_eq!(cleared.runtime_status, "book_only");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A ruleset file whose book holds the rule itself, as earlier versions wrote it.
    #[test]
    fn requirement_23_a_rule_written_in_the_book_opens_in_the_engine() {
        let dir = std::env::temp_dir().join(format!("studio-adopt-{}", std::process::id()));
        in_overlay(&dir, || {
            let profile = json!({
                "id": "old-book", "name": "Old Book", "family": "blank",
                "book": {"play": [{
                    "id": "mark", "kind": "rule", "title": "Mark", "text": "Make a mark.",
                    "procedure": {"steps": [{"op": "emit", "event": "marked", "for": "narrative"}]},
                }]},
            });
            write_overlay("old-book", &profile).unwrap();
            let (_, books, _) = load();
            let book = books.iter().find(|book| book.id == "old-book").unwrap();
            assert_eq!(book.runtime_status, "procedures");
            assert_eq!(book.procedures_origin, "book");
            let document = &book.mechanics["procedures"];
            assert_eq!(document["procedures"][0]["id"], "mark");
            assert_eq!(document["presents"]["studio_book"]["mark"]["entry"], "mark");
            save(book, false).unwrap();
            let stored = read_overlay("old-book").unwrap();
            assert_eq!(stored["procedures"]["procedures"][0]["id"], "mark");
            assert_eq!(stored["book"]["play"][0]["text"], "Make a mark.");
            assert!(stored["book"]["play"][0].get("procedure").is_none());
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_renamed_move_needs_its_operation() {
        let mut spec = runtime()["kernel_catalog"]["templates"]["quorum_v1"].clone();
        let moves = spec["protocol"]["moves"].as_array_mut().unwrap();
        moves[0]["id"] = json!("lodge");
        assert!(validate_kernel(&spec).is_ok());
        let op = spec["protocol"]["moves"][0]["op"].take();
        assert!(validate_kernel(&spec).is_err());
        spec["protocol"]["moves"][0]["op"] = json!("wait");
        assert!(validate_kernel(&spec).unwrap_err().contains("once"));
        spec["protocol"]["moves"][0]["op"] = op;
        spec["protocol"]["moves"][0]["id"] = json!("2nd");
        assert!(validate_kernel(&spec).is_err());
    }

    #[test]
    fn requirement_28_an_added_chapter_keeps_its_words_place_and_reader() {
        let dir = std::env::temp_dir().join(format!("studio-chapters-{}", std::process::id()));
        in_overlay(&dir, || {
            let (_, books, _) = load();
            let mut book = books
                .into_iter()
                .find(|book| book.id == "ember-lite")
                .unwrap();
            let mut added = book.chapters[0].clone();
            added.id = "chapter-8".into();
            added.title = "What the tide hides".into();
            added.audience = "gm".into();
            added.entries.clear();
            book.chapters.insert(1, added);
            book.chapters.swap(0, 2);
            book.chapters[3].title = "Omens".into();
            let expected: Vec<_> = book
                .chapters
                .iter()
                .map(|row| (row.id.clone(), row.title.clone(), row.audience.clone()))
                .collect();
            save(&book, true).unwrap();
            let (_, books, _) = load();
            let opened = books.iter().find(|book| book.id == "ember-lite").unwrap();
            let kept: Vec<_> = opened
                .chapters
                .iter()
                .map(|row| (row.id.clone(), row.title.clone(), row.audience.clone()))
                .collect();
            assert_eq!(kept, expected);

            let mut blank = opened.clone();
            blank.chapters[1].title = " ".into();
            assert!(save(&blank, true).unwrap_err().contains("needs a title"));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_ruleset_on_the_shelf_carries_the_revision_a_save_checks() {
        let (_, books, _) = load();
        let stale: Vec<_> = books
            .iter()
            .filter(|book| profile_for(&book.id).unwrap()["revision"] != json!(book.revision))
            .map(|book| book.id.as_str())
            .collect();
        assert!(stale.is_empty(), "{stale:?}");
    }
}
