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

/// The interpreter for the catalogue worker: an explicit `DM_PYTHON`, the
/// runtime bundled beside the engine, the usual install locations (a Finder
/// launch does not see the shell `PATH`), then `PATH`.
fn worker_python() -> String {
    static PROGRAM: OnceLock<String> = OnceLock::new();
    PROGRAM.get_or_init(find_python).clone()
}

fn python_candidates() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(path) = std::env::var("DM_PYTHON") {
        out.push(path);
    }
    let bundled = crate::hold::engine_root().join("..").join("python");
    for rel in ["bin/python3", "python.exe", "python3.exe"] {
        let path = bundled.join(rel);
        if path.is_file() {
            out.push(path.to_string_lossy().into_owned());
        }
    }
    if cfg!(windows) {
        out.extend(["py", "python", "python3"].map(String::from));
    } else {
        for path in [
            "/opt/homebrew/bin/python3",
            "/usr/local/bin/python3",
            "/Library/Frameworks/Python.framework/Versions/Current/bin/python3",
        ] {
            if Path::new(path).is_file() {
                out.push(path.into());
            }
        }
        out.extend(["python3", "python"].map(String::from));
    }
    out
}

fn python_runs(program: &str, check: &str) -> bool {
    Command::new(program)
        .args(["-c", check])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// The first Python 3 that can load the worker's dependencies, else the first Python 3 at all.
fn find_python() -> String {
    let candidates = python_candidates();
    let ready = "import sys, yaml; raise SystemExit(0 if sys.version_info >= (3, 10) else 1)";
    if let Some(found) = candidates
        .iter()
        .find(|program| python_runs(program, ready))
    {
        return found.clone();
    }
    let any = "import sys; raise SystemExit(0 if sys.version_info[0] >= 3 else 1)";
    candidates
        .iter()
        .find(|program| python_runs(program, any))
        .cloned()
        .unwrap_or_else(|| {
            candidates
                .last()
                .cloned()
                .unwrap_or_else(|| "python3".into())
        })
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
    CANCEL.store(false, Ordering::SeqCst);
    let scenario = crate::hold::scenarios_dir().join(file);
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
    prepare_campaign(database, &campaign_id, &scenario_path, fresh)?;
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
    let catalog = !hosts_scenario(scenario_path.to_str().unwrap_or(file));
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
        .env("DM_ENGINE_DIR", crate::hold::engine_root())
        .env("DM_CONTENT", crate::hold::content_root())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if catalog {
        command.env("DM_PYTHON", worker_python());
    }
    if let Some(web) = studio_web_dir() {
        command.env("DM_STUDIO_WEB", web);
    }
    let mut child = command
        .spawn()
        .map_err(|err| format!("The native host did not start: {err}"))?;
    let log = std::sync::Arc::new(Mutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let log = std::sync::Arc::clone(&log);
        thread::spawn(move || {
            let mut stderr = stderr;
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf);
            if let Ok(mut slot) = log.lock() {
                *slot = buf;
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
        "/api/cancel" | "/api/decision/cancel" => json!({
            "op": "cancel",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
            "command": body,
        }),
        "/api/shutdown" => json!({
            "op": "shutdown",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
        }),
        "/api/act" | "/api/gm/act" if procedure_body(body) => json!({
            "op": "submit",
            "connection_id": seat.connection_id,
            "connection_token": seat.connection_token,
            "command": body,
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

pub fn desk_http(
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
        .set_read_timeout(Some(Duration::from_secs(20)))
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
    fresh: bool,
) -> Result<(), String> {
    let campaign = campaign_from_scenario(scenario, campaign_id)?;
    let seed = seed_path(database, campaign_id);
    if let Some(parent) = seed.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    std::fs::write(&seed, campaign.to_string()).map_err(|err| err.to_string())?;
    let mut store = enedi_core::store::Store::open(database).map_err(|err| err.to_string())?;
    let saved = store.load_snapshot(campaign_id).ok();
    if fresh || saved.is_none() {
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

fn campaign_from_scenario(path: &Path, campaign_id: &str) -> Result<Value, String> {
    let text = std::fs::read_to_string(path).map_err(|err| err.to_string())?;
    let yaml: serde_yaml::Value = serde_yaml::from_str(&text)
        .map_err(|err| format!("The scenario could not be read: {err}"))?;
    let title = yaml
        .get("title")
        .and_then(serde_yaml::Value::as_str)
        .unwrap_or(campaign_id);
    let facts = yaml_facts(yaml.get("facts"));
    let seats = yaml_seats(yaml.get("party"));
    let mut document = procedure_document(&yaml);
    stamp_player_actions(&mut document);
    Ok(json!({
        "id": campaign_id,
        "scenario_id": campaign_id,
        "title": title,
        "status": "active",
        "ruleset": yaml.get("ruleset").and_then(serde_yaml::Value::as_str),
        "current_location": yaml.get("starting_location").and_then(serde_yaml::Value::as_str),
        "locations": yaml.get("locations").map(yaml_to_json).unwrap_or(json!([])),
        "facts": facts,
        "seats": seats,
        "turn_order": seats,
        "document": document,
        "secret": yaml.get("secret").map(|value| yaml_to_json(value)),
    }))
}

fn stamp_player_actions(document: &mut Value) {
    let Some(rows) = document.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    for row in rows {
        if row.get("player_action").is_none() {
            row["player_action"] = json!(true);
        }
        if row.get("label").is_none() {
            if let Some(id) = row.get("id").cloned() {
                row["label"] = id;
            }
        }
    }
}

fn yaml_facts(value: Option<&serde_yaml::Value>) -> Value {
    let Some(serde_yaml::Value::Sequence(rows)) = value else {
        return json!([]);
    };
    let facts: Vec<Value> = rows
        .iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(serde_yaml::Value::as_str)?;
            let text = row
                .get("text")
                .and_then(serde_yaml::Value::as_str)
                .unwrap_or("");
            let gm_only = row
                .get("gm_only")
                .and_then(serde_yaml::Value::as_bool)
                .unwrap_or(false)
                || row.get("kind").and_then(serde_yaml::Value::as_str) == Some("gm_secret");
            let known = row
                .get("known_by")
                .map(|value| yaml_to_json(value))
                .unwrap_or(json!([]));
            Some(json!({
                "id": id,
                "text": text,
                "kind": if gm_only { "gm_secret" } else { "world" },
                "known_by": known,
            }))
        })
        .collect();
    json!(facts)
}

fn yaml_seats(value: Option<&serde_yaml::Value>) -> Vec<String> {
    let Some(serde_yaml::Value::Sequence(rows)) = value else {
        return Vec::new();
    };
    rows.iter()
        .filter_map(|row| {
            row.get("id")
                .and_then(serde_yaml::Value::as_str)
                .or_else(|| row.get("name").and_then(serde_yaml::Value::as_str))
                .map(str::to_string)
        })
        .collect()
}

fn yaml_to_json(value: &serde_yaml::Value) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

fn procedure_document(yaml: &serde_yaml::Value) -> Value {
    if let Some(document) = yaml_procedures(yaml.get("procedures")) {
        return document;
    }
    if let Some(document) = yaml
        .get("document")
        .and_then(|document| yaml_procedures(document.get("procedures")))
    {
        return document;
    }
    if let Some(ruleset) = yaml.get("ruleset").and_then(serde_yaml::Value::as_str) {
        if let Some(document) = ruleset_procedures(ruleset) {
            return document;
        }
    }
    json!({"procedures": []})
}

fn yaml_procedures(value: Option<&serde_yaml::Value>) -> Option<Value> {
    let value = value?;
    let json = yaml_to_json(value);
    if json.get("procedures").and_then(Value::as_array).is_some() {
        return Some(json);
    }
    json.as_array()
        .filter(|rows| !rows.is_empty())
        .map(|rows| json!({"procedures": rows}))
}

fn ruleset_procedures(ruleset: &str) -> Option<Value> {
    if ruleset.is_empty() || ruleset.contains('/') || ruleset.contains('\\') {
        return None;
    }
    let path = crate::hold::rulesets_dir().join(format!("{ruleset}.json"));
    let text = std::fs::read_to_string(path).ok()?;
    let book: Value = serde_json::from_str(&text).ok()?;
    let procedures = book.get("procedures")?;
    if procedures
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        return Some(procedures.clone());
    }
    procedures
        .as_array()
        .filter(|rows| !rows.is_empty())
        .map(|rows| json!({"procedures": rows}))
}

pub fn hosts_scenario(file: &str) -> bool {
    let scenario = crate::hold::scenarios_dir().join(file);
    let path = if scenario.is_file() {
        scenario
    } else if Path::new(file).is_file() {
        PathBuf::from(file)
    } else {
        return false;
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(yaml) = serde_yaml::from_str::<serde_yaml::Value>(&text) else {
        return false;
    };
    procedure_document(&yaml)
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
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

    fn host_bin() -> PathBuf {
        let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let debug = manifest.join("../core/target/debug/enedi_host");
        if !debug.is_file() {
            let status = std::process::Command::new("cargo")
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

    fn launch() -> Launch {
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
        let catalog = crate::hold::scenarios_dir().join("nightmare_dicebound.yaml");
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

    pub fn studio_starts_the_native_host_for_a_catalog_table() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        unsafe { std::env::set_var("DM_PYTHON", worker_python()) };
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
        let struck = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/strike",
            Some(&json!({"target": foe["id"], "attribute": "Brawn"})),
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

    fn townsman_after_rounds(port: u16, token: &str) -> Value {
        for _ in 0..8 {
            let round = desk_http(port, token, true, "POST", "/api/round", Some(&json!({})))
                .expect("round");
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
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        unsafe { std::env::set_var("DM_PYTHON", worker_python()) };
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
        let struck = desk_http(
            port,
            &token,
            true,
            "POST",
            "/api/strike",
            Some(&json!({"target": foe["id"], "attribute": "Brawn"})),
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
        let _ = std::fs::remove_dir_all(&root);
    }

    pub fn studio_catalog_table_plays_a_round_and_keeps_it_across_a_restart() {
        let bin = host_bin();
        assert!(bin.is_file(), "build enedi_host before this Studio test");
        unsafe { std::env::set_var("ENEDI_HOST", &bin) };
        unsafe { std::env::set_var("ENEDI_CATALOG_SEED", "23") };
        unsafe { std::env::set_var("DM_PYTHON", worker_python()) };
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
            desk_http(desk.port, desk.token(), true, "POST", path, Some(&body))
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
        let script = crate::hold::source_tree().join("../core/tests/join_overlay.mjs");
        assert!(script.is_file(), "{}", script.display());
        let output = std::process::Command::new("node")
            .arg(&script)
            .env("ENEDI_JOIN_URL", &invite)
            .output()
            .expect("run the join overlay browser check");
        assert!(
            output.status.success(),
            "join overlay check failed: {}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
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
                .is_some_and(|err| err.contains("catalog action")),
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
            "/api/cancel",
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
            "/api/cancel",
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

    fn write_dock(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
        std::fs::create_dir_all(root).unwrap();
        let scenario = root.join("dock.yaml");
        std::fs::write(
            &scenario,
            "id: dock\ntitle: Dock\nstarting_location: dock\nsecret: the-bell-is-under-the-dock\nfacts:\n- id: open-fact\n  text: the lantern is lit\n  known_by: [ada]\n- id: hidden-fact\n  text: the bell is under the dock\n  kind: gm_secret\nparty:\n- id: ada\n- id: bram\nprocedures:\n- id: mark\n  steps:\n  - op: set\n    name: note\n    type: boolean\n    value: {lit: true}\n- id: ask\n  steps:\n  - op: choice\n    as: n\n    type: number\n    participant: gm\n    prompt: Approve this action before it runs.\n",
        )
        .unwrap();
        (scenario, root.join("table.sqlite"))
    }

    fn temp_root(prefix: &str) -> std::path::PathBuf {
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
}
