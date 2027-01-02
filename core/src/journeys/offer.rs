//! The offer side of a journey: what a seat may do now, whom it may aim at,
//! and what that seat is allowed to see.
use super::state::{self, Guard, State, Table};
use super::Journeys;
use serde_json::{json, Map, Value};
use std::borrow::Cow;

struct Seen<'a> {
    view: &'a Value,
    state: &'a State,
}

impl Table for Seen<'_> {
    fn amount(&self, resource: &str, actor: &str) -> i64 {
        crate::offers::amount(self.view, resource, actor)
    }
    fn clock(&self, track: &str, actor: &str) -> i64 {
        crate::offers::track_of(self.view, track, actor)
    }
    fn knows(&self, fact: &str) -> bool {
        crate::offers::known_fact(self.view, fact)
    }
    fn afflicted(&self, status: &str, actor: &str) -> bool {
        self.view["conditions"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|row| row["id"] == status && row["owner"] == actor)
    }
    fn pile(&self, zone: &str, actor: &str) -> Vec<String> {
        let doc = json!({"zones": self.view["zone_meta"]});
        let Some(zones) = self.view["zones"].as_object() else {
            return Vec::new();
        };
        zones
            .get(&crate::piles::stored_key(&doc, zones, zone, actor))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(crate::piles::card_id)
            .collect()
    }
    fn state(&self) -> &State {
        self.state
    }
}

/// The view with this table's journeys opened, exactly as the command will
/// open them. A view with no journeys is returned as it came.
pub(crate) fn seat(view: &Value) -> Result<Cow<'_, Value>, String> {
    if view.get("journeys").is_none_or(Value::is_null) || view.get("journey_doc").is_some() {
        return Ok(Cow::Borrowed(view));
    }
    let Some(book) = Journeys::shared(view)? else {
        return Ok(Cow::Borrowed(view));
    };
    let mut view = view.clone();
    let list = |rows: &Value| match rows {
        Value::Object(rows) => rows
            .iter()
            .map(|(id, row)| {
                let mut row = row.clone();
                if let Some(map) = row.as_object_mut() {
                    map.entry("id").or_insert_with(|| json!(id));
                }
                row
            })
            .collect(),
        other => other.clone(),
    };
    let doc = json!({
        "journeys": view["journeys"],
        "resources": list(&view["resources"]),
        "tracks": list(&view["tracks"]),
        "conditions": view["condition_meta"],
        "zones": view["zone_meta"],
        "cards": view["cards"],
        "presents": view["presents"],
    });
    let mut kept = view["journey"].as_object().cloned().unwrap_or_default();
    let mut zones = view["zones"].as_object().cloned().unwrap_or_default();
    let mut values = view["values"].as_object().cloned().unwrap_or_default();
    for zone in doc["zones"].as_array().into_iter().flatten() {
        let id = zone["id"].as_str().unwrap_or("");
        if !crate::piles::personal(zone) && !zones.contains_key(id) {
            zones.insert(id.into(), zone.get("initial").cloned().unwrap_or(json!([])));
        }
    }
    state::open(
        &book,
        &doc,
        &mut state::Opening {
            state: &mut kept,
            zones: &mut zones,
            values: &mut values,
        },
    );
    let place = |id: &Value| state::place_of(&book, &kept, id.as_str().unwrap_or(""));
    if book.travel.is_some() {
        view["location"] = json!(place(&view["actor"]));
        for list in ["seats", "scene_actors"] {
            for row in view[list].as_array_mut().into_iter().flatten() {
                row["location"] = json!(place(&row["id"]));
            }
        }
    }
    view["zones"] = Value::Object(zones);
    view["values"] = Value::Object(values);
    view["journey"] = Value::Object(kept);
    view["journey_doc"] = doc;
    Ok(Cow::Owned(view))
}

/// `None` when the guard holds. An empty reason means out of reach.
pub(crate) fn refusal(view: &Value, actor: &str, node: &Value) -> Result<Option<String>, String> {
    let Some(book) = Journeys::shared(view)? else {
        return Err("This table has no journeys".into());
    };
    let guard: Guard =
        serde_json::from_value(node.clone()).map_err(|err| format!("journey: {err}"))?;
    let empty = Map::new();
    let table = Seen {
        view,
        state: view["journey"].as_object().unwrap_or(&empty),
    };
    Ok(state::refusal(
        &book,
        &table,
        &view["journey_doc"],
        actor,
        "",
        &guard,
    ))
}

/// Journey guards on a row, including a life or grant gate wrapped in front of
/// the author's own guard.
fn guards_of(row: &Value) -> Vec<&Value> {
    fn collect<'a>(node: &'a Value, out: &mut Vec<&'a Value>) {
        if let Some(guard) = node.get("journey") {
            out.push(guard);
            return;
        }
        if let Some(parts) = node.get("all").and_then(Value::as_array) {
            for part in parts {
                collect(part, out);
            }
        }
    }
    let mut out = Vec::new();
    collect(&row["available"], &mut out);
    out
}

pub(crate) fn hidden(view: &Value, actor: &str, row: &Value) -> bool {
    guards_of(row)
        .into_iter()
        .any(|guard| matches!(refusal(view, actor, guard), Ok(Some(reason)) if reason.is_empty()))
}

pub(crate) fn reason(view: &Value, actor: &str, row: &Value) -> Option<String> {
    for guard in guards_of(row) {
        if let Ok(Some(reason)) = refusal(view, actor, guard) {
            return Some(reason);
        }
    }
    None
}

/// Whether this row may be aimed at that actor. Rows that are not from a
/// journey keep the rule they had.
pub(crate) fn may_aim(view: &Value, row: &Value, target: &str) -> bool {
    let Some(aims) = row.pointer("/journey/aims").and_then(Value::as_str) else {
        return true;
    };
    let Ok(Some(book)) = Journeys::shared(view) else {
        return false;
    };
    let empty = Map::new();
    let kept = view["journey"].as_object().unwrap_or(&empty);
    let seated = view["scene_actors"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|other| other["id"] == target && other["kind"] == "pc");
    if aims == "seat" || (aims == "anyone" && seated) {
        return seated;
    }
    if state::is_out(kept, target) {
        return false;
    }
    // Another player is an opponent when a commitment reads their pile, and so
    // is anyone in the story who holds cards there.
    let duel = row["journey"]["kind"] == "commit"
        && (seated || {
            let from = row["journey"]["from"].as_str().unwrap_or("");
            let table = Seen { view, state: kept };
            let commits = book.cards.iter().flat_map(|cards| &cards.commits);
            commits
                .filter(|commit| commit.deed.id == from)
                .any(|commit| !table.pile(&commit.opposes, target).is_empty())
        });
    duel || state::foe_of(&book, kept, target).is_some()
}

pub(crate) fn foe_waits(view: &Value) -> bool {
    let Ok(Some(book)) = Journeys::shared(view) else {
        return false;
    };
    view["journey"]
        .as_object()
        .is_some_and(|kept| state::foe_waits(&book, kept))
}

/// Piles this seat may read, card by card. A pile set face down gives a count.
pub(crate) fn cards_shown(view: &Value, zone: &str, cards: &Value) -> Option<Value> {
    let book = Journeys::shared(view).ok()??;
    let gm = view["kind"] == "gm";
    let shown = book.cards.as_ref()?;
    if !gm && shown.face_down.iter().any(|id| id == zone) {
        return None;
    }
    Some(
        cards
            .as_array()
            .into_iter()
            .flatten()
            .map(|card| {
                let id = crate::piles::card_id(card);
                let doc = &view["journey_doc"];
                let label = super::label(doc, "cards", &id);
                let mut shown = json!({"id": id, "label": label});
                // What the card stands on, for a book whose cards cite others.
                if let Some(row) = crate::piles::card_meta(doc, &id) {
                    let cites: Vec<String> = (row["cites"].as_array().into_iter().flatten())
                        .filter_map(Value::as_str)
                        .map(|cite| super::label(doc, "cards", cite))
                        .collect();
                    if !cites.is_empty() {
                        shown["cites"] = json!(cites);
                    } else if row["gap"] == true {
                        shown["gap"] = json!(true);
                    }
                }
                shown
            })
            .collect(),
    )
}

/// What this seat knows about its own journey. Another seat's kit, a foe's
/// next move and a face-down pile are not in it.
pub(crate) fn summary(view: &Value) -> Option<Value> {
    let book = Journeys::shared(view).ok()??;
    let kept = view["journey"].as_object()?;
    let actor = view["actor"].as_str()?;
    let doc = &view["journey_doc"];
    let table = Seen { view, state: kept };
    let mut out = Map::new();
    if let Some(place) = state::here(&book, kept, actor) {
        out.insert("place".into(), json!({"id": place.id, "name": place.name}));
    }
    let climate = state::climate_of(&book, kept, actor);
    if let Some(row) = book.climates.iter().find(|row| row.id == climate) {
        out.insert("climate".into(), json!({"id": row.id, "label": row.label}));
    }
    let items: Vec<Value> = state::copies(kept, actor)
        .filter_map(|row| {
            let item = book.item(row["item"].as_str()?)?;
            let mut shown = json!({"id": row["id"], "item": item.id, "label": item.label,
                                   "worn": state::worn(row)});
            if item.charges > 0 {
                shown["charges"] = json!(state::charges(row));
            }
            Some(shown)
        })
        .collect();
    if !items.is_empty() {
        out.insert("items".into(), json!(items));
    }
    let statuses: Vec<String> = view["conditions"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["owner"] == actor)
        .filter_map(|row| Some(super::label(doc, "conditions", row["id"].as_str()?)))
        .collect();
    if !statuses.is_empty() {
        out.insert("statuses".into(), json!(statuses));
    }
    let tokens: Vec<Value> = book
        .tokens
        .iter()
        .map(|row| (row, state::tokens(kept, actor, &row.id)))
        .filter(|(_, count)| *count > 0)
        .map(|(row, count)| json!({"id": row.id, "label": row.label, "count": count}))
        .collect();
    if !tokens.is_empty() {
        out.insert("tokens".into(), json!(tokens));
    }
    let here = state::place_of(&book, kept, actor);
    // A foe's number is its own. A player reads it only when the author made it public.
    let read = |id: &str| {
        let rows = doc["resources"].as_array().into_iter().flatten();
        let visibility = rows
            .filter(|row| row["id"] == id)
            .find_map(|row| row["visibility"].as_str());
        view["kind"] == "gm" || visibility.is_none_or(|name| name == "public")
    };
    let foes: Vec<Value> = view["scene_actors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["hidden"] != true && row["alive"] != false)
        .filter_map(|row| {
            let id = row["id"].as_str()?;
            let foe = state::foe_of(&book, kept, id)?;
            (state::place_of(&book, kept, id) == here).then(|| {
                let mut shown =
                    json!({"id": id, "name": row["name"], "down": state::is_down(kept, id)});
                if state::listed(kept, "calm", id) {
                    shown["calm"] = json!(true);
                }
                if read(&foe.health) {
                    shown["health"] = json!({"label": super::label(doc, "resources", &foe.health),
                                             "current": table.amount(&foe.health, id)});
                }
                shown
            })
        })
        .collect();
    if !foes.is_empty() {
        out.insert("foes".into(), json!(foes));
    }
    crate::powers::add_shown(&mut out, &book, kept, actor);
    crate::crafts::add_shown(&mut out, &book, kept, actor);
    crate::careers::add_shown(&mut out, &book, kept, actor);
    crate::bonds::add_shown(&mut out, &book, kept, actor);
    crate::body::add_shown(&mut out, &book, kept, actor);
    crate::telling::add_shown(&mut out, &book, kept);
    crate::scenes::add_shown(&mut out, &book, kept, actor);
    Some(Value::Object(out))
}
