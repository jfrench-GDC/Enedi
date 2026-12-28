//! One GM turn: assemble the prompt, ask the provider, and ground the reply.
//!
//! The turn proposes narration and actions. It does not write campaign state.
//! A missing model, a cancel, or a provider failure returns an error and no
//! actions. Scripted replies keep a human-led game playable without a model.

use crate::graph_mirror;
use crate::provider;
use serde_json::{json, Value};

/// Prepare messages, call the provider, and ground the narration.
pub fn turn(request: &str) -> String {
    match serde_json::from_str::<Value>(request) {
        Ok(value) => turn_value(&value).to_string(),
        Err(err) => failed(&format!("could not read this GM turn: {err}")).to_string(),
    }
}

fn turn_value(request: &Value) -> Value {
    let campaign = request.get("campaign").cloned().unwrap_or(json!({}));
    let context = request
        .get("context")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let player_text = request
        .get("player_text")
        .and_then(Value::as_str)
        .unwrap_or("");
    let log_player = request
        .get("log_player")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let routed = request
        .get("routed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let phase = request
        .get("phase")
        .and_then(Value::as_str)
        .unwrap_or("decide");
    let mut history = request
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if log_player {
        history.push(json!({"role": "user", "content": player_text}));
    }
    let decide = routed && phase == "decide";
    let system = if decide {
        request
            .get("decision_system")
            .and_then(Value::as_str)
            .unwrap_or("")
    } else {
        request.get("system").and_then(Value::as_str).unwrap_or("")
    };
    let window = if decide { 3 } else { 8 };
    let mut messages = if decide {
        vec![json!({
            "role": "system",
            "content": format!("{system}\n\nGAME STATE\n{context}"),
        })]
    } else {
        vec![
            json!({"role": "system", "content": system}),
            json!({"role": "system", "content": format!("GAME STATE\n{context}")}),
        ]
    };
    let start = history.len().saturating_sub(window);
    for row in &history[start..] {
        messages.push(ground_history(&campaign, row));
    }
    messages.push(json!({"role": "user", "content": player_text}));

    let mut provider = request
        .get("provider")
        .cloned()
        .unwrap_or(json!({"provider": "scripted"}));
    if let Some(object) = provider.as_object_mut() {
        object.insert("messages".into(), json!(messages));
        object.insert("system".into(), json!(system));
    }
    let reply: Value = serde_json::from_str(&provider::chat(&provider.to_string()))
        .unwrap_or_else(|_| failed("could not read this provider reply"));
    let mut narration = reply
        .get("narration")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !narration.trim().is_empty() {
        narration = graph_mirror::ground_text(&campaign, &narration, None);
    }
    if !narration.trim().is_empty() {
        history.push(json!({"role": "assistant", "content": narration}));
    }
    json!({
        "ok": reply.get("ok").and_then(Value::as_bool).unwrap_or(false),
        "narration": narration,
        "actions": reply.get("actions").cloned().unwrap_or(json!([])),
        "raw": reply.get("raw").cloned().unwrap_or(json!("")),
        "error": reply.get("error").cloned().unwrap_or(Value::Null),
        "history": history,
        "applied": false,
    })
}

fn ground_history(campaign: &Value, message: &Value) -> Value {
    if message.get("role").and_then(Value::as_str) != Some("assistant") {
        return message.clone();
    }
    let text = message.get("content").and_then(Value::as_str).unwrap_or("");
    json!({
        "role": "assistant",
        "content": graph_mirror::ground_text(campaign, text, None),
    })
}

fn failed(error: &str) -> Value {
    json!({
        "ok": false,
        "narration": "",
        "actions": [],
        "raw": "",
        "error": error,
        "history": [],
        "applied": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dock() -> Value {
        json!({
            "current_location": "quay",
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {}},
                "quay": {"id": "quay", "kind": "location", "name": "Quay", "data": {}},
                "chart": {"id": "chart", "kind": "object", "name": "Harbour Chart", "data": {}}
            },
            "edges": [{"src": "chart", "dst": "quay", "relation": "located_at"}]
        })
    }

    #[test]
    fn a_scripted_turn_grounds_the_reply_and_writes_no_state() {
        let campaign = dock();
        let before = campaign.clone();
        let report: Value = serde_json::from_str(&turn(
            &json!({
                "campaign": campaign,
                "context": "Current location: Quay.",
                "system": "You narrate.",
                "player_text": "Look around.",
                "provider": {
                    "provider": "scripted",
                    "responses": ["The Harbour Chart is open on the boards."]
                }
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["applied"], false, "{report}");
        assert!(
            !report["narration"]
                .as_str()
                .unwrap_or("")
                .contains("Harbour Chart"),
            "{report}"
        );
        assert_eq!(before, dock());
    }

    #[test]
    fn a_missing_model_or_cancel_applies_nothing() {
        let missing: Value = serde_json::from_str(&turn(
            &json!({
                "campaign": dock(),
                "context": "Quay.",
                "player_text": "Wait",
                "provider": {"provider": "ollama"}
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(missing["ok"], false, "{missing}");
        assert_eq!(missing["actions"], json!([]));
        assert_eq!(missing["applied"], false);

        let cancelled: Value = serde_json::from_str(&turn(
            &json!({
                "campaign": dock(),
                "context": "Quay.",
                "player_text": "Wait",
                "provider": {
                    "provider": "scripted",
                    "cancel": true,
                    "responses": ["Hello"]
                }
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(cancelled["ok"], false, "{cancelled}");
        assert_eq!(cancelled["actions"], json!([]));
        assert_eq!(cancelled["applied"], false);
    }
}
