//! What `enedi_host` does without serving a table: check a scenario, import
//! it, print a table's state, or run its demo.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::thread;

use serde_json::{json, Value};

use crate::catalogue_play::live;
use crate::content;
use crate::native_host::NativeHost;
use crate::scenario_check;
use crate::scenario_seed::{campaign_from_scenario, scenario_is_catalog};
use crate::table_ai::{self, TableAi, Turn};
use crate::typed_line;

/// Read the file with the Rust importer and say what it kept.
pub fn import(scenario: &str) -> Result<String, String> {
    let document = document(scenario)?;
    Ok(format!("Rust import kept {}.", id_of(&document)))
}

/// Whether this scenario can be played, and what is wrong when it cannot.
pub fn validate(scenario: &str) -> Result<String, String> {
    let path = Path::new(scenario);
    let document = document(scenario)?;
    let mut issues = scenario_check::issues(&document);
    if scenario_is_catalog(path)? {
        issues.extend(live::check(&document));
    } else {
        let campaign = campaign_from_scenario(path, "check")?;
        if let Some(message) = crate::packages::compile_note(&campaign["document"].to_string()) {
            issues.push(format!("the rules do not compile: {message}"));
        } else {
            let rules = &campaign["document"];
            let mut found = crate::procedure_diagnose::diagnose(rules);
            found.extend(crate::procedure_diagnose::unplayable(rules));
            issues.extend(
                found
                    .iter()
                    .map(|fault| format!("{}: {}", fault.path, fault.message)),
            );
        }
    }
    let id = id_of(&document);
    if issues.is_empty() {
        return Ok(format!(
            "Scenario {id} is play-ready. {}",
            scenario_check::summary(&document)
        ));
    }
    let mut lines = vec![format!("Scenario {id}: {} issue(s)", issues.len())];
    lines.extend(issues.iter().map(|issue| format!("  - {issue}")));
    Ok(lines.join("\n"))
}

/// The GM's view of the table as JSON.
pub fn print_state(host: &NativeHost) -> Result<String, String> {
    serde_json::to_string_pretty(&state(host)?).map_err(|err| err.to_string())
}

fn state(host: &NativeHost) -> Result<Value, String> {
    if host.has_catalog() {
        return ask(host, "GET", "/api/state", json!({}));
    }
    let snapshot = host.table();
    let mut campaign = snapshot["campaigns"][&host.campaign_id].clone();
    campaign["campaign_id"] = campaign["id"].clone();
    campaign["transcript"] = snapshot["transcript"].clone();
    Ok(campaign)
}

fn ask(host: &NativeHost, method: &str, path: &str, body: Value) -> Result<Value, String> {
    let (_, reply) = host.catalog_request(json!({
        "method": method, "path": path, "seat": "", "gm": true, "body": body,
    }))?;
    Ok(match reply.get("state") {
        Some(state) => state.clone(),
        None => reply,
    })
}

/// Play the scenario's demo at a table that is thrown away: a person runs the
/// first half, and a stand-in for the model the second.
pub fn demo(scenario: &str, seed: Option<&str>, out: &mut dyn Write) -> Result<(), String> {
    let path = Path::new(scenario);
    let script = script_beside(path)?;
    let folder = Folder::new()?;
    let database = folder.0.join("demo.sqlite").to_string_lossy().into_owned();
    let open = |ai: Option<TableAi>, reset: bool| -> Result<NativeHost, String> {
        let campaign = campaign_from_scenario(path, "demo")?;
        let host = NativeHost::open(&database, "demo", campaign)?.with_ai(ai);
        if scenario_is_catalog(path)? {
            host.start_catalog(scenario, reset, seed, &[])?;
        }
        host.request(json!({
            "op": "tokens",
            "host_token": crate::native_desk::fresh_id("host"),
            "guest_token": crate::native_desk::fresh_id("guest"),
        }))?;
        Ok(host)
    };
    let failed = |err: std::io::Error| err.to_string();

    writeln!(out, "--- A person runs the table ---").map_err(failed)?;
    let host = open(None, true)?;
    let mut told = lines(&state(&host)?).len();
    for step in list(&script, "gm") {
        let line = step
            .as_str()
            .map_or_else(|| step.to_string(), str::to_string);
        writeln!(out, ">>> {line}").map_err(failed)?;
        let done = match step.as_str() {
            Some(line) => say(&host, line, true),
            None => act(&host, step, out),
        };
        if let Err(message) = done {
            writeln!(out, "   [refused] {message}").map_err(failed)?;
        }
        told = tell(&state(&host)?, told, out).map_err(failed)?;
    }
    drop(host);

    writeln!(
        out,
        "\n--- A model runs the table. It proposes, and the engine decides ---"
    )
    .map_err(failed)?;
    let turns: Vec<(String, String)> = list(&script, "model")
        .map(|row| {
            let words = |key: &str| row[key].as_str().unwrap_or("").to_string();
            (words("say"), words("reply"))
        })
        .collect();
    let url = stand_in(turns.clone())?;
    // The table reads the same settings a real model would arrive in.
    for (name, value) in [
        ("DM_TABLE_MANUAL", ""),
        ("DM_PROVIDER", "openai"),
        ("DM_OPENAI_URL", url.as_str()),
        ("DM_OPENAI_KEY", ""),
        ("DM_OPENAI_MODEL", "demo"),
    ] {
        std::env::set_var(name, value);
    }
    let host = open(TableAi::from_env(), false)?;
    for (line, _) in &turns {
        writeln!(out, ">>> {line}").map_err(failed)?;
        if let Err(message) = say(&host, line, false) {
            writeln!(out, "   [refused] {message}").map_err(failed)?;
        }
        told = tell(&state(&host)?, told, out).map_err(failed)?;
    }
    writeln!(out, "\n--- The table as saved ---\n{}", print_state(&host)?).map_err(failed)
}

/// Do one step of the script as the GM: a power of the desk by its `op`, or a
/// rule a character plays, `{"seat": .., "play": .., "target": .., "answers": [..]}`.
fn act(host: &NativeHost, step: &Value, out: &mut dyn Write) -> Result<Value, String> {
    let send = |op: &str, mut command: Value| -> Result<Value, String> {
        table_ai::hosted(host, |connection_id, connection_token| {
            command["id"] = json!(crate::native_desk::fresh_id("demo"));
            let reply = host.client_request(json!({
                "op": op, "connection_id": connection_id, "connection_token": connection_token,
                "command": command,
            }))?;
            if reply["ok"] == true {
                return Ok(reply);
            }
            Err(reply["message"].as_str().unwrap_or("refused").to_string())
        })
    };
    if step["op"].is_string() {
        return send("scenario", step.clone());
    }
    let mut reply = send(
        "submit",
        json!({"schema": 1, "type": "play", "procedure": step["play"], "actor": step["seat"],
            "target": step["target"], "inputs": {}}),
    )?;
    for answer in list(step, "answers") {
        reply = send(
            "submit",
            json!({"schema": 1, "type": "answer", "actor": step["seat"],
                "choice": {"value": answer}}),
        )?;
    }
    for event in list(&reply["result"], "events").filter(|event| event["id"] == "say") {
        let words = event["payload"]["text"].as_str().unwrap_or("").trim();
        writeln!(out, "   [rules] {words}").map_err(|err| err.to_string())?;
    }
    Ok(reply)
}

fn say(host: &NativeHost, line: &str, as_gm: bool) -> Result<Value, String> {
    if host.has_catalog() {
        let voice = if as_gm { "gm" } else { "" };
        let mut state = ask(
            host,
            "POST",
            "/api/turn",
            json!({"text": line, "as": voice}),
        )?;
        // A live roll stops until its player presses Continue. Nobody is at
        // the demo's table to press it.
        while state["roll_continue"] == true {
            state = ask(host, "POST", "/api/act", json!({"type": "continue_roll"}))?;
        }
        return Ok(state);
    }
    table_ai::hosted(host, |connection_id, connection_token| {
        if as_gm {
            return table_ai::narrate(host, connection_id, line);
        }
        match table_ai::turn(host, connection_id, connection_token, "", line) {
            Turn::Done => Ok(()),
            Turn::Busy => Err("the table is still answering".into()),
            Turn::Stopped => Err("the reply was stopped".into()),
            Turn::Refused(message) | Turn::Unanswered(message) => Err(message),
        }
    })?;
    state(host)
}

fn lines(state: &Value) -> Vec<&Value> {
    list(state, "transcript").collect()
}

/// Print what the table has heard since the first `told` lines.
fn tell(state: &Value, told: usize, out: &mut dyn Write) -> std::io::Result<usize> {
    let heard = lines(state);
    for row in heard.iter().skip(told) {
        let role = row["role"].as_str().unwrap_or("player");
        let text = row["text"].as_str().unwrap_or("").trim();
        if role != "player" && !text.is_empty() {
            writeln!(out, "   [{role}] {text}")?;
        }
    }
    Ok(heard.len())
}

/// Answer each line with its reply, once. A table that asks again about the
/// same line has its narration already.
fn stand_in(turns: Vec<(String, String)>) -> Result<String, String> {
    let listener = TcpListener::bind("127.0.0.1:0").map_err(|err| err.to_string())?;
    let url = format!(
        "http://{}/v1",
        listener.local_addr().map_err(|err| err.to_string())?
    );
    thread::spawn(move || {
        let mut turns = turns;
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let Some(asked) = read_request(&mut stream) else {
                continue;
            };
            let said = turns
                .iter_mut()
                .rev()
                .find(|(line, _)| asked.contains(json!(line).to_string().trim_matches('"')));
            // First the table asks which press a line means. The script has only
            // the telling, so it is kept for the question after that.
            let words = if asked.contains(typed_line::ASKING) {
                Some(json!({"choice": 0, "to": 0}).to_string())
            } else {
                said.map(|(_, reply)| std::mem::take(reply))
            };
            let body = json!({"choices": [{"message": {"content": words}}]}).to_string();
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
        }
    });
    Ok(url)
}

fn read_request(stream: &mut impl Read) -> Option<String> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        if let Some(head) = bytes.windows(4).position(|four| four == b"\r\n\r\n") {
            let length = String::from_utf8_lossy(&bytes[..head])
                .to_ascii_lowercase()
                .lines()
                .find_map(|line| line.strip_prefix("content-length:")?.trim().parse().ok())
                .unwrap_or(0usize);
            if bytes.len() >= head + 4 + length {
                return Some(String::from_utf8_lossy(&bytes[head + 4..]).into_owned());
            }
        }
        match stream.read(&mut chunk) {
            Ok(read) if read > 0 => bytes.extend_from_slice(&chunk[..read]),
            _ => return None,
        }
    }
}

fn script_beside(scenario: &Path) -> Result<Value, String> {
    let stem = scenario
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let path: PathBuf = scenario
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("..")
        .join("demos")
        .join(format!("{stem}.json"));
    let text = std::fs::read_to_string(&path)
        .map_err(|_| format!("{stem} has no demo. Add one at demos/{stem}.json."))?;
    serde_json::from_str(&text).map_err(|err| format!("demos/{stem}.json: {err}"))
}

fn document(scenario: &str) -> Result<Value, String> {
    let (document, beside) = content::import_table_file(scenario, &["procedures", "document"])
        .map_err(|err| {
            format!("Rust import refused '{scenario}'. Nothing was imported.\n  - {err}")
        })?;
    Ok(document.unwrap_or(Value::Object(beside)))
}

fn id_of(document: &Value) -> String {
    format!("'{}'", document["id"].as_str().unwrap_or(""))
}

fn list<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// A folder that is removed with the demo.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Result<Self, String> {
        let path = std::env::temp_dir().join(crate::native_desk::fresh_id("enedi-demo"));
        std::fs::create_dir_all(&path).map_err(|err| err.to_string())?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
