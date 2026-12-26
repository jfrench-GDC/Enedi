//! Load a scenario file into the campaign seed the native host already stores.
//!
//! A procedure list keeps the table on the native host. An empty list is a
//! catalogue table: the host still owns HTTP, and the Python worker applies
//! the builtins.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub fn campaign_from_scenario(path: &Path, campaign_id: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
    let yaml: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|err| format!("The scenario could not be read: {err}"))?;
    let title = yaml
        .get("title")
        .and_then(serde_yaml::Value::as_str)
        .unwrap_or(campaign_id);
    let facts = yaml_facts(yaml.get("facts"));
    let seats = yaml_seats(yaml.get("party"));
    let mut document = procedure_document(path, &yaml);
    stamp_player_actions(&mut document);
    Ok(json!({
        "id": campaign_id,
        "scenario_id": campaign_id,
        "title": title,
        "status": "active",
        "ruleset": yaml.get("ruleset").and_then(serde_yaml::Value::as_str),
        "current_location": yaml.get("starting_location").and_then(serde_yaml::Value::as_str),
        "locations": yaml.get("locations").map(yaml_to_json).unwrap_or(json!([])),
        "facts": facts,
        "seats": seats,
        "turn_order": seats,
        "document": document,
        "secret": yaml.get("secret").map(yaml_to_json),
    }))
}

pub fn scenario_is_catalog(path: &Path) -> Result<bool, String> {
    let campaign = campaign_from_scenario(path, "table")?;
    Ok(!campaign
        .pointer("/document/procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty()))
}

fn yaml_facts(value: Option<&serde_yaml::Value>) -> Value {
    let Some(serde_yaml::Value::Sequence(rows)) = value else {
        return json!([]);
    };
    let facts: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(serde_yaml::Value::as_str)?;
            let text = row
                .get("text")
                .and_then(serde_yaml::Value::as_str)
                .unwrap_or("");
            let gm_only = row
                .get("gm_only")
                .and_then(serde_yaml::Value::as_bool)
                .unwrap_or(false)
                || row.get("kind").and_then(serde_yaml::Value::as_str) == Some("gm_secret");
            let known = row.get("known_by").map(yaml_to_json).unwrap_or(json!([]));
            Some(json!({
                "id": id,
                "text": text,
                "kind": if gm_only { "gm_secret" } else { "world" },
                "known_by": known,
            }))
        })
        .collect();
    json!(facts)
}

fn yaml_seats(value: Option<&serde_yaml::Value>) -> Vec<String> {
    let Some(serde_yaml::Value::Sequence(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            row.get("id")
                .and_then(serde_yaml::Value::as_str)
                .or_else(|| row.get("name").and_then(serde_yaml::Value::as_str))
                .map(str::to_string)
        })
        .collect()
}

fn yaml_to_json(value: &serde_yaml::Value) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn procedure_document(scenario: &Path, yaml: &serde_yaml::Value) -> Value {
    if let Some(document) = yaml_procedures(yaml.get("procedures")) {
        return document;
    }
    if let Some(document) = yaml
        .get("document")
        .and_then(|document| yaml_procedures(document.get("procedures")))
    {
        return document;
    }
    if let Some(ruleset) = yaml.get("ruleset").and_then(serde_yaml::Value::as_str) {
        if let Some(document) = ruleset_procedures(scenario, ruleset) {
            return document;
        }
    }
    json!({"procedures": []})
}

fn yaml_procedures(value: Option<&serde_yaml::Value>) -> Option<Value> {
    let value = value?;
    let json = yaml_to_json(value);
    if json.get("procedures").and_then(Value::as_array).is_some() {
        return Some(json);
    }
    json.as_array()
        .filter(|rows| !rows.is_empty())
        .map(|rows| json!({"procedures": rows}))
}

fn ruleset_procedures(scenario: &Path, ruleset: &str) -> Option<Value> {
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
        let Some(procedures) = book.get("procedures") else {
            continue;
        };
        if procedures
            .get("procedures")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        {
            return Some(procedures.clone());
        }
        if let Some(rows) = procedures.as_array().filter(|rows| !rows.is_empty()) {
            return Some(json!({"procedures": rows}));
        }
    }
    None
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
    if let Ok(root) = std::env::var("DM_CONTENT") {
        paths.push(
            PathBuf::from(root)
                .join("rulesets")
                .join(format!("{ruleset}.json")),
        );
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

fn stamp_player_actions(document: &mut Value) {
    let Some(rows) = document.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    for row in rows {
        if row.get("player_action").is_none() {
            row["player_action"] = json!(true);
        }
        if row.get("label").is_none() {
            if let Some(id) = row.get("id").cloned() {
                row["label"] = id;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_catalog_scenario_has_no_procedure_list() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/nightmare_dicebound.yaml");
        assert!(scenario_is_catalog(&path).unwrap());
        let campaign = campaign_from_scenario(&path, "minster-requiem").unwrap();
        assert_eq!(campaign["seats"], json!(["pc"]));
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
}
