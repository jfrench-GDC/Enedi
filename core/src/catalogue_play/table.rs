//! One saved catalogue campaign: who and what is in it, and what is written
//! down when something happens.

use std::collections::HashSet;

use serde_json::{json, Map, Value};

use super::dice::Dice;
use super::light::{self, Tables};
use super::value::*;

/// A refused action. `reason` is logged and `told` is what the player reads.
#[derive(Clone, Debug, PartialEq)]
pub struct Refusal {
    pub reason: String,
    pub told: String,
    /// Play this part of the host does not have yet. Nothing is refused by a rule.
    pub missing: bool,
}

pub(crate) type Play<T> = Result<T, Refusal>;

pub(crate) fn refuse<T>(reason: impl Into<String>) -> Play<T> {
    let reason = reason.into();
    let mut told = capitalised(reason.trim());
    if told.is_empty() {
        told = "That can't be done right now.".into();
    } else if !sentence_end(&told) {
        told.push('.');
    }
    Err(Refusal {
        reason,
        told,
        missing: false,
    })
}

pub(crate) fn missing<T>(what: &str) -> Play<T> {
    Err(Refusal {
        reason: format!("{what} is not on this host yet"),
        told: String::new(),
        missing: true,
    })
}

const SPEECH_AND_PROTOCOL: &[&str] = &[
    "ledger_fact",
    "warrant",
    "frame_digest",
    "quorum_pulse",
    "event",
    "utterance",
];

pub(crate) struct Table {
    pub campaign: Value,
    pub profile: Value,
    pub light: Tables,
    pub dice: Dice,
    /// What this action did, in order.
    pub results: Vec<Value>,
    /// How many rolls the save held before this request.
    pub rolled_before: usize,
    /// The kind of sheet this ruleset plays with, and its ready-made characters.
    pub cast: Value,
}

impl Table {
    pub fn new(campaign: Value, profile: Value) -> Self {
        Self {
            dice: Dice::of(&campaign),
            rolled_before: rows(&campaign["roll_log"]).len(),
            campaign,
            light: Tables::of(&profile),
            profile,
            results: Vec::new(),
            cast: Value::Null,
        }
    }

    /// Save where the dice stream has got to.
    pub fn keep_dice(&mut self) {
        if self.dice.moved {
            self.campaign["roller_state"] = self.dice.saved();
        }
    }

    pub fn entities(&self) -> impl Iterator<Item = &Value> {
        self.campaign["entities"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(_, entity)| entity)
    }

    pub fn of_kind<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Value> {
        self.entities().filter(move |entity| entity["kind"] == kind)
    }

    pub fn ids_of(&self, kind: &str) -> Vec<String> {
        self.of_kind(kind)
            .map(|entity| raw_text(&entity["id"]))
            .collect()
    }

    pub fn by_id(&self, id: &str) -> Option<&Value> {
        self.campaign["entities"].get(id)
    }

    /// An entity by id, or by its name in any case.
    pub fn find(&self, wanted: &str) -> Option<&Value> {
        self.by_id(wanted).or_else(|| {
            let name = wanted.to_lowercase();
            self.entities().find(|entity| {
                entity["kind"] != "feature" && raw_text(&entity["name"]).to_lowercase() == name
            })
        })
    }

    pub fn resolve(&self, wanted: &str) -> Play<String> {
        match self.find(wanted) {
            Some(entity) => Ok(raw_text(&entity["id"])),
            None => refuse(format!("No such entity: {}", quoted(wanted))),
        }
    }

    pub fn data(&self, id: &str) -> &Value {
        &self.campaign["entities"][id]["data"]
    }

    pub fn data_mut(&mut self, id: &str) -> &mut Value {
        let entity = &mut self.campaign["entities"][id];
        object_at(entity, "data")
    }

    pub fn name(&self, id: &str) -> String {
        raw_text(&self.campaign["entities"][id]["name"])
    }

    pub fn here(&self) -> String {
        raw_text(&self.campaign["current_location"])
    }

    pub fn first_pc(&self) -> Option<String> {
        self.of_kind("pc")
            .next()
            .map(|entity| raw_text(&entity["id"]))
    }

    pub fn alive(entity: &Value) -> bool {
        let data = &entity["data"];
        !ids(&data["conditions"]).iter().any(|row| row == "dead")
            && (data["hp"].is_null() || whole(&data["hp"]) > 0)
    }

    pub fn require_alive(&self, id: &str) -> Play<()> {
        let Some(entity) = self.by_id(id) else {
            return refuse(format!("No such entity: {}", quoted(id)));
        };
        if Self::alive(entity) {
            return Ok(());
        }
        let dead = has(&ids(&entity["data"]["conditions"]), "dead");
        refuse(match (id == "pc", dead) {
            (true, true) => "You are dead".into(),
            (true, false) => "You are down and cannot act".into(),
            (false, true) => format!("{} is dead", quoted(id)),
            (false, false) => format!("{} is down and cannot act", quoted(id)),
        })
    }

    // -- the record ---------------------------------------------------------

    pub fn event(&mut self, kind: &str, payload: Value) {
        let row = json!({
            "id": new_id("ev"), "campaign_id": self.campaign["id"], "ts": now(),
            "type": kind, "payload": payload,
        });
        self.push("event_log", row);
        self.settle();
    }

    pub fn fact(&mut self, kind: &str, text: &str, known_by: &[&str]) {
        let id = new_id("f");
        let row = json!({"id": id, "kind": kind, "text": text, "known_by": known_by});
        self.push("facts", row);
        self.event(
            "fact",
            json!({"id": id, "kind": kind, "text": text, "known_by": known_by}),
        );
    }

    pub fn push(&mut self, list: &str, row: Value) {
        let slot = &mut self.campaign[list];
        if !slot.is_array() {
            *slot = json!([]);
        }
        if let Some(rows) = slot.as_array_mut() {
            rows.push(row);
        }
    }

    /// Record an action under its own name and hand its result back.
    pub fn done(&mut self, kind: &str, payload: Value) -> Value {
        self.event(kind, payload.clone());
        let out = tagged(kind, payload);
        self.results.push(out.clone());
        self.settle();
        out
    }

    // -- who can reach what -------------------------------------------------

    fn linked(&self, src: &str, dst: &str, relation: &str) -> bool {
        rows(&self.campaign["edges"])
            .iter()
            .any(|edge| edge["src"] == src && edge["dst"] == dst && edge["relation"] == relation)
    }

    pub fn link(&mut self, src: &str, dst: &str, relation: &str) {
        if !src.is_empty() && !dst.is_empty() && !self.linked(src, dst, relation) {
            self.push(
                "edges",
                json!({"src": src, "dst": dst, "relation": relation, "data": {}}),
            );
        }
    }

    /// Bring the graph up to date with what everyone has perceived so far.
    pub fn settle(&mut self) {
        let people: Vec<String> = self
            .entities()
            .filter(|entity| entity["kind"] == "pc" || entity["kind"] == "npc")
            .map(|entity| raw_text(&entity["id"]))
            .collect();
        let mut known: HashSet<(String, String)> = rows(&self.campaign["edges"])
            .iter()
            .filter(|edge| edge["relation"] == "knows")
            .map(|edge| (raw_text(&edge["src"]), raw_text(&edge["dst"])))
            .collect();
        for person in people {
            for id in self.perceived(&person) {
                if !id.is_empty() && known.insert((person.clone(), id.clone())) {
                    self.push(
                        "edges",
                        json!({"src": person, "dst": id, "relation": "knows", "data": {}}),
                    );
                }
            }
        }
    }

    /// Speech nodes are rebuilt from the saved lines every time.
    pub fn clear_speech(&mut self) {
        let stale: Vec<String> = self
            .entities()
            .filter(|entity| {
                SPEECH_AND_PROTOCOL.contains(&entity["kind"].as_str().unwrap_or_default())
            })
            .map(|entity| raw_text(&entity["id"]))
            .collect();
        if !stale.is_empty() {
            if let Some(entities) = self.campaign["entities"].as_object_mut() {
                entities.retain(|id, _| !has(&stale, id));
            }
        }
        const REBUILT: &[&str] = &[
            "cites",
            "on_frame",
            "sealed",
            "ledger_of",
            "frame_of",
            "pulse_of",
            "in_pulse",
            "acted",
            "targets",
            "said",
            "grounds",
        ];
        if let Some(edges) = self.campaign["edges"].as_array_mut() {
            edges.retain(|edge| {
                !REBUILT.contains(&edge["relation"].as_str().unwrap_or_default())
                    && !has(&stale, edge["src"].as_str().unwrap_or_default())
                    && !has(&stale, edge["dst"].as_str().unwrap_or_default())
            });
        }
    }

    /// What someone knows of, in the order they are asked about it.
    fn perceived(&self, person: &str) -> Vec<String> {
        let mut reached: Vec<String> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| has(&ids(&fact["known_by"]), person))
            .map(|fact| raw_text(&fact["id"]))
            .collect();
        let kind = raw_text(&self.campaign["entities"][person]["kind"]);
        if kind == "npc" {
            let place = raw_text(&self.data(person)["location"]);
            if place.is_empty() || place == "gone" {
                return reached;
            }
            for edge in rows(&self.campaign["edges"]) {
                if edge["src"] != place.as_str() || edge["relation"] != "has_feature" {
                    continue;
                }
                let feature = raw_text(&edge["dst"]);
                if self
                    .by_id(&feature)
                    .is_some_and(|entity| !truthy(&entity["data"]["hidden"]))
                {
                    reached.push(feature);
                }
            }
            if self.here() == place {
                for witness in self.of_kind("pc") {
                    let scene = &witness["data"]["scenes"][place.as_str()];
                    reached.extend(seen_in(scene, &place));
                }
            }
        } else if kind == "pc" {
            let place = self.here();
            let data = self.data(person);
            reached.extend(seen_in(&data["scenes"][place.as_str()], &place));
            reached.extend(ids(&data["known_places"]));
            for item in rows(&data["inventory"]) {
                reached.push(raw_text(if item.is_string() { item } else { &item["id"] }));
            }
            reached.extend(self.argued(person));
        }
        reached
    }

    /// Where an object is, after it moved.
    pub fn relink_object(&mut self, id: &str) {
        if let Some(edges) = self.campaign["edges"].as_array_mut() {
            edges.retain(|edge| {
                let placed = matches!(
                    edge["relation"].as_str(),
                    Some("located_at" | "sealed_in" | "placed_on")
                );
                !((edge["src"] == id && placed)
                    || (edge["dst"] == id && edge["relation"] == "holds"))
            });
        }
        let data = self.data(id).clone();
        let at = raw_text(&data["at"]);
        if !at.is_empty() {
            self.link(id, &at, "located_at");
            let feature = raw_text(&data["feature"]);
            if !feature.is_empty() {
                let relation = if truthy(&data["tucked"]) {
                    "sealed_in"
                } else {
                    "placed_on"
                };
                self.link(id, &format!("{at}#{feature}"), relation);
            }
        }
        let holder = raw_text(&data["held_by"]);
        self.link(&holder, id, "holds");
    }

    // -- things ---------------------------------------------------------------

    /// An object in the world by id or name.
    pub fn object(&self, wanted: &str) -> Option<&Value> {
        let key = wanted.trim().to_lowercase();
        if key.is_empty() {
            return None;
        }
        self.of_kind("object").find(|entity| {
            raw_text(&entity["id"]).to_lowercase() == key
                || raw_text(&entity["name"]).to_lowercase() == key
        })
    }

    /// The card someone carries, by id or name.
    pub fn carried<'a>(&'a self, who: &str, item: &str) -> Option<&'a Value> {
        let wanted = item.to_lowercase();
        rows(&self.data(who)["inventory"]).iter().find(|card| {
            if card.is_object() {
                raw_text(&card["id"]).to_lowercase() == wanted
                    || raw_text(&card["name"]).to_lowercase() == wanted
            } else {
                raw_text(card).to_lowercase() == wanted
            }
        })
    }

    pub fn hands(&self, who: &str) -> Vec<String> {
        ids(&self.data(who)["hands"])
            .into_iter()
            .filter(|id| !id.is_empty())
            .collect()
    }

    pub fn objects_here(&self) -> impl Iterator<Item = &Value> {
        self.of_kind("object")
            .filter(|entity| entity["data"]["at"] == self.campaign["current_location"])
    }

    pub fn features_at(&self, place: &str) -> Vec<Value> {
        rows(&self.data(place)["features"])
            .iter()
            .filter(|row| row.is_object() && !self.sailed(place, row))
            .cloned()
            .collect()
    }

    pub fn foes_here(&self) -> Vec<&Value> {
        let here = self.here();
        if here.is_empty() {
            return Vec::new();
        }
        self.foes_at(&here)
    }

    pub fn foes_at(&self, place: &str) -> Vec<&Value> {
        self.of_kind("enemy")
            .filter(|foe| foe["data"]["location"] == place && Self::alive(foe))
            .collect()
    }

    /// The foes sharing the actor's own place.
    pub fn foes_near(&self, actor: &str) -> Vec<&Value> {
        let place = either(raw_text(&self.data(actor)["location"]), self.here());
        self.foes_at(&place)
    }

    // -- what an actor has made out of the place ------------------------------

    /// The actor's knowledge of the place they stand in. Reading it writes nothing.
    pub fn scene(&self, who: &str) -> &Value {
        &self.data(who)["scenes"][self.here().as_str()]
    }

    pub fn scene_mut(&mut self, who: &str) -> &mut Value {
        let here = self.here();
        let scene = object_at(object_at(self.data_mut(who), "scenes"), &here);
        if scene.get("revealed").is_none() {
            scene["revealed"] = json!([]);
        }
        if scene.get("threat").is_none() {
            scene["threat"] = json!(false);
        }
        scene
    }

    /// Every light in reach, burning or not.
    pub fn light_sources(&self, who: &str) -> Vec<Value> {
        let mut out = Vec::new();
        let mut add = |id: &str, name: &str, data: &Value, held: bool| {
            let light = whole(&data["light"]);
            if light > 0 {
                out.push(json!({
                    "id": id, "name": if name.is_empty() { id } else { name },
                    "light": light, "held": held, "lit": data["lit"] != json!(false),
                }));
            }
        };
        for item in self.hands(who) {
            if let Some(entity) = self.by_id(&item).or_else(|| self.object(&item)) {
                add(
                    &raw_text(&entity["id"]),
                    &raw_text(&entity["name"]),
                    &entity["data"],
                    true,
                );
            }
        }
        let scene = self.scene(who);
        let revealed = ids(&scene["revealed"]);
        for object in self.objects_here() {
            let id = raw_text(&object["id"]);
            if truthy(&object["data"]["tucked"]) && !has(&revealed, &id) {
                continue;
            }
            add(&id, &raw_text(&object["name"]), &object["data"], false);
        }
        let seen = ids(&scene["features"]);
        for feature in self.features_at(&self.here()) {
            let id = raw_text(&feature["id"]);
            if id.is_empty() || has(&seen, &id) {
                add(&id, &raw_text(&feature["name"]), &feature, false);
            }
        }
        out
    }

    pub fn weather(&self, place: &str) -> Vec<String> {
        light::weather_of(self.data(place))
    }

    pub fn environment(&self, place: &str) -> String {
        text(&self.data(place)["environment"]).to_lowercase()
    }
}

fn seen_in(scene: &Value, place: &str) -> Vec<String> {
    ids(&scene["features"])
        .iter()
        .map(|feature| format!("{place}#{feature}"))
        .chain(ids(&scene["revealed"]))
        .collect()
}

pub(crate) fn tagged(kind: &str, payload: Value) -> Value {
    let mut out = Map::new();
    out.insert("kind".into(), json!(kind));
    out.extend(fields(&payload));
    Value::Object(out)
}

pub(crate) fn new_id(prefix: &str) -> String {
    let mut bytes = [0u8; 6];
    let _ = getrandom::getrandom(&mut bytes);
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{prefix}_{hex}")
}

pub(crate) fn now() -> String {
    crate::store::stamp()
}
