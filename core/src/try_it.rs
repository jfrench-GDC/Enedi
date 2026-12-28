//! Try a procedure document without starting the Python runner.
//!
//! Studio Try It sends the open document, the procedure, and any forced faces.
//! The executor plays that procedure. A refused try leaves no campaign behind.

use serde_json::{json, Value};

use crate::executor::apply_command;

const TEMPLATES: &str = include_str!("try_templates.json");

/// One JSON command: `template`, `sample`, or `try`.
pub fn dispatch(payload: &Value) -> Value {
    let command = payload.get("command").and_then(Value::as_str).unwrap_or("");
    match command {
        "template" => template(
            payload
                .get("template")
                .and_then(Value::as_str)
                .unwrap_or("fear"),
        ),
        "sample" | "try" => sample(payload),
        _ => json!({"error": "unknown command"}),
    }
}

fn template(name: &str) -> Value {
    let templates: Value = serde_json::from_str(TEMPLATES).unwrap_or(json!({}));
    templates
        .get(name)
        .cloned()
        .unwrap_or_else(|| json!({"error": format!("unknown template {name}")}))
}

fn sample(payload: &Value) -> Value {
    let document = payload.get("document").cloned().unwrap_or(Value::Null);
    let procedures = document
        .get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if procedures.is_empty() {
        return json!({
            "diagnostics": [{"path": "procedures", "message": "a try needs a procedure document", "severity": "error"}],
            "result": Value::Null,
            "procedure": payload.get("procedure").cloned().unwrap_or(json!("")),
        });
    }
    let procedure = payload
        .get("procedure")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .or_else(|| {
            procedures
                .first()
                .and_then(|row| row.get("id"))
                .and_then(Value::as_str)
                .map(str::to_string)
        })
        .unwrap_or_default();
    let document = match with_sources(document, &procedure) {
        Ok(document) => document,
        Err(faults) => {
            return json!({
                "diagnostics": faults,
                "result": Value::Null,
                "procedure": procedure,
            });
        }
    };
    let action = document["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(procedure.as_str()))
        .cloned()
        .unwrap_or(json!({}));
    let mut inputs = payload
        .get("inputs")
        .cloned()
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}));
    fill_inputs(&document, &action, &mut inputs);
    let mut fixture = Value::Null;
    if payload.get("fixture").and_then(Value::as_str) == Some("shown-faces")
        && procedure == "open_pool"
    {
        inputs = json!({"brawn": 3, "finesse": 0, "vision": 2, "insight": 1});
        fixture = json!({"id": "shown-faces", "label": "Recorded", "inputs": inputs.clone()});
    }
    let seed = payload.get("seed").and_then(Value::as_i64).unwrap_or(1);
    let mut session = json!({
        "document": document,
        "seed_state": {"state": seed},
    });
    if let Some(force) = payload.get("force") {
        session["force"] = force.clone();
    }
    let named = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
    };
    let actor = named("actor").or_else(|| named("seat")).unwrap_or("table");
    let mut play = json!({
        "schema": 1,
        "type": "play",
        "id": "sample-1",
        "procedure": procedure,
        "actor": actor,
        "inputs": inputs,
    });
    if let Some(target) = named("target") {
        play["target"] = json!(target);
        play["view"] = scene(&session["document"], &procedure, actor, target);
    }
    let mut body = match apply_command(&session.to_string(), &play.to_string()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or(json!({})),
        Err(error) => {
            return json!({
                "diagnostics": [{"path": procedure, "message": error, "severity": "error"}],
                "result": Value::Null,
                "procedure": procedure,
            });
        }
    };
    if let Some(next) = answer_pause(&body, payload, actor) {
        match next {
            Ok(answered) => body = answered,
            Err(error) => {
                return json!({
                    "diagnostics": [{"path": procedure, "message": error, "severity": "error"}],
                    "result": Value::Null,
                    "procedure": procedure,
                });
            }
        }
    }
    let session = body.get("session").cloned().unwrap_or(json!({}));
    let mut out = json!({
        "diagnostics": [],
        "procedure": procedure,
        "result": {
            "status": body.get("status").cloned().unwrap_or(Value::Null),
            "outputs": body.get("outputs").cloned().unwrap_or(json!({})),
            "explanation": session.get("explanation").cloned().unwrap_or(json!([])),
            "changes": changes(&document, &session, &body),
            "events": body.get("events").and_then(Value::as_array).map(|rows| rows.iter().take(8).cloned().collect::<Vec<_>>()).unwrap_or_default(),
            "trace": session.get("trace").and_then(Value::as_array).map(|rows| {
                let start = rows.len().saturating_sub(12);
                rows[start..].to_vec()
            }).unwrap_or_default(),
            "pool": pool_counts(session.get("values")),
            "zones": session.get("zones").cloned().unwrap_or(json!({})),
        },
    });
    if !fixture.is_null() {
        out["fixture"] = fixture;
    }
    out
}

/// Resolve the number sources the author chose for this action and the actions
/// it calls. Another action that is not finished yet does not stop the try.
fn with_sources(mut document: Value, procedure: &str) -> Result<Value, Value> {
    if document.get("binding_version").is_none() {
        return Ok(document);
    }
    let mut wanted = vec![procedure.to_string()];
    let mut at = 0;
    while let Some(id) = wanted.get(at).cloned() {
        at += 1;
        let steps = document["procedures"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|row| row["id"] == id.as_str())
            .map(|row| &row["steps"]);
        for step in steps {
            called(step, &mut wanted);
        }
    }
    if let Some(rows) = document["procedures"].as_array_mut() {
        rows.retain(|row| {
            row["id"]
                .as_str()
                .is_some_and(|id| wanted.iter().any(|name| name == id))
        });
    }
    let faults: Vec<Value> = crate::procedure_diagnose::input_sources(&document)
        .into_iter()
        .map(|row| json!({"path": row.path, "message": row.message, "severity": "error"}))
        .collect();
    if !faults.is_empty() {
        return Err(json!(faults));
    }
    crate::input_sources::lower(document)
        .map_err(|error| json!([{"path": procedure, "message": error, "severity": "error"}]))
}

fn called(node: &Value, wanted: &mut Vec<String>) {
    match node {
        Value::Array(items) => items.iter().for_each(|item| called(item, wanted)),
        Value::Object(map) if !map.contains_key("lit") => {
            if let Some(id) = map.get("procedure").and_then(Value::as_str) {
                if !wanted.iter().any(|name| name == id) {
                    wanted.push(id.into());
                }
            }
            map.values().for_each(|value| called(value, wanted));
        }
        _ => {}
    }
}

/// The place an isolated try happens in: the actor, the chosen target, and
/// anyone else the document deals starting cards to. Only the procedure being
/// tried is offered, as in the Python bench.
fn scene(document: &Value, procedure: &str, actor: &str, target: &str) -> Value {
    let rows = |key: &str| {
        document
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    let mut names = vec![actor.to_string()];
    let dealt: Vec<String> = rows("zones")
        .iter()
        .filter_map(|zone| zone["starts"].as_object())
        .flat_map(|starts| starts.keys().cloned())
        .collect();
    for name in std::iter::once(target.to_string()).chain(dealt) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    let seats: Vec<Value> = names
        .iter()
        .map(|name| {
            json!({
                "id": name, "name": name, "kind": if name == actor { "pc" } else { "enemy" },
                "location": "try", "alive": true, "hidden": false,
            })
        })
        .collect();
    let by_id = |key: &str| -> Value {
        rows(key)
            .into_iter()
            .filter_map(|row| Some((row["id"].as_str()?.to_string(), row)))
            .collect::<serde_json::Map<_, _>>()
            .into()
    };
    let mut zones = json!({});
    for zone in rows("zones") {
        let Some(id) = zone["id"].as_str() else {
            continue;
        };
        let opening = zone.get("initial").cloned().unwrap_or(json!([]));
        if zone["owner"] == "personal" {
            for name in &names {
                let cards = zone["starts"].get(name.as_str()).unwrap_or(&opening);
                zones[format!("{name}/{id}")] = cards.clone();
            }
        } else {
            zones[id] = opening;
        }
    }
    let profile: serde_json::Map<String, Value> = rows("values")
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), row["initial"].clone())))
        .collect();
    let mut offered = rows("procedures");
    if offered.iter().any(|row| row.get("player_action").is_some()) {
        for row in &mut offered {
            row["player_action"] = json!(row["id"] == procedure);
        }
    }
    json!({
        "actor": actor, "kind": "pc", "location": "try",
        "alive": true, "present": true, "ended": false,
        "seats": seats, "scene_actors": seats,
        "procedures": offered,
        "resources": by_id("resources"),
        "tracks": by_id("tracks"),
        "zones": zones,
        "zone_meta": rows("zones"),
        "cards": rows("cards"),
        "instruments": rows("instruments"),
        "profile": profile,
        "values": {},
    })
}

fn fill_inputs(document: &Value, action: &Value, inputs: &mut Value) {
    let Some(map) = inputs.as_object_mut() else {
        return;
    };
    let mut numbers = serde_json::Map::new();
    for key in ["values", "resources"] {
        for row in document
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                continue;
            };
            if let Some(initial) = row.get("initial").and_then(Value::as_i64) {
                numbers.insert(id.to_string(), json!(initial));
            }
        }
    }
    for slot in action
        .get("inputs")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if slot.get("type").and_then(Value::as_str) != Some("number") {
            continue;
        }
        let Some(name) = slot.get("name").and_then(Value::as_str) else {
            continue;
        };
        if map.contains_key(name) {
            continue;
        }
        if let Some(value) = numbers.get(name) {
            map.insert(name.to_string(), value.clone());
        }
    }
}

fn answer_pause(body: &Value, payload: &Value, actor: &str) -> Option<Result<Value, String>> {
    let pause = body
        .pointer("/session/pause")
        .cloned()
        .unwrap_or(Value::Null);
    if pause.is_null() {
        return None;
    }
    let session = body.get("session").cloned().unwrap_or_else(|| body.clone());
    if pause.get("participant").and_then(Value::as_str).is_none() {
        let option = payload.get("player_option").and_then(Value::as_str)?;
        let handles = pause.get("handles").and_then(Value::as_array)?;
        if !handles.iter().any(|row| row.as_str() == Some(option)) {
            return None;
        }
        let command = json!({
            "schema": 1,
            "type": "answer",
            "id": "sample-player",
            "actor": actor,
            "choice": {"option": option},
        });
        return Some(
            apply_command(&session.to_string(), &command.to_string())
                .and_then(|text| serde_json::from_str(&text).map_err(|err| err.to_string())),
        );
    }
    if pause.get("participant").and_then(Value::as_str) == Some("gm")
        && pause.get("external").and_then(Value::as_bool) == Some(true)
    {
        let number = payload.get("gm_value").and_then(Value::as_i64)?;
        let command = json!({
            "schema": 1,
            "type": "answer",
            "id": "sample-gm",
            "actor": "gm",
            "choice": {"value": number},
        });
        return Some(
            apply_command(&session.to_string(), &command.to_string())
                .and_then(|text| serde_json::from_str(&text).map_err(|err| err.to_string())),
        );
    }
    None
}

fn pool_counts(values: Option<&Value>) -> Value {
    let names = ["brawn", "finesse", "vision", "insight"];
    let mut found = serde_json::Map::new();
    let Some(map) = values.and_then(Value::as_object) else {
        return json!({});
    };
    for (key, value) in map {
        let Some(name) = resource_name(key) else {
            continue;
        };
        if names.contains(&name.as_str()) {
            if let Some(number) = value.as_i64() {
                found.insert(name, json!(number));
            }
        }
    }
    Value::Object(found)
}

fn resource_name(key: &str) -> Option<String> {
    if !key.starts_with('[') {
        return None;
    }
    let parts: Value = serde_json::from_str(key).ok()?;
    parts
        .as_array()
        .and_then(|rows| rows.get(1))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn changes(document: &Value, session: &Value, body: &Value) -> Vec<Value> {
    let mut lines = Vec::new();
    for mutation in session
        .get("mutations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let key = mutation.get("key").and_then(Value::as_array);
        let Some(key) = key else { continue };
        if key.len() != 2 || mutation.get("refunded").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let source = if key[0].as_str() == Some("track") {
            "tracks"
        } else {
            "resources"
        };
        let id = key[1].as_str().unwrap_or("");
        let label = document
            .get(source)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|row| row.get("label").and_then(Value::as_str).or(Some(id)))
            .unwrap_or(id);
        lines.push(json!(format!(
            "{label} · {} → {}",
            mutation.get("before").cloned().unwrap_or(Value::Null),
            mutation.get("after").cloned().unwrap_or(Value::Null)
        )));
    }
    for (key, cards) in session["zones"].as_object().into_iter().flatten() {
        // A personal pile is stored as `mara/hand` or `mara.zone.hand`.
        let (owner, id) = key
            .split_once(".zone.")
            .or_else(|| key.split_once('/'))
            .unwrap_or(("", key));
        let zone = document["zones"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["id"] == id)
            .unwrap_or(&Value::Null);
        let count = |cards: &Value| cards.as_array().map_or(0, Vec::len);
        let before = count(zone["starts"].get(owner).unwrap_or(&zone["initial"]));
        let after = count(cards);
        if before != after {
            lines.push(json!(format!("{key} · {before} → {after} cards")));
        }
    }
    for event in body
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if event.get("id").and_then(Value::as_str) == Some("learn")
            && event.get("for").and_then(Value::as_str) == Some("scenario")
        {
            let fact = event
                .pointer("/payload/fact")
                .and_then(Value::as_str)
                .unwrap_or("");
            lines.push(json!(format!("Teach the actor · {fact}")));
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_it_plays_the_open_procedure_and_a_template_keeps_its_revision() {
        let fear = dispatch(&json!({"command": "template", "template": "fear"}));
        assert_eq!(fear["revision"], "fear-1");
        assert_eq!(fear["procedures"][0]["id"], "resolve_fear");
        let played = dispatch(&json!({
            "command": "sample",
            "procedure": "mark",
            "seed": 1,
            "document": {
                "procedures": [{
                    "id": "mark",
                    "outputs": [{"name": "success", "type": "boolean"}],
                    "steps": [{
                        "op": "set",
                        "name": "success",
                        "type": "boolean",
                        "value": {"lit": true}
                    }]
                }]
            }
        }));
        assert_eq!(played["result"]["status"], "completed", "{played}");
        assert_eq!(played["result"]["outputs"]["success"], true, "{played}");
        let missing = dispatch(&json!({"command": "try"}));
        assert!(missing["result"].is_null());
        let pool = dispatch(&json!({
            "command": "sample",
            "procedure": "open_pool",
            "fixture": "shown-faces",
            "document": {
                "procedures": [{
                    "id": "open_pool",
                    "inputs": [
                        {"name": "brawn", "type": "number"},
                        {"name": "finesse", "type": "number"},
                        {"name": "vision", "type": "number"},
                        {"name": "insight", "type": "number"}
                    ],
                    "steps": [
                        {"op": "adjust", "resource": "brawn", "set": {"ref": "input.brawn"}},
                        {"op": "adjust", "resource": "finesse", "set": {"ref": "input.finesse"}},
                        {"op": "adjust", "resource": "vision", "set": {"ref": "input.vision"}},
                        {"op": "adjust", "resource": "insight", "set": {"ref": "input.insight"}}
                    ]
                }],
                "resources": [
                    {"id": "brawn", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
                    {"id": "finesse", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
                    {"id": "vision", "min": 0, "max": 9, "initial": 0, "owner": "personal"},
                    {"id": "insight", "min": 0, "max": 9, "initial": 0, "owner": "personal"}
                ]
            }
        }));
        assert_eq!(pool["fixture"]["label"], "Recorded", "{pool}");
        assert_eq!(pool["result"]["pool"]["brawn"], 3, "{pool}");
        assert_eq!(pool["result"]["pool"]["vision"], 2, "{pool}");
    }

    #[test]
    fn a_try_reads_each_number_from_the_source_the_author_chose() {
        let document = |source: Value| {
            json!({
                "version": 1, "binding_version": 2, "revision": "1",
                "resources": [
                    {"id": "force", "label": "Force", "min": 0, "max": 9, "initial": 4, "owner": "personal"},
                    {"id": "store", "label": "Store", "min": 0, "max": 99, "initial": 0, "owner": "shared"}
                ],
                "values": [{"id": "limit", "label": "Limit", "type": "number", "initial": 7}],
                "procedures": [
                    {"id": "push", "label": "Push", "player_action": true, "outputs": [],
                     "inputs": [source],
                     "steps": [{"op": "adjust", "resource": "store", "amount": {"ref": "input.force"}}]},
                    {"id": "unfinished", "label": "Unfinished", "player_action": true, "outputs": [],
                     "inputs": [{"name": "force", "type": "number"}], "steps": []}
                ]
            })
        };
        let sample = |document: Value| {
            dispatch(
                &json!({"command": "sample", "procedure": "push", "seed": 1, "document": document}),
            )
        };
        let chosen = sample(document(
            json!({"name": "force", "type": "number", "source": {"ref": "value.limit"}}),
        ));
        assert_eq!(
            chosen["result"]["changes"],
            json!(["Store · 0 → 7"]),
            "{chosen}"
        );
        let open = sample(document(json!({"name": "force", "type": "number"})));
        assert!(open["result"].is_null(), "{open}");
        assert_eq!(
            open["diagnostics"][0]["path"],
            "procedures.push.inputs.force.source"
        );
    }
}
