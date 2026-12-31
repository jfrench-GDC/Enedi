//! The table host as a browser meets it: one running program, asked over HTTP.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use serde_json::{json, Value};

use crate::table::{engine_folder, Folder, Read as _};

pub const HOST: &str = "host-of-this-test";
pub const GUEST: &str = "guest-of-this-test";

/// What the program said to one request.
pub struct Reply {
    pub status: u16,
    pub headers: BTreeMap<String, String>,
    pub bytes: Vec<u8>,
}

impl Reply {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }

    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or_else(|_| panic!("not JSON: {}", self.text()))
    }

    pub fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }
}

/// Send one request and read the whole answer.
pub fn send(
    address: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> Reply {
    let mut stream = open_request(address, method, path, headers, body);
    let mut said = vec![];
    stream.read_to_end(&mut said).expect("the whole answer");
    let split = said
        .windows(4)
        .position(|four| four == b"\r\n\r\n")
        .expect("the end of the headers");
    let head = String::from_utf8_lossy(&said[..split]).into_owned();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .and_then(|line| line.split(' ').nth(1)?.parse().ok());
    let mut headers = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once(':').expect("a header");
        let kept: &mut String = headers.entry(name.to_lowercase()).or_default();
        if !kept.is_empty() {
            kept.push('\n');
        }
        kept.push_str(value.trim());
    }
    Reply {
        status: status.expect("a status"),
        headers,
        bytes: said[split + 4..].to_vec(),
    }
}

/// Send one request, and leave the answer in the stream.
pub fn open_request(
    address: &str,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &[u8],
) -> TcpStream {
    let mut stream = TcpStream::connect(address).expect("the table host");
    stream
        .set_read_timeout(Some(Duration::from_secs(60)))
        .expect("a time limit");
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\n");
    if method != "GET" {
        head += &format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        );
    }
    for (name, value) in headers {
        head += &format!("{name}: {value}\r\n");
    }
    stream
        .write_all(format!("{head}\r\n").as_bytes())
        .expect("the request");
    stream.write_all(body).expect("the request");
    stream
}

/// One browser at the table: it keeps its cookies.
#[derive(Clone)]
pub struct Desk {
    address: RefCell<String>,
    cookies: RefCell<BTreeMap<String, String>>,
}

impl Desk {
    /// A browser that has not opened the table's page yet.
    pub fn stranger(address: &str) -> Desk {
        Desk {
            address: RefCell::new(address.into()),
            cookies: RefCell::default(),
        }
    }

    /// A browser that was let in with this key.
    pub fn new(address: &str, token: &str) -> Desk {
        let desk = Desk::stranger(address);
        desk.cookies
            .borrow_mut()
            .insert("dm_token".into(), token.into());
        desk
    }

    /// The table was opened again at another address.
    pub fn moved_to(&self, address: &str) {
        *self.address.borrow_mut() = address.into();
    }

    pub fn cookie(&self) -> String {
        let cookies = self.cookies.borrow();
        let rows: Vec<String> = cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        rows.join("; ")
    }

    pub fn raw(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Reply {
        let cookie = self.cookie();
        let mut headers = headers.to_vec();
        if !cookie.is_empty() {
            headers.push(("Cookie", &cookie));
        }
        let reply = send(&self.address.borrow(), method, path, &headers, body);
        for line in reply.header("set-cookie").lines() {
            if let Some((name, value)) =
                line.split(';').next().and_then(|pair| pair.split_once('='))
            {
                self.cookies
                    .borrow_mut()
                    .insert(name.trim().into(), value.trim().into());
            }
        }
        reply
    }

    pub fn get(&self, path: &str) -> (u16, Value) {
        let reply = self.raw("GET", path, &[], b"");
        (reply.status, reply.json())
    }

    pub fn post(&self, path: &str, body: Value) -> (u16, Value) {
        let reply = self.raw("POST", path, &[], body.to_string().as_bytes());
        (reply.status, reply.json())
    }

    /// What this desk shows now.
    pub fn state(&self) -> Value {
        let (status, state) = self.get("/api/state");
        assert_eq!(status, 200, "{state}");
        state
    }

    /// Press an action of the rulebook.
    pub fn press(&self, action: &str, command: &str, more: Value) -> (u16, Value) {
        let mut body = json!({"type": "kernel_action", "action": action, "command_id": command});
        body.update(more);
        self.post("/api/act", body)
    }
}

/// `enedi_host` on this save, on a machine that has no Python.
pub fn host_command(save: &Path, scenario: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_enedi_host"));
    command
        .arg("--db")
        .arg(save)
        .args(["--campaign", "table", "--scenario"])
        .arg(scenario);
    command
        .env("PATH", "/nowhere")
        .env("DM_PYTHON", "/nowhere/python")
        .env_remove("DM_PROVIDER");
    command
        .env("ENEDI_HOST_TOKEN", HOST)
        .env("ENEDI_GUEST_TOKEN", GUEST);
    command
}

/// The running program. It is killed when the test lets go of it.
pub struct Program {
    process: Child,
    pub address: String,
}

impl Program {
    /// Start `enedi_host` on `save`, on a machine that has no Python.
    pub fn start(
        save: &Path,
        scenario: &Path,
        extra: &[&str],
        settings: &[(&str, &str)],
    ) -> Program {
        Program::try_start(save, scenario, extra, settings).unwrap_or_else(|why| panic!("{why}"))
    }

    /// The same, for a table that may be refused.
    pub fn try_start(
        save: &Path,
        scenario: &Path,
        extra: &[&str],
        settings: &[(&str, &str)],
    ) -> Result<Program, String> {
        let mut command = host_command(save, scenario);
        // Away from engine/, so that no shelf is found by chance.
        command
            .current_dir(save.parent().expect("a folder"))
            .args(extra);
        command.envs(settings.iter().copied());
        Program::run(command, save.with_extension("troubles.txt"))
    }

    /// Start the table with this command, or say why it stopped.
    pub fn run(mut command: Command, troubles: PathBuf) -> Result<Program, String> {
        let log = std::fs::File::create(&troubles).expect("a log");
        let mut process = command
            .stdout(Stdio::piped())
            .stderr(log)
            .spawn()
            .expect("the table host");
        let mut line = String::new();
        let mut out = BufReader::new(process.stdout.take().expect("its output"));
        out.read_line(&mut line).expect("its first line");
        let Some(address) = line.strip_prefix("enedi-host ") else {
            let ended = process.wait().expect("its end");
            assert!(!ended.success(), "the table host stopped before it opened");
            return Err(std::fs::read_to_string(&troubles).expect("a log"));
        };
        let address = address.trim().to_string();
        Ok(Program { process, address })
    }

    pub fn pid(&self) -> u32 {
        self.process.id()
    }

    pub fn desk(&self, token: &str) -> Desk {
        Desk::new(&self.address, token)
    }

    /// A player's browser that sits in `seat`.
    pub fn seat(&self, seat: &str) -> Desk {
        let desk = self.desk(GUEST);
        let (status, said) = desk.post("/api/seats/claim", json!({"seat": seat}));
        assert_eq!(status, 200, "{said}");
        desk
    }
}

/// A game that needs no rulebook, for three seats.
pub const WRITTEN: &str = "
id: room
title: Three seats
starting_location: room
setup: Three seats at the table.
locations: [{id: room, name: Room, description: A bare room.}]
party:
- {id: alpha, name: Alpha, hp: 2, max_hp: 2}
- {id: beta, name: Beta, hp: 2, max_hp: 2}
- {id: gamma, name: Gamma, hp: 2, max_hp: 2}
procedures:
- id: mark
  label: Mark
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
";

/// A host with a shelf and a web folder of its own, opened by its links as a browser does.
pub struct Table {
    pub folder: Folder,
    pub scenario: PathBuf,
    /// What the command line adds.
    pub extra: Vec<String>,
    program: Option<Program>,
}

impl Table {
    /// One written game on an empty shelf.
    pub fn written(text: &str, extra: &[&str]) -> Table {
        let table = Table::on_a_shelf("room.yaml", extra);
        std::fs::write(&table.scenario, text).expect("the scenario");
        table.started()
    }

    /// A shelf with nothing on it yet, for a game that this file will hold.
    pub fn on_a_shelf(file: &str, extra: &[&str]) -> Table {
        let folder = Folder::new();
        for part in ["content", "content/scenarios", "content/rulesets", "web"] {
            std::fs::create_dir(folder.path().join(part)).expect("a folder");
        }
        // The desk page only has to exist; these tests read what it would ask for.
        std::fs::write(folder.path().join("web/index.html"), "<title>desk</title>")
            .expect("a page");
        std::fs::write(folder.path().join("web/app_bg.wasm"), b"\0asm").expect("a page");
        let scenario = folder.path().join("content/scenarios").join(file);
        let extra = extra.iter().map(|word| word.to_string()).collect();
        Table {
            folder,
            scenario,
            extra,
            program: None,
        }
    }

    pub fn started(mut self) -> Table {
        self.start();
        self
    }

    pub fn save(&self) -> PathBuf {
        self.folder.path().join("table.sqlite")
    }

    pub fn shelf(&self) -> PathBuf {
        self.folder.path().join("content")
    }

    pub fn try_start(&self, settings: &[(&str, &str)]) -> Result<Program, String> {
        let path = |part: &str| self.folder.path().join(part).to_string_lossy().into_owned();
        let (content, web, engine) = (
            path("content"),
            path("web"),
            engine_folder().to_string_lossy().into_owned(),
        );
        let mut all = vec![
            ("DM_CONTENT", content.as_str()),
            ("DM_STUDIO_WEB", web.as_str()),
            ("DM_ENGINE_DIR", engine.as_str()),
            ("ENEDI_CATALOG_SEED", "7"),
        ];
        all.extend(settings);
        let extra: Vec<&str> = self.extra.iter().map(String::as_str).collect();
        Program::try_start(&self.save(), &self.scenario, &extra, &all)
    }

    pub fn start(&mut self) {
        self.stop();
        self.program = Some(self.try_start(&[]).unwrap_or_else(|why| panic!("{why}")));
    }

    pub fn stop(&mut self) {
        self.program = None;
    }

    pub fn address(&self) -> &str {
        &self.program.as_ref().expect("a running table").address
    }

    /// A browser that opens the players' link with this key.
    pub fn browser(&self, key: &str) -> Desk {
        let desk = Desk::stranger(self.address());
        desk.raw("GET", &format!("/join?k={key}"), &[], b"");
        desk
    }

    pub fn player(&self) -> Desk {
        self.browser(GUEST)
    }

    /// A player's browser that sits in `seat`.
    pub fn seat(&self, seat: &str) -> Desk {
        let desk = self.player();
        let (status, said) = desk.post("/api/seats/claim", json!({"seat": seat}));
        assert_eq!(status, 200, "{said}");
        desk
    }

    /// A browser that opens the GM's link.
    pub fn gm(&self) -> Desk {
        let desk = Desk::stranger(self.address());
        desk.raw("GET", &format!("/gm?k={HOST}"), &[], b"");
        desk
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// A folder with a scenario beside the shipped rulebook that plays it.
pub struct Place {
    pub folder: Folder,
    pub scenario: PathBuf,
}

impl Place {
    pub fn new(game: &str, scenario: &str) -> Place {
        let folder = Folder::new();
        for part in ["scenarios", "rulesets"] {
            std::fs::create_dir(folder.path().join(part)).expect("a shelf");
        }
        let book = format!("rulesets/{game}.json");
        std::fs::copy(engine_folder().join(&book), folder.path().join(&book))
            .expect("the rulebook");
        let written = folder.path().join("scenarios/table.yaml");
        std::fs::write(&written, scenario).expect("the scenario");
        Place {
            folder,
            scenario: written,
        }
    }

    pub fn save(&self) -> PathBuf {
        self.folder.path().join("table.sqlite")
    }

    pub fn open(&self, settings: &[(&str, &str)]) -> Program {
        Program::start(&self.save(), &self.scenario, &[], settings)
    }
}
