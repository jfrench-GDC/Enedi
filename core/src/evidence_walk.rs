//! What a character can reach in a table's graph: the walk that says what the AI
//! GM may let them name.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

pub(crate) struct MirrorEntity {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) loc: String,
    pub(crate) threat: bool,
    pub(crate) alive: bool,
    pub(crate) data: Value,
}

pub(crate) struct MirrorSnapshot {
    pub(crate) location: String,
    pub(crate) entities: HashMap<String, MirrorEntity>,
    pub(crate) edges: Vec<(String, String, String)>,
    pub(crate) known: HashMap<String, HashSet<String>>,
    pub(crate) hidden: HashMap<String, bool>,
}

pub(crate) fn entity_alive(entity: &Value) -> bool {
    let data = entity.get("data").cloned().unwrap_or(json!({}));
    if let Some(conditions) = data.get("conditions").and_then(Value::as_array) {
        if conditions.iter().any(|item| item.as_str() == Some("dead")) {
            return false;
        }
    }
    match data.get("hp") {
        Some(Value::Number(hp)) => hp.as_f64().unwrap_or(1.0) > 0.0,
        Some(Value::Null) | None => true,
        _ => true,
    }
}

pub(crate) fn feature_id(location: &str, local: &str) -> String {
    format!("{location}#{local}")
}

/// Walk evidence on a committed campaign document. The optional mirror is not read.
pub fn evidence_of_campaign(campaign: &Value, knower: &str) -> Vec<String> {
    sorted_ids(walk_evidence(&snapshot_from_campaign(campaign), knower))
}

pub(crate) fn sorted_ids(reached: HashSet<String>) -> Vec<String> {
    let mut ids: Vec<String> = reached.into_iter().collect();
    ids.sort();
    ids
}

pub(crate) fn snapshot_from_campaign(campaign: &Value) -> MirrorSnapshot {
    let location = campaign
        .get("current_location")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut entities = HashMap::new();
    let mut hidden = HashMap::new();
    if let Some(rows) = campaign.get("entities").and_then(Value::as_object) {
        for (id, entity) in rows {
            let kind = entity
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let data = entity.get("data").cloned().unwrap_or(json!({}));
            let loc = if kind == "pc" {
                location.clone()
            } else {
                data.get("location")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            };
            let threat = if kind == "pc" {
                data.get("scenes")
                    .and_then(|scenes| scenes.get(&location))
                    .and_then(|scene| scene.get("threat"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            } else {
                false
            };
            if kind == "feature" {
                hidden.insert(
                    id.clone(),
                    data.get("hidden").and_then(Value::as_bool).unwrap_or(false),
                );
            }
            entities.insert(
                id.clone(),
                MirrorEntity {
                    id: id.clone(),
                    kind,
                    loc,
                    threat,
                    alive: entity_alive(entity),
                    data,
                },
            );
        }
    }
    let mut edges = Vec::new();
    if let Some(rows) = campaign.get("edges").and_then(Value::as_array) {
        for edge in rows {
            edges.push((
                edge.get("src")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                edge.get("dst")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                edge.get("relation")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            ));
        }
    }
    let mut known = HashMap::<String, HashSet<String>>::new();
    if let Some(rows) = campaign.get("facts").and_then(Value::as_array) {
        for fact in rows {
            let id = fact.get("id").and_then(Value::as_str).unwrap_or("");
            if id.is_empty() {
                continue;
            }
            if let Some(who) = fact.get("known_by").and_then(Value::as_array) {
                for knower in who {
                    if let Some(knower) = knower.as_str() {
                        known
                            .entry(id.to_string())
                            .or_default()
                            .insert(knower.to_string());
                    }
                }
            }
        }
    }
    MirrorSnapshot {
        location,
        entities,
        edges,
        known,
        hidden,
    }
}

pub(crate) fn walk_evidence(snapshot: &MirrorSnapshot, knower: &str) -> HashSet<String> {
    let mut reached = HashSet::new();
    reached.insert(knower.to_string());
    let ent = snapshot.entities.get(knower);
    let loc = ent.map(|entity| {
        if entity.kind == "pc" {
            snapshot.location.clone()
        } else {
            entity.loc.clone()
        }
    });
    if let Some(loc) = loc.as_ref().filter(|value| !value.is_empty()) {
        reached.insert(loc.clone());
    }
    for (fact, who) in &snapshot.known {
        if who.contains(knower) {
            reached.insert(fact.clone());
        }
    }
    for (src, dst, relation) in &snapshot.edges {
        if src == knower && relation == "knows" {
            reached.insert(dst.clone());
        }
    }
    if let Some(entity) = ent {
        if entity.kind == "pc" {
            let loc_key = loc.clone().unwrap_or_default();
            if let Some(scene) = entity
                .data
                .get("scenes")
                .and_then(|scenes| scenes.get(&loc_key))
            {
                if let Some(features) = scene.get("features").and_then(Value::as_array) {
                    for fid in features {
                        if let Some(fid) = fid.as_str() {
                            reached.insert(feature_id(&loc_key, fid));
                        }
                    }
                }
                if let Some(revealed) = scene.get("revealed").and_then(Value::as_array) {
                    for iid in revealed {
                        if let Some(iid) = iid.as_str() {
                            reached.insert(iid.to_string());
                        }
                    }
                }
            }
            if let Some(places) = entity.data.get("known_places").and_then(Value::as_array) {
                for pid in places {
                    if let Some(pid) = pid.as_str() {
                        reached.insert(pid.to_string());
                    }
                }
            }
            if let Some(inventory) = entity.data.get("inventory").and_then(Value::as_array) {
                for item in inventory {
                    if let Some(iid) = item.as_str() {
                        reached.insert(iid.to_string());
                    } else if let Some(iid) = item.get("id").and_then(Value::as_str) {
                        reached.insert(iid.to_string());
                    }
                }
            }
        }
    }
    let Some(loc) = loc.filter(|value| !value.is_empty()) else {
        return reached;
    };
    for (src, dst, relation) in &snapshot.edges {
        if src != &loc || relation != "has_feature" {
            continue;
        }
        let hidden = snapshot.hidden.get(dst).copied().unwrap_or_else(|| {
            snapshot
                .entities
                .get(dst)
                .and_then(|feat| feat.data.get("hidden").and_then(Value::as_bool))
                .unwrap_or(false)
        });
        if reached.contains(dst) || !hidden {
            reached.insert(dst.clone());
        }
    }
    let pcs_here = snapshot.location == loc;
    for other in snapshot.entities.values() {
        if reached.contains(&other.id) {
            continue;
        }
        if (other.kind == "npc" && other.loc == loc) || (other.kind == "pc" && pcs_here) {
            reached.insert(other.id.clone());
        }
    }
    let mut threat_here = false;
    if pcs_here {
        for witness in snapshot.entities.values() {
            if witness.kind != "pc" {
                continue;
            }
            let scene = witness
                .data
                .get("scenes")
                .and_then(|scenes| scenes.get(&loc));
            if witness.threat
                || scene
                    .and_then(|row| row.get("threat"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
            {
                threat_here = true;
            }
            if ent.map(|row| row.kind.as_str()) == Some("pc") {
                continue;
            }
            if let Some(scene) = scene {
                if let Some(revealed) = scene.get("revealed").and_then(Value::as_array) {
                    for iid in revealed {
                        if let Some(iid) = iid.as_str() {
                            reached.insert(iid.to_string());
                        }
                    }
                }
                if let Some(features) = scene.get("features").and_then(Value::as_array) {
                    for fid in features {
                        if let Some(fid) = fid.as_str() {
                            reached.insert(feature_id(&loc, fid));
                        }
                    }
                }
            }
        }
    }
    if threat_here {
        for other in snapshot.entities.values() {
            if other.kind == "enemy" && other.alive && other.loc == loc {
                reached.insert(other.id.clone());
            }
        }
    }
    let holders = reached.clone();
    for (src, dst, relation) in &snapshot.edges {
        if relation == "holds" && holders.contains(src) {
            reached.insert(dst.clone());
        }
    }
    reached
}
