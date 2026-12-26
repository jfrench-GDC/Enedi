//! Native table host. Two clients talk to one saved campaign.
//!
//! The host restores session presence from the campaign file, applies attached
//! procedure commands, and projects each seat. It does not start Python.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;

use serde_json::{json, Value};

use crate::session_host::session_host;
use crate::store::Store;

pub struct NativeHost {
    pub path: String,
    pub campaign_id: String,
    state: Mutex<Value>,
}

impl NativeHost {
    pub fn open(path: &str, campaign_id: &str, campaign: Value) -> Result<Self, String> {
        let restored = call(json!({
            "op": "restore",
            "path": path,
            "campaign_id": campaign_id,
        }))?;
        let mut state = restored.get("state").cloned().unwrap_or(json!({}));
        if state.get("shutdown") == Some(&json!(true)) {
            if let Some(object) = state.as_object_mut() {
                object.insert("shutdown".into(), json!(false));
            }
        }
        let already = state
            .get("campaigns")
            .and_then(|campaigns| campaigns.get(campaign_id))
            .is_some();
        if !already {
            // A Studio seed carries the authored campaign, including secrets the
            // catalog snapshot does not store. An empty host stub still loads
            // the saved snapshot when one exists.
            let stored = saved_campaign(path, campaign_id);
            let campaign = if campaign_carries_session(&campaign) {
                campaign
            } else {
                stored.unwrap_or(campaign)
            };
            let campaign = lift_campaign(campaign);
            let saved = call(json!({
                "op": "save",
                "state": state,
                "campaign_id": campaign_id,
                "campaign": campaign,
            }))?;
            state = saved.get("state").cloned().unwrap_or(state);
        } else if let Some(campaign) = state
            .get("campaigns")
            .and_then(|campaigns| campaigns.get(campaign_id))
            .cloned()
        {
            let lifted = lift_campaign(campaign.clone());
            if lifted != campaign {
                let saved = call(json!({
                    "op": "save",
                    "state": state,
                    "campaign_id": campaign_id,
                    "campaign": lifted,
                }))?;
                state = saved.get("state").cloned().unwrap_or(state);
            }
        }
        persist(path, campaign_id, &state)?;
        Ok(Self {
            path: path.to_string(),
            campaign_id: campaign_id.to_string(),
            state: Mutex::new(state),
        })
    }

    pub fn has_table_tokens(&self) -> bool {
        let Ok(state) = self.state.lock() else {
            return false;
        };
        state
            .get("tokens")
            .and_then(|tokens| tokens.get("host"))
            .and_then(Value::as_str)
            .is_some_and(|token| !token.is_empty())
    }

    pub fn request(&self, body: Value) -> Result<Value, String> {
        self.apply(body, false)
    }

    pub fn client_request(&self, body: Value) -> Result<Value, String> {
        self.apply(body, true)
    }

    fn apply(&self, body: Value, client: bool) -> Result<Value, String> {
        let mut request = body;
        let mut state = self.state.lock().map_err(|err| err.to_string())?;
        if client {
            if let Some(denied) = authorize(&state, &request) {
                return Ok(client_payload(denied, &state, &request));
            }
            strip_client_fields(&mut request);
        }
        request["state"] = state.clone();
        if request.get("campaign_id").is_none() {
            request["campaign_id"] = json!(self.campaign_id);
        }
        if request.get("path").is_none() {
            request["path"] = json!(self.path);
        }
        let response = call(request.clone())?;
        if let Some(next) = response.get("state") {
            persist(&self.path, &self.campaign_id, next)?;
            *state = next.clone();
        }
        if client {
            Ok(client_payload(response, &state, &request))
        } else {
            Ok(response)
        }
    }
}

fn saved_campaign(path: &str, campaign_id: &str) -> Option<Value> {
    let store = Store::open(path).ok()?;
    store.load_snapshot(campaign_id).ok()
}

fn campaign_carries_session(campaign: &Value) -> bool {
    campaign.get("title").is_some()
        || campaign.get("secret").is_some()
        || campaign
            .get("seats")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        || campaign
            .get("facts")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        || campaign
            .pointer("/document/procedures")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
}

fn lift_campaign(mut campaign: Value) -> Value {
    if campaign.get("document").is_none() {
        if let Some(document) = campaign
            .pointer("/runtime/document")
            .cloned()
            .filter(|document| document.is_object())
        {
            if let Some(object) = campaign.as_object_mut() {
                object.insert("document".into(), document);
            }
        }
    }
    campaign
}

fn persist(path: &str, campaign_id: &str, state: &Value) -> Result<(), String> {
    let saved = call(json!({
        "op": "persist",
        "state": state,
        "path": path,
        "campaign_id": campaign_id,
    }))?;
    if saved.get("ok") == Some(&json!(true)) {
        Ok(())
    } else {
        Err(saved
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("could not persist session presence")
            .to_string())
    }
}

fn call(request: Value) -> Result<Value, String> {
    let body = session_host(&request.to_string())?;
    serde_json::from_str(&body).map_err(|err| err.to_string())
}

fn strip_client_fields(request: &mut Value) {
    if let Some(object) = request.as_object_mut() {
        object.remove("state");
        object.remove("path");
        object.remove("role");
        object.remove("session");
    }
}

fn authorize(state: &Value, request: &Value) -> Option<Value> {
    let op = request.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "authenticate" | "join" => None,
        "reconnect" => authorize_reconnect(state, request),
        "tokens" | "save" | "fail_save" | "shutdown" | "persist" | "restore" => {
            require_role(state, request, "gm")
        }
        _ => require_any_role(state, request),
    }
}

fn authorize_reconnect(state: &Value, request: &Value) -> Option<Value> {
    require_any_role(state, request)?;
    let seat = request.get("seat").and_then(Value::as_str).unwrap_or("");
    let claim_id = request
        .get("claim_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let held = state.get("seats").and_then(|seats| seats.get(seat));
    let held_claim = held
        .and_then(|held| held.get("claim_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let held_connection = held
        .and_then(|held| held.get("connection_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !seat.is_empty()
        && !claim_id.is_empty()
        && held_claim == claim_id
        && claim_id != held_connection
    {
        return None;
    }
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let stored_claim = state
        .get("connection_claims")
        .and_then(|claims| claims.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !claim_id.is_empty() && stored_claim == claim_id && claim_id != connection_id {
        return None;
    }
    let holds_private_seat_claim =
        state
            .get("seats")
            .and_then(Value::as_object)
            .is_some_and(|seats| {
                seats.values().any(|held| {
                    held.get("connection_id").and_then(Value::as_str) == Some(connection_id)
                        && held.get("claim_id").and_then(Value::as_str) == Some(claim_id)
                        && !claim_id.is_empty()
                        && claim_id != connection_id
                })
            });
    if holds_private_seat_claim {
        return None;
    }
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    let host = state
        .get("tokens")
        .and_then(|tokens| tokens.get("host"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let given = request.get("token").and_then(Value::as_str).unwrap_or("");
    if role == Some("gm") && !host.is_empty() && given == host {
        None
    } else {
        Some(denied(state, "this connection is not authenticated"))
    }
}

fn require_any_role(state: &Value, request: &Value) -> Option<Value> {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    if role != Some("gm") && role != Some("player") {
        return Some(denied(state, "this connection is not authenticated"));
    }
    require_connection_token(state, request, connection_id)
}

fn require_role(state: &Value, request: &Value, needed: &str) -> Option<Value> {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    if role != Some(needed) {
        return Some(denied(
            state,
            "this connection cannot run that host operation",
        ));
    }
    require_connection_token(state, request, connection_id)
}

fn require_connection_token(state: &Value, request: &Value, connection_id: &str) -> Option<Value> {
    let expected = state
        .get("connection_tokens")
        .and_then(|tokens| tokens.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("");
    let given = request
        .get("connection_token")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !expected.is_empty() && given == expected {
        None
    } else {
        Some(denied(
            state,
            "this request is not bound to the authenticated connection",
        ))
    }
}

fn denied(state: &Value, message: &str) -> Value {
    json!({
        "ok": false,
        "applied": false,
        "code": "DENIED",
        "message": message,
        "state": state,
    })
}

fn client_payload(mut response: Value, state: &Value, request: &Value) -> Value {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .or_else(|| response.get("connection_id").and_then(Value::as_str))
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("player");
    if role != "gm" {
        if response.get("view").is_some() && !connection_id.is_empty() {
            let projected = call(json!({
                "op": "project",
                "state": state,
                "connection_id": connection_id,
            }))
            .ok();
            if projected
                .as_ref()
                .is_some_and(|body| body.get("ok") == Some(&json!(true)))
            {
                if let Some(view) = projected.as_ref().and_then(|body| body.get("view")) {
                    response["view"] = view.clone();
                }
            } else if let Some(object) = response.as_object_mut() {
                // A refused projection must not leave the saved campaign on the wire.
                object.remove("view");
            }
        }
        hide_gm_pause(&mut response);
    }
    redact_client(&mut response, role == "gm");
    response
}

fn hide_gm_pause(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for key in ["pause", "waiting"] {
                let gm_pause = map
                    .get(key)
                    .and_then(|pause| pause.get("participant"))
                    .and_then(Value::as_str)
                    == Some("gm");
                if gm_pause {
                    map.remove(key);
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    hide_gm_pause(child);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                hide_gm_pause(item);
            }
        }
        _ => {}
    }
}

fn redact_client(value: &mut Value, gm: bool) {
    match value {
        Value::Object(map) => {
            map.remove("state");
            map.remove("tokens");
            map.remove("connection_tokens");
            map.remove("connection_claims");
            if !gm {
                map.remove("receipts");
            }
            map.remove("previous");
            map.remove("host_token");
            map.remove("guest_token");
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    redact_client(child, gm);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_client(item, gm);
            }
        }
        _ => {}
    }
}

pub fn serve(_host: Arc<NativeHost>, addr: &str) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr).map_err(|err| err.to_string())?;
    listener
        .set_nonblocking(false)
        .map_err(|err| err.to_string())?;
    Ok(listener)
}

pub fn serve_forever(host: Arc<NativeHost>, listener: TcpListener) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        let host = Arc::clone(&host);
        thread::spawn(move || {
            let _ = handle(host, stream);
        });
    }
}

fn handle(host: Arc<NativeHost>, mut stream: TcpStream) -> Result<(), String> {
    let request = read_http_request(&mut stream)?;
    let response = host.client_request(request)?;
    let payload = response.to_string();
    let reply = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    stream
        .write_all(reply.as_bytes())
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn read_http_request(stream: &mut TcpStream) -> Result<Value, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    let header_end = loop {
        let n = stream.read(&mut chunk).map_err(|err| err.to_string())?;
        if n == 0 {
            break buf
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .map(|index| index + 4);
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(index) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break Some(index + 4);
        }
        if buf.len() > 1_000_000 {
            return Err("the request is too large".into());
        }
    };
    let Some(header_end) = header_end else {
        return Ok(json!({"op": "lobby", "connection_id": "table"}));
    };
    let headers = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let length = content_length(&headers).unwrap_or(0);
    if length > 1_000_000 {
        return Err("the request is too large".into());
    }
    while buf.len() < header_end + length {
        let n = stream.read(&mut chunk).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > 1_000_000 {
            return Err("the request is too large".into());
        }
    }
    let body = if length == 0 {
        String::from_utf8_lossy(&buf[header_end..])
            .trim()
            .to_string()
    } else {
        let end = (header_end + length).min(buf.len());
        String::from_utf8_lossy(&buf[header_end..end]).to_string()
    };
    if let Some(join) = join_request(&headers) {
        return Ok(join);
    }
    if body.trim().is_empty() {
        Ok(json!({"op": "lobby", "connection_id": "table"}))
    } else {
        serde_json::from_str(body.trim()).map_err(|err| err.to_string())
    }
}

/// A guest invite is `GET /join?k=`. The token stays in the query, not a log line.
fn join_request(headers: &str) -> Option<Value> {
    let line = headers.lines().next()?;
    let mut parts = line.split_whitespace();
    let method = parts.next()?;
    let target = parts.next()?;
    if !method.eq_ignore_ascii_case("GET") {
        return None;
    }
    let (path, query) = target.split_once('?')?;
    if path != "/join" {
        return None;
    }
    let token = query.split('&').find_map(|pair| {
        let (name, value) = pair.split_once('=')?;
        (name == "k" && !value.is_empty()).then_some(value)
    })?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);
    Some(json!({
        "op": "join",
        "connection_id": format!("guest-{stamp}"),
        "token": token,
    }))
}

fn content_length(headers: &str) -> Option<usize> {
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            return value.trim().parse().ok();
        }
    }
    None
}
