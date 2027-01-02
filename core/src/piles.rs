//! Authored card piles, icon counts, warrant readings, and collection digests.
//! The document names every zone, card, and field. This module never selects a
//! rule from a family, label, or filename.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

fn rows<'a>(doc: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    doc.get(key).and_then(Value::as_array).into_iter().flatten()
}

pub fn zone_meta<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    rows(doc, "zones").find(|zone| zone.get("id").and_then(Value::as_str) == Some(id))
}

pub fn zone_ids(doc: &Value) -> Vec<String> {
    rows(doc, "zones")
        .filter_map(|zone| zone.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

pub fn card_meta<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    rows(doc, "cards").find(|card| card.get("id").and_then(Value::as_str) == Some(id))
}

/// Authored cards, overlaid by any live card rows the campaign has written.
pub fn live_doc(doc: &Value, cards: &Value) -> Value {
    let mut live = doc.clone();
    if cards.as_array().is_some_and(|rows| !rows.is_empty()) {
        live["cards"] = cards.clone();
    }
    live
}

pub fn seed_cards(doc: &Value) -> Value {
    doc.get("cards").cloned().unwrap_or_else(|| json!([]))
}

pub fn upsert_card(cards: &mut Vec<Value>, row: Value) {
    let id = card_id(&row);
    if id.is_empty() {
        return;
    }
    if let Some(existing) = cards.iter_mut().find(|card| card_id(card) == id) {
        if let (Some(dst), Some(src)) = (existing.as_object_mut(), row.as_object()) {
            for (key, value) in src {
                dst.insert(key.clone(), value.clone());
            }
            return;
        }
        *existing = row;
        return;
    }
    cards.push(row);
}

/// Whether each team has one of this pile.
pub fn of_team(zone: &Value) -> bool {
    zone["owner"] == crate::teams::TEAM
}

/// The name a character's team keeps its piles under.
pub fn team_of(doc: &Value, actor: &str) -> Option<String> {
    let zone = rows(doc, "zones").into_iter().find(|zone| of_team(zone))?;
    Some(format!("team:{}", zone["of"][actor].as_str()?))
}

pub fn personal(zone: &Value) -> bool {
    zone.get("owner").and_then(Value::as_str) == Some("personal")
}

/// Storage key for a zone. Personal piles are per actor. Older documents keep
/// one shared pile under the zone id.
pub fn pile_key(doc: &Value, zone: &str, actor: &str) -> String {
    match zone_meta(doc, zone) {
        Some(meta) if personal(meta) && !actor.is_empty() => format!("{actor}/{zone}"),
        // A team shares one pile. A character without a team is on its own with it.
        Some(meta) if of_team(meta) && !actor.is_empty() => match meta["of"][actor].as_str() {
            Some(team) => format!("team:{team}/{zone}"),
            None => format!("{actor}/{zone}"),
        },
        _ => zone.to_string(),
    }
}

pub fn visible(zone: &Value, actor: &str, gm: bool) -> bool {
    if gm {
        return true;
    }
    match zone
        .get("visibility")
        .and_then(Value::as_str)
        .unwrap_or("public")
    {
        "gm" => false,
        "owner" => {
            let owner = zone.get("owner").and_then(Value::as_str).unwrap_or("");
            // What a whole table can read is no place for one team's cards.
            matches!(owner, "" | "personal")
                || owner == actor
                || (owner == crate::teams::TEAM && !actor.is_empty())
        }
        _ => true,
    }
}

pub fn card_id(card: &Value) -> String {
    card.as_str()
        .map(str::to_string)
        .or_else(|| card.get("id").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_default()
}

/// Storage key, keeping a historical shared pile when a save still uses the
/// bare zone id.
pub fn stored_key(
    doc: &Value,
    zones: &serde_json::Map<String, Value>,
    zone: &str,
    actor: &str,
) -> String {
    let key = pile_key(doc, zone, actor);
    if zones.contains_key(&key) {
        return key;
    }
    if key != zone && zones.contains_key(zone) {
        return zone.to_string();
    }
    key
}

pub fn seed_personal(doc: &Value, zones: &mut serde_json::Map<String, Value>, actor: &str) {
    if actor.is_empty() {
        return;
    }
    for zone in rows(doc, "zones") {
        let Some(id) = zone.get("id").and_then(Value::as_str) else {
            continue;
        };
        if of_team(zone) {
            if zone["of"][actor].is_string() || zone["starts"][actor].is_array() {
                let key = pile_key(doc, id, actor);
                zones
                    .entry(key)
                    .or_insert_with(|| opening_cards(zone, actor));
            }
            continue;
        }
        if !personal(zone) {
            continue;
        }
        // An older save that still holds the bare zone id keeps that pile.
        if zones.contains_key(id) {
            continue;
        }
        let key = format!("{actor}/{id}");
        zones
            .entry(key)
            .or_insert_with(|| opening_cards(zone, actor));
    }
}

/// Cards this actor starts with. A `starts` map wins over the shared `initial`.
pub fn opening_cards(zone: &Value, actor: &str) -> Value {
    if let Some(cards) = zone
        .get("starts")
        .and_then(Value::as_object)
        .and_then(|starts| starts.get(actor))
    {
        return cards.clone();
    }
    zone.get("initial").cloned().unwrap_or_else(|| json!([]))
}

/// A pile as the GM sees it, or as everyone else does.
fn seen_cards(cards: &Value, gm: bool) -> Value {
    match gm {
        true => cards.clone(),
        false => crate::card_ties::veiled(crate::card_columns::veiled(cards)),
    }
}

/// Player offer view: shared public piles keep their ids. A personal pile is
/// shown under the zone id for its owner. Hidden piles stay off the view.
pub fn project_zones(doc: &Value, zones: &Value, actor: &str, gm: bool) -> Value {
    let mut out = serde_json::Map::new();
    let stored = zones.as_object();
    for zone in rows(doc, "zones") {
        let Some(id) = zone.get("id").and_then(Value::as_str) else {
            continue;
        };
        if !visible(zone, actor, gm) {
            continue;
        }
        let cards = if let Some(map) = stored {
            let key = stored_key(doc, map, id, actor);
            let held = map.get(&key).or_else(|| map.get(id));
            held.map_or_else(|| json!([]), |cards| seen_cards(cards, gm))
        } else {
            json!([])
        };
        out.insert(id.into(), cards);
    }
    if gm {
        if let Some(map) = stored {
            for (key, cards) in map {
                out.entry(key.clone()).or_insert_with(|| cards.clone());
            }
        }
    } else if let Some(map) = stored {
        for (key, cards) in map {
            if !key.contains('/') && !out.contains_key(key) {
                let meta = zone_meta(doc, key);
                if meta.is_none() || visible(meta.unwrap(), actor, gm) {
                    out.insert(key.clone(), seen_cards(cards, gm));
                }
            }
        }
    }
    Value::Object(out)
}

fn icon_count(doc: &Value, card: &str, icon: &str) -> i64 {
    card_meta(doc, card)
        .and_then(|row| row.get("icons"))
        .and_then(|icons| icons.get(icon))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

fn cites_of(card: &Value) -> Vec<String> {
    let mut cites: Vec<String> = card
        .get("cites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
        .collect();
    cites.sort();
    cites
}

fn grounded(card: &Value) -> bool {
    card.get("gap").and_then(Value::as_bool) == Some(true) || !cites_of(card).is_empty()
}

/// What lies in a pile, as it is stored.
fn held_in<'a>(zones: &'a Value, doc: &Value, zone: &str, actor: &str) -> Option<&'a Value> {
    let Some(map) = zones.as_object() else {
        return zones.get(zone);
    };
    let key = stored_key(doc, map, zone, actor);
    map.get(&key).or_else(|| map.get(zone))
}

fn pile_cards<'a>(doc: &'a Value, zones: &'a Value, zone: &str, actor: &str) -> Vec<String> {
    held_in(zones, doc, zone, actor)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(card_id)
        .filter(|id| !id.is_empty())
        .collect()
}

pub fn read_ref(
    doc: &Value,
    zones: &Value,
    actor: &str,
    refer: &str,
    reading: &str,
    at: Option<&Value>,
) -> Result<Value, String> {
    if let Some(zone) = refer.strip_prefix("zone.") {
        let cards = pile_cards(doc, zones, zone, actor);
        return match reading {
            "count" => Ok(json!(cards.len() as i64)),
            "icons" => {
                let icon = at.and_then(Value::as_str).unwrap_or("");
                if icon.is_empty() {
                    return Err("an icon reading needs the icon name".into());
                }
                let held = held_in(zones, doc, zone, actor);
                let held = held.and_then(Value::as_array).into_iter().flatten();
                let total: i64 = held
                    .filter(|card| !card_id(card).is_empty())
                    .map(|card| crate::card_ties::marks(doc, card, icon))
                    .sum();
                Ok(json!(total))
            }
            "joined" => {
                let icon = at.and_then(Value::as_str).unwrap_or("");
                let held = held_in(zones, doc, zone, actor);
                let held = held.and_then(Value::as_array);
                Ok(json!(held.map_or(0, |pile| crate::card_ties::joined(
                    doc, pile, icon
                ))))
            }
            "top" => {
                let icon = at.and_then(Value::as_str).unwrap_or("");
                let held = held_in(zones, doc, zone, actor);
                let last = held.and_then(Value::as_array).and_then(|pile| pile.last());
                let last = last.filter(|card| !crate::card_columns::down(card));
                Ok(json!(last.map_or(0, |card| crate::card_ties::marks(
                    doc, card, icon
                ))))
            }
            "ungrounded" => {
                // A warrant with no metadata has no cites and no gap, so it is
                // ungrounded.
                let total = cards
                    .iter()
                    .filter(|id| !card_meta(doc, id).is_some_and(grounded))
                    .count();
                Ok(json!(total as i64))
            }
            "digest" => Ok(json!(digest_of(doc, &cards))),
            _ => Err(format!("unknown reading {reading}")),
        };
    }
    if let Some(card) = refer.strip_prefix("card.") {
        return match reading {
            "icons" => {
                let icon = at.and_then(Value::as_str).unwrap_or("");
                if icon.is_empty() {
                    return Err("an icon reading needs the icon name".into());
                }
                Ok(json!(icon_count(doc, card, icon)))
            }
            _ => Err(format!("unknown reading {reading}")),
        };
    }
    Err(format!("missing reference {refer}"))
}

/// Passive defence is a numeric reading, not access to the owner's cards.
/// Only an explicit personal pile, icon grant, and selected owner are accepted.
pub(crate) fn opposing_icons(
    doc: &Value,
    zones: &serde_json::Map<String, Value>,
    aim: &str,
    zone: &str,
    icon: &str,
) -> Result<i64, String> {
    let denied = || "No available target".to_string();
    let meta = zone_meta(doc, zone).ok_or_else(denied)?;
    if aim.is_empty()
        || !personal(meta)
        || meta["visibility"] != "owner"
        || !meta["opposed_icons"]
            .as_array()
            .is_some_and(|icons| icons.iter().any(|id| id == icon))
    {
        return Err(denied());
    }
    // Never fall back to a shared pile (including one in an old save).
    let cards = zones
        .get(&pile_key(doc, zone, aim))
        .and_then(Value::as_array)
        .ok_or_else(denied)?;
    cards.iter().try_fold(0i64, |total, card| {
        total
            .checked_add(icon_count(doc, &card_id(card), icon))
            .ok_or_else(denied)
    })
}

fn digest_of(doc: &Value, cards: &[String]) -> i64 {
    if cards.is_empty() {
        return 0;
    }
    let rows: Vec<Value> = cards
        .iter()
        .map(|id| {
            let meta = card_meta(doc, id);
            json!({
                "id": id.trim(),
                "text": meta
                    .and_then(|row| row.get("text"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim(),
                "cites": meta.map(cites_of).unwrap_or_default(),
                "gap": meta
                    .and_then(|row| row.get("gap"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            })
        })
        .collect();
    let payload = canonical(&Value::Array(rows)).into_bytes();
    let hash = Sha256::digest(payload);
    let hex = format!("{hash:x}");
    i64::from_str_radix(&hex[..12], 16).unwrap_or(1).max(1)
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number.to_string(),
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(rows) => {
            let inner = rows.iter().map(canonical).collect::<Vec<_>>().join(",");
            format!("[{inner}]")
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let inner = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()),
                        canonical(&map[key])
                    )
                })
                .collect::<Vec<_>>()
                .join(",");
            format!("{{{inner}}}")
        }
    }
}
