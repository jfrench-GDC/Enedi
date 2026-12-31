//! Package dependencies, compatibility, and the edition a saved campaign plays.
//!
//! A package manifest names the rule set a scenario needs and the earliest
//! version that works. A saved campaign records the edition it was started on.
//! A later install does not move it. [`upgrade_campaign`] does, and only when
//! the new edition still holds everything the campaign uses.

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// The newest manifest format this build reads. Format 2 added `dependencies`.
pub const PACKAGE_FORMAT: i64 = 2;
const MAX_DEPENDENCIES: usize = 32;

/// Another listing a package cannot be played without.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Dependency {
    pub kind: String,
    pub item_id: String,
    pub listing_key: String,
    /// The earliest version that works.
    pub version: i64,
    /// The id the package's own files use for it.
    pub id: String,
    pub title: String,
}

/// One installed listing and the version a campaign plays.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Edition {
    pub listing_key: String,
    pub kind: String,
    pub local_id: String,
    pub version: i64,
}

/// The editions a campaign was started on.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Pin {
    #[serde(flatten)]
    pub scenario: Edition,
    pub dependencies: Vec<Edition>,
}

/// One seller's item across its versions. Matches `shop_listings` in
/// `platform/accounts_store.sql`.
pub fn listing_key(owner_id: &str, kind: &str, item_id: &str) -> String {
    Md5::digest(format!("{owner_id}/{kind}/{item_id}").as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Read what a manifest needs, refusing a format or a declaration this build
/// cannot honour.
pub fn dependencies(manifest: &Value) -> Result<Vec<Dependency>, String> {
    let format = match manifest.get("format") {
        None => 1,
        Some(value) => value
            .as_i64()
            .filter(|format| *format >= 1)
            .ok_or("The package has an unreadable format number.")?,
    };
    if format > PACKAGE_FORMAT {
        return Err("The package was made by a newer Studio. Update Studio to open it.".into());
    }
    let rows = match manifest.get("dependencies") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(rows)) => rows,
        Some(_) => return Err("The package's dependencies are not a list.".into()),
    };
    if rows.len() > MAX_DEPENDENCIES {
        return Err(format!(
            "A package can depend on at most {MAX_DEPENDENCIES} others."
        ));
    }
    let mut out: Vec<Dependency> = Vec::new();
    for row in rows {
        let mut need: Dependency = serde_json::from_value(row.clone())
            .map_err(|_| "The package has an unreadable dependency.".to_string())?;
        if need.kind != "ruleset" {
            return Err("A package can only depend on a rule set.".into());
        }
        if need.item_id.is_empty()
            || need.version < 1
            || need.listing_key.len() != 32
            || !need.listing_key.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err("The package has an unreadable dependency.".into());
        }
        if need.id.is_empty() {
            need.id = need.item_id.clone();
        }
        if need.title.is_empty() {
            need.title = need.item_id.clone();
        }
        if out
            .iter()
            .any(|other| other.listing_key == need.listing_key || other.id == need.id)
        {
            return Err(format!("The package names {} twice.", need.title));
        }
        out.push(need);
    }
    Ok(out)
}

/// Check that a package's main file opens in this build and plays on a rule
/// set the package declares or `known_ruleset` accepts.
pub fn check_content(
    kind: &str,
    main: &str,
    needs: &[Dependency],
    known_ruleset: impl Fn(&str) -> bool,
) -> Result<(), String> {
    if kind == "scenario" {
        let report: Value = serde_json::from_str(&crate::content::import_scenario(main))
            .map_err(|_| "The scenario could not be read.".to_string())?;
        if report.get("ok") != Some(&json!(true)) {
            return Err(format!(
                "The scenario does not open: {}",
                first_message(&report)
            ));
        }
        let ruleset = report
            .pointer("/document/ruleset")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !ruleset.is_empty()
            && !needs.iter().any(|need| need.id == ruleset)
            && !known_ruleset(ruleset)
        {
            return Err(format!(
                "The scenario plays on the rule set \"{ruleset}\", which it does not include or name."
            ));
        }
        return Ok(());
    }
    let book: Value =
        serde_json::from_str(main).map_err(|_| "The rule set is not valid JSON.".to_string())?;
    if !book.is_object() {
        return Err("The rule set is not valid JSON.".into());
    }
    Ok(())
}

/// Why a rule set's procedures do not compile, for the reviewer. Shipped rule
/// sets that the older executor plays also fail to compile, so this is a note
/// and not a refusal.
pub fn compile_note(main: &str) -> Option<String> {
    let book: Value = serde_json::from_str(main).ok()?;
    let report = crate::document::compile_bundle(&book);
    (report.get("ok") == Some(&json!(false))).then(|| first_message(&report))
}

fn first_message(report: &Value) -> String {
    report
        .get("diagnostics")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .and_then(|row| row.get("message"))
        .and_then(Value::as_str)
        .unwrap_or("it is not in a form Studio reads.")
        .to_string()
}

/// The editions a saved campaign plays, or `None` for one that was not started
/// from an installed package.
pub fn campaign_pin(campaign: &Value) -> Option<Pin> {
    let pin: Pin = serde_json::from_value(campaign.get("package")?.clone()).ok()?;
    (!pin.scenario.listing_key.is_empty()).then_some(pin)
}

/// Move a saved campaign onto `next`, the same scenario seeded from another
/// edition. The saved play is kept. An edition that no longer holds something
/// the campaign uses is refused, and the caller keeps the campaign it had.
pub fn upgrade_campaign(saved: &Value, next: &Value, pin: &Pin) -> Result<Value, String> {
    let waiting = [
        "/pending",
        "/pause",
        "/session/pause",
        "/procedure_state/pending",
    ];
    if waiting
        .iter()
        .any(|path| saved.pointer(path).is_some_and(|value| !value.is_null()))
    {
        return Err("Finish the open decision before changing this campaign's version.".into());
    }
    let ruleset = |campaign: &Value| {
        campaign
            .get("ruleset")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    if ruleset(saved) != ruleset(next) {
        return Err(
            "That version plays on a different rule set. Start a new game to use it.".into(),
        );
    }
    for seat in names(saved.get("seats")) {
        if !names(next.get("seats")).contains(&seat) {
            return Err(format!(
                "That version no longer has {seat}, who is in this campaign."
            ));
        }
    }
    let here = saved
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let places = ids(next.get("locations"));
    if !here.is_empty() && !places.is_empty() && !places.iter().any(|id| id == here) {
        return Err(format!(
            "That version no longer has {here}, where this campaign is now."
        ));
    }
    if let Some(name) = dropped_name(saved, next) {
        return Err(format!(
            "That version no longer has \"{name}\", which this campaign is using."
        ));
    }

    let mut out = saved.clone();
    let (Some(out), Some(next)) = (out.as_object_mut(), next.as_object()) else {
        return Err("The saved campaign is unreadable.".into());
    };
    for (key, value) in next {
        match key.as_str() {
            "id" | "package" => {}
            "document" | "title" | "secret" => {
                out.insert(key.clone(), value.clone());
            }
            "locations" => {
                let merged = merge_rows(value, out.get(key), true);
                out.insert(key.clone(), merged);
            }
            _ if has_id_rows(value) => {
                let merged = merge_rows(value, out.get(key), false);
                out.insert(key.clone(), merged);
            }
            _ => {
                out.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
    }
    if let (Some(runtime), Some(document)) = (
        out.get_mut("runtime").and_then(Value::as_object_mut),
        next.get("document"),
    ) {
        if runtime.contains_key("document") {
            runtime.insert("document".into(), document.clone());
        }
    }
    // Which controls each screen shows and how a character is made are the book's to say.
    for key in ["layout", "making"] {
        match next.get(key) {
            Some(value) => out.insert(key.into(), value.clone()),
            None => out.remove(key),
        };
    }
    out.insert("package".into(), json!(pin));
    let mut out = Value::Object(out.clone());
    // The table reads its places, people and words from the scenario it holds. They
    // move as they do when the scenario of a running game is edited.
    #[cfg(not(target_arch = "wasm32"))]
    if saved["scenario"].is_object() && next.contains_key("scenario") {
        let old = crate::scenario_seed::begun(&saved["scenario"], &saved["document"])?;
        let moved = crate::scenario_edit::follow(saved, &old, &Value::Object(next.clone()))?;
        for key in FOLLOWED {
            match moved.get(key) {
                Some(value) => out[key] = value.clone(),
                None => {
                    out.as_object_mut().map(|out| out.remove(key));
                }
            }
        }
    }
    Ok(out)
}

/// What `scenario_edit::follow` moves.
#[cfg(not(target_arch = "wasm32"))]
const FOLLOWED: [&str; 8] = [
    "title",
    "locations",
    "facts",
    "seats",
    "turn_order",
    "progress",
    "scenario",
    "scenario_revision",
];

fn names(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().or_else(|| row.get("id")?.as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn ids(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(row_id).map(str::to_string).collect())
        .unwrap_or_default()
}

fn row_id(row: &Value) -> Option<&str> {
    row.get("id").and_then(Value::as_str)
}

fn has_id_rows(value: &Value) -> bool {
    value
        .as_array()
        .is_some_and(|rows| !rows.is_empty() && rows.iter().all(|row| row_id(row).is_some()))
}

/// Every authored row, then the saved rows the new edition does not have. A
/// row in both keeps the saved fields, or the authored ones when
/// `authored_wins`, and always keeps fields only the other side has.
fn merge_rows(authored: &Value, saved: Option<&Value>, authored_wins: bool) -> Value {
    let empty = Vec::new();
    let authored = authored.as_array().unwrap_or(&empty);
    let saved = saved.and_then(Value::as_array).unwrap_or(&empty);
    let mut out = Vec::new();
    for row in authored {
        let held = saved.iter().find(|held| row_id(held) == row_id(row));
        let (base, over) = match held {
            Some(held) if authored_wins => (held, row),
            Some(held) => (row, held),
            None => (row, row),
        };
        let mut merged: Map<String, Value> = base.as_object().cloned().unwrap_or_default();
        for (key, value) in over.as_object().into_iter().flatten() {
            merged.insert(key.clone(), value.clone());
        }
        out.push(Value::Object(merged));
    }
    for held in saved {
        if !authored.iter().any(|row| row_id(row) == row_id(held)) {
            out.push(held.clone());
        }
    }
    Value::Array(out)
}

/// A definition the saved document has, the campaign's play refers to, and the
/// new document lacks.
fn dropped_name(saved: &Value, next: &Value) -> Option<String> {
    let before = saved.get("document").and_then(Value::as_object)?;
    let after = next.get("document");
    let play: Vec<&Value> = ["session", "procedure_state", "entities"]
        .iter()
        .filter_map(|key| saved.get(*key))
        .collect();
    for (section, rows) in before {
        // A finished procedure leaves its name in the log and needs nothing more.
        if section == "procedures" {
            continue;
        }
        let kept = after
            .and_then(|document| document.get(section))
            .map(|rows| ids(Some(rows)))
            .unwrap_or_default();
        for id in ids(Some(rows)) {
            if !kept.contains(&id) && play.iter().any(|value| uses(value, &id)) {
                return Some(id);
            }
        }
    }
    None
}

fn uses(value: &Value, name: &str) -> bool {
    match value {
        Value::String(text) => text == name,
        Value::Array(rows) => rows.iter().any(|row| uses(row, name)),
        Value::Object(map) => map
            .iter()
            .any(|(key, value)| key == name || (key != "document" && uses(value, name))),
        _ => false,
    }
}

/// Move the saved table in `database` onto another edition. The snapshot and
/// the host state move together, and a refusal writes neither.
#[cfg(not(target_arch = "wasm32"))]
pub fn move_saved_campaign(
    database: &str,
    campaign_id: &str,
    next: &Value,
    pin: &Pin,
) -> Result<(), String> {
    let mut store = crate::store::Store::open(database)?;
    let mut state: Option<Value> = store
        .load_session_host(campaign_id)?
        .map(|text| serde_json::from_str(&text))
        .transpose()
        .map_err(|_| "The saved table is unreadable.".to_string())?;
    let before = store.load_snapshot(campaign_id).ok();
    let live = state
        .as_ref()
        .and_then(|state| state.get("campaigns")?.get(campaign_id))
        .or(before.as_ref())
        .ok_or("There is no saved campaign to move.")?;
    check_catalogue(database, campaign_id, next)?;
    let moved = upgrade_campaign(live, next, pin)?;
    if before.is_some() {
        store.save_snapshot(&moved)?;
    }
    if let Some(state) = state.as_mut() {
        state["campaigns"][campaign_id] = moved;
        if let Err(err) = store.save_session_host(campaign_id, &state.to_string()) {
            if let Some(before) = &before {
                store.save_snapshot(before)?;
            }
            return Err(err);
        }
    }
    Ok(())
}

/// Record `pin` on a saved table that was started before campaigns named their
/// edition.
#[cfg(not(target_arch = "wasm32"))]
pub fn record_pin(database: &str, campaign_id: &str, pin: &Pin) -> Result<(), String> {
    let mut store = crate::store::Store::open(database)?;
    if let Some(text) = store.load_session_host(campaign_id)? {
        let mut state: Value = serde_json::from_str(&text)
            .map_err(|_| "The saved table is unreadable.".to_string())?;
        if let Some(campaign) = state
            .get_mut("campaigns")
            .and_then(|rows| rows.get_mut(campaign_id))
        {
            campaign["package"] = json!(pin);
            store.save_session_host(campaign_id, &state.to_string())?;
        }
    }
    if let Ok(mut snapshot) = store.load_snapshot(campaign_id) {
        snapshot["package"] = json!(pin);
        store.save_snapshot(&snapshot)?;
    }
    Ok(())
}

/// A catalogue table keeps its place and party in a file of its own, beside this one.
#[cfg(not(target_arch = "wasm32"))]
fn check_catalogue(database: &str, campaign_id: &str, next: &Value) -> Result<(), String> {
    let path = crate::game_files::catalog_database(database);
    if !std::path::Path::new(&path).is_file() {
        return Ok(());
    }
    let store = crate::store::Store::open(&path)?;
    let head = store
        .campaign_head(campaign_id, campaign_id)?
        .unwrap_or_else(|| campaign_id.to_string());
    let Ok(saved) = store.load_snapshot(&head) else {
        return Ok(());
    };
    let here = saved
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let places = ids(next.get("locations"));
    if !here.is_empty() && !places.iter().any(|id| id == here) {
        return Err(format!(
            "That version no longer has {here}, where this campaign is now."
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn need(version: i64) -> Value {
        json!({
            "kind": "ruleset",
            "item_id": "tidewater",
            "listing_key": listing_key("seller-1", "ruleset", "tidewater"),
            "version": version,
        })
    }

    fn campaign(version: i64) -> (Value, Pin) {
        let pin = Pin {
            scenario: Edition {
                listing_key: listing_key("seller-1", "scenario", "dock"),
                kind: "scenario".into(),
                local_id: "dock".into(),
                version,
            },
            dependencies: vec![],
        };
        (
            json!({
                "id": "dock",
                "title": "Dock",
                "ruleset": "tidewater",
                "current_location": "pier",
                "locations": [{"id": "pier", "name": "Pier"}, {"id": "loft", "name": "Loft"}],
                "facts": [{"id": "bell", "text": "A bell rings.", "known_by": []}],
                "seats": ["ada", "bram"],
                "document": {
                    "procedures": [{"id": "mark", "steps": []}],
                    "resources": [{"id": "nerve"}, {"id": "rope"}]
                },
                "package": pin,
            }),
            pin,
        )
    }

    #[test]
    fn a_listing_key_matches_the_database_view() {
        // select md5('seller-1/scenario/fog-chapel')
        assert_eq!(
            listing_key("seller-1", "scenario", "fog-chapel"),
            "6ef9750c9e3a20acde375f795600c1cf"
        );
        assert_ne!(
            listing_key("seller-1", "scenario", "fog"),
            listing_key("seller-1", "ruleset", "fog")
        );
    }

    #[test]
    fn dependencies_are_read_and_bad_ones_are_refused() {
        assert_eq!(dependencies(&json!({"format": 1})).unwrap(), vec![]);
        let read = dependencies(&json!({"format": 2, "dependencies": [need(3)]})).unwrap();
        assert_eq!((read[0].version, read[0].id.as_str()), (3, "tidewater"));
        assert!(dependencies(&json!({"format": 3}))
            .unwrap_err()
            .contains("newer Studio"));
        for bad in [
            json!([need(0)]),
            json!([need(1), need(2)]),
            json!([{"kind": "ruleset", "item_id": "x", "version": 1}]),
            json!([{"kind": "scenario", "item_id": "x", "version": 1}]),
            json!("tidewater"),
        ] {
            assert!(
                dependencies(&json!({"format": 2, "dependencies": bad})).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn content_must_open_and_name_its_rule_set() {
        let yaml = "id: dock\ntitle: Dock\nruleset: tidewater\nstarting_location: pier\nlocations:\n- id: pier\n  name: Pier\n";
        let needs = dependencies(&json!({"format": 2, "dependencies": [need(1)]})).unwrap();
        check_content("scenario", yaml, &needs, |_| false).unwrap();
        check_content("scenario", yaml, &[], |id| id == "tidewater").unwrap();
        let refused = check_content("scenario", yaml, &[], |_| false).unwrap_err();
        assert!(refused.contains("tidewater"), "{refused}");
        assert!(check_content("scenario", "- not\n- a scenario\n", &[], |_| true).is_err());
        assert!(check_content("ruleset", "[]", &[], |_| true).is_err());
        check_content("ruleset", r#"{"id":"tidewater"}"#, &[], |_| true).unwrap();
        let unplayable = r#"{"id":"tidewater","procedures":{"procedures":[{"id":"x","steps":[{"op":"no_such_step"}]}]}}"#;
        assert!(compile_note(unplayable).is_some());
        assert_eq!(compile_note(r#"{"id":"tidewater"}"#), None);
    }

    #[test]
    fn an_upgrade_keeps_play_and_takes_the_new_text() {
        let (mut saved, _) = campaign(1);
        saved["current_location"] = json!("loft");
        saved["facts"][0]["known_by"] = json!(["ada"]);
        saved["session"] = json!({"resources": {"nerve": 2}});
        let (mut next, pin) = campaign(2);
        next["title"] = json!("Dock, revised");
        next["locations"][0]["name"] = json!("Old pier");
        next["facts"] = json!([
            {"id": "bell", "text": "A bell rings.", "known_by": []},
            {"id": "tide", "text": "The tide is out.", "known_by": []}
        ]);
        next["document"]["procedures"] = json!([{"id": "haul", "steps": []}]);
        let moved = upgrade_campaign(&saved, &next, &pin).unwrap();
        assert_eq!(moved["title"], "Dock, revised");
        assert_eq!(moved["current_location"], "loft");
        assert_eq!(moved["session"]["resources"]["nerve"], 2);
        assert_eq!(moved["facts"][0]["known_by"], json!(["ada"]));
        assert_eq!(moved["facts"][1]["id"], "tide");
        assert_eq!(moved["locations"][0]["name"], "Old pier");
        assert_eq!(moved["document"]["procedures"][0]["id"], "haul");
        assert_eq!(campaign_pin(&moved).unwrap().scenario.version, 2);
        assert_eq!(campaign_pin(&saved).unwrap().scenario.version, 1);
    }

    /// The table reads its places from the scenario, so an upgrade that moves only the
    /// rules would go on telling the old words.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn an_upgrade_moves_the_scenario_the_table_reads() {
        let edition = |boards: &str, spare: bool| {
            let mut scenario = json!({
                "id": "dock", "title": "Dock", "ruleset": "tidewater",
                "starting_location": "pier",
                "locations": [
                    {"id": "pier", "name": "Pier", "description": boards, "exits": ["loft"]},
                    {"id": "loft", "name": "Loft", "exits": ["pier"]}
                ],
                "party": [{"id": "ada", "name": "Ada"}]
            });
            if spare {
                let places = scenario["locations"].as_array_mut().unwrap();
                places.push(json!({"id": "cellar", "name": "Cellar"}));
            }
            let mut next =
                crate::scenario_seed::begun(&scenario, &json!({"procedures": []})).unwrap();
            next["id"] = json!("dock");
            next
        };
        let mut saved = edition("Dry boards.", false);
        saved["current_location"] = json!("loft");
        saved["layout"] = json!({"old": true});
        let next = edition("New boards.", true);
        let (_, pin) = campaign(2);
        let moved = upgrade_campaign(&saved, &next, &pin).unwrap();
        let places = &moved["scenario"]["locations"];
        assert_eq!(places[0]["description"], "New boards.");
        assert_eq!(places[2]["id"], "cellar");
        assert_eq!(moved["scenario_revision"], next["scenario_revision"]);
        assert_eq!(moved["current_location"], "loft");
        assert_eq!(moved.get("layout"), None);
        let back = edition("Dry boards.", false);
        let back = upgrade_campaign(&moved, &back, &pin).unwrap();
        assert_eq!(back["scenario"], saved["scenario"]);
    }

    #[test]
    fn an_edition_that_drops_something_in_use_is_refused() {
        let (mut saved, _) = campaign(1);
        saved["session"] = json!({"resources": {"rope": 1}});
        let refused = |saved: &Value, change: &dyn Fn(&mut Value)| {
            let (mut next, pin) = campaign(2);
            change(&mut next);
            upgrade_campaign(saved, &next, &pin).unwrap_err()
        };
        assert!(refused(&saved, &|next| next["seats"] = json!(["ada"])).contains("bram"));
        assert!(
            refused(&saved, &|next| next["locations"] = json!([{"id": "loft"}])).contains("pier")
        );
        assert!(refused(&saved, &|next| next["ruleset"] = json!("other"))
            .contains("different rule set"));
        assert!(refused(&saved, &|next| next["document"]["resources"] =
            json!([{"id": "nerve"}]))
        .contains("rope"));
        // Dropping something nobody has touched is fine.
        let (mut next, pin) = campaign(2);
        next["document"]["resources"] = json!([{"id": "rope"}]);
        upgrade_campaign(&saved, &next, &pin).unwrap();
        saved["pending"] = json!({"actor": "ada"});
        assert!(refused(&saved, &|_| {}).contains("open decision"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_refused_move_leaves_the_saved_table_as_it_was() {
        let dir = std::env::temp_dir().join(format!("enedi-packages-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("table.sqlite");
        let path = path.to_str().unwrap();
        let (saved, _) = campaign(1);
        let state = json!({"campaigns": {"dock": saved}, "seats": {"ada": {"claim": "c"}}});
        {
            let mut store = crate::store::Store::open(path).unwrap();
            store.save_snapshot(&saved).unwrap();
            store.save_session_host("dock", &state.to_string()).unwrap();
        }
        let read = || -> Value {
            let store = crate::store::Store::open(path).unwrap();
            serde_json::from_str(&store.load_session_host("dock").unwrap().unwrap()).unwrap()
        };
        let (mut next, pin) = campaign(2);
        next["seats"] = json!(["ada"]);
        assert!(move_saved_campaign(path, "dock", &next, &pin).is_err());
        assert_eq!(read(), state);
        next["seats"] = json!(["ada", "bram"]);
        move_saved_campaign(path, "dock", &next, &pin).unwrap();
        let after = read();
        assert_eq!(after["campaigns"]["dock"]["package"]["version"], 2);
        assert_eq!(after["seats"], state["seats"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
