//! The actions a game writes out for itself, played by the procedure executor
//! from the same saved campaign.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use super::table::{missing, new_id, now, refuse, Play, Table};
use super::value::*;
use crate::{disclosure, executor, offers, sheet};

/// Parts of a procedure document that no game here writes.
const UNPLAYED: &[&str] = &[
    "zones",
    "cards",
    "dice",
    "tracks",
    "journeys",
    "token_supply",
    "conditions",
    "instruments",
    "pool",
    "facts",
];

const END_TURN: &str = "end-turn";

fn sheet_reason(error: &str) -> String {
    capitalised(error.split_once(": ").map_or(error, |(_, reason)| reason))
}

pub(super) fn by_id(section: &Value) -> Map<String, Value> {
    rows(section)
        .iter()
        .map(|row| (raw_text(&row["id"]), row.clone()))
        .collect()
}

pub(super) fn slot(who: &str, resource: &str) -> String {
    executor::py_key(&[json!(who), json!(resource)])
}

fn owner<'a>(meta: &'a Value, who: &'a str) -> &'a str {
    match meta["owner"].as_str() {
        None | Some("personal") => who,
        Some(owner) => owner,
    }
}

impl Table {
    /// The game's own procedure document, if it pins one.
    pub fn book(&self) -> Option<&Value> {
        let pin = &self.campaign["runtime"]["procedures"];
        let document = &pin["document"];
        (pin["kind"] == "procedures" && document.is_object()).then_some(document)
    }

    pub fn book_plays(&self, action: &str) -> bool {
        self.book().is_some_and(|book| {
            rows(&book["procedures"])
                .iter()
                .any(|row| row["id"] == action)
        })
    }

    fn playable_book(&self) -> Play<Value> {
        let Some(book) = self.book() else {
            return refuse("This campaign has no authored actions");
        };
        let state = &self.campaign["procedure_state"];
        let pinned = state["executor"].as_str().unwrap_or_default();
        let played = ["values", "done_procs", "conditions", "effects"]
            .iter()
            .any(|key| truthy(&state[*key]));
        if pinned == "python" || (pinned.is_empty() && played) {
            return missing("a save that began on the Python procedures");
        }
        if !pinned.is_empty() && pinned != "rust" {
            return refuse(format!("EXECUTOR_INCOMPATIBLE: {pinned}"));
        }
        if truthy(&state["pending"]) && state["pending"]["kind"] != "waiting_roll" {
            return missing("a procedure left open");
        }
        if UNPLAYED.iter().any(|part| truthy(&book[*part])) {
            return missing("a procedure document with more than balances");
        }
        Ok(book.clone())
    }

    fn no_roll_waiting(&self) -> Play<()> {
        if self.campaign["procedure_state"]["pending"].is_null() {
            return Ok(());
        }
        refuse("Waiting for the roll")
    }

    /// The saved balances, with those whose only home is a sheet as the sheets give them.
    fn shared_balances(&self, book: &Value) -> Result<Balances, String> {
        let mut out = Balances {
            values: fields(&self.campaign["procedure_state"]["values"]),
            unread: Map::new(),
        };
        let linked = linked(book);
        if linked.is_empty() {
            return Ok(out);
        }
        let held: BTreeSet<String> = out
            .values
            .keys()
            .filter_map(|key| balance(key))
            .filter(|(_, id)| linked.contains_key(id))
            .map(|(who, _)| who)
            .collect();
        for entity in self.entities() {
            let id = raw_text(&entity["id"]);
            if entity["kind"] == "pc" || held.contains(&id) {
                self.read_sheet(&mut out, &id, &linked)?;
            }
        }
        Ok(out)
    }

    /// The same, with this actor's own seeded from the sheet once.
    pub(super) fn balances(&self, book: &Value, who: &str) -> Result<Balances, String> {
        let mut out = self.shared_balances(book)?;
        self.add_balances(&mut out, book, who)?;
        Ok(out)
    }

    fn add_balances(&self, out: &mut Balances, book: &Value, who: &str) -> Result<(), String> {
        let resources = by_id(&book["resources"]);
        let wanted: Map<String, Value> = resources
            .iter()
            .filter(|(id, meta)| {
                !meta["sheet"].is_null()
                    && (matches!(meta["read"].as_str(), Some("execution" | "linked"))
                        || !out.values.contains_key(&slot(who, id)))
            })
            .map(|(id, meta)| (id.clone(), meta.clone()))
            .collect();
        self.read_sheet(out, who, &wanted)?;
        for (id, meta) in &resources {
            if out.lacks(who, id) {
                out.values.remove(&slot(who, id));
                continue;
            }
            out.values
                .entry(slot(owner(meta, who), id))
                .or_insert_with(|| json!(whole(&meta["initial"])));
        }
        Ok(())
    }

    /// Read these balances from one sheet, and note why any of them cannot be read.
    fn read_sheet(
        &self,
        out: &mut Balances,
        who: &str,
        wanted: &Map<String, Value>,
    ) -> Result<(), String> {
        let data = match self.data(who) {
            Value::Null => json!({}),
            data => data.clone(),
        };
        let found = sheet::read(&Value::Object(wanted.clone()), &data)?;
        for (id, value) in fields(&found["values"]) {
            out.values.insert(slot(who, &id), value);
        }
        let mut unread = fields(&out.unread.remove(who).unwrap_or_default());
        unread.retain(|id, _| !wanted.contains_key(id));
        unread.extend(fields(&found["unread"]));
        out.unread.insert(who.into(), Value::Object(unread));
        Ok(())
    }

    /// Write each balance that lives on a sheet back to it.
    ///
    /// Lost and regained hit points go through the table's own damage and healing, so
    /// a character who falls is down and a finished foe counts as beaten.
    fn keep_sheets(&mut self, book: &Value, source: &Value) -> Play<()> {
        let linked = linked(book);
        let mut held: Vec<(String, Value)> = Vec::new();
        for (key, value) in &fields(&self.campaign["procedure_state"]["values"]) {
            let Some((who, id)) = balance(key)
                .filter(|(who, id)| linked.contains_key(id) && self.by_id(who).is_some())
            else {
                continue;
            };
            let at = held.iter().position(|row| row.0 == who).unwrap_or_else(|| {
                held.push((who, json!({})));
                held.len() - 1
            });
            held[at].1[id] = value.clone();
        }
        let linked = Value::Object(linked);
        for (who, values) in held {
            let changed = match sheet::write(&linked, self.data(&who), &values) {
                Ok(changed) => changed,
                Err(reason) => return refuse(reason),
            };
            let mut changed = fields(&changed);
            let after = changed.remove("hp").as_ref().and_then(Value::as_i64);
            let before = self.data(&who)["hp"].as_i64();
            for (key, value) in changed {
                self.data_mut(&who)[key] = value;
            }
            let Some(after) = after else {
                continue;
            };
            match before {
                Some(before) if after < before => self.damage(&who, before - after, source)?,
                Some(before) => self.heal(&who, after - before, source)?,
                None => 0,
            };
            let data = self.data_mut(&who);
            // The game sets its own floor and ceiling, such as ten below zero.
            data["hp"] = json!(after);
            let conditions = data.get_mut("conditions").and_then(Value::as_array_mut);
            if let Some(conditions) = conditions.filter(|_| after > 0) {
                conditions.retain(|name| name != "down");
            }
        }
        Ok(())
    }

    /// What the offer rules read about the scene around this actor.
    pub(super) fn seat_view(&self, book: &Value, who: &str, held: &Balances) -> Value {
        let here = |entity: &Value| either(raw_text(&entity["data"]["location"]), self.here());
        let row = |entity: &Value, place: String| {
            json!({
                "id": entity["id"], "name": entity["name"], "kind": entity["kind"],
                "alive": Self::alive(entity), "location": place,
                "hidden": truthy(&entity["data"]["hidden"]),
            })
        };
        let kind = |entity: &&Value, kinds: &[&str]| {
            kinds.contains(&entity["kind"].as_str().unwrap_or_default())
        };
        let seats: Vec<Value> = self
            .entities()
            .filter(|entity| kind(entity, &["pc", "enemy"]))
            .map(|entity| row(entity, here(entity)))
            .collect();
        let scene: Vec<Value> = self
            .entities()
            .filter(|entity| kind(entity, &["pc", "npc", "enemy"]))
            .map(|entity| {
                let place = if entity["kind"] == "pc" {
                    here(entity)
                } else {
                    raw_text(&entity["data"]["location"])
                };
                let mut row = row(entity, place);
                row["template"] = json!(raw_text(&entity["data"]["template"]));
                row
            })
            .collect();
        let entity = self.by_id(who);
        let state = &self.campaign["procedure_state"];
        let mut all: Vec<String> = rows(&self.campaign["facts"])
            .iter()
            .map(|fact| raw_text(&fact["id"]))
            .collect();
        all.sort();
        let mut view = json!({
            "actor": who,
            "kind": entity.map(|entity| entity["kind"].clone()),
            "location": entity.map(here).unwrap_or_default(),
            "seats": seats,
            "scene_actors": scene,
            "present": entity.is_some(),
            "alive": entity.is_some_and(Self::alive),
            "down": entity.is_some_and(|entity| {
                let data = &entity["data"];
                data["hp"].as_i64().is_some_and(|hp| hp <= 0)
                    && !has(&ids(&data["conditions"]), "dead")
            }),
            "ended": truthy(&state["ended"]),
            "pending": match &state["pending"] {
                Value::Null => Value::Null,
                held => json!({"decision": held["decision"], "actor": held["actor"],
                               "pause": held["session"]["pause"]}),
            },
            "procedures": book["procedures"],
            "instruments": [],
            "resources": by_id(&book["resources"]),
            "tracks": {}, "zones": {}, "zone_meta": [], "cards": [],
            "dice": {}, "pool": {}, "blows": {}, "wounds": {},
            "values": held.values,
            "known_facts": self.knows(who),
            "scenario_facts": all,
            "done_procs": rows(&state["done_procs"]),
            "profile": starting_values(book),
        });
        if held.any_unread() {
            view["unread"] = json!(held.unread);
        }
        let face = if view["kind"] == "gm" { "gm" } else { "player" };
        let layout = &self.profile["layout"][face];
        if layout.is_object() {
            view["layout"] = layout.clone();
        }
        view
    }

    pub(super) fn knows(&self, who: &str) -> Vec<String> {
        let mut known: Vec<String> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| has(&ids(&fact["known_by"]), who))
            .map(|fact| raw_text(&fact["id"]))
            .collect();
        known.sort();
        known
    }

    pub(super) fn session(&self, book: &Value, held: &Balances) -> Value {
        let state = &self.campaign["procedure_state"];
        let kept = |key: &str, empty: Value| match &state[key] {
            Value::Null => empty,
            value => value.clone(),
        };
        let mut session = json!({
            "revision": book["revision"], "document": book, "values": held.values,
            "seats": self.ids_of("pc"), "external_roller": true,
            "zones": {}, "effects": kept("effects", json!([])),
            "conditions": kept("conditions", json!([])),
            "fired": kept("fired", json!([])), "done_procs": kept("done_procs", json!([])),
            "unlocked": kept("unlocked", json!({})), "ended": state["ended"],
            "revealed": truthy(&state["revealed"]),
        });
        if held.any_unread() {
            session["unread"] = json!(held.unread);
        }
        if truthy(&state["command_log"]) {
            session["command_log"] = state["command_log"].clone();
        }
        session
    }

    /// The player's list of actions and balances.
    pub fn book_panel(&self, who: &str) -> Play<Value> {
        let book = self.playable_book()?;
        let values = match self.balances(&book, who) {
            Ok(values) => values,
            // A sheet that cannot be read keeps its table. Every action says why it waits.
            Err(error) => {
                let actions: Vec<Value> = rows(&book["procedures"])
                    .iter()
                    .filter(|row| row["player_action"] == true)
                    .map(|row| {
                        json!({"id": row["id"], "label": either(raw_text(&row["label"]), raw_text(&row["id"])),
                               "blocked": sheet_reason(&error), "target": "self", "targets": []})
                    })
                    .collect();
                return Ok(
                    json!({"waiting": "", "zones": [], "resources": [], "tracks": [],
                                 "actions": actions}),
                );
            }
        };
        let view = self.seat_view(&book, who, &values);
        match offers::offers(&view.to_string()) {
            Ok(shown) => Ok(parsed(&shown)),
            Err(reason) => refuse(reason),
        }
    }

    /// Play one of the game's own actions.
    pub fn book_action(&mut self, spec: &Value) -> Play<Value> {
        let book = self.playable_book()?;
        self.no_roll_waiting()?;
        let action = raw_text(&spec["action"]);
        if action == END_TURN {
            return self.end_turn(spec);
        }
        let who = &either(raw_text(&spec["actor"]), "pc");
        let row = rows(&book["procedures"])
            .iter()
            .find(|row| row["id"] == action.as_str())
            .cloned()
            .unwrap_or_default();
        let mut values = match self.balances(&book, who) {
            Ok(values) => values,
            Err(error) => return refuse(sheet_reason(&error)),
        };
        let mut command = json!({
            "schema": executor::COMMAND_SCHEMA, "type": "play", "procedure": action, "actor": who,
            "view": self.seat_view(&book, who, &values),
            "inputs": inputs(&book, &row, who, &values),
            "listeners": [], "break_after_pay": false,
            "facts": rows(&self.campaign["facts"]).iter().map(|fact| fact["id"].clone())
                .collect::<Vec<_>>(),
        });
        let another = row.is_object() && offers::target_use(&book, &row).another;
        let target = raw_text(&spec["target"]);
        if !target.is_empty() && (target != *who || another) {
            command["target"] = json!(target);
        }
        if truthy(&spec["command_id"]) {
            command["id"] = spec["command_id"].clone();
        }
        if !target.is_empty()
            && target != *who
            && self.offered_sheet(&command["view"], &action, &target)
        {
            // Another seat's sheet is read only once the action has offered that seat.
            if self.add_balances(&mut values, &book, &target).is_err() {
                return refuse("No available target");
            }
        }
        let mut session = self.session(&book, &values);
        session["facts"] = json!(self.knows(who));
        let done = match self.run(&session, &command) {
            Ok(done) => done,
            Err(reason) => return refuse(reason),
        };
        if truthy(&done["duplicate"]) {
            let resolution = &done["receipt"]["resolution"];
            let word =
                |key: &str, other: &str| either(raw_text(&resolution[key]), other.to_string());
            return Ok(json!({
                "kind": "kernel_action", "actor": who, "action": action,
                "label": if row.is_object() { row["label"].clone() } else { json!(action) },
                "outcome": {"id": word("id", "resolved"), "label": word("label", "Resolved")},
                "duplicate": true,
            }));
        }
        if row["player_action"] != true {
            return refuse("Unknown action");
        }
        if done["status"] != "completed" {
            return missing("a procedure that waits for a choice");
        }
        self.settle_book(&book, &row, who, &done)
    }

    /// Answer a choice an action stopped at. The games here never leave one open.
    pub fn answer_book(&self) -> Play<Value> {
        let pending = &self.campaign["procedure_state"]["pending"];
        if truthy(pending) && pending["kind"] != "waiting_roll" {
            return missing("a procedure left open");
        }
        refuse("That decision is no longer open")
    }

    fn offered_sheet(&self, view: &Value, action: &str, target: &str) -> bool {
        let mut view = view.clone();
        view["include_sheet_request"] = json!(true);
        let Ok(shown) = offers::offers(&view.to_string()) else {
            return false;
        };
        rows(&parsed(&shown)["actions"]).iter().any(|row| {
            row["id"] == action
                && truthy(&row["target_sheet"])
                && !truthy(&row["blocked"])
                && rows(&row["targets"])
                    .iter()
                    .any(|seat| seat["id"] == target)
        })
    }

    /// Run a command to its end, drawing the faces it asks for.
    pub(super) fn run(&mut self, session: &Value, command: &Value) -> Result<Value, String> {
        let mut done = parsed(&executor::apply_command(
            &session.to_string(),
            &command.to_string(),
        )?);
        if done["status"] != "waiting_roll" {
            return Ok(done);
        }
        let mut drawn: Vec<Value> = Vec::new();
        for _ in 0..100 {
            if done["status"] != "waiting_roll" {
                let mut command = command.clone();
                command["rolls"] = json!(drawn);
                return executor::complete_command(&done.to_string(), &command.to_string())
                    .map(|done| parsed(&done));
            }
            let pause = &done["waiting"];
            let supply = truthy(&pause["supply"]).then(|| pause["supply"].clone());
            let sides = whole(&pause[if supply.is_some() { "tickets" } else { "sides" }]);
            let mut faces = Vec::new();
            for _ in 0..whole(&pause["count"]) {
                faces.push(self.dice.throw(&format!("1d{sides}"))?.total());
            }
            let faces = match supply {
                Some(supply) => executor::weighted_faces(&supply, faces)?,
                None => json!(faces),
            };
            drawn.push(json!({"sides": sides, "faces": faces}));
            done = executor::resume_value(done, &json!({"faces": faces}), false)?;
        }
        Err("Invalid action dice".into())
    }

    fn keep_book(&mut self, done: &Value, mut state: Value) {
        state["executor"] = json!("rust");
        if truthy(&done["command_log"]) {
            state["command_log"] = done["command_log"].clone();
        }
        self.campaign["procedure_state"] = state;
    }

    pub(super) fn settle_book(
        &mut self,
        book: &Value,
        row: &Value,
        who: &str,
        done: &Value,
    ) -> Play<Value> {
        let receipt = &done["receipt"];
        let drawn = rows(&receipt["rolls"]);
        let split = match disclosure::split(
            &json!({"document": book, "procedure": row["id"], "outputs": done["outputs"]})
                .to_string(),
        ) {
            Ok(split) => parsed(&split),
            Err(reason) => return refuse(reason),
        };
        let total = |roll: &Value| {
            rows(&roll["faces"])
                .iter()
                .filter_map(Value::as_i64)
                .sum::<i64>()
        };
        let mut public = told(fields(&split["table"]));
        public["kind"] = json!("kernel_action");
        public["action"] = row["id"].clone();
        public["actor"] = json!(who);
        public["label"] = row["label"].clone();
        public["roll"] = match drawn.first().filter(|_| truthy(&split["dice"])) {
            Some(first) => receipt
                .get("exploded_total")
                .cloned()
                .unwrap_or_else(|| json!(total(first))),
            None => Value::Null,
        };
        let resolution = &receipt["resolution"];
        public["outcome"] = json!({"id": resolution["id"], "label": resolution["label"]});
        if let Some(hit) = resolution.get("hit") {
            public["hit"] = hit.clone();
        }
        let said = lines(done);
        if !said.is_empty() {
            public["says"] = json!(said);
        }
        self.keep_book(done, receipt["state"].clone());
        self.keep_sheets(book, &row["label"])?;
        let mut grants = ids(&receipt["grants"]);
        grants.sort();
        grants.retain(|fact| self.impart(who, fact));
        self.facts_learned(who, &grants);
        for roll in drawn {
            self.log_roll(json!({
                "id": new_id("r"), "actor": who,
                "formula": format!("{}d{}", rows(&roll["faces"]).len(), whole(&roll["sides"])),
                "total": total(roll), "dice": roll["faces"], "modifier": 0,
                "purpose": row["label"], "outcome": public["outcome"]["id"],
            }));
        }
        let event = json!({
            "id": new_id("ev"), "campaign_id": self.campaign["id"], "ts": now(),
            "type": "kernel_action", "payload": public,
        });
        self.push("event_log", event);
        self.settle();
        // Only the caller gets this part. The log does not.
        let own = fields(&split["actor"]);
        if !own.is_empty() {
            let mut all = fields(&split["table"]);
            all.extend(own);
            public["own"] = told(all);
        }
        Ok(public)
    }

    /// Count down what lasts for a number of turns.
    pub fn end_turn(&mut self, spec: &Value) -> Play<Value> {
        let book = self.playable_book()?;
        self.no_roll_waiting()?;
        let mut command = json!({
            "schema": executor::COMMAND_SCHEMA, "type": "end_turn",
            "facts": rows(&self.campaign["facts"]).iter().map(|fact| fact["id"].clone())
                .collect::<Vec<_>>(),
        });
        if truthy(&spec["command_id"]) {
            command["id"] = spec["command_id"].clone();
        }
        let values = match self.shared_balances(&book) {
            Ok(values) => values,
            Err(error) => return refuse(sheet_reason(&error)),
        };
        let session = self.session(&book, &values);
        let done = match self.run(&session, &command) {
            Ok(done) => done,
            Err(reason) => return refuse(reason),
        };
        let mut state = Value::Object(fields(&self.campaign["procedure_state"]));
        let duplicate = truthy(&done["duplicate"]);
        if !duplicate {
            for key in ["conditions", "effects"] {
                let row = done["session"].get(key).unwrap_or(&done[key]);
                state[key] = json!(rows(row));
            }
            self.keep_book(&done, state.clone());
            self.settle();
        }
        let mut out = json!({
            "kind": "advance_turn", "label": "End turn",
            "outcome": {"id": "turn", "label": "Turn ended"},
            "conditions": rows(&state["conditions"]), "effects": rows(&state["effects"]),
            "events": if duplicate { &[] } else { rows(&done["events"]) },
        });
        if duplicate {
            out["duplicate"] = json!(true);
        } else if !lines(&done).is_empty() {
            out["says"] = json!(lines(&done));
        }
        Ok(out)
    }
}

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_default()
}

fn told(outputs: Map<String, Value>) -> Value {
    let margin = outputs.get("margin").filter(|row| row.is_number()).cloned();
    let mut told = json!({"outputs": outputs});
    if let Some(margin) = margin {
        told["margin"] = margin;
    }
    told
}

fn lines(done: &Value) -> Vec<String> {
    rows(&done["events"])
        .iter()
        .filter(|row| row["id"] == "say")
        .map(|row| raw_text(&row["payload"]["text"]))
        .collect()
}

/// The balances an action starts from, and why a sheet could not give some of them.
pub(super) struct Balances {
    pub(super) values: Map<String, Value>,
    unread: Map<String, Value>,
}

impl Balances {
    fn lacks(&self, who: &str, id: &str) -> bool {
        self.unread
            .get(who)
            .is_some_and(|rows| rows.get(id).is_some())
    }

    fn any_unread(&self) -> bool {
        self.unread.values().any(truthy)
    }
}

/// The resources whose only home is a character sheet.
fn linked(book: &Value) -> Map<String, Value> {
    let mut resources = by_id(&book["resources"]);
    resources.retain(|_, meta| meta["read"] == "linked");
    resources
}

/// Whose balance a saved key names, and of what.
fn balance(key: &str) -> Option<(String, String)> {
    let parts: Vec<String> = serde_json::from_str(key).ok()?;
    Some((parts.first()?.clone(), parts.last()?.clone()))
}

fn starting_values(book: &Value) -> Map<String, Value> {
    rows(&book["values"])
        .iter()
        .filter(|row| truthy(&row["id"]))
        .map(|row| (raw_text(&row["id"]), row["initial"].clone()))
        .collect()
}

/// The inputs a procedure asks for that the seat already has.
pub(super) fn inputs(book: &Value, row: &Value, who: &str, held: &Balances) -> Value {
    let (resources, start) = (by_id(&book["resources"]), starting_values(book));
    let mut out = json!({"actor": who});
    for input in rows(&row["inputs"]) {
        let name = raw_text(&input["name"]);
        // The executor reads a chosen source itself.
        if name == "actor" || input.get("source").is_some() {
            continue;
        }
        if held.lacks(who, &name) {
            continue;
        }
        if let Some(meta) = resources.get(&name) {
            out[&name] = json!(held
                .values
                .get(&slot(owner(meta, who), &name))
                .map_or(0, whole));
        } else if let Some(value) = start.get(&name) {
            out[&name] = value.clone();
        }
    }
    out
}
