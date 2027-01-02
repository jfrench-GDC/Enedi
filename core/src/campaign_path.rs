//! Going on from one scenario to the next.
//!
//! The rulebook says what lasts between scenarios, in `lasting`. An adventure
//! says where play can go once it is over, in `play.next`. Only what the book
//! names goes along, so a new campaign and the other branches stay as they were.
//!
//! The campaign keeps the way it came under `path`: each scenario that is over,
//! and the `bag` it set out with, so that the scenario can be played again from
//! the same start. Players are never sent either.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::piles;
use crate::scoring::Faults;

/// Where a campaign keeps the way it came.
pub const KEPT: &str = "path";

const LASTING_KEYS: [&str; 7] = [
    "numbers",
    "piles",
    "conditions",
    "abilities",
    "kit",
    "people",
    "retired",
];
const PILE_KEYS: [&str; 2] = ["pile", "from"];
const NEXT_KEYS: [&str; 6] = ["id", "to", "label", "after", "needs", "who"];
/// The results that a path can wait for, beside the endings the book names.
pub const RESULTS: [&str; 3] = ["won", "lost", "ended"];

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value[key].as_array().map_or(&[], Vec::as_slice)
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn names(value: &Value, key: &str) -> Vec<String> {
    let found = rows(value, key).iter().filter_map(Value::as_str);
    found.map(str::to_string).collect()
}

fn found<'a>(value: &'a Value, list: &str, id: &str) -> Option<&'a Value> {
    rows(value, list).iter().find(|row| row["id"] == id)
}

/// The paths an adventure lists.
pub fn paths(scenario: &Value) -> &[Value] {
    rows(&scenario["play"], "next")
}

/// Whether a name can be that of a scenario in the library.
fn file_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ' ');
    !name.trim().is_empty() && !name.starts_with('.') && name.chars().all(plain)
}

/// What is wrong with what a book says lasts, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let lasting = &document["lasting"];
    if lasting.is_null() {
        return out;
    }
    let Some(keys) = lasting.as_object() else {
        out.push(("lasting".into(), "say what goes on to the next scenario"));
        return out;
    };
    for key in keys
        .keys()
        .filter(|key| !LASTING_KEYS.contains(&key.as_str()))
    {
        out.push((format!("lasting.{key}"), "this page has no such field"));
    }
    for key in ["abilities", "kit", "people", "retired"] {
        if !lasting[key].is_null() && !lasting[key].is_boolean() {
            out.push((format!("lasting.{key}"), "choose yes or no"));
        }
    }
    for (slot, id) in names(lasting, "numbers").iter().enumerate() {
        if found(document, "resources", id).is_none() && found(document, "tracks", id).is_none() {
            let text = "the book has no such number. Choose another";
            out.push((format!("lasting.numbers.{slot}"), text));
        }
    }
    for (slot, id) in names(lasting, "conditions").iter().enumerate() {
        if found(document, "conditions", id).is_none() {
            let text = "the book has no such condition. Choose another";
            out.push((format!("lasting.conditions.{slot}"), text));
        }
    }
    let mut used = BTreeSet::new();
    for (slot, row) in rows(lasting, "piles").iter().enumerate() {
        let at = format!("lasting.piles.{slot}");
        for key in row.as_object().into_iter().flat_map(Map::keys) {
            if !PILE_KEYS.contains(&key.as_str()) {
                out.push((format!("{at}.{key}"), "this page has no such field"));
            }
        }
        let kept = piles::zone_meta(document, text(row, "pile"));
        if kept.is_none() {
            out.push((at.clone(), "the book has no such pile. Choose another"));
        }
        if !used.insert(text(row, "pile").to_string()) {
            out.push((at.clone(), "this pile is listed twice"));
        }
        for from in names(row, "from") {
            let Some(zone) = piles::zone_meta(document, &from) else {
                let text = "the book has no such pile. Choose another";
                out.push((format!("{at}.from"), text));
                continue;
            };
            if !used.insert(from) {
                out.push((format!("{at}.from"), "this pile is listed twice"));
            }
            if kept.is_some_and(piles::personal) && !piles::personal(zone) {
                let text = "cards that everyone shares cannot go to one player's pile";
                out.push((format!("{at}.from"), text));
            }
        }
    }
    out
}

/// What is wrong with the form of the paths an adventure lists.
pub fn misshapen(scenario: &Value) -> Vec<String> {
    let next = &scenario["play"]["next"];
    if next.is_null() {
        return Vec::new();
    }
    let Some(list) = next.as_array() else {
        return vec!["what comes next must be a list of scenarios".into()];
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (slot, row) in list.iter().enumerate() {
        let mut fault = |text: &str| out.push(format!("what comes next, {}: {text}", slot + 1));
        let Some(keys) = row.as_object() else {
            fault("say which scenario it goes to");
            continue;
        };
        for key in keys.keys().filter(|key| !NEXT_KEYS.contains(&key.as_str())) {
            fault(&format!("a path has no field \"{key}\""));
        }
        let id = text(row, "id");
        if id.is_empty() || !seen.insert(id) {
            fault("each path needs an id of its own");
        }
        if !file_name(text(row, "to")) {
            fault("choose the scenario it goes to");
        }
        if !matches!(text(row, "who"), "" | "anyone" | "everyone") {
            fault("say who has to meet it");
        }
        for need in rows(row, "needs") {
            let compares = crate::scoring::COMPARES.contains(&text(need, "is"));
            if need["count"].is_null() || !compares || !need["than"].is_i64() {
                fault("a condition compares one number with another");
            }
        }
    }
    out
}

/// The first number that a path asks for and these rules lack.
pub(crate) fn missing(document: &Value, scenario: &Value) -> Option<String> {
    let needs = paths(scenario).iter().flat_map(|row| rows(row, "needs"));
    let mut asked = needs.filter_map(|need| need["count"]["ref"].as_str()?.split_once('.'));
    let gone = asked.find(|(kind, id)| match *kind {
        "resource" => found(document, "resources", id).is_none(),
        "track" => found(document, "tracks", id).is_none(),
        _ => false,
    });
    gone.map(|(_, id)| id.to_string())
}

/// Take the way a campaign came out of what players are sent.
pub fn hide(campaign: &mut Value) {
    if let Some(all) = campaign.as_object_mut() {
        all.remove(KEPT);
    }
}

/// The paths that are open from a scenario that is over.
pub fn open(campaign: &Value) -> Result<Vec<Value>, String> {
    let listed = paths(&campaign["scenario"]);
    if listed.is_empty() || !crate::scenario_play::over(campaign) || !campaign["pending"].is_null()
    {
        return Ok(Vec::new());
    }
    let session = &campaign["session"];
    let ending = text(&session[crate::scoring::KEPT]["settled"], "ending");
    let fits = |row: &&Value| {
        let after = names(row, "after");
        let mut results = [text(campaign, "status"), ending, text(session, "ended")].into_iter();
        after.is_empty() || results.any(|one| !one.is_empty() && after.iter().any(|id| id == one))
    };
    let listed: Vec<Value> = listed.iter().filter(fits).cloned().collect();
    if !listed.iter().any(|row| !rows(row, "needs").is_empty()) {
        return Ok(listed);
    }
    let seats = crate::scenario_play::seats(campaign);
    let mut session = session.clone();
    if !session["document"].is_object() {
        session["document"] = campaign["document"].clone();
    }
    let met = crate::executor::needs_now(session, &seats, &listed)?;
    let open = listed.into_iter().zip(met).filter(|(row, met)| {
        let plain = rows(row, "needs").is_empty();
        plain || (!met.is_empty() && (row["who"] != "everyone" || met.len() == seats.len()))
    });
    Ok(open.map(|(row, _)| row).collect())
}

/// Whose a stored number, pile or list is, and what it is a number or pile of.
fn owned(key: &str) -> (String, String) {
    let parts: Vec<Value> = serde_json::from_str(key).unwrap_or_default();
    let part = |at: usize| parts.get(at).and_then(Value::as_str).unwrap_or("");
    match (part(0), parts.len()) {
        // A clock that one character keeps is `["track", id, character]`.
        ("track", 3) => (part(2).into(), part(1).into()),
        ("track", _) => ("".into(), part(1).into()),
        _ => (part(0).into(), part(1).into()),
    }
}

/// Put shuffled cards in an order that nobody at the table can know.
fn shuffle(cards: &mut [Value], seed: u64, key: &str) {
    use sha2::{Digest, Sha256};
    for index in (1..cards.len()).rev() {
        let hash = Sha256::digest(format!("{seed}\u{1f}{key}\u{1f}{index}"));
        let word = hash
            .iter()
            .take(8)
            .fold(0u64, |n, byte| n << 8 | u64::from(*byte));
        cards.swap(index, (word % (index as u64 + 1)) as usize);
    }
}

/// A number for [`pack`] to shuffle by, out of any text.
pub(crate) fn number_of(text: &str) -> u64 {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(text);
    let bytes = hash.iter().take(8);
    bytes.fold(0u64, |n, byte| n << 8 | u64::from(*byte))
}

/// What a campaign takes along from a scenario that is over. Somebody who sat
/// this one out keeps what they came with.
pub fn pack(campaign: &Value, seed: u64) -> Value {
    let session = &campaign["session"];
    let document = match campaign["document"].is_object() {
        true => &campaign["document"],
        false => &session["document"],
    };
    let lasting = &document["lasting"];
    let before = &campaign[KEPT]["bag"];
    let here = crate::scenario_play::seats(campaign);
    let away: Vec<String> = names(before, "seats")
        .into_iter()
        .filter(|seat| !here.contains(seat))
        .collect();

    let mut values = Map::new();
    let numbers = names(lasting, "numbers");
    for (key, value) in session["values"].as_object().into_iter().flatten() {
        let name = owned(key).1;
        let named = |id: &String| {
            name == *id
                || name
                    .strip_prefix(id.as_str())
                    .is_some_and(|rest| rest.starts_with('.'))
        };
        if numbers.iter().any(named) {
            values.insert(key.clone(), value.clone());
        }
    }

    let mut held = session["zones"]
        .as_object()
        .cloned()
        .unwrap_or_else(|| crate::staged::shared_piles(document));
    for seat in &here {
        piles::seed_personal(document, &mut held, seat);
    }
    let held = Value::Object(held);
    let mut zones = Map::new();
    for row in rows(lasting, "piles") {
        let pile = text(row, "pile");
        let own = piles::zone_meta(document, pile).is_some_and(piles::personal);
        let owners = if own {
            here.clone()
        } else {
            vec![String::new()]
        };
        for owner in owners {
            let key = piles::pile_key(document, pile, &owner);
            let stored = held.as_object();
            let take = |zone: &str, actor: &str| -> Vec<Value> {
                let key = stored.map(|held| piles::stored_key(document, held, zone, actor));
                let cards = key.as_deref().map_or(&[][..], |key| rows(&held, key));
                cards
                    .iter()
                    .map(|card| json!(piles::card_id(card)))
                    .collect()
            };
            let mut cards = take(pile, &owner);
            let from = names(row, "from");
            for zone in &from {
                let theirs = piles::zone_meta(document, zone).is_some_and(piles::personal);
                match theirs && !own {
                    true => here.iter().for_each(|seat| cards.extend(take(zone, seat))),
                    false => cards.extend(take(zone, &owner)),
                }
            }
            if !from.is_empty() {
                shuffle(&mut cards, seed, &key);
            }
            zones.insert(key, json!(cards));
        }
    }

    // The cards of a module lie in the pile that it put them in. Where that pile goes
    // on, they are there already. Where it begins again, they come out of their box.
    let mut modules = crate::modules::chosen(&campaign["scenario"]);
    modules.extend(crate::modules::chosen(&session["journey"]));
    for (from, into) in crate::modules::brings(document, &modules) {
        let goes_on = rows(lasting, "piles")
            .iter()
            .any(|row| text(row, "pile") == into || names(row, "from").iter().any(|id| id == into));
        let from = piles::pile_key(document, from, "");
        if goes_on {
            zones.entry(from).or_insert_with(|| json!([]));
        } else {
            zones.remove(&from);
        }
    }

    let mut abilities = Map::new();
    if lasting["abilities"] == true {
        abilities = session["unlocked"].as_object().cloned().unwrap_or_default();
    }
    let lists = names(lasting, "conditions");
    let mut conditions: Vec<Value> = rows(session, "conditions").to_vec();
    conditions.retain(|row| lists.iter().any(|id| row["id"] == id.as_str()));
    let mut items = Vec::new();
    if lasting["kit"] == true {
        items = rows(&session["journey"], "items").to_vec();
    }
    let mut party = Vec::new();
    if lasting["people"] == true {
        party = rows(&campaign["scenario"], "party").to_vec();
    }

    // What the absent came with waits for them.
    let waits = |owner: &str| away.iter().any(|seat| seat == owner);
    for (key, value) in before["values"].as_object().into_iter().flatten() {
        if waits(&owned(key).0) {
            values.insert(key.clone(), value.clone());
        }
    }
    for (key, cards) in before["zones"].as_object().into_iter().flatten() {
        if key.split_once('/').is_some_and(|(owner, _)| waits(owner)) {
            zones.insert(key.clone(), cards.clone());
        }
    }
    for (owner, list) in before["abilities"].as_object().into_iter().flatten() {
        if waits(owner) {
            abilities.insert(owner.clone(), list.clone());
        }
    }
    let theirs = |key: &str| {
        let kept = rows(before, key).iter();
        kept.filter(|row| waits(text(row, "owner")))
            .cloned()
            .collect::<Vec<_>>()
    };
    conditions.extend(theirs("conditions"));
    items.extend(theirs("items"));

    // A card that was made or changed in play goes on as it is now.
    let carried: BTreeSet<String> = zones
        .values()
        .flat_map(|cards| cards.as_array().into_iter().flatten())
        .map(piles::card_id)
        .collect();
    let mut cards = rows(before, "cards").to_vec();
    for row in rows(session, "cards") {
        piles::upsert_card(&mut cards, row.clone());
    }
    cards.retain(|row| carried.contains(&piles::card_id(row)));

    let facts = rows(campaign, "facts")
        .iter()
        .filter(|row| !rows(row, "known_by").is_empty());
    let facts =
        facts.map(|row| json!({"id": row["id"], "text": row["text"], "known_by": row["known_by"]}));
    // People remember what they learned in the scenarios before this one too.
    let mut known: Vec<Value> = facts.collect();
    for row in rows(before, "facts") {
        if !known
            .iter()
            .any(|now| now["id"] == row["id"] && now["text"] == row["text"])
        {
            known.push(row.clone());
        }
    }
    // Whoever left the game for good is still out, and so is who left it before.
    let mut retired = names(before, "retired");
    if lasting["retired"] == true {
        retired.extend(crate::teams::out(&session["seating"]));
        retired.sort();
        retired.dedup();
    }
    let seats: Vec<String> = here.into_iter().chain(away).collect();
    let mut bag = json!({"seats": seats, "values": values, "zones": zones, "cards": cards,
        "abilities": abilities, "conditions": conditions, "items": items, "party": party,
        "facts": known});
    if !retired.is_empty() {
        bag["retired"] = json!(retired);
    }
    bag
}

/// The characters who go on in place of the ones a scenario was written with.
pub fn travellers(bag: &Value, scenario: &mut Value) {
    let party = rows(bag, "party");
    if party.is_empty() {
        return;
    }
    let places: BTreeSet<&str> = rows(scenario, "locations")
        .iter()
        .map(|row| text(row, "id"))
        .collect();
    let mut party = party.to_vec();
    for sheet in &mut party {
        let known = names(sheet, "known_places");
        if !known.is_empty() {
            let known: Vec<String> = known
                .into_iter()
                .filter(|id| places.contains(id.as_str()))
                .collect();
            sheet["known_places"] = json!(known);
        }
    }
    scenario["party"] = json!(party);
}

/// Take the cards that came along out of the piles the new scenario lays out, so
/// that no card is in two places.
fn without(fresh: &mut Map<String, Value>, carried: &Map<String, Value>) {
    let mut count: BTreeMap<String, i64> = BTreeMap::new();
    let mut add = |piles: &Value, by: i64| {
        for card in piles.as_array().into_iter().flatten() {
            *count.entry(piles::card_id(card)).or_default() += by;
        }
    };
    for (key, cards) in carried {
        add(cards, 1);
        // What such a pile begins with was never anywhere else.
        add(&fresh[key], -1);
    }
    for (key, cards) in fresh
        .iter_mut()
        .filter(|(key, _)| !carried.contains_key(*key))
    {
        let _ = key;
        if let Some(cards) = cards.as_array_mut() {
            cards.retain(|card| match count.get_mut(&piles::card_id(card)) {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    false
                }
                _ => true,
            });
        }
    }
}

/// Put what came along into a scenario that is about to begin. An error names
/// what does not fit, and then neither campaign changes.
pub fn unpack(bag: &Value, mut fresh: Value) -> Result<Value, String> {
    let document = fresh["document"].clone();
    let seats = crate::scenario_play::seats(&fresh);
    let all = names(bag, "seats");
    // Somebody who is not in this scenario keeps their things for later.
    let sits = |owner: &str| {
        !all.iter().any(|seat| seat == owner) || seats.iter().any(|seat| seat == owner)
    };
    let mut session = Map::new();

    let mut values = Map::new();
    for (key, value) in bag["values"].as_object().into_iter().flatten() {
        let (owner, name) = owned(key);
        if !sits(&owner) {
            continue;
        }
        let id = name.split('.').next().unwrap_or("");
        let row = found(&document, "resources", &name)
            .or_else(|| found(&document, "resources", id))
            .or_else(|| found(&document, "tracks", &name));
        let Some(row) = row else {
            return Err(format!(
                "The rules of that scenario have no \"{name}\", which goes along."
            ));
        };
        let held = value.as_i64().map(|number| {
            let low = row["min"].as_i64().unwrap_or(i64::MIN);
            number.min(row["max"].as_i64().unwrap_or(i64::MAX)).max(low)
        });
        values.insert(key.clone(), held.map_or(value.clone(), |held| json!(held)));
    }
    if !values.is_empty() {
        session.insert("values".into(), json!(values));
    }

    let carried = bag["zones"].as_object().into_iter().flatten();
    let carried: Map<String, Value> = carried
        .filter(|(key, _)| key.split_once('/').is_none_or(|(owner, _)| sits(owner)))
        .map(|(key, cards)| (key.clone(), cards.clone()))
        .collect();
    let live = piles::live_doc(&document, &bag["cards"]);
    for (key, cards) in &carried {
        let pile = key.split_once('/').map_or(key.as_str(), |(_, pile)| pile);
        if piles::zone_meta(&document, pile).is_none() {
            return Err(format!(
                "The rules of that scenario have no pile \"{pile}\", which goes along."
            ));
        }
        for card in cards.as_array().into_iter().flatten().map(piles::card_id) {
            if piles::card_meta(&live, &card).is_none() {
                return Err(format!(
                    "The rules of that scenario have no card \"{card}\", which goes along."
                ));
            }
        }
    }
    if !carried.is_empty() {
        let mut zones = crate::staged::shared_piles(&document);
        for seat in &seats {
            piles::seed_personal(&document, &mut zones, seat);
        }
        without(&mut zones, &carried);
        zones.extend(carried);
        session.insert("zones".into(), json!(zones));
        if !rows(bag, "cards").is_empty() {
            let mut cards = piles::seed_cards(&document)
                .as_array()
                .cloned()
                .unwrap_or_default();
            for row in rows(bag, "cards") {
                piles::upsert_card(&mut cards, row.clone());
            }
            session.insert("cards".into(), json!(cards));
        }
    }

    let abilities = bag["abilities"].as_object().into_iter().flatten();
    let abilities: Map<String, Value> = abilities
        .filter(|(owner, _)| sits(owner))
        .map(|(owner, list)| (owner.clone(), list.clone()))
        .collect();
    if !abilities.is_empty() {
        session.insert("unlocked".into(), json!(abilities));
    }
    let known = |list: &str, id: &str| found(&document, list, id).is_some();
    let conditions: Vec<&Value> = rows(bag, "conditions")
        .iter()
        .filter(|row| sits(text(row, "owner")) && known("conditions", text(row, "id")))
        .collect();
    if !conditions.is_empty() {
        session.insert("conditions".into(), json!(conditions));
    }
    if document["lasting"]["kit"] == true && !document["journeys"].is_null() {
        // An item that only the last adventure had stays behind with it.
        let items = rows(bag, "items").iter().filter(|row| {
            sits(text(row, "owner"))
                && found(&document["journeys"], "items", text(row, "item")).is_some()
        });
        let items: Vec<Value> = items
            .enumerate()
            .map(|(at, row)| {
                let mut row = row.clone();
                row["id"] = json!(format!("copy-{}", at + 1));
                row
            })
            .collect();
        let brought: Vec<&String> = seats.iter().filter(|seat| all.contains(seat)).collect();
        session.insert(
            "journey".into(),
            json!({"copies": items.len(), "items": items, "brought": brought}),
        );
    }

    let mut retired = names(bag, "retired");
    retired.retain(|seat| seats.contains(seat));
    if !retired.is_empty() {
        if retired.len() == seats.len() {
            return Err("Nobody is left to go on.".into());
        }
        session.insert("seating".into(), json!({ "out": retired }));
    }

    for fact in fresh["facts"].as_array_mut().into_iter().flatten() {
        let held = rows(bag, "facts")
            .iter()
            .find(|row| row["id"] == fact["id"] && row["text"] == fact["text"]);
        let Some(held) = held else { continue };
        let mut known = names(fact, "known_by");
        known.extend(names(held, "known_by"));
        let mut seen = BTreeSet::new();
        known.retain(|seat| seats.contains(seat) && seen.insert(seat.clone()));
        fact["known_by"] = json!(known);
    }
    if !session.is_empty() {
        let facts: Vec<&Value> = rows(&fresh, "facts").iter().map(|row| &row["id"]).collect();
        session.insert("facts".into(), json!(facts));
        session.insert("seats".into(), json!(seats));
        fresh["session"] = Value::Object(session);
    }
    Ok(fresh)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use saved::{again, go_on, went_to};

/// Opening the next scenario's file.
#[cfg(not(target_arch = "wasm32"))]
mod saved {
    use super::*;
    use crate::content;
    use crate::scenario_seed::campaign_from_parts;
    use std::path::{Path, PathBuf};

    /// A scenario in the same library as this one.
    fn scenario_file(here: &Path, name: &str) -> Option<PathBuf> {
        let folder = here.parent()?;
        let file = |kind: &&str| folder.join(format!("{name}.{kind}"));
        let mut files = ["yaml", "yml", "json"].iter().map(file);
        file_name(name).then(|| files.find(|path| path.is_file()))?
    }

    fn stem(file: &Path) -> &str {
        let name = file.file_stem().and_then(|name| name.to_str());
        name.unwrap_or("")
    }

    fn set_out(bag: &Value, trail: Vec<Value>, file: &Path, id: &str) -> Result<Value, String> {
        let (scenario, beside) =
            content::import_table_file(&file.to_string_lossy(), content::TABLE_KEYS)
                .map_err(|err| format!("The next scenario could not be read: {err}"))?;
        let mut scenario = scenario.ok_or("The next scenario has no places to play in.")?;
        travellers(bag, &mut scenario);
        let fresh = campaign_from_parts(file, Some(scenario), &beside, id)?;
        let mut next = unpack(bag, fresh)?;
        next[KEPT] = json!({"file": stem(file), "trail": trail, "bag": bag});
        Ok(next)
    }

    /// The campaign at the start of the scenario that an open path leads to.
    pub(crate) fn go_on(
        over: &Value,
        path: &str,
        here: &Path,
        id: &str,
        seed: u64,
    ) -> Result<(PathBuf, Value), String> {
        if !crate::scenario_play::over(over) {
            return Err("This scenario is not over yet.".into());
        }
        let open = open(over)?;
        let row = open.iter().find(|row| row["id"] == path);
        let row = row.ok_or("That way is not open from here.")?;
        let to = text(row, "to");
        let file = scenario_file(here, to)
            .ok_or_else(|| format!("The scenario \"{to}\" is not in the library."))?;
        let mut trail = rows(&over[KEPT], "trail").to_vec();
        trail.push(json!({"file": stem(here), "title": over["title"],
            "status": over["status"]}));
        let next = set_out(&pack(over, seed), trail, &file, id)?;
        if next["ruleset"] != over["ruleset"] {
            return Err("That scenario plays on another rule set, so nothing can go along.".into());
        }
        Ok((file, next))
    }

    /// The scenario on the table from its start, with what came along to it.
    pub(crate) fn again(now: &Value, file: &Path, id: &str) -> Option<Result<Value, String>> {
        let kept = &now[KEPT];
        let trail = rows(kept, "trail").to_vec();
        (kept["bag"].is_object()).then(|| set_out(&kept["bag"], trail, file, id))
    }

    /// Where this campaign is now, when it set out from that file.
    pub(crate) fn went_to(campaign: &Value, file: &Path) -> Option<PathBuf> {
        let kept = &campaign[KEPT];
        let came = rows(kept, "trail")
            .iter()
            .any(|row| row["file"] == stem(file));
        let now = scenario_file(file, text(kept, "file"))?;
        (came && now != file).then_some(now)
    }
}
