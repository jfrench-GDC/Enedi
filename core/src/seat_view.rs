//! What one seat at a native table sees and may do.
//!
//! The desk's offers and the rules read the same view, built from the saved
//! campaign, so an action the desk shows as open is one the rules accept.

use serde_json::{json, Map, Value};

use crate::executor::py_key;
use crate::scenario_play;

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn by_id(node: &Value, key: &str) -> Map<String, Value> {
    rows(node, key)
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), row.clone())))
        .collect()
}

fn session_of(campaign: &Value) -> &Value {
    match &campaign["session"] {
        session @ Value::Object(_) => session,
        _ => campaign,
    }
}

/// The document the table plays, with its travel, talk and kit pages as actions.
pub(crate) fn document_of(campaign: &Value) -> Value {
    let document = [&campaign["document"], &campaign["session"]["document"]]
        .into_iter()
        .find(|document| document.is_object())
        .cloned()
        .unwrap_or_else(|| json!({"procedures": []}));
    if document["journeys"].is_null() {
        return document;
    }
    crate::journeys::expand(&document).unwrap_or(document)
}

/// Each character's own dice, when the book keeps them on the sheet.
fn read_dice(session: &mut Value, campaign: &Value) {
    for sheet in rows(&campaign["scenario"], "party") {
        let held = crate::symbol_dice::from_sheet(&session["document"], sheet);
        if let (Some(id), Some(dice)) = (sheet["id"].as_str().or(sheet["name"].as_str()), held) {
            if !session["dice"].is_object() {
                session["dice"] = json!({});
            }
            session["dice"][id] = dice;
        }
    }
}

fn write_dice(campaign: &mut Value) {
    let session = session_of(campaign);
    if crate::symbol_dice::kept_on_sheet(&session["document"]).is_none() {
        return;
    }
    let (document, dice) = (session["document"].clone(), session["dice"].clone());
    let party = campaign["scenario"]["party"].as_array_mut();
    for sheet in party.into_iter().flatten() {
        let id = sheet["id"].as_str().or(sheet["name"].as_str());
        let held = id.map_or(Value::Null, |id| dice[id].clone());
        crate::symbol_dice::onto_sheet(&document, &held, sheet);
    }
}

/// The number one character's sheet gives each resource bound to it.
///
/// A balance the table already holds stays, unless the author reads the sheet at
/// each action or keeps the number there. A number the sheet should give and does not is kept as the reason,
/// and only an action that reads it is refused.
pub fn read_sheets(session: &mut Value, campaign: &Value) -> Result<(), String> {
    read_dice(session, campaign);
    let document = &session["document"];
    let bound: Map<String, Value> = by_id(document, "resources")
        .into_iter()
        .filter(|(_, row)| !row["sheet"].is_null())
        .collect();
    if bound.is_empty() {
        return Ok(());
    }
    let mut values = session["values"].as_object().cloned().unwrap_or_default();
    let mut unread = Map::new();
    for sheet in rows(&campaign["scenario"], "party") {
        let Some(id) = sheet["id"].as_str().or(sheet["name"].as_str()) else {
            continue;
        };
        let key = |resource: &str| py_key(&[json!(id), json!(resource)]);
        let pending: Map<String, Value> = bound
            .iter()
            .filter(|(name, row)| {
                matches!(row["read"].as_str(), Some("execution" | "linked"))
                    || !values.contains_key(&key(name))
            })
            .map(|(name, row)| (name.clone(), row.clone()))
            .collect();
        // A name taken off the sheet takes its number with it.
        for (name, _) in pending.iter().filter(|(_, row)| row["each"] == true) {
            let table = format!("{}.", key(name).trim_end_matches("\"]"));
            values.retain(|held, _| !held.starts_with(&table));
        }
        let found = crate::sheet::read(&Value::Object(pending), sheet)?;
        for (name, value) in found["values"].as_object().into_iter().flatten() {
            values.insert(key(name), value.clone());
        }
        let missing = found["unread"].as_object().cloned().unwrap_or_default();
        for name in missing.keys() {
            values.remove(&key(name));
        }
        if !missing.is_empty() {
            unread.insert(id.into(), Value::Object(missing));
        }
    }
    session["values"] = Value::Object(values);
    session["unread"] = Value::Object(unread);
    Ok(())
}

/// Put the balances the author keeps on the sheet back on it, once an action ends.
pub fn write_sheets(campaign: &mut Value) -> Result<(), String> {
    write_dice(campaign);
    let session = session_of(campaign);
    let resources = by_id(&session["document"], "resources");
    if !resources.values().any(|row| row["read"] == "linked") {
        return Ok(());
    }
    let resources = Value::Object(resources);
    let values = session["values"].clone();
    let Some(party) = campaign["scenario"]["party"].as_array_mut() else {
        return Ok(());
    };
    for sheet in party {
        let Some(id) = sheet["id"].as_str().or(sheet["name"].as_str()) else {
            continue;
        };
        let held: Map<String, Value> = resources
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(name, row)| match row["each"] == true {
                true => crate::sheet::entries(row, name, sheet),
                false => vec![name.clone()],
            })
            .filter_map(|name| {
                let value = values.get(py_key(&[json!(id), json!(name)]))?;
                Some((name.clone(), value.clone()))
            })
            .collect();
        let changed = crate::sheet::write(&resources, sheet, &Value::Object(held))?;
        for (field, value) in changed.as_object().into_iter().flatten() {
            sheet[field] = value.clone();
        }
    }
    Ok(())
}

/// Where one character stands: where their own journey took them, or with the party.
fn stood(campaign: &Value, seat: &str) -> String {
    [
        &session_of(campaign)["journey"]["at"][seat],
        &campaign["current_location"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .find(|place| !place.is_empty())
    .unwrap_or("table")
    .to_string()
}

/// The party, and the people the scenario puts wherever one of them stands.
fn people(campaign: &Value) -> Vec<Value> {
    let party = &campaign["scenario"];
    let person = |id: &str, name: &str, kind: &str, place: &str, hidden: bool| {
        json!({"id": id, "name": name, "kind": kind, "alive": true, "present": true,
            "location": place, "hidden": hidden, "template": ""})
    };
    let mut places = vec![campaign["current_location"]
        .as_str()
        .unwrap_or("")
        .to_string()];
    let mut out: Vec<Value> = scenario_play::seats(campaign)
        .iter()
        .map(|id| {
            let name = rows(party, "party")
                .find(|row| row["id"] == id.as_str())
                .and_then(|row| row["name"].as_str())
                .unwrap_or(id);
            let place = stood(campaign, id);
            let mut row = person(id, name, "pc", &place, false);
            let sheet = rows(party, "party").find(|row| row["id"] == id.as_str());
            for (key, value) in sheet
                .map(crate::journeys::card)
                .as_ref()
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
            {
                row[key] = value.clone();
            }
            if !places.contains(&place) {
                places.push(place);
            }
            row
        })
        .collect();
    for place in &places {
        for row in scenario_play::people_at(campaign, place) {
            let id = row["id"].as_str().unwrap_or_default();
            if !id.is_empty() && !out.iter().any(|seen| seen["id"] == id) {
                let name = row["name"].as_str().unwrap_or(id);
                out.push(person(id, name, "npc", place, row["hidden"] == true));
            }
        }
        for (mut row, beaten) in scenario_play::foes_at(campaign, place) {
            if !out.iter().any(|seen| seen["id"] == row["id"]) {
                row["alive"] = json!(!beaten);
                out.push(row);
            }
        }
    }
    out
}

/// The saved journey, with who is here. The rules open it and move it on.
fn journey(campaign: &Value, session: &Value, people: &[Value]) -> Value {
    let mut journey = match &session["journey"] {
        kept @ Value::Object(_) => kept.clone(),
        _ => json!({}),
    };
    if journey["seed"].is_null() {
        journey["seed"] = match &campaign["seed"] {
            Value::Null => campaign["id"].clone(),
            seed => json!(seed.to_string()),
        };
    }
    journey["cast"] = people
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), row.clone())))
        .collect::<Map<_, _>>()
        .into();
    if let Some(found) = campaign["progress"]["held"].as_object() {
        if !found.is_empty() {
            journey["found"] = json!(found);
        }
    }
    journey
}

/// What the rules start an action from.
pub fn session(campaign: &Value, session: &Value) -> Result<Value, String> {
    let mut session = session.clone();
    read_sheets(&mut session, campaign)?;
    if !session["document"]["journeys"].is_null() {
        session["journey"] = journey(campaign, &session, &people(campaign));
    }
    Ok(session)
}

/// The view the rules check an action against. Only the enemy it is aimed at may
/// stand beside the party, so an effect on everyone stays on the players.
pub fn command_view(campaign: &Value, seat: &str, target: &str) -> Result<Value, String> {
    let mut view = view(campaign, seat, "pc", &Value::Null)?;
    if let Some(seats) = view["seats"].as_array_mut() {
        seats.retain(|row| row["kind"] == "pc" || row["id"] == target);
    }
    Ok(view)
}

/// What one seat may read and do. `kind` is `pc` or `gm`.
pub fn view(campaign: &Value, seat: &str, kind: &str, pending: &Value) -> Result<Value, String> {
    let document = document_of(campaign);
    let mut kept = session_of(campaign).clone();
    kept["document"] = document;
    let mut kept = session(campaign, &kept)?;
    let document = kept["document"].take();
    let list = |key: &str| document.get(key).cloned().unwrap_or(json!([]));
    let held = |key: &str, empty: Value| match &kept[key] {
        Value::Null => empty,
        value => value.clone(),
    };
    let mut procedures = list("procedures");
    for row in procedures.as_array_mut().into_iter().flatten() {
        if row["player_action"].is_null() {
            row["player_action"] = json!(true);
        }
        if row["label"].is_null() {
            row["label"] = row["id"].clone();
        }
    }
    // Before a character's first action their piles hold what the rules deal them.
    let mut piles = kept["zones"].as_object().cloned().unwrap_or_default();
    crate::piles::seed_personal(&document, &mut piles, seat);
    let people = people(campaign);
    // A blow may be aimed at an enemy, so those stand beside the party here.
    let seats: Vec<&Value> = people.iter().filter(|row| row["kind"] != "npc").collect();
    let present = seats
        .iter()
        .any(|row| row["id"] == seat && row["kind"] == "pc");
    let here = stood(campaign, seat);
    let resources = by_id(&document, "resources");
    let profile: Map<String, Value> = by_id(&document, "values")
        .into_iter()
        .map(|(id, row)| (id, row["initial"].clone()))
        .collect();
    let mut view = json!({
        "actor": seat, "kind": kind, "present": present, "alive": true, "down": false,
        "ends": true, "ended": scenario_play::over(campaign), "pending": pending, "location": here,
        "seats": seats, "scene_actors": people,
        "procedures": procedures, "instruments": list("instruments"),
        "resources": resources, "tracks": by_id(&document, "tracks"),
        "zones": piles, "zone_meta": list("zones"),
        "cards": crate::piles::seed_cards(&crate::piles::live_doc(&document, &kept["cards"])),
        "presents": document["presents"], "dice": held("dice", json!({})),
        "pool": held("pool", json!({})), "blows": held("blows", json!({})),
        "wounds": held("wounds", json!({})), "values": held("values", json!({})),
        "unread": held("unread", json!({})), "conditions": held("conditions", json!([])),
        "condition_meta": list("conditions"), "profile": profile,
        "known_facts": known_facts(campaign, seat),
        "scenario_facts": scenario_play::fact_ids(campaign),
        "done_procs": held("done_procs", json!([])),
    });
    if !document["journeys"].is_null() {
        view["journeys"] = document["journeys"].clone();
        view["journey"] = kept["journey"].clone();
    }
    // The one number that decides whether a character is still up.
    let health = rows(&document, "resources").find(|row| crate::sheet::is_health(row));
    let out_at = health.map_or(0, |row| row["out_at"].as_i64().unwrap_or(0));
    if let Some(id) = health.and_then(|row| row["id"].as_str()) {
        if present && view["unread"][seat][id].is_null() {
            let up = crate::offers::amount(&view, id, seat) > out_at;
            view["alive"] = json!(up);
            view["down"] = json!(!up);
        }
    }
    Ok(view)
}

/// The scenario facts one seat knows.
pub fn known_facts(campaign: &Value, seat: &str) -> Vec<Value> {
    rows(campaign, "facts")
        .filter(|row| rows(row, "known_by").any(|name| name == seat))
        .map(|row| row["id"].clone())
        .collect()
}

/// Stand the party where its journey ended, once every traveller is there.
pub fn keep_journey(campaign: &mut Value) {
    let mut places = scenario_play::seats(campaign)
        .into_iter()
        .map(|seat| stood(campaign, &seat));
    let Some(place) = places.next() else {
        return;
    };
    let known = rows(scenario_play::document(campaign), "locations").any(|row| row["id"] == place);
    if known && places.all(|other| other == place) {
        scenario_play::stand(campaign, &place);
    }
}
