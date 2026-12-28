//! GM assistance gates.
//!
//! Assist ops and provider proposals are checked before anything is written.
//! A failed check leaves the document and the campaign unchanged. Human-led
//! play does not need a provider.

use crate::provider::{gate_actions, parse_actions};
use serde_json::{json, Value};

const SCENARIO_COLLECTIONS: &[&str] = &[
    "locations",
    "npcs",
    "items",
    "facts",
    "objectives",
    "encounters",
    "journal",
];

pub fn gate_assist_ops(kind: &str, ops: &Value) -> Value {
    let Some(rows) = ops.as_array() else {
        return json!({"ok": false, "issues": ["assist ops must be a list"]});
    };
    let mut issues = Vec::new();
    for (index, op) in rows.iter().enumerate() {
        let Some(map) = op.as_object() else {
            issues.push(format!("op {index}: must be a mapping"));
            continue;
        };
        if map.get("write_state") == Some(&Value::Bool(true))
            || map.contains_key("campaign")
            || map.contains_key("hp")
        {
            issues.push(format!("op {index}: assist cannot author campaign state"));
            continue;
        }
        let kind_op = map.get("op").and_then(Value::as_str).unwrap_or("");
        if kind_op.is_empty() {
            issues.push(format!("op {index}: missing op"));
            continue;
        }
        let _ = (kind, SCENARIO_COLLECTIONS);
        if matches!(kind_op, "eval" | "exec" | "python" | "sql") {
            issues.push(format!("op {index}: {kind_op} is not an assist op"));
        }
    }
    json!({"ok": issues.is_empty(), "issues": issues})
}

pub fn gate_provider_turn(raw: &str) -> Value {
    let (narration, actions) = parse_actions(raw);
    json!({
        "narration": narration,
        "actions": gate_actions(&actions),
        "writes_state": false,
    })
}

pub fn human_led_ready(manual: bool, provider_name: &str) -> Value {
    json!({
        "ok": true,
        "needs_model": !manual && provider_name != "scripted" && provider_name != "offline" && provider_name != "human",
        "manual": manual,
    })
}

pub fn assist_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let op = value.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "gate_ops" => gate_assist_ops(
            value
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("scenario"),
            value.get("ops").unwrap_or(&Value::Array(vec![])),
        )
        .to_string(),
        "gate_turn" => {
            gate_provider_turn(value.get("raw").and_then(Value::as_str).unwrap_or("")).to_string()
        }
        "human_led" => human_led_ready(
            value
                .get("manual")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            value.get("provider").and_then(Value::as_str).unwrap_or(""),
        )
        .to_string(),
        _ => json!({"ok": false, "error": "unknown assist operation"}).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assist_cannot_author_campaign_state() {
        let report = gate_assist_ops(
            "scenario",
            &json!([{"op": "upsert", "collection": "locations", "write_state": true}]),
        );
        assert_eq!(report["ok"], false);
        assert!(report["issues"][0]
            .as_str()
            .unwrap()
            .contains("cannot author campaign state"));
    }

    #[test]
    fn a_human_led_game_does_not_need_a_model() {
        let report = human_led_ready(true, "");
        assert_eq!(report["ok"], true);
        assert_eq!(report["needs_model"], false);
    }

    #[test]
    fn provider_turn_is_a_proposal() {
        let report = gate_provider_turn(
            "The ring stays.\n```json\n{\"actions\":[{\"type\":\"transfer\",\"from\":\"pc\",\"to\":\"halven\",\"item\":\"ring\"}]}\n```",
        );
        assert_eq!(report["writes_state"], false);
        assert_eq!(report["actions"][0]["type"], "transfer");
    }
}
