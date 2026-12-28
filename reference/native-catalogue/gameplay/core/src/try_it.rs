//! Isolated Try It for one authored procedure. The document is the case.
//! A missing input is filled from the document the author already wrote, or
//! from a whole number the caller supplied. Nothing here writes a campaign.

use crate::executor::apply_command;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// One Studio Try It command. Sample and try run the named procedure.
/// Source reports the step identity. Validate reports diagnostics only.
pub fn dispatch(payload: &Value) -> Value {
    match payload.get("command").and_then(Value::as_str) {
        Some("sample") | Some("try") => sample(payload),
        Some("source") => source(payload),
        Some("validate") => json!({"diagnostics": []}),
        Some(other) => json!({"error": format!("unknown command {other}")}),
        None => json!({"error": "a command is required"}),
    }
}

fn sample(payload: &Value) -> Value {
    let Some(document) = payload.get("document").filter(|doc| doc.is_object()) else {
        return json!({"error": "a try needs a procedure document"});
    };
    let procedure = payload
        .get("procedure")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .or_else(|| {
            document
                .get("procedures")
                .and_then(Value::as_array)
                .and_then(|rows| rows.first())
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    if procedure.is_empty() {
        return json!({
            "diagnostics": [{"path": "procedures", "message": "no procedures", "severity": "error"}],
            "result": Value::Null,
            "procedure": procedure,
        });
    }
    let actor = payload
        .get("seat")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or("pc");
    let mut inputs = payload
        .get("inputs")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    fill_inputs(document, procedure, &mut inputs);
    let seed = payload.get("seed").and_then(Value::as_i64).unwrap_or(1);
    let mut session = json!({
        "document": document,
        "seed_state": {"state": seed_state(seed)},
    });
    if let Some(force) = payload.get("force").filter(|value| value.is_object()) {
        session["force"] = force.clone();
    }
    let play = json!({
        "schema": 1,
        "id": "sample-1",
        "type": "play",
        "procedure": procedure,
        "actor": actor,
        "inputs": inputs,
    });
    let mut body = match run_command(&session, &play) {
        Ok(body) => body,
        Err(reason) => {
            return json!({
                "diagnostics": [{"path": procedure, "message": reason, "severity": "error"}],
                "result": Value::Null,
                "procedure": procedure,
            });
        }
    };
    if let Some(option) = payload.get("player_option").and_then(Value::as_str) {
        if pause_handles(&body).iter().any(|handle| handle == option) {
            let answer = json!({
                "schema": 1,
                "id": "sample-player",
                "type": "answer",
                "actor": actor,
                "choice": {"option": option},
            });
            match run_command(body.get("session").unwrap_or(&session), &answer) {
                Ok(next) => body = next,
                Err(reason) => {
                    return json!({
                        "diagnostics": [{"path": procedure, "message": reason, "severity": "error"}],
                        "result": Value::Null,
                        "procedure": procedure,
                    });
                }
            }
        }
    }
    if let Some(number) = payload.get("gm_value").and_then(Value::as_i64) {
        if pause_participant(&body) == Some("gm") {
            let answer = json!({
                "schema": 1,
                "id": "sample-gm",
                "type": "answer",
                "actor": "gm",
                "choice": {"value": number},
            });
            match run_command(body.get("session").unwrap_or(&session), &answer) {
                Ok(next) => body = next,
                Err(reason) => {
                    return json!({
                        "diagnostics": [{"path": procedure, "message": reason, "severity": "error"}],
                        "result": Value::Null,
                        "procedure": procedure,
                    });
                }
            }
        }
    }
    let mut result = json!({
        "status": body.get("status").cloned().unwrap_or(json!("completed")),
        "outputs": body.get("outputs").cloned().unwrap_or(json!({})),
        "explanation": body.get("explanation").cloned().unwrap_or(json!([])),
        "changes": changes(document, &body),
        "events": body
            .get("events")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().take(8).cloned().collect::<Vec<_>>())
            .unwrap_or_default(),
        "trace": body
            .get("trace")
            .and_then(Value::as_array)
            .map(|rows| {
                let start = rows.len().saturating_sub(12);
                rows[start..].to_vec()
            })
            .unwrap_or_default(),
        "values": body.get("values").cloned().unwrap_or(json!({})),
    });
    if let Some(pool) = pool_from_values(body.get("values")) {
        result["pool"] = pool;
    }
    let mut out = json!({
        "diagnostics": [],
        "procedure": procedure,
        "result": result,
    });
    if payload.get("fixture").and_then(Value::as_str) == Some("shown-faces") {
        out["fixture"] = json!({
            "id": "shown-faces",
            "label": "Recorded",
            "inputs": inputs,
        });
    }
    out
}

fn source(payload: &Value) -> Value {
    let document = payload.get("document").cloned().unwrap_or(json!({}));
    let procedure_id = payload
        .get("procedure")
        .and_then(Value::as_str)
        .unwrap_or("");
    let Some(proc) = document
        .get("procedures")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(procedure_id))
        })
    else {
        return json!({"error": "no procedure", "id": procedure_id});
    };
    let mut listed = Vec::new();
    let mut chosen = Value::Null;
    let wanted = payload.get("step").and_then(Value::as_str);
    for (index, item) in proc
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
    {
        if !item.is_object() {
            continue;
        }
        let identity = digest_of(&bare(item));
        let row = json!({
            "identity": identity,
            "index": index,
            "op": item.get("op").cloned().unwrap_or(Value::Null),
            "resource": item.get("resource").and_then(Value::as_str).unwrap_or(""),
        });
        if wanted == Some(identity.as_str()) {
            chosen = row.clone();
        }
        listed.push(row);
    }
    let baked = baked_reaction(proc);
    let current = payload
        .get("mechanics")
        .and_then(|mechanics| mechanics.get("reactions_per_round"))
        .and_then(Value::as_i64);
    let recorded = baked.map(|value| digest_of(&json!({"reactions_per_round": value})));
    let live = current.map(|value| digest_of(&json!({"reactions_per_round": value})));
    let stale = recorded
        .as_ref()
        .zip(live.as_ref())
        .is_some_and(|(left, right)| left != right);
    json!({
        "id": procedure_id,
        "package": "",
        "path": format!("procedures.{procedure_id}"),
        "symbol": procedure_id,
        "steps": listed,
        "step": chosen,
        "recorded": recorded,
        "current": live,
        "file": "",
        "stale": stale,
    })
}

fn run_command(session: &Value, command: &Value) -> Result<Value, String> {
    let raw = apply_command(&session.to_string(), &command.to_string())?;
    serde_json::from_str(&raw).map_err(|error| error.to_string())
}

fn fill_inputs(document: &Value, procedure: &str, inputs: &mut Map<String, Value>) {
    let Some(row) = document
        .get("procedures")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(procedure))
        })
    else {
        return;
    };
    for slot in row
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = slot.get("name").and_then(Value::as_str) else {
            continue;
        };
        if inputs.contains_key(name) {
            continue;
        }
        if let Some(initial) = named_initial(document, name) {
            inputs.insert(name.into(), initial);
            continue;
        }
        match slot.get("type").and_then(Value::as_str) {
            Some("boolean") => {
                inputs.insert(name.into(), json!(false));
            }
            Some("entity") => {
                inputs.insert(name.into(), json!("pc"));
            }
            Some("number") | None => {
                inputs.insert(name.into(), json!(1));
            }
            _ => {}
        }
    }
}

fn named_initial(document: &Value, name: &str) -> Option<Value> {
    for key in ["values", "resources", "tracks"] {
        if let Some(rows) = document.get(key).and_then(Value::as_array) {
            if let Some(row) = rows
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(name))
            {
                if let Some(initial) = row.get("initial") {
                    return Some(initial.clone());
                }
            }
        }
    }
    None
}

fn changes(document: &Value, body: &Value) -> Vec<Value> {
    let mut lines = Vec::new();
    for mutation in body
        .get("mutations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if mutation.get("refunded").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let Some(key) = mutation.get("key").and_then(Value::as_array) else {
            continue;
        };
        if key.len() != 2 {
            continue;
        }
        let id = key[1].as_str().unwrap_or("");
        let source = if key[0].as_str() == Some("track") {
            "tracks"
        } else {
            "resources"
        };
        let label = document
            .get(source)
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            })
            .and_then(|row| row.get("label").and_then(Value::as_str))
            .unwrap_or(id);
        lines.push(json!(format!(
            "{label} · {} → {}",
            mutation.get("before").cloned().unwrap_or(Value::Null),
            mutation.get("after").cloned().unwrap_or(Value::Null)
        )));
    }
    lines
}

fn pool_from_values(values: Option<&Value>) -> Option<Value> {
    let map = values?.as_object()?;
    let mut pool = Map::new();
    for (key, value) in map {
        let Some(name) = resource_name(key) else {
            continue;
        };
        if value.as_i64().is_some() {
            pool.insert(name, value.clone());
        }
    }
    if pool.is_empty() {
        None
    } else {
        Some(Value::Object(pool))
    }
}

fn resource_name(key: &str) -> Option<String> {
    let parsed: Value = serde_json::from_str(key).ok()?;
    let parts = parsed.as_array()?;
    if parts.len() == 2 {
        parts[1].as_str().map(str::to_string)
    } else {
        None
    }
}

fn pause_handles(body: &Value) -> Vec<String> {
    body.pointer("/session/pause/handles")
        .or_else(|| body.pointer("/pause/handles"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn pause_participant(body: &Value) -> Option<&str> {
    body.pointer("/session/pause/participant")
        .or_else(|| body.pointer("/pause/participant"))
        .and_then(Value::as_str)
}

fn seed_state(seed: i64) -> i64 {
    let state = seed & 0x7fff_ffff;
    if state == 0 {
        1
    } else {
        state
    }
}

fn baked_reaction(proc: &Value) -> Option<i64> {
    for step in proc
        .get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if step.get("op").and_then(Value::as_str) != Some("adjust") {
            continue;
        }
        if step.get("resource").and_then(Value::as_str) != Some("reaction") {
            continue;
        }
        if let Some(value) = step.pointer("/set/lit").and_then(Value::as_i64) {
            return Some(value);
        }
    }
    None
}

fn bare(step: &Value) -> Value {
    let Some(object) = step.as_object() else {
        return step.clone();
    };
    let mut cleaned = Map::new();
    for (key, value) in object {
        if key == "label" || key == "source" {
            continue;
        }
        if matches!(key.as_str(), "steps" | "then" | "else") {
            if let Some(rows) = value.as_array() {
                cleaned.insert(key.clone(), Value::Array(rows.iter().map(bare).collect()));
                continue;
            }
        }
        cleaned.insert(key.clone(), value.clone());
    }
    Value::Object(cleaned)
}

fn digest_of(value: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(canonical(value).as_bytes());
    format!("{:x}", hasher.finalize())
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<_> = map.keys().cloned().collect();
            keys.sort();
            let inner = keys
                .iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap(),
                        canonical(&map[key])
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{inner}}}")
        }
        Value::Array(rows) => {
            let inner = rows.iter().map(canonical).collect::<Vec<_>>().join(",");
            format!("[{inner}]")
        }
        other => serde_json::to_string(other).unwrap_or_else(|_| "null".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn search() -> Value {
        json!({
            "version": 1,
            "revision": "paper-109",
            "resources": [
                {"id": "light", "label": "Light", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
                {"id": "focus", "label": "Focus", "min": 0, "max": 6, "initial": 1, "owner": "personal"},
                {"id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"}
            ],
            "values": [{"id": "target", "type": "number", "initial": 4}],
            "procedures": [{
                "id": "search",
                "label": "Search a room",
                "player_action": true,
                "cost": [{"resource": "light", "amount": 1}],
                "outputs": [
                    {"name": "total", "type": "number"},
                    {"name": "success", "type": "boolean"},
                    {"name": "clues", "type": "number"}
                ],
                "steps": [
                    {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
                    {"op": "set", "name": "total", "type": "number", "value": {
                        "calc": "add",
                        "of": [{"read": "die", "reading": "sum"}, {"ref": "resource.focus"}]
                    }},
                    {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "value.target"}},
                    {"op": "set", "name": "success", "type": "boolean", "value": {
                        "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]
                    }},
                    {"op": "branch", "when": {"ref": "success"}, "then": [
                        {"op": "adjust", "resource": "clue", "amount": {"lit": 1}}
                    ]},
                    {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
                    {"op": "commit"}
                ]
            }]
        })
    }

    #[test]
    fn a_changed_target_changes_the_search_and_a_try_writes_no_campaign() {
        let mut document = search();
        let first = dispatch(&json!({
            "command": "sample",
            "document": document,
            "procedure": "search",
            "seed": 1
        }));
        let total = first["result"]["outputs"]["total"].as_i64().expect("total");
        document["values"][0]["initial"] = json!(total);
        let tied = dispatch(&json!({
            "command": "sample",
            "document": document,
            "procedure": "search",
            "seed": 1
        }));
        assert_eq!(tied["result"]["outputs"]["success"], true);
        assert_eq!(tied["result"]["outputs"]["clues"], 1);
        document["values"][0]["initial"] = json!(total + 1);
        let missed = dispatch(&json!({
            "command": "sample",
            "document": document,
            "procedure": "search",
            "seed": 1
        }));
        assert_eq!(missed["result"]["outputs"]["success"], false);
        assert_eq!(missed["result"]["outputs"]["clues"], 0);
        assert!(tied.get("applied").is_none());
    }

    #[test]
    fn a_source_identity_ignores_a_renamed_label() {
        let document = json!({
            "procedures": [{
                "id": "mark",
                "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}, "label": "Old"}]
            }]
        });
        let first =
            dispatch(&json!({"command": "source", "document": document, "procedure": "mark"}));
        let renamed = json!({
            "procedures": [{
                "id": "mark",
                "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}, "label": "New"}]
            }]
        });
        let second =
            dispatch(&json!({"command": "source", "document": renamed, "procedure": "mark"}));
        assert_eq!(
            first["steps"][0]["identity"],
            second["steps"][0]["identity"]
        );
        assert_eq!(first["path"], "procedures.mark");
    }
}
