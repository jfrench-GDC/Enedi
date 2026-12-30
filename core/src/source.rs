//! Where a procedure came from. Lookup is by id. A moved step keeps its identity.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// The source of one procedure: its place in the open book, which owns every rule it holds.
pub fn resolve_source(
    document: &Value,
    procedure_id: &str,
    mechanics: &Value,
    step: Option<&str>,
) -> Value {
    let proc = document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(procedure_id));
    let Some(proc) = proc else {
        return json!({"error": "no procedure", "id": procedure_id});
    };
    let mut listed = Vec::new();
    let mut chosen = Value::Null;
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
        let row = json!({
            "identity": step_identity(item),
            "index": index,
            "op": item.get("op").cloned().unwrap_or(Value::Null),
            "resource": item.get("resource").and_then(Value::as_str).unwrap_or(""),
        });
        if step.is_some_and(|want| row["identity"].as_str() == Some(want)) {
            chosen = row.clone();
        }
        listed.push(row);
    }
    let baked = baked_reaction(proc);
    let current = current_reaction(mechanics);
    let recorded = baked.map(|value| digest_of(&json!({"reactions_per_round": value})));
    let live = current.map(|value| digest_of(&json!({"reactions_per_round": value})));
    let stale = recorded.is_some() && live.is_some() && recorded != live;
    json!({
        "id": procedure_id,
        "path": format!("procedures.{procedure_id}"),
        "symbol": procedure_id,
        "steps": listed,
        "step": chosen,
        "recorded": recorded,
        "current": live,
        "stale": stale,
    })
}

fn step_identity(step: &Value) -> String {
    digest_of(&bare(step))
}

fn bare(step: &Value) -> Value {
    let Some(map) = step.as_object() else {
        return step.clone();
    };
    let mut cleaned = serde_json::Map::new();
    for (key, value) in map {
        if key == "label" || key == "source" {
            continue;
        }
        if matches!(key.as_str(), "steps" | "then" | "else") {
            if let Some(rows) = value.as_array() {
                cleaned.insert(
                    key.clone(),
                    Value::Array(
                        rows.iter()
                            .map(|item| {
                                if item.is_object() {
                                    bare(item)
                                } else {
                                    item.clone()
                                }
                            })
                            .collect(),
                    ),
                );
                continue;
            }
        }
        cleaned.insert(key.clone(), value.clone());
    }
    Value::Object(cleaned)
}

fn baked_reaction(proc: &Value) -> Option<i64> {
    proc.get("steps")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|step| {
            step.get("op").and_then(Value::as_str) == Some("adjust")
                && step.get("resource").and_then(Value::as_str) == Some("reaction")
        })
        .and_then(|step| step.get("set"))
        .and_then(|set| set.get("lit"))
        .and_then(Value::as_i64)
}

fn current_reaction(mechanics: &Value) -> Option<i64> {
    mechanics.get("reactions_per_round").and_then(Value::as_i64)
}

fn digest_of(value: &Value) -> String {
    format!("{:x}", Sha256::digest(canonical(value).as_bytes()))
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(true) => "true".into(),
        Value::Bool(false) => "false".into(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(items) => {
            let mut out = String::from("[");
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&canonical(item));
            }
            out.push(']');
            out
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let mut out = String::from("{");
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(key).unwrap());
                out.push(':');
                out.push_str(&canonical(&map[*key]));
            }
            out.push('}');
            out
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_renamed_step_keeps_its_identity_and_a_changed_setting_is_stale() {
        let document = json!({
            "procedures": [{
                "id": "open_pool",
                "label": "Open the pool",
                "steps": [
                    {"op": "adjust", "resource": "reaction", "set": {"lit": 1}, "label": "Spend"},
                    {"op": "roll", "sides": 6}
                ]
            }]
        });
        let first = resolve_source(
            &document,
            "open_pool",
            &json!({"reactions_per_round": 1}),
            None,
        );
        assert_eq!(first["path"], "procedures.open_pool");
        assert_eq!(first["stale"], false);
        let identity = first["steps"][0]["identity"].as_str().unwrap().to_string();
        let mut renamed = document.clone();
        renamed["procedures"][0]["label"] = json!("The pool");
        renamed["procedures"][0]["steps"][0]["label"] = json!("Pay");
        let again = resolve_source(
            &renamed,
            "open_pool",
            &json!({"reactions_per_round": 2}),
            Some(&identity),
        );
        assert_eq!(again["steps"][0]["identity"], identity);
        assert_eq!(again["stale"], true);
        assert_eq!(again["step"]["identity"], identity);
    }
}
