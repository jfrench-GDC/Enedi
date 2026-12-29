//! Play for games whose table argues over a shared frame: each seat makes one
//! move a round, and the frame program that the campaign pinned decides it.

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::table::{refuse, Play, Table};
use super::value::*;
use crate::frame;

/// Where a campaign keeps the frame, the ledger and the round.
const STATE: &str = "__quorum__";
const ATTENTION: i64 = 3;
const TICKS: i64 = 6;
const OPACITY: i64 = 4;

/// What a move may say for itself.
const INPUTS: &[&str] = &[
    "text",
    "warrant",
    "warrant_id",
    "id",
    "replace",
    "cites",
    "gap",
    "strike",
    "drop",
];

const ROLES: &[(&str, &str)] = &[
    ("composer", "Composer"),
    ("critic", "Critic"),
    ("scout", "Scout"),
];

/// The moves of the shipped game, and what each does.
const SHIPPED: &[(&str, &str)] = &[
    ("propose", "insert_warrant"),
    ("challenge", "open_challenge"),
    ("cite", "add_cites"),
    ("revise", "amend_warrant"),
    ("retrieve", "reveal_fact"),
    ("seal", "seal_frame"),
    ("pass", "wait"),
];

/// A move of the shipped game, asked for at a table that may not have one.
pub(crate) fn is_move(kind: &str) -> bool {
    SHIPPED.iter().any(|(name, _)| *name == kind)
}

/// The name a player reads for a role.
pub(crate) fn role_label(role: &Value) -> String {
    let role = text(role);
    let known = ROLES
        .iter()
        .find(|(id, _)| *id == role.to_lowercase())
        .map(|(_, label)| (*label).to_string());
    known.unwrap_or(role)
}

/// The numbers a pinned frame starts from, with what the scenario sets itself.
fn opening(set: &Value, program: &Value, ledger: Vec<Value>) -> Value {
    let number = |key: &str, unset: i64| match whole(&set[key]) {
        0 => unset,
        own => own,
    };
    let pinned = whole(&program["drift_gte"]);
    let drift = if truthy(&program["scenario_drift"]) {
        number("max_drift", pinned)
    } else {
        pinned
    };
    let cache: Vec<Value> = rows(&set["cache"]).iter().filter_map(fact).collect();
    json!({
        "ticks": number("ticks", TICKS).max(0), "max_drift": drift.max(1),
        "opacity": number("opacity", OPACITY).max(1), "drift": 0, "frame": [],
        "ledger": ledger, "cache": cache, "seals": {}, "challenges": [],
        "acted_this_pulse": [], "pulse": 1, "locked": false, "failed": false, "fail_reason": "",
    })
}

/// One citable fact, from a line or a row.
fn fact(written: &Value) -> Option<Value> {
    let said = text(if written.is_string() {
        written
    } else {
        &written["text"]
    });
    if said.is_empty() {
        return None;
    }
    let made = format!("{:x}", Sha256::digest(said.as_bytes()))[..10].to_string();
    Some(json!({
        "id": either(text(&written["id"]), made), "text": said,
        "source": either(text(&written["source"]), "seed"),
    }))
}

/// Lay out the debate of a new campaign: every seat's role and attention, and
/// the ledger that starts with what the whole party knows.
pub(super) fn lay_out(campaign: &mut Value, document: &Value, program: &Value) -> Play<()> {
    let start = raw_text(&document["starting_location"]);
    let exits = ids(&campaign["entities"][start.as_str()]["data"]["exits"]);
    let mut seats = Vec::new();
    let Some(entities) = campaign["entities"].as_object_mut() else {
        return Ok(());
    };
    if entities.contains_key(STATE) {
        return refuse(format!("{STATE} is reserved for the Quorum protocol"));
    }
    for (id, entity) in entities.iter_mut().filter(|(_, row)| row["kind"] == "pc") {
        let member = rows(&document["party"])
            .iter()
            .find(|row| either(raw_text(&row["id"]), either(raw_text(&row["name"]), "pc")) == *id)
            .unwrap_or(&Value::Null);
        seats.push(id.clone());
        let data = &mut entity["data"];
        let role = text(&data["role"]).to_lowercase();
        let known = ROLES.iter().find(|(name, _)| *name == role);
        data["role"] = json!(known.map_or(ROLES[0].0, |(name, _)| name));
        let own = |key: &str, unset: i64| match &member[key] {
            Value::Null => unset,
            set => whole(set),
        };
        let attention = own("attention", ATTENTION);
        data["attention"] = json!(attention);
        data["refresh_attention"] = json!(own("refresh_attention", attention));
        for (key, unset) in [("hp", json!(1)), ("max_hp", data["hp"].clone())] {
            if !truthy(&data[key]) {
                data[key] = if truthy(&unset) { unset } else { json!(1) };
            }
        }
        let mut places = ids(&data["known_places"]);
        places.retain(|place| !place.trim().is_empty());
        for exit in &exits {
            if !exit.trim().is_empty() && !has(&places, exit.trim()) {
                places.push(exit.trim().to_string());
            }
        }
        data["known_places"] = json!(places);
    }
    let ledger = rows(&campaign["facts"])
        .iter()
        .filter(|row| {
            let known = ids(&row["known_by"]);
            row["kind"] == "world"
                && (known.is_empty() || seats.iter().all(|seat| has(&known, seat)))
        })
        .filter_map(|row| fact(&json!({"id": row["id"], "text": row["text"]})))
        .collect();
    let data = opening(&document["quorum"], program, ledger);
    campaign["entities"][STATE] =
        json!({"id": STATE, "kind": "meta", "name": "Quorum", "data": data});
    Ok(())
}

/// How many of something, in words.
fn count(rows: usize, one: &str) -> String {
    let many = if rows == 1 { "" } else { "s" };
    format!("{rows} {one}{many}")
}

impl Table {
    /// The frame program this campaign argues under, if it does.
    pub fn debate(&self) -> Option<&Value> {
        let program = &self.check_spec()["frame"];
        program.is_object().then_some(program)
    }

    /// Every move of this debate, by the name it is played under and what it does.
    pub fn debate_moves(&self) -> Vec<(String, String)> {
        let moves = self.debate().map(|program| rows(&program["moves"]));
        let moves = moves.unwrap_or_default().iter();
        moves
            .map(|row| (raw_text(&row["id"]), raw_text(&row["op"])))
            .collect()
    }

    pub fn debates_with(&self, kind: &str) -> bool {
        self.debate_moves().iter().any(|(id, _)| id == kind)
    }

    pub fn debate_state(&self) -> &Value {
        if self.debate().is_none() {
            return &Value::Null;
        }
        match self.by_id(STATE) {
            Some(meta) if meta["kind"] == "meta" => &meta["data"],
            _ => &Value::Null,
        }
    }

    fn debate_snapshot(&self) -> Play<Value> {
        if !self.debate_state().is_object() {
            return refuse("Quorum state is missing — start a Quorum scenario");
        }
        let party: Map<String, Value> = self
            .of_kind("pc")
            .map(|pc| {
                (
                    raw_text(&pc["id"]),
                    json!({"name": pc["name"], "sheet": pc["data"]}),
                )
            })
            .collect();
        Ok(json!({"program": self.debate(), "state": self.debate_state(), "party": party}))
    }

    /// The order a batch of actions is played in, by where each stood.
    pub fn debate_order(&self, actions: &[Value]) -> Vec<Value> {
        let moves: Vec<&Value> = actions.iter().map(|spec| &spec["type"]).collect();
        let asked = json!({"type": "order", "program": self.debate(), "moves": moves});
        let order = frame::project(&asked.to_string())
            .ok()
            .and_then(|answer| serde_json::from_str::<Value>(&answer).ok());
        match order {
            Some(order) if self.debate().is_some() => rows(&order["order"])
                .iter()
                .filter_map(|at| actions.get(whole(at) as usize).cloned())
                .collect(),
            _ => actions.to_vec(),
        }
    }

    /// The frame, the ledger and each move the seat could make now.
    pub fn debate_view(&self, seat: &str) -> Play<Value> {
        if self.debate().is_none() {
            return Ok(Value::Null);
        }
        if self.debate_state().is_null() {
            return Ok(json!({}));
        }
        let mut asked = self.debate_snapshot()?;
        asked["type"] = json!("inspect");
        asked["actor"] = json!(seat);
        let mut view: Value = frame::project(&asked.to_string())
            .and_then(|answer| serde_json::from_str(&answer).map_err(|err| err.to_string()))
            .or_else(refuse)?;
        let (warrants, facts) = (rows(&view["frame"]), rows(&view["ledger"]));
        let warranted: Vec<String> = warrants
            .iter()
            .map(|row| either(text(&row["text"]), text(&row["id"])))
            .filter(|line| !line.is_empty())
            .collect();
        let told: Vec<String> = facts
            .iter()
            .map(|row| match (text(&row["id"]), text(&row["text"])) {
                (id, said) if id.is_empty() || said.is_empty() => either(said, id),
                (id, said) => format!("{id}: {said}"),
            })
            .filter(|line| !line.is_empty())
            .collect();
        view["desk"] = json!({
            "frame_label": "Frame", "ledger_label": "Ledger",
            "play_rail": "Frame", "pack_rail": "Ledger",
            "frame_count": warrants.len(), "ledger_count": facts.len(),
            "frame_summary": format!("Frame: {}", count(warrants.len(), "warrant")),
            "ledger_summary": format!("Ledger: {}", count(facts.len(), "fact")),
            "frame_lines": warranted, "ledger_lines": told,
            "visible": !(warrants.is_empty() && facts.is_empty()),
        });
        Ok(view)
    }

    /// Make one move. The frame program says what it costs and what comes of it.
    pub fn debate_move(&mut self, actor: &str, kind: &str, spec: &Value) -> Play<Value> {
        let who = self.resolve(actor)?;
        let mut before = self.debate_snapshot()?;
        before["check"] = self.check_spec().clone();
        let inputs: Map<String, Value> = INPUTS
            .iter()
            .filter_map(|key| Some(((*key).to_string(), spec.get(*key)?.clone())))
            .collect();
        let mut command = json!({"actor": who, "move": kind, "inputs": inputs});
        let mut faces: Vec<i64> = Vec::new();
        let mut report = Value::Null;
        for _ in 0..101 {
            report = frame::apply(&before, &command).or_else(refuse)?;
            if report["status"] != "waiting_roll" {
                break;
            }
            faces.extend(self.dice.draw(&report["draws"]));
            command["faces"] = json!(faces);
        }
        if report["status"] == "waiting_roll" {
            return refuse("Frame move exceeded its draw budget");
        }
        self.campaign["entities"][STATE]["data"] = report["state"].clone();
        for (member, changes) in fields(&report["sheets"]) {
            for (key, value) in fields(&changes) {
                self.data_mut(&member)[key] = value;
            }
        }
        if !report["campaign_status"].is_null() {
            self.debate_ends(&report["campaign_status"]);
        }
        let mut result = report["result"].clone();
        let moves = self.debate_moves();
        let op = moves.iter().find(|(id, _)| id == kind).map(|(_, op)| op);
        let role = if truthy(&result["role"]) {
            result["role"].clone()
        } else {
            self.data(&who)["role"].clone()
        };
        for (key, value) in [
            ("actor_name", json!(self.name(&who))),
            ("op", json!(op)),
            ("role_label", json!(role_label(&role))),
        ] {
            if result.get(key).is_none() {
                result[key] = value;
            }
        }
        self.event("quorum_move", result.clone());
        self.results.push(result.clone());
        self.relate_speech();
        Ok(result)
    }

    /// The debate is won or lost, and every aim still open goes with it.
    fn debate_ends(&mut self, status: &Value) {
        self.campaign["status"] = status.clone();
        let state = self.debate_state();
        let steady = whole(&state["drift"]) < whole(&state["max_drift"]);
        for (name, aim) in fields(&self.campaign["objectives"]) {
            if !matches!(
                aim["status"].as_str().unwrap_or_default(),
                "" | "open" | "in_progress"
            ) {
                continue;
            }
            let met = status == "won" && (steady || !name.to_lowercase().contains("drift"));
            let status = if met { "complete" } else { "failed" };
            self.objective(&json!({"name": name, "status": status}));
        }
    }

    // -- the graph ------------------------------------------------------------

    fn node(&mut self, id: &str, kind: &str, name: String, data: Value) {
        self.campaign["entities"][id] = json!({"id": id, "kind": kind, "name": name, "data": data});
    }

    /// Set out the frame, the ledger, the seals and every move so far as nodes.
    /// What comes back is the round that is being played.
    pub(super) fn relate_debate(&mut self) -> Option<String> {
        let state = self.debate_state().clone();
        if !state.is_object() {
            return None;
        }
        for row in rows(&state["ledger"]) {
            let id = text(&row["id"]);
            if id.is_empty() {
                continue;
            }
            let node = format!("qledger:{id}");
            let data = json!({"text": raw_text(&row["text"]), "source": raw_text(&row["source"]),
                              "ledger_id": id});
            self.node(&node, "ledger_fact", id, data);
            self.link(STATE, &node, "ledger_of");
        }
        let round = whole(&state["pulse"]).max(1);
        let digest = frame::digest(rows(&state["frame"]));
        let sum = format!("qdigest:{digest}");
        self.node(
            &sum,
            "frame_digest",
            digest.clone(),
            json!({"digest": digest, "pulse": round}),
        );
        self.link(STATE, &sum, "frame_of");
        let seals = fields(&state["seals"]);
        let sealed: Vec<&String> = seals
            .iter()
            .filter(|(_, own)| **own == digest.as_str())
            .map(|(seat, _)| seat)
            .collect();
        for row in rows(&state["frame"]) {
            let id = text(&row["id"]);
            if id.is_empty() {
                continue;
            }
            let node = format!("qwarrant:{id}");
            let said = raw_text(&row["text"]);
            let author = text(&row["author"]);
            let name = either(said.clone(), &id).chars().take(80).collect();
            let data = json!({
                "warrant_id": id, "text": said, "cites": rows(&row["cites"]),
                "gap": truthy(&row["gap"]), "author": raw_text(&row["author"]), "sealed_by": sealed,
            });
            self.node(&node, "warrant", name, data);
            self.link(STATE, &node, "on_frame");
            self.link(&node, &sum, "on_frame");
            for cite in rows(&row["cites"]) {
                let cite = text(cite);
                if !cite.is_empty() {
                    self.link(&node, &format!("qledger:{cite}"), "cites");
                }
            }
            self.link(&author, &node, "knows");
        }
        for (seat, own) in &seals {
            let own = text(own);
            if !own.is_empty() {
                self.link(seat, &format!("qdigest:{own}"), "sealed");
            }
        }
        let node = format!("qpulse:{round}");
        let data = json!({
            "pulse": round, "ticks": whole(&state["ticks"]), "drift": whole(&state["drift"]),
            "locked": truthy(&state["locked"]), "failed": truthy(&state["failed"]),
        });
        self.node(&node, "quorum_pulse", format!("Pulse {round}"), data);
        self.link(STATE, &node, "pulse_of");
        self.relate_moves();
        Some(node)
    }

    fn relate_moves(&mut self) {
        let made: Vec<Value> = rows(&self.campaign["event_log"])
            .iter()
            .filter(|event| event["type"] == "quorum_move")
            .cloned()
            .collect();
        for event in made {
            let id = text(&event["id"]);
            if id.is_empty() {
                continue;
            }
            let told = &event["payload"];
            let (kind, actor) = (text(&told["move"]), text(&told["actor"]));
            let round = match whole(&told["in_pulse"]) {
                0 => whole(&told["pulse"]),
                round => round,
            };
            let node = format!("qev:{id}");
            let name = if kind.is_empty() {
                "quorum_move".to_string()
            } else {
                format!("quorum_move:{kind}")
            };
            let data = json!({
                "event_id": id, "type": "quorum_move", "move": kind, "actor": actor,
                "pulse": (round != 0).then_some(round), "ts": raw_text(&event["ts"]),
                "source": "engine",
            });
            self.node(&node, "event", name, data);
            self.link(&actor, &node, "acted");
            if round != 0 {
                self.link(&node, &format!("qpulse:{round}"), "in_pulse");
            }
            for target in named_by(told) {
                self.link(&node, &target, "targets");
            }
        }
    }

    /// What a seat knows of the debate: the whole ledger, and the warrants it
    /// wrote or sealed.
    pub(super) fn argued(&self, person: &str) -> Vec<String> {
        self.entities()
            .filter(|row| {
                let data = &row["data"];
                row["kind"] == "ledger_fact"
                    || (row["kind"] == "warrant"
                        && (data["author"] == person || has(&ids(&data["sealed_by"]), person)))
            })
            .map(|row| raw_text(&row["id"]))
            .collect()
    }
}

/// The warrants and ledger facts that a move touched.
fn named_by(told: &Value) -> Vec<String> {
    let warrant = |id: &Value| format!("qwarrant:{}", text(id));
    let mut out = Vec::new();
    if told["warrant"].is_object() {
        out.push(warrant(&told["warrant"]["id"]));
    }
    let cites = |cites: &Value| -> Vec<String> {
        rows(cites)
            .iter()
            .map(|cite| format!("qledger:{}", text(cite)))
            .collect()
    };
    out.extend(cites(&told["warrant"]["cites"]));
    out.push(warrant(if text(&told["warrant_id"]).is_empty() {
        &told["challenge"]["warrant"]
    } else {
        &told["warrant_id"]
    }));
    out.extend(cites(&told["cites"]));
    out.push(format!("qledger:{}", text(&told["fact"]["id"])));
    out.retain(|id| !id.ends_with(':'));
    out
}

/// The line the table reads for one move.
pub(crate) fn line(result: &Value) -> String {
    let word = |value: &Value, unset: &str| either(text(value), unset);
    let raw = |value: &Value, unset: &str| {
        if truthy(value) {
            super::lines::printed(value)
        } else {
            unset.to_string()
        }
    };
    let kind = text(&result["move"]).to_lowercase();
    let op = move_op(result, &kind);
    let actor = text(&result["actor"]);
    let mut who = match text(&result["actor_name"]) {
        name if !name.is_empty() => name,
        _ if actor.is_empty() || actor == "pc" => "A player".into(),
        _ => actor,
    };
    let role = either(text(&result["role_label"]), role_label(&result["role"]));
    if !role.is_empty() && role != who {
        who = format!("{who} ({role})");
    }
    let listed = |value: &Value| {
        let bits: Vec<String> = rows(value).iter().map(super::lines::printed).collect();
        bits.join(", ")
    };
    let mut bits = vec![match op.as_str() {
        "insert_warrant" => {
            let warrant = &result["warrant"];
            let cites = if !rows(&warrant["cites"]).is_empty() {
                listed(&warrant["cites"])
            } else if truthy(&warrant["gap"]) {
                "honest Gap".into()
            } else {
                "no cites".into()
            };
            let verb = if kind == "propose" {
                "proposes"
            } else {
                "writes a warrant"
            };
            format!(
                "{who} {verb}: {} [{cites}].",
                word(&warrant["text"], "a warrant")
            )
        }
        "open_challenge" => format!(
            "{who} challenges warrant {}.",
            raw(&result["challenge"]["warrant"], "?")
        ),
        "add_cites" => format!(
            "{who} cites {} onto {}.",
            either(listed(&result["cites"]), "Ledger facts"),
            raw(&result["warrant_id"], "a warrant")
        ),
        "amend_warrant" if truthy(&result["struck"]) => format!(
            "{who} strikes warrant {} from the Frame.",
            raw(&result["warrant_id"], "?")
        ),
        "amend_warrant" => format!("{who} revises warrant {}.", raw(&result["warrant_id"], "?")),
        "reveal_fact" if truthy(&result["check"]["success"]) && truthy(&result["fact"]) => {
            format!(
                "{who} retrieves into the Ledger: {} — {}.",
                raw(&result["fact"]["id"], "?"),
                raw(&result["fact"]["text"], "a fact")
            )
        }
        "reveal_fact" => format!("{who} retrieves — cache undisturbed."),
        "seal_frame" => format!(
            "{who} Seals digest {} ({} on the Frame).",
            raw(&result["digest"], "?"),
            count(fields(&result["seals"]).len(), "Seal")
        ),
        "wait" => format!("{who} passes this Pulse."),
        _ => format!("{who} takes a Frame move."),
    }];
    let given = |key: &str, unset: &str| match result.get(key) {
        None => unset.to_string(),
        Some(value) => super::lines::printed(value),
    };
    if truthy(&result["attention_spent"]) {
        bits.push(format!(
            "Attention −{} (now {}).",
            given("attention_spent", ""),
            given("attention", "None")
        ));
    }
    if !rows(&result["struck"]).is_empty() && kind != "revise" {
        bits.push(format!("Struck unanswered: {}.", listed(&result["struck"])));
    }
    if truthy(&result["pulse_closed"]) {
        bits.push(format!(
            "Pulse closes — ticks {}, drift {}.",
            given("ticks", "?"),
            given("drift", "?")
        ));
    }
    if truthy(&result["locked"]) {
        bits.push(format!(
            "Frame locked on digest {}.",
            raw(&result["digest"], "?")
        ));
    }
    if truthy(&result["failed"]) {
        bits.push(raw(&result["fail_reason"], "The cell fails."));
    }
    bits.join(" ").trim().to_string()
}

/// What a move did, for a result from before moves said so themselves.
fn move_op(result: &Value, kind: &str) -> String {
    let shipped = SHIPPED.iter().find(|(name, _)| *name == kind);
    let guess = if truthy(&result["warrant"]) {
        "insert_warrant"
    } else {
        ""
    };
    either(text(&result["op"]), shipped.map_or(guess, |(_, op)| *op))
}

/// How the desk shows a move. A roll comes with its die, from `die`.
pub(crate) fn shown(result: &Value, die: impl Fn(&Value) -> Value) -> Value {
    let printed = super::lines::printed;
    let kind = raw_text(&result["move"]);
    let op = move_op(result, &kind);
    let mut notes = Vec::new();
    if truthy(&result["attention_spent"]) {
        notes.push(format!(
            "Attention -{}",
            printed(&result["attention_spent"])
        ));
    }
    if !result["attention"].is_null() {
        notes.push(format!("now {}", printed(&result["attention"])));
    }
    if truthy(&result["digest"]) {
        notes.push(format!("digest {}", printed(&result["digest"])));
    }
    if truthy(&result["pulse_closed"]) {
        notes.push("Pulse closed".into());
    }
    let mut note = notes.join("; ");
    let said = |row: &Value| either(raw_text(&row["text"]), raw_text(&row["id"]));
    let check = &result["check"];
    if op == "reveal_fact" && check.is_object() && truthy(check) {
        let mut out = die(check);
        if !result["opacity"].is_null() {
            out["target"] = result["opacity"].clone();
        }
        if truthy(&result["fact"]) {
            let fact = either(said(&result["fact"]), "fact retrieved");
            note = if note.is_empty() {
                fact
            } else {
                format!("{note}; {fact}")
            };
        } else if truthy(&result["note"]) {
            note = raw_text(&result["note"]);
        }
        for (key, value) in [
            ("action", "Retrieve"),
            ("ability", "Retrieve"),
            ("note", &note),
        ] {
            out[key] = json!(value);
        }
        return out;
    }
    let landed = match op.as_str() {
        "insert_warrant" if truthy(&result["warrant"]) => {
            format!("Warrant posted: {}", said(&result["warrant"]))
        }
        "open_challenge" if truthy(&result["challenge"]) => {
            format!("Challenge on {}", printed(&result["challenge"]["warrant"]))
        }
        "add_cites" => format!("Cited {}", ids(&result["cites"]).join(", ")),
        "seal_frame" => format!("Sealed digest {}", raw_text(&result["digest"]))
            .trim()
            .to_string(),
        "wait" => "Holding the Pulse.".into(),
        "reveal_fact" if truthy(&result["fact"]) => {
            format!("Retrieved: {}", said(&result["fact"]))
        }
        "amend_warrant" => "Warrant revised.".into(),
        _ => "The Frame move resolves.".into(),
    };
    let failed = op == "reveal_fact" && check.is_object();
    let action = capitalised(&kind.to_lowercase());
    json!({
        "family": "quorum", "mode": "protocol", "action": either(action, "Protocol"),
        "outcome": if failed { "fail" } else { "success" },
        "natural": null, "total": null, "target": null, "dice": [],
        "bands": {"success": landed, "fail": "The move did not land."},
        "ladder": {}, "grades": {}, "note": either(note, raw_text(&result["note"])),
        "move": kind, "attention_spent": result["attention_spent"],
        "attention": result["attention"], "digest": result["digest"], "drift": result["drift"],
        "ticks": result["ticks"], "sfx": result["sfx"],
    })
}
