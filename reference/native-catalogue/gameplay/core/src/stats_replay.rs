//! Rebuild a pinned playthrough and walk its action log.
//!
//! Live dice, a missing pin, and an empty log are refused. The host applies
//! each logged command on a fresh table. Rust owns the verdict.

use crate::catalogues::{self, ProcedureFamily};
use crate::replay;
use crate::store::Store;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

/// Replay one saved campaign. `kit` fills template rows on the pinned document.
/// `profile` supplies the omen table and climate rules the walk may need.
pub fn replay_playthrough(
    store: &Store,
    campaign_id: &str,
    kit: &Value,
    profile: &Value,
) -> Result<Value, String> {
    let meta = store.load_metadata(campaign_id)?;
    let deterministic = meta
        .get("deterministic")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let seed = meta.get("seed").and_then(Value::as_i64);
    if !deterministic || seed.is_none() {
        return Ok(json!({
            "ok": false,
            "reason": "non_deterministic",
            "message": "Live dice — not deterministically replayable",
        }));
    }
    let revision = meta
        .get("scenario_revision")
        .and_then(Value::as_str)
        .unwrap_or("");
    let pin = if revision.is_empty() {
        None
    } else {
        store.load_scenario_version(revision)?
    };
    let Some(pin) = pin else {
        return Ok(json!({
            "ok": false,
            "reason": "missing_version",
            "message": "Pinned scenario version is missing",
        }));
    };
    let actions = store.load_action_log(campaign_id)?;
    if actions.is_empty() {
        return Ok(json!({
            "ok": false,
            "reason": "empty_action_log",
            "message": "No action log to replay",
        }));
    }
    let document = pin.get("document").cloned().unwrap_or(Value::Null);
    let filled = crate::board::fill_kit_templates(&document, kit);
    let runtime = meta.get("runtime").cloned().unwrap_or(Value::Null);
    let finished = store.load_snapshot(campaign_id)?;
    let seated = runtime.get("kind").and_then(Value::as_str) == Some("procedures")
        || finished
            .get("procedure_state")
            .and_then(Value::as_object)
            .is_some_and(|state| !state.is_empty());
    if seated {
        return crate::stats_seated::replay_seated(
            &filled,
            seed.unwrap_or(0),
            &runtime,
            &finished,
            &actions,
        );
    }
    let mut world = World::open(&filled, seed.unwrap_or(0), &runtime, &meta, profile)?;
    let mut steps = Vec::new();
    for entry in &actions {
        let spec = entry.get("spec").cloned().unwrap_or(json!({}));
        let expect_ok = entry.get("ok").and_then(Value::as_bool).unwrap_or(true);
        let mut error = None;
        let mut unexpected = false;
        match world.apply(&spec) {
            Ok(()) => unexpected = !expect_ok,
            Err(reason) => {
                if expect_ok {
                    error = Some(reason);
                }
            }
        }
        steps.push(json!({
            "seq": entry.get("seq").cloned().unwrap_or(Value::Null),
            "spec": spec,
            "expect_ok": expect_ok,
            "error": error,
            "succeeded_unexpectedly": unexpected,
            "seated": false,
            "actual": Value::Null,
            "recorded": entry.get("state").cloned().unwrap_or(Value::Null),
        }));
    }
    let close = json!({
        "divergences": [],
        "final_location": world.location,
        "expected_location": finished.get("current_location").cloned().unwrap_or(Value::Null),
        "status": world.status,
        "seated": false,
        "actual": Value::Null,
        "recorded": Value::Null,
    });
    let verdict = replay::traverse(&Value::Array(steps).to_string(), &close.to_string())?;
    serde_json::from_str(&verdict).map_err(|err| err.to_string())
}

#[derive(Clone)]
pub(crate) struct Entity {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) name: String,
    pub(crate) data: Map<String, Value>,
}

pub(crate) struct World {
    pub(crate) location: String,
    pub(crate) status: String,
    notice_open: bool,
    once_per_round: bool,
    pub(crate) entities: BTreeMap<String, Entity>,
    enemy_order: Vec<String>,
    rng: PyRandom,
    profile: Value,
}

impl World {
    pub(crate) fn open(
        document: &Value,
        seed: i64,
        runtime: &Value,
        meta: &Value,
        profile: &Value,
    ) -> Result<Self, String> {
        let mut entities = BTreeMap::new();
        for row in rows(document, "npcs") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
            let mut data = row.as_object().cloned().unwrap_or_default();
            data.remove("id");
            data.remove("name");
            entities.insert(
                id.clone(),
                Entity {
                    id,
                    kind: "npc".into(),
                    name: text(row.get("name")),
                    data,
                },
            );
        }
        for row in rows(document, "items") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
            let mut data = row.as_object().cloned().unwrap_or_default();
            data.remove("id");
            data.remove("name");
            entities.insert(
                id.clone(),
                Entity {
                    id,
                    kind: "object".into(),
                    name: text(row.get("name")),
                    data,
                },
            );
        }
        for row in rows(document, "locations") {
            let id = row_id(row);
            if id.is_empty() {
                continue;
            }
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
                "features".into(),
                row.get("features").cloned().unwrap_or(json!([])),
            );
            data.insert(
                "exit_locks".into(),
                row.get("exit_locks").cloned().unwrap_or(json!({})),
            );
            data.insert(
                "environment".into(),
                row.get("environment").cloned().unwrap_or(json!("")),
            );
            data.insert(
                "weather".into(),
                row.get("weather").cloned().unwrap_or(json!([])),
            );
            data.insert(
                "draws".into(),
                row.get("draws").cloned().unwrap_or(json!("")),
            );
            data.insert(
                "clock".into(),
                row.get("clock").cloned().unwrap_or(json!([])),
            );
            entities.insert(
                id.clone(),
                Entity {
                    id,
                    kind: "location".into(),
                    name: text(row.get("name")),
                    data,
                },
            );
        }
        apply_case_variant(document, seed, &mut entities);
        let start = text(document.get("starting_location"));
        for row in rows(document, "party") {
            let id = {
                let named = text(row.get("id"));
                if named.is_empty() {
                    let fallback = text(row.get("name"));
                    if fallback.is_empty() {
                        "pc".into()
                    } else {
                        fallback
                    }
                } else {
                    named
                }
            };
            let mut inventory = Vec::new();
            if let Some(refs) = row.get("inventory").and_then(Value::as_array) {
                for item_ref in refs {
                    let key = text(Some(item_ref));
                    if let Some(item) = find_object(&entities, &key) {
                        inventory.push(json!({
                            "id": item.id,
                            "name": item.name,
                            "kind": item.data.get("kind").cloned().unwrap_or(Value::Null),
                            "effect": item.data.get("effect").cloned().unwrap_or(Value::Null),
                            "abilities": item.data.get("abilities").cloned().unwrap_or(json!([])),
                        }));
                    }
                }
            }
            let mut data = Map::new();
            data.insert("inventory".into(), Value::Array(inventory));
            data.insert("pool".into(), json!({}));
            data.insert("hp".into(), row.get("hp").cloned().unwrap_or(json!(10)));
            data.insert(
                "sanity".into(),
                row.get("sanity").cloned().unwrap_or(json!(0)),
            );
            data.insert(
                "max_sanity".into(),
                row.get("max_sanity")
                    .cloned()
                    .or_else(|| row.get("sanity").cloned())
                    .unwrap_or(json!(0)),
            );
            data.insert("scenes".into(), json!({}));
            data.insert("known_places".into(), json!([start.clone()]));
            data.insert("round_token".into(), json!(0));
            data.insert("hands".into(), json!([]));
            entities.insert(
                id.clone(),
                Entity {
                    id,
                    kind: "pc".into(),
                    name: {
                        let named = text(row.get("name"));
                        if named.is_empty() {
                            "PC".into()
                        } else {
                            named
                        }
                    },
                    data,
                },
            );
        }
        let mut enemy_order = Vec::new();
        for enc in rows(document, "encounters") {
            let enc_id = text(enc.get("id"));
            let loc = text(enc.get("location"));
            for enemy in enc
                .get("enemies")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let id = {
                    let named = text(enemy.get("id"));
                    if named.is_empty() {
                        format!("enemy-{}", text(enemy.get("name")))
                    } else {
                        named
                    }
                };
                let mut data = enemy.as_object().cloned().unwrap_or_default();
                data.insert("location".into(), json!(loc));
                data.insert("encounter".into(), json!(enc_id));
                data.insert("hp".into(), enemy.get("hp").cloned().unwrap_or(json!(1)));
                data.insert(
                    "max_hp".into(),
                    enemy
                        .get("max_hp")
                        .cloned()
                        .or_else(|| enemy.get("hp").cloned())
                        .unwrap_or(json!(1)),
                );
                enemy_order.push(id.clone());
                entities.insert(
                    id.clone(),
                    Entity {
                        id,
                        kind: "enemy".into(),
                        name: {
                            let named = text(enemy.get("name"));
                            if named.is_empty() {
                                "enemy".into()
                            } else {
                                named
                            }
                        },
                        data,
                    },
                );
            }
        }
        let family = family_of(runtime, meta, document);
        let mut world = Self {
            location: start,
            status: "active".into(),
            notice_open: family == ProcedureFamily::Dice,
            once_per_round: family == ProcedureFamily::Dice,
            entities,
            enemy_order,
            rng: PyRandom::seed(seed),
            profile: profile.clone(),
        };
        let start = world.location.clone();
        if !start.is_empty() {
            let pcs: Vec<String> = world
                .entities
                .values()
                .filter(|entity| entity.kind == "pc")
                .map(|entity| entity.id.clone())
                .collect();
            for pc in pcs {
                world.reveal_adjacent(&pc, &start);
            }
        }
        Ok(world)
    }

    pub(crate) fn apply(&mut self, spec: &Value) -> Result<(), String> {
        let kind = text(spec.get("type"));
        let actor = {
            let named = text(spec.get("actor"));
            if named.is_empty() {
                "pc".into()
            } else {
                named
            }
        };
        match kind.as_str() {
            "examine" => self.examine(&actor, &text(spec.get("feature"))),
            "take" => self.take(&actor, &text(spec.get("item"))),
            "move" => self.set_location(&text(spec.get("location"))),
            "glance" => self.glance(&actor),
            "look" => self.look(&actor),
            "react" => self.react(&actor, &text(spec.get("reaction"))),
            "resolve" => self.resolve(&actor),
            other => Err(format!("Unknown action {other}")),
        }
    }

    pub(crate) fn roll_die(&mut self, sides: i64) -> i64 {
        self.rng.randint(1, sides.max(1))
    }

    pub(crate) fn pc_id(&self) -> Option<String> {
        self.entities
            .values()
            .find(|entity| entity.kind == "pc")
            .map(|entity| entity.id.clone())
    }

    pub(crate) fn pc_alive(&self, actor: &str) -> bool {
        self.require_alive(actor).is_ok()
    }

    pub(crate) fn scene_value(&self, actor: &str, key: &str) -> Value {
        self.scene(actor)
            .and_then(|scene| scene.get(key))
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub(crate) fn known_places(&self, actor: &str) -> Vec<String> {
        self.entities
            .get(actor)
            .and_then(|entity| entity.data.get("known_places"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .filter(|row| !row.is_empty())
            .collect()
    }

    pub(crate) fn held_ids(&self, actor: &str) -> Vec<String> {
        let mut held = Vec::new();
        if let Some(entity) = self.entities.get(actor) {
            for key in ["inventory", "hands"] {
                for row in entity
                    .data
                    .get(key)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    let id = if row.is_object() {
                        text(row.get("id"))
                    } else {
                        text(Some(row))
                    };
                    if !id.is_empty() && !held.iter().any(|seen| seen == &id) {
                        held.push(id);
                    }
                }
            }
        }
        held
    }

    pub(crate) fn pending_attack(&self, actor: &str) -> bool {
        self.entities
            .get(actor)
            .and_then(|entity| entity.data.get("pending_attack"))
            .is_some_and(|value| !value.is_null() && value != &json!(false))
    }

    pub(crate) fn reaction_ids(&self, actor: &str) -> Vec<String> {
        let rows = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("reactions"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut ids: Vec<String> = rows
            .iter()
            .map(|row| {
                if row.is_object() {
                    text(row.get("id"))
                } else {
                    text(Some(row))
                }
            })
            .filter(|id| !id.is_empty())
            .collect();
        if ids.is_empty() {
            ids = vec!["block".into(), "dodge".into(), "cover".into()];
        }
        ids
    }

    pub(crate) fn objects_here(&self) -> Vec<Entity> {
        self.entities
            .values()
            .filter(|entity| entity.kind == "object")
            .filter(|entity| {
                let at = text(entity.data.get("at"));
                at.is_empty() || at == self.location
            })
            .cloned()
            .collect()
    }

    pub(crate) fn location_exits(&self) -> Vec<String> {
        self.entities
            .get(&self.location)
            .and_then(|entity| entity.data.get("exits"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .filter(|id| !id.is_empty())
            .collect()
    }

    pub(crate) fn exit_blocked(&self, dest_id: &str, actor: Option<&str>) -> bool {
        self.exit_lock_blocks(dest_id, actor).is_some() || !self.entities.contains_key(dest_id)
    }

    pub(crate) fn foes_block(&self, actor: &str) -> bool {
        self.foes_block_exit(actor)
    }

    pub(crate) fn campaign_entities(&self) -> Value {
        let mut map = Map::new();
        for entity in self.entities.values() {
            map.insert(
                entity.id.clone(),
                json!({
                    "id": entity.id,
                    "kind": entity.kind,
                    "name": entity.name,
                    "data": entity.data,
                }),
            );
        }
        Value::Object(map)
    }

    fn examine(&mut self, actor: &str, feature: &str) -> Result<(), String> {
        self.require_alive(actor)?;
        let key = feature.trim().to_lowercase();
        let places = self.features_here();
        let matched = places.into_iter().find(|row| {
            let fid = text(row.get("id")).to_lowercase();
            let name = text(row.get("name")).to_lowercase();
            let words = row
                .get("words")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|word| text(Some(word)).to_lowercase());
            !key.is_empty()
                && (key == fid || key == name || words.into_iter().any(|word| word == key))
        });
        let Some(matched) = matched else {
            return Err("there is no such place".into());
        };
        let feature_id = text(matched.get("id"));
        let seen = self.scene_list(actor, "features");
        if !seen.iter().any(|id| id == &feature_id) {
            return Err("you have not made that out".into());
        }
        let examined = self.scene_list(actor, "examined");
        let opened = examined.iter().any(|id| id == &feature_id);
        let blocked_by = text(matched.get("blocked_by"));
        if !opened && !blocked_by.is_empty() && self.blocker_still_on(actor, &matched) {
            let block_name = self
                .entities
                .get(&blocked_by)
                .map(|entity| entity.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or(blocked_by);
            return Err(format!("you need to take the {block_name} first"));
        }
        let need_item = text(matched.get("requires_item"));
        if !opened && !need_item.is_empty() && !self.has_item(actor, &need_item) {
            let tool_name = self
                .world_item(&need_item)
                .map(|item| item.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or(need_item);
            let place_name = {
                let named = text(matched.get("name"));
                if named.is_empty() {
                    "it".into()
                } else {
                    named
                }
            };
            return Err(format!("you need {tool_name} to open the {place_name}"));
        }
        let check = matched.get("check").filter(|value| value.is_object());
        let cost = matched.get("cost").and_then(Value::as_object);
        if !opened && (check.is_some() || cost.is_some_and(|map| !map.is_empty())) {
            if let Some(cost) = cost {
                if !self.can_afford(actor, cost) {
                    return Err("those dice are not ready".into());
                }
            }
            // A sealed place that still needs a roll stays shut on this walk
            // unless the recorded action already opened it. Builtin Stats logs
            // that open such a place also record the later take.
            return Ok(());
        }
        if !opened {
            self.push_scene(actor, "examined", &feature_id);
            let tucked: Vec<String> = self
                .here_objects()
                .into_iter()
                .filter(|item| {
                    text(item.data.get("feature")) == feature_id && truthy(item.data.get("tucked"))
                })
                .map(|item| item.id.clone())
                .collect();
            for item_id in tucked {
                self.push_scene(actor, "revealed", &item_id);
            }
        }
        Ok(())
    }

    fn take(&mut self, actor: &str, item: &str) -> Result<(), String> {
        self.require_phase(actor, "take")?;
        if self.find_held(actor, item) {
            return Err(not_here(item));
        }
        let world = self.world_item(item).cloned();
        let Some(world) = world else {
            return Err(not_here(item));
        };
        let holder = text(world.data.get("held_by"));
        if !holder.is_empty() && holder != actor && holder != "pc" {
            let who = self
                .entities
                .get(&holder)
                .map(|entity| entity.name.clone())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| "someone".into());
            return Err(format!("{} is on {who}'s belt", world.name));
        }
        if text(world.data.get("at")) != self.location {
            return Err(not_here(item));
        }
        if truthy(world.data.get("improvised")) {
            return Err(format!(
                "{} is not something you can pocket; use it now",
                python_repr(&world.name)
            ));
        }
        let noticed = self.scene_list(actor, "revealed");
        let needs_notice = truthy(world.data.get("tucked")) || self.notice_open;
        if needs_notice && !noticed.iter().any(|id| id == &world.id) {
            return Err(not_here(item));
        }
        let card = json!({
            "id": world.id,
            "name": world.name,
            "kind": world.data.get("kind").cloned().unwrap_or(Value::Null),
            "effect": world.data.get("effect").cloned().unwrap_or(Value::Null),
            "abilities": world.data.get("abilities").cloned().unwrap_or(json!([])),
        });
        if let Some(pc) = self.entities.get_mut(actor) {
            let mut inventory = pc
                .data
                .get("inventory")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            inventory.push(card);
            pc.data.insert("inventory".into(), Value::Array(inventory));
        }
        if let Some(object) = self.entities.get_mut(&world.id) {
            object.data.insert("at".into(), Value::Null);
            object.data.insert("held_by".into(), json!(actor));
        }
        Ok(())
    }

    fn glance(&mut self, actor: &str) -> Result<(), String> {
        self.require_alive(actor)?;
        self.reveal_open_objects(actor);
        Ok(())
    }

    fn look(&mut self, actor: &str) -> Result<(), String> {
        self.require_alive(actor)?;
        if self.notice_open {
            let pool = self
                .entities
                .get(actor)
                .and_then(|entity| entity.data.get("pool"))
                .and_then(Value::as_object);
            let ready =
                pool.is_some_and(|map| map.values().any(|value| value.as_i64().unwrap_or(0) > 0));
            if !ready {
                return Err("those dice are not ready".into());
            }
        }
        self.reveal_open_objects(actor);
        Ok(())
    }

    fn react(&mut self, actor: &str, reaction: &str) -> Result<(), String> {
        self.require_alive(actor)?;
        if !self.pending_attack(actor) {
            return Err("You have no incoming attack".into());
        }
        if reaction.trim().is_empty() {
            return Err("no reaction".into());
        }
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.data.remove("pending_attack");
        }
        Ok(())
    }

    fn resolve(&mut self, actor: &str) -> Result<(), String> {
        self.require_alive(actor)?;
        if !self.pending_attack(actor) {
            return Err("You have no incoming attack".into());
        }
        if let Some(entity) = self.entities.get_mut(actor) {
            entity.data.remove("pending_attack");
        }
        Ok(())
    }

    fn set_location(&mut self, location: &str) -> Result<(), String> {
        let Some(dest) = self.location_entity(location) else {
            return Err(format!(
                "there is no place called {}",
                python_repr(location)
            ));
        };
        let dest_id = dest.id.clone();
        let dest_name = dest.name.clone();
        if dest_id == self.location {
            return Ok(());
        }
        let pc_id = self
            .entities
            .values()
            .find(|entity| entity.kind == "pc")
            .map(|entity| entity.id.clone());
        if let Some(pc_id) = pc_id.as_deref() {
            if self
                .entities
                .get(pc_id)
                .and_then(|entity| entity.data.get("pending_attack"))
                .is_some_and(|value| !value.is_null() && value != &json!(false))
            {
                return Err("a blow is still coming; resolve it before you move".into());
            }
            if self.foes_block_exit(pc_id) {
                return Err(
                    "a foe has seen you; you cannot leave while they still stand here".into(),
                );
            }
            if self.once_per_round {
                let moved = self
                    .entities
                    .get(pc_id)
                    .and_then(|entity| entity.data.get("moved_round"))
                    .and_then(Value::as_i64);
                let token = self
                    .entities
                    .get(pc_id)
                    .and_then(|entity| entity.data.get("round_token"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                if moved == Some(token) {
                    return Err("you already moved this round".into());
                }
            }
        }
        if !self.location.is_empty() {
            let exits = self
                .entities
                .get(&self.location)
                .and_then(|entity| entity.data.get("exits"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let exit_ids: Vec<String> = exits.iter().map(|row| text(Some(row))).collect();
            if !exit_ids.iter().any(|id| id == &dest_id) {
                if exit_ids.is_empty() {
                    return Err("there is no way out of here".into());
                }
                let names = exit_ids
                    .iter()
                    .filter_map(|id| self.entities.get(id).map(|entity| entity.name.clone()))
                    .collect::<Vec<_>>()
                    .join(", ");
                return Err(format!(
                    "you cannot reach {dest_name} from here; the ways out are {names}"
                ));
            }
            if let Some(reason) = self.exit_lock_blocks(&dest_id, pc_id.as_deref()) {
                return Err(reason);
            }
        }
        self.location = dest_id.clone();
        if let Some(pc_id) = pc_id {
            self.learn_place(&pc_id, &dest_id);
            self.reveal_adjacent(&pc_id, &dest_id);
            self.lit_entry_heal(&pc_id, &dest_id);
            self.wake_encounter_here(&pc_id);
            if self.once_per_round {
                self.advance_round(&pc_id);
                if let Some(pc) = self.entities.get_mut(&pc_id) {
                    let token = pc
                        .data
                        .get("round_token")
                        .and_then(Value::as_i64)
                        .unwrap_or(0);
                    pc.data.insert("moved_round".into(), json!(token));
                }
            }
        }
        Ok(())
    }

    fn require_phase(&self, actor: &str, verb: &str) -> Result<(), String> {
        if verb != "take" {
            return Ok(());
        }
        let foes = self.combat_foes(actor);
        if foes.is_empty() {
            return Ok(());
        }
        let names: Vec<String> = foes
            .iter()
            .map(|name| {
                if name.to_lowercase().starts_with("the ") {
                    name.clone()
                } else {
                    format!("the {name}")
                }
            })
            .collect();
        let who = if names.len() == 1 {
            format!("{} is on you", names[0])
        } else {
            format!(
                "{} and {} are on you",
                names[..names.len() - 1].join(", "),
                names[names.len() - 1]
            )
        };
        Err(format!("Not while {who}"))
    }

    fn combat_foes(&self, actor: &str) -> Vec<String> {
        if let Some(pending) = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("pending_attack"))
            .filter(|value| value.is_object())
        {
            let name = text(pending.get("attacker_name"));
            return vec![if name.is_empty() {
                "a foe".into()
            } else {
                name
            }];
        }
        let threat = self
            .scene(actor)
            .and_then(|scene| scene.get("threat"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !threat {
            return Vec::new();
        }
        self.entities
            .values()
            .filter(|entity| {
                entity.kind == "enemy"
                    && text(entity.data.get("location")) == self.location
                    && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
            })
            .map(|entity| entity.name.clone())
            .collect()
    }

    fn lit_entry_heal(&mut self, actor: &str, loc_id: &str) {
        let status = self
            .entities
            .get(loc_id)
            .map(|entity| text(entity.data.get("environment")).to_lowercase())
            .unwrap_or_default();
        if status != "lit" {
            return;
        }
        self.apply_sanity(actor, 1);
    }

    fn wake_encounter_here(&mut self, actor: &str) {
        let waiting = self.entities.values().any(|entity| {
            entity.kind == "enemy"
                && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
                && text(entity.data.get("location")) == self.location
                && !text(entity.data.get("encounter")).is_empty()
        });
        if !waiting {
            return;
        }
        let threat = self
            .scene(actor)
            .and_then(|scene| scene.get("threat"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if threat {
            return;
        }
        self.raise_threat(actor);
    }

    fn raise_threat(&mut self, actor: &str) {
        self.set_scene_value(actor, "threat", json!(true));
    }

    fn advance_round(&mut self, actor: &str) {
        if let Some(pc) = self.entities.get_mut(actor) {
            let token = pc
                .data
                .get("round_token")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + 1;
            pc.data.insert("round_token".into(), json!(token));
        }
        self.tick_environment(actor);
    }

    fn tick_environment(&mut self, actor: &str) {
        let token = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("round_token"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let paid = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("env_round"))
            .and_then(Value::as_i64);
        if paid == Some(token) {
            return;
        }
        if let Some(pc) = self.entities.get_mut(actor) {
            pc.data.insert("env_round".into(), json!(token));
        }
        let drain = self.environment_drain(actor);
        if drain != 0 {
            self.apply_sanity(actor, drain);
        }
    }

    fn environment_drain(&self, actor: &str) -> i64 {
        let place = self.entities.get(&self.location);
        let status = place
            .map(|entity| text(entity.data.get("environment")))
            .unwrap_or_default();
        let weather: Vec<String> = place
            .and_then(|entity| entity.data.get("weather"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .filter(|row| !row.is_empty())
            .collect();
        let sources = self.light_sources(actor);
        let world = self
            .profile
            .get("world")
            .cloned()
            .filter(|value| {
                value.get("climates").is_some()
                    || value.as_object().is_some_and(|map| !map.is_empty())
            })
            .unwrap_or_else(default_world);
        let rules = self.profile.get("rules").cloned().unwrap_or(json!({}));
        let (_level, drain, _tier) =
            crate::light::gm_reading(&status, &sources, &weather, &world, &rules);
        drain
    }

    fn light_sources(&self, actor: &str) -> Vec<Value> {
        let mut sources = Vec::new();
        let hands = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("hands"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        for item_id in hands {
            let id = text(Some(&item_id));
            if let Some(item) = self.entities.get(&id).or_else(|| self.world_item(&id)) {
                sources.push(json!({
                    "name": item.name,
                    "light": item.data.get("light").cloned().unwrap_or(json!(0)),
                    "held": true,
                    "lit": item.data.get("lit") != Some(&json!(false)),
                }));
            }
        }
        let revealed = self.scene_list(actor, "revealed");
        for item in self.here_objects() {
            if truthy(item.data.get("tucked")) && !revealed.iter().any(|id| id == &item.id) {
                continue;
            }
            sources.push(json!({
                "name": item.name,
                "light": item.data.get("light").cloned().unwrap_or(json!(0)),
                "held": false,
                "lit": item.data.get("lit") != Some(&json!(false)),
            }));
        }
        sources
    }

    fn apply_sanity(&mut self, actor: &str, delta: i64) {
        let Some(pc) = self.entities.get_mut(actor) else {
            return;
        };
        let old = pc.data.get("sanity").and_then(Value::as_i64).unwrap_or(0);
        let mut new = (old + delta).max(0);
        let cap = pc
            .data
            .get("max_sanity")
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if cap > 0 {
            new = new.min(cap);
        }
        if new == old {
            return;
        }
        pc.data.insert("sanity".into(), json!(new));
        if new < old && self.once_per_round {
            self.roll_sanity_omen(actor);
        }
    }

    fn roll_sanity_omen(&mut self, actor: &str) {
        let natural = self.rng.randint(1, 20);
        let does = omen_does(&self.profile, natural);
        if does == "spawn-enemy" {
            self.spawn_omen_enemy(actor);
        }
    }

    fn spawn_omen_enemy(&mut self, actor: &str) {
        let living_here = self.entities.values().any(|entity| {
            entity.kind == "enemy"
                && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
                && text(entity.data.get("location")) == self.location
        });
        let Some(src_id) = self.enemy_order.first().cloned() else {
            return;
        };
        if !living_here {
            if let Some(src) = self.entities.get_mut(&src_id) {
                src.data
                    .insert("location".into(), json!(self.location.clone()));
                let hp = src
                    .data
                    .get("max_hp")
                    .and_then(Value::as_i64)
                    .or_else(|| src.data.get("hp").and_then(Value::as_i64))
                    .unwrap_or(1);
                src.data.insert("hp".into(), json!(hp));
            }
            self.raise_threat(actor);
            return;
        }
        self.raise_threat(actor);
    }

    fn reveal_adjacent(&mut self, actor: &str, loc_id: &str) {
        let present = self.features_at(loc_id);
        let present_ids: HashSet<String> = present
            .iter()
            .map(|row| text(row.get("id")))
            .filter(|id| !id.is_empty())
            .collect();
        let mut seen: Vec<String> = self
            .scene_list(actor, "features")
            .into_iter()
            .filter(|id| present_ids.contains(id))
            .collect();
        for feature in &present {
            let fid = text(feature.get("id"));
            if !fid.is_empty()
                && !truthy(feature.get("hidden"))
                && !seen.iter().any(|id| id == &fid)
            {
                seen.push(fid);
            }
        }
        self.set_scene_list(actor, "features", seen);
        let npcs: Vec<Value> = self
            .entities
            .values()
            .filter(|entity| entity.kind == "npc" && text(entity.data.get("location")) == loc_id)
            .map(|entity| json!(entity.name))
            .collect();
        self.set_scene_value(actor, "npcs", Value::Array(npcs));
    }

    fn reveal_open_objects(&mut self, actor: &str) {
        let seen: HashSet<String> = self.scene_list(actor, "features").into_iter().collect();
        let mut revealed = self.scene_list(actor, "revealed");
        for item in self.here_objects() {
            if truthy(item.data.get("tucked")) || revealed.iter().any(|id| id == &item.id) {
                continue;
            }
            let feature = text(item.data.get("feature"));
            if !feature.is_empty() && !seen.contains(&feature) {
                continue;
            }
            revealed.push(item.id.clone());
        }
        self.set_scene_list(actor, "revealed", revealed);
        self.set_scene_value(actor, "glanced", json!(true));
    }

    fn features_here(&self) -> Vec<Value> {
        self.features_at(&self.location)
    }

    pub(crate) fn features_at(&self, loc_id: &str) -> Vec<Value> {
        self.entities
            .get(loc_id)
            .and_then(|entity| entity.data.get("features"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|row| row.is_object())
            .collect()
    }

    fn here_objects(&self) -> Vec<&Entity> {
        self.entities
            .values()
            .filter(|entity| {
                entity.kind == "object" && text(entity.data.get("at")) == self.location
            })
            .collect()
    }

    fn world_item(&self, item: &str) -> Option<&Entity> {
        find_object(&self.entities, item)
    }

    fn location_entity(&self, key: &str) -> Option<&Entity> {
        let key = key.trim();
        if key.is_empty() {
            return None;
        }
        if let Some(entity) = self.entities.get(key) {
            if entity.kind == "location" {
                return Some(entity);
            }
        }
        let low = key.to_lowercase();
        self.entities.values().find(|entity| {
            entity.kind == "location"
                && (entity.id.to_lowercase() == low || entity.name.to_lowercase() == low)
        })
    }

    fn has_item(&self, actor: &str, item: &str) -> bool {
        self.find_held(actor, item)
    }

    fn find_held(&self, actor: &str, item: &str) -> bool {
        let wanted = item.to_lowercase();
        self.entities
            .get(actor)
            .and_then(|entity| entity.data.get("inventory"))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|card| {
                text(card.get("id")).to_lowercase() == wanted
                    || text(card.get("name")).to_lowercase() == wanted
            })
    }

    fn require_alive(&self, actor: &str) -> Result<(), String> {
        let Some(entity) = self.entities.get(actor) else {
            return Err(format!("No such entity: {}", python_repr(actor)));
        };
        let hp = entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1);
        if hp <= 0 {
            return Err("You are down and cannot act".into());
        }
        Ok(())
    }

    fn blocker_still_on(&self, actor: &str, feature: &Value) -> bool {
        let blocked_by = text(feature.get("blocked_by"));
        if blocked_by.is_empty() {
            return false;
        }
        let Some(blocker) = self
            .entities
            .get(&blocked_by)
            .or_else(|| self.world_item(&blocked_by))
        else {
            return false;
        };
        if !text(blocker.data.get("held_by")).is_empty() || self.find_held(actor, &blocker.id) {
            return false;
        }
        let feat_id = text(feature.get("id"));
        let on_feature = text(blocker.data.get("feature"));
        let where_at = {
            let at = text(blocker.data.get("at"));
            if at.is_empty() {
                text(blocker.data.get("location"))
            } else {
                at
            }
        };
        if on_feature == feat_id
            && (where_at.is_empty() || where_at == self.location || where_at == feat_id)
        {
            return true;
        }
        (on_feature.is_empty() || on_feature == feat_id)
            && self.here_objects().iter().any(|item| item.id == blocker.id)
    }

    fn can_afford(&self, actor: &str, cost: &Map<String, Value>) -> bool {
        let pool = self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("pool"))
            .and_then(Value::as_object);
        for (attr, need) in cost {
            let want = need.as_i64().unwrap_or(0);
            let have = pool
                .and_then(|map| map.get(attr))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if have < want {
                return false;
            }
        }
        true
    }

    fn foes_block_exit(&self, actor: &str) -> bool {
        if self
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("pending_attack"))
            .is_some_and(|value| !value.is_null() && value != &json!(false))
        {
            return true;
        }
        let threat = self
            .scene(actor)
            .and_then(|scene| scene.get("threat"))
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if !threat {
            return false;
        }
        self.entities.values().any(|entity| {
            entity.kind == "enemy"
                && text(entity.data.get("location")) == self.location
                && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
        })
    }

    fn exit_lock_blocks(&self, dest_id: &str, actor: Option<&str>) -> Option<String> {
        let lock = self
            .entities
            .get(&self.location)
            .and_then(|entity| entity.data.get("exit_locks"))
            .and_then(Value::as_object)
            .and_then(|locks| locks.get(dest_id))
            .cloned()
            .unwrap_or(Value::Null);
        if !lock.is_object() {
            return None;
        }
        if self.exit_lock_open(&lock, dest_id, actor) {
            return None;
        }
        let hint = text(lock.get("hint"));
        Some(if hint.is_empty() {
            "that way is barred".into()
        } else {
            hint
        })
    }

    fn exit_lock_open(&self, lock: &Value, dest_id: &str, actor: Option<&str>) -> bool {
        let branches = exit_lock_branches(lock);
        if branches.is_empty() {
            return true;
        }
        branches
            .iter()
            .any(|branch| self.exit_branch_ok(branch, dest_id, actor))
    }

    fn exit_branch_ok(&self, branch: &Value, dest_id: &str, actor: Option<&str>) -> bool {
        let need_item = text(branch.get("requires_item"));
        if !need_item.is_empty()
            && !actor
                .map(|who| self.has_item(who, &need_item))
                .unwrap_or(false)
        {
            return false;
        }
        let need_open = text(branch.get("requires_feature_open"));
        if !need_open.is_empty() {
            let examined = actor
                .map(|who| self.scene_list(who, "examined"))
                .unwrap_or_default();
            if !examined.iter().any(|id| id == &need_open) {
                return false;
            }
        }
        if truthy(branch.get("requires_forced")) {
            let forced = actor
                .map(|who| self.scene_list(who, "forced_exits"))
                .unwrap_or_default();
            if !forced.iter().any(|id| id == dest_id) {
                return false;
            }
        }
        true
    }

    fn learn_place(&mut self, actor: &str, place: &str) {
        let Some(entity) = self.entities.get_mut(actor) else {
            return;
        };
        let mut known = entity
            .data
            .get("known_places")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !known.iter().any(|row| text(Some(row)) == place) {
            known.push(json!(place));
        }
        entity
            .data
            .insert("known_places".into(), Value::Array(known));
    }

    fn scene(&self, actor: &str) -> Option<&Map<String, Value>> {
        self.entities
            .get(actor)
            .and_then(|entity| entity.data.get("scenes"))
            .and_then(Value::as_object)
            .and_then(|scenes| scenes.get(&self.location))
            .and_then(Value::as_object)
    }

    fn scene_mut(&mut self, actor: &str) -> Option<&mut Map<String, Value>> {
        let location = self.location.clone();
        let entity = self.entities.get_mut(actor)?;
        if !entity.data.get("scenes").is_some_and(Value::is_object) {
            entity.data.insert("scenes".into(), json!({}));
        }
        let scenes = entity
            .data
            .get_mut("scenes")
            .and_then(Value::as_object_mut)?;
        if !scenes.get(&location).is_some_and(Value::is_object) {
            scenes.insert(location.clone(), json!({"revealed": [], "threat": false}));
        }
        scenes.get_mut(&location).and_then(Value::as_object_mut)
    }

    fn scene_list(&self, actor: &str, key: &str) -> Vec<String> {
        self.scene(actor)
            .and_then(|scene| scene.get(key))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .filter(|row| !row.is_empty())
            .collect()
    }

    fn set_scene_list(&mut self, actor: &str, key: &str, rows: Vec<String>) {
        self.set_scene_value(
            actor,
            key,
            Value::Array(rows.into_iter().map(Value::String).collect()),
        );
    }

    fn set_scene_value(&mut self, actor: &str, key: &str, value: Value) {
        if let Some(scene) = self.scene_mut(actor) {
            scene.insert(key.into(), value);
        }
    }

    fn push_scene(&mut self, actor: &str, key: &str, value: &str) {
        let mut rows = self.scene_list(actor, key);
        if !rows.iter().any(|row| row == value) {
            rows.push(value.to_string());
        }
        self.set_scene_list(actor, key, rows);
    }
}

fn family_of(runtime: &Value, meta: &Value, document: &Value) -> ProcedureFamily {
    let family = runtime
        .pointer("/spec/family")
        .and_then(Value::as_str)
        .or_else(|| runtime.get("family").and_then(Value::as_str))
        .or_else(|| meta.get("ruleset").and_then(Value::as_str))
        .or_else(|| document.get("ruleset").and_then(Value::as_str))
        .unwrap_or("");
    catalogues::procedure_family(&json!({ "family": family }))
}

fn apply_case_variant(document: &Value, seed: i64, entities: &mut BTreeMap<String, Entity>) {
    let Some(variants) = document.get("case_variants").and_then(Value::as_object) else {
        return;
    };
    if variants.is_empty() {
        return;
    }
    let mut keys: Vec<&String> = variants.keys().collect();
    keys.sort();
    let pick = keys[(seed.rem_euclid(keys.len() as i64)) as usize].clone();
    let drop: Vec<String> = entities
        .values()
        .filter(|entity| entity.kind == "object")
        .filter(|entity| {
            let tags = variant_tags(entity.data.get("variant"));
            !tags.is_empty() && !tags.iter().any(|tag| tag == &pick)
        })
        .map(|entity| entity.id.clone())
        .collect();
    for id in drop {
        entities.remove(&id);
    }
    let renamed = entities.values().find_map(|entity| {
        if entity.kind != "object" {
            return None;
        }
        let alias = text(entity.data.get("alias_id"));
        if alias == "chapel-gate-key" {
            Some(entity.id.clone())
        } else {
            None
        }
    });
    if let Some(from) = renamed {
        if let Some(mut entity) = entities.remove(&from) {
            entity.data.remove("alias_id");
            entity.data.remove("variant");
            entity.id = "chapel-gate-key".into();
            entities.insert(entity.id.clone(), entity);
        }
    }
}

fn variant_tags(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::Array(rows)) => rows.iter().map(|row| text(Some(row))).collect(),
        Some(Value::String(text)) if !text.is_empty() => vec![text.clone()],
        _ => Vec::new(),
    }
}

fn exit_lock_branches(lock: &Value) -> Vec<Value> {
    if let Some(any) = lock.get("any").and_then(Value::as_array) {
        if !any.is_empty() {
            return any.iter().filter(|row| row.is_object()).cloned().collect();
        }
    }
    let mut branch = Map::new();
    for key in ["requires_item", "requires_fact", "requires_feature_open"] {
        let value = text(lock.get(key));
        if !value.is_empty() {
            branch.insert(key.into(), json!(value));
        }
    }
    if truthy(lock.get("requires_forced")) {
        branch.insert("requires_forced".into(), json!(true));
    }
    if branch.is_empty() {
        Vec::new()
    } else {
        vec![Value::Object(branch)]
    }
}

fn find_object<'a>(entities: &'a BTreeMap<String, Entity>, item: &str) -> Option<&'a Entity> {
    let key = item.trim().to_lowercase();
    if key.is_empty() {
        return None;
    }
    entities.values().find(|entity| {
        entity.kind == "object"
            && (entity.id.to_lowercase() == key || entity.name.to_lowercase() == key)
    })
}

fn rows<'a>(document: &'a Value, key: &str) -> Vec<&'a Value> {
    document
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter(|row| row.is_object()).collect())
        .unwrap_or_default()
}

fn row_id(row: &Value) -> String {
    let id = text(row.get("id"));
    if id.is_empty() {
        text(row.get("name"))
    } else {
        id
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(other) if !other.is_null() => other.to_string().trim_matches('"').to_string(),
        _ => String::new(),
    }
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    }
}

fn not_here(item: &str) -> String {
    format!("{} is not here to take", python_repr(item))
}

fn python_repr(value: &str) -> String {
    format!("'{value}'")
}

fn default_world() -> Value {
    json!({
        "climates": {
            "pitch": {"severity": 3, "sanity": -3},
            "darkness": {"severity": 2, "sanity": -2},
            "fog": {"severity": 1, "sanity": -1, "weather": true},
            "dim": {"severity": 0, "sanity": 0},
            "lit": {"severity": 0, "sanity": 0, "entry_heal": 1},
        }
    })
}

fn omen_does(profile: &Value, roll: i64) -> String {
    let Some(book) = profile.get("book").and_then(Value::as_object) else {
        return if (1..=3).contains(&roll) {
            "spawn-enemy".into()
        } else {
            String::new()
        };
    };
    for entries in book.values() {
        for entry in entries.as_array().into_iter().flatten() {
            if text(entry.get("id")) != "omen-sanity" {
                continue;
            }
            for row in entry
                .get("rows")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if band_holds(&text(row.get("band")), roll) {
                    return text(row.get("does"));
                }
            }
        }
    }
    String::new()
}

fn band_holds(band: &str, roll: i64) -> bool {
    let band = band.trim();
    if let Some((left, right)) = band.split_once('–').or_else(|| band.split_once('-')) {
        if let (Ok(lo), Ok(hi)) = (left.trim().parse::<i64>(), right.trim().parse::<i64>()) {
            return lo <= roll && roll <= hi;
        }
    }
    band.parse::<i64>().ok() == Some(roll)
}

/// CPython `random.Random` for integer seeds. Replay has to follow that stream.
pub(crate) struct PyRandom {
    mt: [u32; 624],
    index: usize,
}

impl PyRandom {
    pub(crate) fn seed(seed: i64) -> Self {
        let mut n = seed.unsigned_abs();
        let mut key = Vec::new();
        if n == 0 {
            key.push(0);
        }
        while n > 0 {
            key.push((n & 0xffff_ffff) as u32);
            n >>= 32;
        }
        let mut rng = Self {
            mt: [0; 624],
            index: 624,
        };
        rng.init_by_array(&key);
        rng
    }

    fn init_genrand(&mut self, seed: u32) {
        self.mt[0] = seed;
        for i in 1..624 {
            self.mt[i] = 1_812_433_253u32
                .wrapping_mul(self.mt[i - 1] ^ (self.mt[i - 1] >> 30))
                .wrapping_add(i as u32);
        }
        self.index = 624;
    }

    fn init_by_array(&mut self, key: &[u32]) {
        self.init_genrand(19_650_218);
        let mut i = 1usize;
        let mut j = 0usize;
        let mut k = 624.max(key.len());
        while k > 0 {
            self.mt[i] = (self.mt[i]
                ^ (self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1_664_525))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
            i += 1;
            j += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
            if j >= key.len() {
                j = 0;
            }
            k -= 1;
        }
        k = 623;
        while k > 0 {
            self.mt[i] = (self.mt[i]
                ^ (self.mt[i - 1] ^ (self.mt[i - 1] >> 30)).wrapping_mul(1_566_083_941))
            .wrapping_sub(i as u32);
            i += 1;
            if i >= 624 {
                self.mt[0] = self.mt[623];
                i = 1;
            }
            k -= 1;
        }
        self.mt[0] = 0x8000_0000;
        self.index = 624;
    }

    fn genrand(&mut self) -> u32 {
        const M: usize = 397;
        const MATRIX_A: u32 = 0x9908_b0df;
        const UPPER: u32 = 0x8000_0000;
        const LOWER: u32 = 0x7fff_ffff;
        if self.index >= 624 {
            for kk in 0..624 {
                let y = (self.mt[kk] & UPPER) | (self.mt[(kk + 1) % 624] & LOWER);
                let mut next = self.mt[(kk + M) % 624] ^ (y >> 1);
                if y & 1 == 1 {
                    next ^= MATRIX_A;
                }
                self.mt[kk] = next;
            }
            self.index = 0;
        }
        let mut y = self.mt[self.index];
        self.index += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^= y >> 18;
        y
    }

    fn getrandbits(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        if k <= 32 {
            return self.genrand() >> (32 - k);
        }
        self.genrand()
    }

    fn randbelow(&mut self, n: u32) -> u32 {
        if n == 0 {
            return 0;
        }
        let k = 32 - n.leading_zeros();
        let mut r = self.getrandbits(k);
        while r >= n {
            r = self.getrandbits(k);
        }
        r
    }

    pub(crate) fn randint(&mut self, lo: i64, hi: i64) -> i64 {
        let width = (hi - lo + 1) as u32;
        lo + self.randbelow(width) as i64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host_store::HostAction;
    use crate::store::Store;
    use std::path::PathBuf;

    fn nightmare() -> Value {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/nightmare_dicebound.yaml");
        crate::board::load_scenario_document(&path, &Value::Null).expect("nightmare")
    }

    fn seed_campaign(
        store: &mut Store,
        document: &Value,
        seed: i64,
        actions: &[Value],
        location: &str,
    ) {
        let revision = store
            .upsert_scenario_version("minster-requiem", document, "save", None)
            .unwrap();
        store
            .save_snapshot(&json!({
                "id": "run-1",
                "scenario_id": "minster-requiem",
                "ruleset": document.get("ruleset").cloned().unwrap_or(json!("")),
                "status": "active",
                "current_location": location,
                "runtime": {"kind": "checks", "spec": {"family": document.get("ruleset").cloned().unwrap_or(json!(""))}},
                "scenario_revision": revision,
                "seed": seed,
                "deterministic": true,
            }))
            .unwrap();
        for row in actions {
            let mut spec = row.clone();
            if let Some(map) = spec.as_object_mut() {
                map.remove("ok");
                map.remove("error");
            }
            store
                .append_host_action(HostAction {
                    campaign_id: "run-1",
                    spec: &spec,
                    ok: row.get("ok").and_then(Value::as_bool).unwrap_or(true),
                    error: row.get("error").and_then(Value::as_str),
                    chooser: None,
                    state: None,
                    receipt: None,
                })
                .unwrap();
        }
    }

    #[test]
    fn live_dice_are_not_replayable() {
        let mut store = Store::open(":memory:").unwrap();
        store
            .save_snapshot(&json!({
                "id": "live-1",
                "scenario_id": "square",
                "ruleset": "blank",
                "deterministic": false,
                "seed": 1,
            }))
            .unwrap();
        let verdict = replay_playthrough(&store, "live-1", &Value::Null, &Value::Null).unwrap();
        assert_eq!(verdict["reason"], json!("non_deterministic"));
    }

    #[test]
    fn a_missing_pin_is_refused() {
        let mut store = Store::open(":memory:").unwrap();
        store
            .save_snapshot(&json!({
                "id": "pin-1",
                "scenario_id": "square",
                "ruleset": "blank",
                "deterministic": true,
                "seed": 1,
                "scenario_revision": "missing",
            }))
            .unwrap();
        let verdict = replay_playthrough(&store, "pin-1", &Value::Null, &Value::Null).unwrap();
        assert_eq!(verdict["reason"], json!("missing_version"));
    }

    #[test]
    fn an_empty_log_is_refused() {
        let mut store = Store::open(":memory:").unwrap();
        let document = json!({
            "id": "square",
            "ruleset": "blank",
            "starting_location": "square",
            "locations": [{"id": "square", "name": "Square"}],
        });
        let revision = store
            .upsert_scenario_version("square", &document, "save", None)
            .unwrap();
        store
            .save_snapshot(&json!({
                "id": "empty-1",
                "scenario_id": "square",
                "ruleset": "blank",
                "deterministic": true,
                "seed": 1,
                "scenario_revision": revision,
                "current_location": "square",
            }))
            .unwrap();
        let verdict = replay_playthrough(&store, "empty-1", &Value::Null, &Value::Null).unwrap();
        assert_eq!(verdict["reason"], json!("empty_action_log"));
    }

    #[test]
    fn a_dock_search_replays_the_recorded_refusals() {
        let document = nightmare();
        let mut store = Store::open(":memory:").unwrap();
        let actions = [
            json!({"type": "examine", "actor": "pc", "feature": "barrel", "ok": false}),
            json!({"type": "examine", "actor": "pc", "feature": "boat", "ok": true}),
            json!({"type": "take", "actor": "pc", "item": "lantern", "ok": false}),
            json!({"type": "take", "actor": "pc", "item": "harbour-chart", "ok": false}),
            json!({"type": "take", "actor": "pc", "item": "nail-board", "ok": false}),
            json!({"type": "take", "actor": "pc", "item": "escape-key", "ok": false}),
        ];
        seed_campaign(&mut store, &document, 42, &actions, "the-dock");
        let verdict = replay_playthrough(&store, "run-1", &Value::Null, &Value::Null).unwrap();
        assert_eq!(verdict["ok"], json!(true), "{verdict}");
        assert_eq!(verdict["final_location"], json!("the-dock"));
    }

    #[test]
    fn examining_the_bin_then_taking_the_receipt_replays() {
        let document = nightmare();
        let mut store = Store::open(":memory:").unwrap();
        let receipt = "lodging-receipt";
        let actions = [
            json!({"type": "examine", "actor": "pc", "feature": "boat", "ok": true}),
            json!({"type": "move", "actor": "pc", "location": "the-causeway", "ok": true}),
            json!({"type": "examine", "actor": "pc", "feature": "rubbish-bin", "ok": true}),
            json!({"type": "take", "actor": "pc", "item": receipt, "ok": true}),
            json!({"type": "move", "actor": "pc", "location": "the-kiosk", "ok": false}),
        ];
        seed_campaign(&mut store, &document, 1, &actions, "the-causeway");
        let verdict = replay_playthrough(&store, "run-1", &Value::Null, &Value::Null).unwrap();
        assert_eq!(verdict["ok"], json!(true), "{verdict}");
        assert_eq!(verdict["final_location"], json!("the-causeway"));
    }

    #[test]
    fn a_seeded_die_matches_the_python_stream() {
        let mut rng = PyRandom::seed(2);
        assert_eq!(rng.randint(1, 20), 2);
        let mut rng = PyRandom::seed(1);
        assert_eq!(rng.randint(1, 20), 5);
        let mut rng = PyRandom::seed(42);
        assert_eq!(rng.randint(1, 20), 4);
    }
}
