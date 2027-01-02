//! Studio launch and management of the native table host.
//!
//! Play starts `enedi_host`. Tokens travel in the environment, never on the
//! command line. Join, authentication, lobby, saved sessions, cancellation,
//! and shutdown stay on that host. A player payload is the host projection.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use enedi_core::campaign_backup;
use enedi_core::library::{self, Installed, Shelf};
use enedi_core::packages::{Pin, campaign_pin, move_saved_campaign, record_pin};
use enedi_core::scenario_seed::{campaign_from_scenario, scenario_is_catalog};
use serde_json::{Value, json};

use crate::table::{Desk, Launch};

static CANCEL: AtomicBool = AtomicBool::new(false);

#[derive(Clone)]
pub struct NativeSeat {
    pub connection_id: String,
    pub connection_token: String,
    pub role: String,
    pub campaign_id: String,
    pub join_url: String,
    pub table_token: String,
    /// Nobody else can join, so this computer plays any seat at the table.
    pub solo: bool,
}

fn seats() -> &'static Mutex<BTreeMap<(u16, String), NativeSeat>> {
    static SEATS: OnceLock<Mutex<BTreeMap<(u16, String), NativeSeat>>> = OnceLock::new();
    SEATS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

pub fn seat_for(port: u16, gm: bool) -> Option<NativeSeat> {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .iter()
        .find(|((held, _), seat)| *held == port && (seat.role == "gm") == gm)
        .map(|(_, seat)| seat.clone())
}

pub fn seat_for_token(port: u16, token: &str) -> Option<NativeSeat> {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .iter()
        .find(|((held, _), seat)| *held == port && seat.connection_token == token)
        .map(|(_, seat)| seat.clone())
}

pub fn seat_for_desk(port: u16, token: &str, gm: bool) -> Option<NativeSeat> {
    if gm {
        seat_for(port, true)
    } else {
        seat_for_token(port, token)
    }
}

pub fn remember(port: u16, seat: NativeSeat) {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert((port, seat.connection_id.clone()), seat);
}

pub fn forget(port: u16, gm: bool) {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .retain(|(held, _), seat| !(*held == port && (seat.role == "gm") == gm));
}

pub fn forget_token(port: u16, token: &str) {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .retain(|(held, _), seat| !(*held == port && seat.connection_token == token));
}

pub fn forget_port(port: u16) {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .retain(|(held, _), _| *held != port);
}

pub fn cancel_start() {
    CANCEL.store(true, Ordering::SeqCst);
}

pub fn host_binary() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var("ENEDI_HOST") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Ok(path);
        }
        return Err("ENEDI_HOST does not name the native host binary.".into());
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for name in ["enedi_host", "enedi_host.exe"] {
                let beside = dir.join(name);
                if beside.is_file() {
                    return Ok(beside);
                }
            }
        }
    }
    let root = crate::hold::source_tree();
    for rel in [
        "core/target/debug/enedi_host",
        "core/target/release/enedi_host",
        "target/debug/enedi_host",
        "target/release/enedi_host",
    ] {
        let path = root.join(rel);
        if path.is_file() {
            return Ok(path);
        }
        let path = root.join("..").join(rel);
        if path.is_file() {
            return Ok(path);
        }
    }
    Err("The native host binary is missing. Build enedi_host before starting a table.".into())
}

/// The chosen GM, in the settings the host reads. A blank field
/// leaves the usual choice. The key goes this way because arguments are visible
/// to every program on the computer.
fn ai_env(launch: &Launch) -> Vec<(&'static str, String)> {
    if launch.manual {
        return vec![("DM_TABLE_MANUAL", "1".into())];
    }
    let openai = launch.provider == "openai";
    let mut env = vec![
        ("DM_TABLE_MANUAL", String::new()),
        ("DM_PROVIDER", launch.provider.clone()),
        ("DM_DECIDER_MODEL", launch.decider.clone()),
        ("DM_OLLAMA_URL", launch.ollama_url.clone()),
    ];
    if openai {
        env.push(("DM_OPENAI_MODEL", launch.model.clone()));
        env.push(("DM_OPENAI_URL", launch.api_url.clone()));
        env.push(("DM_OPENAI_KEY", launch.api_key.clone()));
    } else {
        env.push(("DM_MODEL", launch.model.clone()));
        env.push(("DM_NARRATOR_MODEL", launch.model.clone()));
    }
    env.retain(|(name, value)| *name == "DM_TABLE_MANUAL" || !value.is_empty());
    env
}

pub fn native_host_args(
    database: &str,
    campaign_id: &str,
    bind: &str,
    seed: Option<&str>,
    reset: bool,
) -> Vec<String> {
    let mut args = vec![
        "--db".to_string(),
        database.to_string(),
        "--campaign".to_string(),
        campaign_id.to_string(),
        "--bind".to_string(),
        bind.to_string(),
    ];
    if let Some(seed) = seed {
        args.push("--seed".into());
        args.push(seed.to_string());
    }
    if reset {
        args.push("--reset".into());
    }
    args
}

pub fn native_host_args_for(
    database: &str,
    campaign_id: &str,
    bind: &str,
    seed: Option<&str>,
    scenario: Option<&str>,
    reset: bool,
) -> Vec<String> {
    let mut args = native_host_args(database, campaign_id, bind, seed, reset);
    if let Some(scenario) = scenario {
        args.push("--scenario".into());
        args.push(scenario.to_string());
    }
    args
}

pub fn start(
    file: &str,
    scenario_id: &str,
    launch: &Launch,
    fresh: bool,
    database: &str,
) -> Result<Desk, String> {
    start_from(
        file,
        scenario_id,
        launch,
        fresh,
        database,
        &crate::store::load_installed(),
        &crate::store::shelf(),
    )
}

fn start_from(
    file: &str,
    scenario_id: &str,
    launch: &Launch,
    fresh: bool,
    database: &str,
    installed: &[Installed],
    shelf: &Shelf,
) -> Result<Desk, String> {
    CANCEL.store(false, Ordering::SeqCst);
    let scenario = shelf.scenarios.join(file);
    if !scenario.is_file() && !Path::new(file).is_file() {
        return Err(format!("{file} is not in the scenario folder."));
    }
    let scenario_path = if scenario.is_file() {
        scenario
    } else {
        PathBuf::from(file)
    };
    let campaign_id = if scenario_id.is_empty() {
        "table".to_string()
    } else {
        scenario_id.to_string()
    };
    if !fresh {
        enedi_core::catalogue_play::live::refuse_old(&scenario_path, database, &campaign_id)?;
    }
    let current = library::current_pin(file, installed);
    let saved = (!fresh)
        .then(|| library::saved_campaign(database, &campaign_id))
        .flatten();
    let content = PathBuf::from(format!("{database}.{campaign_id}.content"));
    let held = saved.as_ref().and_then(campaign_pin);
    if let (Some(_), None, Some(current)) = (&saved, &held, &current) {
        record_pin(database, &campaign_id, current)?;
    }
    let pin = held.or(current);
    let pinned = match &pin {
        Some(pin) => library::pinned_content(shelf, installed, pin, &content)?,
        None => None,
    };
    let table_content = pinned.is_some().then_some(content);
    let scenario_path = pinned.unwrap_or(scenario_path);
    prepare_campaign(database, &campaign_id, &scenario_path, pin.as_ref(), fresh)?;
    let (host_token, guest_token) = if fresh {
        (
            crate::table::private_token()?,
            crate::table::private_token()?,
        )
    } else if let Some(tokens) = saved_table_tokens(database, &campaign_id) {
        tokens
    } else {
        (
            crate::table::private_token()?,
            crate::table::private_token()?,
        )
    };
    let bind = format!("{}:0", enedi_core::table_host::bind_host(launch.lan));
    let binary = host_binary()?;
    let seed = seed_path(database, &campaign_id);
    let scenario_arg = scenario_path.to_string_lossy().into_owned();
    let mut command = Command::new(&binary);
    command
        .args(native_host_args_for(
            database,
            &campaign_id,
            &bind,
            seed.to_str(),
            Some(&scenario_arg),
            fresh,
        ))
        .env("ENEDI_HOST_TOKEN", &host_token)
        .env("ENEDI_GUEST_TOKEN", &guest_token)
        // The host ends when this pipe closes, however Studio went away.
        .env("ENEDI_HOST_OWNED", "1")
        .stdin(Stdio::piped())
        .env("DM_ENGINE_DIR", crate::hold::engine_root())
        .env("DM_CONTENT", crate::hold::content_root())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    for (name, value) in ai_env(launch) {
        command.env(name, value);
    }
    if let Some(content) = table_content {
        command.env("ENEDI_TABLE_CONTENT", content);
    }
    if let Some(web) = studio_web_dir() {
        command.env("DM_STUDIO_WEB", web);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // No console window opens for the host.
        command.creation_flags(0x0800_0000);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("The native host did not start: {err}"))?;
    let log = std::sync::Arc::new(Mutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let log = std::sync::Arc::clone(&log);
        thread::spawn(move || {
            // Read to the end whatever it says, or the host would stop at a full pipe.
            for line in BufReader::new(stderr).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&line);
                let line = line.trim_end();
                crate::problems::note(&format!("table: {line}"));
                if let Ok(mut held) = log.lock() {
                    held.push_str(line);
                    held.push('\n');
                }
            }
        });
    }
    let addr = wait_for_host(&mut child, &log)?;
    let port = addr.port();
    let auth = post(
        port,
        &json!({
            "op": "authenticate",
            "connection_id": "studio-gm",
            "token": host_token,
        }),
    )?;
    if auth.get("ok") != Some(&json!(true)) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(auth
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The native host refused the Studio connection.")
            .to_string());
    }
    let connection_token = auth
        .get("connection_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let attached = post(
        port,
        &json!({
            "op": "attach",
            "connection_id": "studio-gm",
            "connection_token": connection_token,
            "campaign_id": campaign_id,
        }),
    )?;
    if attached.get("ok") != Some(&json!(true)) {
        let _ = child.kill();
        let _ = child.wait();
        return Err(attached
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The native host did not attach the saved campaign.")
            .to_string());
    }
    let join_url = guest_invite(port, launch.lan, &guest_token);
    remember(
        port,
        NativeSeat {
            connection_id: "studio-gm".into(),
            connection_token,
            role: "gm".into(),
            campaign_id: campaign_id.clone(),
            join_url,
            table_token: host_token.clone(),
            solo: !launch.lan,
        },
    );
    Ok(Desk::native(
        campaign_id,
        port,
        host_token,
        child,
        launch.clone(),
        log,
    ))
}

pub fn join(invite: &str) -> Result<Desk, String> {
    let (port, token) = crate::table::parse_local_invite(invite)?;
    let connection_id = format!(
        "guest-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0)
    );
    let joined = post(
        port,
        &json!({
            "op": "join",
            "connection_id": connection_id,
            "token": token,
        }),
    )?;
    if joined.get("ok") != Some(&json!(true)) {
        return Err(joined
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("That link is not a Studio guest invite.")
            .to_string());
    }
    let connection_token = joined
        .get("connection_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if connection_token.is_empty() {
        return Err("The native host did not bind this guest connection.".into());
    }
    let campaign_id = joined
        .get("campaign_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    remember(
        port,
        NativeSeat {
            connection_id,
            connection_token: connection_token.clone(),
            role: "player".into(),
            campaign_id: campaign_id.clone(),
            join_url: invite.to_string(),
            table_token: token.to_string(),
            solo: false,
        },
    );
    Ok(Desk::guest_native(campaign_id, port, connection_token))
}

pub fn looks_native(port: u16) -> bool {
    seats()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .keys()
        .any(|(held, _)| *held == port)
}

pub fn project(port: u16, gm: bool) -> Result<Value, String> {
    project_seat(
        seat_for(port, gm).ok_or_else(|| "This desk is not on the native host.".to_string())?,
        port,
    )
}

pub fn project_desk(port: u16, token: &str, gm: bool) -> Result<Value, String> {
    project_seat(
        seat_for_desk(port, token, gm)
            .ok_or_else(|| "This desk is not on the native host.".to_string())?,
        port,
    )
}

fn project_seat(seat: NativeSeat, port: u16) -> Result<Value, String> {
    let projected = post(
        port,
        &json!({
            "op": "project",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
        }),
    )?;
    if projected.get("ok") != Some(&json!(true)) {
        return Err(projected
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The native host refused this view.")
            .to_string());
    }
    let lobby = post(
        port,
        &json!({
            "op": "lobby",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
        }),
    )
    .unwrap_or(json!({}));
    Ok(desk_state(&seat, &projected, &lobby))
}

pub fn reconnect_guest(
    port: u16,
    guest_token: &str,
    connection_id: &str,
    seat: &str,
    claim_id: &str,
) -> Result<Desk, String> {
    let joined = post(
        port,
        &json!({
            "op": "join",
            "connection_id": connection_id,
            "token": guest_token,
            "seat": seat,
            "claim_id": claim_id,
        }),
    )?;
    if joined.get("ok") == Some(&json!(true)) {
        return remember_guest(port, connection_id, &joined, seat, guest_token);
    }
    let recovered = post(
        port,
        &json!({
            "op": "reconnect",
            "connection_id": connection_id,
            "seat": seat,
            "claim_id": claim_id,
            "token": guest_token,
        }),
    )?;
    if recovered.get("ok") != Some(&json!(true)) {
        return Err(recovered
            .get("message")
            .and_then(Value::as_str)
            .or_else(|| joined.get("message").and_then(Value::as_str))
            .unwrap_or("That seat could not reconnect.")
            .to_string());
    }
    remember_guest(port, connection_id, &recovered, seat, guest_token)
}

fn remember_guest(
    port: u16,
    connection_id: &str,
    reply: &Value,
    _seat: &str,
    table_token: &str,
) -> Result<Desk, String> {
    let connection_token = reply
        .get("connection_token")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if connection_token.is_empty() {
        return Err("The native host did not bind this guest connection.".into());
    }
    let gm_campaign = seat_for(port, true).map(|gm| gm.campaign_id);
    let campaign_id = reply
        .get("campaign_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or(gm_campaign)
        .unwrap_or_default();
    remember(
        port,
        NativeSeat {
            connection_id: connection_id.to_string(),
            connection_token: connection_token.clone(),
            role: "player".into(),
            campaign_id: campaign_id.clone(),
            join_url: String::new(),
            table_token: table_token.to_string(),
            solo: false,
        },
    );
    Ok(Desk::guest_native(campaign_id, port, connection_token))
}

pub fn act(port: u16, gm: bool, path: &str, body: &Value) -> Result<Value, String> {
    act_seat(
        seat_for(port, gm).ok_or_else(|| "This desk is not on the native host.".to_string())?,
        port,
        path,
        body,
    )
}

pub fn act_desk(
    port: u16,
    token: &str,
    gm: bool,
    path: &str,
    body: &Value,
) -> Result<Value, String> {
    act_seat(
        seat_for_desk(port, token, gm)
            .ok_or_else(|| "This desk is not on the native host.".to_string())?,
        port,
        path,
        body,
    )
}

fn procedure_body(body: &Value) -> bool {
    matches!(
        body.get("type").and_then(Value::as_str),
        Some("play" | "answer" | "cancel" | "end_turn")
    ) || body.get("procedure").is_some()
}

fn act_seat(seat: NativeSeat, port: u16, path: &str, body: &Value) -> Result<Value, String> {
    let request = match path {
        "/api/seats/claim" => json!({
            "op": "claim",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
            "seat": body.get("seat").or_else(|| body.get("id")).cloned().unwrap_or(Value::Null),
            "claim_id": body.get("claim_id").cloned().unwrap_or(json!(seat.connection_id)),
        }),
        _ if procedure_body(body) => json!({
            "op": "submit",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
            "command": body,
        }),
        _ => {
            return desk_http(
                port,
                &seat.connection_token,
                seat.role == "gm",
                "POST",
                path,
                Some(body),
            );
        }
    };
    let reply = post(port, &request)?;
    if reply.get("ok") != Some(&json!(true)) {
        return Err(reply
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("The native host refused that action.")
            .to_string());
    }
    project_seat(seat, port)
}

fn cookie_jars() -> &'static Mutex<BTreeMap<(u16, String), String>> {
    static JARS: OnceLock<Mutex<BTreeMap<(u16, String), String>>> = OnceLock::new();
    JARS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn desk_cookie_token(port: u16, token: &str) -> String {
    seat_for_token(port, token)
        .map(|seat| seat.table_token)
        .filter(|table| !table.is_empty())
        .unwrap_or_else(|| token.to_string())
}

fn stored_cookie(port: u16, token: &str, gm: bool) -> String {
    let table = desk_cookie_token(port, token);
    let held = cookie_jars()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .get(&(port, token.to_string()))
        .cloned()
        .unwrap_or_default();
    if held.is_empty() {
        let mut cookie = if gm {
            format!("dm_token={table}; dm_gm=1")
        } else {
            format!("dm_token={table}")
        };
        if let Some(seat) = seat_for_token(port, token) {
            cookie.push_str(&format!(
                "; enedi_conn={}; enedi_token={}",
                seat.connection_id, seat.connection_token
            ));
        }
        cookie
    } else {
        held
    }
}

fn remember_cookies(port: u16, token: &str, reply: &str) {
    let mut jar = stored_cookie(port, token, false);
    for line in reply.lines() {
        let Some(pair) = line
            .strip_prefix("Set-Cookie: ")
            .or_else(|| line.strip_prefix("set-cookie: "))
        else {
            continue;
        };
        let Some((name, rest)) = pair.split_once('=') else {
            continue;
        };
        let value = rest.split(';').next().unwrap_or("");
        let key = format!("{name}=");
        if let Some(start) = jar.find(&key) {
            let end = jar[start..]
                .find(';')
                .map(|offset| start + offset)
                .unwrap_or(jar.len());
            jar.replace_range(start..end, &format!("{name}={value}"));
        } else if jar.is_empty() {
            jar = format!("{name}={value}");
        } else {
            jar.push_str(&format!("; {name}={value}"));
        }
    }
    cookie_jars()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .insert((port, token.to_string()), jar);
}

/// Requests only the host may make. The player's screen still sends some, such as New game.
fn host_request(path: &str) -> bool {
    [
        "/api/gm/",
        "/api/studio/",
        "/api/scenario",
        "/api/library",
        "/api/platform",
        "/api/reset",
        "/api/launch",
        "/api/invite/",
        "/api/audio",
        "/api/portraits",
    ]
    .iter()
    .any(|start| path.starts_with(start))
}

/// The table this computer runs, when `token` is its host token.
fn hosted_table(port: u16, token: &str) -> Option<NativeSeat> {
    seat_for(port, true).filter(|seat| seat.table_token == token)
}

fn invite_token(link: &str) -> Option<&str> {
    let (_, token) = link.split_once("?k=")?;
    Some(token.split('&').next().unwrap_or(token)).filter(|token| !token.is_empty())
}

/// Read or change a table this Studio is at.
///
/// The host's token always gets the GM's view, which holds what a player must
/// not see. So the player's screen of a table this computer runs joins it as a
/// player does, beside the GM's own connection.
pub fn desk_http(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let hosted = hosted_table(port, token).filter(|_| !gm && !host_request(path));
    let Some(table) = hosted else {
        return exchange(port, token, gm, method, path, body);
    };
    // A new invite replaces the link the table started with.
    let link = exchange(port, token, true, "GET", "/api/seats", None)
        .ok()
        .and_then(|seats| seats["join_url"].as_str().map(str::to_owned));
    let player = link
        .as_deref()
        .and_then(invite_token)
        .or_else(|| invite_token(&table.join_url))
        .ok_or_else(|| "The table has no player link.".to_string())?;
    if path == "/api/seats/claim" {
        let body = body.cloned().unwrap_or(Value::Null);
        let seat = body["seat"].as_str().unwrap_or("");
        return take_seat(port, token, player, seat, body["resume"] == json!(true));
    }
    let reply = exchange(port, player, false, method, path, body)?;
    if table.solo && path == "/api/state" && reply["seated"] == json!(false) {
        if let Some([only]) = reply["seats"].as_array().map(Vec::as_slice) {
            let seat = only["id"].as_str().unwrap_or("");
            // The seat picker says why when the seat cannot be taken.
            return take_seat(port, token, player, seat, true).or(Ok(reply));
        }
    }
    Ok(reply)
}

/// Sit down as a player. `resume` frees the seat first when an earlier visit still holds it.
fn take_seat(
    port: u16,
    host: &str,
    player: &str,
    seat: &str,
    resume: bool,
) -> Result<Value, String> {
    let body = json!({"seat": seat});
    let claim = || exchange(port, player, false, "POST", "/api/seats/claim", Some(&body));
    let claimed = claim();
    if claimed.is_ok() || !resume {
        return claimed;
    }
    exchange(port, host, true, "POST", "/api/seats/release", Some(&body))?;
    claim()
}

fn exchange(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> Result<Value, String> {
    let payload = body.map(Value::to_string).unwrap_or_default();
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|err| format!("The native host did not answer: {err}"))?;
    stream
        // A turn lasts as long as the model takes. The host gives up at 120 s.
        .set_read_timeout(Some(Duration::from_secs(if path == "/api/turn" {
            150
        } else {
            20
        })))
        .map_err(|err| err.to_string())?;
    let cookie = stored_cookie(port, token, gm);
    let request = if payload.is_empty() {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        )
    } else {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    };
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|err| err.to_string())?;
    remember_cookies(port, token, &reply);
    let body = reply
        .split("\r\n\r\n")
        .nth(1)
        .ok_or_else(|| "The native host sent an unreadable reply.".to_string())?;
    let value: Value = serde_json::from_str(body.trim()).unwrap_or(json!({"error": body}));
    if reply.starts_with("HTTP/1.1 200") {
        Ok(value)
    } else {
        Err(value
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The native host refused that action.")
            .to_string())
    }
}

pub fn shutdown_host(port: u16, child: &mut Child) {
    if let Some(seat) = seat_for(port, true) {
        if seat.role == "gm" {
            let _ = post(
                port,
                &json!({
                    "op": "shutdown",
                    "connection_id": seat.connection_id,
                    "connection_token": seat.connection_token,
                }),
            );
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    forget_port(port);
}

fn desk_state(seat: &NativeSeat, projected: &Value, lobby: &Value) -> Value {
    let mut state = projected.get("view").cloned().unwrap_or_else(|| json!({}));
    if let Some(object) = state.as_object_mut() {
        object.insert("campaign_id".into(), json!(seat.campaign_id));
        object.insert("join_url".into(), json!(seat.join_url));
        object.insert(
            "access".into(),
            json!(if seat.role == "gm" { "gm" } else { "guest" }),
        );
        if let Some(rows) = lobby.get("lobby") {
            object.insert("lobby".into(), rows.clone());
        }
        if let Some(rows) = lobby.get("seats") {
            object.insert("claimed_seats".into(), rows.clone());
        }
        if let Some(order) = lobby.get("turn_order") {
            object.insert("turn_order".into(), order.clone());
        }
        object.remove("tokens");
        object.remove("connection_tokens");
        object.remove("host_token");
        object.remove("guest_token");
        if seat.role != "gm" {
            object.remove("secret");
        }
    }
    state
}

fn prepare_campaign(
    database: &str,
    campaign_id: &str,
    scenario: &Path,
    pin: Option<&Pin>,
    fresh: bool,
) -> Result<(), String> {
    let mut campaign = campaign_from_scenario(scenario, campaign_id)?;
    if let Some(pin) = pin {
        campaign["package"] = json!(pin);
    }
    if fresh {
        let title = campaign["title"].as_str().unwrap_or(campaign_id);
        let folder = campaign_backup::folder_beside(database);
        campaign_backup::keep_before_new(database, campaign_id, title, &folder)?;
    }
    let seed = seed_path(database, campaign_id);
    if let Some(parent) = seed.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    std::fs::write(&seed, campaign.to_string()).map_err(|err| err.to_string())?;
    let mut store = enedi_core::store::Store::open(database).map_err(|err| err.to_string())?;
    // A row with pinned rules is a built-in game from before those had a file of
    // their own. A new game starts in that file, so the old one stays here. A game
    // that plays by its rulebook starts here, in the old one's place.
    let by_the_book = campaign["document"]["procedures"]
        .as_array()
        .is_some_and(|rows| !rows.is_empty());
    let (saved, old_game) = match store.load_snapshot(campaign_id) {
        Ok(saved) if by_the_book && fresh && saved["runtime"].is_object() => {
            campaign_backup::make_room(database, campaign_id)?;
            (false, false)
        }
        Ok(saved) => (true, saved["runtime"].is_object()),
        Err(_) => (false, false),
    };
    if !saved || (fresh && !old_game) {
        store
            .save_snapshot(&campaign)
            .map_err(|err| err.to_string())?;
    }
    if fresh {
        store
            .clear_session_host(campaign_id)
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Move a saved campaign to the installed version of its scenario.
pub fn upgrade_campaign(
    database: &str,
    row: &Installed,
    installed: &[Installed],
    shelf: &Shelf,
) -> Result<(), String> {
    let pin = library::current_pin(&row.file, installed)
        .ok_or("That scenario is not in your library.")?;
    let next = campaign_from_scenario(&shelf.scenarios.join(&row.file), &row.local_id)?;
    move_saved_campaign(database, &row.local_id, &next, &pin)
}

fn seed_path(database: &str, campaign_id: &str) -> PathBuf {
    PathBuf::from(format!("{database}.{campaign_id}.seed.json"))
}

fn studio_web_dir() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("DM_STUDIO_WEB") {
        let path = PathBuf::from(path);
        if path.join("index.html").is_file() && path.join("app_bg.wasm").is_file() {
            return Some(path);
        }
    }
    let root = crate::hold::source_tree();
    for rel in ["target/web", "../studio/target/web"] {
        let path = root.join(rel);
        if path.join("index.html").is_file() && path.join("app_bg.wasm").is_file() {
            return Some(path);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in [
                "studio-web",
                "../Resources/engine/studio-web",
                "../../studio/target/web",
            ] {
                let path = dir.join(rel);
                if path.join("index.html").is_file() && path.join("app_bg.wasm").is_file() {
                    return Some(path);
                }
            }
        }
    }
    None
}

fn saved_table_tokens(database: &str, campaign_id: &str) -> Option<(String, String)> {
    let store = enedi_core::store::Store::open(database).ok()?;
    let raw = store.load_session_host(campaign_id).ok()??;
    let state: Value = serde_json::from_str(&raw).ok()?;
    let host = state
        .pointer("/tokens/host")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())?
        .to_string();
    let guest = state
        .pointer("/tokens/guest")
        .and_then(Value::as_str)
        .filter(|token| !token.is_empty())?
        .to_string();
    Some((host, guest))
}

pub fn hosts_scenario(file: &str) -> bool {
    let scenario = crate::hold::scenarios_dir().join(file);
    let path = if scenario.is_file() {
        scenario
    } else {
        PathBuf::from(file)
    };
    scenario_is_catalog(&path).is_ok_and(|catalog| !catalog)
}

fn guest_invite(port: u16, lan: bool, guest_token: &str) -> String {
    let host = if lan {
        enedi_core::table_host::lan_ips()
            .into_iter()
            .next()
            .unwrap_or_else(|| "127.0.0.1".into())
    } else {
        "127.0.0.1".into()
    };
    format!("http://{host}:{port}/join?k={guest_token}")
}

fn wait_for_host(
    child: &mut Child,
    log: &std::sync::Arc<Mutex<String>>,
) -> Result<std::net::SocketAddr, String> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "The native host did not open a status line.".to_string())?;
    let (tx, rx) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => break,
                Ok(_) => {
                    if tx.send(line.clone()).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if CANCEL.load(Ordering::SeqCst) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The native host start was cancelled.".into());
        }
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            let detail = log
                .lock()
                .ok()
                .and_then(|text| {
                    text.lines()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("the native host stopped ({status})"));
            return Err(detail);
        }
        if let Ok(line) = rx.recv_timeout(Duration::from_millis(50)) {
            if line.starts_with("enedi-host ") {
                let addr = line.trim().trim_start_matches("enedi-host ");
                return addr
                    .parse()
                    .map_err(|_| "The native host printed an unreadable address.".to_string());
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The native host did not open a port.".into());
        }
    }
}

pub fn post(port: u16, body: &Value) -> Result<Value, String> {
    let payload = body.to_string();
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|err| format!("The native host did not answer: {err}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|err| err.to_string())?;
    let request = format!(
        "POST / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|err| err.to_string())?;
    let mut reply = String::new();
    stream
        .read_to_string(&mut reply)
        .map_err(|err| err.to_string())?;
    let payload = reply.split("\r\n\r\n").nth(1).unwrap_or("");
    serde_json::from_str(payload)
        .map_err(|err| format!("The native host reply was not JSON: {err}"))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::table::Launch;

    pub(crate) fn host_bin() -> PathBuf {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let debug = manifest.join("../core/target/debug/enedi_host");
        if !debug.is_file() {
            let mut cargo = std::process::Command::new("cargo");
            for (name, _) in std::env::vars().filter(|(name, _)| name.starts_with("CARGO_PKG_")) {
                // Cargo sets these for Studio's test, and they name the wrong package.
                cargo.env_remove(name);
            }
            let status = cargo
                .env_remove("CARGO_MANIFEST_DIR")
                .args([
                    "build",
                    "--locked",
                    "--manifest-path",
                    manifest.join("../core/Cargo.toml").to_str().unwrap(),
                    "--bin",
                    "enedi_host",
                ])
                .status()
                .expect("build enedi_host");
            assert!(status.success(), "enedi_host did not build");
        }
        debug
    }

    pub(crate) fn launch() -> Launch {
        Launch {
            provider: "scripted".into(),
            model: String::new(),
            decider: String::new(),
            ollama_url: String::new(),
            api_url: String::new(),
            api_key: String::new(),
            manual: true,
            lan: false,
        }
    }

    #[test]
    pub fn a_procedure_scenario_and_a_catalog_scenario_both_use_the_native_host() {
        let _older = crate::hold::older_games();
        let root = std::env::temp_dir().join(format!(
            "studio-native-route-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let procedure = root.join("dock.yaml");
        std::fs::write(
            &procedure,
            "id: dock\ntitle: Dock\nprocedures:\n- id: mark\n  steps: []\n",
        )
        .unwrap();
        assert!(hosts_scenario(procedure.to_str().unwrap()));
        let catalog = crate::hold::scenarios_dir().join("year_zero_smoke.yaml");
        if catalog.is_file() {
            assert!(!hosts_scenario(catalog.to_str().unwrap()));
            let args = native_host_args_for(
                "studio.sqlite",
                "minster-requiem",
                "127.0.0.1:0",
                Some("seed.json"),
                catalog.to_str(),
                true,
            );
            assert!(args.iter().any(|arg| arg == "--scenario"), "{args:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn studio_launches_a_catalog_table_on_the_native_host() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = temp_root("studio-native-catalog");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        assert!(scenario.is_file(), "{}", scenario.display());
        let desk = start(
            scenario.to_str().unwrap(),
            "minster-requiem",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("catalog table starts on the native host");
        assert!(desk.is_native());
        let page = get_page(desk.port, &format!("/api/state?k={}", desk.token()));
        assert!(page.contains("HTTP/1.1 200"), "{page}");
        assert!(
            page.contains("\"campaign_id\"") || page.contains("\"scenario\""),
            "{page}"
        );
        assert!(
            !page.contains("Catalog campaigns cannot be played"),
            "{page}"
        );
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Studio starts one table at a time, so only one test at a time sits at its own.
    fn only_desk() -> std::sync::MutexGuard<'static, ()> {
        static DESK: Mutex<()> = Mutex::new(());
        DESK.lock().unwrap_or_else(|err| err.into_inner())
    }

    /// Open the player's screen as Play does, and wait for its first look at the table.
    fn sit_down(desk: Desk) -> crate::model::Studio {
        let mut studio = crate::model::Studio::sample();
        studio.table.company = Some(crate::model::Company::Solo);
        studio.desk = Some(desk);
        studio.seat_desk(crate::model::DeskFace::Player, "The table");
        read_desk(&mut studio, |studio| studio.table_state.is_some());
        studio
    }

    fn read_desk(studio: &mut crate::model::Studio, ready: impl Fn(&crate::model::Studio) -> bool) {
        let started = Instant::now();
        while !ready(studio) {
            assert!(
                started.elapsed() < Duration::from_secs(30),
                "{}: {:?}",
                studio.status,
                studio.table_state
            );
            studio.take_desk_note();
            if studio.table_state.is_none() {
                studio.refresh_desk();
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    /// Two players share one screen. Ada has half an answer and half a line on it when
    /// she hands it on, and nothing of hers is there for Bram.
    pub fn a_shared_screen_is_covered_until_the_next_player_has_it() {
        let _desk = only_desk();
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-shared-screen");
        let (scenario, db) = write_dock(&root);
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("native host");
        let studio = sit_down(desk);
        use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit};
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let settle = |rt: &mut Runtime<crate::model::Studio>| {
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
        };
        let press = |rt: &mut Runtime<crate::model::Studio>, on: &str| {
            let mods = Mods::default();
            for _ in 0..400 {
                if rt.presented_focus_key() == Some(on) {
                    rt.key(KeyEvent {
                        key: Key::Enter,
                        mods,
                    });
                    return settle(rt);
                }
                rt.key(KeyEvent {
                    key: Key::Tab,
                    mods,
                });
                rt.frame(1.0 / 60.0);
            }
            panic!("the keyboard could not reach {on}");
        };
        let mut rt = Runtime::new(studio, crate::view, (1440.0, 900.0), env);
        let seat = |s: &crate::model::Studio| {
            (s.table_state.as_ref())
                .and_then(|state| state["seat"].as_str().map(str::to_owned))
                .unwrap_or_default()
        };
        rt.state
            .desk_act("/api/seats/claim", json!({"seat": "ada"}));
        read_desk(&mut rt.state, |s| seat(s) == "ada");
        rt.state.desk_line = TextEdit::new("I hide the key");
        rt.state.draft_mut("@pick:answer-1").text = "three".into();
        rt.state.draft_mut("@authored-words:note").text = "the key".into();
        rt.invalidate();
        settle(&mut rt);
        let on_screen = |rt: &Runtime<crate::model::Studio>| rt.find("desk-cover-here").is_some();
        assert!(!on_screen(&rt));
        // From the panel, by keyboard alone.
        assert!(
            rt.find("desk-pass-bram").is_some(),
            "{:?}",
            rt.state.table_state
        );
        press(&mut rt, "desk-pass-bram");
        assert!(on_screen(&rt));
        // Bram's view arrives and is not kept while Ada can still see the screen.
        let started = Instant::now();
        while crate::table::busy() || started.elapsed() < Duration::from_millis(600) {
            rt.state.take_desk_note();
            rt.state.refresh_desk();
            assert!(rt.state.table_state.is_none());
            thread::sleep(Duration::from_millis(30));
        }
        rt.invalidate();
        settle(&mut rt);
        assert!(on_screen(&rt));
        assert!(rt.find("desk-pass").is_none());
        assert_eq!(rt.state.desk_line.text, "");
        let kept = rt.state.drafts.keys();
        assert!(!kept.into_iter().any(|key| key.starts_with("@pick:")));
        assert!(!rt.state.drafts.contains_key("@authored-words:note"));
        press(&mut rt, "desk-cover-here");
        read_desk(&mut rt.state, |s| s.table_state.is_some());
        assert_eq!(seat(&rt.state), "bram");
        rt.invalidate();
        settle(&mut rt);
        assert!(!on_screen(&rt));
        assert!(rt.find("desk-pass-ada").is_some());
        rt.state.desk = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A game where everyone drafts two treasures in secret, and a toll keeper can ask
    /// somebody something in the middle of a walk.
    fn write_quay(root: &std::path::Path) -> std::path::PathBuf {
        std::fs::create_dir_all(root.join("rulesets")).unwrap();
        let act = |id: &str, label: &str, steps: Value| {
            json!({"id": id, "label": label, "actor": "self", "player_action": true,
                "inputs": [], "outputs": [], "steps": steps})
        };
        let gain =
            |id: &str, by: i64| json!({"op": "adjust", "resource": id, "amount": {"lit": by}});
        let pearl = json!({"calc": "eq", "of": [{"ref": "one"}, {"lit": "pearl"}]});
        let squares = json!({"kind": "squares", "columns": 3, "rows": 1});
        let book = json!({"id": "quay", "name": "Quay", "family": "blank", "sheet": "written",
            "procedures": {"version": 1, "binding_version": 2, "revision": "quay-1",
                "resources": [
                    {"id": "pearls", "label": "Pearls", "min": 0, "max": 9, "initial": 0,
                        "owner": "personal"},
                    {"id": "coins", "label": "Coins", "min": 0, "max": 9, "initial": 3,
                        "owner": "personal"}],
                "boards": [{"id": "pier", "name": "The pier",
                    "layouts": [{"id": "planks", "step": {"move": 1}, "shape": squares}],
                    "pieces": [{"id": "pawn", "name": "Pawn", "start": ["planks/1,1", "planks/1,1"]}],
                    "happens": [{"id": "toll", "when": "enters", "at": "planks/2,1",
                        "procedure": "toll"}]}],
                "procedures": [
                    act("draft", "Draft treasures", json!([
                        {"op": "choice", "as": "kept", "type": "text", "prompt": "Keep two in secret",
                            "ask": {"who": "everyone"}, "sealed": {"picks": 2}, "options": [
                                {"id": "pearl", "label": "Pearl"}, {"id": "bell", "label": "Bell"},
                                {"id": "rope", "label": "Rope"}]},
                        {"op": "each_answer", "asked": "kept", "as": "one", "steps": [
                            {"op": "branch", "when": pearl, "then": [gain("pearls", 1)], "else": []}]}
                    ])),
                    act("walk", "Walk the pier", json!([
                        {"op": "board", "do": "move", "board": "pier", "piece": "pawn", "as": "went",
                            "points": {"lit": 2}}])),
                    act("toll", "Pay the toll", json!([
                        {"op": "choice", "as": "pay", "type": "text", "prompt": "Pay the toll?",
                            "options": [{"id": "yes", "label": "Yes, one coin"}]},
                        gain("coins", -1)]))]}});
        std::fs::write(root.join("rulesets/quay.json"), book.to_string()).unwrap();
        let scenario = root.join("quay.yaml");
        std::fs::write(
            &scenario,
            "id: quay\ntitle: Quay\nruleset: quay\nstarting_location: pier\n\
             locations:\n- {id: pier, name: Pier}\n\
             party:\n- {id: ada, name: Ada}\n- {id: bram, name: Bram}\n",
        )
        .unwrap();
        scenario
    }

    /// Ada never touches the pointer. Half her draft is made when the table closes and
    /// opens again, and so is a walk that the toll has stopped.
    pub fn a_keyboard_alone_finishes_a_hidden_draft_and_an_interrupted_move() {
        use rune::{Env, Key, KeyEvent, Mods, Runtime};
        let _desk = only_desk();
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-keyboard");
        let scenario = write_quay(&root);
        let db = root.join("table.sqlite");
        let open = |fresh: bool| {
            let desk = start(
                scenario.to_str().unwrap(),
                "quay",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
            .expect("the table starts");
            let mut studio = sit_down(desk);
            let claim = json!({"seat": "ada", "resume": !fresh});
            studio.desk_act("/api/seats/claim", claim);
            read_desk(&mut studio, |studio| {
                studio.table_state.as_ref().unwrap()["seat"] == "ada"
            });
            studio
        };
        let table = |studio: &crate::model::Studio| studio.table_state.clone().unwrap();
        let offers = |studio: &crate::model::Studio| {
            let rows = table(studio)["authored"]["actions"].clone();
            let rows = rows.as_array().cloned().unwrap_or_default();
            rows.into_iter()
                .filter(|row| row["blocked"].as_str().unwrap_or("").is_empty())
                .collect::<Vec<_>>()
        };
        let show = |studio: crate::model::Studio| {
            let env = Env {
                system_dark: true,
                scale: 1.0,
            };
            Runtime::new(studio, crate::view, (1440.0, 900.0), env)
        };
        // Find the offer by its words, reach it with Tab, and press Enter.
        let press = |rt: &mut Runtime<crate::model::Studio>, words: &str| {
            let rows = offers(&rt.state);
            let row = (rows.iter())
                .find(|row| {
                    row["label"]
                        .as_str()
                        .is_some_and(|label| label.starts_with(words))
                })
                .unwrap_or_else(|| panic!("no {words} in {}", table(&rt.state)));
            let key = format!("authored-send-{}-", row["id"].as_str().unwrap());
            let before = table(&rt.state);
            let mut send = |key: Key| {
                let mods = Mods::default();
                rt.key(KeyEvent { key, mods });
                rt.frame(1.0 / 60.0);
                rt.presented_focus_key().map(str::to_owned)
            };
            let reached = (0..400).any(|_| send(Key::Tab).as_deref() == Some(&key));
            assert!(reached, "the keyboard could not reach {key}");
            send(Key::Enter);
            read_desk(&mut rt.state, |studio| {
                studio
                    .table_state
                    .as_ref()
                    .is_some_and(|now| *now != before)
                    && !crate::table::busy()
            });
            rt.invalidate();
            rt.frame(1.0 / 60.0);
        };

        let mut rt = show(open(true));
        press(&mut rt, "Draft treasures");
        press(&mut rt, "Pearl");
        rt.state.desk = None;
        let mut rt = show(open(false));
        press(&mut rt, "Rope");
        // Both are kept, so she is asked nothing more.
        assert!(offers(&rt.state).iter().all(|row| row["label"] != "Bell"));

        // Bram has a screen of his own, and nothing on it says what Ada kept.
        let invite = project(rt.state.desk.as_ref().unwrap().port, true).unwrap();
        let bram = join(invite["join_url"].as_str().unwrap()).expect("bram joins");
        claim_guest(&bram, "bram", "claim-bram");
        let ask = |method: &str, path: &str, body: Option<&Value>| {
            desk_http(bram.port, bram.token(), false, method, path, body).unwrap()
        };
        for words in ["Bell", "Rope"] {
            let seen = ask("GET", "/api/state", None);
            assert!(!seen["transcript"].to_string().contains("Pearl"), "{seen}");
            let rows = seen["authored"]["actions"].as_array().unwrap();
            let row = (rows.iter())
                .find(|row| {
                    row["label"]
                        .as_str()
                        .is_some_and(|label| label.starts_with(words))
                })
                .unwrap_or_else(|| panic!("no {words} in {rows:?}"));
            let act = json!({"type": "kernel_action", "action": row["id"]});
            ask("POST", "/api/act", Some(&act));
        }
        rt.state.refresh_desk();
        read_desk(&mut rt.state, |s| number(s, "pearls") == 1);
        rt.invalidate();
        rt.frame(1.0 / 60.0);

        press(&mut rt, "Walk the pier");
        press(&mut rt, "C1");
        assert_eq!(number(&rt.state, "coins"), 3);
        rt.state.desk = None;
        let mut rt = show(open(false));
        press(&mut rt, "Yes, one coin");
        assert_eq!(number(&rt.state, "coins"), 2);
        let pieces = table(&rt.state)["authored"]["boards"][0]["pieces"].clone();
        let pieces = pieces.as_array().cloned().unwrap_or_default();
        let own = pieces.iter().find(|row| row["owner"] == "ada").cloned();
        assert_eq!(own.unwrap_or_default()["place"], "C1", "{pieces:?}");
        rt.state.desk = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A number of the seated character's own, by the name the rulebook gives it.
    fn number(studio: &crate::model::Studio, id: &str) -> i64 {
        let state = studio.table_state.as_ref().unwrap();
        let rows = state["authored"]["resources"].as_array().unwrap();
        let row = rows.iter().find(|row| row["id"] == id);
        row.and_then(|row| row["current"].as_i64())
            .unwrap_or_else(|| panic!("{id}: {state}"))
    }

    fn thrown(studio: &crate::model::Studio) -> i64 {
        let state = studio.table_state.as_ref().unwrap();
        state["authored"]["rolled"]["number"].as_i64().unwrap_or(0)
    }

    pub fn a_solo_player_makes_a_character_and_finishes_a_roll_after_a_restart() {
        let _desk = only_desk();
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        let root = temp_root("studio-solo-player");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        let (url, _asked) = model_server("The lamp gutters, and the water answers you.");
        let open = |fresh: bool| {
            start(
                scenario.to_str().unwrap(),
                "minster-requiem",
                &Launch {
                    provider: "openai".into(),
                    model: "house-model".into(),
                    api_url: url.clone(),
                    manual: false,
                    ..launch()
                },
                fresh,
                db.to_str().unwrap(),
            )
            .expect("the table starts")
        };
        let mut studio = sit_down(open(true));
        let state = studio.table_state.clone().unwrap();
        assert_eq!(state["seat"], "pc", "{state}");
        assert!(state.get("party_sheets").is_none(), "{state}");
        assert!(crate::desk::creating(&studio), "{state}");

        studio.desk_act("/api/character/choose", json!({"mode": "written"}));
        read_desk(&mut studio, |studio| {
            studio.table_state.as_ref().unwrap()["character_choice"].is_null()
        });
        read_desk(&mut studio, |studio| !crate::desk::creating(studio));

        // The GM's screen of the same table still gets the GM's view.
        let (port, host) = {
            let desk = studio.desk.as_ref().unwrap();
            (desk.port, desk.token().to_string())
        };
        let gm = desk_http(port, &host, true, "GET", "/api/state", None).unwrap();
        assert_eq!(gm["access"], "gm");

        // One press throws the dice, and the desk shows what fell.
        assert_eq!(thrown(&studio), 0);
        let mut rt = rune::Runtime::new(studio, crate::view, (1440.0, 900.0), rune::Env::default());
        fn settle(rt: &mut rune::Runtime<crate::model::Studio>) {
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
        }
        let press = |rt: &mut rune::Runtime<crate::model::Studio>, key: &str| {
            settle(rt);
            assert!(rt.find(key).is_some(), "missing {key}");
            let id = key
                .trim_start_matches("authored-send-")
                .trim_end_matches('-');
            let act = json!({"type": "kernel_action", "action": id});
            rt.state.desk_act("/api/act", act);
        };
        press(&mut rt, "authored-send-round-");
        read_desk(&mut rt.state, |studio| thrown(studio) == 1);
        rt.state.ensure_theater_tumble();
        rt.invalidate();
        settle(&mut rt);
        let state = rt.state.table_state.clone().unwrap();
        let roll = &state["authored"]["rolled"]["rolls"][0];
        assert_eq!(roll["dice"].as_array().unwrap().len(), 4, "{roll}");
        assert!(rt.state.theater_dice_until.is_some(), "the dice tumble");
        assert!(rt.find("rolled-die-0-3").is_some());

        // Some deeds cost Vision, so the rounds go by until a die shows it.
        while number(&rt.state, "vision") == 0 {
            let last = thrown(&rt.state);
            assert!(last < 40, "no die showed Vision");
            press(&mut rt, "authored-send-end-turn-");
            read_desk(&mut rt.state, |studio| number(studio, "rounds") == 1);
            press(&mut rt, "authored-send-round-");
            read_desk(&mut rt.state, |studio| thrown(studio) > last);
        }
        press(&mut rt, "authored-send-do-read-the-wax-");
        let asked = |studio: &crate::model::Studio| {
            let state = studio.table_state.as_ref().unwrap();
            state["authored"]["waiting"]
                .as_str()
                .unwrap_or("")
                .to_string()
        };
        read_desk(&mut rt.state, |studio| !asked(studio).is_empty());
        let question = asked(&rt.state);
        let vision = number(&rt.state, "vision");
        let last = thrown(&rt.state);

        // The question is still open when the table comes back, and the seat is held.
        rt.state.desk = None;
        let mut studio = sit_down(open(false));
        let state = studio.table_state.clone().unwrap();
        assert_eq!(state["seat"], "pc", "{state}");
        assert_eq!(asked(&studio), question);
        assert_eq!((number(&studio, "vision"), thrown(&studio)), (vision, last));
        assert!(!crate::desk::creating(&studio), "{state}");
        let answer = state["authored"]["actions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["blocked"].as_str().unwrap_or("").is_empty())
            .and_then(|row| row["id"].as_str())
            .unwrap_or_else(|| panic!("{state}"));
        let mut answer = answer.to_string();
        for _ in 0..4 {
            studio.desk_act(
                "/api/act",
                json!({"type": "kernel_action", "action": answer}),
            );
            read_desk(&mut studio, |studio| {
                studio.table_state.as_ref() != Some(&state)
            });
            let now = studio.table_state.clone().unwrap();
            if asked(&studio).is_empty() {
                break;
            }
            let rows = now["authored"]["actions"].as_array().unwrap();
            answer = rows[0]["id"].as_str().unwrap().to_string();
        }
        assert_eq!(asked(&studio), "", "the check is settled");
        assert!(thrown(&studio) > last, "the check threw its dice");

        // Typed words go to the GM.
        studio.desk_line = rune::TextEdit::new("I hold the lamp up.");
        studio.say_line();
        read_desk(&mut studio, |studio| {
            let state = studio.table_state.as_ref().unwrap();
            state["transcript"]
                .to_string()
                .contains("the water answers you")
                && state["turn_pending"] != true
        });

        // New game is the host's to ask for, from the player's screen too.
        studio.desk_act("/api/reset", json!({}));
        read_desk(&mut studio, crate::desk::creating);
        studio.desk = None;
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn a_person_runs_a_table_from_the_gm_desk() {
        let _desk = only_desk();
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-person-gm");
        std::fs::create_dir_all(&root).unwrap();
        let shipped = crate::hold::scenarios_dir();
        let (dock, dock_db) = write_dock(&root);
        for (scenario, id, db) in [
            (
                shipped.join("ember_hollow.yaml"),
                "ember-hollow",
                root.join("ember.sqlite"),
            ),
            (dock, "dock", dock_db),
        ] {
            let desk = start(
                scenario.to_str().unwrap(),
                id,
                &launch(),
                true,
                db.to_str().unwrap(),
            )
            .expect("the table starts");
            let mut studio = crate::model::Studio::sample();
            studio.table.company = Some(crate::model::Company::Group);
            studio.table.guide = crate::model::Guide::Human;
            studio.desk = Some(desk);
            studio.gm_world = None;
            studio.seat_desk(crate::model::DeskFace::Gm, "The table");
            read_desk(&mut studio, |studio| studio.gm_world.is_some());
            let world = studio.gm_world.clone().unwrap();
            assert!(world["desk"].is_object(), "{id}: {world}");
            if id == "ember-hollow" {
                for list in ["locations", "npcs", "enemies", "items", "encounters"] {
                    assert!(
                        world[list].as_array().is_some_and(|rows| !rows.is_empty()),
                        "{list}: {world}"
                    );
                }
            }

            let mut rt =
                rune::Runtime::new(studio, crate::view, (1440.0, 900.0), rune::Env::default());
            for _ in 0..60 {
                rt.frame(1.0 / 60.0);
            }
            assert!(rt.find("desk-seat-picker").is_none(), "{id}");
            assert!(rt.find("desk-say").is_some(), "{id}");
            let mut studio = rt.state;
            studio.desk_line = rune::TextEdit::new("The lamp gutters.");
            studio.say_line();
            read_desk(&mut studio, |studio| {
                studio.table_state.as_ref().unwrap()["transcript"]
                    .to_string()
                    .contains("The lamp gutters.")
            });

            let (port, token) = {
                let desk = studio.desk.as_ref().unwrap();
                (desk.port, desk.token().to_string())
            };
            let player = desk_http(port, &token, false, "GET", "/api/state", None).unwrap();
            let seat = player["party"][0]["id"].clone();
            let claim = json!({"seat": seat});
            desk_http(
                port,
                &token,
                false,
                "POST",
                "/api/seats/claim",
                Some(&claim),
            )
            .unwrap();
            let heard = desk_http(port, &token, false, "GET", "/api/state", None).unwrap();
            assert!(
                heard["transcript"]
                    .to_string()
                    .contains("The lamp gutters."),
                "{id}: {heard}"
            );

            // Studio is gone, so its table ends by itself.
            let mut desk = studio.desk.take().unwrap();
            let host = desk.host_process().unwrap();
            drop(host.stdin.take());
            let asked = Instant::now();
            while host.try_wait().unwrap().is_none() {
                assert!(asked.elapsed() < Duration::from_secs(10), "{id}");
                thread::sleep(Duration::from_millis(20));
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn a_solo_player_opens_a_written_game() {
        let _desk = only_desk();
        let root = temp_root("studio-solo-written");
        let (scenario, db) = write_dock(&root);
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("the table starts");
        let studio = sit_down(desk);
        let state = studio.table_state.as_ref().unwrap();
        assert!(state.get("party_sheets").is_none(), "{state}");
        assert_eq!(state["access"], "guest", "{state}");
        drop(studio);
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn studio_starts_the_native_host_for_a_catalog_table() {
        let _older = crate::hold::older_games();
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        let root = temp_root("studio-native-catalog");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        assert!(scenario.is_file(), "{}", scenario.display());
        let desk = start(
            scenario.to_str().unwrap(),
            "minster-requiem",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("catalog table starts on the native host");
        assert!(desk.is_native());
        let token = desk.token().to_string();
        let port = desk.port;
        let claimed = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/seats/claim",
            Some(&json!({"seat": "pc"})),
        )
        .expect("claim pc");
        assert_eq!(claimed["seat"], "pc", "{claimed}");
        let kept = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/character",
            Some(&json!({"skip": true, "hp": 15, "sanity": 10})),
        )
        .expect("keep dice");
        assert_eq!(kept["pc"]["id"], "pc", "{kept}");
        let glanced =
            desk_http(port, &token, true, "POST", "/api/glance", Some(&json!({}))).expect("glance");
        assert!(
            glanced["ground"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern"),
            "{glanced}"
        );
        let taken = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/take",
            Some(&json!({"item": "lantern"})),
        )
        .expect("take");
        assert!(
            taken["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
                || taken["pc"]["inventory"].as_array().is_some_and(|rows| rows
                    .iter()
                    .any(|entry| entry["id"] == "lantern" || entry.as_str() == Some("lantern"))),
            "{taken}"
        );
        let refused = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/strike",
            Some(&json!({"target": "nobody", "attribute": "Brawn"})),
        );
        assert!(refused.is_err(), "{refused:?}");
        let foe = townsman_after_rounds(port, &token);
        let before = foe_hp(&foe);
        let struck = post_and_continue(
            port,
            &token,
            "/api/strike",
            &json!({"target": foe["id"], "attribute": "Brawn"}),
        )
        .expect("strike the Red Townsman");
        let after = foe_hp_of(&struck, "Red Townsman").unwrap_or_else(|| {
            let state = desk_http(port, &token, true, "GET", "/api/state", None)
                .expect("state after the strike");
            foe_hp_of(&state, "Red Townsman")
                .unwrap_or_else(|| panic!("Red Townsman missing after the strike: {state}"))
        });
        assert!(
            after < before,
            "a strike must wound Red Townsman: before {before}, after {after}, {struck}"
        );
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn held_lantern(state: &Value) -> bool {
        let hands = state["pc"]["hands"].as_array().cloned().unwrap_or_default();
        let inventory = state["pc"]["inventory"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        hands
            .iter()
            .chain(inventory.iter())
            .any(|entry| entry["id"] == "lantern" || entry.as_str() == Some("lantern"))
    }

    fn foe_hp(foe: &Value) -> i64 {
        foe["hp"]
            .as_i64()
            .or_else(|| foe["hit_points"].as_i64())
            .unwrap_or(0)
    }

    fn foe_hp_of(state: &Value, name: &str) -> Option<i64> {
        state["enemies"]
            .as_array()
            .and_then(|rows| rows.iter().find(|row| row["name"] == name).map(foe_hp))
    }

    /// Send a command, then press Continue for each roll it stops on.
    fn post_and_continue(
        port: u16,
        token: &str,
        path: &str,
        body: &Value,
    ) -> Result<Value, String> {
        let mut state = desk_http(port, token, true, "POST", path, Some(body))?;
        while state["roll_continue"] == true {
            let next = json!({"type": "continue_roll"});
            state = desk_http(port, token, true, "POST", "/api/act", Some(&next))?;
        }
        Ok(state)
    }

    fn townsman_after_rounds(port: u16, token: &str) -> Value {
        for _ in 0..8 {
            let round = post_and_continue(port, token, "/api/round", &json!({})).expect("round");
            if let Some(foe) = round["enemies"].as_array().and_then(|rows| {
                rows.iter()
                    .find(|row| row["name"] == "Red Townsman")
                    .cloned()
            }) {
                return foe;
            }
        }
        panic!("Red Townsman did not appear after eight rounds");
    }

    pub fn studio_catalog_table_keeps_play_across_a_restart() {
        let _older = crate::hold::older_games();
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        let root = temp_root("studio-native-catalog-restart");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        assert!(scenario.is_file(), "{}", scenario.display());
        let desk = start(
            scenario.to_str().unwrap(),
            "minster-requiem",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("catalog table starts on the native host");
        let token = desk.token().to_string();
        let port = desk.port;
        desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/seats/claim",
            Some(&json!({"seat": "pc"})),
        )
        .expect("claim pc");
        desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/character",
            Some(&json!({"skip": true, "hp": 15, "sanity": 10})),
        )
        .expect("keep dice");
        desk_http(port, &token, true, "POST", "/api/glance", Some(&json!({}))).expect("glance");
        let taken = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/take",
            Some(&json!({"item": "lantern"})),
        )
        .expect("take");
        assert!(held_lantern(&taken), "{taken}");
        let foe = townsman_after_rounds(port, &token);
        let before = foe_hp(&foe);
        let struck = post_and_continue(
            port,
            &token,
            "/api/strike",
            &json!({"target": foe["id"], "attribute": "Brawn"}),
        )
        .expect("strike");
        let wounded = foe_hp_of(&struck, "Red Townsman").unwrap_or_else(|| {
            let state = desk_http(port, &token, true, "GET", "/api/state", None)
                .expect("state after the strike");
            foe_hp_of(&state, "Red Townsman")
                .unwrap_or_else(|| panic!("Red Townsman missing after the strike: {state}"))
        });
        assert!(
            wounded < before,
            "a strike must wound Red Townsman: before {before}, after {wounded}, {struck}"
        );
        drop(desk);

        let resumed = start(
            scenario.to_str().unwrap(),
            "minster-requiem",
            &launch(),
            false,
            db.to_str().unwrap(),
        )
        .expect("catalog table restarts without reset");
        let token = resumed.token().to_string();
        let port = resumed.port;
        let _ = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/seats/claim",
            Some(&json!({"seat": "pc"})),
        );
        let state =
            desk_http(port, &token, true, "GET", "/api/state", None).expect("state after restart");
        assert!(held_lantern(&state), "{state}");
        let after = foe_hp_of(&state, "Red Townsman")
            .unwrap_or_else(|| panic!("Red Townsman missing after restart: {state}"));
        assert_eq!(after, wounded, "{state}");
        drop(resumed);
        stats_replays_the_table(&db, &scenario);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Stats finds the table that was just played and says that its dice were
    /// live. A seeded game of the same scenario ends in the same place when it
    /// is played again, and a log that someone changed does not.
    fn stats_replays_the_table(db: &Path, scenario: &Path) {
        enedi_core::game_files::set_home(|| enedi_core::game_files::Home {
            engine: crate::hold::engine_root(),
            content: crate::hold::engine_root(),
        });
        let ask = |args: &[&str]| {
            let args: Vec<String> = args.iter().map(|word| word.to_string()).collect();
            enedi_core::stats::query(db.to_str().unwrap(), "", &args)
                .expect("Stats answers")
                .expect("Stats knows the command")
        };
        let live = ask(&["--cmd", "replay", "--campaign", "minster-requiem"]);
        assert_eq!(live["reason"], "non_deterministic", "{live}");

        let batched = crate::hold::engine_root().join("scenarios/year_zero_smoke.yaml");
        let file = batched.to_str().unwrap();
        let batch = ask(&[
            "--cmd",
            "batch",
            "--scenario",
            file,
            "--n-det",
            "1",
            "--n-live",
            "0",
            "--step-cap",
            "12",
        ]);
        let game = batch["runs"][0]["campaign_id"].as_str().unwrap();
        assert_eq!(batch["runs"][0]["steps"], 12, "{batch}");
        let played = ask(&["--cmd", "replay", "--campaign", game]);
        assert_eq!(played["ok"], true, "{played}");

        let store = enedi_core::store::Store::open(db.to_str().unwrap()).unwrap();
        let cut = "DELETE FROM action_log WHERE campaign_id = ?1 AND seq < 6";
        assert_ne!(store.connection().execute(cut, [game]).unwrap(), 0);
        drop(store);
        let changed = ask(&["--cmd", "replay", "--campaign", game]);
        assert_ne!(changed["ok"], true, "{changed}");
    }

    pub fn a_saved_campaign_stays_on_its_version_until_it_is_moved() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = temp_root("studio-native-editions");
        let shelf = Shelf::at(&root.join("library"));
        let row = |kind: &str, id: &str, file: &str, version, needs: &[&str]| Installed {
            listing_key: format!("{kind}-{id}"),
            version,
            kind: kind.into(),
            local_id: id.into(),
            file: file.into(),
            dependencies: needs.iter().map(|need| need.to_string()).collect(),
            ..Installed::default()
        };
        // Each table takes its rules from an installed rule set: one written for this
        // test, and a shipped game's.
        let harbour =
            std::fs::read_to_string(crate::hold::scenarios_dir().join("nightmare_dicebound.yaml"))
                .unwrap();
        let retitle = |yaml: &str, id: &str, version: i64| {
            yaml.lines()
                .filter(|line| !line.starts_with("journal_file:"))
                .map(|line| {
                    if line.starts_with("id:") {
                        format!("id: {id}")
                    } else if line.starts_with("title:") {
                        format!("title: Edition {version}")
                    } else {
                        line.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        };
        let lay = |shelf: &Shelf, version: i64, places: &str| {
            std::fs::create_dir_all(&shelf.scenarios).unwrap();
            std::fs::create_dir_all(&shelf.rulesets).unwrap();
            std::fs::write(
                shelf.scenarios.join("dock.yaml"),
                format!(
                    "id: dock\ntitle: Edition {version}\nruleset: tide\nstarting_location: pier\n\
                     locations:\n{places}party:\n- id: ada\n  name: Ada\n"
                ),
            )
            .unwrap();
            std::fs::write(
                shelf.rulesets.join("tide.json"),
                json!({"id": "tide", "procedures": {"procedures": [{
                    "id": format!("haul-{version}"), "steps": [],
                }]}})
                .to_string(),
            )
            .unwrap();
            let book = crate::hold::rulesets_dir().join("dicebound.json");
            std::fs::copy(book, shelf.rulesets.join("dicebound.json")).unwrap();
            std::fs::write(
                shelf.scenarios.join("harbour.yaml"),
                retitle(&harbour, "harbour", version),
            )
            .unwrap();
        };
        let rows = |version| {
            vec![
                row("ruleset", "tide", "tide.json", version, &[]),
                row("scenario", "dock", "dock.yaml", version, &["ruleset-tide"]),
                row(
                    "scenario",
                    "harbour",
                    "harbour.yaml",
                    version,
                    &["ruleset-dicebound"],
                ),
                row("ruleset", "dicebound", "dicebound.json", version, &[]),
            ]
        };
        let db = root.join("table.sqlite");
        let db = db.to_str().unwrap();
        let playing = |file: &str, id: &str, fresh, installed: &[Installed]| {
            let desk = start_from(file, id, &launch(), fresh, db, installed, &shelf)
                .unwrap_or_else(|err| panic!("{file}: {err}"));
            let state =
                desk_http(desk.port, desk.token(), true, "GET", "/api/state", None).unwrap();
            let saved = library::saved_campaign(db, id).unwrap();
            format!("{} {}", state["scenario"], saved["document"])
        };
        let pier = "- id: pier\n  name: Pier\n";
        lay(&shelf, 1, pier);
        assert!(playing("dock.yaml", "dock", true, &rows(1)).contains("haul-1"));
        assert!(playing("harbour.yaml", "harbour", true, &rows(1)).contains("Edition 1"));

        let update = |version: i64, places: &str| {
            let staged = Shelf::at(&root.join(format!("staged-{version}")));
            lay(&staged, version, places);
            for (held, next) in rows(version - 1).iter().zip(rows(version)) {
                shelf.replace(Some(held), &next, &staged).unwrap();
            }
        };
        update(2, pier);
        assert!(hosts_scenario(
            shelf.scenarios.join("dock.yaml").to_str().unwrap()
        ));
        for (file, id, old, new) in [
            ("dock.yaml", "dock", "haul-1", "haul-2"),
            ("harbour.yaml", "harbour", "Edition 1", "Edition 2"),
        ] {
            let state = playing(file, id, false, &rows(2));
            assert!(
                state.contains(old) && !state.contains(new),
                "{id} moved: {state}"
            );
            let row = rows(2).into_iter().find(|row| row.local_id == id).unwrap();
            upgrade_campaign(db, &row, &rows(2), &shelf).unwrap();
            let state = playing(file, id, false, &rows(2));
            assert!(
                state.contains(new) && !state.contains(old),
                "{id} did not move: {state}"
            );
        }

        // The next version drops the place the campaign is at.
        update(3, "- id: loft\n  name: Loft\n");
        let dock = rows(3).remove(1);
        let refused = upgrade_campaign(db, &dock, &rows(3), &shelf).unwrap_err();
        assert!(refused.contains("pier"), "{refused}");
        assert!(playing("dock.yaml", "dock", false, &rows(3)).contains("haul-2"));

        // With the kept copy gone the table says so, and starts nothing.
        std::fs::remove_dir_all(&shelf.kept).unwrap();
        let missing = start_from("dock.yaml", "dock", &launch(), false, db, &rows(3), &shelf)
            .err()
            .expect("a missing version is refused");
        assert!(missing.contains("version 2"), "{missing}");
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn studio_catalog_table_plays_a_round_and_keeps_it_across_a_restart() {
        let _older = crate::hold::older_games();
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        let root = temp_root("studio-native-catalog-round");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        let open = |fresh| {
            let desk = start(
                scenario.to_str().unwrap(),
                "minster-requiem",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
            .expect("catalog table starts on the native host");
            let _ = desk_http(
                desk.port,
                desk.token(),
                true,
                "POST",
                "/api/seats/claim",
                Some(&json!({"seat": "pc"})),
            );
            desk
        };
        let desk = open(true);
        let post = |path: &str, body: Value| {
            post_and_continue(desk.port, desk.token(), path, &body)
                .unwrap_or_else(|err| panic!("{path}: {err}"))
        };
        let holds = |state: &Value| {
            state["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
        };
        let journal = |state: &Value| {
            state["journal_codex"]["scenario"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["id"] == "scenario:dock-arrival")
                .cloned()
                .unwrap()
        };
        post(
            "/api/character",
            json!({"skip": true, "hp": 15, "sanity": 10}),
        );
        post("/api/glance", json!({}));
        assert!(holds(&post("/api/take", json!({"item": "lantern"}))));
        assert!(!holds(&post("/api/unequip", json!({"item": "lantern"}))));
        let equipped = post("/api/equip", json!({"item": "lantern"}));
        assert!(holds(&equipped));
        assert_eq!(journal(&equipped)["status"], "new");
        let reviewed = post(
            "/api/journal/review",
            json!({"id": "scenario:dock-arrival"}),
        );
        assert_eq!(journal(&reviewed)["status"], "reviewed");
        post("/api/talk", json!({"topic": "stay"}));
        let round = post("/api/round", json!({}));
        assert_eq!(round["pc"]["round"], 1);
        let blow = &round["pc"]["pending_attack"];
        assert_eq!(blow["attacker_name"], "Red Townsman", "{blow}");
        let pool = &round["pc"]["pool"];
        let (reaction, spent) = blow["reactions"]
            .as_array()
            .unwrap()
            .iter()
            .find_map(|row| {
                let (attribute, cost) = row["cost"].as_object()?.iter().next()?;
                (pool[attribute].as_i64()? >= cost.as_i64()?)
                    .then(|| (row["id"].clone(), attribute.clone()))
            })
            .expect("one reaction is affordable");
        let guarded = post("/api/react", json!({"reaction": reaction}));
        assert_eq!(
            guarded["pc"]["pool"][&spent].as_i64().unwrap(),
            pool[&spent].as_i64().unwrap() - 1
        );
        assert_eq!(guarded["pc"]["pending_attack"]["used"], json!([reaction]));
        let resolved = post("/api/resolve", json!({}));
        assert!(resolved["pc"]["pending_attack"].is_null());
        assert_eq!(resolved["last_attack"]["resolved"], true);
        let refused = desk_http(
            desk.port,
            desk.token(),
            true,
            "POST",
            "/api/upgrade",
            Some(&json!({"die": "iron", "face": 4, "attribute": "Brawn"})),
        );
        assert!(refused.is_err(), "no face point was earned: {refused:?}");
        let played = desk_http(desk.port, desk.token(), true, "GET", "/api/state", None)
            .expect("state before the restart");
        assert_eq!(played["pc"]["dice"], resolved["pc"]["dice"]);
        drop(desk);

        let resumed = open(false);
        let state = desk_http(
            resumed.port,
            resumed.token(),
            true,
            "GET",
            "/api/state",
            None,
        )
        .expect("state after restart");
        assert_eq!(state["campaign_id"], played["campaign_id"]);
        assert_eq!(state["pc"]["round"], played["pc"]["round"]);
        assert_eq!(state["pc"]["hands"], played["pc"]["hands"]);
        assert_eq!(state["pc"]["dice"], played["pc"]["dice"]);
        assert_eq!(journal(&state)["status"], "reviewed");
        assert_eq!(state["transcript"], played["transcript"]);
        drop(resumed);
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn studio_join_link_serves_the_desk_without_the_account_overlay() {
        use enedi_browser::{Kind, Page, Query, Relay};
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = temp_root("studio-native-join-overlay");
        let (scenario, db) = write_dock(&root);
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("native host");
        let invite = project(desk.port, true).unwrap()["join_url"]
            .as_str()
            .unwrap()
            .to_string();
        let path = invite
            .split_once("/join")
            .map(|(_, rest)| format!("/join{rest}"))
            .unwrap_or_default();
        let page = get_page(desk.port, &path);
        assert!(page.contains("HTTP/1.1 200"), "{page}");
        assert!(
            studio_web_dir().is_some(),
            "build the wasm desk before this Studio test"
        );
        assert!(
            page.contains("Loading Enedi") || page.contains("app.js"),
            "{page}"
        );
        let address = invite.trim_start_matches("http://");
        let address = address.split('/').next().unwrap_or("");
        let page = Page::open(Kind::Chromium, Relay::table(address), 1280, 1200);
        page.goto(&path);
        page.wait_gone(30, &Query::css("#status"));
        page.wait(30, &Query::role_like("button", "^Play as "));
        assert!(
            page.relay
                .log()
                .iter()
                .any(|sent| sent.path.ends_with("app_bg.wasm") && sent.ok()),
            "the join page did not load Studio"
        );
        assert!(
            !page.text().contains("Sign in to play") && !page.has(&Query::words("Sign in to play")),
            "the join page still draws the account overlay"
        );
        drop(page);
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    pub fn studio_packaging_copies_the_native_host_beside_the_app() {
        let script = crate::hold::source_tree().join("../packaging/macos/build-app.sh");
        let text = std::fs::read_to_string(&script).expect("packaging script");
        assert!(
            text.contains("cargo build --release --locked --bin enedi_host"),
            "{text}"
        );
        assert!(
            text.contains("Contents/MacOS/enedi_host")
                || text.contains("$CONTENTS/MacOS/enedi_host"),
            "{text}"
        );
    }

    pub fn studio_launches_the_native_host_and_keeps_player_secrets_out() {
        let bin = host_bin();
        assert!(
            bin.is_file(),
            "build enedi_host before this Studio test: {}",
            bin.display()
        );
        // The test process owns this variable for the duration of the launch.
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = std::env::temp_dir().join(format!(
            "studio-native-host-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let scenario = root.join("dock.yaml");
        std::fs::write(
            &scenario,
            "id: dock\ntitle: Dock\nstarting_location: dock\nsecret: the-bell-is-under-the-dock\nfacts:\n- id: open-fact\n  text: the lantern is lit\n  known_by: [ada]\n- id: hidden-fact\n  text: the bell is under the dock\n  kind: gm_secret\nparty:\n- id: ada\n- id: bram\nprocedures:\n- id: mark\n  steps:\n  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n- id: ask\n  steps:\n  - op: choice\n    as: n\n    type: number\n    participant: gm\n    prompt: Approve this action before it runs.\n",
        )
        .unwrap();
        let db = root.join("table.sqlite");
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("native host");
        assert!(desk.is_native());
        let gm = project(desk.port, true).expect("gm view");
        assert_eq!(gm["secret"], "the-bell-is-under-the-dock");
        let invite = gm["join_url"].as_str().expect("join url").to_string();
        assert!(invite.contains("/join?k="));
        assert!(!invite.contains(desk.token()));
        let page = get_page(
            desk.port,
            invite
                .split_once("/join")
                .map(|(_, rest)| format!("/join{rest}"))
                .unwrap_or_default()
                .as_str(),
        );
        assert!(page.contains("HTTP/1.1 200"), "{page}");
        assert!(page.contains("text/html"), "{page}");
        if studio_web_dir().is_some() {
            assert!(
                page.contains("Loading Enedi") || page.contains("app.js"),
                "{page}"
            );
            assert!(page.contains("Set-Cookie: dm_token="), "{page}");
        } else {
            assert!(page.contains("Join the table"), "{page}");
        }
        assert!(!page.contains("the-bell-is-under-the-dock"), "{page}");
        assert!(!page.contains("the bell is under the dock"), "{page}");

        let guest = join(&invite).expect("guest join");
        let claimed = post(
            guest.port,
            &json!({
                "op": "claim",
                "connection_id": seat_for(guest.port, false).unwrap().connection_id,
                "connection_token": seat_for(guest.port, false).unwrap().connection_token,
                "seat": "ada",
                "claim_id": "claim-ada",
            }),
        )
        .unwrap();
        assert_eq!(claimed["ok"], true, "{claimed}");
        let player = project(guest.port, false).expect("player view");
        let player_text = player.to_string();
        assert!(
            !player_text.contains("the-bell-is-under-the-dock"),
            "{player}"
        );
        assert!(
            !player_text.contains("the bell is under the dock"),
            "{player}"
        );
        assert!(player_text.contains("the lantern is lit"), "{player}");
        assert!(player.get("secret").is_none());
        assert!(!player_text.contains(desk.token()));
        let catalog = act(guest.port, false, "/api/glance", &json!({}));
        assert!(
            catalog
                .as_ref()
                .err()
                .is_some_and(|err| err.contains("no such action")),
            "{catalog:?}"
        );

        let noted = desk_http(
            desk.port,
            desk.token(),
            true,
            "POST",
            "/api/gm/act",
            Some(&json!({
                "op": "add_fact",
                "text": "the tide covers a locked chest",
                "secret": true,
                "reveal": false
            })),
        )
        .expect("procedure GM fact");
        assert!(
            noted.to_string().contains("the tide covers a locked chest"),
            "{noted}"
        );
        let player_after_note =
            desk_http(guest.port, guest.token(), false, "GET", "/api/state", None)
                .expect("player state after GM fact");
        assert!(
            !player_after_note
                .to_string()
                .contains("the tide covers a locked chest"),
            "{player_after_note}"
        );
        let refused_note = desk_http(
            guest.port,
            guest.token(),
            false,
            "POST",
            "/api/gm/act",
            Some(&json!({
                "op": "add_fact",
                "text": "the tide covers a locked chest",
                "secret": true,
                "reveal": false
            })),
        );
        assert!(refused_note.is_err(), "{refused_note:?}");

        let lobby = post(
            desk.port,
            &json!({
                "op": "lobby",
                "connection_id": "studio-gm",
                "connection_token": seat_for(desk.port, true).unwrap().connection_token,
            }),
        )
        .unwrap();
        assert_eq!(lobby["code"], "LOBBY", "{lobby}");
        assert!(!lobby.to_string().contains(desk.token()));

        let asked = post(
            guest.port,
            &json!({
                "op": "submit",
                "connection_id": seat_for(guest.port, false).unwrap().connection_id,
                "connection_token": seat_for(guest.port, false).unwrap().connection_token,
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-ask",
                    "procedure": "ask",
                    "actor": "ada",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(asked["ok"], true, "{asked}");
        let player_cancel = act(
            guest.port,
            false,
            "/api/act",
            &json!({"type": "cancel", "schema": 1, "id": "cmd-cancel-player"}),
        );
        assert!(
            player_cancel
                .as_ref()
                .err()
                .is_some_and(|err| err.contains("GM pause")),
            "{player_cancel:?}"
        );
        let cancelled = act(
            desk.port,
            true,
            "/api/act",
            &json!({"type": "cancel", "schema": 1, "id": "cmd-cancel"}),
        );
        assert!(cancelled.is_ok(), "{cancelled:?}");

        drop(guest);
        drop(desk);

        let resumed = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            false,
            db.to_str().unwrap(),
        )
        .expect("saved session");
        let lobby = post(
            resumed.port,
            &json!({
                "op": "lobby",
                "connection_id": "studio-gm",
                "connection_token": seat_for(resumed.port, true).unwrap().connection_token,
            }),
        )
        .unwrap();
        assert_eq!(lobby["seats"]["ada"]["claimed"], true, "{lobby}");
        drop(resumed);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn get_page(port: u16, path: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request =
            format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    pub(crate) fn write_dock(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
        std::fs::create_dir_all(root).unwrap();
        let scenario = root.join("dock.yaml");
        std::fs::write(
            &scenario,
            "id: dock\ntitle: Dock\nstarting_location: dock\nsecret: the-bell-is-under-the-dock\nfacts:\n- id: open-fact\n  text: the lantern is lit\n  known_by: [ada]\n- id: hidden-fact\n  text: the bell is under the dock\n  kind: gm_secret\nparty:\n- id: ada\n- id: bram\nprocedures:\n- id: mark\n  steps:\n  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n- id: ask\n  steps:\n  - op: choice\n    as: n\n    type: number\n    participant: gm\n    prompt: Approve this action before it runs.\n",
        )
        .unwrap();
        (scenario, root.join("table.sqlite"))
    }

    pub(crate) fn temp_root(prefix: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "{prefix}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn claim_guest(guest: &Desk, seat: &str, claim_id: &str) {
        let held = seat_for_token(guest.port, guest.token()).expect("guest seat");
        let claimed = post(
            guest.port,
            &json!({
                "op": "claim",
                "connection_id": held.connection_id,
                "connection_token": held.connection_token,
                "seat": seat,
                "claim_id": claim_id,
            }),
        )
        .unwrap();
        assert_eq!(claimed["ok"], true, "{claimed}");
    }

    pub fn two_local_guests_keep_separate_seats() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = temp_root("studio-native-guests");
        let (scenario, db) = write_dock(&root);
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("native host");
        let invite = project(desk.port, true).unwrap()["join_url"]
            .as_str()
            .unwrap()
            .to_string();
        let ada = join(&invite).expect("ada join");
        let bram = join(&invite).expect("bram join");
        assert_ne!(ada.token(), bram.token());
        claim_guest(&ada, "ada", "claim-ada");
        claim_guest(&bram, "bram", "claim-bram");
        let ada_view = project_desk(ada.port, ada.token(), false).expect("ada view");
        let bram_view = project_desk(bram.port, bram.token(), false).expect("bram view");
        assert!(
            ada_view.to_string().contains("the lantern is lit"),
            "{ada_view}"
        );
        assert!(
            !bram_view.to_string().contains("the lantern is lit"),
            "{bram_view}"
        );
        assert!(!ada_view.to_string().contains("the-bell-is-under-the-dock"));
        assert!(!bram_view.to_string().contains("the-bell-is-under-the-dock"));
        drop(ada);
        let still = project_desk(bram.port, bram.token(), false).expect("bram stays");
        assert_eq!(still["access"], "guest");
        drop(bram);
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn start_pier(scenario: &Path, database: &Path) -> Desk {
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let file = scenario.to_str().unwrap();
        start(file, "pier", &launch(), true, database.to_str().unwrap()).expect("native host")
    }

    pub fn studio_procedure_tables_reconnect_across_a_restart() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        let root = temp_root("studio-native-reconnect");
        let (scenario, db) = write_dock(&root);
        let desk = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            true,
            db.to_str().unwrap(),
        )
        .expect("native host");
        let invite = project(desk.port, true).unwrap()["join_url"]
            .as_str()
            .unwrap()
            .to_string();
        let guest_token = invite.rsplit("k=").next().unwrap().to_string();
        let ada = join(&invite).expect("ada join");
        let bram = join(&invite).expect("bram join");
        let ada_id = seat_for_token(ada.port, ada.token()).unwrap().connection_id;
        let bram_id = seat_for_token(bram.port, bram.token())
            .unwrap()
            .connection_id;
        claim_guest(&ada, "ada", "claim-ada");
        claim_guest(&bram, "bram", "claim-bram");
        let ada_seat = seat_for_token(ada.port, ada.token()).unwrap();
        let noted = post(
            ada.port,
            &json!({
                "op": "transcript",
                "connection_id": ada_seat.connection_id,
                "connection_token": ada_seat.connection_token,
                "text": "Ada lights the lantern.",
            }),
        )
        .unwrap();
        assert_eq!(noted["ok"], true, "{noted}");
        let played = post(
            ada.port,
            &json!({
                "op": "submit",
                "connection_id": ada_seat.connection_id,
                "connection_token": ada_seat.connection_token,
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-mark",
                    "procedure": "mark",
                    "actor": "ada",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(played["ok"], true, "{played}");
        let duplicate = post(
            ada.port,
            &json!({
                "op": "submit",
                "connection_id": ada_seat.connection_id,
                "connection_token": ada_seat.connection_token,
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-mark",
                    "procedure": "mark",
                    "actor": "ada",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(duplicate["duplicate"], true, "{duplicate}");
        let gm = seat_for(desk.port, true).unwrap();
        let armed = post(
            desk.port,
            &json!({
                "op": "fail_save",
                "connection_id": gm.connection_id,
                "connection_token": gm.connection_token,
            }),
        )
        .unwrap();
        assert_eq!(armed["ok"], true, "{armed}");
        let bram_seat = seat_for_token(bram.port, bram.token()).unwrap();
        let failed = post(
            bram.port,
            &json!({
                "op": "submit",
                "connection_id": bram_seat.connection_id,
                "connection_token": bram_seat.connection_token,
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-ask",
                    "procedure": "ask",
                    "actor": "bram",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(failed["code"], "SAVE_FAILED", "{failed}");
        let waiting = post(
            bram.port,
            &json!({
                "op": "submit",
                "connection_id": bram_seat.connection_id,
                "connection_token": bram_seat.connection_token,
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-ask",
                    "procedure": "ask",
                    "actor": "bram",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(waiting["ok"], true, "{waiting}");

        drop(ada);
        drop(bram);
        drop(desk);

        let resumed = start(
            scenario.to_str().unwrap(),
            "dock",
            &launch(),
            false,
            db.to_str().unwrap(),
        )
        .expect("restarted host");
        let ada = reconnect_guest(resumed.port, &guest_token, &ada_id, "ada", "claim-ada")
            .expect("ada reconnect");
        let bram = reconnect_guest(resumed.port, &guest_token, &bram_id, "bram", "claim-bram")
            .expect("bram reconnect");
        let lobby = post(
            resumed.port,
            &json!({
                "op": "lobby",
                "connection_id": "studio-gm",
                "connection_token": seat_for(resumed.port, true).unwrap().connection_token,
            }),
        )
        .unwrap();
        assert_eq!(lobby["turn_order"], json!(["ada", "bram"]), "{lobby}");
        assert_eq!(lobby["seats"]["ada"]["claimed"], true, "{lobby}");
        assert_eq!(lobby["seats"]["bram"]["claimed"], true, "{lobby}");
        let ada_view = project_desk(ada.port, ada.token(), false).expect("ada after restart");
        let bram_view = project_desk(bram.port, bram.token(), false).expect("bram after restart");
        assert!(
            ada_view.to_string().contains("the lantern is lit"),
            "{ada_view}"
        );
        assert!(
            !bram_view.to_string().contains("the lantern is lit"),
            "{bram_view}"
        );
        assert!(!ada_view.to_string().contains("the-bell-is-under-the-dock"));
        assert!(!bram_view.to_string().contains("the bell is under the dock"));
        let gm_view = project(resumed.port, true).expect("gm after restart");
        assert_eq!(gm_view["secret"], "the-bell-is-under-the-dock");
        let prompt = post(
            resumed.port,
            &json!({
                "op": "prompt",
                "connection_id": "studio-gm",
                "connection_token": seat_for(resumed.port, true).unwrap().connection_token,
            }),
        )
        .unwrap();
        let prompt_text = prompt.to_string();
        assert!(
            prompt_text.contains("Approve this action before it runs."),
            "{prompt}"
        );
        let replayed = post(
            ada.port,
            &json!({
                "op": "submit",
                "connection_id": seat_for_token(ada.port, ada.token()).unwrap().connection_id,
                "connection_token": ada.token(),
                "command": {
                    "type": "play",
                    "schema": 1,
                    "id": "cmd-mark",
                    "procedure": "mark",
                    "actor": "ada",
                    "inputs": {}
                }
            }),
        )
        .unwrap();
        assert_eq!(replayed["duplicate"], true, "{replayed}");
        let gm_reconnect = post(
            resumed.port,
            &json!({
                "op": "reconnect",
                "connection_id": "studio-gm",
                "connection_token": seat_for(resumed.port, true).unwrap().connection_token,
                "campaign_id": "dock",
            }),
        )
        .unwrap();
        assert!(
            gm_reconnect.to_string().contains("Ada lights the lantern."),
            "{gm_reconnect}"
        );
        drop(ada);
        drop(bram);
        drop(resumed);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A model that answers every request with the same words, and hands over
    /// what it was asked.
    fn model_server(words: &'static str) -> (String, std::sync::mpsc::Receiver<String>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let (heard, asked) = std::sync::mpsc::channel();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { return };
                let mut bytes = Vec::new();
                let mut chunk = [0; 4096];
                loop {
                    let text = String::from_utf8_lossy(&bytes).into_owned();
                    if let Some((head, body)) = text.split_once("\r\n\r\n") {
                        let length = head
                            .to_ascii_lowercase()
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length:")?.trim().parse().ok()
                            })
                            .unwrap_or(0usize);
                        if body.len() >= length {
                            let _ = heard.send(text);
                            break;
                        }
                    }
                    match stream.read(&mut chunk) {
                        Ok(read) if read > 0 => bytes.extend_from_slice(&chunk[..read]),
                        _ => break,
                    }
                }
                let body = json!({"choices": [{"message": {"content": words}}]}).to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (url, asked)
    }

    /// Play on a save that the Python rules began says so and leaves the save
    /// alone. A new game of the same scenario still starts.
    #[test]
    fn an_old_save_is_refused_and_a_new_game_starts() {
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-native-old-save");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("table.sqlite");
        let scenario = crate::hold::scenarios_dir().join("ember_hollow.yaml");
        let mut old = campaign_from_scenario(&scenario, "ember-hollow").unwrap();
        old["procedure_state"] = json!({"executor": "python"});
        old["runtime"] = json!({"kind": "checks", "executor": "python"});
        let mut store = enedi_core::store::Store::open(db.to_str().unwrap()).unwrap();
        store.save_snapshot(&old).unwrap();
        store.close().map_err(|err| err.1).unwrap();
        // A Mac's own SQLite leaves files beside the save, so the folder is compared whole.
        let kept = || -> std::collections::BTreeMap<_, _> {
            let files = std::fs::read_dir(&root).unwrap().map(Result::unwrap);
            files
                .map(|file| (file.file_name(), std::fs::read(file.path()).unwrap()))
                .collect()
        };
        let before = kept();
        let play = |fresh| {
            start(
                scenario.to_str().unwrap(),
                "ember-hollow",
                &launch(),
                fresh,
                db.to_str().unwrap(),
            )
        };
        let refused = play(false).err().expect("an old save is refused");
        assert_eq!(refused, enedi_core::catalogue_play::live::OLD_SAVE);
        assert!(kept() == before, "a refusal changed the save");
        drop(play(true).expect("a new game starts"));
        drop(play(false).expect("the new game goes on"));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The model picked in Studio's settings narrates both kinds of table, and
    /// its key is on no command line and in no reply.
    #[test]
    fn the_model_studio_chose_runs_the_table() {
        // Made here, so no shell or editor on this computer already shows it.
        let key = format!("studio-model-{}", std::process::id());
        let key = key.as_str();
        unsafe { std::env::set_var("ENEDI_HOST", host_bin()) };
        let root = temp_root("studio-native-ai");
        std::fs::create_dir_all(&root).unwrap();
        let dock = root.join("dock.yaml");
        std::fs::write(
            &dock,
            "id: dock\ntitle: Dock\nstarting_location: dock\nparty:\n- id: pc\n\
             locations:\n- id: dock\n  name: Dock\n  description: Wet boards.\n\
             procedures:\n- id: mark\n  player_action: true\n  steps:\n\
             \x20 - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n",
        )
        .unwrap();
        let minster = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
        for (file, id) in [(dock, "dock"), (minster, "minster-requiem")] {
            let (url, asked) = model_server("Rain drums on the boards.");
            let chosen = Launch {
                provider: "openai".into(),
                model: "house-model".into(),
                api_url: url,
                api_key: key.into(),
                manual: false,
                ..launch()
            };
            let db = root.join(format!("{id}.sqlite"));
            let desk = start(
                file.to_str().unwrap(),
                id,
                &chosen,
                true,
                db.to_str().unwrap(),
            )
            .expect("the table starts");
            let token = desk.token().to_string();
            desk_http(
                desk.port,
                &token,
                true,
                "POST",
                "/api/seats/claim",
                Some(&json!({"seat": "pc"})),
            )
            .expect("claim pc");
            #[cfg(target_os = "linux")]
            assert!(
                !command_lines().contains(key),
                "the key is on a command line"
            );
            let state = desk_http(
                desk.port,
                &token,
                true,
                "POST",
                "/api/turn",
                Some(&json!({"text": "I listen to the weather."})),
            )
            .expect("the model answers");
            let said = state["transcript"].to_string();
            assert!(said.contains("I listen to the weather."), "{id}: {said}");
            assert!(said.contains("Rain drums on the boards."), "{id}: {said}");
            assert!(!state.to_string().contains(key));
            let request = asked.recv_timeout(Duration::from_secs(5)).unwrap();
            assert!(request.contains("house-model"), "{id}");
            assert!(request.contains(key), "{id}");
            drop(desk);
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(target_os = "linux")]
    fn command_lines() -> String {
        std::fs::read_dir("/proc")
            .unwrap()
            .flatten()
            .filter_map(|entry| std::fs::read(entry.path().join("cmdline")).ok())
            .map(|line| String::from_utf8_lossy(&line).into_owned())
            .collect()
    }
}
