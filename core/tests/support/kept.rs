//! Games that a release played and that today's Enedi must still open.
//!
//! `core/examples/keep_game.rs` plays a game on the table host of a release and keeps
//! its save here. `core/tests/kept_games.rs` opens every kept save with the host of
//! this checkout. Both talk to the host as a browser does, so this file holds no rule.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const CAMPAIGN: &str = "table";
/// The GM's desk in a list of steps. Every other name is a seat.
pub const GM: &str = "gm";
const GM_KEY: &str = "the-gm-key";
const GUEST_KEY: &str = "the-guest-key";

/// The cookies of each person's browser.
pub type People = BTreeMap<String, BTreeMap<String, String>>;

/// One thing that somebody at the table does.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Step {
    pub who: String,
    pub path: String,
    pub body: Value,
}

/// What a kept game looked like when its host was stopped: `told.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Told {
    pub release: String,
    pub scenario: String,
    pub seats: Vec<String>,
    pub next: Vec<Step>,
    pub then: BTreeMap<String, Value>,
    /// The cookies of each browser, so that the same people come back.
    pub people: People,
    /// What each person at the table saw.
    pub shown: BTreeMap<String, Value>,
}

/// The parts of a page that belong to the game and not to one connection.
pub fn page(state: &Value) -> Value {
    let mut kept = json!({});
    for name in [
        "seat",
        "pc",
        "facts",
        "objectives",
        "journal",
        "ground",
        "transcript",
        "procedure_prompt",
        "roll_continue",
        "turn_order",
        "ruleset",
    ] {
        if state.get(name).is_some() {
            kept[name] = state[name].clone();
        }
    }
    kept["location"] = state["location"]["id"].clone();
    // The words of this line may be made plainer. That somebody is waited for may not change.
    let waiting = state["authored"]["waiting"].as_str().unwrap_or_default();
    kept["waiting"] = json!(!waiting.is_empty());
    for name in ["tracks", "resources", "zones"] {
        if state["authored"].get(name).is_some() {
            kept["authored"][name] = state["authored"][name].clone();
        }
    }
    kept
}

/// One running table. It is killed when it is let go, as a power cut does it.
pub struct Table {
    child: Child,
    address: String,
    pub people: People,
}

impl Drop for Table {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Table {
    /// Start `host` on a save, with the content that the save was played with.
    pub fn open(host: &Path, content: &Path, scenario: &str, save: &Path) -> Result<Table, String> {
        let troubles = save.with_extension("troubles.txt");
        let log = std::fs::File::create(&troubles).map_err(|err| err.to_string())?;
        let mut command = Command::new(host);
        command
            .env_clear()
            .env("HOME", content)
            .env("PATH", "/nowhere")
            .env("DM_ENGINE_DIR", content)
            .env("DM_CONTENT", content)
            .env("DM_TABLE_MANUAL", "1")
            .env("ENEDI_HOST_TOKEN", GM_KEY)
            .env("ENEDI_GUEST_TOKEN", GUEST_KEY)
            .current_dir(content);
        // Windows gives a program no sockets without this one.
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        let mut child = command
            .arg("--db")
            .arg(save)
            .args(["--campaign", CAMPAIGN, "--bind", "127.0.0.1:0"])
            .arg("--scenario")
            .arg(content.join("scenarios").join(scenario))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .map_err(|err| err.to_string())?;
        let mut line = String::new();
        let mut out = BufReader::new(child.stdout.take().expect("its output"));
        out.read_line(&mut line).map_err(|err| err.to_string())?;
        match line.trim().strip_prefix("enedi-host ") {
            Some(address) => Ok(Table {
                address: address.to_string(),
                child,
                people: BTreeMap::new(),
            }),
            None => {
                let _ = child.wait();
                Err(std::fs::read_to_string(&troubles).unwrap_or_default())
            }
        }
    }

    pub fn state(&mut self, who: &str) -> Result<Value, String> {
        self.ask(who, "GET", "/api/state", "")
    }

    /// Do a step, and throw the dice that it stops on.
    pub fn does(&mut self, step: &Step) -> Result<Value, String> {
        let mut body = step.body.clone();
        // An answer to an open question is named by its button, since its id is the roll's.
        if let Some(label) = body["action"]
            .as_str()
            .and_then(|a| a.strip_prefix("label:"))
        {
            let state = self.state(&step.who)?;
            let offers = state["authored"]["actions"].as_array();
            let offer = offers.and_then(|all| all.iter().find(|one| one["label"] == label));
            body["action"] = offer.ok_or(format!("no button says {label}"))?["id"].clone();
        }
        let mut said = self.ask(&step.who, "POST", &step.path, &body.to_string())?;
        for _ in 0..8 {
            if !matches!(&said["roll_continue"], Value::Object(_) | Value::Bool(true)) {
                break;
            }
            let roll = json!({"type": "continue_roll"}).to_string();
            said = self.ask(&step.who, "POST", "/api/act", &roll)?;
        }
        Ok(said)
    }

    /// What each person sees now.
    pub fn shown(&mut self, seats: &[String]) -> Result<BTreeMap<String, Value>, String> {
        let mut shown = BTreeMap::new();
        for who in [GM.to_string()].iter().chain(seats) {
            shown.insert(who.clone(), page(&self.state(who)?));
        }
        Ok(shown)
    }

    fn ask(&mut self, who: &str, method: &str, path: &str, body: &str) -> Result<Value, String> {
        let key = if who == GM { GM_KEY } else { GUEST_KEY };
        let jar = self
            .people
            .entry(who.to_string())
            .or_insert_with(|| BTreeMap::from([("dm_token".to_string(), key.to_string())]));
        let cookies: Vec<String> = jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let broken = |err: std::io::Error| format!("{method} {path}: {err}");
        let mut stream = TcpStream::connect(&self.address).map_err(broken)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(60)))
            .map_err(broken)?;
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nCookie: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            self.address,
            cookies.join("; "),
            body.len()
        );
        stream.write_all(request.as_bytes()).map_err(broken)?;
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).map_err(broken)?;
        let reply = String::from_utf8_lossy(&reply);
        let (head, said) = reply.split_once("\r\n\r\n").ok_or("an empty answer")?;
        for line in head.lines() {
            let Some((name, cookie)) = line.split_once(": ") else {
                continue;
            };
            let pair = cookie.split(';').next().unwrap_or("");
            if let (true, Some((name, value))) = (
                name.eq_ignore_ascii_case("set-cookie"),
                pair.split_once('='),
            ) {
                jar.insert(name.into(), value.into());
            }
        }
        if head.split(' ').nth(1) != Some("200") {
            let why = serde_json::from_str::<Value>(said).unwrap_or_default();
            return Err(format!("{who} {method} {path} {body}: {}", why["error"]));
        }
        serde_json::from_str(said).map_err(|err| err.to_string())
    }
}

/// The folder of this file's games and saves.
pub fn folder() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/kept")
}
