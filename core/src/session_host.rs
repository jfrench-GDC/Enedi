//! Session presence for one saved campaign.
//!
//! A connection attaches to a campaign the host has saved. A second connection
//! reads that same save. A command that names no attached session is refused
//! and the save is left unchanged. This module does not apply a command, and
//! it does not read a command id, a digest, a seat, or an offer.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Map, Value};

#[derive(Clone, Debug, PartialEq)]
struct HostState {
    campaigns: Map<String, Value>,
    connections: BTreeMap<String, String>,
}

impl HostState {
    fn empty() -> Self {
        Self {
            campaigns: Map::new(),
            connections: BTreeMap::new(),
        }
    }
}

#[derive(Deserialize)]
struct Request {
    op: String,
    #[serde(default)]
    state: Value,
    #[serde(default)]
    connection_id: Value,
    #[serde(default)]
    campaign_id: Value,
    #[serde(default)]
    campaign: Value,
    /// Accepted from the caller and then discarded. It is not stored or applied.
    #[serde(default)]
    command: Value,
}

pub fn session_host(request: &str) -> Result<String, String> {
    let request: Request = serde_json::from_str(request).map_err(|err| err.to_string())?;
    let state = parse_state(&request.state)?;
    let body = match request.op.as_str() {
        "save" => save(&state, &request.campaign_id, &request.campaign),
        "attach" => attach(&state, &request.connection_id, &request.campaign_id),
        "detach" => detach(&state, &request.connection_id),
        "view" => view(&state, &request.connection_id),
        "submit" => submit(&state, &request.connection_id, &request.command),
        other => return Err(format!("unknown session host op {other}")),
    };
    serde_json::to_string(&body).map_err(|err| err.to_string())
}

fn parse_state(value: &Value) -> Result<HostState, String> {
    if value.is_null() {
        return Ok(HostState::empty());
    }
    let Some(root) = value.as_object() else {
        return Err("session host state must be an object".into());
    };
    let mut state = HostState::empty();
    if let Some(campaigns) = root.get("campaigns") {
        let Some(campaigns) = campaigns.as_object() else {
            return Err("session host campaigns must be an object".into());
        };
        for (id, campaign) in campaigns {
            if !valid_id(id) {
                return Err(format!("saved campaign id {id} is not a usable id"));
            }
            if !campaign.is_object() {
                return Err(format!("saved campaign {id} must be an object"));
            }
            state.campaigns.insert(id.clone(), campaign.clone());
        }
    }
    if let Some(connections) = root.get("connections") {
        let Some(connections) = connections.as_object() else {
            return Err("session host connections must be an object".into());
        };
        for (id, campaign_id) in connections {
            if !valid_id(id) {
                return Err(format!("connection id {id} is not a usable id"));
            }
            let Some(campaign_id) = campaign_id.as_str() else {
                return Err(format!("connection {id} must name a campaign id"));
            };
            if !valid_id(campaign_id) {
                return Err(format!("connection {id} must name a campaign id"));
            }
            state
                .connections
                .insert(id.clone(), campaign_id.to_string());
        }
    }
    Ok(state)
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && !value.chars().any(char::is_whitespace)
}

fn id_text<'a>(value: &'a Value, field: &str, state: &HostState) -> Result<&'a str, Value> {
    match value.as_str() {
        Some(text) if valid_id(text) => Ok(text),
        _ => Err(refusal(
            state,
            "INVALID_ID",
            format!("{field} must be a non-empty id with no whitespace"),
            Some(field),
        )),
    }
}

fn save(state: &HostState, campaign_id: &Value, campaign: &Value) -> Value {
    let campaign_id = match id_text(campaign_id, "campaign_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    if !campaign.is_object() {
        return refusal(
            state,
            "CAMPAIGN_SHAPE",
            "a saved campaign must be a JSON object".into(),
            None,
        );
    }
    let mut saved = state.clone();
    saved
        .campaigns
        .insert(campaign_id.to_string(), campaign.clone());
    ok(
        "SAVED",
        "saved the campaign".into(),
        &saved,
        None,
        Some(campaign_id),
        None,
    )
}

fn attach(state: &HostState, connection_id: &Value, campaign_id: &Value) -> Value {
    let connection_id = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    let campaign_id = match id_text(campaign_id, "campaign_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    let Some(campaign) = state.campaigns.get(campaign_id) else {
        return refusal(
            state,
            "UNKNOWN_CAMPAIGN",
            "no saved campaign has this id; save the campaign before attaching a connection".into(),
            None,
        );
    };
    if let Some(existing) = state.connections.get(connection_id) {
        if existing != campaign_id {
            return refusal(
                state,
                "CONNECTION_BUSY",
                "this connection is already attached to a different campaign; detach it before attaching another".into(),
                None,
            );
        }
    }
    let mut attached = state.clone();
    attached
        .connections
        .insert(connection_id.to_string(), campaign_id.to_string());
    ok(
        "ATTACHED",
        "attached to the saved campaign".into(),
        &attached,
        Some(campaign),
        Some(campaign_id),
        Some(connection_id),
    )
}

fn detach(state: &HostState, connection_id: &Value) -> Value {
    let connection_id = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    if !state.connections.contains_key(connection_id) {
        return no_session(state);
    }
    let mut detached = state.clone();
    detached.connections.remove(connection_id);
    ok(
        "DETACHED",
        "left the session; the saved campaign remains".into(),
        &detached,
        None,
        None,
        Some(connection_id),
    )
}

fn view(state: &HostState, connection_id: &Value) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, campaign)) => ok(
            "VISIBLE",
            "this connection sees the saved campaign".into(),
            state,
            Some(campaign),
            Some(campaign_id),
            Some(&connection_id),
        ),
        Err(body) => body,
    }
}

fn submit(state: &HostState, connection_id: &Value, command: &Value) -> Value {
    // The command is not read for its type, id, or payload.
    let _ = command;
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, _)) => ok(
            "NOT_APPLIED",
            "this connection has a session; the command was not applied".into(),
            state,
            None,
            Some(campaign_id),
            Some(&connection_id),
        ),
        Err(body) => body,
    }
}

fn session_campaign<'a>(
    state: &'a HostState,
    connection_id: &Value,
) -> Result<(String, &'a str, &'a Value), Value> {
    let connection_id = id_text(connection_id, "connection_id", state)?.to_string();
    let Some(campaign_id) = state.connections.get(&connection_id) else {
        return Err(no_session(state));
    };
    let Some(campaign) = state.campaigns.get(campaign_id) else {
        return Err(refusal(
            state,
            "UNKNOWN_CAMPAIGN",
            "this connection names a campaign the host has not saved".into(),
            None,
        ));
    };
    Ok((connection_id, campaign_id.as_str(), campaign))
}

fn no_session(state: &HostState) -> Value {
    refusal(
        state,
        "NO_SESSION",
        "no session is attached to this connection; attach it to a saved campaign before submitting a command".into(),
        None,
    )
}

fn refusal(state: &HostState, code: &str, message: String, field: Option<&str>) -> Value {
    let mut body = base(false, code, message, state);
    if let Some(field) = field {
        body.insert("field".into(), json!(field));
    }
    Value::Object(body)
}

fn ok(
    code: &str,
    message: String,
    state: &HostState,
    view: Option<&Value>,
    campaign_id: Option<&str>,
    connection_id: Option<&str>,
) -> Value {
    let mut body = base(true, code, message, state);
    if let Some(view) = view {
        body.insert("view".into(), view.clone());
    }
    if let Some(campaign_id) = campaign_id {
        body.insert("campaign_id".into(), json!(campaign_id));
    }
    if let Some(connection_id) = connection_id {
        body.insert("connection_id".into(), json!(connection_id));
    }
    Value::Object(body)
}

fn base(ok: bool, code: &str, message: String, state: &HostState) -> Map<String, Value> {
    let mut body = Map::new();
    body.insert("ok".into(), json!(ok));
    body.insert("applied".into(), json!(false));
    body.insert("code".into(), json!(code));
    body.insert("message".into(), json!(message));
    body.insert("state".into(), state_value(state));
    body
}

fn state_value(state: &HostState) -> Value {
    let mut campaigns = Map::new();
    for (id, campaign) in &state.campaigns {
        campaigns.insert(id.clone(), campaign.clone());
    }
    let mut connections = Map::new();
    for (id, campaign_id) in &state.connections {
        connections.insert(id.clone(), json!(campaign_id));
    }
    json!({
        "campaigns": campaigns,
        "connections": connections,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved() -> Value {
        json!({
            "place": "dock",
            "hp": 4,
            "note": "the lantern is lit"
        })
    }

    fn call(request: Value) -> Value {
        let body = session_host(&request.to_string()).expect("host request");
        serde_json::from_str(&body).expect("host response")
    }

    fn state_of(body: &Value) -> Value {
        body.get("state").cloned().unwrap_or(Value::Null)
    }

    #[test]
    fn a_second_connection_sees_the_same_saved_campaign() {
        let saved = saved();
        let stored = call(json!({
            "op": "save",
            "campaign_id": "dock-campaign",
            "campaign": saved,
        }));
        assert!(stored["ok"].as_bool().unwrap());
        assert!(!stored["applied"].as_bool().unwrap());
        assert_eq!(stored["code"], "SAVED");

        let first = call(json!({
            "op": "attach",
            "state": state_of(&stored),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let second = call(json!({
            "op": "attach",
            "state": state_of(&first),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
        }));
        assert_eq!(first["view"], saved);
        assert_eq!(second["view"], saved);
        assert_eq!(first["view"], second["view"]);
        assert_eq!(second["state"]["campaigns"].as_object().unwrap().len(), 1);

        let again = call(json!({
            "op": "view",
            "state": state_of(&second),
            "connection_id": "ada",
        }));
        let other = call(json!({
            "op": "view",
            "state": state_of(&second),
            "connection_id": "bram",
        }));
        assert_eq!(again["view"], other["view"]);
        assert_eq!(again["view"]["hp"], 4);
    }

    #[test]
    fn a_command_with_no_session_leaves_the_save_unchanged() {
        let stored = call(json!({
            "op": "save",
            "campaign_id": "dock-campaign",
            "campaign": saved(),
        }));
        let other = call(json!({
            "op": "save",
            "state": state_of(&stored),
            "campaign_id": "square-campaign",
            "campaign": {"place": "square", "hp": 9},
        }));
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&other),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let before = state_of(&attached);
        let secret = "the-bell-is-under-the-dock";
        let refused = call(json!({
            "op": "submit",
            "state": before,
            "connection_id": "watcher",
            "command": {"type": "play", "id": "cmd-1", "secret": secret, "inputs": {"hp": 0}},
        }));
        assert!(!refused["ok"].as_bool().unwrap());
        assert!(!refused["applied"].as_bool().unwrap());
        assert_eq!(refused["code"], "NO_SESSION");
        assert!(refused.get("view").is_none());
        assert!(refused.get("command").is_none());
        assert_eq!(state_of(&refused), before);
        assert!(!refused.to_string().contains(secret));
        assert_eq!(refused["state"]["campaigns"]["dock-campaign"]["hp"], 4);
        assert_eq!(refused["state"]["campaigns"]["square-campaign"]["hp"], 9);
        assert!(refused["state"]["campaigns"]["dock-campaign"]
            .get("command_log")
            .is_none());
    }

    #[test]
    fn an_attached_command_is_not_applied() {
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": saved(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let before = state_of(&attached);
        let held = call(json!({
            "op": "submit",
            "state": before,
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-9", "inputs": {"hp": 0}},
        }));
        assert!(held["ok"].as_bool().unwrap());
        assert!(!held["applied"].as_bool().unwrap());
        assert_eq!(held["code"], "NOT_APPLIED");
        assert_eq!(held["campaign_id"], "dock-campaign");
        assert_eq!(state_of(&held), before);
        assert_eq!(held["state"]["campaigns"]["dock-campaign"]["hp"], 4);
    }

    #[test]
    fn reloading_the_host_state_keeps_both_connections_on_the_saved_campaign() {
        let second = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "attach",
                "state": state_of(&call(json!({
                    "op": "save",
                    "campaign_id": "dock-campaign",
                    "campaign": saved(),
                }))),
                "connection_id": "ada",
                "campaign_id": "dock-campaign",
            }))),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
        }));
        let reloaded: Value = serde_json::from_str(&state_of(&second).to_string()).unwrap();
        let ada = call(json!({
            "op": "view",
            "state": reloaded,
            "connection_id": "ada",
        }));
        let bram = call(json!({
            "op": "view",
            "state": reloaded,
            "connection_id": "bram",
        }));
        assert_eq!(ada["view"], bram["view"]);
        assert_eq!(ada["view"], saved());
    }

    #[test]
    fn a_replaced_save_is_what_both_connections_see() {
        let first = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": saved(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let both = call(json!({
            "op": "attach",
            "state": state_of(&first),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
        }));
        let revised = json!({"place": "dock", "hp": 3, "note": "the lantern is lit"});
        let stored = call(json!({
            "op": "save",
            "state": state_of(&both),
            "campaign_id": "dock-campaign",
            "campaign": revised,
        }));
        assert_eq!(stored["state"]["connections"]["ada"], "dock-campaign");
        assert_eq!(stored["state"]["connections"]["bram"], "dock-campaign");
        let ada = call(json!({"op": "view", "state": state_of(&stored), "connection_id": "ada"}));
        let bram = call(json!({"op": "view", "state": state_of(&stored), "connection_id": "bram"}));
        assert_eq!(ada["view"], revised);
        assert_eq!(bram["view"], revised);
    }

    #[test]
    fn attaching_an_unknown_campaign_creates_no_connection() {
        let before = state_of(&call(json!({
            "op": "save",
            "campaign_id": "dock-campaign",
            "campaign": saved(),
        })));
        let missing = call(json!({
            "op": "attach",
            "state": before,
            "connection_id": "cara",
            "campaign_id": "missing",
        }));
        assert!(!missing["ok"].as_bool().unwrap());
        assert_eq!(missing["code"], "UNKNOWN_CAMPAIGN");
        assert_eq!(state_of(&missing), before);
        assert!(missing["state"]["connections"].get("cara").is_none());
    }

    #[test]
    fn detaching_one_connection_leaves_the_other_on_the_saved_campaign() {
        let both = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "attach",
                "state": state_of(&call(json!({
                    "op": "save",
                    "campaign_id": "dock-campaign",
                    "campaign": saved(),
                }))),
                "connection_id": "ada",
                "campaign_id": "dock-campaign",
            }))),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
        }));
        let left = call(json!({
            "op": "detach",
            "state": state_of(&both),
            "connection_id": "bram",
        }));
        assert_eq!(left["code"], "DETACHED");
        assert!(left["state"]["connections"].get("bram").is_none());
        assert_eq!(left["state"]["campaigns"]["dock-campaign"]["hp"], 4);
        let ada = call(json!({
            "op": "view",
            "state": state_of(&left),
            "connection_id": "ada",
        }));
        assert_eq!(ada["view"], saved());
        let refused = call(json!({
            "op": "submit",
            "state": state_of(&left),
            "connection_id": "bram",
            "command": {"type": "end_turn"},
        }));
        assert_eq!(refused["code"], "NO_SESSION");
        assert_eq!(
            refused["state"]["campaigns"]["dock-campaign"],
            left["state"]["campaigns"]["dock-campaign"]
        );
    }

    #[test]
    fn a_busy_connection_and_a_blank_id_change_nothing() {
        let ada = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "state": state_of(&call(json!({
                    "op": "save",
                    "campaign_id": "dock-campaign",
                    "campaign": saved(),
                }))),
                "campaign_id": "square-campaign",
                "campaign": {"place": "square", "hp": 9},
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let before = state_of(&ada);
        let busy = call(json!({
            "op": "attach",
            "state": before,
            "connection_id": "ada",
            "campaign_id": "square-campaign",
        }));
        assert_eq!(busy["code"], "CONNECTION_BUSY");
        assert_eq!(state_of(&busy), before);
        let blank = call(json!({
            "op": "submit",
            "state": before,
            "connection_id": " ",
            "command": {"type": "play"},
        }));
        assert_eq!(blank["code"], "INVALID_ID");
        assert_eq!(blank["field"], "connection_id");
        assert_eq!(state_of(&blank), before);
        let shaped = call(json!({
            "op": "save",
            "state": before,
            "campaign_id": "dock-campaign",
            "campaign": ["not", "a", "campaign"],
        }));
        assert_eq!(shaped["code"], "CAMPAIGN_SHAPE");
        assert_eq!(state_of(&shaped), before);
    }

    #[test]
    fn a_dangling_connection_is_refused_without_a_write() {
        let state = json!({
            "campaigns": {},
            "connections": {"ada": "dock-campaign"},
        });
        let refused = call(json!({
            "op": "submit",
            "state": state,
            "connection_id": "ada",
            "command": {"type": "play"},
        }));
        assert_eq!(refused["code"], "UNKNOWN_CAMPAIGN");
        assert!(!refused["applied"].as_bool().unwrap());
        assert_eq!(state_of(&refused), state);
    }

    #[test]
    fn a_malformed_request_is_an_error() {
        let err = session_host("[]").expect_err("not an object");
        assert!(err.contains("expected"));
        let err = session_host(r#"{"op":"invent","state":{}}"#).expect_err("op");
        assert!(err.contains("unknown session host op"));
        let err = session_host(r#"{"op":"view","state":{"campaigns":[]}}"#).expect_err("shape");
        assert!(err.contains("campaigns must be an object"));
    }
}
