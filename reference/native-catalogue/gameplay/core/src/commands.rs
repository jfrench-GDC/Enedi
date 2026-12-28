//! Browser command identity. A retry of the same play keeps the outstanding id.

use serde_json::{Map, Value};

const GM_OPS: &[&str] = &["end_turn", "procedure_answer", "procedure_cancel"];

pub fn tracked(path: &str, body: &Value) -> bool {
    if !body.is_object() {
        return false;
    }
    if path == "/api/act" {
        return true;
    }
    path == "/api/gm/act"
        && body
            .get("op")
            .and_then(Value::as_str)
            .is_some_and(|op| GM_OPS.contains(&op))
}

pub fn fingerprint(path: &str, body: &Value) -> String {
    let mut keys: Vec<&String> = body
        .as_object()
        .map(|map| map.keys().collect())
        .unwrap_or_default();
    keys.sort();
    let mut copy = Map::new();
    for key in keys {
        if key == "command_id" {
            continue;
        }
        if let Some(value) = body.get(key) {
            copy.insert(key.clone(), value.clone());
        }
    }
    format!(
        "{path}\n{}",
        serde_json::to_string(&Value::Object(copy)).unwrap_or_else(|_| "{}".into())
    )
}

pub fn needs_mint(path: &str, body: &Value, pending: &Value) -> bool {
    if !tracked(path, body) {
        return false;
    }
    if body
        .get("command_id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return false;
    }
    let mark = fingerprint(path, body);
    pending_map(pending)
        .get(&mark)
        .and_then(Value::as_str)
        .is_none_or(|id| id.is_empty())
}

pub fn stamp(path: &str, body: &Value, pending: &Value, minted: &str) -> Value {
    if !tracked(path, body) {
        return json_stamp(body, pending);
    }
    if body
        .get("command_id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
    {
        return json_stamp(body, pending);
    }
    let mark = fingerprint(path, body);
    let mut next = pending_map(pending);
    let command_id = next
        .get(&mark)
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .unwrap_or(minted)
        .to_string();
    next.insert(mark, Value::String(command_id.clone()));
    let mut stamped = body.as_object().cloned().unwrap_or_default();
    stamped.insert("command_id".into(), Value::String(command_id));
    json_stamp(&Value::Object(stamped), &Value::Object(next))
}

pub fn settle(path: &str, body: &Value, pending: &Value) -> Value {
    if !tracked(path, body) {
        return pending_map(pending).into();
    }
    let mark = fingerprint(path, body);
    let mut next = pending_map(pending);
    next.remove(&mark);
    Value::Object(next)
}

fn pending_map(pending: &Value) -> Map<String, Value> {
    pending.as_object().cloned().unwrap_or_default()
}

fn json_stamp(body: &Value, pending: &Value) -> Value {
    serde_json::json!({
        "body": body,
        "pending": pending_map(pending),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_retry_reuses_the_outstanding_id_and_a_different_play_does_not() {
        let first = stamp(
            "/api/act",
            &json!({"type": "kernel_action", "action": "mark"}),
            &json!({}),
            "cmd-1",
        );
        assert_eq!(first["body"]["command_id"], "cmd-1");
        let retry = stamp(
            "/api/act",
            &json!({"type": "kernel_action", "action": "mark"}),
            &first["pending"],
            "cmd-2",
        );
        assert_eq!(retry["body"]["command_id"], "cmd-1");
        let other = stamp(
            "/api/act",
            &json!({"type": "kernel_action", "action": "spend"}),
            &retry["pending"],
            "cmd-3",
        );
        assert_eq!(other["body"]["command_id"], "cmd-3");
        assert!(!needs_mint(
            "/api/act",
            &json!({"type": "kernel_action", "action": "mark"}),
            &retry["pending"],
        ));
        assert!(needs_mint(
            "/api/act",
            &json!({"type": "kernel_action", "action": "spend"}),
            &json!({}),
        ));
        let settled = settle("/api/act", &retry["body"], &other["pending"]);
        assert!(settled
            .get(fingerprint("/api/act", &retry["body"]))
            .is_none());
        assert_eq!(
            settled
                .as_object()
                .unwrap()
                .values()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>(),
            vec!["cmd-3"]
        );
    }

    #[test]
    fn an_untracked_path_keeps_the_body() {
        let stamped = stamp("/api/look", &json!({}), &json!({}), "cmd-1");
        assert!(stamped["body"].get("command_id").is_none());
    }
}
