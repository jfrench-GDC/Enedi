//! Load a scenario file into the campaign seed the native host already stores.
//!
//! A procedure list makes a written table. An empty list is a catalogue
//! table, which `catalogue_play::live` runs.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::content;
use crate::input_sources;
use crate::kernel_document;
use crate::scenario_play;
use crate::seat_view::stamp_player_actions;
use crate::store::Store;

/// Open a scenario for play. The document is the one [`content`] imported, so a
/// file the reader refuses never reaches a table, and the campaign pins the
/// revision it started from.
pub fn campaign_from_scenario(path: &Path, campaign_id: &str) -> Result<Value, String> {
    let (scenario, beside) =
        content::import_table_file(&path.to_string_lossy(), content::TABLE_KEYS)
            .map_err(|err| format!("The scenario could not be read: {err}"))?;
    campaign_from_parts(path, scenario, &beside, campaign_id)
}

/// The same, for a scenario already in hand. `path` says where its rules are.
pub fn campaign_from_parts(
    path: &Path,
    scenario: Option<Value>,
    beside: &Map<String, Value>,
    campaign_id: &str,
) -> Result<Value, String> {
    let bare = Value::Object(beside.clone());
    let source = scenario.as_ref().unwrap_or(&bare);
    let title = source
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(campaign_id);
    // Before the stamp, which would make a player action of a helper that does not say.
    let document = procedure_document(path, source, beside);
    let document = crate::journeys::bring(&document, source)?;
    let mut document = input_sources::lower(document)?;
    stamp_player_actions(&mut document);
    let mut campaign = authored(source, campaign_id, title, document);
    campaign["secret"] = json!(beside.get("secret"));
    let book = source
        .get("ruleset")
        .and_then(Value::as_str)
        .and_then(|ruleset| ruleset_book(path, ruleset))
        .unwrap_or(Value::Null);
    let making = crate::own_creation::seed(&book);
    if !making.is_null() {
        campaign["making"] = making;
    }
    // Which controls the book puts on each screen, as Studio saved it.
    if let Some(layout) = arranged(&book["layout"]) {
        campaign["layout"] = layout;
    }
    if let Some(scenario) = scenario {
        // Nothing is kept or dealt yet, so a table the rules cannot serve leaves no trace.
        let variant = scenario["variant"].as_str().unwrap_or("");
        let modules = crate::modules::chosen(&scenario);
        let count = party_seats(&scenario).len();
        if let Some(why) = crate::setup::refuses(&campaign["document"], count, variant, &modules) {
            return Err(why);
        }
        begin(&mut campaign, scenario)?;
    }
    Ok(campaign)
}

/// The start of a scenario that a saved campaign holds, on rules already in hand.
pub(crate) fn begun(scenario: &Value, document: &Value) -> Result<Value, String> {
    let title = scenario["title"].as_str().unwrap_or("");
    let mut campaign = authored(scenario, "", title, document.clone());
    begin(&mut campaign, scenario.clone())?;
    Ok(campaign)
}

/// What a campaign begins with, before anybody has played.
fn authored(source: &Value, id: &str, title: &str, document: Value) -> Value {
    let seats = party_seats(source);
    json!({
        "id": id,
        "scenario_id": id,
        "title": title,
        "status": "active",
        "ruleset": source.get("ruleset").and_then(Value::as_str),
        "current_location": source.get("starting_location").and_then(Value::as_str),
        "locations": source.get("locations").cloned().unwrap_or(json!([])),
        "facts": live_facts(source),
        "seats": seats,
        "turn_order": seats,
        "document": document,
    })
}

fn begin(campaign: &mut Value, scenario: Value) -> Result<(), String> {
    campaign["scenario_revision"] = json!(Store::content_revision(&scenario)?);
    campaign["progress"] = scenario_play::start(&scenario, &party_seats(&scenario));
    campaign["scenario"] = scenario;
    scenario_play::begin(campaign);
    Ok(())
}

pub fn scenario_is_catalog(path: &Path) -> Result<bool, String> {
    let campaign = campaign_from_scenario(path, "table")?;
    Ok(!playable(&campaign["document"]))
}

/// Whether a rule document has anything to play: a rule of its own, or a
/// journey, such as a fight, that the table turns into one.
fn playable(document: &Value) -> bool {
    let rows = document["procedures"].as_array();
    rows.is_some_and(|rows| !rows.is_empty() || !document["journeys"].is_null())
}

/// The scenario's facts as the live table keeps them.
fn live_facts(source: &Value) -> Value {
    let rows = source.get("facts").and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?;
            let kind = row.get("kind").and_then(Value::as_str);
            let gm_only = row.get("gm_only").and_then(Value::as_bool) == Some(true);
            Some(json!({
                "id": id,
                "text": row.get("text").and_then(Value::as_str).unwrap_or(""),
                "kind": if gm_only { "gm_secret" } else { kind.unwrap_or("world") },
                "known_by": row.get("known_by").cloned().unwrap_or(json!([])),
            }))
        })
        .collect()
}

fn party_seats(source: &Value) -> Vec<String> {
    let rows = source.get("party").and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| {
            row.get("id")
                .or_else(|| row.get("name"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .collect()
}

fn procedure_document(scenario: &Path, source: &Value, beside: &Map<String, Value>) -> Value {
    if let Some(document) = named_procedures(beside.get("procedures")) {
        return document;
    }
    if let Some(document) = beside
        .get("document")
        .and_then(|document| named_procedures(document.get("procedures")))
    {
        return document;
    }
    if let Some(ruleset) = source.get("ruleset").and_then(Value::as_str) {
        if let Some(document) = ruleset_procedures(scenario, source, ruleset) {
            return document;
        }
    }
    json!({"procedures": []})
}

fn named_procedures(value: Option<&Value>) -> Option<Value> {
    let value = value?;
    if value.get("procedures").and_then(Value::as_array).is_some() {
        return Some(value.clone());
    }
    value
        .as_array()
        .filter(|rows| !rows.is_empty())
        .map(|rows| json!({"procedures": rows}))
}

fn ruleset_procedures(scenario: &Path, source: &Value, ruleset: &str) -> Option<Value> {
    if ruleset.is_empty() || ruleset.contains('/') || ruleset.contains('\\') {
        return None;
    }
    for path in ruleset_candidates(scenario, ruleset) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Ok(book) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        let Some(procedures) = book.get("procedures").filter(|rows| !rows.is_null()) else {
            // The first copy of a rulebook is the one in play, whatever a later folder holds.
            let mut document = kernel_document::compile(&book)?;
            kernel_document::deal(&mut document, &book, source);
            return Some(document);
        };
        if playable(procedures) {
            return Some(procedures.clone());
        }
        return procedures
            .as_array()
            .filter(|rows| !rows.is_empty())
            .map(|rows| json!({"procedures": rows}));
    }
    None
}

/// The scenario's rulebook, from the first place that has one.
fn ruleset_book(scenario: &Path, ruleset: &str) -> Option<Value> {
    if ruleset.is_empty() || ruleset.contains('/') || ruleset.contains('\\') {
        return None;
    }
    ruleset_candidates(scenario, ruleset)
        .iter()
        .filter_map(|path| std::fs::read_to_string(path).ok())
        .find_map(|text| serde_json::from_str(&text).ok())
}

fn ruleset_candidates(scenario: &Path, ruleset: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(dir) = scenario.parent() {
        paths.push(
            dir.join("..")
                .join("rulesets")
                .join(format!("{ruleset}.json")),
        );
        paths.push(dir.join("rulesets").join(format!("{ruleset}.json")));
    }
    // The folder a table was told to play from is the only shelf it reads.
    let named = ["ENEDI_TABLE_CONTENT", "DM_CONTENT"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|path| !path.is_empty()));
    if let Some(shelf) = named.map(|root| PathBuf::from(root).join("rulesets")) {
        paths.push(shelf.join(format!("{ruleset}.json")));
        if shelf.is_dir() {
            return paths;
        }
    }
    if let Ok(root) = std::env::var("DM_ENGINE_DIR") {
        paths.push(
            PathBuf::from(root)
                .join("rulesets")
                .join(format!("{ruleset}.json")),
        );
    }
    if let Ok(cwd) = std::env::current_dir() {
        paths.push(
            cwd.join("engine")
                .join("rulesets")
                .join(format!("{ruleset}.json")),
        );
        paths.push(cwd.join("rulesets").join(format!("{ruleset}.json")));
    }
    paths
}

/// The screens somebody arranged. Studio saves a new book's screens empty, with
/// nothing placed and nothing shelved, and those say nothing about any panel.
fn arranged(layout: &Value) -> Option<Value> {
    let faces: Map<String, Value> = layout
        .as_object()?
        .iter()
        .filter(|(_, zones)| {
            zones.as_object().is_some_and(|zones| {
                zones
                    .values()
                    .any(|zone| zone.as_array().is_some_and(|zone| !zone.is_empty()))
            })
        })
        .map(|(face, zones)| (face.clone(), zones.clone()))
        .collect();
    (!faces.is_empty()).then_some(Value::Object(faces))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screens_nobody_arranged_hide_nothing() {
        let empty = json!({"player": {"play": [], "off": []}, "gm": {"scene": []}});
        assert_eq!(arranged(&empty), None);
        assert_eq!(arranged(&Value::Null), None);
        let shelved = json!({"player": {"play": [], "off": ["actions"]}, "gm": {"scene": []}});
        assert_eq!(
            arranged(&shelved),
            Some(json!({"player": {"play": [], "off": ["actions"]}}))
        );
    }

    #[test]
    fn a_catalog_scenario_has_no_procedure_list() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/python_games/scenarios/nightmare_dicebound.yaml");
        assert!(scenario_is_catalog(&path).unwrap());
        let campaign = campaign_from_scenario(&path, "minster-requiem").unwrap();
        assert_eq!(campaign["seats"], json!(["pc"]));
    }

    #[test]
    fn a_rulebook_that_holds_only_a_journey_is_played() {
        let fight = json!({"procedures": [], "journeys": {"version": 1}});
        assert!(playable(&fight));
        assert!(!playable(&json!({"procedures": []})));
        assert!(playable(&json!({"procedures": [{"id": "look"}]})));
    }

    #[test]
    fn every_shipped_scenario_plays_from_its_own_rulebook() {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios");
        let mut games = 0;
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            // The journal beside an adventure names no game.
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if text.lines().any(|line| line.starts_with("ruleset:")) {
                assert!(!scenario_is_catalog(&path).unwrap(), "{}", path.display());
                games += 1;
            }
        }
        assert!(games >= 5, "{games}");
    }

    #[test]
    fn a_new_table_reads_each_number_from_the_source_the_book_names() {
        let start = |source: &str| {
            let beside = json!({"title": "Dock", "party": [{"id": "ada"}], "procedures": {
                "version": 1, "revision": "1", "binding_version": 2,
                "resources": [{"id": "force"}, {"id": "focus"}],
                "procedures": [{
                    "id": "push", "player_action": true,
                    "inputs": [{"name": "force", "type": "number", "source": {"ref": source}}],
                    "steps": [{"op": "adjust", "resource": "force", "amount": {"ref": "input.force"}}]
                }]
            }});
            campaign_from_parts(
                Path::new("dock.yaml"),
                None,
                beside.as_object().unwrap(),
                "dock",
            )
        };
        let campaign = start("resource.focus").unwrap();
        let push = &campaign["document"]["procedures"][0];
        assert_eq!(push["steps"][0]["amount"]["ref"], "resource.focus");
        assert!(start("resource.gone").is_err());
    }

    #[test]
    fn a_procedure_scenario_keeps_its_authored_actions() {
        let dir = std::env::temp_dir().join(format!(
            "enedi-scenario-seed-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("dock.yaml");
        std::fs::write(
            &path,
            "id: dock\ntitle: Dock\nparty:\n- id: ada\nprocedures:\n- id: mark\n  steps:\n  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n",
        )
        .unwrap();
        assert!(!scenario_is_catalog(&path).unwrap());
        let campaign = campaign_from_scenario(&path, "dock").unwrap();
        assert_eq!(campaign["document"]["procedures"][0]["id"], "mark");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_table_opens_with_each_chosen_number_source_resolved() {
        let open = |source: Value| {
            let beside = json!({"procedures": {
                "version": 1, "revision": "1", "binding_version": 2,
                "resources": [
                    {"id": "force", "min": 0, "max": 9, "initial": 4, "owner": "personal"},
                    {"id": "focus", "min": 0, "max": 9, "initial": 2, "owner": "personal"},
                    {"id": "store", "min": 0, "max": 99, "initial": 0, "owner": "shared"},
                ],
                "procedures": [
                    {"id": "push", "player_action": true, "outputs": [],
                     "inputs": [{"name": "force", "type": "number", "source": source}],
                     "steps": [{"op": "adjust", "resource": "store", "amount": {"ref": "input.force"}}]},
                    {"id": "add", "inputs": [{"name": "force", "type": "number"}],
                     "outputs": [], "steps": []},
                ],
            }});
            campaign_from_parts(
                Path::new("dock.yaml"),
                None,
                beside.as_object().unwrap(),
                "dock",
            )
        };
        let campaign = open(json!({"ref": "resource.focus"})).unwrap();
        let push = &campaign["document"]["procedures"][0];
        assert_eq!(push["inputs"], json!([]));
        assert_eq!(push["steps"][0]["amount"], json!({"ref": "resource.focus"}));
        let command = json!({"schema": 1, "type": "play", "id": "once", "procedure": "push",
            "actor": "ada", "inputs": {}});
        let session = json!({"document": campaign["document"], "seed": 1});
        let played =
            crate::executor::apply_command(&session.to_string(), &command.to_string()).unwrap();
        let played: Value = serde_json::from_str(&played).unwrap();
        assert_eq!(played["mutations"][0]["after"], 2, "{played}");

        let refused = open(json!({"ref": "resource.gone"})).unwrap_err();
        assert!(
            refused.contains("choose the resource or value that force reads"),
            "{refused}"
        );
    }
}
