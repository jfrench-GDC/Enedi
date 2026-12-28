//! Rebuild a seated procedure playthrough and walk its action log.
//!
//! The host applies each logged command on a fresh table pinned to the saved
//! executor. Rust owns the verdict.

use crate::replay;
use crate::stats_replay::PyRandom;
use serde_json::{json, Map, Value};

const STATE_KEYS: [&str; 7] = [
    "values",
    "fired",
    "unlocked",
    "ended",
    "zones",
    "conditions",
    "effects",
];

/// Replay a seated campaign from its pinned scenario, runtime, and action log.
pub fn replay_seated(
    document: &Value,
    seed: i64,
    runtime: &Value,
    finished: &Value,
    actions: &[Value],
) -> Result<Value, String> {
    let pin = executor_pin(finished.get("procedure_state").unwrap_or(&Value::Null));
    if pin != "rust" {
        return Ok(json!({
            "ok": false,
            "reason": "executor_incompatible",
            "message": format!("EXECUTOR_INCOMPATIBLE: {pin}"),
            "final_location": finished.get("current_location").cloned().unwrap_or(Value::Null),
            "expected_location": finished.get("current_location").cloned().unwrap_or(Value::Null),
            "status": finished.get("status").cloned().unwrap_or(json!("active")),
            "divergences": [{"note": format!("EXECUTOR_INCOMPATIBLE: {pin}")}],
        }));
    }
    let mut table = Table::open(document, seed, runtime, &pin)?;
    let mut steps = Vec::new();
    for entry in actions {
        let expect_ok = entry.get("ok").and_then(Value::as_bool).unwrap_or(true);
        let spec = seated_spec(&table, entry.get("spec").unwrap_or(&json!({})), expect_ok);
        let mut error = None;
        let mut unexpected = false;
        match table.apply(&spec) {
            Ok(()) => unexpected = !expect_ok,
            Err(reason) => {
                if expect_ok {
                    error = Some(reason);
                }
            }
        }
        let actual = table.fingerprint()?;
        steps.push(json!({
            "seq": entry.get("seq").cloned().unwrap_or(Value::Null),
            "spec": spec,
            "expect_ok": expect_ok,
            "error": error,
            "succeeded_unexpectedly": unexpected,
            "seated": true,
            "actual": actual,
            "recorded": entry.get("state").cloned().unwrap_or(Value::Null),
        }));
    }
    let recorded = fingerprint_campaign(finished)?;
    let close = json!({
        "divergences": [],
        "final_location": table.location,
        "expected_location": finished.get("current_location").cloned().unwrap_or(Value::Null),
        "status": table.status,
        "seated": true,
        "actual": table.fingerprint()?,
        "recorded": recorded,
    });
    let verdict = replay::traverse(&Value::Array(steps).to_string(), &close.to_string())?;
    serde_json::from_str(&verdict).map_err(|err| err.to_string())
}

fn executor_pin(state: &Value) -> String {
    if let Some(current) = state.get("executor").and_then(Value::as_str) {
        if !current.is_empty() {
            return current.to_string();
        }
    }
    let played = [
        "values",
        "done_procs",
        "pending",
        "zones",
        "dice",
        "pool",
        "blows",
        "wounds",
        "conditions",
        "effects",
    ];
    if played.iter().any(|key| match state.get(*key) {
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Null) | None => false,
        Some(_) => true,
    }) {
        return "python".into();
    }
    "rust".into()
}

fn seated_spec(table: &Table, spec: &Value, expect_ok: bool) -> Value {
    let mut spec = spec.clone();
    let action = spec.get("action").and_then(Value::as_str).unwrap_or("");
    if spec.get("type").and_then(Value::as_str) != Some("kernel_action")
        || !action.starts_with("answer-")
        || !expect_ok
    {
        return spec;
    }
    let pending = table.state.get("pending").cloned().unwrap_or(Value::Null);
    let decision = pending
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("");
    let index = action.rsplit('-').next().unwrap_or("");
    if decision.is_empty() || index.is_empty() || !index.chars().all(|ch| ch.is_ascii_digit()) {
        return spec;
    }
    spec["action"] = json!(format!("answer-{decision}-{index}"));
    spec
}

struct Entity {
    id: String,
    kind: String,
    name: String,
    data: Map<String, Value>,
}

struct Fact {
    id: String,
    kind: String,
    text: String,
    known_by: Vec<String>,
}

struct Table {
    document: Value,
    location: String,
    status: String,
    entities: Vec<Entity>,
    facts: Vec<Fact>,
    rolls: Vec<Value>,
    state: Value,
    session: Value,
    rng: PyRandom,
}

impl Table {
    fn open(document: &Value, seed: i64, runtime: &Value, pin: &str) -> Result<Self, String> {
        let book = runtime
            .get("document")
            .cloned()
            .filter(Value::is_object)
            .ok_or_else(|| "Pinned procedure document is missing".to_string())?;
        let location = text(document.get("starting_location"));
        let mut table = Self {
            document: book.clone(),
            location: location.clone(),
            status: "active".into(),
            entities: Vec::new(),
            facts: Vec::new(),
            rolls: Vec::new(),
            state: json!({"executor": pin}),
            session: seed_session(&book),
            rng: PyRandom::seed(seed),
        };
        table.build_world(document)?;
        table.reveal_start();
        Ok(table)
    }

    fn build_world(&mut self, document: &Value) -> Result<(), String> {
        for row in rows(document, "npcs") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
            let mut data = row.as_object().cloned().unwrap_or_default();
            data.remove("id");
            data.entry("personality").or_insert(json!(""));
            data.entry("motivations").or_insert(json!(""));
            data.entry("knowledge").or_insert(json!([]));
            data.entry("relationships").or_insert(json!([]));
            let name = text(data.get("name"));
            data.remove("name");
            self.entities.push(Entity {
                id,
                kind: "npc".into(),
                name,
                data,
            });
        }
        for row in rows(document, "items") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
            let mut data = row.as_object().cloned().unwrap_or_default();
            data.remove("id");
            let name = text(data.get("name"));
            data.remove("name");
            data.entry("kind").or_insert(json!(""));
            data.entry("effect").or_insert(json!(""));
            data.entry("light").or_insert(Value::Null);
            data.entry("abilities").or_insert(json!([]));
            self.entities.push(Entity {
                id,
                kind: "object".into(),
                name,
                data,
            });
        }
        for row in rows(document, "locations") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
            self.entities.push(Entity {
                id: id.clone(),
                kind: "location".into(),
                name: text(row.get("name")),
                data: location_data(row),
            });
        }
        for row in rows(document, "facts") {
            let id = text(row.get("id"));
            if id.is_empty() {
                continue;
            }
            self.facts.push(Fact {
                id,
                kind: {
                    let kind = text(row.get("kind"));
                    if kind.is_empty() {
                        "world".into()
                    } else {
                        kind
                    }
                },
                text: text(row.get("text")),
                known_by: string_list(row.get("known_by")),
            });
        }
        let journal = document
            .get("journal")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let reactions = document.get("reactions").cloned().unwrap_or(json!([]));
        for member in rows(document, "party") {
            let id = {
                let id = text(member.get("id"));
                if id.is_empty() {
                    text(member.get("name"))
                } else {
                    id
                }
            };
            if id.is_empty() {
                continue;
            }
            let mut data = pc_sheet(member);
            data.insert("dice".into(), json!([]));
            data.insert("pool".into(), json!({}));
            data.insert("inventory".into(), json!([]));
            data.insert("proficiency".into(), json!({}));
            data.insert("dice_chosen".into(), json!(true));
            data.insert(
                "sheet_chosen".into(),
                json!(member.get("choose_sheet") == Some(&json!(false))),
            );
            data.insert("vitals_chosen".into(), json!(true));
            data.insert("face_points".into(), json!(0));
            data.insert("dice_unlocked".into(), json!(2));
            data.insert("reactions".into(), reactions.clone());
            data.insert("verb_phase".into(), json!({}));
            data.insert(
                "known_places".into(),
                if self.location.is_empty() {
                    json!([])
                } else {
                    json!([self.location])
                },
            );
            data.insert(
                "journal_book".into(),
                Value::Array(
                    journal
                        .iter()
                        .filter(|entry| entry.get("id").and_then(Value::as_str).is_some())
                        .cloned()
                        .collect(),
                ),
            );
            data.insert("journal_unlocked".into(), json!([]));
            data.insert("journal_talk".into(), json!({}));
            self.entities.push(Entity {
                id,
                kind: "pc".into(),
                name: {
                    let name = text(member.get("name"));
                    if name.is_empty() {
                        "PC".into()
                    } else {
                        name
                    }
                },
                data,
            });
        }
        Ok(())
    }

    fn reveal_start(&mut self) {
        if self.location.is_empty() {
            return;
        }
        let loc = self.location.clone();
        let features = self
            .entity(&loc)
            .and_then(|row| row.data.get("features"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let npcs: Vec<String> = self
            .entities
            .iter()
            .filter(|row| row.kind == "npc" && text(row.data.get("location")) == loc)
            .map(|row| row.name.clone())
            .collect();
        let seen: Vec<String> = features
            .iter()
            .filter(|row| row.get("hidden") != Some(&json!(true)))
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();
        let unseen = features.len() > seen.len();
        let start_journal: Vec<String> = self
            .entities
            .iter()
            .find(|row| row.kind == "pc")
            .and_then(|row| row.data.get("journal_book"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|entry| {
                entry
                    .pointer("/unlock/on")
                    .and_then(Value::as_str)
                    .or_else(|| entry.pointer("/unlock/true").and_then(Value::as_str))
                    == Some("start")
            })
            .filter_map(|entry| entry.get("id").and_then(Value::as_str).map(str::to_string))
            .collect();
        for entity in &mut self.entities {
            if entity.kind != "pc" {
                continue;
            }
            entity.data.insert(
                "scenes".into(),
                json!({
                    loc.clone(): {
                        "features": seen,
                        "sight": if unseen { if seen.is_empty() { "none" } else { "partial" } } else { "all" },
                        "npcs": npcs,
                        "revealed": [],
                        "threat": false,
                    }
                }),
            );
            if !start_journal.is_empty() {
                entity
                    .data
                    .insert("journal_unlocked".into(), json!(start_journal));
            }
        }
    }

    fn apply(&mut self, spec: &Value) -> Result<(), String> {
        match spec.get("type").and_then(Value::as_str).unwrap_or("") {
            "kernel_action" => {
                let actor = spec.get("actor").and_then(Value::as_str).unwrap_or("pc");
                let action = spec.get("action").and_then(Value::as_str).unwrap_or("");
                let target = spec.get("target").and_then(Value::as_str);
                let command_id = spec.get("command_id").and_then(Value::as_str);
                self.perform(actor, action, command_id, target)
            }
            "procedure_answer" => self.answer(spec),
            "procedure_cancel" => self.cancel(spec),
            "advance_turn" => self.end_turn(spec.get("command_id").and_then(Value::as_str)),
            other => Err(format!("Unknown action {other}")),
        }
    }

    fn perform(
        &mut self,
        actor: &str,
        name: &str,
        command_id: Option<&str>,
        target: Option<&str>,
    ) -> Result<(), String> {
        if name == "end-turn" {
            return self.end_turn(command_id);
        }
        if let Some(pending) = self.pending() {
            let pause = pending
                .pointer("/session/pause")
                .cloned()
                .unwrap_or(json!({}));
            if pause.get("kind").and_then(Value::as_str) == Some("waiting_reaction") {
                let choice = if name == "cancel" {
                    json!({"option": "cancel", "actor": actor})
                } else {
                    json!({"reaction": name, "actor": actor})
                };
                return self.resume_pending(&pending, choice, command_id);
            }
            if name == "cancel" {
                if !cancel_allowed(&pending, actor) {
                    return Err(waiting(&pending, actor));
                }
                return self.resume_pending(&pending, json!({"option": "cancel"}), command_id);
            }
            if let Some(choice) = reaction_choice(&pending, actor, name) {
                return self.resume_pending(&pending, json!({"reaction": choice}), command_id);
            }
            let options = choice_options(&pending, actor);
            let Some(option) = options.get(name) else {
                return Err(waiting(&pending, actor));
            };
            return self.resume_pending(&pending, json!({"option": option}), command_id);
        }
        self.play(actor, name, command_id, target)
    }

    fn play(
        &mut self,
        actor: &str,
        name: &str,
        command_id: Option<&str>,
        target: Option<&str>,
    ) -> Result<(), String> {
        self.ensure_actor(actor);
        let view = self.offer_view(actor)?;
        let row = procedure(&self.document, name).cloned();
        let mut command = json!({
            "schema": 1,
            "type": "play",
            "procedure": name,
            "actor": actor,
            "view": view,
            "inputs": self.bound_inputs(row.as_ref(), actor),
            "listeners": [],
            "break_after_pay": false,
            "facts": self.fact_ids(),
        });
        if let Some(target) = target.filter(|value| !value.is_empty()) {
            command["target"] = json!(target);
        }
        if let Some(id) = command_id.filter(|value| !value.is_empty()) {
            command["id"] = json!(id);
        }
        let session = self.command_session(actor);
        let result = self.run_command(&session, &command)?;
        let Some(row) = row.filter(|item| item.get("player_action") == Some(&json!(true))) else {
            return Err("Unknown action".into());
        };
        self.settle(actor, name, &row, &result)
    }

    fn answer(&mut self, spec: &Value) -> Result<(), String> {
        let pending = self.open_decision(spec)?;
        let value = spec.get("value").cloned().unwrap_or(Value::Null);
        self.resume_pending(
            &pending,
            json!({"value": value}),
            spec.get("command_id").and_then(Value::as_str),
        )
    }

    fn cancel(&mut self, spec: &Value) -> Result<(), String> {
        let pending = self.open_decision(spec)?;
        let pause = pending
            .pointer("/session/pause")
            .cloned()
            .unwrap_or(json!({}));
        if pause.get("automation").is_none() {
            return Err("This choice stays open until it is answered".into());
        }
        self.resume_pending(
            &pending,
            json!({"option": "cancel"}),
            spec.get("command_id").and_then(Value::as_str),
        )
    }

    fn end_turn(&mut self, command_id: Option<&str>) -> Result<(), String> {
        if self.pending().is_some() {
            return Err("Resolve the open choice before the turn ends".into());
        }
        let mut command = json!({"schema": 1, "type": "end_turn"});
        if let Some(id) = command_id.filter(|value| !value.is_empty()) {
            command["id"] = json!(id);
        }
        let session = self.command_session("");
        let result = self.run_command(&session, &command)?;
        let session = result
            .get("session")
            .cloned()
            .unwrap_or(self.session.clone());
        let mut state = self.state.as_object().cloned().unwrap_or_default();
        for key in ["conditions", "effects"] {
            state.insert(key.into(), session.get(key).cloned().unwrap_or(json!([])));
        }
        keep_command_log(&mut state, &session, &result);
        self.state = Value::Object(state);
        self.session = session;
        clear_transient(&mut self.session);
        Ok(())
    }

    fn resume_pending(
        &mut self,
        pending: &Value,
        choice: Value,
        command_id: Option<&str>,
    ) -> Result<(), String> {
        let mut session = pending.get("session").cloned().unwrap_or(json!({}));
        session["document"] = self.document.clone();
        if let Some(log) = self.state.get("command_log") {
            session["command_log"] = log.clone();
        }
        session["external_roller"] = json!(true);
        let kind = if choice.get("option").and_then(Value::as_str) == Some("cancel") {
            "cancel"
        } else {
            "answer"
        };
        let actor = pending.get("actor").and_then(Value::as_str).unwrap_or("");
        let mut command = json!({
            "schema": 1,
            "type": kind,
            "choice": choice,
            "facts": self.fact_ids(),
        });
        if session
            .get("aim")
            .and_then(Value::as_str)
            .is_some_and(|id| !id.is_empty())
            && kind == "answer"
        {
            command["view"] = self.offer_view(actor)?;
        }
        if let Some(who) = choice.get("actor").and_then(Value::as_str) {
            command["actor"] = json!(who);
        }
        if let Some(id) = command_id.filter(|value| !value.is_empty()) {
            command["id"] = json!(id);
        }
        let result = self.run_command(&session, &command)?;
        let name = pending.get("name").and_then(Value::as_str).unwrap_or("");
        let row = procedure(&self.document, name)
            .cloned()
            .ok_or_else(|| "Unknown action".to_string())?;
        self.settle(actor, name, &row, &result)
    }

    fn run_command(&mut self, session: &Value, command: &Value) -> Result<Value, String> {
        let raw = crate::executor::apply_command(&session.to_string(), &command.to_string())?;
        let mut result: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        if result.get("duplicate") == Some(&json!(true)) {
            return Ok(result);
        }
        let mut draws = Vec::new();
        for _ in 0..100 {
            if result.get("status").and_then(Value::as_str) != Some("waiting_roll") {
                let mut payload = command.clone();
                payload["rolls"] = Value::Array(
                    draws
                        .iter()
                        .map(|(sides, faces)| json!({"sides": sides, "faces": faces}))
                        .collect(),
                );
                let finished =
                    crate::executor::complete_command(&result.to_string(), &payload.to_string())?;
                return serde_json::from_str(&finished).map_err(|err| err.to_string());
            }
            let pause = result.get("waiting").cloned().unwrap_or(json!({}));
            let count = pause
                .get("count")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0) as usize;
            let faces = if let Some(supply) = pause.get("supply").and_then(Value::as_array) {
                let sides = pause.get("tickets").and_then(Value::as_i64).unwrap_or(0);
                if sides < 1 {
                    return Err("Invalid action dice".into());
                }
                let tickets: Vec<i64> = (0..count).map(|_| self.rng.randint(1, sides)).collect();
                let projected = crate::executor::weighted_faces(&json!(supply), tickets)?;
                projected
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|face| face.as_i64())
                    .collect::<Vec<_>>()
            } else {
                let sides = pause.get("sides").and_then(Value::as_i64).unwrap_or(0);
                (0..count)
                    .map(|_| self.rng.randint(1, sides))
                    .collect::<Vec<_>>()
            };
            let sides = if pause.get("supply").is_some() {
                pause.get("tickets").and_then(Value::as_i64).unwrap_or(0)
            } else {
                pause.get("sides").and_then(Value::as_i64).unwrap_or(0)
            };
            draws.push((sides, faces.clone()));
            let resumed = crate::executor::resume(
                &result.to_string(),
                &json!({"faces": faces}).to_string(),
                false,
            )?;
            result = serde_json::from_str(&resumed).map_err(|err| err.to_string())?;
        }
        Err("Invalid action dice".into())
    }

    fn settle(
        &mut self,
        actor: &str,
        name: &str,
        row: &Value,
        result: &Value,
    ) -> Result<(), String> {
        if result.get("duplicate") == Some(&json!(true)) {
            return Ok(());
        }
        let session = result
            .get("session")
            .cloned()
            .unwrap_or_else(|| self.session.clone());
        let receipt = result.get("receipt").cloned().unwrap_or(json!({}));
        let mut state = state_patch(&session, &receipt, "rust");
        keep_command_log(state.as_object_mut().unwrap(), &session, result);
        let status = result.get("status").and_then(Value::as_str).unwrap_or("");
        if matches!(
            status,
            "waiting_choice" | "waiting_participant" | "waiting_reaction"
        ) {
            let mut paused = session.clone();
            if let Some(map) = paused.as_object_mut() {
                map.remove("document");
            }
            let drawn = receipt_rolls(&receipt);
            state["pending"] = json!({
                "decision": format!("decision-{}", self.rolls.len() + 1),
                "actor": actor,
                "name": name,
                "draws": drawn,
                "session": paused,
            });
            self.state = state;
            self.session = session;
            return Ok(());
        }
        if status == "cancelled" {
            self.state = state;
            self.session = session;
            clear_transient(&mut self.session);
            return Ok(());
        }
        if status == "refused" {
            return Err(result
                .get("reason")
                .and_then(Value::as_str)
                .unwrap_or("refused")
                .to_string());
        }
        if status != "completed" {
            return Err("Action did not resolve".into());
        }
        let grants = if receipt.get("grants").is_some() {
            receipt
                .get("grants")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|fact| fact.as_str().map(str::to_string))
                .collect::<Vec<_>>()
        } else {
            result
                .get("events")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter(|event| {
                    event.get("for").and_then(Value::as_str) == Some("scenario")
                        && event.get("id").and_then(Value::as_str) == Some("learn")
                })
                .filter_map(|event| {
                    event
                        .pointer("/payload/fact")
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .collect()
        };
        for fact in &grants {
            if !self.facts.iter().any(|row| row.id == *fact) {
                return Err("Missing scenario fact".into());
            }
        }
        for fact in grants {
            if let Some(row) = self.facts.iter_mut().find(|item| item.id == fact) {
                if !row.known_by.iter().any(|who| who == actor) {
                    row.known_by.push(actor.to_string());
                }
            }
        }
        let drawn = receipt_rolls(&receipt);
        let label = row
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(name)
            .to_string();
        let outcome = receipt
            .pointer("/resolution/id")
            .and_then(Value::as_str)
            .unwrap_or("resolved");
        for (sides, faces) in drawn {
            let total: i64 = faces.iter().sum();
            self.rolls.push(json!({
                "actor": actor,
                "formula": format!("{}d{sides}", faces.len()),
                "total": total,
                "dice": faces,
                "purpose": label,
                "outcome": outcome,
            }));
        }
        self.state = state;
        self.session = session;
        clear_transient(&mut self.session);
        Ok(())
    }

    fn command_session(&mut self, actor: &str) -> Value {
        if !actor.is_empty() {
            self.ensure_actor(actor);
        }
        let mut session = self.session.clone();
        session["document"] = self.document.clone();
        session["external_roller"] = json!(true);
        if let Some(log) = self.state.get("command_log") {
            session["command_log"] = log.clone();
        }
        if let Some(pending) = self.pending() {
            if session.get("pause").is_none() {
                if let Some(pause) = pending.pointer("/session/pause") {
                    session["pause"] = pause.clone();
                }
            }
        }
        if !actor.is_empty() {
            session["facts"] = json!(self.known_facts(actor));
        }
        session
    }

    fn offer_view(&mut self, actor: &str) -> Result<Value, String> {
        self.ensure_actor(actor);
        let entity = self.entity(actor);
        let pending = self.pending();
        let pause = pending
            .as_ref()
            .and_then(|row| row.get("session"))
            .cloned()
            .unwrap_or(json!({}));
        let values = self.session.get("values").cloned().unwrap_or(json!({}));
        Ok(json!({
            "actor": actor,
            "kind": entity.map(|row| row.kind.clone()),
            "location": entity
                .map(|row| {
                    let here = text(row.data.get("location"));
                    if here.is_empty() { self.location.clone() } else { here }
                })
                .unwrap_or_default(),
            "seats": self.entities.iter().filter(|row| row.kind == "pc").map(|row| {
                let here = text(row.data.get("location"));
                json!({
                    "id": row.id,
                    "name": row.name,
                    "kind": row.kind,
                    "alive": alive(row),
                    "location": if here.is_empty() { self.location.clone() } else { here },
                    "hidden": row.data.get("hidden") == Some(&json!(true)),
                })
            }).collect::<Vec<_>>(),
            "present": entity.is_some(),
            "alive": entity.is_some_and(alive),
            "ended": self.session.get("ended").cloned().unwrap_or(json!(false)),
            "pending": pending.as_ref().map(|row| json!({
                "decision": row.get("decision"),
                "actor": row.get("actor"),
                "pause": pause.get("pause").cloned().unwrap_or(json!({})),
            })),
            "procedures": self.document.get("procedures").cloned().unwrap_or(json!([])),
            "instruments": self.document.get("instruments").cloned().unwrap_or(json!([])),
            "resources": resource_map(&self.document),
            "tracks": track_map(&self.document),
            "zones": self.session.get("zones").cloned().unwrap_or(json!({})),
            "dice": self.session.get("dice").cloned().unwrap_or(json!({})),
            "pool": self.session.get("pool").cloned().unwrap_or(json!({})),
            "blows": self.session.get("blows").cloned().unwrap_or(json!({})),
            "wounds": self.session.get("wounds").cloned().unwrap_or(json!({})),
            "values": values,
            "known_facts": self.known_facts(actor),
            "scenario_facts": self.fact_ids(),
            "done_procs": self.session.get("done_procs").cloned().unwrap_or(json!([])),
            "profile": profile_map(&self.document),
        }))
    }

    fn ensure_actor(&mut self, actor: &str) {
        let resources = resource_map(&self.document);
        if !self.session["values"].is_object() {
            self.session["values"] = json!({});
        }
        let sheet = self
            .entity(actor)
            .map(|row| Value::Object(row.data.clone()))
            .unwrap_or(json!({}));
        let mut missing = Map::new();
        if let Some(map) = resources.as_object() {
            for (id, meta) in map {
                if meta.get("sheet").is_none() || meta.get("sheet") == Some(&Value::Null) {
                    continue;
                }
                let key = slot_key(actor, id);
                if self.session["values"].get(&key).is_none() {
                    missing.insert(id.clone(), meta.clone());
                }
            }
        }
        if !missing.is_empty() {
            if let Ok(seeds) = crate::sheet::seed(&Value::Object(missing), &sheet) {
                if let Some(map) = seeds.as_object() {
                    for (id, value) in map {
                        self.session["values"][slot_key(actor, id)] = value.clone();
                    }
                }
            }
        }
        if let Some(map) = resources.as_object() {
            for (id, meta) in map {
                if meta
                    .get("owner")
                    .and_then(Value::as_str)
                    .unwrap_or("personal")
                    != "personal"
                {
                    continue;
                }
                let key = slot_key(actor, id);
                if self.session["values"].get(&key).is_none() {
                    self.session["values"][key] =
                        json!(meta.get("initial").and_then(Value::as_i64).unwrap_or(0));
                }
            }
        }
        if let Some(state_values) = self.state.get("values") {
            // Keep durable values; session is authoritative during play.
            let _ = state_values;
        }
        self.state["values"] = self.session["values"].clone();
    }

    fn fingerprint(&self) -> Result<Value, String> {
        fingerprint_table(self)
    }

    fn pending(&self) -> Option<Value> {
        self.state
            .get("pending")
            .filter(|value| value.is_object())
            .cloned()
    }

    fn open_decision(&self, spec: &Value) -> Result<Value, String> {
        let pending = self
            .pending()
            .ok_or_else(|| "That decision is no longer open".to_string())?;
        if let Some(named) = spec.get("decision") {
            if named != pending.get("decision").unwrap_or(&Value::Null) {
                return Err("That decision is no longer open".into());
            }
        }
        Ok(pending)
    }

    fn entity(&self, id: &str) -> Option<&Entity> {
        self.entities.iter().find(|row| row.id == id)
    }

    fn fact_ids(&self) -> Vec<String> {
        self.facts.iter().map(|row| row.id.clone()).collect()
    }

    fn known_facts(&self, actor: &str) -> Vec<String> {
        let mut ids: Vec<String> = self
            .facts
            .iter()
            .filter(|row| row.known_by.iter().any(|who| who == actor))
            .map(|row| row.id.clone())
            .collect();
        ids.sort();
        ids
    }

    fn bound_inputs(&self, row: Option<&Value>, actor: &str) -> Value {
        let mut values = json!({"actor": actor});
        let resources = resource_map(&self.document);
        let profile = profile_map(&self.document);
        if let Some(slots) = row
            .and_then(|item| item.get("inputs"))
            .and_then(Value::as_array)
        {
            for slot in slots {
                let key = slot.get("name").and_then(Value::as_str).unwrap_or("");
                if key.is_empty() || key == "actor" {
                    continue;
                }
                if resources.get(key).is_some() {
                    values[key] = json!(self.amount(key, actor));
                } else if let Some(found) = profile.get(key) {
                    values[key] = found.clone();
                }
            }
        }
        values
    }

    fn amount(&self, resource: &str, actor: &str) -> i64 {
        let meta = resource_map(&self.document);
        let owner = meta
            .get(resource)
            .and_then(|row| row.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or("personal");
        let key = if owner == "personal" {
            slot_key(actor, resource)
        } else {
            slot_key(owner, resource)
        };
        self.session
            .get("values")
            .and_then(|values| values.get(&key))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }
}

fn fingerprint_table(table: &Table) -> Result<Value, String> {
    let snapshot = snapshot_of(
        &table.state,
        &table.entities,
        &table.facts,
        &table.rolls,
        |actor| {
            let mut copy = Table {
                document: table.document.clone(),
                location: table.location.clone(),
                status: table.status.clone(),
                entities: table
                    .entities
                    .iter()
                    .map(|row| Entity {
                        id: row.id.clone(),
                        kind: row.kind.clone(),
                        name: row.name.clone(),
                        data: row.data.clone(),
                    })
                    .collect(),
                facts: table
                    .facts
                    .iter()
                    .map(|row| Fact {
                        id: row.id.clone(),
                        kind: row.kind.clone(),
                        text: row.text.clone(),
                        known_by: row.known_by.clone(),
                    })
                    .collect(),
                rolls: table.rolls.clone(),
                state: table.state.clone(),
                session: table.session.clone(),
                rng: PyRandom::seed(1),
            };
            copy.offer_view(actor)
        },
    )?;
    let raw = replay::fingerprint(&snapshot.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

fn fingerprint_campaign(campaign: &Value) -> Result<Value, String> {
    let state = campaign
        .get("procedure_state")
        .cloned()
        .unwrap_or(json!({}));
    let pending = state.get("pending").cloned().unwrap_or(json!({}));
    let session = pending.get("session").cloned().unwrap_or(json!({}));
    let frames = session
        .get("frames")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let top = frames.last().cloned().unwrap_or(json!({}));
    let entities = campaign_entities(campaign);
    let people: Vec<String> = entities
        .iter()
        .filter(|row| row.kind == "pc")
        .map(|row| row.id.clone())
        .collect();
    let facts = campaign_facts(campaign);
    let rolls = campaign
        .get("roll_log")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            json!({
                "actor": row.get("actor"),
                "formula": row.get("formula"),
                "total": row.get("total"),
                "dice": row.get("dice").cloned().unwrap_or(json!([])),
                "purpose": row.get("purpose"),
                "outcome": row.get("outcome"),
            })
        })
        .collect::<Vec<_>>();
    let runtime = campaign.get("runtime").cloned().unwrap_or(json!({}));
    let document = runtime.get("document").cloned().unwrap_or(json!({}));
    let location = text(campaign.get("current_location"));
    let snapshot = json!({
        "state": state,
        "rolls": rolls,
        "facts": facts.iter().map(|row| json!({"id": row.id, "known_by": row.known_by})).collect::<Vec<_>>(),
        "inventories": entities.iter().map(|row| json!({
            "id": row.id,
            "items": row.data.get("inventory").cloned().unwrap_or(json!([])),
        })).collect::<Vec<_>>(),
        "entities": entities.iter().map(|row| json!({
            "id": row.id,
            "kind": row.kind,
            "name": row.name,
            "data": row.data,
        })).collect::<Vec<_>>(),
        "offers": finished_offers(campaign, &document, &entities, &facts, &location)?,
        "seat_source": {
            "session": session,
            "events": session.get("events").cloned().unwrap_or(json!([])),
            "outputs": top.get("outputs").cloned().unwrap_or(json!({})),
            "people": people,
        },
    });
    let raw = replay::fingerprint(&snapshot.to_string())?;
    serde_json::from_str(&raw).map_err(|err| err.to_string())
}

fn snapshot_of(
    state: &Value,
    entities: &[Entity],
    facts: &[Fact],
    rolls: &[Value],
    mut offers_for: impl FnMut(&str) -> Result<Value, String>,
) -> Result<Value, String> {
    let pending = state.get("pending").cloned().unwrap_or(json!({}));
    let session = pending.get("session").cloned().unwrap_or(json!({}));
    let frames = session
        .get("frames")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let top = frames.last().cloned().unwrap_or(json!({}));
    let people: Vec<String> = entities
        .iter()
        .filter(|row| row.kind == "pc")
        .map(|row| row.id.clone())
        .collect();
    let mut offers = Map::new();
    for who in &people {
        let view = offers_for(who)?;
        let raw = crate::offers::offers(&view.to_string())?;
        let projected: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        offers.insert(
            who.clone(),
            json!({
                "waiting": projected.get("waiting").cloned().unwrap_or(json!("")),
                "actions": projected.get("actions").and_then(Value::as_array).into_iter().flatten().map(|row| {
                    json!({
                        "id": row.get("id"),
                        "blocked": row.get("blocked").cloned().unwrap_or(json!("")),
                    })
                }).collect::<Vec<_>>(),
                "resources": projected.get("resources").cloned().unwrap_or(json!([])),
                "tracks": projected.get("tracks").cloned().unwrap_or(json!([])),
            }),
        );
    }
    Ok(json!({
        "state": state,
        "rolls": rolls,
        "facts": facts.iter().map(|row| json!({"id": row.id, "known_by": row.known_by})).collect::<Vec<_>>(),
        "inventories": entities.iter().map(|row| json!({
            "id": row.id,
            "items": row.data.get("inventory").cloned().unwrap_or(json!([])),
        })).collect::<Vec<_>>(),
        "entities": entities.iter().map(|row| json!({
            "id": row.id,
            "kind": row.kind,
            "name": row.name,
            "data": row.data,
        })).collect::<Vec<_>>(),
        "offers": offers,
        "seat_source": {
            "session": session,
            "events": session.get("events").cloned().unwrap_or(json!([])),
            "outputs": top.get("outputs").cloned().unwrap_or(json!({})),
            "people": people,
        },
    }))
}

fn finished_offers(
    campaign: &Value,
    document: &Value,
    entities: &[Entity],
    facts: &[Fact],
    location: &str,
) -> Result<Value, String> {
    let state = campaign
        .get("procedure_state")
        .cloned()
        .unwrap_or(json!({}));
    let mut table = Table {
        document: document.clone(),
        location: location.to_string(),
        status: text(campaign.get("status")),
        entities: entities
            .iter()
            .map(|row| Entity {
                id: row.id.clone(),
                kind: row.kind.clone(),
                name: row.name.clone(),
                data: row.data.clone(),
            })
            .collect(),
        facts: facts
            .iter()
            .map(|row| Fact {
                id: row.id.clone(),
                kind: row.kind.clone(),
                text: row.text.clone(),
                known_by: row.known_by.clone(),
            })
            .collect(),
        rolls: Vec::new(),
        state: state.clone(),
        session: seed_session(document),
        rng: PyRandom::seed(1),
    };
    restore_session(&mut table.session, &state);
    let mut offers = Map::new();
    for entity in entities.iter().filter(|row| row.kind == "pc") {
        let view = table.offer_view(&entity.id)?;
        let raw = crate::offers::offers(&view.to_string())?;
        let projected: Value = serde_json::from_str(&raw).map_err(|err| err.to_string())?;
        offers.insert(
            entity.id.clone(),
            json!({
                "waiting": projected.get("waiting").cloned().unwrap_or(json!("")),
                "actions": projected.get("actions").and_then(Value::as_array).into_iter().flatten().map(|row| {
                    json!({
                        "id": row.get("id"),
                        "blocked": row.get("blocked").cloned().unwrap_or(json!("")),
                    })
                }).collect::<Vec<_>>(),
                "resources": projected.get("resources").cloned().unwrap_or(json!([])),
                "tracks": projected.get("tracks").cloned().unwrap_or(json!([])),
            }),
        );
    }
    Ok(Value::Object(offers))
}

fn seed_session(document: &Value) -> Value {
    let mut values = Map::new();
    if let Some(resources) = document.get("resources").and_then(Value::as_array) {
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
                    slot_key(owner, id),
                    json!(row.get("initial").and_then(Value::as_i64).unwrap_or(0)),
                );
            }
        }
    }
    if let Some(tracks) = document.get("tracks").and_then(Value::as_array) {
        for row in tracks {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                values.insert(
                    slot_key("track", id),
                    json!(row.get("initial").and_then(Value::as_i64).unwrap_or(0)),
                );
            }
        }
    }
    let mut zones = Map::new();
    if let Some(rows) = document.get("zones").and_then(Value::as_array) {
        for row in rows {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                zones.insert(id.into(), row.get("initial").cloned().unwrap_or(json!([])));
            }
        }
    }
    json!({
        "revision": document.get("revision").cloned().unwrap_or(json!(1)),
        "document": document,
        "seed_state": {"state": 1},
        "force": {},
        "queue": [],
        "stepping": false,
        "values": values,
        "facts": document.get("facts").cloned().unwrap_or(json!([])),
        "zones": zones,
        "effects": [],
        "conditions": [],
        "mutations": [],
        "events": [],
        "fired": [],
        "trace": [],
        "explanation": [],
        "done_procs": [],
        "unlocked": {},
        "ended": null,
        "spent": 0,
        "applied": {},
        "pause": null,
        "revealed": false,
        "frames": [],
        "projection": [],
        "tape": [],
        "prompt_epoch": 0,
        "snapshots": [],
        "external_roller": true,
    })
}

fn clear_transient(session: &mut Value) {
    session["frames"] = json!([]);
    session["projection"] = json!([]);
    session["events"] = json!([]);
    session["pause"] = Value::Null;
    session["tape"] = json!([]);
    session["trace"] = json!([]);
    session["explanation"] = json!([]);
    session["mutations"] = json!([]);
    session["snapshots"] = json!([]);
}

fn restore_session(session: &mut Value, state: &Value) {
    if let Some(values) = state.get("values") {
        session["values"] = values.clone();
    }
    for key in [
        "zones",
        "dice",
        "pool",
        "blows",
        "wounds",
        "conditions",
        "effects",
        "unlocked",
        "ended",
        "revealed",
        "done_procs",
        "fired",
    ] {
        if let Some(value) = state.get(key) {
            session[key] = value.clone();
        }
    }
    if let Some(pending) = state.get("pending") {
        if let Some(pause) = pending.pointer("/session/pause") {
            session["pause"] = pause.clone();
        }
        if let Some(saved) = pending.get("session") {
            if saved.get("frames").is_some() {
                session["frames"] = saved["frames"].clone();
            }
        }
    }
}

fn state_patch(session: &Value, receipt: &Value, executor: &str) -> Value {
    let source = receipt
        .get("state")
        .filter(|value| value.is_object())
        .unwrap_or(session);
    let mut state = Map::new();
    for key in STATE_KEYS {
        state.insert(
            key.into(),
            source.get(key).cloned().unwrap_or_else(|| {
                if key == "values" || key == "zones" || key == "revealed" || key == "unlocked" {
                    json!({})
                } else {
                    json!([])
                }
            }),
        );
    }
    let mut done = Vec::new();
    if let Some(rows) = source.get("done_procs").and_then(Value::as_array) {
        for row in rows {
            if !done.iter().any(|seen| seen == row) {
                done.push(row.clone());
            }
        }
    }
    state.insert("done_procs".into(), Value::Array(done));
    for key in ["dice", "pool", "blows", "wounds"] {
        if let Some(value) = source.get(key) {
            if !value.is_null() && value != &json!({}) {
                state.insert(key.into(), value.clone());
            }
        }
    }
    state.insert("executor".into(), json!(executor));
    Value::Object(state)
}

fn keep_command_log(state: &mut Map<String, Value>, session: &Value, result: &Value) {
    if result.get("duplicate") == Some(&json!(true)) {
        return;
    }
    let mut log = Map::new();
    for source in [session, result] {
        if let Some(found) = source.get("command_log").and_then(Value::as_object) {
            for (key, value) in found {
                log.insert(key.clone(), value.clone());
            }
        }
    }
    let receipt = result.get("receipt").cloned().unwrap_or(json!({}));
    if let (Some(id), Some(digest)) = (
        receipt.get("id").and_then(Value::as_str),
        receipt.get("digest").and_then(Value::as_str),
    ) {
        if !id.is_empty() && !digest.is_empty() {
            let mut entry = log
                .get(id)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            entry.insert("digest".into(), json!(digest));
            log.insert(id.into(), Value::Object(entry));
        }
    }
    if !log.is_empty() {
        state.insert("command_log".into(), Value::Object(log));
    }
}

fn receipt_rolls(receipt: &Value) -> Vec<(i64, Vec<i64>)> {
    receipt
        .get("rolls")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| {
            (
                row.get("sides").and_then(Value::as_i64).unwrap_or(0),
                row.get("faces")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_i64)
                    .collect(),
            )
        })
        .collect()
}

fn waiting(pending: &Value, actor: &str) -> String {
    let pause = pending
        .pointer("/session/pause")
        .cloned()
        .unwrap_or(json!({}));
    if pause.get("participant").and_then(Value::as_str) == Some("gm") {
        return "Waiting for the GM".into();
    }
    if pending.get("actor").and_then(Value::as_str) == Some(actor) {
        return pause
            .get("prompt")
            .and_then(Value::as_str)
            .unwrap_or("Choose how to continue")
            .to_string();
    }
    "Waiting for the acting player".into()
}

fn cancel_allowed(pending: &Value, actor: &str) -> bool {
    if pending.get("actor").and_then(Value::as_str) != Some(actor) {
        return false;
    }
    let pause = pending
        .pointer("/session/pause")
        .cloned()
        .unwrap_or(json!({}));
    pause.get("participant").and_then(Value::as_str) != Some("gm")
        && pause.get("automation").is_some()
}

fn reaction_choice(pending: &Value, actor: &str, name: &str) -> Option<String> {
    if pending.get("actor").and_then(Value::as_str) != Some(actor) {
        return None;
    }
    let pause = pending.pointer("/session/pause")?;
    if pause.get("kind").and_then(Value::as_str) != Some("waiting_reaction") {
        return None;
    }
    let window = pause.get("window").and_then(Value::as_str).unwrap_or("");
    if window == "before" || window == "after" {
        return matches!(name, "play" | "pass").then(|| name.to_string());
    }
    let procedure = pause.get("procedure").and_then(Value::as_str).unwrap_or("");
    if name == procedure || (pause.get("optional") == Some(&json!(true)) && name == "pass") {
        Some(name.to_string())
    } else {
        None
    }
}

fn choice_options(pending: &Value, actor: &str) -> Map<String, Value> {
    let mut options = Map::new();
    if pending.get("actor").and_then(Value::as_str) != Some(actor) {
        return options;
    }
    let pause = pending
        .pointer("/session/pause")
        .cloned()
        .unwrap_or(json!({}));
    if pause
        .get("participant")
        .and_then(Value::as_str)
        .is_some_and(|who| !who.is_empty())
    {
        return options;
    }
    let decision = pending
        .get("decision")
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(rows) = pause.get("options").and_then(Value::as_array) {
        for (index, item) in rows.iter().enumerate() {
            options.insert(
                format!("answer-{decision}-{index}"),
                item.get("id").cloned().unwrap_or(json!(index)),
            );
        }
    }
    options
}

fn procedure<'a>(document: &'a Value, id: &str) -> Option<&'a Value> {
    document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
}

fn resource_map(document: &Value) -> Value {
    let mut map = Map::new();
    if let Some(rows) = document.get("resources").and_then(Value::as_array) {
        for row in rows {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                map.insert(id.into(), row.clone());
            }
        }
    }
    Value::Object(map)
}

fn track_map(document: &Value) -> Value {
    let mut map = Map::new();
    if let Some(rows) = document.get("tracks").and_then(Value::as_array) {
        for row in rows {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                map.insert(id.into(), row.clone());
            }
        }
    }
    Value::Object(map)
}

fn profile_map(document: &Value) -> Value {
    let mut map = Map::new();
    if let Some(rows) = document.get("values").and_then(Value::as_array) {
        for row in rows {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                map.insert(
                    id.into(),
                    row.get("initial").cloned().unwrap_or(Value::Null),
                );
            }
        }
    }
    Value::Object(map)
}

fn slot_key(left: &str, right: &str) -> String {
    format!("[\"{left}\", \"{right}\"]")
}

fn alive(entity: &Entity) -> bool {
    if entity
        .data
        .get("conditions")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some("dead")))
    {
        return false;
    }
    match entity.data.get("hp") {
        None | Some(Value::Null) => true,
        Some(value) => value.as_i64().unwrap_or(1) > 0,
    }
}

fn location_data(row: &Value) -> Map<String, Value> {
    let mut data = Map::new();
    data.insert(
        "description".into(),
        row.get("description").cloned().unwrap_or(json!("")),
    );
    data.insert(
        "exits".into(),
        row.get("exits").cloned().unwrap_or(json!([])),
    );
    data.insert(
        "modifies".into(),
        row.get("modifies").cloned().unwrap_or(json!({})),
    );
    data.insert(
        "environment".into(),
        row.get("environment").cloned().unwrap_or(json!("")),
    );
    data.insert(
        "draws".into(),
        row.get("draws").cloned().unwrap_or(json!("")),
    );
    data.insert(
        "clock".into(),
        row.get("clock").cloned().unwrap_or(json!([])),
    );
    data.insert(
        "ambience".into(),
        row.get("ambience").cloned().unwrap_or(json!("")),
    );
    data.insert(
        "ambience_layers".into(),
        row.get("ambience_layers").cloned().unwrap_or(json!([])),
    );
    data.insert(
        "ambience_gain".into(),
        row.get("ambience_gain").cloned().unwrap_or(Value::Null),
    );
    data.insert(
        "music".into(),
        row.get("music").cloned().unwrap_or(json!("")),
    );
    data.insert(
        "music_gain".into(),
        row.get("music_gain").cloned().unwrap_or(Value::Null),
    );
    data.insert(
        "surface".into(),
        row.get("surface").cloned().unwrap_or(json!("")),
    );
    data.insert("art".into(), row.get("art").cloned().unwrap_or(json!("")));
    data.insert(
        "features".into(),
        row.get("features").cloned().unwrap_or(json!([])),
    );
    data.insert(
        "exit_locks".into(),
        row.get("exit_locks").cloned().unwrap_or(json!({})),
    );
    data.insert(
        "target".into(),
        row.get("target").cloned().unwrap_or(Value::Null),
    );
    data
}

fn pc_sheet(member: &Value) -> Map<String, Value> {
    let hp = member.get("hp").cloned().unwrap_or(json!(10));
    let mut data = Map::new();
    let pairs = [
        ("hp", hp.clone()),
        ("max_hp", member.get("max_hp").cloned().unwrap_or(hp)),
        ("ac", member.get("ac").cloned().unwrap_or(json!(10))),
        ("to_hit", member.get("to_hit").cloned().unwrap_or(json!(0))),
        (
            "damage",
            member.get("damage").cloned().unwrap_or(Value::Null),
        ),
        ("class", member.get("class").cloned().unwrap_or(Value::Null)),
        (
            "species",
            member
                .get("species")
                .cloned()
                .or_else(|| member.get("race").cloned())
                .unwrap_or(Value::Null),
        ),
        ("bab", member.get("bab").cloned().unwrap_or(Value::Null)),
        ("saves", member.get("saves").cloned().unwrap_or(json!({}))),
        (
            "thief_skills",
            member.get("thief_skills").cloned().unwrap_or(json!({})),
        ),
        (
            "locations",
            member.get("locations").cloned().unwrap_or(json!({})),
        ),
        (
            "willpower",
            member.get("willpower").cloned().unwrap_or(Value::Null),
        ),
        ("blood", member.get("blood").cloned().unwrap_or(Value::Null)),
        (
            "humanity",
            member.get("humanity").cloned().unwrap_or(Value::Null),
        ),
        (
            "modifiers",
            member
                .get("abilities")
                .cloned()
                .or_else(|| member.get("modifiers").cloned())
                .unwrap_or(json!({})),
        ),
        (
            "sanity",
            member.get("sanity").cloned().unwrap_or(Value::Null),
        ),
        (
            "max_sanity",
            member
                .get("max_sanity")
                .cloned()
                .or_else(|| member.get("sanity").cloned())
                .unwrap_or(Value::Null),
        ),
        ("background", json!(text(member.get("background")))),
        ("look", json!(text(member.get("look")))),
        ("portrait", json!(text(member.get("portrait")))),
        (
            "level",
            json!(member.get("level").and_then(Value::as_i64).unwrap_or(1)),
        ),
        ("luck", member.get("luck").cloned().unwrap_or(Value::Null)),
        ("skills", member.get("skills").cloned().unwrap_or(json!({}))),
        (
            "characteristics",
            member.get("characteristics").cloned().unwrap_or(json!({})),
        ),
        (
            "actions",
            member.get("actions").cloned().unwrap_or(json!({})),
        ),
        (
            "attributes",
            member.get("attributes").cloned().unwrap_or(json!({})),
        ),
        ("stats", member.get("stats").cloned().unwrap_or(json!({}))),
        ("effort", member.get("effort").cloned().unwrap_or(json!({}))),
        ("ranks", member.get("ranks").cloned().unwrap_or(json!({}))),
        ("pools", member.get("pools").cloned().unwrap_or(json!({}))),
        (
            "investigative",
            member.get("investigative").cloned().unwrap_or(json!({})),
        ),
        (
            "general",
            member.get("general").cloned().unwrap_or(json!({})),
        ),
        (
            "aspects",
            member.get("aspects").cloned().unwrap_or(json!([])),
        ),
        ("stunts", member.get("stunts").cloned().unwrap_or(json!([]))),
        ("traits", member.get("traits").cloned().unwrap_or(json!([]))),
        ("powers", member.get("powers").cloned().unwrap_or(json!([]))),
        ("heritage", json!(text(member.get("heritage")))),
        ("weapon_group", json!(text(member.get("weapon_group")))),
        ("stuff", member.get("stuff").cloned().unwrap_or(Value::Null)),
        (
            crate::catalogues::creation_points_key(),
            member
                .get(crate::catalogues::creation_points_key())
                .cloned()
                .unwrap_or(Value::Null),
        ),
        (
            "refresh",
            member.get("refresh").cloned().unwrap_or(Value::Null),
        ),
        ("role", json!(text(member.get("role")).to_lowercase())),
        (
            "attention",
            member.get("attention").cloned().unwrap_or(Value::Null),
        ),
        (
            "refresh_attention",
            member
                .get("refresh_attention")
                .cloned()
                .or_else(|| member.get("attention").cloned())
                .unwrap_or(Value::Null),
        ),
        ("stance", member.get("stance").cloned().unwrap_or(json!([]))),
        ("quorum_free_challenge", json!(false)),
        ("quorum_free_propose_used", json!(false)),
        (
            "stress",
            member.get("stress").cloned().unwrap_or(Value::Null),
        ),
        (
            "max_stress",
            member.get("max_stress").cloned().unwrap_or(Value::Null),
        ),
        (
            "trauma",
            member.get("trauma").cloned().unwrap_or(Value::Null),
        ),
        ("harm", member.get("harm").cloned().unwrap_or(Value::Null)),
        ("fp", member.get("fp").cloned().unwrap_or(Value::Null)),
        (
            "physical_stress",
            member
                .get("physical_stress")
                .cloned()
                .unwrap_or(Value::Null),
        ),
        (
            "mental_stress",
            member.get("mental_stress").cloned().unwrap_or(Value::Null),
        ),
        (
            "consequences",
            member.get("consequences").cloned().unwrap_or(json!({})),
        ),
        ("loot", member.get("loot").cloned().unwrap_or(json!([]))),
        (
            "occupation",
            json!(text(
                member
                    .get("occupation")
                    .or_else(|| member.get("background"))
            )),
        ),
        ("age", member.get("age").cloned().unwrap_or(Value::Null)),
        ("sex", json!(text(member.get("sex")))),
        ("residence", json!(text(member.get("residence")))),
        ("birthplace", json!(text(member.get("birthplace")))),
        (
            "magic_points",
            member.get("magic_points").cloned().unwrap_or(Value::Null),
        ),
        (
            "max_magic_points",
            member
                .get("max_magic_points")
                .cloned()
                .unwrap_or(Value::Null),
        ),
        ("mov", member.get("mov").cloned().unwrap_or(Value::Null)),
        ("build", member.get("build").cloned().unwrap_or(Value::Null)),
        (
            "damage_bonus",
            member.get("damage_bonus").cloned().unwrap_or(Value::Null),
        ),
        (
            "occupation_skills",
            member
                .get("occupation_skills")
                .cloned()
                .unwrap_or(json!([])),
        ),
        (
            "weapons",
            member.get("weapons").cloned().unwrap_or(json!([])),
        ),
        ("gear", member.get("gear").cloned().unwrap_or(json!([]))),
        ("spending_level", json!(text(member.get("spending_level")))),
        ("cash", json!(text(member.get("cash")))),
        ("assets", json!(text(member.get("assets")))),
        (
            "backstory",
            member.get("backstory").cloned().unwrap_or(json!({})),
        ),
    ];
    for (key, value) in pairs {
        data.insert(key.into(), value);
    }
    data
}

fn campaign_entities(campaign: &Value) -> Vec<Entity> {
    let mut rows = Vec::new();
    if let Some(map) = campaign.get("entities").and_then(Value::as_object) {
        for (id, row) in map {
            rows.push(Entity {
                id: id.clone(),
                kind: text(row.get("kind")),
                name: text(row.get("name")),
                data: row
                    .get("data")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default(),
            });
        }
    }
    rows
}

fn campaign_facts(campaign: &Value) -> Vec<Fact> {
    campaign
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| Fact {
            id: text(row.get("id")),
            kind: text(row.get("kind")),
            text: text(row.get("text")),
            known_by: string_list(row.get("known_by")),
        })
        .collect()
}

fn rows<'a>(document: &'a Value, key: &str) -> Vec<&'a Value> {
    document
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect()
}

fn row_id(row: &Value) -> String {
    text(row.get("id"))
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        _ => String::new(),
    }
}

fn string_list(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;
    use std::path::PathBuf;
    use std::process::Command;

    fn engine_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine")
    }

    fn write_python_campaign(path: &str) {
        let script = r#"
import json, sys
from pathlib import Path
from unittest.mock import Mock, patch
from dmcore import systems, procedures, procedure_play, gm_desk
from dmcore.dice import Roller
from dmcore.engine import Engine
from dmcore.scenario import Scenario
from dmcore.session import execute_action
from dmcore.state import StateStore

overlay = Path(sys.argv[1]).parent / "overlay"
overlay.mkdir(exist_ok=True)
patcher = patch.object(systems, "OVERLAY_DIR", overlay)
patcher.start()

def search_book():
    search = procedures.construct("search", "Search", [
        {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6,
         "against": {"lit": 1}, "modifiers": [{"label": "Wit", "value": {"ref": "resource.wit"}}]},
        {"op": "set", "name": "success", "type": "boolean",
         "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}},
        {"op": "branch", "when": {"ref": "success"},
         "then": [{"op": "call", "procedure": "discover"}], "else": []},
    ], cost=[{"resource": "light", "amount": 1}], outputs=[{"name": "success", "type": "boolean"}])
    search["player_action"] = True
    search["automation_level"] = "assisted"
    discover = procedures.construct("discover", "Discover", [
        {"op": "advance", "track": "clues", "amount": {"lit": 1}},
        {"op": "emit", "for": "scenario", "event": "learn", "payload": {"fact": "map"}},
    ])
    follow = procedures.construct("follow", "Follow", [
        {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 6, "against": {"lit": 1}},
        {"op": "adjust", "resource": "light", "amount": {"lit": 1}},
    ], available={"calc": "gte", "of": [{"ref": "track.clues"}, {"lit": 1}]})
    follow["player_action"] = True
    follow["automation_level"] = "adjudicated"
    return procedures.document([search, discover, follow],
        resources=[{"id": key, "initial": 1, "max": 2, "owner": "personal"} for key in ("light", "wit")],
        tracks=[{"id": "clues", "initial": 0, "max": 2}])

systems.save_profile({"id": "my-test", "name": "My test", "family": "blank",
                      "procedures": search_book(), "procedures_intent": "replace"})
document = {
    "id": "room", "title": "Room", "ruleset": "my-test", "starting_location": "hall",
    "locations": [{"id": "hall", "name": "Hall"}],
    "party": [{"id": "ada", "name": "Ada", "hp": 10}, {"id": "bo", "name": "Bo", "hp": 10}],
    "facts": [{"id": "map", "text": "A map", "known_by": []}],
}
store = StateStore(sys.argv[1], enable_mirror=False)
scenario = Scenario.from_dict(document)
campaign = scenario.build_campaign("seated-replay", seed=42)
campaign.seed = 42
campaign.deterministic = True
campaign.play_source = "human"
campaign.scenario_revision = store.upsert_scenario_version("room", document, source="play")
store.create_campaign(campaign)
engine = Engine(campaign, store=store, roller=Roller(seed=42))

def play(current, actor, action):
    return execute_action({"type": "kernel_action", "actor": actor, "action": action}, current, chooser=actor)

play(engine, "ada", "search")
engine = Engine(store.load_campaign(campaign.id), store=store)
resume = next(row["id"] for row in procedure_play.panel(engine, engine.campaign.entities["ada"])["actions"] if str(row["id"]).startswith("answer-"))
play(engine, "ada", resume)
engine = Engine(store.load_campaign(campaign.id), store=store)
play(engine, "bo", "follow")
engine = Engine(store.load_campaign(campaign.id), store=store)
ask = procedure_play.gm_prompt(engine.campaign)
gm_desk.act(Mock(engine=engine), {"op": "procedure_answer", "decision": ask["decision"], "value": "Approve"})
store.close()
patcher.stop()
"#;
        let output = Command::new("python3")
            .env("PYTHONPATH", engine_dir())
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .arg("-c")
            .arg(script)
            .arg(path)
            .current_dir(engine_dir())
            .output()
            .expect("python3");
        assert!(
            output.status.success(),
            "python campaign failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn a_python_saved_seated_run_replays() {
        let dir = std::env::temp_dir().join(format!("enedi-seated-replay-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("campaign.sqlite");
        let _ = std::fs::remove_file(&path);
        write_python_campaign(path.to_str().unwrap());
        let store = Store::open(path.to_str().unwrap()).unwrap();
        let verdict = crate::stats_replay::replay_playthrough(
            &store,
            "seated-replay",
            &Value::Null,
            &Value::Null,
        )
        .unwrap();
        assert_eq!(verdict["ok"], json!(true), "{verdict}");
        let _ = std::fs::remove_file(&path);
    }
}
