//! Browser desk contract for the native table host.
//!
//! Join cookies, `/api/state`, seats, and procedure `/api/act` stay the
//! shapes the wasm desk already uses. A procedure GM desk keeps and reveals
//! facts on this host. A built-in game answers for itself. Secrets stay out of player payloads.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::asset_file;
use crate::desk_voice;
use crate::gm_desk;
use crate::gm_hand;
use crate::media;
use crate::native_host::{HttpMessage, Launch, Moment, NativeHost, STILL_ANSWERING};
use crate::offers::offers;
use crate::own_creation;
use crate::protocol::ProtocolHello;
use crate::rules_file;
use crate::scenario_edit;
use crate::scenario_file;
use crate::scenario_play;
use crate::scene_graph::SceneGraph;
use crate::seat_view;
use crate::table_ai::{self, Turn};
use crate::table_host::{cookie_token, stream_event};

const CONN_COOKIE: &str = "enedi_conn";
const TOKEN_COOKIE: &str = "enedi_token";
const SEAT_COOKIE: &str = "dm_seat";
const CLAIM_COOKIE: &str = "dm_claim";
const GM_COOKIE: &str = "dm_gm";
/// The most one person may say at once.
const LONGEST_LINE: usize = 4000;
const STOPPED: &str =
    "The GM was stopped, so nothing was narrated. Your line is saved. Send it again to ask again.";

pub struct DeskReply {
    pub status: u16,
    pub content_type: String,
    pub body: Vec<u8>,
    pub cookies: Vec<String>,
    pub extra: Vec<(String, String)>,
}

#[derive(Default)]
struct DeskSession {
    connection_id: String,
    connection_token: String,
    role: String,
    seat: String,
    claim_id: String,
    cookies: Vec<String>,
}

pub fn handle(host: &NativeHost, http: &HttpMessage) -> Option<DeskReply> {
    if let Some(reply) = static_file(http) {
        return Some(reply);
    }
    if http.path == "/healthz" {
        return Some(json_reply(200, json!({"ok": true}), Vec::new()));
    }
    if http.method.eq_ignore_ascii_case("GET") {
        for (prefix, media) in [("/audio/", &LOOPS), ("/portrait/", &PORTRAITS)] {
            if let Some(name) = http.path.strip_prefix(prefix) {
                return Some(media_file(host, http, media, name));
            }
        }
    }
    if is_desk_page(http) {
        return Some(desk_page(host, http));
    }
    if http.path.starts_with("/api/") {
        return Some(api(host, http));
    }
    None
}

fn is_desk_page(http: &HttpMessage) -> bool {
    if !http.method.eq_ignore_ascii_case("GET") {
        return false;
    }
    let known =
        matches!(http.path.as_str(), "/join" | "/" | "/play" | "/console") || is_host_page(http);
    known && web_root().is_some()
}

/// The GM's desk, the library, the board and the rules.
fn is_host_page(http: &HttpMessage) -> bool {
    matches!(
        http.path.as_str(),
        "/gm" | "/app" | "/studio" | "/edit" | "/rules"
    )
}

fn desk_page(host: &NativeHost, http: &HttpMessage) -> DeskReply {
    let token = token_of(http);
    let gm_page = is_host_page(http);
    let role = token_role(host, token);
    if role.is_none() {
        return html(403, DENIED_PAGE, Vec::new());
    }
    if gm_page && role != Some("host") {
        return html(403, DENIED_PAGE, Vec::new());
    }
    let Some(root) = web_root() else {
        return html(404, "The player desk is not built.", Vec::new());
    };
    let Ok(body) = fs::read(root.join("index.html")) else {
        return html(404, "The player desk is not built.", Vec::new());
    };
    let mut cookies = Vec::new();
    if let Some(supplied) = query_value(&http.query, "k") {
        cookies.push(cookie_pair("dm_token", supplied));
        if gm_page {
            cookies.push(cookie_pair(GM_COOKIE, "1"));
        } else {
            cookies.push(clear_cookie(GM_COOKIE));
        }
    }
    DeskReply {
        status: 200,
        content_type: "text/html; charset=utf-8".into(),
        body,
        cookies,
        extra: Vec::new(),
    }
}

fn api(host: &NativeHost, http: &HttpMessage) -> DeskReply {
    match (
        http.method.to_ascii_uppercase().as_str(),
        http.path.as_str(),
    ) {
        ("GET", "/api/protocol") => json_reply(200, protocol_body(), Vec::new()),
        ("POST", "/api/platform") => {
            with_session(host, http, |session| platform_relay(session, http))
        }
        ("GET", "/api/library") => {
            with_session(host, http, |session| library_payload(host, session, http))
        }
        ("GET", "/api/gm/world") => with_session(host, http, |session| {
            if host.has_catalog() {
                catalog_reply(host, session, http)
            } else {
                gm_world(host, session, http)
            }
        }),
        ("GET", path) if path.starts_with("/api/studio/") => {
            with_session(host, http, |session| studio_read(session, http))
        }
        ("POST", path) if path.starts_with("/api/studio/") => {
            with_session(host, http, |session| studio_write(host, session, http))
        }
        ("GET" | "POST", "/api/scenario") => {
            with_session(host, http, |session| design_sheet(host, session, http))
        }
        ("POST", "/api/scenario/assist") => {
            with_session(host, http, |session| scenario_edits(host, session, http))
        }
        ("GET", "/api/state") => {
            with_session(host, http, |session| state_payload(host, session, http))
        }
        ("GET", "/api/seats") => {
            with_session(host, http, |session| seats_payload(host, session, http))
        }
        ("POST", "/api/seats/claim") => {
            with_session(host, http, |session| claim_seat(host, session, http))
        }
        ("POST", "/api/seats/release") => {
            with_session(host, http, |session| release_seat(host, session, http))
        }
        ("POST", "/api/gm/fail-save") => {
            with_session(host, http, |session| fail_next_save(host, session, http))
        }
        ("POST", "/api/act") => with_session(host, http, |session| {
            if host.has_catalog() {
                catalog_reply(host, session, http)
            } else {
                run_act(host, session, http)
            }
        }),
        ("POST", "/api/gm/act") => with_session(host, http, |session| {
            if host.has_catalog() {
                catalog_reply(host, session, http)
            } else {
                gm_act(host, session, http)
            }
        }),
        ("POST", "/api/turn") => with_session(host, http, |session| {
            if host.has_catalog() {
                catalog_reply(host, session, http)
            } else {
                run_turn(host, session, http)
            }
        }),
        ("POST", "/api/turn/stop") => with_session(host, http, |session| stop_turn(host, session)),
        ("POST", "/api/move" | "/api/examine" | "/api/take" | "/api/read" | "/api/talk") => {
            with_session(host, http, |session| {
                if host.has_catalog() {
                    catalog_reply(host, session, http)
                } else {
                    // The path names the action, so a body cannot ask for another.
                    let mut command = parse_body(http);
                    if let Some(object) = command.as_object_mut() {
                        object.remove("op");
                        object.remove("by");
                        object.insert("type".into(), json!(http.path.trim_start_matches("/api/")));
                    }
                    scenario_act(host, session, http, &command)
                }
            })
        }
        ("POST", "/api/journal/review") if !host.has_catalog() => {
            with_session(host, http, |session| {
                let body = parse_body(http);
                let command = json!({"type": "review_journal", "entry": body["id"],
                    "command_id": body["command_id"]});
                scenario_act(host, session, http, &command)
            })
        }
        ("POST", "/api/character/check") if !host.has_catalog() => {
            with_session(host, http, |session| check_character(host, session, http))
        }
        ("POST", "/api/character/choose") if !host.has_catalog() => {
            with_session(host, http, |session| {
                let body = parse_body(http);
                let command = json!({"type": "choose_character", "mode": body["mode"],
                    "premade": body["id"], "sheet": body["sheet"],
                    "command_id": body["command_id"]});
                scenario_act(host, session, http, &command)
            })
        }
        // Dictation needs no seat, so it opens no connection of its own.
        ("GET", "/api/voice") => match token_role(host, token_of(http)) {
            Some(_) => json_reply(200, desk_voice::status(), Vec::new()),
            None => not_joined(),
        },
        ("POST", "/api/transcribe") => match token_role(host, token_of(http)) {
            Some(role) => {
                let said = if query_value(&http.query, "live").is_some() {
                    desk_voice::live_words(&http.raw)
                } else {
                    let kind = header(http, "content-type");
                    desk_voice::transcribe(&http.raw, kind, role == "host")
                };
                let status = if said["ok"] == json!(true) { 200 } else { 400 };
                json_reply(status, said, Vec::new())
            }
            None => not_joined(),
        },
        ("GET", "/api/audio") => media_list(host, http, &LOOPS),
        ("GET", "/api/portraits") => media_list(host, http, &PORTRAITS),
        ("POST", "/api/audio") => with_session(host, http, |session| {
            media_upload(host, session, http, &LOOPS)
        }),
        ("POST", "/api/portraits") => with_session(host, http, |session| {
            media_upload(host, session, http, &PORTRAITS)
        }),
        ("POST", "/api/reset") => with_session(host, http, |session| new_game(host, session, http)),
        ("POST", "/api/launch") => with_session(host, http, |session| launch(host, session, http)),
        ("POST", "/api/invite/rotate") => {
            with_session(host, http, |session| rotate_invite(host, session, http))
        }
        ("GET", "/api/stream") => with_session(host, http, |session| stream_payload(host, session)),
        ("GET", "/api/turn-status") => {
            if token_role(host, token_of(http)).is_none() {
                return not_joined();
            }
            json_reply(200, json!({"pending": host.turn_pending()}), Vec::new())
        }
        _ => with_session(host, http, |session| {
            if host.has_catalog() && http.path.starts_with("/api/") {
                return catalog_reply(host, session, http);
            }
            let state = desk_state(host, session, http).unwrap_or(json!({}));
            json_reply(
                400,
                json!({
                    "error": "This table has no such action.",
                    "state": state,
                }),
                session.cookies.clone(),
            )
        }),
    }
}

fn with_session(
    host: &NativeHost,
    http: &HttpMessage,
    then: impl FnOnce(&DeskSession) -> DeskReply,
) -> DeskReply {
    match ensure_session(host, http) {
        Ok(session) => then(&session),
        Err(reply) => reply,
    }
}

/// The token a request carries, from its link or its cookie.
pub(crate) fn token_of(http: &HttpMessage) -> &str {
    query_value(&http.query, "k")
        .filter(|token| !token.is_empty())
        .unwrap_or_else(|| cookie_token(header(http, "cookie")))
}

fn not_joined() -> DeskReply {
    json_reply(403, json!({"error": "join the table first"}), Vec::new())
}

/// The largest body this request may send. A recording, a loop, or a portrait
/// is larger than the rest.
pub(crate) fn upload_limit(host: &NativeHost, http: &HttpMessage) -> usize {
    let role = token_role(host, token_of(http));
    match http.path.as_str() {
        _ if http.method != "POST" => 0,
        "/api/transcribe" if role.is_some() => crate::voice::MAX_AUDIO_BYTES,
        // One byte over is read, so the desk can say which limit was passed.
        "/api/studio/asset" if role == Some("host") => asset_file::MAX_BYTES,
        "/api/audio" if role == Some("host") => media::MAX_LOOP_BYTES + 1,
        "/api/portraits" if role == Some("host") => media::MAX_PORTRAIT_BYTES + 1,
        _ => 0,
    }
}

/// Place loops and portraits are the same requests over two folders.
struct Media {
    missing: &'static str,
    resolve: fn(&str, &str) -> Option<PathBuf>,
    list: fn(&str) -> Vec<Value>,
    store: fn(&str, &str, &[u8]) -> Result<Value, String>,
    content_type: fn(&str) -> &'static str,
    limit: usize,
}

const LOOPS: Media = Media {
    missing: "no such loop",
    resolve: media::resolve_loop,
    list: media::list_loops,
    store: media::store_loop,
    content_type: media::audio_content_type,
    limit: media::MAX_LOOP_BYTES,
};

const PORTRAITS: Media = Media {
    missing: "no such portrait",
    resolve: media::resolve_portrait,
    list: media::list_portraits,
    store: media::store_portrait,
    content_type: media::portrait_content_type,
    limit: media::MAX_PORTRAIT_BYTES,
};

fn scenario_path(host: &NativeHost) -> Option<String> {
    Some(host.scenario()?.to_string_lossy().into_owned())
}

fn media_file(host: &NativeHost, http: &HttpMessage, kind: &Media, name: &str) -> DeskReply {
    if token_role(host, token_of(http)).is_none() {
        return DeskReply {
            status: 403,
            content_type: "text/plain; charset=utf-8".into(),
            body: b"unauthorized".to_vec(),
            cookies: Vec::new(),
            extra: Vec::new(),
        };
    }
    let found = scenario_path(host)
        .and_then(|scenario| (kind.resolve)(&scenario, &percent_decode(name)))
        .and_then(|path| {
            Some((
                path.file_name()?.to_str()?.to_string(),
                fs::read(&path).ok()?,
            ))
        });
    let Some((name, body)) = found else {
        return json_reply(404, json!({"error": kind.missing}), Vec::new());
    };
    DeskReply {
        status: 200,
        content_type: (kind.content_type)(&name).into(),
        body,
        cookies: Vec::new(),
        extra: Vec::new(),
    }
}

fn media_list(host: &NativeHost, http: &HttpMessage, kind: &Media) -> DeskReply {
    if token_role(host, token_of(http)).is_none() {
        return not_joined();
    }
    let files = scenario_path(host).map_or(Vec::new(), |scenario| (kind.list)(&scenario));
    json_reply(200, json!({"files": files}), Vec::new())
}

fn media_upload(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
    kind: &Media,
) -> DeskReply {
    let refuse =
        |status, error: &str| json_reply(status, json!({"error": error}), session.cookies.clone());
    if session.role != "gm" {
        return refuse(403, "asset uploads are for the host");
    }
    let Some(scenario) = scenario_path(host) else {
        return refuse(
            400,
            "this table has no scenario file to keep the upload beside",
        );
    };
    if http.raw.is_empty() {
        return refuse(400, "the file was empty");
    }
    let name = query_decoded(&http.query, "name").unwrap_or_default();
    match (kind.store)(&scenario, &name, &http.raw) {
        Ok(saved) => json_reply(200, saved, session.cookies.clone()),
        Err(error) if http.raw.len() > kind.limit => refuse(413, &error),
        Err(error) => refuse(400, &error),
    }
}

const HOST_ONLY: &str = "Open the GM desk (/gm) to change this party table.";

fn new_game(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    match change_table(host, session, None, Launch::NewGame) {
        Some(refused) => refused,
        // The new game is read as any screen is.
        None => {
            let read = HttpMessage {
                method: "GET".into(),
                path: "/api/state".into(),
                body: String::new(),
                raw: Vec::new(),
                headers: http.headers.clone(),
                query: http.query.clone(),
            };
            state_payload(host, session, &read)
        }
    }
}

fn launch(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let file = body.get("file").and_then(Value::as_str).unwrap_or("");
    let refuse = |error: &str| json_reply(400, json!({"error": error}), session.cookies.clone());
    let Ok(path) = scenario_file::library_path(&scenarios_dir(), file) else {
        return refuse("pick a scenario from the library");
    };
    if session.role == "gm" && !path.is_file() {
        return refuse("that scenario is not in the library");
    }
    let launch = if body.get("fresh") == Some(&json!(false)) {
        Launch::Resume
    } else {
        Launch::Fresh
    };
    match change_table(host, session, Some(&path), launch) {
        Some(refused) => refused,
        None => library_payload(host, session, http),
    }
}

/// The scenario on the table, read or saved from the GM's design sheet.
fn design_sheet(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let reply = |status, body: Value| json_reply(status, body, session.cookies.clone());
    if session.role != "gm" {
        return reply(403, json!({"error": HOST_ONLY}));
    }
    let mut saving = false;
    let done = if http.method.eq_ignore_ascii_case("GET") {
        host.read_scenario()
    } else {
        let Some(_pending) = host.begin_turn() else {
            return reply(409, json!({"error": STILL_ANSWERING}));
        };
        let body = parse_body(http);
        saving = body["dry"] != json!(true);
        host.save_scenario(&body)
    };
    match done {
        Err(error) if error == scenario_file::CHANGED => {
            let kept =
                "This scenario changed on disk. Copy any unsaved edits, then reopen the editor.";
            reply(409, json!({"error": kept}))
        }
        Err(error) => reply(400, json!({"error": error})),
        // A check answers with its list. A save that failed the check is refused.
        Ok(mut body) if saving && body["ok"] != json!(true) => {
            let issues = body["issues"].as_array().into_iter().flatten();
            let said: Vec<&str> = issues.filter_map(Value::as_str).collect();
            body["error"] = json!(said.join(" "));
            reply(400, body)
        }
        Ok(body) => reply(200, body),
    }
}

/// A list of edits to the scenario on the table. They are checked, and saved
/// when `commit` says so, as the design sheet's own are.
fn scenario_edits(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let (edits, commit) = (&body["ops"], body["commit"] == json!(true));
    let mut page = HttpMessage {
        method: "GET".into(),
        path: http.path.clone(),
        query: http.query.clone(),
        headers: http.headers.clone(),
        body: String::new(),
        raw: Vec::new(),
    };
    let read = match host.read_scenario() {
        Ok(read) if session.role == "gm" => read,
        // The design sheet says why there is nothing to edit here.
        _ => return design_sheet(host, session, &page),
    };
    let document = &read["document"];
    let gate = crate::assist::gate_assist_ops(edits);
    let posted = if gate["ok"] == json!(true) {
        scenario_edit::posted(document, edits).map_err(|issues| json!(issues))
    } else {
        Err(gate["issues"].clone())
    };
    let posted = match posted {
        Ok(posted) => posted,
        Err(issues) => {
            let wrong =
                json!({"ok": false, "issues": issues, "warnings": [], "document": document});
            let status = if commit { 400 } else { 200 };
            return json_reply(status, wrong, session.cookies.clone());
        }
    };
    let asked = body.get("revision").filter(|mark| !mark.is_null());
    page.method = "POST".into();
    page.body = json!({"document": posted, "dry": !commit,
        "revision": asked.unwrap_or(&read["revision"])})
    .to_string();
    design_sheet(host, session, &page)
}

/// The refusal, or nothing once the table has changed.
fn change_table(
    host: &NativeHost,
    session: &DeskSession,
    scenario: Option<&Path>,
    launch: Launch,
) -> Option<DeskReply> {
    let refuse =
        |status, error: &str| json_reply(status, json!({"error": error}), session.cookies.clone());
    if session.role != "gm" {
        return Some(refuse(403, HOST_ONLY));
    }
    let Some(_pending) = host.begin_turn() else {
        return Some(refuse(409, STILL_ANSWERING));
    };
    host.launch(scenario, launch)
        .err()
        .map(|error| refuse(400, &error))
}

fn rotate_invite(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(403, json!({"error": HOST_ONLY}), session.cookies.clone());
    }
    let token = crate::host_http::random_secret();
    match host.request(json!({"op": "rotate", "guest_token": token})) {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => json_reply(
            200,
            json!({
                "ok": true,
                "guest_token": token,
                "join_url": join_url(host, http),
                "state_revision": revision_of(&host.table()),
            }),
            session.cookies.clone(),
        ),
        Ok(reply) => json_reply(
            400,
            json!({"error": reply["message"].as_str().unwrap_or("the invite was not replaced")}),
            session.cookies.clone(),
        ),
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn ensure_session(host: &NativeHost, http: &HttpMessage) -> Result<DeskSession, DeskReply> {
    let token = token_of(http);
    let Some(role) = token_role(host, token) else {
        return Err(not_joined());
    };
    let cookies_in = header(http, "cookie");
    let mut held_id = cookie_named(cookies_in, CONN_COOKIE);
    let held_token = cookie_named(cookies_in, TOKEN_COOKIE);
    let held_seat = cookie_named(cookies_in, SEAT_COOKIE);
    let held_claim = cookie_named(cookies_in, CLAIM_COOKIE);
    // One browser can open the GM's link after a player's. A connection stays what it
    // was, so the other desk needs one of its own, or the GM is never asked anything.
    let sits = if role == "host" { "gm" } else { "player" };
    if host.table()["roles"][held_id]
        .as_str()
        .is_some_and(|was| was != sits)
    {
        held_id = "";
    }
    if !held_id.is_empty() && held_token_matches(host, held_id, held_token) {
        return Ok(DeskSession {
            connection_id: held_id.to_string(),
            connection_token: held_token.to_string(),
            role: if role == "host" {
                "gm".into()
            } else {
                "player".into()
            },
            seat: session_seat(host, role, held_id, held_seat),
            claim_id: if held_claim.is_empty() {
                format!("claim-{held_id}")
            } else {
                held_claim.to_string()
            },
            cookies: session_cookies(role, token, held_id, held_token, held_seat, held_claim),
        });
    }
    if !held_id.is_empty() && !held_token.is_empty() {
        let mut reconnect = json!({
            "op": "reconnect",
            "connection_id": held_id,
            "connection_token": held_token,
            "campaign_id": host.campaign_id,
            "token": token,
        });
        if !held_seat.is_empty() {
            reconnect["seat"] = json!(held_seat);
        }
        if !held_claim.is_empty() {
            reconnect["claim_id"] = json!(held_claim);
        }
        if let Ok(reply) = host.client_request(reconnect) {
            if reply.get("ok") == Some(&json!(true)) {
                return Ok(session_from_reply(
                    host, role, held_id, &reply, held_seat, held_claim, token,
                ));
            }
        }
    }
    let connection_id = if held_id.is_empty() {
        fresh_id("desk")
    } else {
        held_id.to_string()
    };
    let joined = if role == "host" {
        host.request(json!({
            "op": "authenticate",
            "connection_id": connection_id,
            "token": token,
        }))
        .and_then(|auth| {
            if auth.get("ok") != Some(&json!(true)) {
                return Ok(auth);
            }
            let connection_token = auth
                .get("connection_token")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            host.request(json!({
                "op": "attach",
                "connection_id": connection_id,
                "connection_token": connection_token,
                "campaign_id": host.campaign_id,
            }))
            .map(|mut attached| {
                attached["connection_token"] = json!(connection_token);
                attached
            })
        })
    } else {
        let mut join = json!({
            "op": "join",
            "connection_id": connection_id,
            "token": token,
            "campaign_id": host.campaign_id,
        });
        if !held_seat.is_empty() {
            join["seat"] = json!(held_seat);
        }
        if !held_claim.is_empty() {
            join["claim_id"] = json!(held_claim);
        }
        host.client_request(join)
    };
    let Ok(reply) = joined else {
        return Err(json_reply(
            403,
            json!({"error": "the table refused this connection"}),
            Vec::new(),
        ));
    };
    if reply.get("ok") != Some(&json!(true)) {
        return Err(json_reply(
            403,
            json!({"error": reply.get("message").and_then(Value::as_str).unwrap_or("join the table first")}),
            Vec::new(),
        ));
    }
    Ok(session_from_reply(
        host,
        role,
        &connection_id,
        &reply,
        held_seat,
        held_claim,
        token,
    ))
}

fn session_from_reply(
    host: &NativeHost,
    role: &str,
    connection_id: &str,
    reply: &Value,
    held_seat: &str,
    held_claim: &str,
    table_token: &str,
) -> DeskSession {
    let connection_token = reply
        .get("connection_token")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())
        .map(str::to_string)
        .or_else(|| connection_token_of(host, connection_id))
        .unwrap_or_default();
    let seat = session_seat(host, role, connection_id, held_seat);
    let claim_id = if held_claim.is_empty() {
        format!("claim-{connection_id}")
    } else {
        held_claim.to_string()
    };
    let mut cookies = vec![
        cookie_pair("dm_token", table_token),
        cookie_pair(CONN_COOKIE, connection_id),
        cookie_pair(TOKEN_COOKIE, &connection_token),
    ];
    if role == "host" {
        cookies.push(cookie_pair(GM_COOKIE, "1"));
    }
    if !seat.is_empty() {
        cookies.push(cookie_pair(SEAT_COOKIE, &seat));
        cookies.push(cookie_pair(CLAIM_COOKIE, &claim_id));
    }
    DeskSession {
        connection_id: connection_id.to_string(),
        connection_token,
        role: if role == "host" {
            "gm".into()
        } else {
            "player".into()
        },
        seat,
        claim_id,
        cookies,
    }
}

fn state_payload(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if host.has_catalog() {
        return catalog_state(host, session, http);
    }
    match desk_state(host, session, http) {
        Ok(state) => json_reply(200, state, session.cookies.clone()),
        Err(message) => json_reply(403, json!({"error": message}), session.cookies.clone()),
    }
}

fn catalog_reply(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    match catalog_call(host, session, http) {
        Ok((status, mut body)) => {
            overlay_catalog_session(host, session, http, &mut body);
            json_reply(status, body, session.cookies.clone())
        }
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn catalog_state(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    catalog_reply(host, session, http)
}

fn catalog_call(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
) -> Result<(u16, Value), String> {
    let body = if http.body.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(&http.body).unwrap_or(json!({}))
    };
    let request = json!({
        "method": http.method,
        "path": http.path,
        "seat": session.seat,
        "gm": session.role == "gm",
        "body": body,
    });
    if http.method.eq_ignore_ascii_case("GET") {
        let (status, mut view) = host.catalog_request(request)?;
        if http.path == "/api/state" {
            view["turn_pending"] = json!(host.turn_pending());
            if host.narrates_here() {
                let may = host.may_stop_reply(&session.seat, session.role == "gm");
                view["can_stop_turn"] = json!(may);
            }
        }
        return Ok((status, view));
    }
    if host.turn_pending() {
        return Ok((409, json!({"error": STILL_ANSWERING})));
    }
    host.catalog_request(request)
}

fn overlay_catalog_session(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
    body: &mut Value,
) {
    let snapshot = host.table();
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let party = roster(&snapshot, campaign);
    // A built-in game holds no claims, so its rows say every seat is open.
    for list in ["seats", "party"] {
        for row in body
            .get_mut(list)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            let filled = party
                .iter()
                .any(|seat| seat["id"] == row["id"] && seat["filled"] == json!(true));
            row["open"] = json!(!filled);
            row["filled"] = json!(filled);
        }
    }
    if session.role != "gm" && session.seat.is_empty() && !body["seats"].is_array() {
        body["seats"] = json!(party);
    }
    if session.role == "gm" {
        body["join_url"] = json!(join_url(host, http));
        body["access"] = json!("gm");
    } else {
        body["access"] = json!("guest");
    }
    if session.seat.is_empty() {
        body["seated"] = json!(false);
    }
    // A refusal carries the table beside its reason.
    if let Some(state) = body.get_mut("state").filter(|state| state.is_object()) {
        overlay_catalog_session(host, session, http, state);
    }
    strip_secrets(body, session.role == "gm");
}

fn seats_payload(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let snapshot = host.table();
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let seats = roster(&snapshot, campaign);
    json_reply(
        200,
        json!({
            "ok": true,
            "join_url": join_url(host, http),
            "seats": seats,
            "party": seats,
            "access": if session.role == "gm" { "gm" } else { "guest" },
        }),
        session.cookies.clone(),
    )
}

fn claim_seat(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let seat = body
        .get("seat")
        .or_else(|| body.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let claimed = host.client_request(json!({
        "op": "claim",
        "connection_id": session.connection_id,
        "connection_token": session.connection_token,
        "seat": seat,
        "claim_id": session.claim_id,
    }));
    match claimed {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => {
            let mut cookies = session.cookies.clone();
            cookies.push(cookie_pair(SEAT_COOKIE, seat));
            cookies.push(cookie_pair(CLAIM_COOKIE, &session.claim_id));
            let mut next = session_clone(session);
            next.seat = seat.to_string();
            next.cookies = cookies.clone();
            if host.has_catalog() {
                let state_http = HttpMessage {
                    method: "GET".into(),
                    path: "/api/state".into(),
                    query: http.query.clone(),
                    headers: http.headers.clone(),
                    body: String::new(),
                    raw: Vec::new(),
                };
                return catalog_reply(host, &next, &state_http);
            }
            match desk_state(host, &next, http) {
                Ok(state) => json_reply(200, state, cookies),
                Err(message) => json_reply(
                    200,
                    json!({"ok": true, "seat": seat, "error": message}),
                    cookies,
                ),
            }
        }
        Ok(reply) => json_reply(
            400,
            json!({
                "error": reply.get("message").and_then(Value::as_str).unwrap_or("seat taken"),
                "seats": roster(&host.table(), campaign_of(&host.table(), &host.campaign_id)),
            }),
            session.cookies.clone(),
        ),
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn release_seat(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let seat = body.get("seat").and_then(Value::as_str).unwrap_or("");
    let released = host.client_request(json!({
        "op": "release",
        "connection_id": session.connection_id,
        "connection_token": session.connection_token,
        "seat": seat,
    }));
    let refuse =
        |status, error: &str| json_reply(status, json!({"error": error}), session.cookies.clone());
    match released {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => {
            let mut cookies = session.cookies.clone();
            if session.seat == seat {
                cookies.push(clear_cookie(SEAT_COOKIE));
                cookies.push(clear_cookie(CLAIM_COOKIE));
            }
            let snapshot = host.table();
            let campaign = campaign_of(&snapshot, &host.campaign_id);
            json_reply(
                200,
                json!({"ok": true, "seats": roster(&snapshot, campaign)}),
                cookies,
            )
        }
        Ok(reply) => {
            let status = if reply["code"] == json!("DENIED") {
                403
            } else {
                400
            };
            refuse(
                status,
                reply["message"]
                    .as_str()
                    .unwrap_or("that seat was not freed"),
            )
        }
        Err(message) => refuse(400, &message),
    }
}

fn run_act(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let kind = body.get("type").and_then(Value::as_str).unwrap_or("");
    if scenario_play::is_scenario_command(kind) {
        return scenario_act(host, session, http, &body);
    }
    let Some(command) = procedure_command(&body, session) else {
        let state = desk_state(host, session, http).unwrap_or(json!({}));
        return json_reply(
            400,
            json!({
                "error": "Use an action from this ruleset",
                "state": state,
            }),
            session.cookies.clone(),
        );
    };
    let command_id = command
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let submitted = host.client_request(json!({
        "op": "submit",
        "connection_id": session.connection_id,
        "connection_token": session.connection_token,
        "command": command,
    }));
    match submitted {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => {
            match desk_state(host, session, http) {
                Ok(mut state) => {
                    if !command_id.is_empty() {
                        state["command_id"] = json!(command_id);
                    }
                    json_reply(200, state, session.cookies.clone())
                }
                Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
            }
        }
        Ok(reply) => {
            let state = desk_state(host, session, http).unwrap_or(json!({}));
            json_reply(
                400,
                json!({
                    "error": reply.get("message").and_then(Value::as_str).unwrap_or("act failed"),
                    "state": state,
                }),
                session.cookies.clone(),
            )
        }
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn fail_next_save(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the GM desk is for the host"}),
            session.cookies.clone(),
        );
    }
    if std::env::var("ENEDI_HOST_TEST_HOOKS").ok().as_deref() != Some("1") {
        return json_reply(
            404,
            json!({"error": "that table hook is off"}),
            session.cookies.clone(),
        );
    }
    match host.client_request(json!({
        "op": "fail_save",
        "connection_id": session.connection_id,
        "connection_token": session.connection_token,
    })) {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => {
            match desk_state(host, session, http) {
                Ok(state) => json_reply(200, state, session.cookies.clone()),
                Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
            }
        }
        Ok(reply) => json_reply(
            400,
            json!({
                "error": reply.get("message").and_then(Value::as_str).unwrap_or("fail_save refused"),
            }),
            session.cookies.clone(),
        ),
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn gm_act(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the GM desk is for the host"}),
            session.cookies.clone(),
        );
    }
    let body = parse_body(http);
    let op = body.get("op").and_then(Value::as_str).unwrap_or("");
    if scenario_play::is_scenario_command(op) || gm_hand::is_op(op) {
        return scenario_act(host, session, http, &body);
    }
    if op == "export_log" {
        return export_log(host, session);
    }
    if op == "linked" {
        return linked_act(host, session, http, &body);
    }
    if gm_desk::is_desk_op(op) {
        return desk_act(host, session, http, &body);
    }
    run_act(host, session, http)
}

/// Seat the tables that share a deal, deal to them, or settle how they compare.
fn linked_act(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
    body: &Value,
) -> DeskReply {
    let done = host.linked_act(body["command_id"].as_str().unwrap_or(""), body);
    match (done, desk_state(host, session, http)) {
        (Ok(said), Ok(mut state)) => {
            state["message"] = json!(said);
            json_reply(200, state, session.cookies.clone())
        }
        (Err(message), state) => json_reply(
            400,
            json!({"error": message, "state": state.unwrap_or(json!({}))}),
            session.cookies.clone(),
        ),
        (_, Err(message)) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

/// Use the GM's own desk through the session host, which saves it.
fn desk_act(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
    body: &Value,
) -> DeskReply {
    let id = body["command_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map_or_else(|| fresh_id("cmd"), str::to_string);
    let mut power = body.clone();
    if let Some(object) = power.as_object_mut() {
        object.remove("command_id");
    }
    let done = host
        .client_request(json!({
            "op": "desk",
            "connection_id": session.connection_id,
            "connection_token": session.connection_token,
            "command": {"id": id, "power": power},
        }))
        .and_then(|reply| {
            if reply["ok"] == json!(true) {
                Ok(reply["result"].clone())
            } else {
                Err(reply["message"]
                    .as_str()
                    .unwrap_or("the desk did not change")
                    .to_string())
            }
        });
    match (done, desk_state(host, session, http)) {
        (Ok(result), Ok(mut state)) => {
            state["message"] = result["message"].clone();
            state["result"] = result;
            json_reply(200, state, session.cookies.clone())
        }
        (Err(message), state) => json_reply(
            400,
            json!({"error": message, "state": state.unwrap_or(json!({}))}),
            session.cookies.clone(),
        ),
        (_, Err(message)) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

/// Write the session beside the table's save file.
fn export_log(host: &NativeHost, session: &DeskSession) -> DeskReply {
    let snapshot = host.table();
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let title = campaign["title"].as_str().unwrap_or(&host.campaign_id);
    let mut lines = desk_transcript(&snapshot);
    for line in lines.as_array_mut().into_iter().flatten() {
        if line["who"].is_null() {
            line["who"] = line["seat"].clone();
        }
    }
    let desk = gm_desk::open(
        &campaign["gm_desk"],
        campaign["scenario"]["genre"].as_str().unwrap_or(""),
    );
    let log = gm_desk::session_log(title, &desk, lines.as_array().map_or(&[], Vec::as_slice));
    let path = host.session_log_path();
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(&path, log));
    match written {
        Ok(()) => {
            let message = format!("Session log saved to {}.", path.display());
            json_reply(
                200,
                json!({
                    "ok": true,
                    "message": message,
                    "result": {"op": "export_log", "path": path, "message": message},
                }),
                session.cookies.clone(),
            )
        }
        Err(err) => json_reply(
            400,
            json!({"error": format!("the session log was not saved: {err}")}),
            session.cookies.clone(),
        ),
    }
}

/// The player screen and the sound the GM chose. Everyone at the table gets
/// this, so it holds only what the desk already redacted.
fn show_gm_screen(state: &mut Value, campaign: &Value, graph: &SceneGraph) {
    let mut desk = gm_desk::open(
        &campaign["gm_desk"],
        campaign["scenario"]["genre"].as_str().unwrap_or(""),
    );
    state["shown"] = gm_desk::shown(&mut desk, &gm_desk::table_scene(campaign, graph));
    for key in ["ambience", "music"] {
        let Some(file) = desk["sound"][key].as_str().filter(|file| !file.is_empty()) else {
            continue;
        };
        state["location"][format!("{key}_file")] = json!(file);
        state["location"][key] = json!(
            media::audio_safe_name(file).map_or(String::new(), |name| format!("/audio/{name}"))
        );
        if key == "ambience" {
            state["location"]["ambience_layers"] = json!([]);
        }
    }
}

/// Change the scenario through the session host, which decides who is asking
/// from the connection.
fn scenario_act(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
    body: &Value,
) -> DeskReply {
    let mut command = body.clone();
    if let Some(object) = command.as_object_mut() {
        let id = object
            .remove("command_id")
            .or_else(|| object.get("id").cloned())
            .filter(|id| id.as_str().is_some_and(|id| !id.is_empty()))
            .unwrap_or_else(|| json!(fresh_id("cmd")));
        object.insert("id".into(), id);
    }
    let error = match host.client_request(json!({
        "op": "scenario",
        "connection_id": session.connection_id,
        "connection_token": session.connection_token,
        "command": command,
    })) {
        Ok(reply) if reply.get("ok") == Some(&json!(true)) => {
            return match desk_state(host, session, http) {
                Ok(state) => json_reply(200, state, session.cookies.clone()),
                Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
            };
        }
        Ok(reply) => reply
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("the scenario did not change")
            .to_string(),
        Err(message) => message,
    };
    let state = desk_state(host, session, http).unwrap_or(json!({}));
    json_reply(
        400,
        json!({"error": error, "state": state}),
        session.cookies.clone(),
    )
}

/// Work out the character a player is making. The table does not change.
fn check_character(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let snapshot = host.table();
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let checked = own_creation::check(campaign, &session.seat, &parse_body(http));
    match (checked, desk_state(host, session, http)) {
        (Ok(draft), Ok(mut state)) => {
            if state["character_choice"].is_object() {
                state["character_choice"]["draft"] = draft;
            }
            json_reply(200, state, session.cookies.clone())
        }
        (Err(message), state) => json_reply(
            400,
            json!({"error": message, "state": state.unwrap_or(json!({}))}),
            session.cookies.clone(),
        ),
        (_, Err(message)) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn run_turn(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let body = parse_body(http);
    let text = body
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if text.is_empty() {
        return json_reply(
            400,
            json!({"error": "a message is required"}),
            session.cookies.clone(),
        );
    }
    if session.role != "gm" && session.seat.is_empty() && has_party(host) {
        return json_reply(
            403,
            json!({"error": "Choose a seat first."}),
            session.cookies.clone(),
        );
    }
    if text.chars().count() > LONGEST_LINE {
        return json_reply(
            400,
            json!({"error": format!("Keep a line under {LONGEST_LINE} characters.")}),
            session.cookies.clone(),
        );
    }
    // The GM desk narrates. Everything else typed at the table is a player.
    let said = if session.role == "gm" && body.get("as") == Some(&json!("gm")) {
        match table_ai::narrate(host, &session.connection_id, text) {
            Ok(()) => Turn::Done,
            Err(message) => Turn::Refused(message),
        }
    } else {
        table_ai::turn(
            host,
            &session.connection_id,
            &session.connection_token,
            &session.seat,
            text,
        )
    };
    let (status, error) = match said {
        Turn::Done => (200, None),
        Turn::Busy => (409, Some(STILL_ANSWERING.to_string())),
        Turn::Stopped => (409, Some(STOPPED.to_string())),
        Turn::Refused(message) => (400, Some(message)),
        Turn::Unanswered(message) => (502, Some(message)),
    };
    let cookies = session.cookies.clone();
    match (desk_state(host, session, http), error) {
        (Ok(state), None) => json_reply(200, state, cookies),
        (Ok(state), Some(error)) => {
            json_reply(status, json!({"error": error, "state": state}), cookies)
        }
        (Err(message), None) => json_reply(400, json!({"error": message}), cookies),
        (Err(_), Some(error)) => json_reply(status, json!({"error": error}), cookies),
    }
}

/// Stop waiting for the model's reply to this seat's line. The GM may stop any.
fn stop_turn(host: &NativeHost, session: &DeskSession) -> DeskReply {
    let cookies = session.cookies.clone();
    if host.stop_reply(&session.seat, session.role == "gm") {
        return json_reply(200, json!({"ok": true}), cookies);
    }
    let error = if host.turn_pending() {
        "Only the player who spoke, or the GM, can stop this reply."
    } else {
        "The GM is not answering anyone."
    };
    json_reply(409, json!({"error": error}), cookies)
}

fn stream_payload(host: &NativeHost, session: &DeskSession) -> DeskReply {
    let revision = revision_of(&host.table());
    DeskReply {
        status: 200,
        content_type: "text/event-stream".into(),
        body: stream_event(revision).into_bytes(),
        cookies: session.cookies.clone(),
        extra: vec![("Cache-Control".into(), "no-cache".into())],
    }
}

fn desk_state(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
) -> Result<Value, String> {
    desk_at(host, session, http).map(|(state, _)| state)
}

/// What a desk shows, and the moment of the table that it is drawn from.
fn desk_at(
    host: &NativeHost,
    session: &DeskSession,
    http: &HttpMessage,
) -> Result<(Value, Moment), String> {
    let ask = |op: &str| {
        json!({
            "op": op,
            "connection_id": session.connection_id,
            "connection_token": session.connection_token,
        })
    };
    let mut asked = vec![ask("project")];
    if session.role == "gm" {
        asked.push(ask("prompt"));
    }
    let now = host.moment(asked)?;
    let projected = &now.answers[0];
    if projected.get("ok") != Some(&json!(true)) {
        return Err(projected
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("this seat cannot see the table")
            .to_string());
    }
    let view = projected.get("view").cloned().unwrap_or(json!({}));
    let (snapshot, graph) = (&now.table, &now.graph);
    let campaign = campaign_of(snapshot, &host.campaign_id);
    let party = roster(snapshot, campaign);
    let seated = !session.seat.is_empty();
    let title = campaign
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&host.campaign_id);
    let location_id = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("");
    let facts = if session.role == "gm" {
        view.get("facts").cloned().unwrap_or_else(|| json!([]))
    } else {
        json!(visible_facts(&view))
    };
    let own_name = party
        .iter()
        .find(|row| row["id"] == *session.seat)
        .and_then(|row| row["name"].as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or(&session.seat);
    let authored = authored_panel(campaign, &view, &session.seat, &session.role);
    let mut authored = authored;
    if let Some(rolled) = rolls_seen(campaign, &session.seat, &session.role) {
        authored["rolled"] = rolled;
    }
    if let Some(timer) = host.timer(campaign, &session.seat, session.role == "gm") {
        authored["timer"] = timer;
    }
    if session.role != "gm" && authored["table"].is_array() {
        let own = own_seat(snapshot, &session.connection_id).map(|(own, _)| own);
        let own = own.unwrap_or_default();
        for row in authored["table"].as_array_mut().into_iter().flatten() {
            let name = row["id"].as_str().unwrap_or("").to_string();
            let mine = may_play(snapshot, campaign, &own, &name);
            row["mine"] = json!(mine);
        }
        if own == session.seat {
            if let Some(reason) = crate::teams::in_hand(&own)(campaign) {
                for action in authored["actions"].as_array_mut().into_iter().flatten() {
                    action["blocked"] = json!(reason);
                }
            }
        }
    }
    if let Some(reason) = crate::native_host::linked::waits(campaign) {
        for action in authored["actions"].as_array_mut().into_iter().flatten() {
            action["blocked"] = json!(reason);
        }
    }
    let transcript = desk_transcript(snapshot);
    let mut state = json!({
        "ok": true,
        "campaign_id": host.campaign_id,
        "scenario": title,
        "scenario_id": campaign.get("scenario_id").cloned().unwrap_or(json!(host.campaign_id)),
        "status": campaign.get("status").cloned().unwrap_or(json!("active")),
        "seated": seated,
        "seat": if seated { json!(session.seat) } else { Value::Null },
        "party": party,
        "pc": {
            "id": session.seat,
            "name": own_name,
        },
        "facts": facts,
        "location": {
            "id": location_id,
            "name": location_name(campaign, location_id),
            "description": location_text(campaign, location_id),
        },
        "authored": authored,
        "system": {
            "runtime_status": "procedures",
            "engine": true,
            "name": campaign.get("ruleset").cloned().unwrap_or(json!("procedures")),
            "layout": campaign["layout"],
        },
        "access": if session.role == "gm" { "gm" } else { "guest" },
        "transcript": transcript,
        "turn_order": snapshot.get("turn_order").cloned().unwrap_or(json!([])),
        "state_revision": revision_of(snapshot),
        "join": "/join",
        "turn_pending": host.turn_pending(),
        "can_stop_turn": host.may_stop_reply(&session.seat, session.role == "gm"),
    });
    if campaign.get("scenario").is_some_and(Value::is_object) {
        show_scenario(&mut state, campaign, graph, session);
        show_looks(host, &mut state, campaign);
    }
    let choice = own_creation::choice(campaign, &session.seat);
    if session.role != "gm" && choice.is_object() {
        state["pc"] = own_creation::written(campaign, &session.seat);
        state["pc"]["id"] = json!(session.seat);
        state["character_choice"] = choice;
    }
    show_gm_screen(&mut state, campaign, graph);
    if let Some(prompt) = projected
        .get("prompt")
        .cloned()
        .filter(|value| !value.is_null())
    {
        state["prompt"] = prompt;
    }
    if session.role == "gm" {
        state["join_url"] = json!(join_url(host, http));
        state["party_sheets"] = state["party"].clone();
        if let Some(secret) = campaign.get("secret") {
            state["secret"] = secret.clone();
        }
        if let Some(pending) = campaign.get("pending").cloned() {
            state["pending"] = pending;
        }
        if let Some(prompt) = now
            .answers
            .get(1)
            .and_then(|prompted| prompted.get("prompt"))
            .cloned()
            .filter(|value| !value.is_null())
        {
            // A player's own choice is that player's to make. Only what waits for
            // the GM is a decision on the GM's desk.
            if prompt["participant"] == "gm" {
                state["procedure_prompt"] = prompt.clone();
            }
            state["prompt"] = prompt;
        }
        if std::env::var("ENEDI_HOST_TEST_HOOKS").ok().as_deref() == Some("1") {
            state["test_hooks"] = json!(true);
        }
    }
    let links = |other: &NativeHost| {
        let invite = join_url(other, http);
        let base = invite.split("/join?").next().unwrap_or("");
        json!({"invite": invite, "gm": format!("{base}/gm?k={}", other.host_token())})
    };
    if let Some(linked) = host.linked_view(campaign, session.role == "gm", links) {
        state["linked"] = linked;
    }
    if !seated && session.role != "gm" {
        state["seats"] = json!(party);
    } else if session.role != "gm" && party.len() > 1 {
        // Who else plays, for a screen that several of them share.
        state["places"] = json!(party);
    }
    strip_secrets(&mut state, session.role == "gm");
    Ok((state, now))
}

/// Put what this seat may see of the scenario where the desks already look.
fn show_scenario(state: &mut Value, campaign: &Value, graph: &SceneGraph, session: &DeskSession) {
    let gm = session.role == "gm";
    let play = graph.view(campaign, &session.seat);
    for key in ["location", "present", "objectives", "journal"] {
        if !play[key].is_null() {
            state[key] = play[key].clone();
        }
    }
    state["scenario_description"] = campaign["scenario"]
        .get("description")
        .cloned()
        .unwrap_or(json!(""));
    state["scenario_revision"] = campaign["scenario_revision"].clone();
    state["pc"]["inventory"] = play["held"].clone();
    // The desk's "places" are things to look at here, not places on the map.
    state["places"] = play
        .pointer("/location/features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row["found"] != json!(true))
        .map(|row| json!({"id": row["id"], "name": row["name"]}))
        .collect();
    state["ground"] = play.get("items").cloned().unwrap_or(json!([]));
    state["journal_codex"] = graph.codex(campaign, &session.seat);
    state["play"] = play;
    if gm {
        let world = graph.world(campaign);
        for (key, rows) in world.as_object().into_iter().flatten() {
            state[key] = rows.clone();
        }
        // The GM's own view has no seat, so the desk shows every way out.
        state["location"]["exits"] = world["locations"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["here"] == json!(true))
            .map(|row| row["exits"].clone())
            .unwrap_or(json!([]));
    }
}

/// How the table looks and sounds: the opening words, the rulebook the desk is dressed
/// from, faces, and what plays where the party stands.
fn show_looks(host: &NativeHost, state: &mut Value, campaign: &Value) {
    use crate::catalogue_play::{place_card, portrait};
    let scenario = &campaign["scenario"];
    state["ruleset"] = campaign["ruleset"].clone();
    state["intro"] = json!(scenario["setup"].as_str().unwrap_or(""));
    let row = |list: &str, id: &Value| -> Value {
        let mut rows = scenario[list].as_array().into_iter().flatten();
        let named = |row: &&Value| row["id"] == *id || (row["id"].is_null() && row["name"] == *id);
        rows.find(named).cloned().unwrap_or_default()
    };
    for person in state["present"].as_array_mut().into_iter().flatten() {
        person["portrait"] = json!(portrait(&row("npcs", &person["id"])["portrait"]));
    }
    let seat = state["pc"]["id"].clone();
    state["pc"]["portrait"] = json!(portrait(&row("party", &seat)["portrait"]));
    if state["location"].is_object() {
        let place = place_card(&row("locations", &state["location"]["id"]));
        let scenario = scenario_path(host).unwrap_or_default();
        let find = |name: &str| {
            let file = (!name.is_empty()).then(|| media::resolve_loop(&scenario, name));
            let name = file
                .flatten()
                .and_then(|file| Some(file.file_name()?.to_str()?.to_string()));
            name.map_or(String::new(), |name| format!("/audio/{name}"))
        };
        crate::place_sounds::play(&mut state["location"], &place, &find);
    }
}

/// The last dice thrown at the table, as far as this seat may see them.
fn rolls_seen(campaign: &Value, seat: &str, role: &str) -> Option<Value> {
    let kept = &campaign["last_rolls"];
    let names = |id: &Value| {
        let rows = ["party", "encounters"].iter();
        let rows =
            rows.flat_map(|list| campaign["scenario"][*list].as_array().into_iter().flatten());
        rows.flat_map(|row| {
            std::iter::once(row).chain(row["enemies"].as_array().into_iter().flatten())
        })
        .find(|row| row["id"] == *id)
        .and_then(|row| row["name"].as_str().map(str::to_string))
    };
    let seen: Vec<Value> = kept["rolls"]
        .as_array()?
        .iter()
        .filter(|roll| {
            role == "gm"
                || match roll["visibility"].as_str() {
                    Some("gm") => false,
                    Some("owner" | "selected") => roll["owner"] == seat,
                    _ => true,
                }
        })
        .map(|roll| {
            let mut shown = roll.clone();
            let by = names(&roll["owner"]);
            let unnamed = roll["owner"]
                .as_str()
                .and_then(|id| id.strip_prefix("enemy-"));
            shown["by"] = json!(by.or_else(|| unnamed.map(str::to_string)));
            shown["says"] = json!(crate::table_facts::roll_words(roll));
            for key in ["procedure", "visibility", "owner"] {
                shown.as_object_mut().unwrap().remove(key);
            }
            shown
        })
        .collect();
    (!seen.is_empty()).then(|| json!({"number": kept["number"], "rolls": seen}))
}

pub(crate) fn authored_panel(campaign: &Value, projected: &Value, seat: &str, role: &str) -> Value {
    let pending = projected
        .get("pending")
        .or_else(|| campaign.get("pending"))
        .unwrap_or(&Value::Null);
    let kind = if role == "gm" { "gm" } else { "pc" };
    // The offers read the open question itself, not the session it stopped.
    let mut open = pending.clone();
    if open["session"]["pause"].is_object() {
        open["pause"] = open["session"]["pause"].take();
        open["session"] = Value::Null;
    }
    seat_view::view(campaign, seat, kind, &open)
        .and_then(|view| offers(&view.to_string()))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| json!({"actions": [], "resources": [], "tracks": []}))
}

fn procedure_command(body: &Value, session: &DeskSession) -> Option<Value> {
    let command_id = body
        .get("command_id")
        .or_else(|| body.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| fresh_id("cmd"));
    let kind = body.get("type").and_then(Value::as_str).unwrap_or("");
    let op = body.get("op").and_then(Value::as_str).unwrap_or("");
    if matches!(kind, "play" | "answer" | "cancel" | "end_turn" | "clock") {
        let mut command = body.clone();
        // The table says who is here and what they hold, not the page.
        if let Some(command) = command.as_object_mut() {
            command.remove("view");
        }
        command["schema"] = json!(1);
        command["id"] = json!(command_id);
        if command.get("actor").is_none() && !session.seat.is_empty() {
            command["actor"] = json!(session.seat);
        }
        return Some(command);
    }
    if kind == "kernel_action" {
        let action = body.get("action").and_then(Value::as_str).unwrap_or("");
        if action.is_empty() {
            return None;
        }
        if action == "end-turn" {
            return Some(json!({
                "type": "end_turn",
                "schema": 1,
                "id": command_id,
                "actor": session.seat,
            }));
        }
        if action == "pass-turn" {
            return Some(json!({
                "type": "end_turn",
                "schema": 1,
                "id": command_id,
                "actor": session.seat,
                "pass": true,
            }));
        }
        let mut command = json!({
            "type": "play",
            "schema": 1,
            "id": command_id,
            "procedure": action,
            "actor": session.seat,
            "inputs": body.get("inputs").cloned().unwrap_or(json!({})),
        });
        for field in ["target", "text", "picked"] {
            if let Some(value) = body.get(field) {
                command[field] = value.clone();
            }
        }
        return Some(command);
    }
    let answers = |kind: &str| {
        let mut command = json!({
            "type": kind, "schema": 1, "id": command_id, "actor": session.seat,
        });
        name_decision(&mut command, body);
        command
    };
    if kind == "procedure_answer" || op == "procedure_answer" {
        let mut command = answers("answer");
        command["choice"] = json!({"value": body.get("value").cloned().unwrap_or(Value::Null)});
        return Some(command);
    }
    if kind == "procedure_cancel" || op == "procedure_cancel" {
        return Some(answers("cancel"));
    }
    if op == "end_turn" || kind == "advance_turn" {
        return Some(json!({
            "type": "end_turn",
            "schema": 1,
            "id": command_id,
            "actor": session.seat,
        }));
    }
    None
}

/// Say which decision an answer is for, as the screen that sent it read it. The
/// rules refuse it once that decision is over, so it cannot settle the next one.
fn name_decision(command: &mut Value, body: &Value) {
    let Some(decision) = body["decision"].as_str().filter(|id| !id.is_empty()) else {
        return;
    };
    let asked = decision
        .rsplit_once('.')
        .and_then(|(id, turn)| Some((id, turn.parse::<i64>().ok()?)));
    if let Some((id, turn)) = asked {
        command["decision_id"] = json!(id);
        command["prompt_epoch"] = json!(turn);
    } else {
        command["decision_id"] = json!(decision);
    }
}

fn roster(snapshot: &Value, campaign: &Value) -> Vec<Value> {
    let claimed = snapshot.get("seats").cloned().unwrap_or(json!({}));
    party_ids(campaign)
        .into_iter()
        .map(|id| {
            let held = claimed.get(&id);
            let filled = held.is_some();
            let name = campaign["scenario"]["party"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|row| row["id"] == id.as_str())
                .and_then(|row| row["name"].as_str())
                .filter(|name| !name.trim().is_empty())
                .unwrap_or(&id);
            json!({
                "id": id,
                "name": name,
                "open": !filled,
                "filled": filled,
                "label": name,
            })
        })
        .collect()
}

/// Whether this table has seats to choose from.
fn has_party(host: &NativeHost) -> bool {
    let snapshot = host.table();
    !party_ids(campaign_of(&snapshot, &host.campaign_id)).is_empty()
}

fn party_ids(campaign: &Value) -> Vec<String> {
    for pointer in ["/seats", "/turn_order"] {
        if let Some(rows) = campaign.pointer(pointer).and_then(Value::as_array) {
            let names: Vec<String> = rows
                .iter()
                .filter_map(|row| {
                    row.as_str()
                        .map(str::to_string)
                        .or_else(|| row.get("id").and_then(Value::as_str).map(str::to_string))
                })
                .collect();
            if !names.is_empty() {
                return names;
            }
        }
    }
    Vec::new()
}

fn desk_transcript(snapshot: &Value) -> Value {
    let rows = snapshot
        .get("transcript")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    json!(rows
        .into_iter()
        .map(|mut line| {
            if line
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("")
                .is_empty()
            {
                line["role"] = json!("player");
            }
            line
        })
        .collect::<Vec<_>>())
}

fn visible_facts(view: &Value) -> Vec<Value> {
    view.get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|fact| fact.get("kind").and_then(Value::as_str) != Some("gm_secret"))
        .cloned()
        .collect()
}

fn campaign_of<'a>(snapshot: &'a Value, campaign_id: &str) -> &'a Value {
    snapshot
        .pointer(&format!("/campaigns/{campaign_id}"))
        .unwrap_or(&Value::Null)
}

fn location_name(campaign: &Value, location_id: &str) -> String {
    campaign
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(location_id))
        .and_then(|row| row.get("name").and_then(Value::as_str))
        .unwrap_or(if location_id.is_empty() {
            "Here"
        } else {
            location_id
        })
        .to_string()
}

fn location_text(campaign: &Value, location_id: &str) -> String {
    campaign
        .get("locations")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(location_id))
        .and_then(|row| row.get("description").and_then(Value::as_str))
        .unwrap_or("")
        .to_string()
}

/// The seat this request plays. The seat cookie is the client's own word, so a
/// guest plays only a seat the host recorded for that connection.
fn session_seat(host: &NativeHost, role: &str, connection_id: &str, held_seat: &str) -> String {
    claimed_seat(host, connection_id).unwrap_or_else(|| {
        if role == "host" {
            held_seat.to_string()
        } else {
            String::new()
        }
    })
}

/// Whether the player of one seat may act as another character now.
fn may_play(snapshot: &Value, campaign: &Value, own: &str, name: &str) -> bool {
    let here = |held: &str| !snapshot["connections"][held].is_null();
    let seats = snapshot["seats"].as_object();
    seats.is_some_and(|seats| crate::teams::may_play(campaign, seats, here, own, name))
}

fn claimed_seat(host: &NativeHost, connection_id: &str) -> Option<String> {
    let snapshot = host.table();
    let (own, plays) = own_seat(&snapshot, connection_id)?;
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let plays = plays.filter(|name| may_play(&snapshot, campaign, &own, name));
    Some(plays.unwrap_or(own))
}

/// The seat a connection claimed, and the other character it turned to.
fn own_seat(snapshot: &Value, connection_id: &str) -> Option<(String, Option<String>)> {
    let mut seats = snapshot["seats"].as_object()?.iter();
    let (own, held) = seats.find(|(_, held)| held["connection_id"] == connection_id)?;
    Some((own.clone(), held["plays"].as_str().map(str::to_string)))
}

fn held_token_matches(host: &NativeHost, connection_id: &str, token: &str) -> bool {
    !token.is_empty() && connection_token_of(host, connection_id).as_deref() == Some(token)
}

fn session_cookies(
    role: &str,
    table_token: &str,
    connection_id: &str,
    connection_token: &str,
    seat: &str,
    claim_id: &str,
) -> Vec<String> {
    let mut cookies = vec![
        cookie_pair("dm_token", table_token),
        cookie_pair(CONN_COOKIE, connection_id),
        cookie_pair(TOKEN_COOKIE, connection_token),
    ];
    if role == "host" {
        cookies.push(cookie_pair(GM_COOKIE, "1"));
    }
    let held_seat = if seat.is_empty() {
        String::new()
    } else {
        seat.to_string()
    };
    if !held_seat.is_empty() {
        cookies.push(cookie_pair(SEAT_COOKIE, &held_seat));
        let claim = if claim_id.is_empty() {
            format!("claim-{connection_id}")
        } else {
            claim_id.to_string()
        };
        cookies.push(cookie_pair(CLAIM_COOKIE, &claim));
    }
    cookies
}

fn connection_token_of(host: &NativeHost, connection_id: &str) -> Option<String> {
    host.table()
        .pointer(&format!("/connection_tokens/{connection_id}"))
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn revision_of(snapshot: &Value) -> i64 {
    snapshot
        .get("transcript")
        .and_then(Value::as_array)
        .map(|rows| rows.len() as i64)
        .unwrap_or(0)
        + snapshot
            .get("seats")
            .and_then(Value::as_object)
            .map(|rows| rows.len() as i64)
            .unwrap_or(0)
}

fn join_url(host: &NativeHost, http: &HttpMessage) -> String {
    host.invite(header(http, "host"), desk_port(http))
}

fn desk_port(http: &HttpMessage) -> u16 {
    header(http, "host")
        .rsplit_once(':')
        .and_then(|(_, port)| port.parse().ok())
        .unwrap_or(80)
}

fn token_role(host: &NativeHost, token: &str) -> Option<&'static str> {
    if host.host_token_matches(token) {
        Some("host")
    } else if host.guest_token_matches(token) {
        Some("guest")
    } else {
        None
    }
}

fn protocol_body() -> Value {
    let hello = ProtocolHello::current();
    json!({"schema": hello.schema, "client": hello.client})
}

/// Scenarios on disk, which one is on the table, and how a phone joins.
fn library_payload(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the table library is for the host"}),
            session.cookies.clone(),
        );
    }
    let snapshot = host.table();
    let campaign = campaign_of(&snapshot, &host.campaign_id);
    let title = campaign
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or(&host.campaign_id);
    let whole = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let running = host.scenario().map(|path| whole(&path));
    let running_file = running
        .as_deref()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .unwrap_or(&host.campaign_id)
        .to_string();
    let mut files: Vec<PathBuf> = fs::read_dir(scenarios_dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "yaml"))
        .collect();
    files.sort();
    if let Some(running) = &running {
        if running.is_file() && !files.iter().any(|path| whole(path) == *running) {
            files.push(running.clone());
        }
    }
    let mut scenarios: Vec<Value> = files
        .iter()
        .filter_map(|path| library_row(path, running.as_ref() == Some(&whole(path))))
        .collect();
    if running.is_none() {
        scenarios.push(json!({"file": running_file, "title": title, "running": true}));
    }
    let port = desk_port(http);
    let bases = crate::table_host::join_bases(header(http, "host"), port, &host.lan_ips());
    json_reply(
        200,
        json!({
            "ok": true,
            "running_file": running_file,
            "running_title": title,
            "token": host.host_token(),
            "bases": bases,
            "join_url": join_url(host, http),
            "public_url": host.public_url(),
            "scenarios": scenarios,
        }),
        session.cookies.clone(),
    )
}

/// One scenario on the shelf. A file with nowhere to start, such as a journal
/// kept beside its scenario, is left off.
fn library_row(path: &Path, running: bool) -> Option<Value> {
    let file = path.file_name()?.to_str()?;
    let (document, _) = match crate::content::import_table_file(
        &path.to_string_lossy(),
        crate::content::TABLE_KEYS,
    ) {
        Ok(read) => read,
        Err(error) => {
            return Some(json!({
                "file": file, "running": running, "error": error,
                "title": path.file_stem()?.to_str()?,
            }))
        }
    };
    let document = document?;
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let start = text(&document, "starting_location");
    let place = document["locations"]
        .as_array()?
        .iter()
        .find(|place| place["id"].as_str() == Some(start.as_str()))?;
    let ready = crate::scenario_check::issues(&document)
        .iter()
        .all(|issue| issue.starts_with("warning:"));
    ready.then(|| {
        json!({
            "file": file,
            "running": running,
            "id": text(&document, "id"),
            "title": text(&document, "title"),
            "ruleset": text(&document, "ruleset"),
            "description": text(&document, "description"),
            "setup": text(&document, "setup"),
            "start": place["name"].as_str().unwrap_or(&start),
        })
    })
}

fn gm_world(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the GM desk is for the host"}),
            session.cookies.clone(),
        );
    }
    match desk_at(host, session, http) {
        Ok((mut state, now)) => {
            add_gm_desk(host, &now, &mut state);
            json_reply(200, state, session.cookies.clone())
        }
        Err(message) => json_reply(403, json!({"error": message}), session.cookies.clone()),
    }
}

/// What only the GM's own screen shows: the desk, its tables, and every board.
fn add_gm_desk(host: &NativeHost, now: &Moment, state: &mut Value) {
    let graph = &now.graph;
    let campaign = campaign_of(&now.table, &host.campaign_id);
    let table = graph.rules(campaign);
    let mut scene = gm_desk::table_scene(campaign, graph);
    let people: Vec<&Value> = ["party", "enemies"]
        .iter()
        .flat_map(|list| table[list].as_array().into_iter().flatten())
        .collect();
    for row in scene["entities"].as_array_mut().into_iter().flatten() {
        if let Some(now) = people.iter().find(|now| now["id"] == row["id"]) {
            // Rules with no health leave the number the scenario wrote.
            for key in ["hp", "max_hp", "alive"] {
                if !now[key].is_null() {
                    row[key] = now[key].clone();
                }
            }
        }
    }
    let world = gm_desk::world(&campaign["gm_desk"], &scene);
    for (key, value) in world.as_object().into_iter().flatten() {
        if key != "positions" {
            state[key] = value.clone();
        }
    }
    add_the_table(table, state);
    for place in state["locations"].as_array_mut().into_iter().flatten() {
        if let Some(at) = place["id"]
            .as_str()
            .map(|id| world["positions"][id].clone())
        {
            place["pos"] = at;
        }
    }
    let loops: BTreeSet<String> = scenario_path(host)
        .map_or(Vec::new(), |scenario| media::list_loops(&scenario))
        .iter()
        .filter_map(|row| row["name"].as_str().or(row["id"].as_str()))
        .map(str::to_string)
        .collect();
    state["audio"] = json!(loops);
}

/// Who has what left, what they carry, and the clocks, from the table's rules.
fn add_the_table(table: &Value, state: &mut Value) {
    for place in state["locations"].as_array_mut().into_iter().flatten() {
        let now = place["id"]
            .as_str()
            .map(|id| table["places_now"][id].clone());
        for (key, value) in now.iter().filter_map(Value::as_object).flatten() {
            place[key] = value.clone();
        }
    }
    for (key, value) in table.as_object().into_iter().flatten() {
        if key != "places_now" {
            state[key] = value.clone();
        }
    }
}

fn studio_read(session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the host's library is for the host"}),
            session.cookies.clone(),
        );
    }
    if http.path == "/api/studio/asset" {
        return asset_reply(session, http);
    }
    match studio_read_body(&http.path, &http.query) {
        Ok(body) => json_reply(200, body, session.cookies.clone()),
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn studio_write(host: &NativeHost, session: &DeskSession, http: &HttpMessage) -> DeskReply {
    if session.role != "gm" {
        return json_reply(
            403,
            json!({"error": "the host's library is for the host"}),
            session.cookies.clone(),
        );
    }
    if http.path == "/api/studio/asset" {
        let path = query_decoded(&http.query, "path").unwrap_or_default();
        return match asset_file::save(&scenarios_dir(), &path, &http.raw) {
            Ok(body) => json_reply(200, body, session.cookies.clone()),
            Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
        };
    }
    let body = parse_body(http);
    if http.path == "/api/studio/scenario-remove" {
        let whole = |path: PathBuf| path.canonicalize().unwrap_or(path);
        let named = scenarios_dir().join(body["file"].as_str().unwrap_or(""));
        if host.scenario().map(whole) == Some(whole(named)) {
            return json_reply(
                400,
                json!({"error": "This table is playing that scenario. Put another one on the table before you delete it."}),
                session.cookies.clone(),
            );
        }
    }
    let written = match http.path.as_str() {
        "/api/studio/asset-copy" => asset_file::copy(&scenarios_dir(), &body),
        "/api/studio/asset-remove" => asset_file::remove(&scenarios_dir(), &body),
        "/api/studio/scenario-remove" => scenario_file::remove(&scenarios_dir(), &body),
        "/api/studio/scenario" => scenario_file::save(&scenarios_dir(), &body),
        "/api/studio/rules" => rules_file::save(&rulesets_dir(), &body),
        "/api/studio/rules-reset" => rules_file::remove(&rulesets_dir(), &body),
        "/api/studio/scenario-copy" => scenario_file::copy(&scenarios_dir(), &body),
        "/api/studio/scenario-import" => scenario_file::import(&scenarios_dir(), &body),
        _ => {
            return json_reply(
                403,
                json!({"error": "the host's library is for the host"}),
                session.cookies.clone(),
            )
        }
    };
    match written {
        Ok(body) => json_reply(200, body, session.cookies.clone()),
        Err(message) => json_reply(400, json!({"error": message}), session.cookies.clone()),
    }
}

fn asset_reply(session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let path = query_decoded(&http.query, "path").unwrap_or_default();
    match asset_file::part(&scenarios_dir(), &path, header(http, "range")) {
        Ok(part) => DeskReply {
            status: part.status,
            content_type: part.content_type.into(),
            body: part.body,
            cookies: session.cookies.clone(),
            extra: part.headers,
        },
        Err(message) => json_reply(404, json!({"error": message}), session.cookies.clone()),
    }
}

fn studio_read_body(path: &str, query: &str) -> Result<Value, String> {
    if path == "/api/studio/assets" {
        return Ok(asset_file::index(&scenarios_dir()));
    }
    if path.starts_with("/api/studio/scenarios") {
        return Ok(scenario_file::shelf(&scenarios_dir()));
    }
    if path.starts_with("/api/studio/scenario") {
        let name =
            query_decoded(query, "file").ok_or("Choose a scenario from the local library.")?;
        return scenario_file::open(&scenarios_dir(), &name);
    }
    if path.starts_with("/api/studio/pack-folder") {
        let root = query_decoded(query, "path").ok_or("Paste a folder or PDF path first.")?;
        return Ok(json!({"files": pack_folder(&root)?}));
    }
    if path.starts_with("/api/studio/pack-file") {
        let root = query_decoded(query, "path").ok_or("Paste a folder or PDF path first.")?;
        let file = query_decoded(query, "file").ok_or("Choose a pack file.")?;
        return pack_file(&root, &file);
    }
    if path.starts_with("/api/studio/rules") {
        return Ok(rules_file::shelf(&rulesets_dir()));
    }
    Ok(json!({}))
}

fn content_root() -> PathBuf {
    if let Ok(path) = std::env::var("DM_CONTENT") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
    }
    if let Ok(path) = std::env::var("DM_ENGINE_DIR") {
        let path = PathBuf::from(path);
        if path.join("scenarios").is_dir() {
            return path;
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        for candidate in [cwd.join("engine"), cwd.join("../engine"), cwd.clone()] {
            if candidate.join("scenarios").is_dir() {
                return candidate;
            }
        }
    }
    PathBuf::from("engine")
}

fn rulesets_dir() -> PathBuf {
    content_root().join("rulesets")
}

fn scenarios_dir() -> PathBuf {
    content_root().join("scenarios")
}

fn pack_folder(root: &str) -> Result<Vec<Value>, String> {
    let root = PathBuf::from(root);
    if root.components().any(|part| part.as_os_str() == "..") {
        return Err("That pack path is not allowed.".into());
    }
    let mut files = Vec::new();
    if root.is_file() {
        let name = root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file");
        files.push(json!({"path": name, "name": name, "size": root.metadata().map(|m| m.len()).unwrap_or(0)}));
        return Ok(files);
    }
    if !root.is_dir() {
        return Err(format!("Not a folder or file: {}", root.display()));
    }
    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|err| err.to_string())?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            if !path.is_file() {
                continue;
            }
            let rel = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            files.push(json!({
                "path": rel,
                "name": path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
                "size": path.metadata().map(|m| m.len()).unwrap_or(0),
            }));
        }
    }
    files.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    Ok(files)
}

fn pack_file(root: &str, rel: &str) -> Result<Value, String> {
    if rel.contains("..") || rel.starts_with('/') || rel.contains('\\') {
        return Err("That pack path is not allowed.".into());
    }
    let root_path = PathBuf::from(root);
    let path = if root_path.is_file() {
        root_path
    } else {
        root_path.join(rel)
    };
    let bytes = fs::read(&path).map_err(|err| err.to_string())?;
    if bytes.starts_with(b"%PDF") {
        return Ok(json!({"path": rel, "base64": encode_base64(&bytes)}));
    }
    match String::from_utf8(bytes) {
        Ok(text) => Ok(json!({"path": rel, "text": text})),
        Err(err) => Ok(json!({"path": rel, "base64": encode_base64(err.as_bytes())})),
    }
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let b0 = bytes[i];
        let b1 = bytes.get(i + 1).copied();
        let b2 = bytes.get(i + 2).copied();
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 3) << 4) | (b1.unwrap_or(0) >> 4)) as usize] as char);
        if b1.is_some() {
            out.push(
                TABLE[(((b1.unwrap_or(0) & 15) << 2) | (b2.unwrap_or(0) >> 6)) as usize] as char,
            );
        } else {
            out.push('=');
        }
        if b2.is_some() {
            out.push(TABLE[(b2.unwrap_or(0) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        i += 3;
    }
    out
}

fn query_decoded(query: &str, name: &str) -> Option<String> {
    let raw = query_value(query, name)?;
    Some(percent_decode(raw))
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) =
                u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or(""), 16)
            {
                out.push(hex);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn platform_relay(session: &DeskSession, http: &HttpMessage) -> DeskReply {
    let envelope = parse_body(http);
    match relay_platform(&envelope) {
        Ok(body) => json_reply(200, body, session.cookies.clone()),
        Err((status, message)) => {
            json_reply(status, json!({"error": message}), session.cookies.clone())
        }
    }
}

fn relay_platform(envelope: &Value) -> Result<Value, (u16, String)> {
    let method = envelope
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_ascii_uppercase();
    if !matches!(method.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err((403, "that method is not relayed".into()));
    }
    let url = envelope.get("url").and_then(Value::as_str).unwrap_or("");
    if !relay_allowed(url) {
        return Err((403, "only Enedi platform addresses are relayed".into()));
    }
    let agent = ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(std::time::Duration::from_secs(30))
        .build();
    let mut request = agent.request(&method, url);
    if let Some(pairs) = envelope.get("headers").and_then(Value::as_array) {
        for pair in pairs {
            let Some(items) = pair.as_array() else {
                continue;
            };
            if items.len() != 2 {
                continue;
            }
            let Some(name) = items[0].as_str() else {
                continue;
            };
            let Some(value) = items[1].as_str() else {
                continue;
            };
            if dropped_header(name) {
                continue;
            }
            request = request.set(name, value);
        }
    }
    let body = envelope
        .get("body")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .and_then(crate::platform::b64_decode);
    let reply = match body {
        Some(bytes) => request.send_bytes(&bytes),
        None => request.call(),
    };
    let response = match reply {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(_) => return Err((502, "the Enedi platform did not answer".into())),
    };
    let status = response.status();
    let headers: Vec<Value> = response
        .headers_names()
        .into_iter()
        .filter_map(|name| response.header(&name).map(|value| json!([name, value])))
        .collect();
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| (502, "the Enedi platform did not answer".into()))?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err((403, "the platform's reply is too large to relay".into()));
    }
    Ok(json!({
        "status": status,
        "headers": headers,
        "body": crate::platform::b64_encode(&bytes),
    }))
}

fn dropped_header(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "host"
            | "content-length"
            | "connection"
            | "accept-encoding"
            | "keep-alive"
            | "upgrade"
            | "te"
            | "trailer"
    )
}

fn relay_allowed(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if scheme != "https" && scheme != "http" {
        return false;
    }
    if rest.contains('@') || rest.contains("..") || rest.contains('\\') {
        return false;
    }
    platform_bases().iter().any(|base| {
        let Some((base_scheme, base_rest)) = base.split_once("://") else {
            return false;
        };
        if scheme != base_scheme {
            return false;
        }
        let (base_host, base_path) = split_host_path(base_rest);
        let (host, path) = split_host_path(rest);
        host.eq_ignore_ascii_case(base_host)
            && (path == base_path
                || path.starts_with(&format!("{base_path}/"))
                || base_path.is_empty())
    })
}

fn split_host_path(rest: &str) -> (&str, &str) {
    match rest.split_once('/') {
        Some((host, path)) => (host, path.trim_end_matches('/')),
        None => (rest, ""),
    }
}

fn platform_bases() -> Vec<String> {
    [
        (
            "DM_PLATFORM_AUTH",
            "https://ep-orange-violet-bgpbc8fe.neonauth.c-9.eu-central-1.aws.neon.tech/enedi/auth",
        ),
        (
            "DM_PLATFORM_REST",
            "https://ep-orange-violet-bgpbc8fe.apirest.c-9.eu-central-1.aws.neon.tech/enedi/rest/v1",
        ),
        (
            "DM_PLATFORM_SYNC",
            "https://br-falling-salad-bge6drs1-socialsync.compute.c-9.eu-central-1.aws.neon.tech/",
        ),
        (
            "DM_PLATFORM_SHOP",
            "https://br-falling-salad-bge6drs1-shop.compute.c-9.eu-central-1.aws.neon.tech",
        ),
    ]
    .into_iter()
    .map(|(name, fallback)| std::env::var(name).unwrap_or_else(|_| fallback.to_string()))
    .collect()
}

fn static_file(http: &HttpMessage) -> Option<DeskReply> {
    if !http.method.eq_ignore_ascii_case("GET") {
        return None;
    }
    let name = http.path.trim_start_matches('/');
    let allowed = name == "app.js"
        || name == "app_bg.wasm"
        || name.starts_with("snippets/")
        || name.ends_with(".ttf")
        || name.ends_with(".css");
    if !allowed {
        return None;
    }
    if name.contains("..") {
        return Some(DeskReply {
            status: 404,
            content_type: "text/plain; charset=utf-8".into(),
            body: b"not found".to_vec(),
            cookies: Vec::new(),
            extra: Vec::new(),
        });
    }
    let root = web_root()?;
    let Some(file) = web_file(&root.join(name)) else {
        return Some(DeskReply {
            status: 404,
            content_type: "text/plain; charset=utf-8".into(),
            body: b"not found".to_vec(),
            cookies: Vec::new(),
            extra: Vec::new(),
        });
    };
    let content_type = if name.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if name.ends_with(".wasm") {
        "application/wasm"
    } else if name.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if name.ends_with(".ttf") {
        "font/ttf"
    } else {
        "application/octet-stream"
    };
    let mut extra = vec![
        ("Cache-Control".into(), "no-cache".into()),
        ("ETag".into(), file.tag.clone()),
    ];
    let kept = header(http, "if-none-match") == file.tag;
    let zipped = header(http, "accept-encoding").contains("gzip");
    let body = if kept {
        Vec::new()
    } else if zipped {
        extra.push(("Content-Encoding".into(), "gzip".into()));
        file.zipped.clone()
    } else {
        file.plain.clone()
    };
    Some(DeskReply {
        status: if kept { 304 } else { 200 },
        content_type: content_type.into(),
        body,
        cookies: Vec::new(),
        extra,
    })
}

/// One file of Studio's browser build, ready to send.
struct WebFile {
    changed: Option<std::time::SystemTime>,
    tag: String,
    plain: Vec<u8>,
    zipped: Vec<u8>,
}

/// A phone asks for these on each visit, so each is read and packed once, until
/// a new build replaces it.
fn web_file(path: &Path) -> Option<Arc<WebFile>> {
    static READY: Mutex<BTreeMap<PathBuf, Arc<WebFile>>> = Mutex::new(BTreeMap::new());
    let changed = fs::metadata(path).ok()?.modified().ok();
    let mut ready = READY.lock().unwrap_or_else(|held| held.into_inner());
    if let Some(file) = ready.get(path).filter(|file| file.changed == changed) {
        return Some(Arc::clone(file));
    }
    let plain = fs::read(path).ok()?;
    let mut zip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut zip, &plain).ok()?;
    let file = Arc::new(WebFile {
        changed,
        tag: format!("\"{:x}\"", Sha256::digest(&plain)),
        zipped: zip.finish().ok()?,
        plain,
    });
    ready.insert(path.to_path_buf(), Arc::clone(&file));
    Some(file)
}

pub fn web_root() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("DM_STUDIO_WEB") {
        if path.is_empty() {
            return None;
        }
        let root = PathBuf::from(path);
        if desk_ready(&root) {
            return Some(root);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("studio-web"));
            candidates.push(dir.join("../Resources/engine/studio-web"));
            candidates.push(dir.join("../../studio/target/web"));
            candidates.push(dir.join("../../../studio/target/web"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("studio/target/web"));
        candidates.push(cwd.join("../studio/target/web"));
        candidates.push(cwd.join("target/web"));
    }
    candidates.into_iter().find(|root| desk_ready(root))
}

fn desk_ready(root: &Path) -> bool {
    root.join("index.html").is_file() && root.join("app_bg.wasm").is_file()
}

fn parse_body(http: &HttpMessage) -> Value {
    serde_json::from_str(http.body.trim()).unwrap_or(json!({}))
}

fn header<'a>(http: &'a HttpMessage, name: &str) -> &'a str {
    http.headers
        .lines()
        .find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then_some(value.trim())
        })
        .unwrap_or("")
}

fn cookie_named<'a>(header: &'a str, name: &str) -> &'a str {
    for part in header.split(';') {
        let part = part.trim();
        if let Some(value) = part.strip_prefix(&format!("{name}=")) {
            return value;
        }
    }
    ""
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name && !value.is_empty()).then_some(value)
    })
}

fn cookie_pair(name: &str, value: &str) -> String {
    format!("{name}={value}; HttpOnly; Path=/; SameSite=Lax")
}

fn clear_cookie(name: &str) -> String {
    format!("{name}=; HttpOnly; Path=/; SameSite=Lax; Max-Age=0")
}

fn json_reply(status: u16, body: Value, cookies: Vec<String>) -> DeskReply {
    DeskReply {
        status,
        content_type: "application/json; charset=utf-8".into(),
        body: body.to_string().into_bytes(),
        cookies,
        extra: Vec::new(),
    }
}

fn html(status: u16, body: &str, cookies: Vec<String>) -> DeskReply {
    DeskReply {
        status,
        content_type: "text/html; charset=utf-8".into(),
        body: body.as_bytes().to_vec(),
        cookies,
        extra: Vec::new(),
    }
}

fn strip_secrets(value: &mut Value, gm: bool) {
    match value {
        Value::Object(map) => {
            // A book may name its own tokens, such as map counters.
            if map
                .get("tokens")
                .is_some_and(|tokens| tokens["host"].is_string() || tokens["guest"].is_string())
            {
                map.remove("tokens");
            }
            map.remove("connection_tokens");
            map.remove("host_token");
            map.remove("guest_token");
            if !gm {
                map.remove("secret");
                map.remove("receipts");
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    strip_secrets(child, gm);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                strip_secrets(item, gm);
            }
        }
        _ => {}
    }
}

fn session_clone(session: &DeskSession) -> DeskSession {
    DeskSession {
        connection_id: session.connection_id.clone(),
        connection_token: session.connection_token.clone(),
        role: session.role.clone(),
        seat: session.seat.clone(),
        claim_id: session.claim_id.clone(),
        cookies: session.cookies.clone(),
    }
}

pub(crate) fn fresh_id(prefix: &str) -> String {
    let mut bytes = [0u8; 8];
    let _ = getrandom::getrandom(&mut bytes);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{prefix}-{hex}")
}

const DENIED_PAGE: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Join table</title>
<style>
  html, body { margin: 0; min-height: 100%; background: #F5E8D0; color: #181511; }
  body { font: 17px/1.45 Alegreya, Georgia, serif; max-width: 28rem; margin: 0 auto; padding: 2rem 1.25rem 3rem; }
  h1 { font-family: "IM Fell English", Georgia, serif; font-weight: 400; font-size: 2rem; margin: 0 0 0.4rem; }
</style>
</head>
<body>
  <h1>Join the table</h1>
  <p>That invite does not open this table. Open the tokenised URL printed by the server.</p>
</body>
</html>
"##;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_says_which_decision_it_is_for() {
        let session = DeskSession::default();
        let sent = |body: Value| procedure_command(&body, &session).unwrap();
        let answer = sent(json!({"op": "procedure_answer", "decision": "d-toll.3", "value": 1}));
        assert_eq!(answer["decision_id"], "d-toll");
        assert_eq!(answer["prompt_epoch"], 3);
        let cancel = sent(json!({"op": "procedure_cancel", "decision": "gone"}));
        assert_eq!(cancel["decision_id"], "gone");
        assert!(cancel.get("prompt_epoch").is_none());
        let unnamed = sent(json!({"op": "procedure_answer", "value": 1}));
        assert!(unnamed.get("decision_id").is_none());
    }

    #[test]
    fn dice_reach_only_the_seats_that_may_see_them() {
        let roll = |owner: &str, visibility: &str, total: i64| {
            json!({"procedure": "look", "owner": owner, "visibility": visibility, "total": total,
                "against": 9})
        };
        let campaign = json!({
            "scenario": {"party": [{"id": "ada", "name": "Ada"}, {"id": "bo", "name": "Bo"}]},
            "last_rolls": {"number": 3, "rolls": [
                roll("ada", "public", 11), roll("ada", "owner", 12), roll("ada", "gm", 13),
            ]},
        });
        let says = |seat: &str, role: &str| -> Vec<String> {
            let seen = rolls_seen(&campaign, seat, role).unwrap();
            assert_eq!(seen["number"], 3);
            let rows = seen["rolls"].as_array().unwrap().iter();
            rows.map(|row| {
                assert_eq!(row["by"], "Ada");
                assert!(row.get("procedure").is_none() && row.get("visibility").is_none());
                row["says"].as_str().unwrap().to_string()
            })
            .collect()
        };
        let line = |total: i64| format!("Total {total} · against 9");
        assert_eq!(says("bo", "player"), [line(11)]);
        assert_eq!(says("ada", "player"), [line(11), line(12)]);
        assert_eq!(says("", "gm"), [line(11), line(12), line(13)]);
        // The campaign a player's desk reads holds none of it.
        let sent = crate::session_host::project_campaign(&campaign, "bo", "player");
        assert!(sent.get("last_rolls").is_none());
    }
}
