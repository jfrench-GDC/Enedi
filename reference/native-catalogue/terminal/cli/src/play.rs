use std::io::{BufRead, Write};
use std::path::Path;

use enedi_core::executor::{apply_command, complete_command, resume};
use enedi_core::store::Store;
use serde_json::{json, Map, Value};

use crate::content::Loaded;
use crate::host::{Presence, CLI_CONNECTION};

#[derive(Debug, Clone)]
pub struct Roller {
    state: i64,
}

impl Roller {
    pub fn new(seed: i64) -> Self {
        Self {
            state: (seed & 0x7fff_ffff).max(1),
        }
    }

    pub fn face(&mut self, sides: i64) -> i64 {
        self.state = (1_103_515_245i64
            .wrapping_mul(self.state)
            .wrapping_add(12_345))
            & 0x7fff_ffff;
        (self.state % sides.max(1)) + 1
    }

    pub fn snapshot(&self, seed: i64) -> Value {
        json!({"seed": seed, "state": self.state})
    }
}

pub struct Table {
    pub store: Store,
    pub campaign: Value,
    pub session: Value,
    pub presence: Presence,
    pub roller: Roller,
    pub seed: i64,
}

impl Table {
    pub fn start(db: &str, campaign_id: &str, loaded: &Loaded, seed: i64) -> Result<Self, String> {
        ensure_parent(db)?;
        let mut store = Store::open(db)?;
        let session = initial_session(&loaded.plan, seed);
        let campaign = campaign_snapshot(campaign_id, loaded, &session, seed, None);
        store.save_snapshot(&campaign)?;
        let mut presence = Presence::new();
        let saved = presence.save(campaign_id, &presence_view(&campaign))?;
        if saved.get("ok") != Some(&Value::Bool(true)) {
            return Err(saved
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("could not save the campaign")
                .to_string());
        }
        let attached = presence.attach(CLI_CONNECTION, campaign_id)?;
        if attached.get("ok") != Some(&Value::Bool(true)) {
            return Err(attached
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("could not attach the CLI")
                .to_string());
        }
        Ok(Self {
            store,
            campaign,
            session,
            presence,
            roller: Roller::new(seed),
            seed,
        })
    }

    pub fn resume(db: &str, campaign_id: &str, seed: Option<i64>) -> Result<Self, String> {
        let store = Store::open(db)?;
        let campaign = store.load_snapshot(campaign_id)?;
        let pin = campaign
            .pointer("/procedure_state/executor")
            .and_then(Value::as_str)
            .unwrap_or("");
        if pin != "rust" {
            return Err(format!(
                "campaign {campaign_id} is not pinned to rust; this CLI does not run a {pin:?} save"
            ));
        }
        let session = campaign
            .pointer("/procedure_state/session")
            .cloned()
            .ok_or_else(|| format!("campaign {campaign_id} has no saved procedure session"))?;
        let seed = seed
            .or_else(|| campaign.get("seed").and_then(Value::as_i64))
            .unwrap_or(1);
        let mut presence = Presence::new();
        presence.save(campaign_id, &presence_view(&campaign))?;
        presence.attach(CLI_CONNECTION, campaign_id)?;
        Ok(Self {
            store,
            campaign,
            session,
            presence,
            roller: Roller::new(seed),
            seed,
        })
    }

    pub fn campaign_id(&self) -> &str {
        self.campaign
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
    }

    pub fn detach_cli(&mut self) -> Result<Value, String> {
        self.presence.detach(CLI_CONNECTION)
    }

    pub fn attach_cli(&mut self) -> Result<Value, String> {
        let campaign_id = self.campaign_id().to_string();
        self.presence.attach(CLI_CONNECTION, &campaign_id)
    }

    pub fn submit(&mut self, command: Value) -> Result<Value, String> {
        let gate = self.presence.submit(CLI_CONNECTION, &command)?;
        if gate.get("ok") != Some(&Value::Bool(true)) {
            return Ok(gate);
        }
        let mut command = command;
        if command.get("schema").is_none() {
            command["schema"] = json!(1);
        }
        let applied = apply_command(&self.session.to_string(), &command.to_string())?;
        let mut body: Value = serde_json::from_str(&applied).map_err(|err| err.to_string())?;
        if body.get("duplicate") != Some(&Value::Bool(true)) {
            body = self.finish_rolls(body, &command)?;
        }
        if let Some(session) = body.get("session").cloned() {
            self.session = session;
        } else if body.get("document").is_some() {
            self.session = body.clone();
        }
        if let Some(log) = body.get("command_log") {
            self.session["command_log"] = log.clone();
        }
        self.persist()?;
        Ok(body)
    }

    pub fn persist(&mut self) -> Result<(), String> {
        let id = self.campaign_id().to_string();
        self.campaign["procedure_state"] = json!({
            "executor": "rust",
            "session": self.session,
            "command_log": self.session.get("command_log").cloned().unwrap_or(json!({})),
        });
        self.campaign["roller_state"] = self.roller.snapshot(self.seed);
        self.store.save_snapshot(&self.campaign)?;
        self.presence.save(&id, &presence_view(&self.campaign))?;
        Ok(())
    }

    fn finish_rolls(&mut self, mut body: Value, command: &Value) -> Result<Value, String> {
        let mut draws = Vec::new();
        for _ in 0..100 {
            if body.get("status").and_then(Value::as_str) != Some("waiting_roll") {
                if draws.is_empty() {
                    return Ok(body);
                }
                let mut payload = command.clone();
                payload["rolls"] = json!(draws
                    .iter()
                    .map(|(sides, faces)| json!({"sides": sides, "faces": faces}))
                    .collect::<Vec<_>>());
                let finished = complete_command(&body.to_string(), &payload.to_string())?;
                return serde_json::from_str(&finished).map_err(|err| err.to_string());
            }
            let pause = body.get("waiting").cloned().unwrap_or(json!({}));
            let count = pause.get("count").and_then(Value::as_i64).unwrap_or(0);
            let faces = if let Some(supply) = pause.get("supply").and_then(Value::as_array) {
                let tickets = pause.get("tickets").and_then(Value::as_i64).unwrap_or(0);
                let mut drawn = Vec::new();
                for _ in 0..count {
                    let ticket = self.roller.face(tickets.max(1));
                    drawn.push(face_at(supply, ticket)?);
                }
                drawn
            } else {
                let sides = pause.get("sides").and_then(Value::as_i64).unwrap_or(0);
                (0..count).map(|_| json!(self.roller.face(sides))).collect()
            };
            let sides = pause
                .get("tickets")
                .or_else(|| pause.get("sides"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            draws.push((sides, faces.clone()));
            let session = body.get("session").cloned().unwrap_or_else(|| body.clone());
            let resumed = resume(
                &session.to_string(),
                &json!({"faces": faces}).to_string(),
                false,
            )?;
            body = serde_json::from_str(&resumed).map_err(|err| err.to_string())?;
        }
        Err("Invalid action dice".into())
    }
}

pub fn parse_line(line: &str) -> Result<Option<Value>, String> {
    let line = line.trim();
    if line.is_empty() {
        return Ok(None);
    }
    if matches!(line.to_ascii_lowercase().as_str(), "end" | "quit" | "exit") {
        return Ok(None);
    }
    if line.starts_with('{') {
        let command: Value = serde_json::from_str(line).map_err(|err| err.to_string())?;
        return Ok(Some(command));
    }
    let mut parts = line.split_whitespace();
    let verb = parts.next().unwrap_or("");
    let verb = verb.strip_prefix('@').unwrap_or(verb);
    match verb {
        "play" => {
            let procedure = parts
                .next()
                .ok_or_else(|| "play needs a procedure id".to_string())?;
            let actor = parts.next().unwrap_or("ada");
            Ok(Some(json!({
                "schema": 1,
                "type": "play",
                "procedure": procedure,
                "actor": actor,
                "inputs": {},
            })))
        }
        "answer" => {
            let option = parts
                .next()
                .ok_or_else(|| "answer needs an option".to_string())?;
            Ok(Some(json!({
                "schema": 1,
                "type": "answer",
                "choice": {"option": option},
            })))
        }
        "cancel" => Ok(Some(json!({"schema": 1, "type": "cancel"}))),
        "end_turn" | "end-turn" => Ok(Some(json!({"schema": 1, "type": "end_turn"}))),
        other => Err(format!(
            "unknown command {other}. Use play, answer, cancel, or end_turn."
        )),
    }
}

pub fn interactive(
    table: &mut Table,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
) -> Result<(), String> {
    writeln!(
        output,
        "Manual procedure table. Commands: play <id> [actor], answer <option>, cancel, end_turn, state. Type end to stop."
    )
    .map_err(|err| err.to_string())?;
    loop {
        write!(output, ">>> ").map_err(|err| err.to_string())?;
        output.flush().map_err(|err| err.to_string())?;
        let mut line = String::new();
        let read = input.read_line(&mut line).map_err(|err| err.to_string())?;
        if read == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if matches!(
            trimmed.to_ascii_lowercase().as_str(),
            "end" | "quit" | "exit"
        ) {
            break;
        }
        if trimmed.eq_ignore_ascii_case("state") {
            writeln!(
                output,
                "{}",
                serde_json::to_string_pretty(&table.campaign).unwrap_or_else(|_| "{}".into())
            )
            .map_err(|err| err.to_string())?;
            continue;
        }
        match parse_line(trimmed) {
            Ok(Some(command)) => match table.submit(command) {
                Ok(body) => {
                    if body.get("code").and_then(Value::as_str) == Some("NO_SESSION") {
                        writeln!(
                            output,
                            "[refused: {}]",
                            body.get("message")
                                .and_then(Value::as_str)
                                .unwrap_or("NO_SESSION")
                        )
                        .map_err(|err| err.to_string())?;
                    } else {
                        writeln!(
                            output,
                            "[engine: {} {}]",
                            body.get("command")
                                .and_then(Value::as_str)
                                .unwrap_or("command"),
                            body.get("status").and_then(Value::as_str).unwrap_or("")
                        )
                        .map_err(|err| err.to_string())?;
                    }
                }
                Err(err) => {
                    writeln!(output, "[engine REJECTED, state unchanged: {err}]")
                        .map_err(|err| err.to_string())?;
                }
            },
            Ok(None) => break,
            Err(err) => {
                writeln!(output, "{err}").map_err(|err| err.to_string())?;
            }
        }
    }
    Ok(())
}

pub fn demo(table: &mut Table, output: &mut dyn Write) -> Result<(), String> {
    writeln!(output, "--- DEMO: human-led procedure play ---").map_err(|err| err.to_string())?;
    for line in ["play kindle ada", "end_turn"] {
        writeln!(output, ">>> {line}").map_err(|err| err.to_string())?;
        match parse_line(line)? {
            Some(command) => match table.submit(command) {
                Ok(body) => {
                    writeln!(
                        output,
                        "   [engine: {}]",
                        body.get("status").and_then(Value::as_str).unwrap_or("ok")
                    )
                    .map_err(|err| err.to_string())?;
                }
                Err(err) => {
                    writeln!(output, "   [engine REJECTED, state unchanged: {err}]")
                        .map_err(|err| err.to_string())?;
                }
            },
            None => break,
        }
    }
    writeln!(output, "--- FINAL STATE ---").map_err(|err| err.to_string())?;
    writeln!(
        output,
        "{}",
        serde_json::to_string_pretty(&table.campaign).unwrap_or_else(|_| "{}".into())
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn initial_session(plan: &Value, seed: i64) -> Value {
    json!({
        "document": plan,
        "seed_state": {"state": seed.max(1)},
        "external_roller": true,
        "values": seed_values(plan),
    })
}

fn seed_values(plan: &Value) -> Value {
    let mut values = Map::new();
    if let Some(resources) = plan.get("resources").and_then(Value::as_array) {
        for row in resources {
            let owner = row
                .get("owner")
                .and_then(Value::as_str)
                .unwrap_or("personal");
            if owner == "personal" {
                continue;
            }
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                values.insert(
                    format!("[{}, {}]", json!(owner), json!(id)),
                    json!(row.get("initial").and_then(Value::as_i64).unwrap_or(0)),
                );
            }
        }
    }
    if let Some(tracks) = plan.get("tracks").and_then(Value::as_array) {
        for row in tracks {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                values.insert(
                    format!("[\"track\", {}]", json!(id)),
                    json!(row.get("initial").and_then(Value::as_i64).unwrap_or(0)),
                );
            }
        }
    }
    Value::Object(values)
}

fn campaign_snapshot(
    campaign_id: &str,
    loaded: &Loaded,
    session: &Value,
    seed: i64,
    roller: Option<Value>,
) -> Value {
    json!({
        "id": campaign_id,
        "scenario_id": loaded.id,
        "ruleset": loaded.title,
        "status": "active",
        "current_location": Value::Null,
        "objectives": {},
        "entities": {
            "ada": {"id": "ada", "kind": "pc", "name": "Ada", "data": {}}
        },
        "edges": [],
        "facts": [],
        "roll_log": [],
        "event_log": [],
        "utterances": [],
        "procedure_state": {
            "executor": "rust",
            "session": session,
        },
        "roller_state": roller.unwrap_or_else(|| json!({"seed": seed, "state": seed.max(1)})),
        "runtime": {"kind": "procedures"},
        "play_source": "manual",
        "deterministic": true,
        "seed": seed,
    })
}

fn presence_view(campaign: &Value) -> Value {
    json!({
        "id": campaign.get("id").cloned().unwrap_or(Value::Null),
        "procedure_state": campaign.get("procedure_state").cloned().unwrap_or(json!({})),
        "status": campaign.get("status").cloned().unwrap_or(json!("active")),
    })
}

fn ensure_parent(db: &str) -> Result<(), String> {
    if db == ":memory:" {
        return Ok(());
    }
    if let Some(parent) = Path::new(db).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

fn face_at(supply: &[Value], ticket: i64) -> Result<Value, String> {
    let mut remaining = ticket;
    for face in supply {
        let weight = face.get("weight").and_then(Value::as_i64).unwrap_or(1);
        if remaining <= weight {
            return Ok(face.get("value").cloned().unwrap_or(Value::Null));
        }
        remaining -= weight;
    }
    Err("Invalid roll ticket".into())
}
