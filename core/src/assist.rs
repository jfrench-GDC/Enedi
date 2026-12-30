//! GM assistance gates.
//!
//! Assist ops and provider proposals are checked before anything is written.
//! A failed check leaves the document and the campaign unchanged.

use serde_json::{json, Value};

pub fn gate_assist_ops(ops: &Value) -> Value {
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
        if matches!(kind_op, "eval" | "exec" | "python" | "sql") {
            issues.push(format!("op {index}: {kind_op} is not an assist op"));
        }
    }
    json!({"ok": issues.is_empty(), "issues": issues})
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn assist_cannot_author_campaign_state() {
        let report = gate_assist_ops(
            &json!([{"op": "upsert", "collection": "locations", "write_state": true}]),
        );
        assert_eq!(report["ok"], false);
        assert!(report["issues"][0]
            .as_str()
            .unwrap()
            .contains("cannot author campaign state"));
    }
}
