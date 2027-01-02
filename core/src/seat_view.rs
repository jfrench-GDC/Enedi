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

/// Names each procedure, and says which ones a player may press.
pub(crate) fn stamp_player_actions(document: &mut Value) {
    let Some(rows) = document.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    // A rulebook that marks any action leaves the rest as helpers.
    let marked = rows.iter().any(|row| row.get("player_action").is_some());
    for row in rows {
        if !marked && row.get("player_action").is_none() {
            row["player_action"] = json!(true);
        }
        if row.get("label").is_none() {
            if let Some(id) = row.get("id").cloned() {
                row["label"] = id;
            }
        }
    }
}

fn session_of(campaign: &Value) -> &Value {
    crate::session_host::begun(campaign).unwrap_or(campaign)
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
            let sheet = rows(party, "party").find(|row| row["id"] == id.as_str());
            let name = sheet.and_then(|row| row["name"].as_str()).unwrap_or(id);
            let hidden = sheet.is_some_and(|row| row["hidden"] == true);
            let place = stood(campaign, id);
            let mut row = person(id, name, "pc", &place, hidden);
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

/// Whether a character is still up, by the one number that decides it. `None`
/// when the rules have no such number or their sheet does not say.
fn up(view: &Value, seat: &str) -> Option<bool> {
    let resources = view["resources"].as_object()?;
    let (id, row) = resources
        .iter()
        .find(|(_, row)| crate::sheet::is_health(row))?;
    let out_at = row["out_at"].as_i64().unwrap_or(0);
    view["unread"][seat][id]
        .is_null()
        .then(|| crate::offers::amount(view, id, seat) > out_at)
}

/// What this table's chance goes by.
fn seed(campaign: &Value) -> Value {
    match &campaign["seed"] {
        Value::Null => match &campaign[crate::session_host::LOT] {
            Value::Null => campaign["id"].clone(),
            lot => lot.clone(),
        },
        seed => json!(seed.to_string()),
    }
}

/// The saved journey, with who is here. The rules open it and move it on.
fn journey(campaign: &Value, session: &Value, people: &[Value]) -> Value {
    let mut journey = match &session["journey"] {
        kept @ Value::Object(_) => kept.clone(),
        _ => json!({}),
    };
    if journey["seed"].is_null() {
        journey["seed"] = seed(campaign);
    }
    if let Some(variant) = campaign["scenario"]["variant"].as_str() {
        journey["variant"] = json!(variant);
    }
    let modules = crate::modules::chosen(&campaign["scenario"]);
    if !modules.is_empty() {
        journey["modules"] = json!(modules);
    }
    // Nobody waits on a foe that only the fallen face.
    let state = json!({"resources": by_id(&session["document"], "resources"),
        "values": session["values"], "unread": session["unread"]});
    let standing = |row: &Value| {
        let mut row = row.clone();
        if row["kind"] == "pc" && up(&state, row["id"].as_str().unwrap_or("")) == Some(false) {
            row["alive"] = json!(false);
        }
        row
    };
    journey["cast"] = people
        .iter()
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), standing(row))))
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
    } else if !session["document"]["setup"]["modules"].is_null() {
        // A rule reads them from here, in a book with no journeys too.
        session["journey"] = json!({"modules": crate::modules::chosen(&campaign["scenario"])});
    }
    let document = &session["document"];
    let teams = crate::teams::used(document);
    if teams
        || crate::questions::used(document)
        || crate::turns::used(document)
        || crate::scoring::used(document)
        || crate::selection::used(document)
    {
        let seats = scenario_play::seats(campaign);
        let seed = seed(campaign).to_string();
        let seats = crate::setup::seated(&session["document"], &seed, &seats);
        let mut seating = crate::seats::seating(&session["seating"], &seats);
        crate::teams::start(&session["document"], &mut seating, &seed, &seats);
        crate::teams::mark_piles(&mut session["document"], &seating);
        session["seating"] = seating;
    }
    if crate::boards::play::used(&session["document"]) {
        let seats = scenario_play::seats(campaign);
        session["boards"] =
            crate::boards::play::deal(&session["document"], &session["boards"], &seats);
    }
    if !session["pause"].is_object() {
        session = crate::executor::rank_turn(session)?;
    }
    Ok(crate::executor::fresh_question(session))
}

/// Who sits at a table whose book has teams, roles or characters that change
/// hands. `Null` for any other book.
pub fn seating(campaign: &Value) -> Value {
    let document = document_of(campaign);
    if !crate::teams::used(&document) {
        return Value::Null;
    }
    let mut kept = session_of(campaign).clone();
    kept["document"] = document;
    session(campaign, &kept).map_or(Value::Null, |kept| kept["seating"].clone())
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
    let mut stamped = json!({ "procedures": list("procedures") });
    stamp_player_actions(&mut stamped);
    let procedures = stamped["procedures"].take();
    // Before a character's first action they hold what the rules deal them.
    let dealt = |key: &str| kept[key].as_object().cloned();
    let mut piles = dealt("zones").unwrap_or_else(|| crate::staged::shared_piles(&document));
    crate::piles::seed_personal(&document, &mut piles, seat);
    let [mut dice, mut pool, mut blows] =
        ["dice", "pool", "blows"].map(|key| dealt(key).unwrap_or_default());
    crate::staged::dice(&document, &mut dice, seat);
    crate::staged::pool(&document, &mut pool, seat);
    crate::staged::blows(&document, &mut blows, seat);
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
        "presents": document["presents"], "dice": dice, "pool": pool, "blows": blows,
        "wounds": held("wounds", json!({})), "values": held("values", json!({})),
        "unread": held("unread", json!({})), "conditions": held("conditions", json!([])),
        "condition_meta": list("conditions"), "profile": profile,
        "known_facts": known_facts(campaign, seat),
        "scenario_facts": scenario_play::fact_ids(campaign),
        "done_procs": held("done_procs", json!([])),
    });
    if campaign["layout"]["player"].is_object() {
        view["layout"] = campaign["layout"]["player"].clone();
    }
    if !document["journeys"].is_null() {
        view["journeys"] = document["journeys"].clone();
        view["journey"] = kept["journey"].clone();
    }
    if view["pending"]["pause"]["pick"].is_object() && kept["pause"]["pick"].is_object() {
        view["pending"]["pause"] = kept["pause"].clone();
    }
    for part in ["derived", "modifiers", "pots"] {
        if !document[part].is_null() {
            view[part] = document[part].clone();
        }
    }
    if !document["setup"]["modules"].is_null() {
        view["modules"] = json!({"rows": document["setup"]["modules"],
            "modules": crate::modules::chosen(&campaign["scenario"])});
    }
    if crate::turns::used(&document) {
        view["turns"] = document["turns"].clone();
    }
    if crate::turns::used(&document) || crate::teams::used(&document) {
        view["table"] = document["table"].clone();
        view["seating"] = match kind {
            "gm" => kept["seating"].clone(),
            _ => crate::teams::seen(&document, &kept["seating"], seat),
        };
    }
    if crate::scoring::used(&document) {
        let reads = (kind != "gm").then_some(seat);
        view["score"] = score(kept.clone(), &document, &view["seats"], reads)?;
    }
    if kept["sealed"].is_object() {
        view["sealed"] = crate::commitments::left(&kept["sealed"]);
    }
    if crate::boards::play::used(&document) {
        view["boards"] = document["boards"].clone();
        view["on_boards"] = match kind {
            "gm" => kept["boards"].clone(),
            _ => crate::boards::unseen::seen(&document, &kept["boards"], seat),
        };
    }
    if crate::card_play::used(&document) {
        view["tricks"] = document["tricks"].clone();
    }
    for part in ["seats", "scene_actors"] {
        for at in 0..view[part].as_array().map_or(0, Vec::len) {
            let row = &view[part][at];
            let fallen =
                row["kind"] == "pc" && up(&view, row["id"].as_str().unwrap_or("")) == Some(false);
            if fallen {
                view[part][at]["alive"] = json!(false);
            }
        }
    }
    if let Some(up) = present.then(|| up(&view, seat)).flatten() {
        view["alive"] = json!(up);
        view["down"] = json!(!up);
    }
    let mut whole = crate::whole::actions(&document).peekable();
    if present && !kept["pause"].is_object() && whole.peek().is_some() {
        // Only what this player can see of the table goes into what they are told.
        kept["document"] = document.clone();
        kept["seats"] = view["seats"].clone();
        kept["facts"] = view["known_facts"].clone();
        let stuck = whole.filter(|row| {
            let alone = !crate::offers::target_use(&document, row).another;
            alone && row["player_action"] == true && !crate::executor::can_finish(&kept, row, seat)
        });
        view["unfinished"] = stuck.map(|row| row["id"].clone()).collect();
    }
    Ok(view)
}

/// The score as one seat reads it, or whoever runs the table when `reads` is empty.
pub(crate) fn score(
    mut session: Value,
    document: &Value,
    names: &Value,
    reads: Option<&str>,
) -> Result<Value, String> {
    let kept = session[crate::scoring::KEPT].clone();
    let sheet = match kept["settled"].is_null() {
        true => {
            session["document"] = document.clone();
            crate::executor::score_now(session.clone())?
        }
        false => Value::Null,
    };
    let mut score = crate::scoring::shown(document, &kept, &sheet, names, reads);
    if score[crate::matches::KEPT].is_object() {
        let seats: Vec<String> = rows(&json!({ "seats": names }), "seats")
            .filter_map(|row| row["id"].as_str().map(str::to_string))
            .collect();
        let first = session["seating"]["order"][0].as_str().unwrap_or("");
        let series = &kept[crate::matches::KEPT];
        score[crate::matches::KEPT]["hand"] =
            crate::matches::now(document, series, &seats, first, !kept["settled"].is_null());
    }
    Ok(score)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn campaign(document: Value, party: Value) -> Value {
        let seats: Vec<Value> = rows(&json!({ "party": party }), "party")
            .map(|row| row["id"].clone())
            .collect();
        json!({"id": "t", "seed": 7, "current_location": "hall", "seats": seats,
            "document": document, "scenario": {"party": party}})
    }

    fn seen(campaign: &Value, seat: &str) -> Value {
        view(campaign, seat, "pc", &Value::Null).unwrap()
    }

    #[test]
    fn a_new_table_shows_what_the_rulebook_deals() {
        let document = json!({"version": 1, "procedures": [],
            "zones": [{"id": "river", "initial": ["rumour"]}],
            "dice": [{"id": "iron", "faces": [{}]}], "pool": {"Brawn": 1},
            "blows": [{"id": "incoming", "face": 9, "to_hit": 2, "ac": 10, "defence": 0}]});
        let party = json!([{"id": "ada", "name": "Ada"}, {"id": "bo", "name": "Bo"}]);
        let view = seen(&campaign(document.clone(), party.clone()), "ada");
        assert_eq!(view["zones"]["river"], json!(["rumour"]));
        assert_eq!(view["dice"]["ada"], document["dice"]);
        assert_eq!(view["pool"]["ada"], json!({"Brawn": 1}));
        assert_eq!(view["blows"]["ada"]["incoming"]["would_hit"], json!(true));

        // What was spent since is not dealt again.
        let mut later = campaign(document, party);
        later["session"] = json!({"zones": {"river": []}, "pool": {"ada": {}}});
        let view = seen(&later, "ada");
        assert_eq!(view["zones"]["river"], json!([]));
        assert_eq!(view["pool"]["ada"], json!({}));
    }

    #[test]
    fn a_hidden_companion_is_marked_hidden() {
        let party = json!([{"id": "ada"}, {"id": "bo", "hidden": true}]);
        let view = seen(
            &campaign(json!({"version": 1, "procedures": []}), party),
            "ada",
        );
        let hidden: Vec<&Value> = rows(&view, "seats").map(|row| &row["hidden"]).collect();
        assert_eq!(hidden, [&json!(false), &json!(true)]);
    }

    #[test]
    fn a_fallen_hero_does_not_hold_up_the_fight() {
        let document = json!({"version": 1, "procedures": [], "journeys": {"version": 1},
            "resources": [{"id": "hp", "owner": "personal", "min": 0, "max": 9, "initial": 9,
                "sheet": {"hp": true}}]});
        let party = json!([{"id": "ada", "hp": 0}, {"id": "bo", "hp": 4}]);
        let campaign = campaign(document, party);
        let started = session(&campaign, &json!({"document": campaign["document"]})).unwrap();
        assert_eq!(started["journey"]["cast"]["ada"]["alive"], json!(false));
        assert_eq!(started["journey"]["cast"]["bo"]["alive"], json!(true));
    }

    #[test]
    fn a_fallen_hero_cannot_be_aimed_at() {
        let document = json!({"version": 1, "procedures": [], "resources": [
            {"id": "hp", "owner": "personal", "min": 0, "max": 9, "initial": 9,
                "sheet": {"hp": true}}]});
        let party = json!([{"id": "ada", "hp": 4}, {"id": "bo", "hp": 0}]);
        let view = seen(&campaign(document, party), "ada");
        for part in ["seats", "scene_actors"] {
            let up: Vec<&Value> = rows(&view, part).map(|row| &row["alive"]).collect();
            assert_eq!(up, [&json!(true), &json!(false)], "{part}");
        }
    }

    #[test]
    fn a_helper_beside_marked_actions_is_not_offered_to_players() {
        let shown = |rules: Value| {
            let document = json!({"version": 1, "procedures": rules});
            let view = seen(&campaign(document, json!([{"id": "ada"}])), "ada");
            rows(&view, "procedures")
                .map(|row| row["player_action"] == true)
                .collect::<Vec<_>>()
        };
        let marked = json!([{"id": "open", "player_action": true}, {"id": "mend"}]);
        assert_eq!(shown(marked), [true, false]);
        // A rulebook that marks nothing offers everything it holds.
        assert_eq!(shown(json!([{"id": "open"}, {"id": "mend"}])), [true, true]);
    }
}
