//! One desk request for a built-in game's table: what a player pressed, what
//! the transcript then says, and the screen that goes back.
//!
//! The campaign is saved by the caller. So is the `memory`: the transcript and
//! the last thing each part of the screen showed.

use serde_json::{json, Map, Value};

use super::lines::{first, line};
use super::log;
use super::speech;
use super::table::{missing, new_id, refuse, Play, Refusal, Table};
use super::theater;
use super::value::*;

const POOL: &[&str] = &["Brawn", "Finesse", "Vision", "Insight"];

/// What the screen remembers between requests, apart from the transcript.
const REMEMBERED: &[&str] = &[
    "last_gate",
    "last_theater",
    "last_incoming",
    "last_omen",
    "last_shown",
    "last_check",
    "last_attack",
    "last_turn_ms",
];

/// Things that happen to a player beside what they asked for.
const ASIDES: &[&str] = &[
    "omen",
    "death",
    "victory",
    "rout",
    "objective",
    "objective_update",
];

/// Rolls a live table stops at, so that the player throws the dice.
const THROWN: &[(&str, &str)] = &[
    ("check", "check"),
    ("system_check", "check"),
    ("attack", "attack"),
    ("kernel_action", "procedure"),
    ("opposed", "pinned"),
    ("defence", "pinned"),
];

/// A field a request names, the refusal when it is empty, the action, and the
/// words the player is shown as doing.
const NAMED: &[(&str, &str, &str, &str)] = &[
    ("/api/take", "item", "an item is required", "take"),
    ("/api/read", "item", "an item is required", "read"),
    ("/api/equip", "item", "an item is required", "equip"),
    ("/api/unequip", "item", "an item is required", "unequip"),
    ("/api/examine", "feature", "a place is required", "examine"),
    ("/api/talk", "topic", "a topic is required", "talk"),
    ("/api/move", "location", "a location is required", "move"),
    ("/api/react", "reaction", "a reaction is required", "react"),
    (
        "/api/journal/review",
        "id",
        "an entry is required",
        "review_journal",
    ),
];

pub(crate) struct Desk {
    pub table: Table,
    pub memory: Value,
    /// The scenario's own words and sounds, and what the host adds to a screen.
    pub around: Value,
    /// The GM's notes, maps and player screen.
    pub notes: Value,
    /// The session written out, when the GM asked for it.
    pub session_log: Option<String>,
    pub seat: String,
    pub gm: bool,
    /// What came of the command this request repeats, if it was settled before.
    pub prior: Value,
    /// Every play this request settled, for the action log.
    pub steps: Vec<Value>,
}

/// Why a request was turned down, and with which status.
pub(crate) enum No {
    Because(String),
    Status(u16, String),
    Missing(Refusal),
}

impl From<Refusal> for No {
    fn from(refusal: Refusal) -> Self {
        if refusal.missing {
            Self::Missing(refusal)
        } else {
            Self::Because(refusal.reason)
        }
    }
}

pub(crate) type Done = Result<(), No>;

/// Answer one request. Play this host does not have comes back `missing`.
pub(crate) fn answer(mut request: Value) -> Value {
    let mut take = |key: &str| request[key].take();
    let (campaign, memory) = (take("campaign"), take("memory"));
    let asked = take("request");
    let mut desk = Desk {
        table: Table::new(campaign.clone(), take("profile")),
        memory: memory.clone(),
        around: take("around"),
        notes: take("notes"),
        session_log: None,
        seat: raw_text(&asked["seat"]),
        gm: truthy(&asked["gm"]),
        prior: take("prior"),
        steps: Vec::new(),
    };
    match desk.respond(&asked) {
        Ok((status, body)) => {
            desk.table.keep_dice();
            if desk.table.campaign != campaign {
                desk.table.relate_speech();
            }
            json!({"status": status, "body": body, "campaign": desk.table.campaign,
                   "memory": desk.memory, "steps": desk.steps, "notes": desk.notes,
                   "session_log": desk.session_log})
        }
        Err(refusal) => json!({"missing": true, "reason": refusal.reason,
                               "campaign": campaign, "memory": memory}),
    }
}

impl Desk {
    fn respond(&mut self, asked: &Value) -> Play<(u16, Value)> {
        let path = raw_text(&asked["path"]);
        if truthy(&self.table.profile["pool"]) {
            return missing("this game's table");
        }
        if ["the-captain", "the-dock"]
            .iter()
            .any(|id| self.table.by_id(id).is_some())
        {
            return missing("a scene with rules of its own");
        }
        if asked["method"] == "GET" {
            if path == "/api/gm/world" {
                if !self.gm {
                    let error = "the GM screen is for the host";
                    return Ok((403, json!({"error": error})));
                }
                return Ok((200, super::gm::world(self)));
            }
            if path != "/api/state" {
                return missing("that page");
            }
            if self.seat.is_empty() && !self.gm {
                return Ok((200, self.lobby()));
            }
            self.sit();
            let mut screen = self.screen()?;
            if self.gm {
                screen["party_sheets"] = self.party().iter().map(party_sheet).collect();
            }
            return Ok((200, screen));
        }
        if self.seat.is_empty() && !self.gm {
            let error = "claim a seat at /join before playing";
            return Ok((403, json!({"error": error})));
        }
        self.sit();
        let body = &asked["body"];
        if path == "/api/gm/act" {
            return self.power_request(body);
        }
        match self.play(&path, body) {
            Ok(()) => Ok((200, self.screen()?)),
            Err(No::Because(reason)) => {
                let error = either(reason, "act failed");
                Ok((400, json!({"error": error, "state": self.screen()?})))
            }
            Err(No::Status(status, error)) => Ok((status, json!({"error": error}))),
            Err(No::Missing(refusal)) => Err(refusal),
        }
    }

    /// One GM power, whole or not at all.
    fn power_request(&mut self, body: &Value) -> Play<(u16, Value)> {
        if !self.gm {
            let error = "Open the GM desk (/gm) to change this party table.";
            return Ok((403, json!({"error": error})));
        }
        let before = (
            self.table.campaign.clone(),
            self.table.dice.clone(),
            self.memory.clone(),
            self.notes.clone(),
        );
        match self.gm_act(body) {
            Ok(done) => {
                let message = raw_text(&done["message"]);
                Ok((200, json!({"ok": true, "result": done, "message": message})))
            }
            Err(refusal) => {
                (
                    self.table.campaign,
                    self.table.dice,
                    self.memory,
                    self.notes,
                ) = before;
                self.steps.clear();
                if refusal.missing {
                    return Err(refusal);
                }
                Ok((400, json!({"error": refusal.reason})))
            }
        }
    }

    /// A host with no seat of their own looks through the first player's eyes.
    fn sit(&mut self) {
        if self.seat.is_empty() {
            if let Some(first) = self.party().first() {
                self.seat = raw_text(&first["id"]);
            }
        }
    }

    fn party(&self) -> Vec<Value> {
        let mut party: Vec<Value> = self.table.of_kind("pc").cloned().collect();
        party.sort_by_key(|pc| (raw_text(&pc["name"]).to_lowercase(), raw_text(&pc["id"])));
        party
    }

    // -- the screen -----------------------------------------------------------

    fn lobby(&self) -> Value {
        let party: Vec<Value> = self.party().iter().map(party_row).collect();
        let seats: Vec<Value> = party
            .iter()
            .map(|row| {
                json!({"id": row["id"], "name": row["name"], "open": row["open"],
                       "filled": row["filled"], "label": row["name"]})
            })
            .collect();
        let campaign = &self.table.campaign;
        json!({
            "ok": true, "campaign_id": campaign["id"], "scenario": self.around["title"],
            "scenario_id": self.around["scenario_id"], "seated": false, "seat": null,
            "party": party, "seats": seats, "status": campaign["status"],
        })
    }

    fn pending(&self) -> &Value {
        &self.table.campaign["procedure_state"]["pending"]
    }

    /// The acting seat throws its own dice. The GM may throw for a foe.
    fn may_throw(&self) -> bool {
        self.gm || self.pending()["actor"] == self.seat.as_str()
    }

    fn screen(&mut self) -> Play<Value> {
        let who = self.seat.clone();
        let mut out = self.table.screen(&who, self.gm);
        let thrown = self.pending()["kind"] == "waiting_roll";
        let waiting = match self.pending() {
            Value::Null => "",
            pending if pending["actor"] == who.as_str() => "Waiting for the roll",
            _ => "Waiting for the acting player",
        };
        let authored = match self.table.book() {
            Some(_) => {
                let panel = self.table.book_panel(&who)?;
                // A save that has shown these actions stays on this executor.
                object_at(&mut self.table.campaign, "procedure_state")["executor"] = json!("rust");
                panel
            }
            None => Value::Null,
        };
        let debate = self.table.debate_view(&who)?;
        let status = self.table.campaign["status"].clone();
        if matches!(status.as_str(), Some("won" | "lost")) {
            // The next blow does not ride along on the ending.
            self.memory["last_omen"] = Value::Null;
        }
        let data = self.table.data(&who).clone();
        for (key, value) in [
            ("ok", json!(true)),
            ("campaign_id", self.table.campaign["id"].clone()),
            ("status", status),
            ("scenario", self.around["title"].clone()),
            (
                "scenario_revision",
                self.around["scenario_revision"].clone(),
            ),
            ("scenario_id", self.around["scenario_id"].clone()),
            (
                "scenario_description",
                json!(text(&self.around["description"])),
            ),
            ("ruleset", self.around["ruleset"].clone()),
            ("seat", json!(who)),
            ("seated", json!(true)),
            ("party", self.party().iter().map(party_row).collect()),
            ("system", self.table.profile.clone()),
            ("authored", authored),
            ("waiting", json!(waiting)),
            ("roll_continue", json!(thrown && self.may_throw())),
            ("provider", json!("human")),
            ("gm_mode", json!("human")),
            ("character_choice", self.character_choice(&data)),
            ("sheet_schema", self.around["sheet_schema"].clone()),
            ("intro", json!(raw_text(&self.around["intro"]))),
            ("transcript", json!(rows(&self.memory["transcript"]))),
            ("callout", self.memory["last_callout"].clone()),
            ("quorum", debate),
            ("shown", self.around["shown"].clone()),
        ] {
            out[key] = value;
        }
        for key in REMEMBERED {
            out[*key] = self.memory[*key].clone();
        }
        if !truthy(&out["last_theater"]) {
            out["last_theater"] = out["last_gate"].clone();
        }
        self.sounds(&mut out["location"]);
        let pool = |from: &Value| -> Map<String, Value> {
            POOL.iter()
                .map(|name| ((*name).to_string(), json!(whole(&from[*name]))))
                .collect()
        };
        for (key, value) in [
            ("pool", json!(pool(&data["pool"]))),
            ("pool_at_roll", json!(pool(&data["pool_at_roll"]))),
            ("in_combat", json!(false)),
            ("phase", Value::Null),
            ("combat_round", json!(0)),
            (
                "role_label",
                json!(super::debate::role_label(&data["role"])),
            ),
        ] {
            out["pc"][key] = value;
        }
        for (key, value) in [
            ("captain", Value::Null),
            ("ask_knife", json!(false)),
            ("force_knife", json!(false)),
            ("knife", no_blade()),
            ("ask_wait", json!(false)),
            ("study_mark", json!(false)),
            ("recall_mark", json!(false)),
        ] {
            out["scene"][key] = value;
        }
        Ok(out)
    }

    /// While a new run's character is open: what the player can pick from.
    fn character_choice(&self, data: &Value) -> Value {
        if data.get("sheet_chosen").is_none_or(truthy) {
            return Value::Null;
        }
        json!({
            "ruleset": self.table.campaign["ruleset"],
            "ruleset_name": first(&self.table.profile, &["name", "id"], ""),
            "template": self.around["sheet_schema"]["template"],
            "schema": self.around["sheet_schema"],
            "premades": self.around["premades"],
            "written": {"name": self.table.name(&self.seat), "concept": written_concept(data)},
            "draft": self.memory["drafts"][self.seat.as_str()],
        })
    }

    /// A playable address for one of the scenario's sound files.
    fn sound(&self, name: &str) -> String {
        raw_text(&self.around["sounds"][name])
    }

    fn sounds(&self, card: &mut Value) {
        if !card.is_object() {
            return;
        }
        let place = &self.around["places"][raw_text(&card["id"]).as_str()];
        let desk = &self.around["sound"];
        let gain = |value: &Value, other: f64| value.as_f64().unwrap_or(other);
        let (bed, song) = (text(&place["ambience"]), raw_text(&place["music"]));
        let bed_gain = gain(&place["ambience_gain"], 0.82);
        let mut layers: Vec<Value> = Vec::new();
        let mut add = |name: String, gain: f64| {
            let url = self.sound(&name);
            if !url.is_empty() && !layers.iter().any(|row| row["url"] == url.as_str()) {
                layers.push(json!({"url": url, "file": name, "gain": gain}));
            }
        };
        add(bed, bed_gain);
        for row in rows(&place["ambience_layers"]) {
            if row.is_object() {
                add(
                    first(row, &["file", "name"], "").trim().to_string(),
                    gain(&row["gain"], 0.32),
                );
            } else {
                add(text(row), 0.32);
            }
        }
        let step: String = raw_text(&place["surface"])
            .to_lowercase()
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let step = if step.is_empty() {
            step
        } else {
            self.sound(&format!("footsteps-{step}.mp3"))
        };
        for (key, value) in [
            ("ambience", json!(self.sound(&raw_text(&place["ambience"])))),
            ("ambience_file", json!(raw_text(&place["ambience"]))),
            ("ambience_gain", json!(bed_gain)),
            ("ambience_layers", json!(layers)),
            ("music", json!(self.sound(&song))),
            ("music_file", json!(song)),
            ("music_gain", json!(gain(&place["music_gain"], 0.55))),
            ("surface", json!(raw_text(&place["surface"]))),
            ("footsteps", json!(step)),
        ] {
            card[key] = value;
        }
        for key in ["ambience", "music"] {
            if truthy(&desk[key]) {
                let file = raw_text(&desk[key]);
                card[key] = json!(self.sound(&file));
                card[&format!("{key}_file")] = json!(file);
                if key == "ambience" {
                    card["ambience_layers"] = json!([]);
                }
            }
        }
    }

    // -- what a player pressed ------------------------------------------------

    fn play(&mut self, path: &str, body: &Value) -> Done {
        if let Some((_, field, empty, kind)) = NAMED.iter().find(|row| row.0 == path) {
            let named = text(&body[*field]);
            if named.is_empty() {
                return Err(No::Status(400, (*empty).to_string()));
            }
            return self.named(kind, field, &named, body);
        }
        match path {
            "/api/glance" => self.named("glance", "", "", body),
            "/api/resolve" => {
                let done = self.act(&json!({"type": "resolve", "actor": self.seat}))?;
                self.struck(&done);
                Ok(())
            }
            "/api/act" => self.act_request(body),
            "/api/turn" => self.turn(body),
            _ => Err(No::from(Refusal {
                reason: format!("{path} is not on this host yet"),
                told: String::new(),
                missing: true,
            })),
        }
    }

    pub fn no(&self, status: u16, error: &str) -> Done {
        Err(No::Status(status, error.to_string()))
    }

    pub fn say(&mut self, row: Value) {
        let transcript = &mut self.memory["transcript"];
        if !transcript.is_array() {
            *transcript = json!([]);
        }
        if let Some(rows) = transcript.as_array_mut() {
            rows.push(row);
        }
    }

    pub fn tell(&mut self, result: &Value) {
        self.say(json!({"role": "system", "text": line(result), "meta": result}));
    }

    /// Play one action. A refusal is written down for the table to read.
    fn act(&mut self, spec: &Value) -> Result<Value, No> {
        self.run(spec).map_err(|refusal| {
            if !refusal.missing {
                self.say(json!({
                    "role": "system", "text": refusal.told,
                    "meta": {"kind": "rejection", "reason": refusal.reason},
                }));
            }
            No::from(refusal)
        })
    }

    /// Play one action, and stop before the dice if the player throws them.
    pub fn run(&mut self, spec: &Value) -> Play<Value> {
        if self.pending()["kind"] == "waiting_roll" {
            let held = &self.pending()["spec"];
            if log::same_command(spec, held) {
                return Ok(waiting(self.pending()));
            }
            let reused = truthy(&spec["command_id"]) && spec["command_id"] == held["command_id"];
            return refuse(if reused {
                log::CONFLICT
            } else {
                "Waiting for the roll"
            });
        }
        let kind = raw_text(&spec["type"]);
        let campaign = self.table.campaign.clone();
        let dice = self.table.dice.clone();
        self.table.dice.moved = false;
        self.table.results.clear();
        let done = super::perform(&mut self.table, spec);
        let route = THROWN
            .iter()
            .find(|(thrown, _)| *thrown == kind)
            // A game without dice still lets the player say when to compare.
            .filter(|_| ends_in_a_roll(&kind, &done) || self.table.dice.moved)
            .map(|(_, route)| *route)
            .or_else(|| {
                let argued = self.table.dice.moved && self.table.debates_with(&kind);
                argued.then_some("quorum_retrieve")
            });
        if done.as_ref().is_err_and(|refusal| refusal.missing) {
            return done;
        }
        if let Some(route) = route {
            let route = match &done {
                Ok(done) if route == "attack" && done["kind"] == "kernel_action" => "procedure",
                _ if route == "attack" && self.table.family() != "storyteller" => "pinned",
                _ => route,
            };
            self.table.campaign = campaign;
            self.table.dice = dice;
            self.table.results.clear();
            let mut shown = self.park(route, spec);
            if let Some(done) = done.ok().filter(|_| kind == "kernel_action") {
                // The game's own action is named while its dice are still in the hand.
                shown = json!({
                    "ok": true, "kind": kind, "actor": done["actor"], "action": done["action"],
                    "label": done["label"], "outcome": shown["outcome"],
                });
            }
            self.steps.push(log::step(&self.table, spec, &shown, false));
            return Ok(shown);
        }
        if done.is_err() {
            self.table.campaign = campaign;
            self.table.dice = dice.clone();
            self.table.results.clear();
        }
        // An earlier action of this request may have thrown.
        self.table.dice.moved |= dice.moved;
        self.set_aside();
        let done = settled(done?);
        self.table.relate_speech();
        self.steps.push(log::step(&self.table, spec, &done, true));
        Ok(done)
    }

    /// A command that was settled before is not played again.
    pub fn answered(&self, spec: &Value) -> Play<bool> {
        if !self.prior.is_object() || !truthy(&spec["command_id"]) {
            return Ok(false);
        }
        if self.prior["digest"] != log::digest(spec) {
            return refuse(log::CONFLICT);
        }
        Ok(true)
    }

    /// Keep what came of an action beside its answer, until the table is told.
    fn set_aside(&mut self) {
        let asides: Vec<Value> = self
            .table
            .results
            .drain(..)
            .filter(|row| ASIDES.contains(&row["kind"].as_str().unwrap_or_default()))
            .collect();
        let unshown = &mut self.memory["unshown"];
        if !unshown.is_array() {
            *unshown = json!([]);
        }
        if let Some(rows) = unshown.as_array_mut() {
            rows.extend(asides);
        }
    }

    fn park(&mut self, route: &str, spec: &Value) -> Value {
        let spec = log::asked(spec);
        let actor = either(raw_text(&spec["actor"]), "pc");
        let pending = json!({
            "kind": "waiting_roll", "route": route, "actor": actor, "name": spec["type"],
            "session": {"pause": {"kind": "waiting_roll", "prompt": "Waiting for the roll",
                                  "participant": actor}},
            "decision": new_id("decision"), "draws": [], "spec": spec,
        });
        let shown = waiting(&pending);
        object_at(&mut self.table.campaign, "procedure_state")["pending"] = pending;
        shown
    }

    /// The player threw the dice that a held action was waiting for.
    fn throw(&mut self, player: bool) -> Done {
        if self.pending()["kind"] != "waiting_roll" {
            return Err(No::Because("No roll is waiting".into()));
        }
        if self.pending()["actor"] != self.seat.as_str() && (player || !self.gm) {
            return Err(No::Because("Waiting for the acting player".into()));
        }
        let spec = self.pending()["spec"].clone();
        if !truthy(&spec["type"]) {
            return Err(No::Because("The waiting roll has no command".into()));
        }
        let held = self.table.campaign.clone();
        drop_key(&mut self.table.campaign["procedure_state"], "pending");
        self.table.results.clear();
        match super::perform(&mut self.table, &spec) {
            Ok(done) => {
                self.set_aside();
                self.table.relate_speech();
                let done = settled(done);
                let mut step = log::step(&self.table, &spec, &done, true);
                step["thrown"] = json!(true);
                self.steps.push(step);
                if truthy(&self.memory["last_held_turn"]) {
                    return self.resume(done);
                }
                self.present(&spec, &done);
                Ok(())
            }
            Err(refusal) => {
                self.table.campaign = held;
                if !refusal.missing {
                    self.say(json!({
                        "role": "system", "text": refusal.told,
                        "meta": {"kind": "rejection", "reason": refusal.reason},
                    }));
                }
                Err(No::from(refusal))
            }
        }
    }

    /// The buttons that name one thing: take, read, go, look at.
    fn named(&mut self, kind: &str, field: &str, named: &str, body: &Value) -> Done {
        let who = self.seat.clone();
        let mut spec = json!({"type": kind, "actor": who});
        if !field.is_empty() {
            spec[if kind == "review_journal" {
                "item"
            } else {
                field
            }] = json!(named);
        }
        if kind == "equip" {
            let replace = text(&body["replace"]);
            spec["replace"] = json!((!replace.is_empty()).then_some(replace));
        }
        if kind == "talk" && !text(&body["ability"]).is_empty() {
            spec["ability"] = json!(text(&body["ability"]));
        }
        if kind == "review_journal" {
            // Marking a page as read is not play, so nothing is said of it.
            return self.table.review_journal(&who, named).map_err(No::from);
        }
        let done = self.act(&spec)?;
        if done["status"] == "waiting_roll" {
            self.tell(&done);
            return Ok(());
        }
        match kind {
            "equip" | "unequip" => self.tell(&done),
            "take" => {
                self.tell(&done);
                self.memory["last_callout"] = json!({
                    "kind": "received",
                    "item": first(&done, &["name"], &self.item_name(&done["item"])),
                });
                self.notice(&[done]);
            }
            "glance" => {
                self.memory["last_callout"] = Value::Null;
                self.speak(&done)?;
                self.notice(&[done]);
            }
            "examine" | "read" => {
                if kind == "examine" || truthy(&done["gate"]) {
                    self.show_gate(&done);
                }
                self.memory["last_callout"] = Value::Null;
                self.speak(&done)?;
                self.notice(&[done]);
                self.asides()?;
            }
            "move" => {
                self.memory["last_callout"] = Value::Null;
                if !truthy(&done["stayed"]) {
                    self.speak(&done)?;
                }
                self.asides()?;
            }
            "talk" => {
                self.show_gate(&done);
                self.memory["last_callout"] = if truthy(&done["granted"]) {
                    json!({"kind": "received", "item": first(&done, &["item", "granted"], ""),
                           "by": done["who"]})
                } else {
                    Value::Null
                };
                self.spoken(&done);
                self.notice(&[done]);
            }
            _ => self.tell(&done),
        }
        Ok(())
    }

    fn act_request(&mut self, body: &Value) -> Done {
        let kind = text(&body["type"]);
        let no = |why: &str| Err(No::Because(why.to_string()));
        if kind == "continue_roll" {
            return self.throw(!self.gm);
        }
        if kind.is_empty() {
            return no("an act type is required");
        }
        let turn =
            kind == "advance_turn" || (kind == "kernel_action" && body["action"] == "end-turn");
        if turn || kind == "kernel_action" {
            if turn && self.table.book().is_none() {
                return no("Use an action from this ruleset");
            }
            let mut spec = if turn {
                json!({"type": "advance_turn"})
            } else {
                json!({"type": kind, "actor": self.seat, "action": body["action"]})
            };
            for key in ["target", "command_id"] {
                if body.get(key).is_some() && !(turn && key == "target") {
                    spec[key] = body[key].clone();
                }
            }
            // These are refused beside the buttons, not in the transcript.
            if self.answered(&spec)? {
                return Ok(());
            }
            let done = self.run(&spec)?;
            self.tell(&for_the_table(&done));
            return Ok(());
        }
        let family = self.family();
        let mut spec = json!({"type": kind});
        if self.gm {
            spec = body.clone();
            spec["type"] = json!(kind);
            spec["actor"] = json!(self.seat);
        } else {
            let fields: &[&str] = match kind.as_str() {
                "check" => &["ability", "difficulty", "purpose", "dc", "invokes"],
                "attack" => &["target"],
                "extinguish" | "relight" => &["item"],
                "challenge" => &["warrant"],
                "retrieve" | "seal" | "pass" => &[],
                _ => return no("this move is unavailable to a guest"),
            };
            for key in fields {
                if let Some(value) = body.get(*key) {
                    spec[*key] = value.clone();
                }
            }
            if kind == "check" {
                if text(&spec["ability"]).is_empty() || !spec["ability"].is_string() {
                    return no("a check needs an ability");
                }
                spec = self.guest_check(&family, &spec);
            }
            if kind == "attack" {
                let target = raw_text(&spec["target"]);
                if self
                    .table
                    .find(&target)
                    .is_none_or(|foe| foe["kind"] != "enemy")
                {
                    return no("choose a hostile target");
                }
            }
            if kind == "challenge" && !spec["warrant"].is_string() {
                return no("choose a warrant");
            }
            spec["actor"] = json!(self.seat);
        }
        if kind == "check" && family == "fate" {
            let purpose = raw_text(&spec["purpose"]).to_lowercase();
            if whole(&spec["invokes"]) <= 0 && purpose.starts_with("invoke") {
                spec["invokes"] = json!(1);
            }
            let paid = truthy(&self.table.check_spec()["costs"]);
            if whole(&spec["invokes"]) > 0 && !paid {
                return Err(No::from(Refusal {
                    reason: "a save from before costs were pinned is not on this host yet".into(),
                    told: String::new(),
                    missing: true,
                }));
            }
        }
        let easy = ["ember", "d20", "fifth", "osr", "tiny"];
        if kind == "check"
            && easy.contains(&family.as_str())
            && spec["dc"].is_null()
            && !truthy(&spec["difficulty"])
        {
            spec["difficulty"] = json!("medium");
            spec["dc"] = json!(self.medium());
        }
        if self.answered(&spec)? {
            return Ok(());
        }
        let done = self.act(&spec)?;
        if done["status"] == "waiting_roll" {
            self.tell(&done);
        } else {
            self.present(&spec, &done);
        }
        Ok(())
    }

    /// The family whose words and dice the screen shows.
    fn family(&self) -> String {
        match self.table.debate() {
            Some(_) => "quorum".into(),
            None => self.table.family(),
        }
    }

    fn medium(&self) -> i64 {
        match whole(&self.table.profile["rules"]["dc_medium"]) {
            0 => 15,
            dc => dc,
        }
    }

    /// A player names the ability. How hard it is stays with the game.
    fn guest_check(&self, family: &str, asked: &Value) -> Value {
        let ability = &asked["ability"];
        match family {
            "brp" => json!({"type": "check", "ability": ability, "difficulty": "regular"}),
            "fate" => {
                let mut spec = json!({"type": "check", "ability": ability, "dc": 0});
                let purpose = raw_text(&asked["purpose"]);
                if ["create", "overcome", "attack", "defend", "invoke"].contains(&purpose.as_str())
                {
                    spec["purpose"] = json!(purpose);
                }
                if purpose == "invoke" {
                    spec["invokes"] = json!(1);
                }
                spec
            }
            _ => json!({"type": "check", "ability": ability, "dc": self.medium()}),
        }
    }

    // -- what the table then sees ---------------------------------------------

    fn present(&mut self, spec: &Value, result: &Value) {
        let kind = first(spec, &["type"], &raw_text(&result["kind"]));
        if kind == "resolve" {
            return self.struck(result);
        }
        if result["kind"] == "kernel_action" {
            return self.tell(&for_the_table(result));
        }
        self.show_dice(result);
        for (kind, slot) in [("check", "last_check"), ("attack", "last_attack")] {
            if result["kind"] == kind && truthy(&result["result"]) {
                self.memory[slot] = result["result"].clone();
            }
        }
        self.tell(result);
        // An aside that cannot be spoken here has already been told by its number.
        let _ = self.asides();
        self.notice(std::slice::from_ref(result));
    }

    /// A foe's blow has landed or missed, and the next may be on its way.
    fn struck(&mut self, result: &Value) {
        if result["status"] == "waiting_roll" {
            return self.tell(result);
        }
        self.memory["last_attack"] = result.clone();
        let next = if result["next_pending"].is_object() {
            result["next_pending"].clone()
        } else {
            self.table.data(&self.seat)["pending_attack"].clone()
        };
        let family = self.family();
        let mut coming =
            theater::incoming(&next, &family, &self.table.data(&self.seat)["pool"].clone());
        if coming.is_object() {
            coming["event_id"] = json!(event_id());
        }
        self.memory["last_incoming"] = coming;
        self.show_dice(result);
        self.tell(result);
        let _ = self.asides();
    }

    fn show_dice(&mut self, result: &Value) {
        let mut shown = theater::shown(result, &self.family());
        if shown.is_null() {
            return;
        }
        let note = first(result, &["note", "text"], "");
        if !note.is_empty() && !truthy(&shown["note"]) {
            shown["note"] = json!(note);
        }
        let sound = if truthy(&result["sfx"]) {
            &result["sfx"]
        } else {
            &shown["sfx"]
        };
        if let Some(sound) = self.effect_sound(sound) {
            shown["sfx"] = sound;
        }
        shown["event_id"] = json!(event_id());
        self.memory["last_gate"] = theater::as_gate(&shown);
        self.memory["last_theater"] = shown;
    }

    pub fn show_gate(&mut self, result: &Value) {
        if truthy(&result["gate"])
            || matches!(
                result["kind"].as_str(),
                Some("check" | "attack" | "quorum_move")
            )
        {
            self.show_dice(result);
        }
    }

    /// An authored sound effect as something the desk can play.
    fn effect_sound(&self, authored: &Value) -> Option<Value> {
        let file = text(if authored.is_object() {
            &authored["file"]
        } else {
            authored
        });
        let url = self.sound(&file);
        if url.is_empty() {
            return None;
        }
        let mut out = json!({"url": url, "file": file});
        if let Some(gain) = authored.get("gain").filter(|gain| gain.is_number()) {
            out["gain"] = gain.clone();
        }
        Some(out)
    }

    fn with_sound(&self, result: &Value) -> Value {
        let mut out = result.clone();
        if truthy(&result["sfx"]) {
            match self.effect_sound(&result["sfx"]) {
                Some(sound) => out["sfx"] = sound,
                None => drop_key(&mut out, "sfx"),
            }
        }
        out
    }

    /// The scene's own words for what just happened, as the narrator's line.
    pub fn speak(&mut self, result: &Value) -> Play<()> {
        let page = if result["kind"] == "read" {
            either(text(&result["text"]), text(&result["note"]))
        } else {
            String::new()
        };
        let named = first(result, &["name", "item"], "");
        let told = if page.is_empty() {
            line(result).trim().to_string()
        } else {
            let name = either(named.trim().to_string(), "the page");
            format!("You read {name}.\n\n{page}")
        };
        let ink = matches!(result["kind"].as_str(), Some("read" | "clock"));
        let mut row = json!({"role": "gm"});
        if ink {
            if speech::labelled(&told, &ids(&self.around["people"])) {
                return missing("a page with someone's lines in it");
            }
            row["text"] = json!(told);
        } else {
            if speech::quotes(&told) {
                return missing("speech in a scene's own words");
            }
            row["text"] = json!(speech::prose(&told));
            row["bubbles"] = json!([]);
        }
        row["meta"] = self.with_sound(result);
        if !page.is_empty() {
            row["text"] = json!(speech::without_page(&raw_text(&row["text"]), &page));
            row["page"] = json!(page);
            row["page_name"] = json!(either(named.trim().to_string(), "Document"));
        }
        let shown = raw_text(&row["text"]);
        if shown.trim().is_empty() && page.is_empty() {
            return Ok(());
        }
        let who = self.seat.clone();
        self.table
            .places_mentioned(&who, &format!("{shown} {page}"));
        self.say(row);
        Ok(())
    }

    /// What a person here answered.
    pub fn spoken(&mut self, result: &Value) {
        let told = line(result);
        if truthy(&result["perform"]) || text(&result["text"]).is_empty() {
            // The answer is the GM's to give. The last line keeps what it was about.
            let last = self.memory["transcript"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .rev()
                .find(|row| row["role"] == "gm" || row["role"] == "npc");
            if let Some(row) = last {
                if !truthy(&row["meta"]) {
                    row["meta"] = result.clone();
                }
            }
            return;
        }
        if told.is_empty() {
            return;
        }
        let quoted = told.contains('"') || told.contains('“');
        let who = if result["gate"].is_object() && !quoted {
            String::new()
        } else {
            text(&result["who"])
        };
        let mut row = json!({
            "role": if who.is_empty() { "gm" } else { "npc" }, "text": told, "meta": result,
        });
        if !who.is_empty() {
            row["who"] = json!(who);
        }
        self.say(row);
    }

    /// Losses, wins and aims that came of an action without being its answer.
    fn asides(&mut self) -> Play<()> {
        let asides = rows(&self.memory["unshown"]).to_vec();
        self.memory["unshown"] = json!([]);
        for mut row in asides {
            row["_shown"] = json!(true);
            if row["kind"] == "omen" {
                self.memory["last_omen"] = omen(&row);
                self.speak(&row)?;
            } else {
                self.tell(&row);
            }
        }
        Ok(())
    }

    /// Remember what a reply put in front of the player, so it can be named.
    fn notice(&mut self, results: &[Value]) {
        self.notice_said(results, "");
    }

    pub fn notice_said(&mut self, results: &[Value], told: &str) {
        let mut seen: Vec<String> = Vec::new();
        let mut said = vec![told.to_string()];
        for result in results {
            said.extend([
                raw_text(&result["note"]),
                raw_text(&result["text"]),
                line(result),
            ]);
            if result["kind"] == "examine" {
                seen.push(raw_text(&result["feature"]));
            }
            seen.extend(ids(&result["found"]));
            if result["kind"] == "take" {
                seen.push(raw_text(&result["item"]));
            }
        }
        seen.retain(|id| !id.is_empty());
        let who = self.seat.clone();
        self.table.remember(&who, &seen);
        self.table.note_mentions(&who, &said.join(" "));
    }

    pub fn item_name(&self, item: &Value) -> String {
        let id = raw_text(item);
        match self.table.object(&id) {
            Some(object) => raw_text(&object["name"]),
            None => either(id, "an item"),
        }
    }
}

/// The screen's place for a weapon someone wears and may be asked for. Games
/// without a dice pool have no such scene.
fn no_blade() -> Value {
    let route = |ability: &str| json!({"ability": ability, "dc": 12, "cost": {}});
    let mut force = route("Finesse");
    force["needs_refusal"] = json!(false);
    json!({
        "present": false, "on_belt": false, "force_reason": null, "mentioned": true,
        "needs_mention": false, "mention_topic": "", "closed": false, "reason": null,
        "ask": false, "force": false, "refused": false, "ask_route": route("Insight"),
        "force_route": force,
    })
}

fn ends_in_a_roll(kind: &str, done: &Play<Value>) -> bool {
    done.is_ok() && matches!(kind, "check" | "system_check")
}

fn settled(mut done: Value) -> Value {
    if let Some(done) = done.as_object_mut() {
        done.insert("ok".into(), json!(true));
    }
    done
}

fn event_id() -> String {
    new_id("e").trim_start_matches("e_").to_string()
}

fn waiting(pending: &Value) -> Value {
    let mut shown = json!({
        "ok": true, "kind": pending["route"], "status": "waiting_roll",
        "outcome": {"id": "waiting", "label": "Waiting for the roll"},
        "decision": pending["decision"],
    });
    let command = &pending["spec"]["command_id"];
    if truthy(command) {
        shown["id"] = command.clone();
    }
    shown
}

/// A result without what only the acting seat may read.
pub(crate) fn for_the_table(result: &Value) -> Value {
    let mut out = result.clone();
    for private in ["balances", "tracks", "hands", "own"] {
        drop_key(&mut out, private);
    }
    out
}

fn omen(row: &Value) -> Value {
    let word = |key: &str, other: &str| first(row, &[key], other);
    let dice = if truthy(&row["dice"]) {
        row["dice"].clone()
    } else if row["d20"].is_null() {
        json!([])
    } else {
        json!([row["d20"]])
    };
    json!({
        "kind": "omen", "die": word("die", "red"), "die_label": word("die_label", "Red Die"),
        "d20": row["d20"], "dice": dice, "name": word("name", ""), "table": word("table", ""),
        "line": first(row, &["line", "effect"], ""), "tier": word("tier", ""),
        "does": word("does", ""),
    })
}

/// A short tag for the cast card, never the whole background.
fn written_concept(data: &Value) -> String {
    let concept = text(&data["concept"]);
    if !concept.is_empty() {
        return concept;
    }
    let background = text(&data["background"]);
    ["occupation", "class", "playbook"]
        .iter()
        .map(|key| text(&data[*key]))
        .find(|said| !said.is_empty() && *said != background)
        .unwrap_or_default()
}

fn party_row(pc: &Value) -> Value {
    let data = &pc["data"];
    json!({
        "id": pc["id"], "name": pc["name"], "open": true, "filled": false,
        "hp": data["hp"], "max_hp": data["max_hp"],
        "conditions": rows(&data["conditions"]),
        "portrait": super::view::portrait(&data["portrait"]),
    })
}

fn party_sheet(pc: &Value) -> Value {
    let data = &pc["data"];
    let mut out = party_row(pc);
    for key in ["open", "filled"] {
        drop_key(&mut out, key);
    }
    for key in [
        "ac",
        "sanity",
        "max_sanity",
        "fate_points",
        "stress",
        "physical_stress",
        "mental_stress",
        "attention",
        "refresh_attention",
    ] {
        out[key] = data[key].clone();
    }
    for key in ["role", "look", "background"] {
        out[key] = json!(raw_text(&data[key]));
    }
    out["aspects"] = json!(rows(&data["aspects"]));
    out["skills"] = json!(fields(&data["skills"]));
    out
}
