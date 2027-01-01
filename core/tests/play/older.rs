//! The table host with a rulebook written before procedures.
//!
//! A copy that somebody made of a shipped rulebook back then still plays by it. The
//! folder of [`older_games`] keeps the shipped games as they were.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use rusqlite::types::ValueRef;
use rusqlite::Connection;
use serde_json::{json, Value};

use crate::program::{Desk, Program, GUEST};
use crate::table::{engine_folder, list, Folder, Read as _};

pub const DECIDER: &str = "small-judge";
pub const NARRATOR: &str = "teller";

pub fn older_games() -> PathBuf {
    engine_folder().join("tests/python_games")
}

/// A scenario with a fight in it, for whichever rulebook has none of its own.
pub fn fight(ruleset: &str) -> String {
    format!(
        "id: yard
title: The Yard
ruleset: {ruleset}
starting_location: yard
locations:
- {{id: yard, name: The Yard, exits: [gate], description: A walled yard., features: [{{id: well, name: Well, text: Cold water.}}]}}
- {{id: gate, name: The Gate, exits: [yard], description: Iron bars.}}
items:
- {{id: lamp, name: Lamp, kind: light, light: 1, at: yard}}
npcs:
- {{id: warden, name: Warden, location: yard, personality: gruff}}
party:
- {{id: pc, name: Ada, hp: 20, ac: 12, to_hit: 4, damage: 1d8, abilities: {{STR: 2}}, inventory: [lamp]}}
encounters:
- {{id: brawl, name: Brawl, location: yard, enemies: [{{id: brute, name: Brute, hp: 9, ac: 11, to_hit: 3, damage: 1d6}}]}}
objectives:
- {{name: Cross the yard, description: Reach the gate.}}
"
    )
}

/// One of the kept scenarios, or a small yard that the named rulebook plays.
pub fn written(name: &str, folder: &Path) -> PathBuf {
    let kept = older_games().join("scenarios").join(format!("{name}.yaml"));
    if kept.is_file() {
        return kept;
    }
    let path = folder.join("yard.yaml");
    std::fs::write(&path, fight(name)).expect("the scenario");
    path
}

/// The host as Studio starts it, with these books. A person is the GM unless
/// `model` says how to reach one.
pub fn older_host(
    save: &Path,
    scenario: &Path,
    content: &Path,
    model: &[(&str, &str)],
) -> Result<Program, String> {
    let content = content.to_str().expect("a path");
    let mut settings = vec![("DM_CONTENT", content), ("ENEDI_CATALOG_SEED", "5")];
    if model.is_empty() {
        settings.push(("DM_TABLE_MANUAL", "1"));
    }
    settings.extend(model);
    Program::try_start(save, scenario, &[], &settings)
}

/// Every row of the save.
pub fn kept(save: &Path) -> Value {
    let file = Connection::open(save).expect("the save");
    let rows = |ask: &str| -> Value {
        let mut ask = file.prepare(ask).expect("a table");
        let wide = ask.column_count();
        let rows = ask.query_map([], |row| {
            Ok(list((0..wide).map(
                |at| match row.get_ref(at).expect("a column") {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(number) => json!(number),
                    ValueRef::Real(number) => json!(number),
                    ValueRef::Text(text) => json!(String::from_utf8_lossy(text)),
                    ValueRef::Blob(bytes) => json!(bytes),
                },
            )))
        });
        list(rows.expect("a table").map(|row| row.expect("a row")))
    };
    let names = rows("SELECT name FROM sqlite_master WHERE type='table'");
    crate::table::object(names.rows().iter().map(|name| {
        let name = name[0].s();
        (
            name.to_string(),
            rows(&format!("SELECT * FROM {name} ORDER BY rowid")),
        )
    }))
}

#[derive(Default)]
struct Mind {
    replies: VecDeque<Option<Value>>,
    asked: Vec<Value>,
    held_back: bool,
}

/// A model server that gives each question the next reply, when it may.
#[derive(Clone)]
pub struct Model {
    mind: Arc<(Mutex<Mind>, Condvar)>,
    pub url: String,
}

/// What a model writes: a text, and the actions it asks for.
pub fn tells(narration: &str, actions: Value) -> Option<Value> {
    Some(json!({"narration": narration, "actions": actions}))
}

impl Model {
    pub fn start() -> Model {
        let door = TcpListener::bind("127.0.0.1:0").expect("a door");
        let url = format!("http://{}", door.local_addr().expect("a door"));
        let model = Model {
            mind: Arc::default(),
            url,
        };
        let listening = model.clone();
        std::thread::spawn(move || {
            for caller in door.incoming().flatten() {
                let model = listening.clone();
                std::thread::spawn(move || model.serve(caller));
            }
        });
        model
    }

    /// The next replies. `None` is a model that breaks down.
    pub fn will_say(&self, replies: impl IntoIterator<Item = Option<Value>>) {
        self.mind.0.lock().expect("the model").replies = replies.into_iter().collect();
    }

    pub fn asked(&self) -> Vec<Value> {
        self.mind.0.lock().expect("the model").asked.clone()
    }

    pub fn forget(&self) {
        self.mind.0.lock().expect("the model").asked.clear();
    }

    /// Keep every answer back until this is called with `false`.
    pub fn hold_back(&self, held: bool) {
        self.mind.0.lock().expect("the model").held_back = held;
        self.mind.1.notify_all();
    }

    fn answer(&self, question: Value) -> Option<Value> {
        let mut mind = self.mind.0.lock().expect("the model");
        // Taken before the wait, so that a stopped question cannot take the next one's.
        let reply = mind.replies.pop_front();
        mind.asked.push(question);
        let wait = Duration::from_secs(20);
        let _held = self
            .mind
            .1
            .wait_timeout_while(mind, wait, |mind| mind.held_back)
            .expect("the model");
        reply.unwrap_or_else(|| tells("", json!([])))
    }

    fn serve(&self, caller: TcpStream) {
        let mut reader = BufReader::new(caller.try_clone().expect("a caller"));
        let (mut line, mut first, mut length) = (String::new(), String::new(), 0);
        while reader.read_line(&mut line).is_ok_and(|read| read > 2) {
            if first.is_empty() {
                first = line.clone();
            }
            if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                length = size.trim().parse().expect("a length");
            }
            line.clear();
        }
        let (status, body) = if first.starts_with("POST") {
            let mut asked = vec![0; length];
            reader.read_exact(&mut asked).expect("the question");
            match self.answer(serde_json::from_slice(&asked).expect("the question")) {
                None => (500, json!({"error": "out of memory"})),
                Some(reply) => {
                    let mut says = reply["narration"].s().to_string();
                    if reply["actions"].truthy() {
                        says += &format!("\n```json\n{}\n```", reply["actions"]);
                    }
                    (200, json!({"message": {"content": says}}))
                }
            }
        } else {
            (200, json!({"models": []}))
        };
        let body = body.to_string();
        // A question that was stopped has nobody left to read the answer.
        let _ = write!(
            &caller,
            "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
    }
}

/// A table whose GM is a model, with one player in the first seat.
pub struct ModelTable {
    pub model: Model,
    pub host: Desk,
    pub player: Desk,
    pub save: PathBuf,
    _program: Program,
    _folder: Folder,
}

impl ModelTable {
    pub fn new(provider: &str, name: &str) -> ModelTable {
        let folder = Folder::new();
        let scenario = written(name, folder.path());
        ModelTable::of(provider, &scenario, folder)
    }

    pub fn of(provider: &str, scenario: &Path, folder: Folder) -> ModelTable {
        let model = Model::start();
        let settings = [
            ("DM_PROVIDER", provider),
            ("DM_OLLAMA_URL", &model.url),
            ("DM_NARRATOR_MODEL", NARRATOR),
            ("DM_DECIDER_MODEL", DECIDER),
        ];
        let save = folder.path().join("table.sqlite");
        let program = older_host(&save, scenario, &older_games(), &settings);
        let program = program.unwrap_or_else(|why| panic!("{why}"));
        let (host, player) = (program.desk(crate::program::HOST), program.desk(GUEST));
        let seats = player.get("/api/seats").1;
        let (status, said) =
            player.post("/api/seats/claim", json!({"seat": seats["seats"][0]["id"]}));
        assert_eq!(status, 200, "{said}");
        let save = folder.path().join("table.sqlite.catalog.sqlite");
        ModelTable {
            model,
            host,
            player,
            save,
            _program: program,
            _folder: folder,
        }
    }

    /// The player tells the GM something.
    pub fn say(&self, text: &str) -> (u16, Value) {
        self.player.post("/api/turn", json!({"text": text}))
    }
}
