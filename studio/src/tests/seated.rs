//! A saved book, played by its seats at a table in this process.
//!
//! Every press goes through the desk that a browser uses, so a test here sees
//! what a player sees and is refused as a player is refused.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;

use enedi_core::native_host::{HttpMessage, NativeHost};
use enedi_core::{executor, native_desk};
use serde_json::{Value, json};

use crate::model::Book;

/// Save the draft, then its own copy, as the page's Save does twice.
pub fn save_twice(book: &Book) -> Book {
    let dir = Folder::new();
    dir.publish(book)
}

/// What a table says of a saved book's rules, in the shape the tests read.
pub fn compiled(book: &Book) -> Value {
    let Some(rules) = book.mechanics.get("procedures") else {
        return json!({"ok": true, "diagnostics": []});
    };
    // The World and Kit pages hold the places and items that the Play tab's rules use.
    let kit = json!({"items": book.kit.table("items"), "enemies": book.kit.table("enemies")});
    let world = serde_json::to_value(&book.world).unwrap();
    let doc = &enedi_core::journeys::gather(rules, &world, &kit).unwrap();
    let mut said: Vec<Value> = enedi_core::procedure_diagnose::diagnose(doc)
        .iter()
        .map(|row| json!({"path": row.path, "message": row.message}))
        .collect();
    said.extend(
        enedi_core::journeys::diagnose(doc)
            .iter()
            .map(|row| json!({"path": row.path, "message": row.message})),
    );
    json!({"ok": said.is_empty(), "diagnostics": said})
}

/// Run one action of a saved book by itself, with the seed named.
pub fn run(book: &Book, action: &str, seed: u64) -> Value {
    let session = json!({"document": book.mechanics["procedures"], "seed_state": {"state": seed}});
    let said = executor::start(&session.to_string(), action, "{}", "table", "[]", false).unwrap();
    serde_json::from_str(&said).unwrap()
}

/// A shelf and the saves beside it, removed when the test ends.
pub struct Folder(PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("studio-seats-{}-{next}", std::process::id()));
        std::fs::create_dir_all(dir.join("rulesets")).unwrap();
        std::fs::create_dir_all(dir.join("scenarios")).unwrap();
        Self(dir)
    }

    pub fn publish(&self, book: &Book) -> Book {
        crate::rules_catalog::in_overlay(&self.0.join("rulesets"), || {
            let first = crate::catalog::save_rules(book, false).unwrap();
            crate::catalog::save_rules(&first, false).unwrap()
        })
    }

    /// The published file, as a table reads it.
    pub fn file(&self, id: &str) -> Value {
        let path = self.0.join("rulesets").join(format!("{id}.json"));
        serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
    }

    /// Put a changed copy of a published file on the shelf under its own id.
    pub fn put(&self, id: &str, mut file: Value) {
        file["id"] = json!(id);
        let path = self.0.join("rulesets").join(format!("{id}.json"));
        std::fs::write(path, file.to_string()).unwrap();
    }

    pub fn open(&self, ruleset: &str, people: Value, seed: u64) -> Table {
        let id = format!("{ruleset}-scene");
        let mut scene = json!({
            "id": id, "title": "Room", "ruleset": ruleset, "starting_location": "room",
            "locations": [{"id": "room", "name": "Room"}], "facts": [],
        });
        for (key, value) in people.as_object().unwrap() {
            scene[key] = value.clone();
        }
        let path = self.0.join("scenarios").join(format!("{id}.yaml"));
        std::fs::write(&path, scene.to_string()).unwrap();
        Table::open(path, self.0.join(format!("{id}-{seed}.sqlite")), seed)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Table {
    host: NativeHost,
    scenario: PathBuf,
    db: PathBuf,
    seed: u64,
    jars: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
    steps: RefCell<Vec<(String, String, Value)>>,
}

impl Table {
    fn open(scenario: PathBuf, db: PathBuf, seed: u64) -> Self {
        let mut campaign =
            enedi_core::scenario_seed::campaign_from_scenario(&scenario, "seats").unwrap();
        campaign["seed"] = json!(seed);
        let host = NativeHost::open(&db.to_string_lossy(), "seats", campaign)
            .unwrap()
            .with_scenario(&scenario.to_string_lossy(), false);
        host.follow_scenario().unwrap();
        if !host.has_table_tokens() {
            let tokens = json!({"op": "tokens", "host_token": "host", "guest_token": "guest"});
            host.request(tokens).unwrap();
        }
        let (jars, steps) = Default::default();
        Self {
            host,
            scenario,
            db,
            seed,
            jars,
            steps,
        }
    }

    /// Close the table and open it again from its file.
    pub fn reload(self) -> Self {
        let Self {
            host,
            scenario,
            db,
            seed,
            jars,
            steps,
        } = self;
        drop(host);
        let mut again = Self::open(scenario, db, seed);
        (again.jars, again.steps) = (jars, steps);
        again
    }

    pub fn dice(&self, faces: &[i64]) {
        self.host.set_out_dice(&json!(faces));
    }

    /// A request from one seat's browser, or from the GM's.
    pub fn ask(&self, who: &str, path: &str, body: Value) -> Result<Value, String> {
        if who != "gm" && !self.jars.borrow().contains_key(who) {
            self.send(who, "/api/seats/claim", json!({"seat": who}))?;
        }
        self.send(who, path, body)
    }

    fn send(&self, who: &str, path: &str, body: Value) -> Result<Value, String> {
        let mut jars = self.jars.borrow_mut();
        let jar = jars.entry(who.into()).or_default();
        let token = if who == "gm" { "host" } else { "guest" };
        jar.entry("dm_token".into()).or_insert(token.into());
        let cookies: Vec<String> = jar.iter().map(|(k, v)| format!("{k}={v}")).collect();
        let sent = match &body {
            Value::Null => String::new(),
            body => {
                let step = (who.to_string(), path.to_string(), body.clone());
                self.steps.borrow_mut().push(step);
                body.to_string()
            }
        };
        let reply = native_desk::handle(
            &self.host,
            &HttpMessage {
                method: if sent.is_empty() { "GET" } else { "POST" }.into(),
                path: path.into(),
                query: String::new(),
                headers: format!(
                    "Cookie: {}\r\nContent-Type: application/json\r\n",
                    cookies.join("; ")
                ),
                raw: sent.clone().into_bytes(),
                body: sent,
            },
        )
        .expect("the desk has this page");
        for cookie in &reply.cookies {
            let pair = cookie.split(';').next().unwrap_or("");
            if let Some((name, value)) = pair.split_once('=') {
                jar.insert(name.trim().into(), value.trim().into());
            }
        }
        let said: Value = serde_json::from_slice(&reply.body).unwrap();
        if reply.status == 200 {
            return Ok(said);
        }
        Err(said["error"].as_str().unwrap_or_default().to_string())
    }

    pub fn act(&self, who: &str, action: &str, command: &str) -> Result<Value, String> {
        self.aim(who, action, Value::Null, command)
    }

    pub fn aim(&self, who: &str, action: &str, at: Value, command: &str) -> Result<Value, String> {
        let mut press = json!({"type": "kernel_action", "action": action, "command_id": command});
        if !at.is_null() {
            press["target"] = at;
        }
        self.ask(who, "/api/act", press)
    }

    /// The GM's answer to whatever waits for one.
    pub fn answer(&self, value: &str, command: &str) -> Result<Value, String> {
        let body = json!({
            "op": "procedure_answer", "decision": self.asked()["decision"],
            "value": value, "command_id": command,
        });
        self.ask("gm", "/api/gm/act", body)
    }

    /// What waits for the GM, as the GM's own desk shows it.
    pub fn asked(&self) -> Value {
        self.ask("gm", "/api/state", Value::Null).unwrap()["procedure_prompt"].clone()
    }

    pub fn panel(&self, who: &str) -> Value {
        self.ask(who, "/api/state", Value::Null).unwrap()["authored"].clone()
    }

    pub fn holds(&self, who: &str, resource: &str) -> i64 {
        row(&self.panel(who)["resources"], resource)["current"]
            .as_i64()
            .unwrap()
    }

    /// Why this seat cannot start the action. Empty when it can.
    pub fn blocked(&self, who: &str, action: &str) -> String {
        row(&self.panel(who)["actions"], action)["blocked"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }

    /// The answers this seat is asked to choose from.
    pub fn choices(&self, who: &str) -> Vec<String> {
        self.panel(who)["actions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .filter(|id| id.starts_with("answer-"))
            .map(str::to_string)
            .collect()
    }

    pub fn campaign(&self) -> Value {
        self.host.table()["campaigns"]["seats"].clone()
    }

    /// The played session without the log of settled commands.
    pub fn session(&self) -> Value {
        let mut session = self.campaign()["session"].clone();
        if let Some(rows) = session.as_object_mut() {
            rows.remove("command_log");
            // A table that only ever refused has a log and nothing else.
            if rows.is_empty() {
                return Value::Null;
            }
        }
        session
    }

    /// What the last accepted press came to.
    pub fn outputs(&self) -> Value {
        let session = self.session();
        let last = session["projection"]
            .as_array()
            .and_then(|rows| rows.last());
        last.map(|row| row["outputs"].clone()).unwrap_or_default()
    }

    /// The same requests at a fresh table make the same session, refusals and all.
    pub fn replays(&self) -> bool {
        let db = self.db.with_extension("again.sqlite");
        let again = Self::open(self.scenario.clone(), db, self.seed);
        for (who, path, body) in self.steps.borrow().iter() {
            let _ = again.send(who, path, body.clone());
        }
        again.session() == self.session()
    }
}

pub fn row(rows: &Value, id: &str) -> Value {
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    let found = rows.iter().find(|row| row["id"] == id);
    found
        .unwrap_or_else(|| panic!("no {id} in {rows:?}"))
        .clone()
}
