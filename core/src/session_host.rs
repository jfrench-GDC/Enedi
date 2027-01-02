//! Session orchestration for one saved campaign.
//!
//! A connection attaches to a campaign the host has saved. A second connection
//! reads that same save. A command that names no attached session is refused
//! and the save is left unchanged. An attached procedure command is applied
//! through [`crate::executor::apply_command`]. Presence, seats, prompts,
//! transcript, and turn order persist with the campaign. Player projections
//! omit secrets, facts that seat has not learned, and piles that seat may
//! not see.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::{json, Map, Value};

use crate::executor::{apply_command, between_actions, remember_refusal};
use crate::scenario_play::{self, Authority};
use crate::seat_view;
use crate::table_facts;

#[derive(Clone, Debug, PartialEq)]
struct HostState {
    campaigns: Map<String, Value>,
    connections: BTreeMap<String, String>,
    seats: Map<String, Value>,
    tokens: Map<String, Value>,
    lobby: Vec<Value>,
    transcript: Vec<Value>,
    turn_order: Vec<Value>,
    receipts: Map<String, Value>,
    roles: BTreeMap<String, String>,
    connection_tokens: BTreeMap<String, String>,
    connection_claims: BTreeMap<String, String>,
    token_seq: u64,
    shutdown: bool,
    fail_next_save: bool,
    previous: Option<Map<String, Value>>,
}

impl HostState {
    fn empty() -> Self {
        Self {
            campaigns: Map::new(),
            connections: BTreeMap::new(),
            seats: Map::new(),
            tokens: Map::new(),
            lobby: Vec::new(),
            transcript: Vec::new(),
            turn_order: Vec::new(),
            receipts: Map::new(),
            roles: BTreeMap::new(),
            connection_tokens: BTreeMap::new(),
            connection_claims: BTreeMap::new(),
            token_seq: 0,
            shutdown: false,
            fail_next_save: false,
            previous: None,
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
    #[serde(default)]
    command: Value,
    #[serde(default)]
    session: Value,
    #[serde(default)]
    seat: Value,
    #[serde(default)]
    role: Value,
    #[serde(default)]
    token: Value,
    #[serde(default)]
    claim_id: Value,
    #[serde(default)]
    path: Value,
    #[serde(default)]
    text: Value,
    #[serde(default)]
    host_token: Value,
    #[serde(default)]
    guest_token: Value,
    #[serde(default)]
    connection_token: Value,
    #[serde(default)]
    saved: Value,
    /// The seat typed this in words. The table then says what it was taken for.
    #[serde(default)]
    typed: bool,
}

pub fn session_host(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|err| err.to_string())?;
    session_host_value(request).map(|body| body.to_string())
}

/// The same request inside this process, without writing it out as text.
pub(crate) fn session_host_value(request: Value) -> Result<Value, String> {
    let request: Request = serde_json::from_value(request).map_err(|err| err.to_string())?;
    let state = parse_state(&request.state)?;
    Ok(match request.op.as_str() {
        "save" => save(&state, &request.campaign_id, &request.campaign),
        "attach" => attach(&state, &request.connection_id, &request.campaign_id),
        "detach" => detach(&state, &request.connection_id),
        "view" => view(&state, &request.connection_id, &request.seat, &request.role),
        "gate" => gate(&state, &request.connection_id),
        "submit" => submit_typed(
            &state,
            &request.connection_id,
            &request.command,
            &request.session,
            request.typed,
        ),
        "apply" => submit(
            &state,
            &request.connection_id,
            &request.command,
            &request.session,
        ),
        "scenario" => scenario_command(
            &state,
            &request.connection_id,
            &request.command,
            request.typed,
        ),
        "time" => keep_time(&state, &request.campaign_id, &request.command),
        #[cfg(not(target_arch = "wasm32"))]
        "desk" => desk_command(&state, &request.connection_id, &request.command),
        "prompt" => prompt(&state, &request.connection_id, &request.seat, &request.role),
        "project" => project_view(&state, &request.connection_id, &request.seat, &request.role),
        "join" => join(
            &state,
            &request.connection_id,
            &request.campaign_id,
            &request.token,
            &request.seat,
            &request.claim_id,
            &request.connection_token,
        ),
        "lobby" => lobby(&state, &request.connection_id),
        "authenticate" => authenticate(
            &state,
            &request.connection_id,
            &request.token,
            &request.connection_token,
            &request.claim_id,
        ),
        "reconnect" => reconnect(
            &state,
            &request.connection_id,
            &request.campaign_id,
            &request.seat,
            &request.claim_id,
        ),
        "claim" => claim_seat(
            &state,
            &request.connection_id,
            &request.seat,
            &request.claim_id,
            &request.role,
        ),
        "release" => release_seat(&state, &request.connection_id, &request.seat),
        "tokens" => set_tokens(&state, &request.host_token, &request.guest_token),
        "rotate" => rotate_invite(&state, &request.guest_token),
        "launch" => launch(
            &state,
            &request.campaign_id,
            &request.campaign,
            &request.saved,
        ),
        "transcript" => append_transcript(
            &state,
            &request.connection_id,
            &request.text,
            request.role.as_str().unwrap_or(""),
        ),
        "fail_save" => fail_save(&state),
        "cancel" => cancel_pending(&state, &request.connection_id, &request.command),
        "shutdown" => shutdown(&state),
        "persist" => persist(&state, &request.path, &request.campaign_id),
        "restore" => restore(&request.path, &request.campaign_id),
        other => return Err(format!("unknown session host op {other}")),
    })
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
    if let Some(seats) = root.get("seats") {
        let Some(seats) = seats.as_object() else {
            return Err("session host seats must be an object".into());
        };
        state.seats = seats.clone();
    }
    if let Some(tokens) = root.get("tokens") {
        let Some(tokens) = tokens.as_object() else {
            return Err("session host tokens must be an object".into());
        };
        state.tokens = tokens.clone();
    }
    if let Some(lobby) = root.get("lobby") {
        let Some(lobby) = lobby.as_array() else {
            return Err("session host lobby must be an array".into());
        };
        state.lobby = lobby.clone();
    }
    if let Some(transcript) = root.get("transcript") {
        let Some(transcript) = transcript.as_array() else {
            return Err("session host transcript must be an array".into());
        };
        state.transcript = transcript.clone();
    }
    if let Some(turn_order) = root.get("turn_order") {
        let Some(turn_order) = turn_order.as_array() else {
            return Err("session host turn order must be an array".into());
        };
        state.turn_order = turn_order.clone();
    }
    if let Some(receipts) = root.get("receipts") {
        let Some(receipts) = receipts.as_object() else {
            return Err("session host receipts must be an object".into());
        };
        state.receipts = receipts.clone();
        for receipt in state.receipts.values_mut() {
            slim_receipt(receipt);
        }
    }
    if let Some(roles) = root.get("roles") {
        let Some(roles) = roles.as_object() else {
            return Err("session host roles must be an object".into());
        };
        for (id, role) in roles {
            let Some(role) = role.as_str() else {
                return Err(format!("connection {id} must name a role"));
            };
            state.roles.insert(id.clone(), role.to_string());
        }
    }
    if let Some(tokens) = root.get("connection_tokens") {
        let Some(tokens) = tokens.as_object() else {
            return Err("session host connection tokens must be an object".into());
        };
        for (id, token) in tokens {
            let Some(token) = token.as_str() else {
                return Err(format!("connection {id} must name a connection token"));
            };
            state
                .connection_tokens
                .insert(id.clone(), token.to_string());
        }
    }
    if let Some(claims) = root.get("connection_claims") {
        let Some(claims) = claims.as_object() else {
            return Err("session host connection claims must be an object".into());
        };
        for (id, claim) in claims {
            let Some(claim) = claim.as_str() else {
                return Err(format!("connection {id} must name a claim"));
            };
            state
                .connection_claims
                .insert(id.clone(), claim.to_string());
        }
    }
    state.token_seq = root.get("token_seq").and_then(Value::as_u64).unwrap_or(0);
    state.shutdown = root
        .get("shutdown")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    state.fail_next_save = root
        .get("fail_next_save")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if let Some(previous) = root.get("previous") {
        if previous.is_null() {
            state.previous = None;
        } else if let Some(previous) = previous.as_object() {
            state.previous = Some(previous.clone());
        } else {
            return Err("session host previous campaigns must be an object".into());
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
    saved.previous = Some(saved.campaigns.clone());
    saved
        .campaigns
        .insert(campaign_id.to_string(), campaign.clone());
    refresh_turn_order(&mut saved, campaign);
    ok(
        "SAVED",
        "saved the campaign".into(),
        &saved,
        None,
        Some(campaign_id),
        None,
        false,
    )
}

fn attach(state: &HostState, connection_id: &Value, campaign_id: &Value) -> Value {
    if state.shutdown {
        return refusal(
            state,
            "SHUTDOWN",
            "this table has shut down; start it again before attaching".into(),
            None,
        );
    }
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
    if !attached
        .lobby
        .iter()
        .any(|row| row.as_str() == Some(connection_id))
    {
        attached.lobby.push(json!(connection_id));
    }
    ok(
        "ATTACHED",
        "attached to the saved campaign".into(),
        &attached,
        Some(campaign),
        Some(campaign_id),
        Some(connection_id),
        false,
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
    detached.roles.remove(connection_id);
    detached.connection_tokens.remove(connection_id);
    detached.connection_claims.remove(connection_id);
    detached
        .lobby
        .retain(|row| row.as_str() != Some(connection_id));
    ok(
        "DETACHED",
        "left the session; the saved campaign remains".into(),
        &detached,
        None,
        None,
        Some(connection_id),
        false,
    )
}

fn view(state: &HostState, connection_id: &Value, seat: &Value, role: &Value) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, campaign)) => {
            let _ = (seat, role);
            ok(
                "VISIBLE",
                "this connection sees the saved campaign".into(),
                state,
                Some(campaign),
                Some(campaign_id),
                Some(&connection_id),
                false,
            )
        }
        Err(body) => body,
    }
}

fn gate(state: &HostState, connection_id: &Value) -> Value {
    if state.shutdown {
        return refusal(
            state,
            "SHUTDOWN",
            "this table has shut down; a command is not applied".into(),
            None,
        );
    }
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, _)) => ok(
            "NOT_APPLIED",
            "this connection has a session; the command was not applied".into(),
            state,
            None,
            Some(campaign_id),
            Some(&connection_id),
            false,
        ),
        Err(body) => body,
    }
}

fn submit(state: &HostState, connection_id: &Value, command: &Value, session: &Value) -> Value {
    submit_typed(state, connection_id, command, session, false)
}

fn submit_typed(
    state: &HostState,
    connection_id: &Value,
    command: &Value,
    session: &Value,
    typed: bool,
) -> Value {
    if state.shutdown {
        return refusal(
            state,
            "SHUTDOWN",
            "this table has shut down; a command is not applied".into(),
            None,
        );
    }
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, campaign)) => {
            if let Some(session) = command_session(campaign, session) {
                if is_procedure_command(command) {
                    let command = match bind_command(state, &connection_id, campaign, command) {
                        Ok(command) => command,
                        Err(body) => return body,
                    };
                    return apply_attached(
                        state,
                        &connection_id,
                        campaign_id,
                        campaign,
                        &session,
                        &command,
                        typed,
                    );
                }
            }
            ok(
                "NOT_APPLIED",
                "this connection has a session; the command was not applied".into(),
                state,
                None,
                Some(campaign_id),
                Some(&connection_id),
                false,
            )
        }
        Err(body) => body,
    }
}

/// Change scenario state from one connection. The connection decides who is
/// asking. A GM connection may lower itself to the AI GM with `by: "ai"`, and
/// nothing in the command can raise a player.
fn scenario_command(
    state: &HostState,
    connection_id: &Value,
    command: &Value,
    typed: bool,
) -> Value {
    if state.shutdown {
        return refusal(
            state,
            "SHUTDOWN",
            "this table has shut down; a command is not applied".into(),
            None,
        );
    }
    let (connection_id, campaign_id, campaign) = match session_campaign(state, connection_id) {
        Ok(found) => found,
        Err(body) => return body,
    };
    let Some(id) = command
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    else {
        return refusal(
            state,
            "COMMAND_ID",
            "a scenario command needs an id".into(),
            Some("id"),
        );
    };
    let role = role_for(state, &connection_id, &Value::Null);
    let seat = bound_player_seat(state, &connection_id, campaign).unwrap_or_default();
    let by = match (role.as_str(), command.get("by").and_then(Value::as_str)) {
        ("gm", Some("ai")) => Authority::Ai,
        ("gm", _) => Authority::Gm,
        _ => Authority::Seat(&seat),
    };
    if let Some(stored) = state.receipts.get(id) {
        // Two seats may not share an id, so a guess cannot read another's receipt.
        let same = stored.get("command") == Some(command)
            && stored.get("connection_id") == Some(&json!(connection_id));
        if !same {
            return refusal(
                state,
                "COMMAND_CONFLICT",
                "this command id already stored a different payload".into(),
                None,
            );
        }
        let view = project_campaign(campaign, &seat, &role);
        return ok(
            "DUPLICATE",
            "this command was already applied".into(),
            state,
            Some(&view),
            Some(campaign_id),
            Some(&connection_id),
            false,
        );
    }
    if campaign.get("pending").is_some_and(|row| !row.is_null()) && by != Authority::Gm {
        return refusal(
            state,
            "PENDING",
            "finish the action that is waiting first".into(),
            None,
        );
    }
    let kind = [&command["op"], &command["type"]]
        .into_iter()
        .find_map(|word| word.as_str().filter(|word| !word.is_empty()))
        .unwrap_or("");
    let done = if !crate::gm_hand::is_op(kind) {
        scenario_play::apply(campaign, command, by).map(|saved| (saved, Vec::new()))
    } else if by == Authority::Gm {
        crate::gm_hand::change(campaign, command).map(|done| (done.campaign, done.said))
    } else {
        Err("Only the GM can do that.".into())
    };
    let (mut saved, said) = match done {
        Ok(done) => done,
        Err(message) => return refusal(state, "REFUSED", message, None),
    };
    let mut next = state.clone();
    table_facts::remember_move(campaign, &mut saved, next.transcript.len());
    if typed {
        let words = table_facts::handled(campaign, &seat, command, &saved);
        tell_typed(&mut next, &connection_id, words);
    }
    for line in said {
        next.transcript
            .push(json!({"connection_id": connection_id, "role": "gm", "text": line}));
    }
    next.previous = Some(next.campaigns.clone());
    if next.fail_next_save {
        next.fail_next_save = false;
        return refusal(
            &next,
            "SAVE_FAILED",
            "the save failed; the previous campaign remains and this command is not a replay step"
                .into(),
            None,
        );
    }
    next.campaigns
        .insert(campaign_id.to_string(), saved.clone());
    next.receipts.insert(
        id.to_string(),
        json!({"kind": "scenario", "connection_id": connection_id, "seat": seat, "command": command}),
    );
    let view = project_campaign(&saved, &seat, &role);
    ok(
        "APPLIED",
        "this connection changed the scenario".into(),
        &next,
        Some(&view),
        Some(campaign_id),
        Some(&connection_id),
        true,
    )
}

/// Use the GM's own desk: notes, calendar, dice, maps, the player screen, sound.
/// It never touches the rules, so a waiting decision does not hold it up.
#[cfg(not(target_arch = "wasm32"))]
fn desk_command(state: &HostState, connection_id: &Value, command: &Value) -> Value {
    if state.shutdown {
        return refusal(
            state,
            "SHUTDOWN",
            "this table has shut down; a command is not applied".into(),
            None,
        );
    }
    let (connection_id, campaign_id, campaign) = match session_campaign(state, connection_id) {
        Ok(found) => found,
        Err(body) => return body,
    };
    if role_for(state, &connection_id, &Value::Null) != "gm" {
        return refusal(
            state,
            "ROLE_DENIED",
            "the GM desk is for the host".into(),
            None,
        );
    }
    let Some(id) = command["id"].as_str().filter(|id| !id.is_empty()) else {
        return refusal(
            state,
            "COMMAND_ID",
            "a desk command needs an id".into(),
            Some("id"),
        );
    };
    let answer = |code: &str, state: &HostState, out: &Value, applied: bool| {
        let mut body = ok(
            code,
            "the GM used the desk".into(),
            state,
            None,
            Some(campaign_id),
            Some(&connection_id),
            applied,
        );
        body["result"] = out.clone();
        body
    };
    if let Some(stored) = state.receipts.get(id) {
        if stored["command"] != *command || stored["connection_id"] != json!(connection_id) {
            return refusal(
                state,
                "COMMAND_CONFLICT",
                "this command id already stored a different payload".into(),
                None,
            );
        }
        return answer("DUPLICATE", state, &stored["result"], false);
    }
    let done = match crate::gm_desk::act_at_table(campaign, &command["power"]) {
        Ok(done) => done,
        Err(message) => return refusal(state, "REFUSED", message, None),
    };
    let mut next = state.clone();
    next.previous = Some(next.campaigns.clone());
    if next.fail_next_save {
        next.fail_next_save = false;
        return refusal(
            &next,
            "SAVE_FAILED",
            "the save failed; the desk is as it was before".into(),
            None,
        );
    }
    let mut saved = campaign.clone();
    saved["gm_desk"] = done["desk"].clone();
    next.campaigns.insert(campaign_id.to_string(), saved);
    for line in done["say"].as_array().into_iter().flatten() {
        next.transcript.push(json!({
            "connection_id": connection_id, "role": line["role"], "text": line["text"],
        }));
    }
    next.receipts.insert(
        id.to_string(),
        json!({
            "kind": "desk", "connection_id": connection_id, "command": command,
            "result": done["out"],
        }),
    );
    answer("APPLIED", &next, &done["out"], true)
}

/// The facts that somebody at the table knows.
fn table_knows(campaign: &Value) -> Vec<Value> {
    let mut known: Vec<Value> = Vec::new();
    for seat in scenario_play::seats(campaign) {
        for fact in seat_view::known_facts(campaign, &seat) {
            if !known.contains(&fact) {
                known.push(fact);
            }
        }
    }
    known
}

fn apply_attached(
    state: &HostState,
    connection_id: &str,
    campaign_id: &str,
    campaign: &Value,
    session: &Value,
    command: &Value,
    typed: bool,
) -> Value {
    let mut command = command.clone();
    if command.get("schema").is_none() {
        command["schema"] = json!(1);
    }
    // The table says which facts exist. A client's own list is not read.
    command["facts"] = json!(scenario_play::fact_ids(campaign));
    if let Some(id) = command.get("id").and_then(Value::as_str) {
        if let Some(stored) = state.receipts.get(id) {
            let same = stored.get("command") == Some(&command)
                || stored.get("payload") == Some(&command_payload(&command));
            if same && stored["kind"] == "refusal" {
                let why = stored["message"].as_str().unwrap_or("").to_string();
                return refusal(state, "REFUSED", why, None);
            }
            if same {
                return duplicate_receipt(state, connection_id, campaign, stored);
            }
            return refusal(
                state,
                "COMMAND_CONFLICT",
                "this command id already stored a different payload".into(),
                None,
            );
        }
    }
    // A choice that an ending rule still waits for can be answered.
    let waiting = campaign.get("pending").is_some_and(|row| !row.is_null());
    if scenario_play::over(campaign)
        && !waiting
        && role_for(state, connection_id, &Value::Null) != "gm"
    {
        return refusal(state, "REFUSED", scenario_play::OVER.into(), None);
    }
    // The rules start from the sheets and the scene, which the table knows and
    // a player's own request is never trusted for.
    let mut session = match seat_view::session(campaign, session) {
        Ok(session) => session,
        Err(err) => return refusal(state, "REFUSED", err, None),
    };
    let mut seen = command.clone();
    if let Some(answer) = pressed_answer(campaign, &command) {
        if role_for(state, connection_id, &Value::Null) != "gm" {
            let seat = answer["actor"].as_str().unwrap_or("");
            if let Err(body) = may_answer(state, campaign, seat) {
                return body;
            }
        }
        seen = answer;
    }
    let turns = seen["type"] == "end_turn" && crate::turns::used(&session["document"]);
    if turns || matches!(seen["type"].as_str(), Some("play" | "answer" | "clock")) {
        let actor = match seen["type"] == "clock" {
            // What follows when time runs out belongs to whoever asked.
            true => crate::questions::asker(&session).unwrap_or("").to_string(),
            false => seen["actor"].as_str().unwrap_or("").to_string(),
        };
        let target = seen["target"].as_str().unwrap_or("").to_string();
        // An answer may come from another seat or from the GM. What the action may
        // still reach is checked for the character whose action it is.
        let asker = campaign["pending"]["session"]["pause"]
            .is_object()
            .then(|| crate::questions::asker(&campaign["pending"]["session"]))
            .flatten()
            .filter(|_| seen["type"] == "answer")
            .unwrap_or(&actor);
        let sits = |seat: &str| scenario_play::seats(campaign).iter().any(|id| id == seat);
        if campaign["scenario"].is_object() && sits(asker) {
            match seat_view::command_view(campaign, asker, &target) {
                Ok(view) => seen["view"] = view,
                Err(err) => {
                    return keep_refusal(state, campaign_id, &session, &command, &seen, err)
                }
            }
            // An action goes by what its own character knows, as its offer
            // did. An answer goes on with what the action started from.
            if seen["type"] == "play" {
                session["facts"] = json!(seat_view::known_facts(campaign, &actor));
            }
        }
    }
    if seen["type"] == "end_turn" && campaign["scenario"].is_object() {
        // A turn ends for the whole table, so what comes with it goes by what
        // anyone there knows, also before the first action of a game.
        session["facts"] = json!(table_knows(campaign));
    }
    if session["seed_state"]["fair"] != true {
        // The first roll at this table. A campaign that names its own dice keeps
        // them, so the same start gives the same game.
        let seed = campaign["seed"].as_i64().or_else(drawn_seed).unwrap_or(1);
        session["seed_state"] = crate::executor::fair_dice(seed);
    }
    let heard = crate::commitments::heard(&session);
    let mut applied = match apply_command(&session.to_string(), &seen.to_string()) {
        Ok(body) => match serde_json::from_str::<Value>(&body) {
            Ok(value) => value,
            Err(err) => {
                return refusal(state, "APPLY_FAILED", err.to_string(), None);
            }
        },
        Err(err) => return keep_refusal(state, campaign_id, &session, &command, &seen, err),
    };
    if let Some(actor) = command
        .get("actor")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
    {
        let before = between_actions(session.clone());
        stamp_traffic_actor(&mut applied, &before, actor);
    }
    let mut next = state.clone();
    next.previous = Some(next.campaigns.clone());
    let mut saved = campaign.clone();
    if let Err(err) = keep_session(&mut saved, campaign, &applied) {
        return refusal(state, "REFUSED", err, None);
    }
    own_log_only(&mut applied, command.get("id").and_then(Value::as_str));
    if applied.get("status").and_then(Value::as_str) == Some("completed") {
        let learner = learner(campaign, &session, &command);
        keep_story(&mut saved, &applied, learner.as_deref());
    }
    let pressed = if seen["type"] == "answer" {
        &seen
    } else {
        &command
    };
    let words = table_facts::remember_press(
        campaign,
        &mut saved,
        pressed,
        &applied,
        (next.transcript.len(), heard),
        typed,
    );
    table_facts::remember_move(campaign, &mut saved, next.transcript.len());
    if typed {
        tell_typed(&mut next, connection_id, words);
    }
    for line in table_facts::told(campaign, &applied, heard) {
        next.transcript.push(json!({
            "connection_id": connection_id, "role": "gm", "text": line, "meta": {"kind": "say"},
        }));
    }
    if next.fail_next_save {
        next.fail_next_save = false;
        if let Some(previous) = next.previous.clone() {
            next.campaigns = previous;
        }
        return refusal(
            &next,
            "SAVE_FAILED",
            "the save failed; the previous campaign remains and this command is not a replay step"
                .into(),
            None,
        );
    }
    next.campaigns
        .insert(campaign_id.to_string(), saved.clone());
    refresh_turn_order(&mut next, &saved);
    let role = role_for(&next, connection_id, &Value::Null);
    let seat = match seat_for(&next, connection_id, &Value::Null, &saved, &role) {
        Ok(seat) => seat,
        Err(body) if role != "gm" && bound_player_seat(&next, connection_id, &saved).is_none() => {
            let _ = body;
            // The command already applied. An unseated player still sees only the public table.
            String::new()
        }
        Err(body) => return body,
    };
    let view = project_campaign(&saved, &seat, &role);
    let prompt = prompt_for(&saved, &seat, &role);
    let result = visible_result(&applied, &saved, &seat, &role);
    let mut body = ok(
        "APPLIED",
        "this connection applied the command".into(),
        &next,
        Some(&view),
        Some(campaign_id),
        Some(connection_id),
        true,
    );
    if let Some(object) = body.as_object_mut() {
        object.insert("result".into(), result);
        if let Some(receipt) = applied.get("receipt") {
            object.insert("receipt".into(), receipt.clone());
        }
        if let Some(prompt) = prompt {
            object.insert("prompt".into(), prompt);
        }
    }
    if let Some(id) = command.get("id").and_then(Value::as_str) {
        let mut stored = body.clone();
        if let Some(stored_object) = stored.as_object_mut() {
            stored_object.insert("command".into(), command.clone());
            stored_object.insert("payload".into(), command_payload(&command));
        }
        if let Some(stored_object) = stored.as_object_mut() {
            stored_object.insert("applied".into(), applied.clone());
        }
        slim_receipt(&mut stored);
        next.receipts.insert(id.to_string(), stored);
        if let Some(object) = body.as_object_mut() {
            object.insert("state".into(), state_value(&next));
        }
    }
    body
}

/// What the host itself knows about the clocks of the open question: one ran out,
/// or a player went or came back.
fn keep_time(state: &HostState, campaign_id: &Value, command: &Value) -> Value {
    let id = campaign_id.as_str().unwrap_or("");
    let Some(campaign) = state.campaigns.get(id) else {
        return refusal(state, "NO_SESSION", "no such campaign".into(), None);
    };
    let Some(session) = command_session(campaign, &Value::Null) else {
        return refusal(state, "REFUSED", "no clock is running".into(), None);
    };
    apply_attached(state, "", id, campaign, &session, command, false)
}

/// Say why the rules refused a command, and store that answer under its id. The
/// refusal and its place in the log are saved together, and nothing else changes.
fn keep_refusal(
    state: &HostState,
    campaign_id: &str,
    session: &Value,
    command: &Value,
    seen: &Value,
    why: String,
) -> Value {
    let Some(id) = command["id"].as_str().filter(|id| !id.is_empty()) else {
        return refusal(state, "REFUSED", why, None);
    };
    let mut next = state.clone();
    let Some(campaign) = next.campaigns.get_mut(campaign_id) else {
        return refusal(state, "REFUSED", why, None);
    };
    let mut session = remember_refusal(session, seen, &why);
    tidy_log(&mut session);
    if !campaign["session"].is_object() {
        campaign["session"] = json!({});
    }
    campaign["session"]["command_log"] = session["command_log"].take();
    next.receipts.insert(
        id.to_string(),
        json!({"kind": "refusal", "payload": command_payload(command), "message": why}),
    );
    refusal(&next, "REFUSED", why, None)
}

/// Put what the rules made of the table back in the campaign.
pub(crate) fn keep_session(
    saved: &mut Value,
    campaign: &Value,
    applied: &Value,
) -> Result<(), String> {
    if let Some(object) = saved.as_object_mut() {
        if let Some(session) = applied.get("session") {
            let mut session = session.clone();
            // The log goes on with the session, so the next command still knows
            // this one.
            if let Some(log) = applied.get("command_log") {
                session["command_log"] = log.clone();
            }
            keep_party_session_seats(&mut session, campaign);
            tidy_log(&mut session);
            if let Some(pending) = pending_from_session(&session, applied) {
                object.insert("pending".into(), pending);
            } else {
                object.remove("pending");
            }
            object.insert("session".into(), session);
        }
    }
    keep_rolls(saved, campaign, applied);
    seat_view::write_sheets(saved)?;
    seat_view::keep_journey(saved);
    scenario_play::settle_rule(saved);
    Ok(())
}

/// Say what the table took a typed line for, so that nobody is moved, or made to
/// strike, by words alone and left to wonder why.
fn tell_typed(next: &mut HostState, connection_id: &str, words: String) {
    if !words.is_empty() {
        next.transcript.push(json!({
            "connection_id": connection_id, "role": "system", "text": words,
            "meta": {"kind": "typed"},
        }));
    }
}

/// The dice of the last command that threw any, for the desk to show.
fn keep_rolls(saved: &mut Value, campaign: &Value, applied: &Value) {
    let Some(rolls) = applied["rolled"].as_array().filter(|rows| !rows.is_empty()) else {
        return;
    };
    let mut rolls = rolls.clone();
    for roll in &mut rolls {
        let rule = roll["procedure"].as_str().unwrap_or("");
        if roll["visibility"] == "public"
            && !crate::disclosure::open_dice(&campaign["document"], rule)
        {
            // The rule threw these because of something not everyone knows.
            roll["visibility"] = json!("owner");
        }
    }
    let number = campaign["last_rolls"]["number"].as_i64().unwrap_or(0) + 1;
    saved["last_rolls"] = json!({"number": number, "rolls": rolls});
}

/// What a finished rule did to the story: what was learned, found, brought and sent.
pub(crate) fn keep_story(saved: &mut Value, applied: &Value, learner: Option<&str>) {
    for fact in applied
        .pointer("/receipt/grants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        if let Some(learner) = learner {
            scenario_play::learn(saved, learner, fact);
        }
    }
    for event in applied["events"].as_array().into_iter().flatten() {
        let word = |key: &str| event["payload"][key].as_str().unwrap_or("");
        match event["id"].as_str().filter(|_| event["for"] == "scenario") {
            Some("aim") => scenario_play::set_aim(saved, word("aim"), word("status")),
            Some("find") => {
                if let Some(learner) = learner {
                    scenario_play::find(saved, learner, word("feature"));
                }
            }
            Some("bring") => scenario_play::bring(saved, word("fight"), word("place")),
            Some("send") => scenario_play::send(saved, word("person"), word("place")),
            _ => {}
        }
    }
}

fn prompt(state: &HostState, connection_id: &Value, seat: &Value, role: &Value) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, campaign)) => {
            let role = role_for(state, &connection_id, role);
            let seat = match seat_for(state, &connection_id, seat, campaign, &role) {
                Ok(seat) => seat,
                Err(body) => return body,
            };
            let prompt = prompt_for(campaign, &seat, &role);
            let mut body = ok(
                "PROMPT",
                "this connection sees the prompt it may answer".into(),
                state,
                None,
                Some(campaign_id),
                Some(&connection_id),
                false,
            );
            if let Some(object) = body.as_object_mut() {
                object.insert("prompt".into(), prompt.unwrap_or(Value::Null));
            }
            body
        }
        Err(body) => body,
    }
}

fn project_view(state: &HostState, connection_id: &Value, seat: &Value, role: &Value) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, campaign)) => {
            let role = role_for(state, &connection_id, role);
            let seat = match seat_for(state, &connection_id, seat, campaign, &role) {
                Ok(seat) => seat,
                Err(body)
                    if role != "gm"
                        && seat.as_str().unwrap_or("").is_empty()
                        && bound_player_seat(state, &connection_id, campaign).is_none() =>
                {
                    let _ = body;
                    // A lobby guest holds no party seat. Project the public table only.
                    String::new()
                }
                Err(body) => return body,
            };
            let view = project_campaign(campaign, &seat, &role);
            ok(
                "PROJECTED",
                "this seat sees only what it may know".into(),
                state,
                Some(&view),
                Some(campaign_id),
                Some(&connection_id),
                false,
            )
        }
        Err(body) => body,
    }
}

fn join(
    state: &HostState,
    connection_id: &Value,
    campaign_id: &Value,
    token: &Value,
    seat: &Value,
    claim_id: &Value,
    connection_token: &Value,
) -> Value {
    if let Some(guest) = state.tokens.get("guest").and_then(Value::as_str) {
        if token.as_str() != Some(guest) {
            return refusal(
                state,
                "DENIED",
                "the join token does not match this table".into(),
                None,
            );
        }
    }
    let already_bound = connection_id
        .as_str()
        .is_some_and(|id| connection_is_bound(state, id));
    if let Some(denied) =
        refuse_bound_connection(state, connection_id, connection_token, claim_id, false)
    {
        return denied;
    }
    let attached = attach(state, connection_id, campaign_id);
    if attached.get("ok") != Some(&json!(true)) {
        return attached;
    }
    let mut next = match parse_state(attached.get("state").unwrap_or(&Value::Null)) {
        Ok(state) => state,
        Err(err) => return refusal(state, "INVALID_STATE", err, None),
    };
    if let Some(connection_id) = connection_id.as_str() {
        if !already_bound {
            next.roles
                .insert(connection_id.to_string(), "player".into());
        }
        if !next.connection_tokens.contains_key(connection_id) {
            issue_connection_token(&mut next, connection_id);
        }
        remember_connection_claim(&mut next, connection_id, claim_id);
    }
    if seat.as_str().is_some() {
        let mut claimed = claim_seat(&next, connection_id, seat, claim_id, &json!("player"));
        attach_connection_token(&mut claimed, connection_id.as_str().unwrap_or(""));
        return claimed;
    }
    let connection = connection_id.as_str().unwrap_or("");
    let campaign = campaign_id.as_str().unwrap_or("");
    let role = next
        .roles
        .get(connection)
        .map(String::as_str)
        .unwrap_or("player")
        .to_string();
    let view = next.campaigns.get(campaign).map(|saved| {
        match seat_for(&next, connection, &Value::Null, saved, &role) {
            Ok(seat) => project_campaign(saved, &seat, &role),
            // A lobby guest has joined, but holds no party seat yet.
            Err(_) => project_campaign(saved, "", &role),
        }
    });
    let mut body = ok(
        "JOINED",
        "joined the table".into(),
        &next,
        view.as_ref(),
        Some(campaign),
        Some(connection),
        false,
    );
    attach_connection_token(&mut body, connection);
    body
}

fn lobby(state: &HostState, connection_id: &Value) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, _)) => {
            let mut body = ok(
                "LOBBY",
                "this connection sees the lobby".into(),
                state,
                None,
                Some(campaign_id),
                Some(&connection_id),
                false,
            );
            if let Some(object) = body.as_object_mut() {
                object.insert("lobby".into(), json!(state.lobby));
                object.insert("seats".into(), Value::Object(public_seats(&state.seats)));
                object.insert("turn_order".into(), json!(state.turn_order));
            }
            body
        }
        Err(body) => body,
    }
}

fn authenticate(
    state: &HostState,
    connection_id: &Value,
    token: &Value,
    connection_token: &Value,
    claim_id: &Value,
) -> Value {
    let connection_id = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    let token = token.as_str().unwrap_or("");
    let host = state.tokens.get("host").and_then(Value::as_str);
    let guest = state.tokens.get("guest").and_then(Value::as_str);
    let role = if host == Some(token) && !token.is_empty() {
        "gm"
    } else if (guest == Some(token) && !token.is_empty()) || (host.is_none() && guest.is_none()) {
        "player"
    } else {
        return refusal(
            state,
            "DENIED",
            "that token does not open this table".into(),
            None,
        );
    };
    let already_bound = connection_is_bound(state, connection_id);
    let gm_recover =
        role == "gm" && state.roles.get(connection_id).map(String::as_str) == Some("gm");
    if let Some(denied) = refuse_bound_connection(
        state,
        &json!(connection_id),
        connection_token,
        claim_id,
        gm_recover,
    ) {
        return denied;
    }
    let mut next = state.clone();
    if !already_bound {
        next.roles.insert(connection_id.to_string(), role.into());
    }
    if !next.connection_tokens.contains_key(connection_id) {
        issue_connection_token(&mut next, connection_id);
    }
    remember_connection_claim(&mut next, connection_id, claim_id);
    let stored_role = next
        .roles
        .get(connection_id)
        .cloned()
        .unwrap_or_else(|| role.to_string());
    let mut body = ok(
        "AUTHENTICATED",
        "this connection is authenticated".into(),
        &next,
        None,
        None,
        Some(connection_id),
        false,
    );
    if let Some(object) = body.as_object_mut() {
        object.insert("role".into(), json!(stored_role));
    }
    attach_connection_token(&mut body, connection_id);
    body
}

fn reconnect(
    state: &HostState,
    connection_id: &Value,
    campaign_id: &Value,
    seat: &Value,
    claim_id: &Value,
) -> Value {
    let connection_id_text = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    if let Some(seat) = seat.as_str() {
        if let Some(held) = state.seats.get(seat) {
            let held_claim = held.get("claim_id").and_then(Value::as_str).unwrap_or("");
            let holder = held
                .get("connection_id")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !held_claim.is_empty() && claim_id.as_str() != Some(held_claim) {
                return refusal(
                    state,
                    "SEAT_TAKEN",
                    "that seat is held by another claim".into(),
                    None,
                );
            }
            if !holder.is_empty()
                && holder != connection_id_text
                && held_claim == holder
                && claim_id.as_str() == Some(held_claim)
            {
                return refusal(
                    state,
                    "SEAT_TAKEN",
                    "that seat claim is not a private recovery secret".into(),
                    None,
                );
            }
        }
        if let Some(claimed) = claimed_seat(state, connection_id_text) {
            if claimed != seat {
                return refusal(
                    state,
                    "SEAT_MISMATCH",
                    "this connection may only use the seat it claimed".into(),
                    Some("seat"),
                );
            }
        }
    }
    let attached = if state.connections.contains_key(connection_id_text) {
        view(state, connection_id, seat, &Value::Null)
    } else {
        attach(state, connection_id, campaign_id)
    };
    if attached.get("ok") != Some(&json!(true)) {
        return attached;
    }
    let mut next = match parse_state(attached.get("state").unwrap_or(&Value::Null)) {
        Ok(state) => state,
        Err(err) => return refusal(state, "INVALID_STATE", err, None),
    };
    if let Some(seat_name) = seat.as_str() {
        rebind_seat(&mut next, connection_id_text, seat_name, claim_id);
    }
    if !next.roles.contains_key(connection_id_text) {
        next.roles
            .insert(connection_id_text.to_string(), "player".into());
    }
    issue_connection_token(&mut next, connection_id_text);
    let role = role_for(&next, connection_id_text, &Value::Null);
    let campaign = next
        .connections
        .get(connection_id_text)
        .and_then(|id| next.campaigns.get(id));
    let seat = match campaign {
        Some(saved) => match seat_for(&next, connection_id_text, seat, saved, &role) {
            Ok(seat) => seat,
            Err(body)
                if role != "gm"
                    && seat.as_str().unwrap_or("").is_empty()
                    && bound_player_seat(&next, connection_id_text, saved).is_none() =>
            {
                let _ = body;
                String::new()
            }
            Err(body) => return body,
        },
        None => connection_id_text.to_string(),
    };
    let campaign = next
        .connections
        .get(connection_id_text)
        .and_then(|id| next.campaigns.get(id));
    let prompt = campaign.and_then(|campaign| prompt_for(campaign, &seat, &role));
    let view = campaign.cloned();
    let mut body = ok(
        "RECONNECTED",
        "reconnected to the saved campaign".into(),
        &next,
        view.as_ref(),
        next.connections.get(connection_id_text).map(String::as_str),
        Some(connection_id_text),
        false,
    );
    if let Some(object) = body.as_object_mut() {
        object.insert("prompt".into(), prompt.unwrap_or(Value::Null));
        object.insert(
            "transcript".into(),
            json!(redact_transcript(&next.transcript)),
        );
        object.insert("turn_order".into(), json!(next.turn_order));
        if role == "gm" {
            object.insert("receipts".into(), Value::Object(next.receipts.clone()));
        }
    }
    attach_connection_token(&mut body, connection_id_text);
    body
}

fn claim_seat(
    state: &HostState,
    connection_id: &Value,
    seat: &Value,
    claim_id: &Value,
    _role: &Value,
) -> Value {
    let connection_id = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    let seat = match id_text(seat, "seat", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    if !state.connections.contains_key(connection_id) {
        return no_session(state);
    }
    if let Some(campaign) = state
        .connections
        .get(connection_id)
        .and_then(|campaign_id| state.campaigns.get(campaign_id))
    {
        let party = party_seats(campaign);
        if !party.iter().any(|name| name == seat) {
            return refusal(
                state,
                "SEAT_MISMATCH",
                "this connection may only claim a party seat".into(),
                Some("seat"),
            );
        }
    }
    if let Some((own, held)) = own_seat(state, connection_id) {
        // The player keeps their own seat and turns to another character of theirs.
        if own != seat && may_play(state, connection_id, own, seat) {
            let mut next = state.clone();
            let mut held = held.clone();
            held["plays"] = json!(seat);
            // Whoever stood in before and has left does not come back as this one.
            for row in next.seats.values_mut().filter(|row| row["plays"] == seat) {
                row["plays"] = Value::Null;
            }
            next.seats.insert(own.to_string(), held);
            return ok(
                "CLAIMED",
                "plays another character".into(),
                &next,
                None,
                state.connections.get(connection_id).map(String::as_str),
                Some(connection_id),
                false,
            );
        }
        let mut others = state
            .seats
            .values()
            .filter_map(|held| held["connection_id"].as_str());
        let played = |by: &str| by != connection_id && claimed_seat(state, by) == Some(seat);
        if own != seat && others.any(played) {
            let reason = "another player plays that character now".into();
            return refusal(state, "SEAT_TAKEN", reason, None);
        }
    }
    let in_hand = campaign_at(state, connection_id).and_then(crate::teams::in_hand(seat));
    if let Some(reason) = in_hand.filter(|_| !state.seats.contains_key(seat)) {
        return refusal(state, "SEAT_TAKEN", reason, None);
    }
    if let Some(held) = state.seats.get(seat) {
        let held_claim = held.get("claim_id").and_then(Value::as_str).unwrap_or("");
        let held_connection = held
            .get("connection_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        if held_connection != connection_id {
            if claim_id.as_str() != Some(held_claim) {
                return refusal(
                    state,
                    "SEAT_TAKEN",
                    "that seat is already claimed".into(),
                    None,
                );
            }
            if !held_claim.is_empty() && held_claim == held_connection {
                return refusal(
                    state,
                    "SEAT_TAKEN",
                    "that seat claim is not a private recovery secret".into(),
                    None,
                );
            }
        }
    }
    let claim = claim_id
        .as_str()
        .filter(|value| valid_id(value))
        .unwrap_or(connection_id);
    let mut next = state.clone();
    let stale: Vec<String> = next
        .seats
        .iter()
        .filter(|(name, held)| {
            *name != seat
                && held.get("connection_id").and_then(Value::as_str) == Some(connection_id)
        })
        .map(|(name, _)| name.clone())
        .collect();
    for name in stale {
        next.seats.remove(&name);
    }
    next.seats.insert(
        seat.to_string(),
        json!({
            "seat": seat,
            "connection_id": connection_id,
            "claim_id": claim,
        }),
    );
    let held_role = state
        .roles
        .get(connection_id)
        .cloned()
        .unwrap_or_else(|| "player".into());
    next.roles.insert(connection_id.to_string(), held_role);
    ok(
        "CLAIMED",
        "claimed the seat".into(),
        &next,
        None,
        state.connections.get(connection_id).map(String::as_str),
        Some(connection_id),
        false,
    )
}

/// Open a held seat. The host may free any seat, and a player only their own.
fn release_seat(state: &HostState, connection_id: &Value, seat: &Value) -> Value {
    let connection_id = match id_text(connection_id, "connection_id", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    let seat = match id_text(seat, "seat", state) {
        Ok(id) => id,
        Err(body) => return body,
    };
    if !state.connections.contains_key(connection_id) {
        return no_session(state);
    }
    let held = state.seats.get(seat);
    let own = held.is_some_and(|held| {
        held.get("connection_id").and_then(Value::as_str) == Some(connection_id)
    });
    if !own && role_for(state, connection_id, &Value::Null) != "gm" {
        return refusal(state, "DENIED", "open /gm to free seats".into(), None);
    }
    if held.is_none() {
        return refusal(
            state,
            "SEAT_OPEN",
            "that seat is already open".into(),
            Some("seat"),
        );
    }
    let mut next = state.clone();
    next.seats.remove(seat);
    ok(
        "RELEASED",
        "freed the seat".into(),
        &next,
        None,
        state.connections.get(connection_id).map(String::as_str),
        Some(connection_id),
        false,
    )
}

/// Replace the guest invite. Every player needs the new link, and a seat they
/// held is still theirs when they open it.
fn rotate_invite(state: &HostState, guest_token: &Value) -> Value {
    let guest_token = match id_text(guest_token, "guest_token", state) {
        Ok(token) => token,
        Err(body) => return body,
    };
    let mut next = state.clone();
    next.tokens.insert("guest".into(), json!(guest_token));
    next.tokens.insert("rotated".into(), json!(true));
    let guests: Vec<String> = next
        .connections
        .keys()
        .filter(|id| role_for(state, id, &Value::Null) != "gm")
        .cloned()
        .collect();
    for id in guests {
        next.connections.remove(&id);
        next.roles.remove(&id);
        next.connection_tokens.remove(&id);
        next.connection_claims.remove(&id);
        next.lobby.retain(|row| row.as_str() != Some(id.as_str()));
    }
    ok(
        "ROTATED",
        "replaced the guest invite".into(),
        &next,
        None,
        None,
        None,
        false,
    )
}

/// Put another campaign on this table. Everyone stays connected, and a seat
/// stays claimed when the new party has it. `saved` is that campaign's earlier
/// session, when the table goes back to one.
fn launch(state: &HostState, campaign_id: &Value, campaign: &Value, saved: &Value) -> Value {
    let earlier = match parse_state(saved) {
        Ok(earlier) => earlier,
        Err(err) => return refusal(state, "INVALID_STATE", err, Some("saved")),
    };
    let resumed = campaign_id
        .as_str()
        .and_then(|id| earlier.campaigns.get(id))
        .cloned();
    let campaign = resumed.as_ref().unwrap_or(campaign);
    let mut next = state.clone();
    let party = party_seats(campaign);
    next.seats
        .retain(|seat, _| party.iter().any(|name| name == seat));
    next.receipts = earlier.receipts;
    next.transcript = earlier.transcript;
    next.turn_order = Vec::new();
    next.fail_next_save = false;
    let mut body = save(&next, campaign_id, campaign);
    if body.get("ok") == Some(&json!(true)) {
        // An undo must not bring back the campaign that left the table.
        body["state"]["previous"] = Value::Null;
        body["code"] = json!("LAUNCHED");
    }
    body
}

fn set_tokens(state: &HostState, host_token: &Value, guest_token: &Value) -> Value {
    let mut next = state.clone();
    if let Some(token) = host_token.as_str() {
        next.tokens.insert("host".into(), json!(token));
    }
    if let Some(token) = guest_token.as_str() {
        next.tokens.insert("guest".into(), json!(token));
    }
    ok(
        "TOKENS",
        "saved the table tokens".into(),
        &next,
        None,
        None,
        None,
        false,
    )
}

fn append_transcript(state: &HostState, connection_id: &Value, text: &Value, voice: &str) -> Value {
    match session_campaign(state, connection_id) {
        Ok((connection_id, campaign_id, _)) => {
            let text = text.as_str().unwrap_or("").trim();
            if text.is_empty() {
                return refusal(
                    state,
                    "EMPTY_LINE",
                    "a transcript line needs text".into(),
                    None,
                );
            }
            let mut next = state.clone();
            let mut line = json!({"connection_id": connection_id, "text": text});
            if matches!(voice, "gm" | "system") {
                line["role"] = json!(voice);
            } else if let Some(seat) = claimed_seat(state, &connection_id) {
                line["seat"] = json!(seat);
            }
            next.transcript.push(line);
            let mut body = ok(
                "TRANSCRIPT",
                "recorded the transcript line".into(),
                &next,
                None,
                Some(campaign_id),
                Some(&connection_id),
                false,
            );
            if let Some(object) = body.as_object_mut() {
                object.insert(
                    "transcript".into(),
                    json!(redact_transcript(&next.transcript)),
                );
            }
            body
        }
        Err(body) => body,
    }
}

fn fail_save(state: &HostState) -> Value {
    let mut next = state.clone();
    next.fail_next_save = true;
    ok(
        "FAIL_SAVE",
        "the next save will fail and leave the previous campaign".into(),
        &next,
        None,
        None,
        None,
        false,
    )
}

fn cancel_pending(state: &HostState, connection_id: &Value, command: &Value) -> Value {
    let mut command = command.clone();
    if command.get("type").is_none() {
        command["type"] = json!("cancel");
    }
    submit(state, connection_id, &command, &Value::Null)
}

fn shutdown(state: &HostState) -> Value {
    let mut next = state.clone();
    next.shutdown = true;
    next.connections.clear();
    ok(
        "SHUTDOWN",
        "the table shut down; the saved campaign remains".into(),
        &next,
        None,
        None,
        None,
        false,
    )
}

fn persist(state: &HostState, path: &Value, campaign_id: &Value) -> Value {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, campaign_id);
        return refusal(
            state,
            "PERSIST_UNAVAILABLE",
            "the browser host does not open a campaign file".into(),
            None,
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = match path.as_str() {
            Some(path) if !path.is_empty() => path,
            _ => {
                return refusal(
                    state,
                    "INVALID_PATH",
                    "persist needs the campaign file path".into(),
                    Some("path"),
                );
            }
        };
        let campaign_id = match id_text(campaign_id, "campaign_id", state) {
            Ok(id) => id,
            Err(body) => return body,
        };
        match persist_state(path, campaign_id, state) {
            Ok(()) => ok(
                "PERSISTED",
                "saved session presence with the campaign".into(),
                state,
                None,
                Some(campaign_id),
                None,
                false,
            ),
            Err(err) => refusal(state, "PERSIST_FAILED", err, None),
        }
    }
}

fn restore(path: &Value, campaign_id: &Value) -> Value {
    let empty = HostState::empty();
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (path, campaign_id);
        return refusal(
            &empty,
            "PERSIST_UNAVAILABLE",
            "the browser host does not open a campaign file".into(),
            None,
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let path = match path.as_str() {
            Some(path) if !path.is_empty() => path,
            _ => {
                return refusal(
                    &empty,
                    "INVALID_PATH",
                    "restore needs the campaign file path".into(),
                    Some("path"),
                );
            }
        };
        let campaign_id = match campaign_id.as_str() {
            Some(id) if valid_id(id) => id,
            _ => {
                return refusal(
                    &empty,
                    "INVALID_ID",
                    "campaign_id must be a non-empty id with no whitespace".into(),
                    Some("campaign_id"),
                );
            }
        };
        match restore_state(path, campaign_id) {
            Ok(Some(state)) => ok(
                "RESTORED",
                "restored session presence from the campaign file".into(),
                &state,
                None,
                Some(campaign_id),
                None,
                false,
            ),
            Ok(None) => ok(
                "RESTORED",
                "no saved session presence; the host starts empty".into(),
                &empty,
                None,
                Some(campaign_id),
                None,
                false,
            ),
            Err(err) => refusal(&empty, "RESTORE_FAILED", err, None),
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn persist_state(path: &str, campaign_id: &str, state: &HostState) -> Result<(), String> {
    let mut store = crate::store::Store::open(path)?;
    store.save_session_host(campaign_id, &state_value(state).to_string())
}

#[cfg(not(target_arch = "wasm32"))]
fn restore_state(path: &str, campaign_id: &str) -> Result<Option<HostState>, String> {
    let store = crate::store::Store::open(path)?;
    match store.load_session_host(campaign_id)? {
        Some(raw) => {
            let value: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
            parse_state(&value).map(Some)
        }
        None => Ok(None),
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

/// Where a campaign keeps the chance drawn for it, when it names no seed.
pub(crate) const LOT: &str = "lot";

/// Draw what the deals and the secret roles of a new game go by. The name of a
/// campaign is known to every player, and the next game has the same one. A game
/// that names its own seed, or has dealt already, keeps what it has.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn draw_lot(campaign: &mut Value) -> Result<(), String> {
    let session = &campaign["session"];
    let dealt = !session["seating"].is_null() || !session["journey"]["seed"].is_null();
    if !campaign.is_object() || dealt || !campaign["seed"].is_null() || !campaign[LOT].is_null() {
        return Ok(());
    }
    let mut bytes = [0u8; 16];
    getrandom::getrandom(&mut bytes).map_err(|err| err.to_string())?;
    campaign[LOT] = json!(format!("{:032x}", u128::from_le_bytes(bytes)));
    Ok(())
}

/// A seed nobody can foresee.
#[cfg(not(target_arch = "wasm32"))]
fn drawn_seed() -> Option<i64> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).ok()?;
    Some(i64::from_le_bytes(bytes))
}

/// No table is hosted in a browser.
#[cfg(target_arch = "wasm32")]
fn drawn_seed() -> Option<i64> {
    None
}

fn refusal(state: &HostState, code: &str, message: String, field: Option<&str>) -> Value {
    let mut body = base(false, code, message, state, false);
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
    applied: bool,
) -> Value {
    let mut body = base(true, code, message, state, applied);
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

fn base(
    ok: bool,
    code: &str,
    message: String,
    state: &HostState,
    applied: bool,
) -> Map<String, Value> {
    let mut body = Map::new();
    body.insert("ok".into(), json!(ok));
    body.insert("applied".into(), json!(applied));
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
    let mut roles = Map::new();
    for (id, role) in &state.roles {
        roles.insert(id.clone(), json!(role));
    }
    let mut connection_tokens = Map::new();
    for (id, token) in &state.connection_tokens {
        connection_tokens.insert(id.clone(), json!(token));
    }
    let mut connection_claims = Map::new();
    for (id, claim) in &state.connection_claims {
        connection_claims.insert(id.clone(), json!(claim));
    }
    json!({
        "campaigns": campaigns,
        "connections": connections,
        "seats": state.seats,
        "tokens": redact_tokens(&state.tokens),
        "lobby": state.lobby,
        "transcript": state.transcript,
        "turn_order": state.turn_order,
        "receipts": state.receipts,
        "roles": roles,
        "connection_tokens": connection_tokens,
        "connection_claims": connection_claims,
        "token_seq": state.token_seq,
        "shutdown": state.shutdown,
        "fail_next_save": state.fail_next_save,
        "previous": state.previous,
    })
}

fn redact_tokens(tokens: &Map<String, Value>) -> Map<String, Value> {
    tokens.clone()
}

fn is_procedure_command(command: &Value) -> bool {
    matches!(
        command.get("type").and_then(Value::as_str),
        Some("play" | "answer" | "cancel" | "end_turn" | "clock")
    )
}

/// The play so far, once somebody has made a move. A refusal is kept before that,
/// and a session that holds nothing else is not play.
pub(crate) fn begun(campaign: &Value) -> Option<&Value> {
    let session = campaign["session"].as_object()?;
    let played = session.keys().any(|key| key != "command_log");
    (played || session.is_empty()).then(|| &campaign["session"])
}

fn command_session(campaign: &Value, _session: &Value) -> Option<Value> {
    if let Some(session) = begun(campaign) {
        if session.get("document").is_some() {
            return Some(session.clone());
        }
        if campaign.get("document").is_some() {
            let mut merged = session.clone();
            if let Some(object) = merged.as_object_mut() {
                object.insert("document".into(), campaign["document"].clone());
            }
            return Some(merged);
        }
    }
    if campaign.get("document").is_some() {
        let mut session = campaign.clone();
        if let Some(object) = session.as_object_mut() {
            // The scenario is not a rules input, and a result echoes its session.
            object.remove("scenario");
            object.remove("progress");
            let refused = object.remove("session");
            if let Some(log) = refused.as_ref().and_then(|kept| kept.get("command_log")) {
                object.insert("command_log".into(), log.clone());
            }
        }
        return Some(session);
    }
    if let Some(document) = campaign
        .get("runtime")
        .and_then(|runtime| runtime.get("document"))
    {
        let mut session = campaign
            .get("procedure_state")
            .cloned()
            .unwrap_or_else(|| json!({}));
        if let Some(object) = session.as_object_mut() {
            object.insert("document".into(), document.clone());
        }
        return Some(session);
    }
    if let Some(pending) = campaign.get("pending").or_else(|| {
        campaign
            .get("procedure_state")
            .and_then(|state| state.get("pending"))
    }) {
        if let Some(session) = pending.get("session") {
            if session.get("document").is_some() {
                return Some(session.clone());
            }
            if let Some(document) = campaign.get("document").or_else(|| {
                campaign
                    .get("runtime")
                    .and_then(|runtime| runtime.get("document"))
            }) {
                let mut merged = session.clone();
                merged["document"] = document.clone();
                return Some(merged);
            }
        }
    }
    None
}

fn command_payload(command: &Value) -> Value {
    let mut payload = command.clone();
    if let Some(object) = payload.as_object_mut() {
        object.remove("view");
        object.remove("facts");
        object.remove("now");
    }
    payload
}

/// The campaign keeps every command. The offers a player saw with one are not
/// part of it: the table works them out again.
fn tidy_log(session: &mut Value) {
    let rows = session
        .get_mut("command_log")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|rows| rows.values_mut());
    for row in rows {
        if let Some(request) = row.get_mut("request").and_then(Value::as_object_mut) {
            request.remove("view");
        }
    }
}

/// A reply and its receipt carry their own command and not the whole history,
/// which would be saved again with each action.
fn own_log_only(applied: &mut Value, id: Option<&str>) {
    if let Some(session) = applied.get_mut("session").and_then(Value::as_object_mut) {
        session.remove("command_log");
    }
    if let Some(log) = applied
        .get_mut("command_log")
        .and_then(Value::as_object_mut)
    {
        log.retain(|key, _| Some(key.as_str()) == id);
    }
}

/// Who learns what a rule teaches: the seat whose action it is, also when
/// someone else answered for it. A rule that belongs to no seat teaches nobody.
fn learner(campaign: &Value, session: &Value, command: &Value) -> Option<String> {
    let begun = session
        .get("pause")
        .filter(|pause| pause.is_object())
        .and_then(|_| {
            let begun = session.pointer("/frames/0")?;
            begun.get("began").or_else(|| begun.get("actor"))
        });
    let seats = scenario_play::seats(campaign);
    begun
        .into_iter()
        .chain(command.get("actor"))
        .filter_map(Value::as_str)
        .find(|name| seats.iter().any(|seat| seat == name))
        .map(str::to_string)
}

/// Whose answer a paused rule waits for. A question put to several seats at
/// once names nobody here, and the pause lists them.
fn asked_seat(session: &Value) -> Value {
    let pause = &session["pause"];
    if crate::questions::together(pause) {
        return json!("");
    }
    if let Some(seat) = crate::questions::asked(pause) {
        return json!(seat);
    }
    // The step can name its player, or only say that a player answers. The
    // question is then for whoever is acting, innermost rule first.
    let seats = session["seats"].as_array();
    let frames = session["frames"].as_array().into_iter().flatten().rev();
    let named = [&session["actor"], &pause["recipient"]]
        .into_iter()
        .chain(frames.map(|frame| &frame["actor"]))
        .filter_map(Value::as_str)
        .filter(|name| !matches!(*name, "" | "gm" | "player"))
        .find(|name| seats.is_none_or(|seats| seats.iter().any(|seat| seat == name)));
    json!(named.unwrap_or(""))
}

fn pending_from_session(session: &Value, applied: &Value) -> Option<Value> {
    let status = applied.get("status").and_then(Value::as_str).unwrap_or("");
    if !matches!(
        status,
        "waiting_choice" | "waiting_participant" | "waiting_reaction" | "waiting_roll"
    ) {
        return None;
    }
    let mut session = session.clone();
    if let Some(session) = session.as_object_mut() {
        session.remove("command_log");
    }
    let pause = &session["pause"];
    let asked = pause["decision_id"]
        .as_str()
        .map_or("pending".into(), |id| {
            format!("{id}.{}", pause["prompt_epoch"].as_i64().unwrap_or(0))
        });
    Some(json!({
        "decision": applied.get("decision").cloned().unwrap_or(json!(asked)),
        "actor": asked_seat(&session),
        "session": session,
        "status": status,
    }))
}

fn prompt_for(campaign: &Value, seat: &str, role: &str) -> Option<Value> {
    let pending = campaign.get("pending").or_else(|| {
        campaign
            .get("procedure_state")
            .and_then(|state| state.get("pending"))
    })?;
    let session = pending.get("session").unwrap_or(pending);
    let pause = session.get("pause").or_else(|| campaign.get("pause"))?;
    let participant = pause
        .get("participant")
        .and_then(Value::as_str)
        .unwrap_or("player");
    if role != "gm" && participant == "gm" {
        return None;
    }
    if role != "gm" && participant != "gm" {
        let actor = pending
            .get("actor")
            .and_then(Value::as_str)
            .or_else(|| pause.get("actor").and_then(Value::as_str))
            .unwrap_or("");
        if !actor.is_empty() && actor != seat {
            return None;
        }
        if crate::questions::waits_for(pause, seat) == Some(false) {
            return None;
        }
    }
    let mut pause = pause.clone();
    crate::table_talk::name_prompt(&mut pause, |seat| table_facts::seat_name(campaign, seat));
    let pause = &pause;
    let prompt = pause
        .get("prompt")
        .and_then(Value::as_str)
        .unwrap_or("A decision is waiting.");
    let domain = pause
        .get("external")
        .and_then(|external| external.get("domain"));
    let limits = domain.and_then(Value::as_object);
    let allowed = if pause.get("automation").is_some() && participant == "gm" {
        json!(["Approve"])
    } else {
        pause
            .get("external")
            .and_then(|external| external.get("allowed"))
            .cloned()
            .unwrap_or(Value::Null)
    };
    Some(json!({
        "decision": pending.get("decision").cloned().unwrap_or(json!("pending")),
        "prompt": prompt,
        "actor": pending.get("actor").cloned().unwrap_or(json!(seat)),
        "participant": participant,
        "automation": pause.get("automation").cloned().unwrap_or(Value::Null),
        "allowed": allowed,
        "min": limits.and_then(|limits| limits.get("min")).cloned().unwrap_or(Value::Null),
        "max": limits.and_then(|limits| limits.get("max")).cloned().unwrap_or(Value::Null),
    }))
}

fn role_for(state: &HostState, connection_id: &str, role: &Value) -> String {
    if let Some(stored) = state.roles.get(connection_id) {
        return stored.clone();
    }
    if let Some(role) = role.as_str() {
        if role == "gm" || role == "player" {
            return role.to_string();
        }
    }
    "player".into()
}

/// The character this connection acts as: its own, or another one it plays.
fn claimed_seat<'a>(state: &'a HostState, connection_id: &str) -> Option<&'a str> {
    let (own, held) = own_seat(state, connection_id)?;
    let plays = held["plays"].as_str();
    Some(
        plays
            .filter(|name| may_play(state, connection_id, own, name))
            .unwrap_or(own),
    )
}

/// The seat this connection claimed, and what is kept of the claim.
fn own_seat<'a>(state: &'a HostState, connection_id: &str) -> Option<(&'a str, &'a Value)> {
    let held = |(_, held): &(&String, &Value)| held["connection_id"] == connection_id;
    let (seat, held) = state.seats.iter().find(held)?;
    Some((seat, held))
}

fn campaign_at<'a>(state: &'a HostState, connection_id: &str) -> Option<&'a Value> {
    state.campaigns.get(state.connections.get(connection_id)?)
}

/// Whether the player of one character may act as another: it is in their hands,
/// or the book lets them stand in while its own player is away.
fn may_play(state: &HostState, connection_id: &str, own: &str, name: &str) -> bool {
    let Some(campaign) = campaign_at(state, connection_id) else {
        return false;
    };
    let here = |held: &str| state.connections.contains_key(held);
    crate::teams::may_play(campaign, &state.seats, here, own, name)
}

fn seat_label(value: &Value) -> Option<String> {
    value
        .as_str()
        .map(str::to_string)
        .or_else(|| value.get("id").and_then(Value::as_str).map(str::to_string))
}

fn party_seats(campaign: &Value) -> Vec<String> {
    // `/session/seats` is not the allowlist. A play command can copy client
    // `view.seats` onto the procedure session, and a successful apply persists
    // that array. Authored seats, turn order, and party PCs stay the source.
    for pointer in ["/seats", "/turn_order"] {
        if let Some(rows) = campaign.pointer(pointer).and_then(Value::as_array) {
            let names: Vec<String> = rows.iter().filter_map(seat_label).collect();
            if !names.is_empty() {
                return names;
            }
        }
    }
    party_pcs(campaign)
}

fn restrict_view_seats(command: &mut Value, campaign: &Value) {
    let party = party_seats(campaign);
    let actor = command
        .get("actor")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let target = command
        .get("target")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let keep_foe = foe_at_actor_location(campaign, &actor, &target);
    let Some(view) = command.get_mut("view").and_then(Value::as_object_mut) else {
        return;
    };
    // The expanded scene audience is opt-in. Unlike the UI projection sent
    // with an action, these facts come from the saved campaign, not its caller.
    view.insert(
        "scene_actors".into(),
        Value::Array(scene_actors(campaign, &party)),
    );
    let Some(rows) = view.get("seats").and_then(Value::as_array) else {
        return;
    };
    let kept: Vec<Value> = rows
        .iter()
        .filter(|row| {
            seat_label(row).is_some_and(|id| {
                party.iter().any(|name| name == &id) || (keep_foe && id == target)
            })
        })
        .cloned()
        .collect();
    view.insert("seats".into(), json!(kept));
}

/// A fist names a foe who is not a party seat. Keep that one submitted seat
/// when the saved campaign still has that foe alive. The host snapshot can
/// lag the table's location, so the adapter's resolved target is the place check.
fn foe_at_actor_location(campaign: &Value, actor: &str, target: &str) -> bool {
    if actor.is_empty() || target.is_empty() || actor == target {
        return false;
    }
    let entities = campaign
        .get("entities")
        .or_else(|| campaign.pointer("/session/entities"))
        .and_then(Value::as_object);
    let Some(foe) = entities.and_then(|rows| rows.get(target)) else {
        return false;
    };
    let kind = foe.get("kind").and_then(Value::as_str).unwrap_or("");
    if kind == "pc" || kind.is_empty() {
        return false;
    }
    let hp = foe
        .get("hp")
        .or_else(|| foe.pointer("/data/hp"))
        .and_then(Value::as_i64)
        .unwrap_or(1);
    hp > 0 && foe.get("alive").and_then(Value::as_bool) != Some(false)
}

fn scene_actors(campaign: &Value, party: &[String]) -> Vec<Value> {
    let mut actors = Vec::new();
    let mut project = |entity: &Value, key: Option<&str>| {
        let Some(id) = entity["id"].as_str().or(key).filter(|id| !id.is_empty()) else {
            return;
        };
        let Some(kind @ ("pc" | "npc" | "enemy")) = entity["kind"].as_str() else {
            return;
        };
        if kind == "pc" && !party.iter().any(|seat| seat == id) {
            return;
        }
        let data = &entity["data"];
        let location = data["location"]
            .as_str()
            .filter(|loc| !loc.is_empty())
            .or_else(|| {
                if kind == "pc" {
                    campaign["current_location"].as_str()
                } else {
                    None
                }
            });
        let alive = data["hp"].as_i64().is_none_or(|hp| hp > 0)
            && !data["conditions"]
                .as_array()
                .is_some_and(|rows| rows.iter().any(|c| c == "dead"));
        actors.push(json!({"id":id,"name":entity["name"],"kind":kind,
            "location":location,"alive":alive,"hidden":data["hidden"].as_bool().unwrap_or(false)}));
    };
    match campaign.get("entities") {
        Some(Value::Object(map)) => {
            for (key, entity) in map {
                project(entity, Some(key));
            }
        }
        Some(Value::Array(rows)) => {
            for entity in rows {
                project(entity, None);
            }
        }
        _ => {}
    }
    actors
}

fn keep_party_session_seats(session: &mut Value, campaign: &Value) {
    let Some(object) = session.as_object_mut() else {
        return;
    };
    if !object.contains_key("seats") {
        return;
    }
    let party = party_seats(campaign);
    if party.is_empty() {
        object.remove("seats");
        return;
    }
    object.insert("seats".into(), json!(party));
}

/// Live `campaign_snapshot()` dumps keep party PCs under `entities` and omit
/// `/seats`, `/session/seats`, and `turn_order`. Those PC ids are the seats.
fn party_pcs(campaign: &Value) -> Vec<String> {
    let mut names = Vec::new();
    collect_party_pcs(campaign.get("entities"), &mut names);
    if names.is_empty() {
        collect_party_pcs(
            campaign
                .pointer("/session/entities")
                .or_else(|| campaign.pointer("/runtime/entities")),
            &mut names,
        );
    }
    names
}

fn collect_party_pcs(entities: Option<&Value>, names: &mut Vec<String>) {
    match entities {
        Some(Value::Object(map)) => {
            for (key, row) in map {
                push_party_pc(row, Some(key.as_str()), names);
            }
        }
        Some(Value::Array(rows)) => {
            for row in rows {
                push_party_pc(row, None, names);
            }
        }
        _ => {}
    }
}

fn push_party_pc(row: &Value, fallback_id: Option<&str>, names: &mut Vec<String>) {
    if row.get("kind").and_then(Value::as_str) != Some("pc") {
        return;
    }
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .or(fallback_id)
        .unwrap_or("");
    if id.is_empty() || names.iter().any(|name| name == id) {
        return;
    }
    names.push(id.to_string());
}

fn bound_player_seat(state: &HostState, connection_id: &str, campaign: &Value) -> Option<String> {
    let party = party_seats(campaign);
    let claimed = claimed_seat(state, connection_id)?;
    if party.iter().any(|name| name == claimed) {
        Some(claimed.to_string())
    } else {
        None
    }
}

fn seat_for(
    state: &HostState,
    connection_id: &str,
    seat: &Value,
    campaign: &Value,
    role: &str,
) -> Result<String, Value> {
    if role == "gm" {
        if let Some(claimed) = claimed_seat(state, connection_id) {
            return Ok(claimed.to_string());
        }
        return Ok(connection_id.to_string());
    }
    let Some(bound) = bound_player_seat(state, connection_id, campaign) else {
        return Err(refusal(
            state,
            "SEAT_MISMATCH",
            "this connection may only project the seat it holds".into(),
            Some("seat"),
        ));
    };
    if let Some(requested) = seat.as_str() {
        if !requested.is_empty() && requested != bound {
            return Err(refusal(
                state,
                "SEAT_MISMATCH",
                "this connection may only use the seat it claimed".into(),
                Some("seat"),
            ));
        }
    }
    Ok(bound)
}

fn bind_command(
    state: &HostState,
    connection_id: &str,
    campaign: &Value,
    command: &Value,
) -> Result<Value, Value> {
    let role = role_for(state, connection_id, &Value::Null);
    let seat = if role == "gm" {
        claimed_seat(state, connection_id).unwrap_or(connection_id)
    } else {
        acting_seat(state, connection_id, campaign)?
    };
    if role != "gm" && own_seat(state, connection_id).is_some_and(|(own, _)| own == seat) {
        if let Some(reason) = crate::teams::in_hand(seat)(campaign) {
            return Err(refusal(state, "ACTOR_MISMATCH", reason, Some("actor")));
        }
    }
    let mut bound = command.clone();
    if bound["type"] == "clock" {
        // Somebody at the table can hold a clock. Only the host says that one ran
        // out, or that a player is gone.
        if !matches!(bound["do"].as_str(), Some("hold" | "go")) {
            let why = "only the table can do that to a clock";
            return Err(refusal(state, "REFUSED", why.into(), None));
        }
        bound["by"] = json!(if role == "gm" { "gm" } else { seat });
        return Ok(bound);
    }
    restrict_view_seats(&mut bound, campaign);
    let kind = bound
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if role != "gm" {
        let actor = bound
            .get("actor")
            .or_else(|| bound.get("seat"))
            .and_then(Value::as_str)
            .filter(|name| !name.is_empty())
            .map(str::to_string);
        if let Some(actor) = actor {
            if actor != seat {
                return Err(refusal(
                    state,
                    "ACTOR_MISMATCH",
                    "this connection may only act as the seat it claimed".into(),
                    Some("actor"),
                ));
            }
        } else if matches!(kind.as_str(), "play" | "end_turn") {
            bound["actor"] = json!(seat);
        }
        if kind == "play" {
            // The executor prefers inputs.actor over command.actor. A seated
            // player may only play as the seat this connection holds.
            if let Some(input_actor) = bound.pointer("/inputs/actor") {
                if !input_actor.is_null() {
                    let name = input_actor.as_str().unwrap_or("");
                    if !name.is_empty() && name != seat {
                        return Err(refusal(
                            state,
                            "ACTOR_MISMATCH",
                            "this connection may only act as the seat it claimed".into(),
                            Some("actor"),
                        ));
                    }
                }
            }
            bound["actor"] = json!(seat);
            if !bound.get("inputs").is_some_and(Value::is_object) {
                bound["inputs"] = json!({});
            }
            bound["inputs"]["actor"] = json!(seat);
        }
        if matches!(kind.as_str(), "answer" | "cancel") {
            may_answer(state, campaign, seat)?;
            bound["actor"] = json!(seat);
        }
    }
    Ok(bound)
}

/// A player answers only a question that was put to them.
fn may_answer(state: &HostState, campaign: &Value, seat: &str) -> Result<(), Value> {
    let Some(pause) = pending_pause(campaign) else {
        return Ok(());
    };
    if pause["participant"] == "gm" {
        return Err(refusal(
            state,
            "GM_PAUSE",
            "a player cannot answer or cancel a GM pause".into(),
            None,
        ));
    }
    let actor = pending_actor(campaign).unwrap_or("");
    if !actor.is_empty() && actor != seat {
        return Err(refusal(
            state,
            "ACTOR_MISMATCH",
            "this connection may only act as the seat it claimed".into(),
            Some("actor"),
        ));
    }
    Ok(())
}

/// The answers to an open question are offered beside the actions, so a press
/// on one arrives as a play. This is the answer it stands for, if it is one.
fn pressed_answer(campaign: &Value, command: &Value) -> Option<Value> {
    let pressed = command["procedure"]
        .as_str()
        .filter(|_| command["type"] == "play")?;
    let pause = pending_pause(campaign).filter(|pause| pause.is_object())?;
    let mut answer = json!({"type": "answer", "actor": command["actor"]});
    for field in ["schema", "id", "facts", "now"] {
        if let Some(value) = command.get(field) {
            answer[field] = value.clone();
        }
    }
    if pressed == "cancel" {
        answer["type"] = json!("cancel");
    } else if pause["kind"] == "waiting_reaction" {
        answer["choice"] = json!({"reaction": pressed});
    } else {
        let open = pending_record(campaign)?["decision"].as_str().unwrap_or("");
        if let Some(choice) = crate::commitments::pressed(pause, open, pressed, command) {
            answer["choice"] = choice;
            return Some(answer);
        }
        let (decision, index) = pressed.strip_prefix("answer-")?.rsplit_once('-')?;
        if pending_record(campaign)?["decision"] != decision {
            return None;
        }
        if index == "pick" {
            answer["choice"] = crate::selection::answer(pause, command)?;
            return Some(answer);
        }
        if index == "launch" {
            answer["choice"] = crate::skill_tests::answer(pause, command)?;
            return Some(answer);
        }
        if index == "write" {
            answer["choice"] = json!({"text": command["text"], "actor": command["actor"]});
            return Some(answer);
        }
        let option = pause["options"].get(index.parse::<usize>().ok()?)?;
        answer["choice"] = json!({"option": option["id"], "actor": command["actor"]});
    }
    Some(answer)
}

pub(crate) fn pending_pause(campaign: &Value) -> Option<&Value> {
    let pending = campaign.get("pending").or_else(|| {
        campaign
            .get("procedure_state")
            .and_then(|state| state.get("pending"))
    });
    pending
        .and_then(|pending| pending.get("session").or(Some(pending)))
        .and_then(|session| session.get("pause"))
        .or_else(|| campaign.get("pause"))
        .or_else(|| {
            campaign
                .get("session")
                .and_then(|session| session.get("pause"))
        })
}

fn pending_actor(campaign: &Value) -> Option<&str> {
    pending_record(campaign)
        .and_then(|pending| pending.get("actor"))
        .and_then(Value::as_str)
        .filter(|actor| !actor.is_empty())
        .or_else(|| {
            pending_pause(campaign)
                .and_then(|pause| pause.get("actor"))
                .and_then(Value::as_str)
                .filter(|actor| !actor.is_empty())
        })
        .or_else(|| {
            campaign
                .get("session")
                .and_then(|session| session.get("actor"))
                .and_then(Value::as_str)
                .filter(|actor| !actor.is_empty())
        })
        .or_else(|| {
            campaign
                .get("procedure_state")
                .and_then(|state| state.get("session"))
                .and_then(|session| session.get("actor"))
                .and_then(Value::as_str)
                .filter(|actor| !actor.is_empty())
        })
}

fn pending_record(campaign: &Value) -> Option<&Value> {
    campaign.get("pending").or_else(|| {
        campaign
            .get("procedure_state")
            .and_then(|state| state.get("pending"))
    })
}

fn acting_seat<'a>(
    state: &'a HostState,
    connection_id: &'a str,
    campaign: &Value,
) -> Result<&'a str, Value> {
    let party = party_seats(campaign);
    // No recognized party list means no player may act. An empty allowlist
    // must not treat the connection id as a seat.
    if party.is_empty() {
        return Err(refusal(
            state,
            "ACTOR_MISMATCH",
            "this connection may only act as the seat it claimed".into(),
            Some("actor"),
        ));
    }
    if let Some(claimed) = claimed_seat(state, connection_id) {
        if party.iter().any(|name| name == claimed) {
            return Ok(claimed);
        }
    }
    Err(refusal(
        state,
        "ACTOR_MISMATCH",
        "this connection may only act as the seat it claimed".into(),
        Some("actor"),
    ))
}

fn connection_is_bound(state: &HostState, connection_id: &str) -> bool {
    state.roles.contains_key(connection_id) || state.connection_tokens.contains_key(connection_id)
}

fn private_claim(claim: &str, connection_id: &str) -> bool {
    !claim.is_empty() && claim != connection_id
}

fn claim_matches_connection(state: &HostState, connection_id: &str, claim_id: &Value) -> bool {
    let Some(claim) = claim_id.as_str().filter(|value| !value.is_empty()) else {
        return false;
    };
    if !private_claim(claim, connection_id) {
        return false;
    }
    if state
        .connection_claims
        .get(connection_id)
        .map(String::as_str)
        == Some(claim)
    {
        return true;
    }
    state.seats.values().any(|held| {
        let holder = held
            .get("connection_id")
            .and_then(Value::as_str)
            .unwrap_or("");
        holder == connection_id
            && held.get("claim_id").and_then(Value::as_str) == Some(claim)
            && private_claim(claim, holder)
    })
}

fn remember_connection_claim(state: &mut HostState, connection_id: &str, claim_id: &Value) {
    if let Some(claim) = claim_id
        .as_str()
        .filter(|value| valid_id(value) && private_claim(value, connection_id))
    {
        state
            .connection_claims
            .insert(connection_id.to_string(), claim.to_string());
    }
}

fn refuse_bound_connection(
    state: &HostState,
    connection_id: &Value,
    connection_token: &Value,
    claim_id: &Value,
    gm_host_recover: bool,
) -> Option<Value> {
    let connection_id = connection_id.as_str().unwrap_or("");
    if connection_id.is_empty() || !connection_is_bound(state, connection_id) {
        return None;
    }
    let expected = state
        .connection_tokens
        .get(connection_id)
        .map(String::as_str)
        .unwrap_or("");
    let token_matches = !expected.is_empty() && connection_token.as_str() == Some(expected);
    if token_matches || claim_matches_connection(state, connection_id, claim_id) || gm_host_recover
    {
        None
    } else {
        Some(refusal(
            state,
            "CONNECTION_TAKEN",
            "that connection is already bound; reconnect with its claim or token".into(),
            Some("connection_id"),
        ))
    }
}

pub(crate) fn visible_result(applied: &Value, campaign: &Value, seat: &str, role: &str) -> Value {
    if role == "gm" {
        return applied.clone();
    }
    let catalog = fact_catalog(campaign, applied);
    let mut result = redact_value(applied, seat, &catalog);
    hide_gm_pause(&mut result);
    hide_chance(&mut result);
    crate::questions::hide(&mut result, seat);
    crate::scoring::hide(&mut result);
    crate::teams::hide(&mut result, campaign, seat);
    crate::bonds::hide(&mut result, campaign, seat);
    crate::commitments::hide(&mut result, seat);
    crate::timers::hide(&mut result, seat);
    crate::table_talk::hide(&mut result, seat);
    crate::selection::hide(&mut result, seat);
    crate::boards::unseen::hide(&mut result, seat);
    hide_piles(&mut result, campaign, seat);
    if let Some(all) = result.as_object_mut() {
        all.remove("rolled");
    }
    result
}

/// Take out what this table's chance goes by. Whoever knew it could work out the
/// secret roles, the order of the piles and the next dice.
fn hide_chance(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("seed_state");
            if map.get("rng").is_some_and(Value::is_object) {
                map.remove("rng");
            }
            if let Some(journey) = map.get_mut("journey").and_then(Value::as_object_mut) {
                journey.remove("seed");
                journey.remove("rng");
            }
            map.values_mut().for_each(hide_chance);
        }
        Value::Array(rows) => rows.iter_mut().for_each(hide_chance),
        _ => {}
    }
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

fn issue_connection_token(state: &mut HostState, connection_id: &str) {
    use sha2::{Digest, Sha256};
    state.token_seq = state.token_seq.saturating_add(1);
    let mut hasher = Sha256::new();
    hasher.update(connection_id.as_bytes());
    hasher.update(state.token_seq.to_le_bytes());
    hasher.update(
        state
            .tokens
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or("open")
            .as_bytes(),
    );
    state.connection_tokens.insert(
        connection_id.to_string(),
        format!("{:x}", hasher.finalize()),
    );
}

fn attach_connection_token(body: &mut Value, connection_id: &str) {
    let token = body
        .get("state")
        .and_then(|state| state.get("connection_tokens"))
        .and_then(|tokens| tokens.get(connection_id))
        .cloned();
    if let (Some(object), Some(token)) = (body.as_object_mut(), token) {
        object.insert("connection_token".into(), token);
    }
}

fn rebind_seat(state: &mut HostState, connection_id: &str, seat: &str, claim_id: &Value) {
    let Some(held) = state.seats.get(seat).cloned() else {
        return;
    };
    let held_claim = held.get("claim_id").and_then(Value::as_str).unwrap_or("");
    if !held_claim.is_empty() && claim_id.as_str() != Some(held_claim) {
        return;
    }
    let previous = held
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if previous != connection_id && held_claim == previous {
        return;
    }
    if let Some(object) = state.seats.get_mut(seat).and_then(Value::as_object_mut) {
        object.insert("connection_id".into(), json!(connection_id));
    }
    if previous != connection_id {
        let previous_role = state.roles.get(&previous).cloned();
        if previous_role.as_deref() != Some("gm") {
            if let Some(role) = previous_role {
                state.roles.entry(connection_id.to_string()).or_insert(role);
            }
            state.connections.remove(&previous);
            state.roles.remove(&previous);
            state.connection_tokens.remove(&previous);
            state.connection_claims.remove(&previous);
            state
                .lobby
                .retain(|row| row.as_str() != Some(previous.as_str()));
        } else if state.connection_claims.get(&previous).map(String::as_str) == Some(held_claim) {
            state.connection_claims.remove(&previous);
        }
    }
}

pub(crate) fn project_campaign(campaign: &Value, seat: &str, role: &str) -> Value {
    // The command history belongs to the save. No desk shows it.
    let mut campaign = campaign.clone();
    if let Some(session) = campaign.get_mut("session").and_then(Value::as_object_mut) {
        session.remove("command_log");
    }
    if let Some(all) = campaign.as_object_mut() {
        all.remove(crate::remembered::MEMORIES);
    }
    if role == "gm" {
        return campaign;
    }
    // The desk shows the dice through `native_desk`, which leaves out what a seat may not see.
    if let Some(all) = campaign.as_object_mut() {
        all.remove("last_rolls");
        // What characters are made from holds the dice of everyone's forms.
        all.remove("making");
        all.remove("lately");
        all.remove("seed");
        all.remove(LOT);
    }
    let campaign = &campaign;
    let catalog = fact_catalog(campaign, campaign);
    let mut view = redact_value(campaign, seat, &catalog);
    hide_chance(&mut view);
    crate::questions::hide(&mut view, seat);
    crate::scoring::hide(&mut view);
    crate::teams::hide(&mut view, campaign, seat);
    crate::bonds::hide(&mut view, campaign, seat);
    crate::commitments::hide(&mut view, seat);
    crate::timers::hide(&mut view, seat);
    crate::table_talk::hide(&mut view, seat);
    crate::selection::hide(&mut view, seat);
    crate::boards::unseen::hide(&mut view, seat);
    hide_piles(&mut view, campaign, seat);
    scenario_play::redact(&mut view, campaign, seat);
    view
}

fn find_pile_document(value: &Value) -> Option<Value> {
    for pointer in [
        "/document",
        "/session/document",
        "/runtime/document",
        "/pending/session/document",
        "/procedure_state/document",
    ] {
        if let Some(doc) = value.pointer(pointer) {
            if doc.get("zones").and_then(Value::as_array).is_some() {
                return Some(doc.clone());
            }
        }
    }
    None
}

fn pile_document(campaign: &Value, extra: &Value) -> Value {
    let mut doc = find_pile_document(extra)
        .or_else(|| find_pile_document(campaign))
        .unwrap_or_else(|| json!({}));
    let seating = [extra, campaign]
        .iter()
        .flat_map(|row| {
            [
                &row["session"]["seating"],
                &row["procedure_state"]["seating"],
            ]
        })
        .find(|seating| seating.is_object());
    crate::teams::mark_piles(&mut doc, seating.unwrap_or(&Value::Null));
    doc
}

/// Player apply results and campaign views keep only the piles that seat may
/// see. The saved campaign still holds every stored key.
fn hide_piles(value: &mut Value, campaign: &Value, seat: &str) {
    let doc = pile_document(campaign, value);
    // Command-log events stay executor-shaped in the save so replay can
    // match them. The player clone can still name the acting seat.
    stamp_command_log_for_view(value);
    hide_pile_maps(value, &doc, seat);
    let visible = visible_card_ids(value);
    let hidden = hidden_card_ids(campaign, &doc, seat);
    // A card made in play is on no list in the book, only in the save.
    let written = catalog_card_ids(&doc);
    let made = (campaign.pointer("/session/cards"))
        .or_else(|| campaign.pointer("/procedure_state/cards"))
        .map(|cards| catalog_card_ids(&json!({"cards": cards})))
        .unwrap_or_default();
    let secret: Vec<String> = (hidden.iter())
        .filter(|id| !visible.contains(id))
        .cloned()
        .collect();
    let asked_here = campaign.pointer("/pending/actor").and_then(Value::as_str) == Some(seat);
    hide_card_words(value, &secret, &written, asked_here);
    let catalog: Vec<String> = written.into_iter().chain(made).collect();
    hide_hidden_traffic(value, campaign, &doc, &visible, &hidden, &catalog, seat);
}

/// Take out the words of cards this seat cannot see: a card someone made in
/// play, and the cards offered to another player.
fn hide_card_words(value: &mut Value, secret: &[String], written: &[String], asked_here: bool) {
    match value {
        Value::Object(map) => {
            for (key, child) in map.iter_mut() {
                match (key.as_str(), child) {
                    ("cards", Value::Array(rows)) => rows.retain(|row| {
                        let id = crate::piles::card_id(row);
                        !row.is_object() || !secret.contains(&id) || written.contains(&id)
                    }),
                    ("options", Value::Array(rows)) if !asked_here => {
                        rows.retain(|row| !secret.contains(&crate::piles::card_id(row)))
                    }
                    (_, child) => hide_card_words(child, secret, written, asked_here),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                hide_card_words(item, secret, written, asked_here);
            }
        }
        _ => {}
    }
}

fn visible_card_ids(value: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    collect_visible_card_ids(value, &mut ids);
    ids
}

fn collect_visible_card_ids(value: &Value, ids: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(zones) = map.get("zones").and_then(Value::as_object) {
                for cards in zones.values() {
                    for card in cards.as_array().into_iter().flatten() {
                        let id = crate::piles::card_id(card);
                        if !id.is_empty() && !ids.iter().any(|seen| seen == &id) {
                            ids.push(id);
                        }
                    }
                }
            }
            for (key, child) in map {
                if key != "zones" {
                    collect_visible_card_ids(child, ids);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_visible_card_ids(item, ids);
            }
        }
        _ => {}
    }
}

fn hidden_card_ids(campaign: &Value, doc: &Value, seat: &str) -> Vec<String> {
    let mut ids = Vec::new();
    collect_hidden_card_ids(campaign, doc, seat, &mut ids);
    ids
}

fn collect_hidden_card_ids(value: &Value, doc: &Value, seat: &str, ids: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(zones) = map.get("zones").and_then(Value::as_object) {
                for (key, cards) in zones {
                    if stored_pile_visible(doc, key, seat) {
                        continue;
                    }
                    for card in cards.as_array().into_iter().flatten() {
                        let id = crate::piles::card_id(card);
                        if !id.is_empty() && !ids.iter().any(|seen| seen == &id) {
                            ids.push(id);
                        }
                    }
                }
            }
            for (key, child) in map {
                if key != "zones" {
                    collect_hidden_card_ids(child, doc, seat, ids);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_hidden_card_ids(item, doc, seat, ids);
            }
        }
        _ => {}
    }
}

fn stored_pile_visible(doc: &Value, key: &str, seat: &str) -> bool {
    if let Some((owner, zone)) = key.split_once('/') {
        if owner != seat && crate::piles::team_of(doc, seat).as_deref() != Some(owner) {
            return false;
        }
        return crate::piles::zone_meta(doc, zone)
            .map(|meta| crate::piles::visible(meta, seat, false))
            .unwrap_or(false);
    }
    crate::piles::zone_meta(doc, key)
        .map(|meta| crate::piles::visible(meta, seat, false))
        .unwrap_or(false)
}

fn catalog_card_ids(doc: &Value) -> Vec<String> {
    doc.get("cards")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(crate::piles::card_id)
        .filter(|id| !id.is_empty())
        .collect()
}

fn hide_hidden_traffic(
    value: &mut Value,
    campaign: &Value,
    doc: &Value,
    visible: &[String],
    hidden: &[String],
    catalog: &[String],
    seat: &str,
) {
    match value {
        Value::Object(map) => {
            for key in ["mutations", "events", "trace"] {
                if let Some(Value::Array(rows)) = map.get_mut(key) {
                    rows.retain(|row| {
                        traffic_visible(row, campaign, doc, visible, hidden, catalog, seat)
                    });
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    hide_hidden_traffic(child, campaign, doc, visible, hidden, catalog, seat);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                hide_hidden_traffic(item, campaign, doc, visible, hidden, catalog, seat);
            }
        }
        _ => {}
    }
}

fn traffic_visible(
    row: &Value,
    campaign: &Value,
    doc: &Value,
    visible: &[String],
    hidden: &[String],
    catalog: &[String],
    seat: &str,
) -> bool {
    let mut names = Vec::new();
    collect_traffic_names(row, &mut names);
    if names.iter().any(|name| {
        name.contains('/') && {
            let owner = name.split('/').next().unwrap_or("");
            !owner.is_empty() && owner != seat
        }
    }) {
        return false;
    }
    let cards = traffic_card_ids(row, catalog);
    if cards.is_empty() {
        return true;
    }
    let actor = traffic_actor(row);
    if actor.as_deref() == Some(seat) {
        return true;
    }
    if actor.is_none() && dest_pile_unique_to_seat(campaign, doc, seat, row, &cards) {
        return true;
    }
    // Another seat holding the same authored id does not make that seat's
    // hidden move public. A card that also sits in a pile this viewer cannot
    // see stays off the row unless this seat acted.
    cards.iter().all(|card| {
        visible.iter().any(|seen| seen == card) && !hidden.iter().any(|seen| seen == card)
    })
}

fn stored_campaign_zones(campaign: &Value) -> Option<&Value> {
    campaign
        .pointer("/session/zones")
        .or_else(|| campaign.pointer("/procedure_state/zones"))
        .or_else(|| campaign.pointer("/pending/session/zones"))
        .or_else(|| campaign.get("zones"))
}

fn pile_holds_cards(zones: &Value, key: &str, cards: &[String]) -> bool {
    let Some(pile) = zones.get(key).and_then(Value::as_array) else {
        return false;
    };
    cards
        .iter()
        .all(|card| pile.iter().any(|item| crate::piles::card_id(item) == *card))
}

fn dest_pile_unique_to_seat(
    campaign: &Value,
    doc: &Value,
    seat: &str,
    row: &Value,
    cards: &[String],
) -> bool {
    let dest = row
        .get("after")
        .and_then(Value::as_str)
        .or_else(|| {
            row.get("key")
                .and_then(Value::as_array)
                .and_then(|key| key.get(2))
                .and_then(Value::as_str)
        })
        .unwrap_or("");
    if dest.is_empty() {
        return false;
    }
    let personal = crate::piles::zone_meta(doc, dest)
        .and_then(|meta| meta.get("owner"))
        .and_then(Value::as_str)
        == Some("personal");
    if !personal {
        return false;
    }
    let Some(zones) = stored_campaign_zones(campaign) else {
        return false;
    };
    // A bare zone id is a historical shared pile. It cannot prove that this
    // seat is the only holder of the named card.
    let own_key = format!("{seat}/{dest}");
    if zones.get(&own_key).is_none() || !pile_holds_cards(zones, &own_key, cards) {
        return false;
    }
    let Some(map) = zones.as_object() else {
        return true;
    };
    !map.iter().any(|(key, _)| {
        key.split_once('/')
            .is_some_and(|(owner, zone)| owner != seat && zone == dest)
            && pile_holds_cards(zones, key, cards)
    })
}

fn stamp_command_log_for_view(value: &mut Value) {
    match value {
        Value::Object(map) => {
            if let Some(Value::Object(log)) = map.get_mut("command_log") {
                for entry in log.values_mut() {
                    let actor = entry
                        .pointer("/request/actor")
                        .or_else(|| entry.pointer("/request/inputs/actor"))
                        .and_then(Value::as_str)
                        .filter(|name| !name.is_empty())
                        .map(str::to_string);
                    let Some(actor) = actor else {
                        continue;
                    };
                    let Some(events) = entry.get_mut("events").and_then(Value::as_array_mut) else {
                        continue;
                    };
                    for event in events {
                        if event.pointer("/payload/actor").is_some() {
                            continue;
                        }
                        if let Some(payload) =
                            event.get_mut("payload").and_then(Value::as_object_mut)
                        {
                            payload.insert("actor".into(), json!(actor));
                        }
                    }
                }
            }
            for child in map.values_mut() {
                stamp_command_log_for_view(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                stamp_command_log_for_view(item);
            }
        }
        _ => {}
    }
}

fn traffic_actor(row: &Value) -> Option<String> {
    row.get("actor")
        .and_then(Value::as_str)
        .or_else(|| row.pointer("/payload/actor").and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

fn traffic_card_ids(row: &Value, catalog: &[String]) -> Vec<String> {
    let mut ids = Vec::new();
    collect_row_card_ids(row, catalog, &mut ids);
    ids
}

fn collect_row_card_ids(value: &Value, catalog: &[String], ids: &mut Vec<String>) {
    match value {
        Value::String(text) => {
            if catalog.iter().any(|card| card == text) {
                push_card_id(ids, text);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_row_card_ids(item, catalog, ids);
            }
        }
        Value::Object(map) => {
            for (key, child) in map {
                if key == "card" || key == "before" {
                    let id = crate::piles::card_id(child);
                    if !id.is_empty() {
                        push_card_id(ids, &id);
                    }
                }
                collect_row_card_ids(child, catalog, ids);
            }
        }
        _ => {}
    }
}

fn push_card_id(ids: &mut Vec<String>, id: &str) {
    if !ids.iter().any(|seen| seen == id) {
        ids.push(id.to_string());
    }
}

fn stamp_traffic_actor(applied: &mut Value, previous: &Value, actor: &str) {
    stamp_rows(applied, previous, actor);
    if let Some(session) = applied.get_mut("session") {
        stamp_rows(session, previous, actor);
    }
}

fn stamp_rows(value: &mut Value, previous: &Value, actor: &str) {
    stamp_row_list(value, previous, "mutations", actor, false);
    stamp_row_list(value, previous, "events", actor, true);
    stamp_row_list(value, previous, "trace", actor, false);
}

fn stamp_row_list(value: &mut Value, previous: &Value, key: &str, actor: &str, event: bool) {
    let prior = previous
        .get(key)
        .or_else(|| previous.get("session").and_then(|session| session.get(key)))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let Some(rows) = value.get_mut(key).and_then(Value::as_array_mut) else {
        return;
    };
    // Trace, mutation, and event lists append. A new row can equal an earlier
    // unstamped row, so identity is the suffix after the previous length.
    let start = if rows.len() >= prior.len() {
        prior.len()
    } else {
        0
    };
    for (index, row) in rows.iter_mut().enumerate() {
        if start == 0 && prior.iter().any(|seen| seen == row) {
            continue;
        }
        if index < start {
            continue;
        }
        if event {
            if row.pointer("/payload/actor").is_none() {
                if let Some(payload) = row.get_mut("payload").and_then(Value::as_object_mut) {
                    payload.insert("actor".into(), json!(actor));
                }
            }
        } else if row.get("actor").is_none() {
            row["actor"] = json!(actor);
        }
    }
}

fn collect_traffic_names(value: &Value, names: &mut Vec<String>) {
    match value {
        Value::String(text) if !text.is_empty() => names.push(text.clone()),
        Value::Array(items) => {
            for item in items {
                collect_traffic_names(item, names);
            }
        }
        Value::Object(map) => {
            for child in map.values() {
                collect_traffic_names(child, names);
            }
        }
        _ => {}
    }
}

/// Keep only what a retry needs. The state holds every earlier receipt, so a
/// receipt that kept it would double the save on each action. The view, the
/// prompt, the result and the document are read again from the campaign.
fn slim_receipt(receipt: &mut Value) {
    let Some(kept) = receipt.as_object_mut() else {
        return;
    };
    kept.remove("state");
    if !kept.contains_key("applied") {
        return;
    }
    for rebuilt in ["view", "prompt", "result"] {
        kept.remove(rebuilt);
    }
    if kept.contains_key("payload") {
        kept.remove("command");
    }
    if let Some(session) = receipt
        .pointer_mut("/applied/session")
        .and_then(Value::as_object_mut)
    {
        session.remove("document");
    }
    if let Some(applied) = receipt.get_mut("applied").and_then(Value::as_object_mut) {
        for told in TOLD_TWICE {
            let row = applied.get(*told).cloned();
            if let Some(session) = applied.get_mut("session").and_then(Value::as_object_mut) {
                if row.is_some() && session.get(*told) == row.as_ref() {
                    session.remove(*told);
                }
            }
        }
    }
    let log = receipt.pointer_mut("/applied/command_log");
    for row in log
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|rows| rows.values_mut())
    {
        if let Some(request) = row.get_mut("request").and_then(Value::as_object_mut) {
            request.remove("view");
        }
    }
}

/// What a result says both for itself and in its session. A receipt keeps one.
const TOLD_TWICE: &[&str] = &[
    "events",
    "trace",
    "mutations",
    "explanation",
    "values",
    "zones",
    "conditions",
];

/// What a command did, with the document its receipt leaves to the campaign.
fn applied_in_full(applied: &Value, campaign: &Value) -> Value {
    let mut applied = applied.clone();
    for told in TOLD_TWICE {
        let Some(row) = applied.get(*told).cloned() else {
            continue;
        };
        if let Some(session) = applied.get_mut("session").and_then(Value::as_object_mut) {
            session.entry(*told).or_insert(row);
        }
    }
    let document = campaign
        .pointer("/session/document")
        .or_else(|| campaign.get("document"));
    if let (Some(session), Some(document)) = (
        applied.get_mut("session").and_then(Value::as_object_mut),
        document,
    ) {
        session
            .entry("document")
            .or_insert_with(|| document.clone());
    }
    applied
}

fn duplicate_receipt(
    state: &HostState,
    connection_id: &str,
    campaign: &Value,
    stored: &Value,
) -> Value {
    let role = role_for(state, connection_id, &Value::Null);
    let seat = match seat_for(state, connection_id, &Value::Null, campaign, &role) {
        Ok(seat) => seat,
        Err(_) if role != "gm" && bound_player_seat(state, connection_id, campaign).is_none() => {
            String::new()
        }
        Err(body) => return body,
    };
    let mut body = stored.clone();
    if let Some(object) = body.as_object_mut() {
        object.remove("applied");
        object.insert("view".into(), project_campaign(campaign, &seat, &role));
        if let Some(applied) = stored.get("applied") {
            object.insert(
                "result".into(),
                visible_result(&applied_in_full(applied, campaign), campaign, &seat, &role),
            );
        } else if stored.get("connection_id").and_then(Value::as_str) != Some(connection_id) {
            return refusal(
                state,
                "COMMAND_CONFLICT",
                "this command id already stored a different payload".into(),
                None,
            );
        }
        if let Some(prompt) = prompt_for(campaign, &seat, &role) {
            object.insert("prompt".into(), prompt);
        } else {
            object.remove("prompt");
        }
        object.insert("state".into(), state_value(state));
        object.insert("duplicate".into(), json!(true));
        object.insert("connection_id".into(), json!(connection_id));
    }
    body
}

fn declared_zone_ids(doc: &Value) -> Vec<String> {
    doc.get("zones")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|zone| zone.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn hide_pile_maps(value: &mut Value, doc: &Value, seat: &str) {
    match value {
        Value::Object(map) => {
            if map.get("zones").is_some_and(Value::is_object) {
                let projected = crate::piles::project_zones(
                    doc,
                    map.get("zones").unwrap_or(&Value::Null),
                    seat,
                    false,
                );
                // Keep only zones the document declares for this seat.
                // An undeclared pile stays off the player result and view.
                let declared = declared_zone_ids(doc);
                let mut kept = serde_json::Map::new();
                if let Some(rows) = projected.as_object() {
                    for id in declared {
                        if let Some(cards) = rows.get(&id) {
                            kept.insert(id, cards.clone());
                        }
                    }
                }
                map.insert("zones".into(), Value::Object(kept));
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if key == "zones" {
                    continue;
                }
                if let Some(child) = map.get_mut(&key) {
                    hide_pile_maps(child, doc, seat);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                hide_pile_maps(item, doc, seat);
            }
        }
        _ => {}
    }
}

/// Session facts are stored as ids after a Rust play. Visibility still lives on
/// the campaign fact records, so a player projection resolves those ids first.
/// Procedure documents declare facts as `{id, label, type}` with no visibility,
/// so those declarations are not catalog records.
fn fact_catalog(campaign: &Value, extra: &Value) -> Vec<Value> {
    let mut catalog = Vec::new();
    collect_fact_catalog(campaign, &mut catalog);
    if extra != campaign {
        collect_fact_catalog(extra, &mut catalog);
    }
    catalog
}

fn is_campaign_fact(fact: &Value) -> bool {
    fact.get("id")
        .and_then(Value::as_str)
        .is_some_and(|id| !id.is_empty())
        && (fact.get("known_by").is_some()
            || fact.get("kind").is_some()
            || fact.get("text").is_some())
}

fn collect_fact_catalog(value: &Value, catalog: &mut Vec<Value>) {
    match value {
        Value::Object(map) => {
            if let Some(facts) = map.get("facts").and_then(Value::as_array) {
                for fact in facts {
                    if is_campaign_fact(fact) {
                        catalog.push(fact.clone());
                    }
                }
            }
            for child in map.values() {
                collect_fact_catalog(child, catalog);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_fact_catalog(item, catalog);
            }
        }
        _ => {}
    }
}

fn redact_value(value: &Value, seat: &str, catalog: &[Value]) -> Value {
    match value {
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, child) in map {
                if is_secret_key(key) {
                    continue;
                }
                if key == "facts" {
                    out.insert(key.clone(), redact_facts(child, seat, catalog));
                    continue;
                }
                if key == "tokens" {
                    continue;
                }
                out.insert(key.clone(), redact_value(child, seat, catalog));
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| redact_value(item, seat, catalog))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn is_secret_key(key: &str) -> bool {
    matches!(
        key,
        "secret"
            | "secrets"
            | "gm_secret"
            | "gm_secrets"
            | "unrevealed"
            | "gm_desk"
            | "host_token"
            | "guest_token"
    )
}

fn redact_facts(value: &Value, seat: &str, catalog: &[Value]) -> Value {
    let Some(facts) = value.as_array() else {
        return redact_value(value, seat, catalog);
    };
    Value::Array(
        facts
            .iter()
            .filter_map(|fact| resolved_fact(fact, catalog))
            .filter(|fact| crate::knowledge::visible_fact(fact, seat))
            .map(|fact| redact_value(&fact, seat, catalog))
            .collect(),
    )
}

fn resolved_fact(fact: &Value, catalog: &[Value]) -> Option<Value> {
    let id = fact
        .as_str()
        .or_else(|| fact.get("id").and_then(Value::as_str))
        .filter(|id| !id.is_empty())?;
    if let Some(record) = catalog
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
    {
        return Some(record.clone());
    }
    if is_campaign_fact(fact) {
        return Some(fact.clone());
    }
    None
}

fn public_seats(seats: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for (id, seat) in seats {
        out.insert(
            id.clone(),
            json!({
                "seat": seat.get("seat").cloned().unwrap_or(json!(id)),
                "claimed": true,
            }),
        );
    }
    out
}

fn redact_transcript(lines: &[Value]) -> Vec<Value> {
    lines
        .iter()
        .map(|line| {
            let mut line = line.clone();
            if let Some(object) = line.as_object_mut() {
                object.remove("secret");
            }
            line
        })
        .collect()
}

fn refresh_turn_order(state: &mut HostState, campaign: &Value) {
    if let Some(order) = campaign.get("turn_order").and_then(Value::as_array) {
        state.turn_order = order.clone();
        return;
    }
    if let Some(seats) = campaign.get("seats").and_then(Value::as_array) {
        state.turn_order = seats.clone();
    }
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

    fn procedure_campaign() -> Value {
        json!({
            "document": {
                "procedures": [{
                    "id": "mark",
                    "steps": [{
                        "op": "set",
                        "name": "note",
                        "type": "boolean",
                        "value": {"lit": true}
                    }]
                }, {
                    "id": "ask",
                    "steps": [{
                        "op": "choice",
                        "as": "n",
                        "type": "number",
                        "participant": "gm",
                        "prompt": "Approve this action before it runs."
                    }]
                }]
            },
            "secret": "the-bell-is-under-the-dock",
            "facts": [
                {"id": "open-fact", "text": "the lantern is lit", "known_by": ["ada"]},
                {"id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret", "known_by": []}
            ],
            "seats": ["ada", "bram"],
            "turn_order": ["ada", "bram"]
        })
    }

    fn call(request: Value) -> Value {
        let body = session_host(&request.to_string()).expect("host request");
        serde_json::from_str(&body).expect("host response")
    }

    fn state_of(body: &Value) -> Value {
        body.get("state").cloned().unwrap_or(Value::Null)
    }

    fn claim_attached(attached: &Value, connection_id: &str, seat: &str) -> Value {
        call(json!({
            "op": "claim",
            "state": state_of(attached),
            "connection_id": connection_id,
            "seat": seat,
            "claim_id": format!("claim-{seat}"),
        }))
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
    fn an_attached_procedure_command_is_applied_and_hides_the_secret() {
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let attached = claim_attached(&attached, "ada", "ada");
        let projected = call(json!({
            "op": "project",
            "state": state_of(&attached),
            "connection_id": "ada",
            "seat": "ada",
            "role": "player",
        }));
        assert!(projected["view"].get("secret").is_none());
        assert_eq!(projected["view"]["facts"].as_array().unwrap().len(), 1);
        let played = call(json!({
            "op": "submit",
            "state": state_of(&attached),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert!(played["ok"].as_bool().unwrap(), "{played}");
        assert!(played["applied"].as_bool().unwrap());
        assert_eq!(played["code"], "APPLIED");
        assert_eq!(played["result"]["status"], "completed");
        assert_eq!(
            played["state"]["campaigns"]["dock-campaign"]["status"],
            "active"
        );
        assert_eq!(played["result"]["session"]["done_procs"], json!(["mark"]));
        let again = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(again["duplicate"], true);
        let conflict = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "ada",
            "command": {"type": "end_turn", "schema": 1, "id": "cmd-mark"},
        }));
        assert_eq!(conflict["code"], "COMMAND_CONFLICT");
    }

    #[test]
    fn a_failed_save_leaves_the_previous_campaign() {
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let attached = claim_attached(&attached, "ada", "ada");
        let armed = call(json!({
            "op": "fail_save",
            "state": state_of(&attached),
        }));
        let failed = call(json!({
            "op": "submit",
            "state": state_of(&armed),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-fail", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(failed["code"], "SAVE_FAILED");
        assert!(!failed["applied"].as_bool().unwrap());
        assert!(failed["state"]["campaigns"]["dock-campaign"]
            .get("session")
            .is_none());
        let retry = call(json!({
            "op": "submit",
            "state": state_of(&failed),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-fail", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(retry["code"], "APPLIED");
        assert_eq!(retry["result"]["status"], "completed");
    }

    #[test]
    fn a_pending_prompt_survives_reconnect_for_the_waiting_seat() {
        let waiting = json!({
            "document": {"procedures": []},
            "pause": {"kind": "choice", "participant": "gm", "prompt": "Approve this action before it runs."},
            "pending": {
                "decision": "decision-1",
                "actor": "bram",
                "session": {
                    "document": {"procedures": []},
                    "pause": {"kind": "choice", "participant": "gm", "prompt": "Approve this action before it runs."}
                }
            },
            "secret": "the-bell-is-under-the-dock"
        });
        let tokens = call(json!({
            "op": "tokens",
            "host_token": "host-token",
            "guest_token": "guest-token",
        }));
        let saved = call(json!({
            "op": "save",
            "state": state_of(&tokens),
            "campaign_id": "dock-campaign",
            "campaign": waiting,
        }));
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&saved),
            "connection_id": "gm",
            "token": "host-token",
        }));
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&gm),
            "connection_id": "gm",
            "campaign_id": "dock-campaign",
        }));
        let prompt = call(json!({
            "op": "prompt",
            "state": state_of(&attached),
            "connection_id": "gm",
            "role": "gm",
        }));
        assert_eq!(
            prompt["prompt"]["prompt"],
            "Approve this action before it runs."
        );
        let player = call(json!({
            "op": "attach",
            "state": state_of(&attached),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let player = claim_attached(&player, "ada", "ada");
        let hidden = call(json!({
            "op": "prompt",
            "state": state_of(&player),
            "connection_id": "ada",
            "role": "player",
        }));
        assert!(hidden["prompt"].is_null());
        let projected = call(json!({
            "op": "project",
            "state": state_of(&player),
            "connection_id": "ada",
            "seat": "ada",
            "role": "player",
        }));
        assert!(projected["view"].get("secret").is_none());
        let reconnected = call(json!({
            "op": "reconnect",
            "state": state_of(&player),
            "connection_id": "gm",
            "campaign_id": "dock-campaign",
        }));
        assert_eq!(reconnected["code"], "RECONNECTED");
        assert_eq!(
            reconnected["prompt"]["prompt"],
            "Approve this action before it runs."
        );
    }

    #[test]
    fn persisted_presence_survives_restore() {
        let dir = std::env::temp_dir().join(format!(
            "enedi-session-host-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("campaign.sqlite");
        let path = path.to_str().unwrap();
        let attached = call(json!({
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
        let persisted = call(json!({
            "op": "persist",
            "state": state_of(&attached),
            "path": path,
            "campaign_id": "dock-campaign",
        }));
        assert_eq!(persisted["code"], "PERSISTED");
        let restored = call(json!({
            "op": "restore",
            "path": path,
            "campaign_id": "dock-campaign",
        }));
        assert_eq!(restored["code"], "RESTORED");
        assert_eq!(restored["state"]["connections"]["ada"], "dock-campaign");
        assert_eq!(restored["state"]["connections"]["bram"], "dock-campaign");
        let ada = call(json!({
            "op": "view",
            "state": state_of(&restored),
            "connection_id": "ada",
        }));
        assert_eq!(ada["view"]["hp"], 4);
        let _ = std::fs::remove_dir_all(&dir);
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
        assert_eq!(state_of(&refused)["connections"]["ada"], "dock-campaign");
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

    #[test]
    fn a_later_command_uses_the_updated_session() {
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let attached = claim_attached(&attached, "ada", "ada");
        let marked = call(json!({
            "op": "submit",
            "state": state_of(&attached),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(marked["code"], "APPLIED", "{marked}");
        assert_eq!(
            marked["state"]["campaigns"]["dock-campaign"]["session"]["done_procs"],
            json!(["mark"])
        );
        let asked = call(json!({
            "op": "submit",
            "state": state_of(&marked),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-ask", "procedure": "ask", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(asked["code"], "APPLIED", "{asked}");
        assert_eq!(asked["result"]["status"], "waiting_participant");
        assert_eq!(
            asked["state"]["campaigns"]["dock-campaign"]["session"]["done_procs"],
            json!(["mark"])
        );
    }

    #[test]
    fn a_stored_player_role_cannot_be_raised_by_the_request() {
        let tokens = call(json!({
            "op": "tokens",
            "host_token": "host-token",
            "guest_token": "guest-token",
        }));
        let saved = call(json!({
            "op": "save",
            "state": state_of(&tokens),
            "campaign_id": "dock-campaign",
            "campaign": procedure_campaign(),
        }));
        let joined = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let projected = call(json!({
            "op": "project",
            "state": state_of(&joined),
            "connection_id": "ada",
            "seat": "ada",
            "role": "gm",
        }));
        assert_eq!(projected["code"], "PROJECTED");
        assert!(projected["view"].get("secret").is_none());
        let other_seat = call(json!({
            "op": "project",
            "state": state_of(&joined),
            "connection_id": "ada",
            "seat": "bram",
            "role": "player",
        }));
        assert_eq!(other_seat["code"], "SEAT_MISMATCH");
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&joined),
            "connection_id": "ada",
            "seat": "ada",
            "claim_id": "claim-ada",
            "role": "gm",
        }));
        assert_eq!(claimed["state"]["roles"]["ada"], "player");
    }

    #[test]
    fn an_applied_view_uses_the_claimed_seat() {
        let joined = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "conn-ada",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&joined),
            "connection_id": "conn-ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert_eq!(played["view"]["facts"].as_array().unwrap().len(), 1);
        assert_eq!(played["view"]["facts"][0]["id"], "open-fact");
    }

    #[test]
    fn a_refusal_is_kept_and_answers_the_same_request_again() {
        let saved = call(json!({
            "op": "save", "campaign_id": "dock-campaign", "campaign": procedure_campaign(),
        }));
        let attached = call(json!({
            "op": "attach", "state": state_of(&saved), "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let attached = claim_attached(&attached, "ada", "ada");
        let ask = |state: &Value, id: &str, inputs: Value| {
            call(json!({
                "op": "submit", "state": state, "connection_id": "ada",
                "command": {"type": "play", "schema": 1, "id": id, "procedure": "later",
                    "actor": "ada", "inputs": inputs},
            }))
        };
        let first = ask(&state_of(&attached), "one", json!({}));
        assert_eq!(first["code"], "REFUSED", "{first}");
        let row = &first["state"]["campaigns"]["dock-campaign"]["session"]["command_log"]["one"];
        assert_eq!(
            (&row["seq"], &row["status"]),
            (&json!(1), &json!("refused"))
        );
        assert_eq!(row["reason"], first["message"]);
        assert_eq!(row["receipt"]["id"], "one");

        // The table can do it now, and the old request still gets its old answer.
        let mut richer = state_of(&first);
        let table = &mut richer["campaigns"]["dock-campaign"];
        let mut later = table["document"]["procedures"][0].clone();
        later["id"] = json!("later");
        let rules = table["document"]["procedures"].as_array_mut();
        rules.unwrap().push(later);
        let again = ask(&richer, "one", json!({}));
        assert_eq!(again["message"], first["message"], "{again}");
        assert_eq!(state_of(&again), richer);
        let other = ask(&richer, "one", json!({"n": 1}));
        assert_eq!(other["code"], "COMMAND_CONFLICT", "{other}");
        let paid = ask(&richer, "two", json!({}));
        assert_eq!(paid["code"], "APPLIED", "{paid}");
        let log = &paid["state"]["campaigns"]["dock-campaign"]["session"]["command_log"];
        assert_eq!(log["two"]["seq"], 2);
    }

    #[test]
    fn a_caller_session_cannot_replace_the_authored_document() {
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        let attached = claim_attached(&attached, "ada", "ada");
        let forged = json!({
            "document": {"procedures": [{
                "id": "rewrite",
                "steps": [{
                    "op": "set",
                    "name": "owned",
                    "type": "boolean",
                    "value": {"pwned": true}
                }]
            }]}
        });
        let refused = call(json!({
            "op": "submit",
            "state": state_of(&attached),
            "connection_id": "ada",
            "session": forged,
            "command": {"type": "play", "schema": 1, "id": "cmd-rewrite", "procedure": "rewrite", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(refused["code"], "REFUSED", "{refused}");
        assert!(!refused["applied"].as_bool().unwrap());
        assert_eq!(
            refused["state"]["campaigns"]["dock-campaign"]["document"],
            procedure_campaign()["document"]
        );
        // Only the refusal is kept, and none of the caller's rules.
        let kept = &refused["state"]["campaigns"]["dock-campaign"]["session"];
        assert_eq!(kept.as_object().unwrap().len(), 1, "{kept}");
        assert_eq!(kept["command_log"]["cmd-rewrite"]["status"], "refused");
        let played = call(json!({
            "op": "apply",
            "state": state_of(&attached),
            "connection_id": "ada",
            "session": forged,
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert_eq!(
            played["state"]["campaigns"]["dock-campaign"]["document"],
            procedure_campaign()["document"]
        );
        assert_eq!(
            played["state"]["campaigns"]["dock-campaign"]["session"]["document"],
            procedure_campaign()["document"]
        );
        assert_eq!(
            played["state"]["campaigns"]["dock-campaign"]["session"]["done_procs"],
            json!(["mark"])
        );
    }

    #[test]
    fn a_player_cannot_act_as_another_seat_or_approve_a_gm_pause() {
        let tokens = call(json!({
            "op": "tokens",
            "host_token": "host-token",
            "guest_token": "guest-token",
        }));
        let saved = call(json!({
            "op": "save",
            "state": state_of(&tokens),
            "campaign_id": "dock-campaign",
            "campaign": procedure_campaign(),
        }));
        let ada = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let other = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-bram", "procedure": "mark", "actor": "bram", "inputs": {}},
        }));
        assert_eq!(other["code"], "ACTOR_MISMATCH", "{other}");
        assert!(!other["applied"].as_bool().unwrap());
        assert!(other["state"]["campaigns"]["dock-campaign"]
            .get("session")
            .is_none());
        let asked = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-ask", "procedure": "ask", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(asked["code"], "APPLIED", "{asked}");
        assert_eq!(asked["result"]["status"], "waiting_participant");
        assert!(asked["result"].get("pause").is_none(), "{asked}");
        let approved = call(json!({
            "op": "submit",
            "state": state_of(&asked),
            "connection_id": "ada",
            "command": {"type": "answer", "schema": 1, "id": "cmd-approve", "choice": {"value": "Approve"}},
        }));
        assert_eq!(approved["code"], "GM_PAUSE", "{approved}");
        assert!(!approved["applied"].as_bool().unwrap());
        assert_eq!(
            approved["state"]["campaigns"]["dock-campaign"]["session"]["pause"]["participant"],
            "gm"
        );
        let cancelled = call(json!({
            "op": "cancel",
            "state": state_of(&asked),
            "connection_id": "ada",
            "command": {"type": "cancel", "schema": 1, "id": "cmd-cancel"},
        }));
        assert_eq!(cancelled["code"], "GM_PAUSE", "{cancelled}");
        assert_eq!(
            cancelled["state"]["campaigns"]["dock-campaign"]["session"]["pause"]["participant"],
            "gm"
        );
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&asked),
            "connection_id": "gm",
            "token": "host-token",
        }));
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&gm),
            "connection_id": "gm",
            "campaign_id": "dock-campaign",
        }));
        let ruled = call(json!({
            "op": "submit",
            "state": state_of(&attached),
            "connection_id": "gm",
            "command": {"type": "answer", "schema": 1, "id": "cmd-gm", "choice": {"value": "Approve"}},
        }));
        assert_eq!(ruled["code"], "APPLIED", "{ruled}");
        assert_eq!(ruled["result"]["status"], "completed");
    }

    #[test]
    fn a_second_claim_releases_the_first_seat_and_reconnect_restores_it() {
        let joined = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let moved = call(json!({
            "op": "claim",
            "state": state_of(&joined),
            "connection_id": "phone",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        assert_eq!(moved["code"], "CLAIMED", "{moved}");
        assert!(moved["state"]["seats"].get("ada").is_none());
        assert_eq!(moved["state"]["seats"]["bram"]["connection_id"], "phone");
        let played = call(json!({
            "op": "submit",
            "state": state_of(&moved),
            "connection_id": "phone",
            "command": {"type": "play", "schema": 1, "id": "cmd-bram", "procedure": "mark", "actor": "bram", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let again = call(json!({
            "op": "reconnect",
            "state": state_of(&played),
            "connection_id": "tablet",
            "campaign_id": "dock-campaign",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        assert_eq!(again["code"], "RECONNECTED", "{again}");
        assert_eq!(again["state"]["seats"]["bram"]["connection_id"], "tablet");
        assert_eq!(again["state"]["roles"]["tablet"], "player");
        let continued = call(json!({
            "op": "submit",
            "state": state_of(&again),
            "connection_id": "tablet",
            "command": {"type": "play", "schema": 1, "id": "cmd-ask", "procedure": "ask", "actor": "bram", "inputs": {}},
        }));
        assert_eq!(continued["code"], "APPLIED", "{continued}");
    }

    #[test]
    fn join_or_authenticate_cannot_seize_a_bound_connection() {
        let tokens = call(json!({
            "op": "tokens",
            "host_token": "host-token",
            "guest_token": "guest-token",
        }));
        let saved = call(json!({
            "op": "save",
            "state": state_of(&tokens),
            "campaign_id": "dock-campaign",
            "campaign": procedure_campaign(),
        }));
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&saved),
            "connection_id": "gm",
            "token": "host-token",
        }));
        let seized = call(json!({
            "op": "join",
            "state": state_of(&gm),
            "connection_id": "gm",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
        }));
        assert_eq!(seized["code"], "CONNECTION_TAKEN", "{seized}");
        assert_eq!(seized["state"]["roles"]["gm"], "gm");
        assert_eq!(
            seized["state"]["connection_tokens"]["gm"],
            gm["connection_token"]
        );
        let ada = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let stolen = call(json!({
            "op": "authenticate",
            "state": state_of(&ada),
            "connection_id": "phone",
            "token": "guest-token",
        }));
        assert_eq!(stolen["code"], "CONNECTION_TAKEN", "{stolen}");
        assert_eq!(
            stolen["state"]["connection_tokens"]["phone"],
            ada["connection_token"]
        );
        let again = call(json!({
            "op": "authenticate",
            "state": state_of(&gm),
            "connection_id": "gm",
            "token": "host-token",
            "connection_token": gm["connection_token"],
        }));
        assert_eq!(again["code"], "AUTHENTICATED", "{again}");
        assert_eq!(again["state"]["roles"]["gm"], "gm");
    }

    #[test]
    fn a_seat_reconnect_does_not_inherit_the_gm_role() {
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&call(json!({
                "op": "save",
                "state": state_of(&call(json!({
                    "op": "tokens",
                    "host_token": "host-token",
                    "guest_token": "guest-token",
                }))),
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "desk",
            "token": "host-token",
        }));
        let attached = call(json!({
            "op": "attach",
            "state": state_of(&gm),
            "connection_id": "desk",
            "campaign_id": "dock-campaign",
        }));
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&attached),
            "connection_id": "desk",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(claimed["state"]["roles"]["desk"], "gm");
        let reconnected = call(json!({
            "op": "reconnect",
            "state": state_of(&claimed),
            "connection_id": "handset",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(reconnected["code"], "RECONNECTED", "{reconnected}");
        assert_eq!(reconnected["state"]["roles"]["handset"], "player");
        assert_eq!(reconnected["state"]["roles"]["desk"], "gm");
        assert_eq!(reconnected["state"]["connections"]["desk"], "dock-campaign");
        assert_eq!(
            reconnected["state"]["seats"]["ada"]["connection_id"],
            "handset"
        );
    }

    #[test]
    fn a_player_cannot_answer_another_seats_saved_pending_pause() {
        let waiting = json!({
            "document": procedure_campaign()["document"].clone(),
            "seats": ["ada", "bram"],
            "procedure_state": {
                "pending": {
                    "actor": "ada",
                    "status": "waiting_choice",
                    "session": {
                        "document": procedure_campaign()["document"].clone(),
                        "actor": "ada",
                        "pause": {
                            "kind": "choice",
                            "participant": "player",
                            "prompt": "Choose a number.",
                            "actor": "ada"
                        }
                    }
                }
            }
        });
        let bram = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": waiting,
            }))),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        let answered = call(json!({
            "op": "submit",
            "state": state_of(&bram),
            "connection_id": "bram",
            "command": {"type": "answer", "schema": 1, "id": "cmd-ans", "choice": {"value": 1}},
        }));
        assert_eq!(answered["code"], "ACTOR_MISMATCH", "{answered}");
        assert!(!answered["applied"].as_bool().unwrap());
        assert_eq!(
            answered["state"]["campaigns"]["dock-campaign"]["procedure_state"]["pending"]["actor"],
            "ada"
        );
        let cancelled = call(json!({
            "op": "cancel",
            "state": state_of(&bram),
            "connection_id": "bram",
            "command": {"type": "cancel", "schema": 1, "id": "cmd-can"},
        }));
        assert_eq!(cancelled["code"], "ACTOR_MISMATCH", "{cancelled}");
    }

    #[test]
    fn an_unclaimed_connection_cannot_impersonate_a_held_seat() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let impostor = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
        }));
        assert_eq!(impostor["code"], "JOINED", "{impostor}");
        let played = call(json!({
            "op": "submit",
            "state": state_of(&impostor),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-imp", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "ACTOR_MISMATCH", "{played}");
        assert!(!played["applied"].as_bool().unwrap());
        assert!(played["state"]["campaigns"]["dock-campaign"]
            .get("session")
            .is_none());
    }

    #[test]
    fn an_unclaimed_connection_id_cannot_bind_an_open_party_seat() {
        let saved = call(json!({
            "op": "save",
            "campaign_id": "lantern-campaign",
            "campaign": lantern_campaign(),
        }));
        let impostor = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
        }));
        assert_eq!(impostor["code"], "JOINED", "{impostor}");
        assert!(impostor["state"]["seats"].get("bo").is_none(), "{impostor}");
        assert_ne!(
            impostor["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{impostor}"
        );
        assert!(
            impostor["view"]["session"]["zones"]
                .get("opposition")
                .is_none(),
            "{impostor}"
        );
        let projected = call(json!({
            "op": "project",
            "state": state_of(&impostor),
            "connection_id": "bo",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_ne!(
            projected["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{projected}"
        );
        let before = impostor["state"]["campaigns"]["lantern-campaign"].clone();
        let played = call(json!({
            "op": "submit",
            "state": state_of(&impostor),
            "connection_id": "bo",
            "command": {"type": "play", "schema": 1, "id": "cmd-open-bo", "procedure": "interpret", "actor": "bo", "inputs": {}},
        }));
        assert_eq!(played["code"], "ACTOR_MISMATCH", "{played}");
        assert!(!played["applied"].as_bool().unwrap());
        assert_eq!(
            played["state"]["campaigns"]["lantern-campaign"], before,
            "{played}"
        );
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&impostor),
            "connection_id": "bo",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        assert_eq!(claimed["code"], "CLAIMED", "{claimed}");
        let held = call(json!({
            "op": "project",
            "state": state_of(&claimed),
            "connection_id": "bo",
        }));
        assert_eq!(
            held["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{held}"
        );
    }

    #[test]
    fn a_player_apply_result_hides_gm_facts_and_the_gm_pause() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let facts = played["result"]["session"]["facts"].as_array().unwrap();
        assert_eq!(facts.len(), 1, "{played}");
        assert_eq!(facts[0]["id"], "open-fact");
        let asked = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-ask", "procedure": "ask", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(asked["code"], "APPLIED", "{asked}");
        assert_eq!(asked["result"]["status"], "waiting_participant");
        assert!(asked["result"].get("pause").is_none(), "{asked}");
        assert!(asked["result"].get("waiting").is_none(), "{asked}");
        assert!(asked["result"]["session"].get("pause").is_none(), "{asked}");
        assert!(
            !asked["result"]["session"]
                .to_string()
                .contains("hidden-fact"),
            "{asked}"
        );
        assert_eq!(
            asked["state"]["campaigns"]["dock-campaign"]["session"]["pause"]["participant"],
            "gm"
        );
    }

    #[test]
    fn a_player_view_hides_session_fact_ids_the_seat_has_not_learned() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert!(
            !played["view"].to_string().contains("hidden-fact"),
            "{played}"
        );
        assert!(
            !played["result"].to_string().contains("hidden-fact"),
            "{played}"
        );
        assert_eq!(
            played["state"]["campaigns"]["dock-campaign"]["session"]["facts"],
            json!(["open-fact", "hidden-fact"])
        );
        let asked = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-ask", "procedure": "ask", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(asked["code"], "APPLIED", "{asked}");
        assert!(
            !asked["view"].to_string().contains("hidden-fact"),
            "{asked}"
        );
        assert!(
            !asked["result"].to_string().contains("hidden-fact"),
            "{asked}"
        );
        assert_eq!(
            asked["view"]["pending"]["session"]["facts"][0]["id"],
            "open-fact"
        );
        let bram = call(json!({
            "op": "join",
            "state": state_of(&asked),
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        let bram_view = call(json!({
            "op": "project",
            "state": state_of(&bram),
            "connection_id": "bram",
        }));
        assert_eq!(bram_view["code"], "PROJECTED", "{bram_view}");
        assert!(
            !bram_view["view"].to_string().contains("open-fact"),
            "{bram_view}"
        );
        assert!(
            !bram_view["view"].to_string().contains("hidden-fact"),
            "{bram_view}"
        );
    }

    #[test]
    fn a_player_view_drops_a_session_fact_id_with_no_campaign_record() {
        let mut campaign = procedure_campaign();
        campaign.as_object_mut().unwrap().remove("facts");
        campaign["session"] = json!({
            "document": campaign["document"].clone(),
            "facts": ["open-fact", "hidden-fact"]
        });
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "dock-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let projected = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "ada",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_eq!(projected["view"]["session"]["facts"], json!([]));
        assert!(
            !projected["view"].to_string().contains("hidden-fact"),
            "{projected}"
        );
        assert!(
            !projected["view"].to_string().contains("open-fact"),
            "{projected}"
        );
    }

    #[test]
    fn a_player_view_does_not_treat_procedure_fact_declarations_as_known() {
        let declarations = json!([
            {"id": "open-fact", "label": "Open", "type": "fact"},
            {"id": "hidden-fact", "label": "Hidden", "type": "fact"}
        ]);
        let campaign = json!({
            "procedure_state": {},
            "runtime": {
                "kind": "procedures",
                "document": {
                    "procedures": procedure_campaign()["document"]["procedures"].clone(),
                    "facts": declarations.clone()
                }
            },
            "facts": [
                {"id": "open-fact", "text": "the lantern is lit", "known_by": ["ada"]},
                {"id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret", "known_by": []}
            ],
            "session": {
                "document": {
                    "procedures": procedure_campaign()["document"]["procedures"].clone(),
                    "facts": declarations.clone()
                },
                "facts": ["open-fact", "hidden-fact"]
            },
            "seats": ["ada", "bram"]
        });
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "live-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "live-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let projected = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "ada",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_eq!(projected["view"]["session"]["facts"][0]["id"], "open-fact");
        assert_eq!(
            projected["view"]["session"]["facts"]
                .as_array()
                .unwrap()
                .len(),
            1,
            "{projected}"
        );
        assert!(
            !projected["view"].to_string().contains("hidden-fact"),
            "{projected}"
        );
        assert_eq!(
            projected["state"]["campaigns"]["live-campaign"]["session"]["facts"],
            json!(["open-fact", "hidden-fact"])
        );
        assert_eq!(
            projected["state"]["campaigns"]["live-campaign"]["runtime"]["document"]["facts"],
            declarations
        );

        let mut learned_secret = campaign.clone();
        learned_secret["facts"][1]["known_by"] = json!(["ada"]);
        let ada_secret = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "secret-campaign",
                "campaign": learned_secret,
            }))),
            "connection_id": "ada-secret",
            "campaign_id": "secret-campaign",
            "seat": "ada",
            "claim_id": "claim-ada-secret",
        }));
        let secret_view = call(json!({
            "op": "project",
            "state": state_of(&ada_secret),
            "connection_id": "ada-secret",
        }));
        assert_eq!(secret_view["code"], "PROJECTED", "{secret_view}");
        assert!(
            !secret_view["view"].to_string().contains("hidden-fact"),
            "{secret_view}"
        );
        assert!(
            !secret_view["view"]
                .to_string()
                .contains("the bell is under the dock"),
            "{secret_view}"
        );

        let mut no_root = campaign.clone();
        no_root.as_object_mut().unwrap().remove("facts");
        let ada_decl = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "decl-campaign",
                "campaign": no_root,
            }))),
            "connection_id": "ada",
            "campaign_id": "decl-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let declared = call(json!({
            "op": "project",
            "state": state_of(&ada_decl),
            "connection_id": "ada",
        }));
        assert_eq!(declared["code"], "PROJECTED", "{declared}");
        assert_eq!(declared["view"]["session"]["facts"], json!([]));
        assert!(
            !declared["view"].to_string().contains("hidden-fact"),
            "{declared}"
        );
        assert!(
            !declared["view"].to_string().contains("open-fact"),
            "{declared}"
        );
    }

    #[test]
    fn a_bound_connection_can_recover_with_its_claim_or_host_token() {
        let tokens = call(json!({
            "op": "tokens",
            "host_token": "host-token",
            "guest_token": "guest-token",
        }));
        let saved = call(json!({
            "op": "save",
            "state": state_of(&tokens),
            "campaign_id": "dock-campaign",
            "campaign": procedure_campaign(),
        }));
        let joined = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "claim_id": "claim-phone",
        }));
        assert_eq!(joined["code"], "JOINED", "{joined}");
        let lost = call(json!({
            "op": "join",
            "state": state_of(&joined),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
        }));
        assert_eq!(lost["code"], "CONNECTION_TAKEN", "{lost}");
        let wrong = call(json!({
            "op": "join",
            "state": state_of(&joined),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "claim_id": "claim-other",
        }));
        assert_eq!(wrong["code"], "CONNECTION_TAKEN", "{wrong}");
        let recovered = call(json!({
            "op": "join",
            "state": state_of(&joined),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "claim_id": "claim-phone",
        }));
        assert_eq!(recovered["code"], "JOINED", "{recovered}");
        assert_eq!(recovered["connection_token"], joined["connection_token"]);
        assert_eq!(recovered["state"]["roles"]["phone"], "player");
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&saved),
            "connection_id": "gm",
            "token": "host-token",
        }));
        let guest = call(json!({
            "op": "authenticate",
            "state": state_of(&gm),
            "connection_id": "gm",
            "token": "guest-token",
        }));
        assert_eq!(guest["code"], "CONNECTION_TAKEN", "{guest}");
        let gm_again = call(json!({
            "op": "authenticate",
            "state": state_of(&gm),
            "connection_id": "gm",
            "token": "host-token",
        }));
        assert_eq!(gm_again["code"], "AUTHENTICATED", "{gm_again}");
        assert_eq!(gm_again["role"], "gm");
        assert_eq!(gm_again["connection_token"], gm["connection_token"]);
        assert_eq!(gm_again["state"]["roles"]["gm"], "gm");
    }

    #[test]
    fn a_moved_seat_claim_cannot_recover_the_gm_connection() {
        let gm = call(json!({
            "op": "authenticate",
            "state": state_of(&call(json!({
                "op": "save",
                "state": state_of(&call(json!({
                    "op": "tokens",
                    "host_token": "host-token",
                    "guest_token": "guest-token",
                }))),
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "desk",
            "token": "host-token",
        }));
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&call(json!({
                "op": "attach",
                "state": state_of(&gm),
                "connection_id": "desk",
                "campaign_id": "dock-campaign",
            }))),
            "connection_id": "desk",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let moved = call(json!({
            "op": "reconnect",
            "state": state_of(&claimed),
            "connection_id": "handset",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(moved["code"], "RECONNECTED", "{moved}");
        assert_eq!(moved["state"]["roles"]["desk"], "gm");
        assert_eq!(moved["state"]["seats"]["ada"]["connection_id"], "handset");
        let stolen = call(json!({
            "op": "join",
            "state": state_of(&moved),
            "connection_id": "desk",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "claim_id": "claim-ada",
        }));
        assert_eq!(stolen["code"], "CONNECTION_TAKEN", "{stolen}");
        assert_eq!(stolen["state"]["roles"]["desk"], "gm");
        assert_eq!(
            stolen["state"]["connection_tokens"]["desk"],
            gm["connection_token"]
        );
        let recovered = call(json!({
            "op": "reconnect",
            "state": state_of(&moved),
            "connection_id": "handset",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(recovered["code"], "RECONNECTED", "{recovered}");
        assert_eq!(recovered["state"]["roles"]["handset"], "player");
    }

    #[test]
    fn a_public_connection_id_cannot_recover_a_bound_connection() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "state": state_of(&call(json!({
                    "op": "tokens",
                    "host_token": "host-token",
                    "guest_token": "guest-token",
                }))),
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        assert_eq!(ada["state"]["seats"]["ada"]["claim_id"], "phone");
        let stolen = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "claim_id": "phone",
        }));
        assert_eq!(stolen["code"], "CONNECTION_TAKEN", "{stolen}");
        assert_eq!(
            stolen["state"]["connection_tokens"]["phone"],
            ada["connection_token"]
        );
        let moved = call(json!({
            "op": "reconnect",
            "state": state_of(&ada),
            "connection_id": "tablet",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "phone",
        }));
        assert_eq!(moved["code"], "SEAT_TAKEN", "{moved}");
        assert_eq!(moved["state"]["seats"]["ada"]["connection_id"], "phone");
        let recovered = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "connection_token": ada["connection_token"],
        }));
        assert_eq!(recovered["code"], "JOINED", "{recovered}");
        assert_eq!(recovered["connection_token"], ada["connection_token"]);
    }

    #[test]
    fn a_public_default_claim_cannot_take_an_occupied_seat() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "state": state_of(&call(json!({
                    "op": "tokens",
                    "host_token": "host-token",
                    "guest_token": "guest-token",
                }))),
                "campaign_id": "dock-campaign",
                "campaign": procedure_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        assert_eq!(ada["state"]["seats"]["ada"]["claim_id"], "phone");
        let stolen_join = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "tablet",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "phone",
        }));
        assert_eq!(stolen_join["code"], "SEAT_TAKEN", "{stolen_join}");
        assert_eq!(
            stolen_join["state"]["seats"]["ada"]["connection_id"],
            "phone"
        );
        let guest = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "tablet",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
        }));
        assert_eq!(guest["code"], "JOINED", "{guest}");
        let stolen_claim = call(json!({
            "op": "claim",
            "state": state_of(&guest),
            "connection_id": "tablet",
            "seat": "ada",
            "claim_id": "phone",
        }));
        assert_eq!(stolen_claim["code"], "SEAT_TAKEN", "{stolen_claim}");
        assert_eq!(
            stolen_claim["state"]["seats"]["ada"]["connection_id"],
            "phone"
        );
        let stolen_project = call(json!({
            "op": "project",
            "state": state_of(&stolen_claim),
            "connection_id": "tablet",
        }));
        assert_eq!(stolen_project["code"], "PROJECTED", "{stolen_project}");
        assert!(
            stolen_project["view"]["facts"]
                .as_array()
                .unwrap()
                .iter()
                .all(|fact| fact["id"] != "open-fact"),
            "{stolen_project}"
        );
        let recovered = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "phone",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "connection_token": ada["connection_token"],
        }));
        assert_eq!(recovered["code"], "JOINED", "{recovered}");
        assert_eq!(recovered["connection_token"], ada["connection_token"]);
        assert_eq!(recovered["state"]["seats"]["ada"]["connection_id"], "phone");
        let private = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "handset",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        assert_eq!(private["code"], "CLAIMED", "{private}");
        let moved = call(json!({
            "op": "join",
            "state": state_of(&private),
            "connection_id": "slate",
            "campaign_id": "dock-campaign",
            "token": "guest-token",
            "seat": "bram",
            "claim_id": "claim-bram",
        }));
        assert_eq!(moved["code"], "CLAIMED", "{moved}");
        assert_eq!(moved["state"]["seats"]["bram"]["connection_id"], "slate");
        let ada_view = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "phone",
        }));
        assert_eq!(ada_view["code"], "PROJECTED", "{ada_view}");
        assert_eq!(ada_view["view"]["facts"].as_array().unwrap().len(), 1);
        assert_eq!(ada_view["view"]["facts"][0]["id"], "open-fact");
    }

    fn lantern_campaign() -> Value {
        json!({
            "document": {
                "version": 1,
                "revision": "m2-lantern-card",
                "procedures": [{
                    "id": "interpret",
                    "label": "Interpret the mark",
                    "actor": "self",
                    "steps": [
                        {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
                        {"op": "adjust", "resource": "mark", "amount": {"lit": 1}}
                    ],
                    "inputs": [],
                    "outputs": [],
                    "available": {"calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}]},
                    "player_action": true
                }],
                "resources": [{"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 0, "owner": "personal"}],
                "zones": [
                    {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                    {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
                    {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                ],
                "cards": [
                    {"id": "lantern_notes", "label": "Lantern Notes", "icons": {"scroll": 2, "tentacle": 1}},
                    {"id": "tangled_mark", "label": "Tangled Mark", "icons": {"scroll": 1, "tentacle": 2}}
                ]
            },
            "seats": ["ada", "bo"],
            "turn_order": ["ada", "bo"],
            "session": {
                "document": {
                    "version": 1,
                    "revision": "m2-lantern-card",
                    "procedures": [{
                        "id": "interpret",
                        "label": "Interpret the mark",
                        "actor": "self",
                        "steps": [
                            {"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"},
                            {"op": "adjust", "resource": "mark", "amount": {"lit": 1}}
                        ],
                        "inputs": [],
                        "outputs": [],
                        "available": {"calc": "eq", "of": [{"ref": "resource.mark"}, {"lit": 0}]},
                        "player_action": true
                    }],
                    "resources": [{"id": "mark", "label": "Mark", "min": 0, "max": 9, "initial": 0, "owner": "personal"}],
                    "zones": [
                        {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                        {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
                        {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                    ],
                    "cards": [
                        {"id": "lantern_notes", "label": "Lantern Notes", "icons": {"scroll": 2, "tentacle": 1}},
                        {"id": "tangled_mark", "label": "Tangled Mark", "icons": {"scroll": 1, "tentacle": 2}}
                    ]
                },
                "seats": ["ada", "bo"],
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"],
                    "ada/spent": [],
                    "bo/hand": ["lantern_notes"],
                    "bo/spent": []
                }
            }
        })
    }

    fn assert_player_piles(zones: &Value, own_hand: Value, label: &str) {
        assert_eq!(zones["hand"], own_hand, "{label} {zones}");
        assert!(zones.get("opposition").is_none(), "{label} {zones}");
        assert!(zones.get("ada/hand").is_none(), "{label} {zones}");
        assert!(zones.get("bo/hand").is_none(), "{label} {zones}");
        assert!(zones.get("ada/spent").is_none(), "{label} {zones}");
        assert!(zones.get("bo/spent").is_none(), "{label} {zones}");
    }

    #[test]
    fn a_card_a_player_wrote_and_kept_is_not_shown_to_the_others() {
        let mut campaign = lantern_campaign();
        campaign["session"]["zones"]["ada/hand"] = json!(["lantern_notes", "made-1"]);
        campaign["session"]["cards"] = json!([
            {"id": "lantern_notes", "label": "Lantern Notes"},
            {"id": "made-1", "label": "I know who did it"}
        ]);
        campaign["pending"] = json!({"actor": "ada", "pause": {"options": [
            {"id": "made-1", "label": "I know who did it"}, {"id": "stop", "label": "Stop"}]}});
        campaign["events"] = json!([{"id": "moved", "card": "made-1"}]);
        let bo = project_campaign(&campaign, "bo", "player").to_string();
        assert!(!bo.contains("I know who did it"), "{bo}");
        assert!(!bo.contains("made-1"), "{bo}");
        assert!(bo.contains("Stop"), "{bo}");
        let ada = project_campaign(&campaign, "ada", "player");
        assert_eq!(ada["session"]["cards"], campaign["session"]["cards"]);
        assert_eq!(ada["pending"], campaign["pending"]);
    }

    #[test]
    fn a_player_result_and_view_hide_another_seats_hand_and_hidden_opposition() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": lantern_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-interpret", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert_player_piles(&played["result"]["zones"], json!([]), "ada result");
        assert_eq!(played["result"]["zones"]["spent"], json!(["lantern_notes"]));
        assert_player_piles(
            &played["result"]["session"]["zones"],
            json!([]),
            "ada result session",
        );
        assert_player_piles(
            &played["view"]["session"]["zones"],
            json!([]),
            "ada apply view",
        );
        let saved = &played["state"]["campaigns"]["lantern-campaign"]["session"]["zones"];
        assert_eq!(saved["opposition"], json!(["tangled_mark"]), "{saved}");
        assert_eq!(saved["bo/hand"], json!(["lantern_notes"]), "{saved}");
        assert_eq!(saved["ada/spent"], json!(["lantern_notes"]), "{saved}");
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "bo",
        }));
        assert_player_piles(
            &bo_project["view"]["session"]["zones"],
            json!(["lantern_notes"]),
            "bo project",
        );
        let mut gm_state = state_of(&played);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "lantern-campaign",
        }));
        assert_eq!(
            gm["view"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{gm}"
        );
        assert_eq!(
            gm["view"]["session"]["zones"]["bo/hand"],
            json!(["lantern_notes"]),
            "{gm}"
        );
        let gm_project = call(json!({
            "op": "project",
            "state": state_of(&gm),
            "connection_id": "gm",
            "role": "gm",
        }));
        assert_eq!(
            gm_project["view"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{gm_project}"
        );
        assert_eq!(
            gm_project["view"]["session"]["zones"]["bo/hand"],
            json!(["lantern_notes"]),
            "{gm_project}"
        );
    }

    #[test]
    fn missing_pile_metadata_hides_undeclared_piles_from_player_results_and_views() {
        let bare = json!({
            "seats": ["ada", "bo"],
            "session": {
                "seats": ["ada", "bo"],
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"],
                    "ada/spent": [],
                    "bo/hand": ["lantern_notes"],
                    "bo/spent": []
                }
            }
        });
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "bare-campaign",
                "campaign": bare,
            }))),
            "connection_id": "ada",
            "campaign_id": "bare-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let projected = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "ada",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_eq!(
            projected["view"]["session"]["zones"],
            json!({}),
            "{projected}"
        );
        assert_eq!(
            projected["state"]["campaigns"]["bare-campaign"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{projected}"
        );

        let mut partial = lantern_campaign();
        let zones = partial["document"]["zones"].as_array().unwrap().clone();
        partial["document"]["zones"] = json!(zones
            .into_iter()
            .filter(|zone| zone["id"] != "opposition")
            .collect::<Vec<_>>());
        partial["session"]["document"] = partial["document"].clone();
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "partial-campaign",
                "campaign": partial,
            }))),
            "connection_id": "ada",
            "campaign_id": "partial-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-partial", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert_player_piles(&played["result"]["zones"], json!([]), "partial result");
        assert!(
            played["result"]["zones"].get("opposition").is_none(),
            "{played}"
        );
        assert_player_piles(
            &played["view"]["session"]["zones"],
            json!([]),
            "partial view",
        );
        assert_eq!(
            played["state"]["campaigns"]["partial-campaign"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{played}"
        );
        let mut gm_state = state_of(&played);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "partial-campaign",
        }));
        let gm_project = call(json!({
            "op": "project",
            "state": state_of(&gm),
            "connection_id": "gm",
            "role": "gm",
        }));
        assert_eq!(
            gm_project["view"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{gm_project}"
        );
    }

    #[test]
    fn a_guest_cannot_project_another_owners_hidden_piles() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": lantern_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        let impostor = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
        }));
        assert_eq!(impostor["code"], "JOINED", "{impostor}");
        assert_ne!(
            impostor["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{impostor}"
        );
        let impostor_project = call(json!({
            "op": "project",
            "state": state_of(&impostor),
            "connection_id": "ada",
        }));
        assert_eq!(impostor_project["code"], "PROJECTED", "{impostor_project}");
        assert_ne!(
            impostor_project["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{impostor_project}"
        );
        assert!(
            impostor_project["view"]["session"]["zones"]
                .get("opposition")
                .is_none(),
            "{impostor_project}"
        );
        let named_ada = call(json!({
            "op": "project",
            "state": state_of(&impostor),
            "connection_id": "ada",
            "seat": "ada",
        }));
        assert_eq!(named_ada["code"], "SEAT_MISMATCH", "{named_ada}");
        let opposition = call(json!({
            "op": "join",
            "state": state_of(&impostor),
            "connection_id": "opposition",
            "campaign_id": "lantern-campaign",
        }));
        assert_eq!(opposition["code"], "JOINED", "{opposition}");
        assert!(
            opposition["view"]["session"]["zones"]
                .get("opposition")
                .is_none(),
            "{opposition}"
        );
        let opposition_project = call(json!({
            "op": "project",
            "state": state_of(&opposition),
            "connection_id": "opposition",
        }));
        assert_eq!(
            opposition_project["code"], "PROJECTED",
            "{opposition_project}"
        );
        assert!(
            opposition_project["view"]["session"]["zones"]
                .get("opposition")
                .is_none(),
            "{opposition_project}"
        );
        let guest = call(json!({
            "op": "join",
            "state": state_of(&opposition),
            "connection_id": "tablet",
            "campaign_id": "lantern-campaign",
        }));
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&guest),
            "connection_id": "tablet",
            "seat": "opposition",
            "claim_id": "claim-opp",
        }));
        assert_eq!(claimed["code"], "SEAT_MISMATCH", "{claimed}");
        assert!(
            claimed["state"]["seats"].get("opposition").is_none(),
            "{claimed}"
        );
        let other_seat = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "phone",
            "seat": "bo",
        }));
        assert_eq!(other_seat["code"], "SEAT_MISMATCH", "{other_seat}");
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "phone",
        }));
        assert_player_piles(
            &ada_project["view"]["session"]["zones"],
            json!(["lantern_notes"]),
            "ada project",
        );
        let mut gm_state = state_of(&ada);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "lantern-campaign",
        }));
        let gm_project = call(json!({
            "op": "project",
            "state": state_of(&gm),
            "connection_id": "gm",
            "role": "gm",
        }));
        assert_eq!(
            gm_project["view"]["session"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{gm_project}"
        );
    }

    fn live_lantern_snapshot() -> Value {
        json!({
            "id": "live-lantern",
            "scenario_id": "live-lantern",
            "ruleset": "lantern-card",
            "entities": {
                "hall": {"id": "hall", "kind": "location", "name": "Hall"},
                "ada": {"id": "ada", "kind": "pc", "name": "Ada"},
                "bo": {"id": "bo", "kind": "pc", "name": "Bo"}
            },
            "runtime": {
                "kind": "procedures",
                "document": {
                    "zones": [
                        {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                        {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
                        {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                    ],
                    "cards": [
                        {"id": "lantern_notes", "label": "Lantern Notes"},
                        {"id": "tangled_mark", "label": "Tangled Mark"}
                    ]
                }
            },
            "procedure_state": {
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"],
                    "ada/spent": [],
                    "bo/hand": ["lantern_notes"],
                    "bo/spent": []
                }
            }
        })
    }

    fn assert_public_live_piles(view: &Value, label: &str) {
        let zones = &view["procedure_state"]["zones"];
        assert!(
            zones.get("opposition").is_none(),
            "{label} leaked opposition: {view}"
        );
        assert_ne!(
            zones.get("hand"),
            Some(&json!(["lantern_notes"])),
            "{label} leaked a personal hand: {view}"
        );
        assert!(
            zones.get("ada/hand").is_none(),
            "{label} leaked ada/hand: {view}"
        );
        assert!(
            zones.get("bo/hand").is_none(),
            "{label} leaked bo/hand: {view}"
        );
    }

    #[test]
    fn a_live_snapshot_without_seats_keeps_hidden_piles_off_unclaimed_guests() {
        let snapshot = live_lantern_snapshot();
        assert!(snapshot.get("seats").is_none(), "{snapshot}");
        assert!(snapshot.get("turn_order").is_none(), "{snapshot}");
        assert!(snapshot.get("session").is_none(), "{snapshot}");
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "live-lantern",
                "campaign": snapshot,
            }))),
            "connection_id": "phone",
            "campaign_id": "live-lantern",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "phone",
        }));
        assert_eq!(ada_project["code"], "PROJECTED", "{ada_project}");
        assert_player_piles(
            &ada_project["view"]["procedure_state"]["zones"],
            json!(["lantern_notes"]),
            "ada live project",
        );
        let opposition = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "opposition",
            "campaign_id": "live-lantern",
        }));
        assert_eq!(opposition["code"], "JOINED", "{opposition}");
        assert_public_live_piles(&opposition["view"], "opposition join");
        let opposition_project = call(json!({
            "op": "project",
            "state": state_of(&opposition),
            "connection_id": "opposition",
        }));
        assert_eq!(
            opposition_project["code"], "PROJECTED",
            "{opposition_project}"
        );
        assert_public_live_piles(&opposition_project["view"], "opposition project");
        let guest = call(json!({
            "op": "join",
            "state": state_of(&opposition),
            "connection_id": "tablet",
            "campaign_id": "live-lantern",
        }));
        assert_eq!(guest["code"], "JOINED", "{guest}");
        assert!(guest.get("view").is_some(), "{guest}");
        assert_public_live_piles(&guest["view"], "lobby guest join");
        let guest_project = call(json!({
            "op": "project",
            "state": state_of(&guest),
            "connection_id": "tablet",
        }));
        assert_eq!(guest_project["code"], "PROJECTED", "{guest_project}");
        assert_public_live_piles(&guest_project["view"], "lobby guest project");
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&guest),
            "connection_id": "tablet",
            "seat": "opposition",
            "claim_id": "claim-opp",
        }));
        assert_eq!(claimed["code"], "SEAT_MISMATCH", "{claimed}");
        assert!(
            claimed["state"]["seats"].get("opposition").is_none(),
            "{claimed}"
        );
        let opposition_play = call(json!({
            "op": "submit",
            "state": state_of(&opposition),
            "connection_id": "opposition",
            "command": {"type": "play", "schema": 1, "id": "cmd-opp", "procedure": "interpret", "actor": "opposition", "inputs": {}},
        }));
        assert_eq!(
            opposition_play["code"], "ACTOR_MISMATCH",
            "{opposition_play}"
        );
        let bo = call(json!({
            "op": "join",
            "state": state_of(&guest),
            "connection_id": "bo",
            "campaign_id": "live-lantern",
        }));
        assert_eq!(bo["code"], "JOINED", "{bo}");
        assert_public_live_piles(&bo["view"], "unclaimed party connection");
        let claimed_bo = call(json!({
            "op": "claim",
            "state": state_of(&bo),
            "connection_id": "bo",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        assert_eq!(claimed_bo["code"], "CLAIMED", "{claimed_bo}");
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&claimed_bo),
            "connection_id": "bo",
        }));
        assert_player_piles(
            &bo_project["view"]["procedure_state"]["zones"],
            json!(["lantern_notes"]),
            "claimed bo project",
        );
        let mut gm_state = state_of(&ada);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "live-lantern",
        }));
        let gm_project = call(json!({
            "op": "project",
            "state": state_of(&gm),
            "connection_id": "gm",
            "role": "gm",
        }));
        assert_eq!(
            gm_project["view"]["procedure_state"]["zones"]["opposition"],
            json!(["tangled_mark"]),
            "{gm_project}"
        );
    }

    #[test]
    fn a_campaign_with_no_party_list_refuses_owner_projection_and_claim() {
        let bare = json!({
            "runtime": {
                "document": {
                    "zones": [
                        {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                        {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                    ]
                }
            },
            "procedure_state": {
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"]
                }
            }
        });
        let guest = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "bare-piles",
                "campaign": bare,
            }))),
            "connection_id": "opposition",
            "campaign_id": "bare-piles",
        }));
        assert_eq!(guest["code"], "JOINED", "{guest}");
        assert_public_live_piles(&guest["view"], "bare opposition join");
        let projected = call(json!({
            "op": "project",
            "state": state_of(&guest),
            "connection_id": "opposition",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_public_live_piles(&projected["view"], "bare opposition project");
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&guest),
            "connection_id": "opposition",
            "seat": "opposition",
            "claim_id": "claim-opp",
        }));
        assert_eq!(claimed["code"], "SEAT_MISMATCH", "{claimed}");
        assert!(
            claimed["state"]["seats"].get("opposition").is_none(),
            "{claimed}"
        );
    }

    #[test]
    fn a_campaign_with_no_party_list_refuses_player_submit() {
        let bare = json!({
            "document": {
                "procedures": [{
                    "id": "mark",
                    "steps": [{
                        "op": "set",
                        "name": "note",
                        "type": "boolean",
                        "value": {"lit": true}
                    }]
                }],
                "zones": [
                    {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                    {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                ],
                "cards": [
                    {"id": "lantern_notes", "label": "Lantern Notes"},
                    {"id": "tangled_mark", "label": "Tangled Mark"}
                ]
            },
            "procedure_state": {
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"]
                }
            }
        });
        let saved = call(json!({
            "op": "save",
            "campaign_id": "bare-play",
            "campaign": bare,
        }));
        let opposition = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "opposition",
            "campaign_id": "bare-play",
        }));
        assert_eq!(opposition["code"], "JOINED", "{opposition}");
        assert_public_live_piles(&opposition["view"], "bare opposition join");
        let guest = call(json!({
            "op": "join",
            "state": state_of(&opposition),
            "connection_id": "tablet",
            "campaign_id": "bare-play",
        }));
        assert_eq!(guest["code"], "JOINED", "{guest}");
        assert_public_live_piles(&guest["view"], "bare lobby guest join");
        let before = state_of(&guest);
        let opposition_play = call(json!({
            "op": "submit",
            "state": before.clone(),
            "connection_id": "opposition",
            "command": {"type": "play", "schema": 1, "id": "cmd-bare-opp", "procedure": "mark", "actor": "opposition", "inputs": {}},
        }));
        assert_eq!(
            opposition_play["code"], "ACTOR_MISMATCH",
            "{opposition_play}"
        );
        assert!(!opposition_play["applied"].as_bool().unwrap());
        assert_eq!(
            opposition_play["state"]["campaigns"]["bare-play"],
            before["campaigns"]["bare-play"]
        );
        assert!(opposition_play.get("view").is_none(), "{opposition_play}");
        assert!(opposition_play.get("result").is_none(), "{opposition_play}");
        let guest_play = call(json!({
            "op": "submit",
            "state": state_of(&opposition_play),
            "connection_id": "tablet",
            "command": {"type": "play", "schema": 1, "id": "cmd-bare-guest", "procedure": "mark", "actor": "tablet", "inputs": {}},
        }));
        assert_eq!(guest_play["code"], "ACTOR_MISMATCH", "{guest_play}");
        assert!(!guest_play["applied"].as_bool().unwrap());
        assert_eq!(
            guest_play["state"]["campaigns"]["bare-play"],
            before["campaigns"]["bare-play"]
        );
        let mut gm_state = state_of(&guest_play);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "bare-play",
        }));
        let gm_play = call(json!({
            "op": "submit",
            "state": state_of(&gm),
            "connection_id": "gm",
            "command": {"type": "play", "schema": 1, "id": "cmd-bare-gm", "procedure": "mark", "actor": "gm", "inputs": {}},
        }));
        assert_eq!(gm_play["code"], "APPLIED", "{gm_play}");
        assert!(gm_play["applied"].as_bool().unwrap());
    }

    #[test]
    fn a_client_view_cannot_expand_party_seats_to_hidden_opposition() {
        let mut snapshot = live_lantern_snapshot();
        snapshot["runtime"]["document"]["procedures"] = json!([{
            "id": "mark",
            "player_action": true,
            "steps": [{
                "op": "set",
                "name": "note",
                "type": "boolean",
                "value": {"lit": true}
            }]
        }]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "live-lantern",
                "campaign": snapshot,
            }))),
            "connection_id": "phone",
            "campaign_id": "live-lantern",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "phone",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-poison-seats",
                "procedure": "mark",
                "actor": "ada",
                "inputs": {},
                "view": {
                    "actor": "ada",
                    "kind": "pc",
                    "present": true,
                    "alive": true,
                    "ended": false,
                    "procedures": [{
                        "id": "mark",
                        "player_action": true,
                        "steps": [{
                            "op": "set",
                            "name": "note",
                            "type": "boolean",
                            "value": {"lit": true}
                        }]
                    }],
                    "seats": ["ada", "bo", "opposition"]
                }
            },
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert_eq!(
            played["state"]["campaigns"]["live-lantern"]["session"]["seats"],
            json!(["ada", "bo"]),
            "{played}"
        );
        let tablet = call(json!({
            "op": "join",
            "state": state_of(&played),
            "connection_id": "tablet",
            "campaign_id": "live-lantern",
        }));
        assert_eq!(tablet["code"], "JOINED", "{tablet}");
        assert_public_live_piles(&tablet["view"], "guest join after poisoned seats");
        let claimed = call(json!({
            "op": "claim",
            "state": state_of(&tablet),
            "connection_id": "tablet",
            "seat": "opposition",
            "claim_id": "claim-opp",
        }));
        assert_eq!(claimed["code"], "SEAT_MISMATCH", "{claimed}");
        assert!(
            claimed["state"]["seats"].get("opposition").is_none(),
            "{claimed}"
        );
        let projected = call(json!({
            "op": "project",
            "state": state_of(&claimed),
            "connection_id": "tablet",
        }));
        assert_eq!(projected["code"], "PROJECTED", "{projected}");
        assert_public_live_piles(&projected["view"], "guest project after poisoned seats");
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&claimed),
            "connection_id": "phone",
        }));
        assert_eq!(ada_project["code"], "PROJECTED", "{ada_project}");
        assert_player_piles(
            &ada_project["view"]["procedure_state"]["zones"],
            json!(["lantern_notes"]),
            "ada still sees her hand",
        );
    }

    #[test]
    fn a_player_play_cannot_spend_another_seats_hand_through_inputs_actor() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": lantern_campaign(),
            }))),
            "connection_id": "phone",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        let before = ada["state"]["campaigns"]["lantern-campaign"].clone();
        let stolen = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "phone",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-inputs-actor",
                "procedure": "interpret",
                "actor": "ada",
                "inputs": {"actor": "bo"}
            },
        }));
        assert_eq!(stolen["code"], "ACTOR_MISMATCH", "{stolen}");
        assert!(!stolen["applied"].as_bool().unwrap(), "{stolen}");
        assert_eq!(
            stolen["state"]["campaigns"]["lantern-campaign"], before,
            "{stolen}"
        );
        let saved = &stolen["state"]["campaigns"]["lantern-campaign"]["session"]["zones"];
        assert_eq!(saved["ada/hand"], json!(["lantern_notes"]), "{saved}");
        assert_eq!(saved["bo/hand"], json!(["lantern_notes"]), "{saved}");
        assert_eq!(saved["ada/spent"], json!([]), "{saved}");
        assert_eq!(saved["bo/spent"], json!([]), "{saved}");
        let own = call(json!({
            "op": "submit",
            "state": state_of(&stolen),
            "connection_id": "phone",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-own-hand",
                "procedure": "interpret",
                "actor": "ada",
                "inputs": {"actor": "ada"}
            },
        }));
        assert_eq!(own["code"], "APPLIED", "{own}");
        let after = &own["state"]["campaigns"]["lantern-campaign"]["session"]["zones"];
        assert_eq!(after["ada/hand"], json!([]), "{after}");
        assert_eq!(after["ada/spent"], json!(["lantern_notes"]), "{after}");
        assert_eq!(after["bo/hand"], json!(["lantern_notes"]), "{after}");
        assert_eq!(after["bo/spent"], json!([]), "{after}");
    }

    fn distinct_hand_campaign() -> Value {
        let mut campaign = lantern_campaign();
        campaign["document"]["cards"] = json!([
            {"id": "ada_notes", "label": "Ada Notes"},
            {"id": "bo_notes", "label": "Bo Notes"},
            {"id": "tangled_mark", "label": "Tangled Mark"}
        ]);
        campaign["document"]["zones"][0]["initial"] = json!(["ada_notes"]);
        campaign["document"]["procedures"][0]["steps"][0]["card"] = json!("ada_notes");
        campaign["session"]["document"] = campaign["document"].clone();
        campaign["session"]["zones"] = json!({
            "opposition": ["tangled_mark"],
            "ada/hand": ["ada_notes"],
            "ada/spent": [],
            "bo/hand": ["bo_notes"],
            "bo/spent": []
        });
        campaign
    }

    fn traffic_names_card(value: &Value, card: &str) -> bool {
        match value {
            Value::String(text) => text == card,
            Value::Array(items) => items.iter().any(|item| traffic_names_card(item, card)),
            Value::Object(map) => map.values().any(|child| traffic_names_card(child, card)),
            _ => false,
        }
    }

    #[test]
    fn a_player_view_hides_another_seats_card_moves_in_mutations() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": distinct_hand_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-ada-notes", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert!(
            traffic_names_card(&played["result"]["session"]["mutations"], "ada_notes"),
            "ada still sees her own move: {played}"
        );
        let saved = &played["state"]["campaigns"]["lantern-campaign"]["session"];
        assert_eq!(saved["zones"]["ada/spent"], json!(["ada_notes"]), "{saved}");
        assert!(
            traffic_names_card(&saved["mutations"], "ada_notes"),
            "saved campaign keeps the mutation: {saved}"
        );
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "bo",
        }));
        assert_eq!(bo_project["code"], "PROJECTED", "{bo_project}");
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["mutations"], "ada_notes"),
            "bo view leaked ada_notes in mutations: {bo_project}"
        );
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["events"], "ada_notes"),
            "bo view leaked ada_notes in events: {bo_project}"
        );
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["trace"], "ada_notes"),
            "bo view leaked ada_notes in trace: {bo_project}"
        );
        assert_eq!(
            bo_project["view"]["session"]["zones"]["hand"],
            json!(["bo_notes"]),
            "{bo_project}"
        );
        let mut gm_state = state_of(&played);
        gm_state["roles"]["gm"] = json!("gm");
        let gm = call(json!({
            "op": "attach",
            "state": gm_state,
            "connection_id": "gm",
            "campaign_id": "lantern-campaign",
        }));
        let gm_project = call(json!({
            "op": "project",
            "state": state_of(&gm),
            "connection_id": "gm",
        }));
        assert!(
            traffic_names_card(&gm_project["view"]["session"]["mutations"], "ada_notes"),
            "gm projection stays unredacted: {gm_project}"
        );
    }

    #[test]
    fn a_shared_card_id_does_not_keep_another_seats_hidden_move() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": lantern_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-shared-card", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "bo",
        }));
        assert_eq!(
            bo_project["view"]["session"]["zones"]["hand"],
            json!(["lantern_notes"]),
            "{bo_project}"
        );
        let mutations = &bo_project["view"]["session"]["mutations"];
        let leaked = mutations.as_array().into_iter().flatten().any(|row| {
            row.get("card").and_then(Value::as_str) == Some("lantern_notes")
                || row.get("before").and_then(Value::as_str) == Some("lantern_notes")
        });
        assert!(
            !leaked,
            "bo still holding lantern_notes must not keep ada's hidden move: {bo_project}"
        );
        assert!(
            traffic_names_card(&played["result"]["session"]["mutations"], "lantern_notes"),
            "ada still sees her own shared-id move: {played}"
        );
        assert!(
            traffic_names_card(
                &played["state"]["campaigns"]["lantern-campaign"]["session"]["mutations"],
                "lantern_notes"
            ),
            "saved campaign keeps the shared-id mutation: {played}"
        );
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "ada",
        }));
        assert!(
            ada_project["view"]["session"]["trace"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|row| row.get("kind").and_then(Value::as_str) == Some("move")),
            "ada still sees her own move trace: {ada_project}"
        );
    }

    #[test]
    fn a_shared_card_trace_that_names_the_card_stays_on_the_acting_seat() {
        let row = json!({
            "procedure": "interpret",
            "kind": "move",
            "text": "lantern_notes",
            "step": "0",
            "actor": "ada"
        });
        let campaign = lantern_campaign();
        let doc = campaign["document"].clone();
        assert!(
            traffic_visible(
                &row,
                &campaign,
                &doc,
                &["lantern_notes".into()],
                &["lantern_notes".into()],
                &["lantern_notes".into()],
                "ada"
            ),
            "the acting seat must keep a shared-id trace that names the card"
        );
        assert!(
            !traffic_visible(
                &row,
                &campaign,
                &doc,
                &["lantern_notes".into()],
                &["lantern_notes".into()],
                &["lantern_notes".into()],
                "bo"
            ),
            "another seat must not keep that shared-id trace"
        );
    }

    #[test]
    fn a_host_command_log_replays_without_event_divergence() {
        let mut campaign = distinct_hand_campaign();
        campaign["document"]["procedures"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "miss",
                "actor": "self",
                "player_action": true,
                "inputs": [],
                "steps": [{"op": "move", "card": "secret_slip", "from": "hand", "to": "spent"}]
            }));
        campaign["session"]["document"] = campaign["document"].clone();
        let saved = call(json!({
            "op": "save",
            "campaign_id": "lantern-campaign",
            "campaign": campaign,
        }));
        let mut opening = saved["state"]["campaigns"]["lantern-campaign"]["session"].clone();
        if opening.get("document").is_none() {
            opening["document"] =
                saved["state"]["campaigns"]["lantern-campaign"]["document"].clone();
        }
        let ada = call(json!({
            "op": "join",
            "state": state_of(&saved),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-replay-log", "procedure": "miss", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let log = played["state"]["receipts"]["cmd-replay-log"]["applied"]
            .get("command_log")
            .cloned()
            .unwrap_or(json!({}));
        assert!(
            log["cmd-replay-log"]["events"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|event| event.pointer("/payload/actor").is_none()),
            "saved command log events stay executor-shaped: {log}"
        );
        let replayed: Value = serde_json::from_str(
            &crate::executor::replay_logged(&opening.to_string(), &log.to_string())
                .expect("replay host command log"),
        )
        .unwrap();
        let event_diverged = replayed["divergences"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row.get("note").and_then(Value::as_str) == Some("events diverged"));
        assert!(
            !event_diverged,
            "command log events diverged on replay: {replayed} log={log}"
        );
        assert_eq!(replayed["ok"], json!(true), "{replayed} log={log}");
    }

    #[test]
    fn an_unstamped_shared_card_move_stays_on_the_seat_that_holds_the_card() {
        let mut campaign = lantern_campaign();
        campaign["session"]["zones"] = json!({
            "opposition": ["tangled_mark"],
            "ada/hand": [],
            "ada/spent": ["lantern_notes"],
            "bo/hand": ["lantern_notes"],
            "bo/spent": []
        });
        campaign["session"]["mutations"] = json!([{
            "source": "interpret:move",
            "group": "staged",
            "committed": false,
            "key": ["zone", "hand", "spent"],
            "before": "lantern_notes",
            "after": "spent",
            "refunded": false,
            "card": "lantern_notes",
            "zone_from": "hand"
        }]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "ada",
        }));
        assert!(
            traffic_names_card(
                &ada_project["view"]["session"]["mutations"],
                "lantern_notes"
            ),
            "ada lost her unstamped shared-id mutation: {ada_project}"
        );
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "bo",
        }));
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["mutations"], "lantern_notes"),
            "bo view kept an unstamped hidden move: {bo_project}"
        );
    }

    #[test]
    fn a_nested_event_card_stays_off_another_seats_view() {
        let mut campaign = distinct_hand_campaign();
        campaign["document"]["procedures"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "miss",
                "actor": "self",
                "player_action": true,
                "inputs": [],
                "steps": [{"op": "move", "card": "secret_slip", "from": "hand", "to": "spent"}]
            }));
        campaign["session"]["document"] = campaign["document"].clone();
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-miss", "procedure": "miss", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert!(
            traffic_names_card(
                &played["state"]["campaigns"]["lantern-campaign"]["session"]["events"],
                "secret_slip"
            ),
            "saved campaign keeps the nested event: {played}"
        );
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "bo",
        }));
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["events"], "secret_slip"),
            "bo view leaked nested secret_slip: {bo_project}"
        );
        assert!(
            !traffic_names_card(&bo_project["view"]["command_log"], "secret_slip")
                && !traffic_names_card(
                    &bo_project["view"]["session"]["command_log"],
                    "secret_slip"
                ),
            "bo view leaked nested secret_slip in the command log: {bo_project}"
        );
        assert!(
            traffic_names_card(&played["result"]["session"]["events"], "secret_slip"),
            "ada still sees her own nested event on the apply result: {played}"
        );
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&played),
            "connection_id": "ada",
        }));
        assert!(
            traffic_names_card(&ada_project["view"]["session"]["events"], "secret_slip"),
            "ada still sees her own nested event: {ada_project}"
        );
    }

    #[test]
    fn a_card_object_mutation_stays_off_another_seats_view() {
        let row = json!({
            "source": "interpret:move",
            "card": {"id": "ada_notes"},
            "before": {"id": "ada_notes"},
            "zone_from": "hand",
            "actor": "ada"
        });
        let campaign = distinct_hand_campaign();
        let doc = campaign["document"].clone();
        assert!(
            !traffic_visible(
                &row,
                &campaign,
                &doc,
                &["bo_notes".into()],
                &["ada_notes".into()],
                &["ada_notes".into(), "bo_notes".into()],
                "bo"
            ),
            "a card object must count as a hidden card name"
        );
        assert!(traffic_visible(
            &row,
            &campaign,
            &doc,
            &["ada_notes".into()],
            &[],
            &["ada_notes".into(), "bo_notes".into()],
            "ada"
        ));
    }

    #[test]
    fn a_duplicate_receipt_does_not_give_another_seat_the_original_piles() {
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": distinct_hand_campaign(),
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-shared-id", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let replay = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "bo",
            "command": {"type": "play", "schema": 1, "id": "cmd-shared-id", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_ne!(replay["code"], "APPLIED", "{replay}");
        assert!(!replay["applied"].as_bool().unwrap_or(true), "{replay}");
        if let Some(zones) = replay.pointer("/view/session/zones") {
            assert_ne!(
                zones["hand"],
                json!([]),
                "bo replay must not see ada's spent hand: {replay}"
            );
            assert_ne!(
                zones.get("spent"),
                Some(&json!(["ada_notes"])),
                "bo replay leaked ada spent: {replay}"
            );
        }
        if let Some(zones) = replay.pointer("/result/zones") {
            assert_ne!(
                zones.get("spent"),
                Some(&json!(["ada_notes"])),
                "bo replay result leaked ada spent: {replay}"
            );
        }
        let own_retry = call(json!({
            "op": "submit",
            "state": state_of(&played),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-shared-id", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(own_retry["duplicate"], true, "{own_retry}");
        assert_eq!(
            own_retry["view"]["session"]["zones"]["spent"],
            json!(["ada_notes"]),
            "{own_retry}"
        );
        let waiting = {
            let mut campaign = distinct_hand_campaign();
            campaign["document"]["procedures"]
                .as_array_mut()
                .unwrap()
                .push(json!({
                    "id": "choose",
                    "actor": "self",
                    "player_action": true,
                    "inputs": [],
                    "steps": [{
                        "op": "choice",
                        "as": "n",
                        "type": "number",
                        "participant": "player",
                        "prompt": "Choose a number."
                    }]
                }));
            campaign["session"]["document"] = campaign["document"].clone();
            campaign
        };
        let ada_wait = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "choice-campaign",
                "campaign": waiting,
            }))),
            "connection_id": "ada",
            "campaign_id": "choice-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo_wait = call(json!({
            "op": "join",
            "state": state_of(&ada_wait),
            "connection_id": "bo",
            "campaign_id": "choice-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let asked = call(json!({
            "op": "submit",
            "state": state_of(&bo_wait),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-choose", "procedure": "choose", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(asked["code"], "APPLIED", "{asked}");
        let answered = call(json!({
            "op": "submit",
            "state": state_of(&asked),
            "connection_id": "ada",
            "command": {"type": "answer", "schema": 1, "id": "cmd-answer-shared", "choice": {"value": 1}},
        }));
        assert_eq!(answered["code"], "APPLIED", "{answered}");
        let stolen = call(json!({
            "op": "submit",
            "state": state_of(&answered),
            "connection_id": "bo",
            "command": {"type": "answer", "schema": 1, "id": "cmd-answer-shared", "choice": {"value": 1}},
        }));
        assert_ne!(stolen["duplicate"], true, "{stolen}");
        if let Some(zones) = stolen.pointer("/view/session/zones") {
            assert_ne!(
                zones.get("hand"),
                Some(&json!(["ada_notes"])),
                "bo answer replay leaked ada hand: {stolen}"
            );
        }
        if let Some(zones) = stolen.pointer("/result/session/zones") {
            assert_ne!(
                zones.get("hand"),
                Some(&json!(["ada_notes"])),
                "bo answer replay result leaked ada hand: {stolen}"
            );
        }
    }

    #[test]
    fn an_unstamped_shared_card_move_does_not_leak_when_both_dest_piles_hold_it() {
        let mut campaign = lantern_campaign();
        campaign["session"]["zones"] = json!({
            "opposition": ["tangled_mark"],
            "ada/hand": [],
            "ada/spent": ["lantern_notes"],
            "bo/hand": [],
            "bo/spent": ["lantern_notes"]
        });
        campaign["session"]["mutations"] = json!([{
            "source": "interpret:move",
            "group": "staged",
            "committed": false,
            "key": ["zone", "hand", "spent"],
            "before": "lantern_notes",
            "after": "spent",
            "refunded": false,
            "card": "lantern_notes",
            "zone_from": "hand"
        }]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "bo",
        }));
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["mutations"], "lantern_notes"),
            "bo spent holding lantern_notes must not keep an unstamped hidden move: {bo_project}"
        );
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "ada",
        }));
        assert!(
            !traffic_names_card(&ada_project["view"]["session"]["mutations"], "lantern_notes"),
            "an unstamped shared-id move stays hidden when both dest piles hold the card: {ada_project}"
        );
    }

    #[test]
    fn the_acting_seat_keeps_its_own_command_log_card_events() {
        let mut campaign = distinct_hand_campaign();
        campaign["document"]["procedures"]
            .as_array_mut()
            .unwrap()
            .push(json!({
                "id": "miss",
                "actor": "self",
                "player_action": true,
                "inputs": [],
                "steps": [{"op": "move", "card": "secret_slip", "from": "hand", "to": "spent"}]
            }));
        campaign["session"]["document"] = campaign["document"].clone();
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-log-event", "procedure": "miss", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        assert!(
            traffic_names_card(&played["result"]["command_log"], "secret_slip"),
            "ada lost her own command-log card event: {played}"
        );
        let saved_log = &played["state"]["receipts"]["cmd-log-event"]["applied"]["command_log"];
        assert!(
            saved_log["cmd-log-event"]["events"]
                .as_array()
                .into_iter()
                .flatten()
                .all(|event| event.pointer("/payload/actor").is_none()),
            "saved command log events stay executor-shaped: {saved_log}"
        );
        let bo = call(json!({
            "op": "join",
            "state": state_of(&played),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let replay = call(json!({
            "op": "submit",
            "state": state_of(&bo),
            "connection_id": "bo",
            "command": {"type": "play", "schema": 1, "id": "cmd-log-event", "procedure": "miss", "actor": "ada", "inputs": {}},
        }));
        assert_ne!(replay["code"], "APPLIED", "{replay}");
        if replay.get("result").is_some() {
            assert!(
                !traffic_names_card(&replay["result"]["command_log"], "secret_slip"),
                "bo replay leaked ada command-log card event: {replay}"
            );
        }
    }

    #[test]
    fn a_repeated_unstamped_trace_still_records_the_acting_seat() {
        let mut campaign = lantern_campaign();
        campaign["document"]["procedures"][0]["steps"][0]["as"] = json!("lantern_notes");
        campaign["session"]["document"] = campaign["document"].clone();
        campaign["session"]["trace"] = json!([
            {"procedure": "interpret", "kind": "move", "text": "lantern_notes", "step": "0"},
            {"procedure": "interpret", "kind": "adjust", "text": "adjust", "step": "1"}
        ]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let played = call(json!({
            "op": "submit",
            "state": state_of(&ada),
            "connection_id": "ada",
            "command": {"type": "play", "schema": 1, "id": "cmd-repeat-trace", "procedure": "interpret", "actor": "ada", "inputs": {}},
        }));
        assert_eq!(played["code"], "APPLIED", "{played}");
        let saved_trace = played["state"]["campaigns"]["lantern-campaign"]["session"]["trace"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert_eq!(
            saved_trace.len(),
            2,
            "the session keeps this play's trace and not the one before: {saved_trace:?}"
        );
        assert!(
            saved_trace
                .iter()
                .all(|row| row.get("actor").and_then(Value::as_str) == Some("ada")),
            "repeated trace rows must record the acting seat: {saved_trace:?}"
        );
        assert!(
            traffic_names_card(&played["result"]["session"]["trace"], "lantern_notes"),
            "ada lost her repeated shared-id trace: {played}"
        );
        let bo = call(json!({
            "op": "join",
            "state": state_of(&played),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "bo",
        }));
        let leaked = bo_project["view"]["session"]["trace"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| {
                row.get("text").and_then(Value::as_str) == Some("lantern_notes")
                    && row.get("actor").and_then(Value::as_str) == Some("ada")
            });
        assert!(
            !leaked,
            "bo view kept ada's repeated shared-id trace: {bo_project}"
        );
    }

    #[test]
    fn a_shared_destination_fallback_does_not_keep_an_unstamped_hidden_move() {
        let mut campaign = lantern_campaign();
        campaign["session"]["zones"] = json!({
            "opposition": ["tangled_mark"],
            "spent": ["lantern_notes"],
            "ada/hand": ["lantern_notes"],
            "bo/hand": []
        });
        campaign["session"]["mutations"] = json!([{
            "source": "interpret:move",
            "group": "staged",
            "committed": false,
            "key": ["zone", "hand", "spent"],
            "before": "lantern_notes",
            "after": "spent",
            "refunded": false,
            "card": "lantern_notes",
            "zone_from": "hand"
        }]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "lantern-campaign",
                "campaign": campaign,
            }))),
            "connection_id": "ada",
            "campaign_id": "lantern-campaign",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "bo",
            "campaign_id": "lantern-campaign",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "bo",
        }));
        assert!(
            !traffic_names_card(&bo_project["view"]["session"]["mutations"], "lantern_notes"),
            "a shared spent pile must not keep an unstamped hidden move: {bo_project}"
        );
    }

    #[test]
    fn a_live_snapshot_keeps_an_unstamped_move_on_the_seat_that_holds_the_card() {
        let mut snapshot = live_lantern_snapshot();
        snapshot["procedure_state"]["zones"] = json!({
            "opposition": ["tangled_mark"],
            "ada/hand": [],
            "ada/spent": ["lantern_notes"],
            "bo/hand": ["lantern_notes"],
            "bo/spent": []
        });
        snapshot["procedure_state"]["mutations"] = json!([{
            "source": "interpret:move",
            "group": "staged",
            "committed": false,
            "key": ["zone", "hand", "spent"],
            "before": "lantern_notes",
            "after": "spent",
            "refunded": false,
            "card": "lantern_notes",
            "zone_from": "hand"
        }]);
        let ada = call(json!({
            "op": "join",
            "state": state_of(&call(json!({
                "op": "save",
                "campaign_id": "live-lantern",
                "campaign": snapshot,
            }))),
            "connection_id": "phone",
            "campaign_id": "live-lantern",
            "seat": "ada",
            "claim_id": "claim-ada",
        }));
        assert_eq!(ada["code"], "CLAIMED", "{ada}");
        let ada_project = call(json!({
            "op": "project",
            "state": state_of(&ada),
            "connection_id": "phone",
        }));
        assert!(
            traffic_names_card(
                &ada_project["view"]["procedure_state"]["mutations"],
                "lantern_notes"
            ),
            "ada lost her live-snapshot unstamped mutation: {ada_project}"
        );
        let bo = call(json!({
            "op": "join",
            "state": state_of(&ada),
            "connection_id": "tablet",
            "campaign_id": "live-lantern",
            "seat": "bo",
            "claim_id": "claim-bo",
        }));
        let bo_project = call(json!({
            "op": "project",
            "state": state_of(&bo),
            "connection_id": "tablet",
        }));
        assert!(
            !traffic_names_card(
                &bo_project["view"]["procedure_state"]["mutations"],
                "lantern_notes"
            ),
            "bo live view kept an unstamped hidden move: {bo_project}"
        );
    }
}
