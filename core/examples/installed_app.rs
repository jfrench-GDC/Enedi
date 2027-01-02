//! M8: play the installed app from a blank library to a reopened game.
//!
//!   installed_app <Enedi.app, or the Windows folder> [--report FILE]
//!
//! It takes the app's own table host and content, and nothing of the checkout.
//! The host runs with no environment but its own, and every interpreter name on its
//! PATH is a trap. A creator makes a rule set and a scenario on the host's Studio
//! pages, sells them, and a buyer installs them. They are played alone and with a
//! person as GM and two seats, killed in the middle, started again, replayed,
//! exported and opened in another library.
//!
//! The shop is the hosted service's code in this process, so no account is needed.
//! The window of the app is not pressed here.
//!
//!   installed_app <the same> --providers [--download] [--report FILE]
//!
//! It tries what the app can do with a model or a download instead: see
//! `installed_app/providers.rs`.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use enedi_core::campaign_backup::{self, Reason};
use enedi_core::library::{
    current_pin, package_ruleset, package_scenario, pinned_content, saved_campaign, sha256_hex,
    Installed, Library, Shelf, Source, Wanted,
};
use enedi_core::packages::{campaign_pin, listing_key, move_saved_campaign, Dependency};
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::{scenario_file, stats, store::Store};
use serde_json::{json, Value};

#[path = "installed_app/providers.rs"]
mod providers;
#[path = "../tests/support/mod.rs"]
mod shop;
pub use providers::providers;
use shop::{Shop, BUYER, SELLER};

const GM: &str = "the-gm-key";
const GUEST: &str = "the-guest-key";

/// Programs that must not be needed. Each is a trap on the host's PATH.
const TRAPS: &[&str] = &[
    "python",
    "python3",
    "pip",
    "node",
    "npm",
    "npx",
    "ruby",
    "perl",
    "sh",
    "bash",
    "osascript",
];

const RULES: &str = r#"{
  "id": "tide-rules", "name": "Tide rules",
  "procedures": {"procedures": [
    {"id": "haul", "label": "Haul the net", "player_action": true, "steps": [
      {"op": "roll", "as": "pull", "count": {"lit": 1}, "sides": {"lit": 6}, "reduce": "sum"},
      {"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": "tide-table"}}]},
    {"id": "signal", "label": "Signal the shore", "player_action": true, "steps": [
      {"op": "choice", "as": "answer", "type": "number", "participant": "gm",
       "prompt": "How many lamps answer?",
       "external": {"domain": {"type": "integer", "min": 1, "max": 6}, "audience": "gm",
                    "timeout": "hold", "continuation": "resume"}},
      {"op": "advance", "track": "lamps", "amount": {"ref": "answer"}}]}
  ], "tracks": [{"id": "lamps", "label": "Lamps", "initial": 0, "max": 6}]}
}"#;

const SCENARIO: &str = "id: night-dock
title: The Night Dock
description: A dock with one lamp.
ruleset: tide-rules
author: A creator
starting_location: pier
locations:
- id: pier
  name: The Pier
  description: Wet boards.
  exits: [vault]
  features:
  - {id: crate, name: A crate, text: It holds rope.}
- {id: vault, name: The Vault, exits: [pier]}
npcs:
- {id: mara, name: Mara, location: pier, personality: MARA-PRIVATE}
facts:
- {id: tide-table, text: The tide turns at nine., known_by: []}
- {id: smuggler, text: SECRET-SMUGGLER is Mara., kind: gm_secret}
objectives:
- {name: Open the vault, description: Find a way in.}
items:
- {id: ledger, name: A ledger, at: pier, feature: crate, text: LEDGER-PAGE}
party:
- {id: ada, name: Ada}
- {id: bram, name: Bram}
";

/// The app as it is installed.
pub struct App {
    pub host: PathBuf,
    pub engine: PathBuf,
    pub web: PathBuf,
}

impl App {
    /// `Enedi.app` or its Contents on a Mac. On Windows everything is in one folder.
    pub fn at(folder: &Path) -> Self {
        let name = format!("enedi_host{}", std::env::consts::EXE_SUFFIX);
        let contents = folder.join("Contents");
        let contents = if contents.is_dir() {
            contents
        } else {
            folder.to_path_buf()
        };
        if contents.join("MacOS").is_dir() {
            let engine = contents.join("Resources/engine");
            return Self {
                host: contents.join("MacOS").join(name),
                web: engine.join("studio-web"),
                engine,
            };
        }
        Self {
            host: contents.join(name),
            engine: contents.join("engine"),
            web: contents.join("studio-web"),
        }
    }
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn every_file(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                folders.push(entry.path());
            } else {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// Every file of the package with its size and digest. A script, an interpreter or a
/// library of one stops the run.
pub fn contents(folder: &Path) -> Vec<Value> {
    const PROGRAMS: &[&str] = &["Enedi", "Enedi.exe", "enedi_host", "enedi_host.exe"];
    // What the Windows installer adds beside the app, to take it away again.
    const REMOVER: &str = "unins000.exe";
    // What wasm-bindgen writes beside the browser build. Only a browser runs it.
    const GLUE: &[&str] = &["app.js", "app.d.ts", "app_bg.wasm.d.ts"];
    const REFUSED: &[&str] = &[
        "py", "pyc", "whl", "sh", "bash", "command", "js", "mjs", "cjs", "ts", "rb", "pl", "php",
        "lua", "dylib", "so", "dll", "node", "jar", "scpt",
    ];
    let mut rows = Vec::new();
    for path in every_file(folder) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let within = path
            .strip_prefix(folder)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let bytes = std::fs::read(&path).unwrap();
        let ending = name.rsplit_once('.').map_or("", |(_, end)| end);
        let page = within.split_once("studio-web/");
        let glue =
            page.is_some_and(|(_, page)| GLUE.contains(&page) || page.starts_with("snippets/"));
        assert!(
            glue || !REFUSED.contains(&ending),
            "the package holds {within}, which another program would run"
        );
        assert!(
            !bytes.starts_with(b"#!"),
            "the package holds a script, {within}"
        );
        let machine_code = [
            &b"\x7fELF"[..],
            b"MZ",
            b"\xcf\xfa\xed\xfe",
            b"\xca\xfe\xba\xbe",
        ];
        if machine_code.iter().any(|mark| bytes.starts_with(mark)) {
            assert!(
                PROGRAMS.contains(&name.as_str()) || within == REMOVER,
                "the package holds a program that is not Enedi's, {within}"
            );
            for library in ["libpython", "Python.framework", "libnode.", "pyo3_runtime"] {
                let found = bytes
                    .windows(library.len())
                    .any(|at| at == library.as_bytes());
                assert!(!found, "{within} names {library}");
            }
        }
        rows.push(json!({"path": within, "bytes": bytes.len(), "sha256": sha256_hex(&bytes)}));
    }
    rows
}

/// A folder of programs that leave a mark when anything starts them.
struct Traps {
    bin: PathBuf,
    marks: PathBuf,
}

impl Traps {
    fn set(root: &Path) -> Self {
        let traps = Self {
            bin: root.join("traps"),
            marks: root.join("trapped"),
        };
        for name in TRAPS {
            let path = traps.bin.join(name);
            let mark = traps.marks.display();
            put(
                &path,
                format!("#!/bin/sh\necho {name} >> '{mark}'\nexit 1\n").as_bytes(),
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let open = std::fs::Permissions::from_mode(0o755);
                std::fs::set_permissions(&path, open).unwrap();
            }
        }
        traps
    }

    /// That a trap marks a start, so an empty mark file means something.
    #[cfg(unix)]
    fn works(&self) {
        let started = Command::new("python3").env("PATH", &self.bin).status();
        assert!(!started.unwrap().success());
        assert!(self.marks.is_file(), "the trap did not go off");
        std::fs::remove_file(&self.marks).unwrap();
    }

    fn untouched(&self) {
        let marks = std::fs::read_to_string(&self.marks).unwrap_or_default();
        assert!(marks.is_empty(), "the installed app started {marks}");
    }
}

/// Where one person keeps their library and saves.
struct Home<'a> {
    app: &'a App,
    traps: &'a Traps,
    folder: PathBuf,
    /// The settings Studio passes on for a model. With none, a person is the GM.
    model: Vec<(&'static str, String)>,
}

impl Home<'_> {
    fn content(&self) -> PathBuf {
        self.folder.join("content")
    }

    fn save(&self, name: &str) -> String {
        let path = self.folder.join("saves").join(format!("{name}.sqlite"));
        path.to_string_lossy().into_owned()
    }

    fn command(&self, content: &Path) -> Command {
        let mut command = Command::new(&self.app.host);
        command
            .env_clear()
            .env("HOME", &self.folder)
            .env("PATH", &self.traps.bin)
            .env("DM_ENGINE_DIR", &self.app.engine)
            .env("DM_CONTENT", content)
            .env("DM_STUDIO_WEB", &self.app.web)
            .env("ENEDI_HOST_TOKEN", GM)
            .env("ENEDI_GUEST_TOKEN", GUEST)
            .current_dir(&self.folder);
        if self.model.is_empty() {
            command.env("DM_TABLE_MANUAL", "1");
        }
        command.envs(self.model.iter().map(|(name, value)| (name, value)));
        // Windows gives a program no sockets without this one.
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
        command
    }

    /// Start a table, as Studio does, and wait for its address.
    fn table(&self, save: &str, campaign: &str, scenario: &Path) -> Table {
        std::fs::create_dir_all(self.folder.join("saves")).unwrap();
        let content = scenario.parent().and_then(Path::parent).unwrap();
        let database = self.save(save);
        let mut command = self.command(content);
        let seed = format!("{database}.{campaign}.seed.json");
        if Path::new(&seed).is_file() {
            command.args(["--seed", &seed]);
        }
        let mut child = command
            .args(["--db", &database, "--campaign", campaign])
            .args(["--bind", "127.0.0.1:0", "--scenario"])
            .arg(scenario)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap())
            .read_line(&mut line)
            .unwrap();
        let address = line
            .trim()
            .strip_prefix("enedi-host ")
            .unwrap_or_else(|| panic!("the table did not start: {line}"))
            .to_string();
        Table { child, address }
    }
}

struct Table {
    child: Child,
    address: String,
}

impl Drop for Table {
    /// As a crash or a power cut does it: nothing is asked and nothing is flushed.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// One browser with its cookies.
#[derive(Clone)]
struct Browser {
    jar: BTreeMap<String, String>,
}

impl Browser {
    fn with(key: &str) -> Self {
        Self {
            jar: BTreeMap::from([("dm_token".into(), key.into())]),
        }
    }

    fn send(&mut self, table: &Table, method: &str, path: &str, body: &str) -> (u16, String) {
        self.sends(table, method, path, "application/json", body.as_bytes())
    }

    fn sends(
        &mut self,
        table: &Table,
        method: &str,
        path: &str,
        kind: &str,
        body: &[u8],
    ) -> (u16, String) {
        let mut stream = TcpStream::connect(&table.address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(180)))
            .unwrap();
        let jar: Vec<String> = self.jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {}\r\nCookie: {}\r\n\
             Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            table.address,
            jar.join("; "),
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
        let mut reply = Vec::new();
        stream.read_to_end(&mut reply).unwrap();
        let reply = String::from_utf8_lossy(&reply);
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        for line in head.lines() {
            let Some(cookie) = line.strip_prefix("Set-Cookie: ") else {
                continue;
            };
            let pair = cookie.split(';').next().unwrap_or("");
            if let Some((name, value)) = pair.split_once('=') {
                self.jar.insert(name.into(), value.into());
            }
        }
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, body.to_string())
    }

    fn get(&mut self, table: &Table, path: &str) -> Value {
        let (status, body) = self.send(table, "GET", path, "");
        assert_eq!(status, 200, "GET {path}: {body}");
        serde_json::from_str(&body).unwrap()
    }

    fn tries(&mut self, table: &Table, path: &str, body: &Value) -> (u16, Value) {
        let (status, reply) = self.send(table, "POST", path, &body.to_string());
        (status, serde_json::from_str(&reply).unwrap_or(Value::Null))
    }

    fn does(&mut self, table: &Table, path: &str, body: Value) -> Value {
        let (status, reply) = self.tries(table, path, &body);
        assert_eq!(status, 200, "POST {path} {body}: {reply}");
        reply
    }

    fn sits(table: &Table, seat: &str) -> Self {
        let mut browser = Self::with(GUEST);
        browser.get(table, "/api/state");
        browser.does(table, "/api/seats/claim", json!({"seat": seat}));
        browser
    }
}

/// What a page shows, without what belongs to one connection or moment.
fn steady(mut state: Value) -> Value {
    if let Some(state) = state.as_object_mut() {
        for passing in ["revision", "join_url", "connection_id", "command_id"] {
            state.remove(passing);
        }
    }
    state
}

fn copy_folder(from: &Path, to: &Path) {
    for path in every_file(from) {
        put(
            &to.join(path.strip_prefix(from).unwrap()),
            &std::fs::read(&path).unwrap(),
        );
    }
}

fn source(id: &str, file: &str, ruleset: &str) -> Source {
    Source {
        id: id.into(),
        title: id.into(),
        file: file.into(),
        ruleset: ruleset.into(),
        ..Source::default()
    }
}

/// The scenario file that this campaign plays, laid out as Studio does it.
fn playing(home: &Home, library: &Library, row: &Installed, save: &str) -> PathBuf {
    let database = home.save(save);
    let pin = saved_campaign(&database, &row.local_id)
        .and_then(|saved| campaign_pin(&saved))
        .or_else(|| current_pin(&row.file, &library.installed))
        .unwrap();
    let content = home.folder.join(format!("{save}.content"));
    pinned_content(&library.shelf, &library.installed, &pin, &content)
        .unwrap()
        .unwrap_or_else(|| library.shelf.scenarios.join(&row.file))
}

/// The whole journey. Returns what was done, for the release record.
pub fn journey(app: &App, root: &Path) -> Vec<Value> {
    let begun = Instant::now();
    let mut told: Vec<Value> = Vec::new();
    let mut done = |step: &str, what: String| {
        println!("{:>6.1}s  {step}: {what}", begun.elapsed().as_secs_f32());
        told.push(json!({"step": step, "result": what}));
    };
    let traps = Traps::set(root);
    #[cfg(unix)]
    traps.works();
    let home = |name: &str| {
        let home = Home {
            app,
            traps: &traps,
            folder: root.join(name),
            model: Vec::new(),
        };
        // Studio copies the app's content to the person's own folder at its first start.
        for part in ["scenarios", "rulesets"] {
            copy_folder(&app.engine.join(part), &home.content().join(part));
        }
        home
    };

    // Every shipped game starts from the package.
    let creator = home("creator");
    let mut games = Vec::new();
    for path in every_file(&app.engine.join("scenarios")) {
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if path.parent() != Some(&app.engine.join("scenarios")) || name.ends_with("_journal.yaml") {
            continue;
        }
        let checked = creator
            .command(&app.engine)
            .args(["--validate", "--scenario"])
            .arg(&path)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&checked.stdout).into_owned();
        assert!(said.contains("is play-ready"), "{name}: {said}");
        let mut gm = Browser::with(GM);
        let table = creator.table(&format!("shipped-{name}"), "shipped", &path);
        let state = gm.get(&table, "/api/state");
        assert!(state["location"].is_object(), "{name}: {state}");
        games.push(name);
    }
    assert!(!games.is_empty(), "the package holds no game");
    done(
        "Shipped games",
        format!("{} start: {}", games.len(), games.join(", ")),
    );

    // Create a rule set and a scenario on the host's Studio pages.
    let shipped = creator.content().join("scenarios").join(&games[0]);
    {
        let desk = creator.table("desk", "desk", &shipped);
        let mut gm = Browser::with(GM);
        gm.get(&desk, "/api/state");
        if app.web.is_dir() {
            for page in ["/studio", "/gm", "/play"] {
                let (status, html) = gm.send(&desk, "GET", page, "");
                assert!(status == 200 && html.contains("/app.js"), "{page}: {html}");
            }
            for file in ["/app.js", "/app_bg.wasm"] {
                let (status, _) = gm.send(&desk, "GET", file, "");
                assert_eq!(status, 200, "{file} is not in the package");
            }
            done(
                "Pages",
                "the library, the GM's desk and the player's desk open".into(),
            );
        }
        let rules = json!({"id": "tide-rules", "text": RULES});
        gm.does(&desk, "/api/studio/rules", rules.clone());
        let (status, _) = gm.tries(&desk, "/api/studio/rules", &rules);
        assert_eq!(
            status, 400,
            "a save that names no revision wrote over a rule set"
        );
        let scenario = json!({"file": "night-dock.yaml", "text": SCENARIO});
        let made = gm.does(&desk, "/api/studio/scenario", scenario);
        let mut edit = json!({"file": "night-dock.yaml", "revision": made["revision"]});
        edit["text"] = json!(SCENARIO.replace("Wet boards.", "Dry boards."));
        gm.does(&desk, "/api/studio/scenario", edit);
        let mut player = Browser::with(GUEST);
        let (status, _) = player.tries(&desk, "/api/studio/scenario", &json!({}));
        assert_eq!(status, 403, "a player reached the host's library");
        done(
            "Create",
            "a rule set and a scenario, saved, edited and saved again".into(),
        );
    }

    // Publish both, and install them in another person's library.
    let mut shop = Shop { state: json!({}) };
    let no_pictures = |_: &str, _: &str| -> Option<PathBuf> { None };
    let seller = Shelf::at(&creator.content());
    let need = |version: i64| Dependency {
        kind: "ruleset".into(),
        item_id: "tide-rules".into(),
        listing_key: listing_key(SELLER, "ruleset", "tide-rules"),
        version,
        id: "tide-rules".into(),
        title: "Tide rules".into(),
    };
    let pack = |needs: i64| {
        let scenario = source("night-dock", "night-dock.yaml", "tide-rules");
        package_scenario(&scenario, &[need(needs)], &seller, &no_pictures, &|_| false)
            .unwrap()
            .bytes
    };
    let book = source("tide-rules", "tide-rules.json", "");
    let rules = package_ruleset(&book, &seller, &no_pictures).unwrap();
    shop.publish("ruleset", "tide-rules", &rules.bytes);
    let first = shop.publish("scenario", "night-dock", &pack(1));
    let buyer = home("buyer");
    let mut library = Library {
        shelf: Shelf::at(&buyer.content()),
        installed: Vec::new(),
        listed: BTreeMap::new(),
        scenario_ids: BTreeSet::new(),
        ruleset_ids: BTreeSet::new(),
        built_in: BTreeSet::new(),
    };
    let add = |library: &mut Library, shop: &mut Shop, id: &str| {
        let shop = std::cell::RefCell::new(shop);
        let wanted = Wanted {
            submission_id: id.into(),
            listing_key: listing_key(SELLER, "scenario", "night-dock"),
            kind: "scenario".into(),
            item_id: "night-dock".into(),
            title: "The Night Dock".into(),
            least: 1,
            route: "/install",
        };
        let fetch = |id: &str, route: &str| shop.borrow_mut().fetch(BUYER, id, route);
        library.add(&wanted, &fetch).unwrap()
    };
    let row = add(&mut library, &mut shop, &first);
    assert_eq!(
        library.installed.len(),
        2,
        "the rule set came with the scenario"
    );
    done(
        "Publish and install",
        format!("version {} with its rule set", row.version),
    );

    // Alone, with nobody running the table.
    let game = playing(&buyer, &library, &row, "solo");
    prepare(&buyer, "solo", &game, &library, &row);
    {
        let table = buyer.table("solo", &row.local_id, &game);
        let mut ada = Browser::sits(&table, "ada");
        let seen = ada.does(&table, "/api/examine", json!({"feature": "crate"}));
        assert!(seen.to_string().contains("It holds rope."), "{seen}");
        ada.does(&table, "/api/take", json!({"item": "ledger"}));
        let haul = json!({"type": "play", "procedure": "haul", "command_id": "haul-1"});
        let seen = ada.does(&table, "/api/act", haul);
        assert!(
            seen.to_string().contains("The tide turns at nine."),
            "{seen}"
        );
        ada.does(&table, "/api/move", json!({"location": "vault"}));
        done(
            "Play alone",
            "examine, take, a rolled rule and a move".into(),
        );
    }

    // A person as GM and two seats. The table is killed while the GM's answer is owed.
    let game = playing(&buyer, &library, &row, "group");
    prepare(&buyer, "group", &game, &library, &row);
    let (mut gm, mut ada, mut bram);
    let (before, asked);
    {
        let table = buyer.table("group", &row.local_id, &game);
        gm = Browser::with(GM);
        gm.get(&table, "/api/state");
        ada = Browser::sits(&table, "ada");
        bram = Browser::sits(&table, "bram");
        let taken = Browser::with(GUEST);
        let (status, _) = {
            let mut late = taken;
            late.get(&table, "/api/state");
            late.tries(&table, "/api/seats/claim", &json!({"seat": "ada"}))
        };
        assert_eq!(status, 400, "two people sat in one seat");
        ada.does(&table, "/api/examine", json!({"feature": "crate"}));
        ada.does(&table, "/api/take", json!({"item": "ledger"}));
        ada.does(&table, "/api/read", json!({"item": "ledger"}));
        let note = json!({"op": "note_save", "title": "Hooks", "body": "GM-ONLY-NOTE"});
        gm.does(&table, "/api/gm/act", note);
        let seen = bram.get(&table, "/api/state");
        let (status, refused) = bram.tries(&table, "/api/take", &json!({"item": "ledger"}));
        assert_eq!(status, 400, "{refused}");
        assert_eq!(steady(bram.get(&table, "/api/state")), steady(seen));
        asked = json!({"type": "play", "procedure": "signal", "command_id": "signal-1"});
        bram.does(&table, "/api/act", asked.clone());
        before = [
            steady(gm.get(&table, "/api/state")),
            steady(ada.get(&table, "/api/state")),
            steady(bram.get(&table, "/api/state")),
        ];
        assert!(
            before[0].to_string().contains("How many lamps answer?"),
            "{}",
            before[0]
        );
        for private in [
            "SECRET-SMUGGLER",
            "MARA-PRIVATE",
            "GM-ONLY-NOTE",
            "LEDGER-PAGE",
        ] {
            assert!(
                !before[2].to_string().contains(private),
                "Bram was sent {private}"
            );
        }
        assert!(
            before[1].to_string().contains("LEDGER-PAGE"),
            "Ada read the ledger"
        );
        done(
            "Play with a GM",
            "two seats, a secret kept, and a question waiting for the GM".into(),
        );
    }

    // Start it again: the same browsers, the same game, and the question still waits.
    {
        let table = buyer.table("group", &row.local_id, &game);
        let after = [
            steady(gm.get(&table, "/api/state")),
            steady(ada.get(&table, "/api/state")),
            steady(bram.get(&table, "/api/state")),
        ];
        for (was, is) in before.iter().zip(&after) {
            same(was, is, "the restart");
        }
        // A page that never heard the answer sends its command again.
        bram.does(&table, "/api/act", asked);
        same(
            &before[2],
            &steady(bram.get(&table, "/api/state")),
            "a repeated command",
        );
        gm.does(
            &table,
            "/api/gm/act",
            json!({"op": "procedure_answer", "value": 4}),
        );
        let seen = gm.get(&table, "/api/state");
        assert!(
            !seen["procedure_prompt"].is_object(),
            "{}",
            seen["procedure_prompt"]
        );
        let lamps = &bram.get(&table, "/api/state")["authored"]["tracks"];
        assert_eq!(lamps[0]["current"], 4, "{lamps}");
        let aim = json!({"op": "objective", "name": "Open the vault", "status": "complete"});
        gm.does(&table, "/api/gm/act", aim);
        done(
            "Interrupt and restart",
            "three browsers came back and the GM answered".into(),
        );
    }

    // Replay. A live table throws its dice live, so Stats says so. A seeded playtest of
    // the same installed game plays again to the same end.
    let content = buyer.content().to_string_lossy().into_owned();
    let look = |save: &str, args: &[&str]| -> Value {
        let mut all = vec![
            "--scenario".to_string(),
            game.to_string_lossy().into_owned(),
        ];
        all.extend(args.iter().map(|arg| arg.to_string()));
        stats::query(save, &content, &all).unwrap().unwrap()
    };
    let group = buyer.save("group");
    let story = look(&group, &["--cmd", "dossier", "--campaign", &row.local_id]);
    assert!(!story["timeline"].as_array().unwrap().is_empty(), "{story}");
    let live = look(&group, &["--cmd", "replay", "--campaign", &row.local_id]);
    assert_eq!(live["reason"], "non_deterministic", "{live}");
    let tests = buyer.save("playtests");
    let batch = [
        "--cmd",
        "batch",
        "--n-det",
        "2",
        "--n-live",
        "0",
        "--step-cap",
        "12",
    ];
    look(&tests, &batch);
    let store = Store::open(&tests).unwrap();
    let mut asked = store
        .connection()
        .prepare("SELECT id FROM campaigns")
        .unwrap();
    let runs = asked.query_map([], |row| row.get::<_, String>(0)).unwrap();
    let runs: Vec<String> = runs.map(Result::unwrap).collect();
    assert_eq!(runs.len(), 2, "{runs:?}");
    for run in &runs {
        let again = look(&tests, &["--cmd", "replay", "--campaign", run]);
        assert_eq!(again["ok"], true, "{again}");
    }
    done(
        "Replay",
        "the live game is told step by step, and 2 seeded games replayed".into(),
    );

    // Export the scenario and the game, and open both in a third library.
    let reader = home("reader");
    copy_folder(
        &game.parent().unwrap().with_file_name("rulesets"),
        &reader.content().join("rulesets"),
    );
    let scenarios = game.parent().unwrap();
    let file = game.file_name().unwrap().to_str().unwrap();
    let mut opened = Vec::new();
    for encoding in ["json", "yaml"] {
        let out = root.join("out").join(encoding);
        let away = scenario_file::export(scenarios, file, encoding, &out).unwrap();
        let shelf = reader.folder.join(encoding).join("scenarios");
        let back = scenario_file::import(&shelf, &json!({"path": away})).unwrap();
        assert_eq!(back["missing"], json!([]), "{back}");
        let report = enedi_core::content::import_scenario_file(
            shelf.join(back["file"].as_str().unwrap()).to_str().unwrap(),
        );
        let report: Value = serde_json::from_str(&report).unwrap();
        opened.push(report["document"].clone());
    }
    assert_eq!(opened[0], opened[1], "the two formats differ");
    assert_eq!(opened[0]["locations"][0]["description"], "Dry boards.");
    let title = "The Night Dock";
    let backups = root.join("out/backups");
    let backup =
        campaign_backup::back_up(&group, &row.local_id, title, Reason::Asked, &backups).unwrap();
    let kept = reader.folder.join("saves/backups");
    let landed = reader.save("group");
    campaign_backup::restore(&landed, &row.local_id, &backup.file, &kept).unwrap();
    let [was, is] = [&buyer, &reader].map(|home| {
        let table = home.table("group", &row.local_id, &game);
        let mut gm = Browser::with(GM);
        let state = steady(gm.get(&table, "/api/state"));
        (
            state,
            gm.get(&table, "/api/gm/world")["desk"]["notes"].clone(),
        )
    });
    assert_eq!(was.1, is.1);
    assert!(is.1.to_string().contains("GM-ONLY-NOTE"), "{}", is.1);
    assert_eq!(is.0["location"], was.0["location"]);
    assert_eq!(is.0["transcript"], was.0["transcript"]);
    assert_eq!(is.0["objectives"], was.0["objectives"]);
    done(
        "Export and reopen",
        "the scenario in two formats, and the game in another library".into(),
    );

    // An update leaves the game on its version until it is asked for, and goes back.
    {
        let desk = creator.table("desk", "desk", &shipped);
        let mut gm = Browser::with(GM);
        let held = gm.get(&desk, "/api/studio/scenario?file=night-dock.yaml");
        let text = held["text"]
            .as_str()
            .unwrap()
            .replace("Dry boards.", "New boards.");
        let edit = json!({"file": "night-dock.yaml", "revision": held["revision"], "text": text});
        gm.does(&desk, "/api/studio/scenario", edit);
    }
    let second = shop.publish("scenario", "night-dock", &pack(1));
    let newer = add(&mut library, &mut shop, &second);
    let shown = |library: &Library, row: &Installed| {
        let game = playing(&buyer, library, row, "group");
        prepare(&buyer, "group", &game, library, row);
        let table = buyer.table("group", &row.local_id, &game);
        let state = Browser::with(GM).get(&table, "/api/state");
        state["location"]["description"]
            .as_str()
            .unwrap_or("")
            .to_string()
    };
    assert_eq!(shown(&library, &newer), "Dry boards.");
    let safe =
        campaign_backup::back_up(&group, &row.local_id, title, Reason::Asked, &backups).unwrap();
    let next = library.shelf.scenarios.join(&newer.file);
    let next = campaign_from_scenario(&next, &newer.local_id).unwrap();
    let pin = current_pin(&newer.file, &library.installed).unwrap();
    move_saved_campaign(&group, &newer.local_id, &next, &pin).unwrap();
    assert_eq!(shown(&library, &newer), "New boards.");
    let older = library.roll_back(&newer.listing_key, 1).unwrap();
    assert_eq!(older.version, 1);
    let kept = buyer.folder.join("saves/backups");
    campaign_backup::restore(&group, &row.local_id, &safe.file, &kept).unwrap();
    assert_eq!(shown(&library, &older), "Dry boards.");
    done(
        "Update and roll back",
        "the library and the game went to version 2 and back".into(),
    );

    // A save of the form before this one opens. One that Python played is refused, and
    // its file is left as it was.
    let old = |save: &str, change: &dyn Fn(&rusqlite::Connection)| {
        let database = buyer.save(save);
        let mut campaign = campaign_from_scenario(&game, &row.local_id).unwrap();
        campaign["scenario_id"] = campaign["scenario"]["id"].clone();
        campaign["procedure_state"] = json!({"executor": "rust"});
        let mut store = Store::open(&database).unwrap();
        store.save_snapshot(&campaign).unwrap();
        store.close().map_err(|err| err.1).unwrap();
        let save = rusqlite::Connection::open(&database).unwrap();
        save.execute_batch("DROP TABLE session_host; PRAGMA user_version = 3;")
            .unwrap();
        change(&save);
        save.close().map_err(|err| err.1).unwrap();
        database
    };
    old("form-3", &|_| ());
    {
        let table = buyer.table("form-3", &row.local_id, &game);
        let state = Browser::with(GM).get(&table, "/api/state");
        // Before the live table was saved, the file had no turn to go on with, so the
        // game begins where its scenario does.
        assert_eq!(state["location"]["id"], "pier", "{}", state["location"]);
    }
    let python = old("python", &|save| {
        let changed = save.execute(
            "UPDATE campaigns SET procedure_state = replace(procedure_state, 'rust', 'python')",
            [],
        );
        assert_eq!(changed.unwrap(), 1);
    });
    let bytes = std::fs::read(&python).unwrap();
    let refused = buyer
        .command(&content_of(&game))
        .args(["--db", &python, "--campaign", &row.local_id, "--scenario"])
        .arg(&game)
        .output()
        .unwrap();
    let why = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && why.contains("older version of Enedi"),
        "{why}"
    );
    assert!(
        bytes == std::fs::read(&python).unwrap(),
        "a refusal changed the save"
    );
    done(
        "Older saves",
        "the form before this one opens, and a Python save is refused".into(),
    );

    traps.untouched();
    done(
        "No interpreter",
        format!("none of {} was started", TRAPS.join(", ")),
    );
    told
}

fn content_of(scenario: &Path) -> PathBuf {
    scenario
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .to_path_buf()
}

/// What Studio does before each start: write down the campaign that a new game would
/// begin from, with the version it plays, and save it when nothing is saved yet.
fn prepare(home: &Home, save: &str, game: &Path, library: &Library, row: &Installed) {
    let database = home.save(save);
    let mut campaign = campaign_from_scenario(game, &row.local_id).unwrap();
    campaign["package"] = json!(current_pin(&row.file, &library.installed).unwrap());
    put(
        Path::new(&format!("{database}.{}.seed.json", row.local_id)),
        campaign.to_string().as_bytes(),
    );
    let mut store = Store::open(&database).unwrap();
    if store.load_snapshot(&row.local_id).is_err() {
        store.save_snapshot(&campaign).unwrap();
    }
}

fn same(was: &Value, is: &Value, after: &str) {
    if was == is {
        return;
    }
    let (Some(was), Some(is)) = (was.as_object(), is.as_object()) else {
        panic!("{after} changed {was} to {is}");
    };
    let keys: BTreeSet<&String> = was.keys().chain(is.keys()).collect();
    for key in keys {
        assert_eq!(was.get(key), is.get(key), "{after} changed {key}");
    }
}

#[allow(dead_code)]
fn main() {
    let mut folder = None;
    let mut report = None;
    let (mut models, mut download) = (false, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--report" => report = args.next(),
            "--providers" => models = true,
            "--download" => download = true,
            _ => folder = Some(PathBuf::from(arg)),
        }
    }
    let folder = folder
        .expect("name the installed app")
        .canonicalize()
        .unwrap();
    let package = contents(&folder);
    println!(
        "{} files in the package, and no script or interpreter",
        package.len()
    );
    let root = std::env::temp_dir().join(format!("enedi-installed-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    // Named in full, because a host is started from another folder.
    let root = root.canonicalize().unwrap();
    let app = App::at(&folder);
    let steps = if models {
        providers(&app, &root, true, download)
    } else {
        journey(&app, &root)
    };
    if let Some(file) = report {
        let told = json!({
            "system": std::env::consts::OS, "processor": std::env::consts::ARCH,
            "steps": steps, "package": package,
        });
        std::fs::write(file, serde_json::to_string_pretty(&told).unwrap()).unwrap();
    }
    let _ = std::fs::remove_dir_all(&root);
}
