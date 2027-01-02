//! Scenario state on a native table.
//!
//! The campaign keeps the document [`crate::content`] imported under
//! `scenario`, and what play has changed under `progress`. The live facts stay
//! at `facts`. A command either returns the next campaign or a reason, and a
//! reason leaves the campaign unchanged.
//!
//! The GM may change anything the scenario names. A seat may walk an authored
//! exit, look at what is in front of it, and read or take what it has found. An
//! AI GM holds only the permissions the GM gave it, and can never be given one
//! that hands out a fact.

use serde_json::{json, Map, Value};

use crate::knowledge::learned;
use crate::scene_graph::SceneGraph;

/// What a GM may allow an AI GM to do. Revealing a fact is not on this list.
pub const AI_PERMISSIONS: &[&str] = &["move", "objective"];
use crate::journeys::AIM_STATUSES as OBJECTIVE_STATUSES;

/// Who is asking. The host decides this from the connection, never the body.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Authority<'a> {
    Gm,
    Ai,
    Seat(&'a str),
}

pub fn is_scenario_command(kind: &str) -> bool {
    matches!(
        kind,
        "move"
            | "examine"
            | "take"
            | "read"
            | "talk"
            | "travel"
            | "teleport"
            | "reveal_place"
            | "reveal_feature"
            | "open_exit"
            | "add_fact"
            | "reveal_fact"
            | "objective"
            | "see_enemy"
            | "defeat"
            | "ai_permissions"
            | "choose_character"
            | "review_journal"
            | "rewind"
    )
}

/// The campaign fields a freshly imported scenario starts with.
pub fn start(document: &Value, seats: &[String]) -> Value {
    let mut objectives = Map::new();
    for aim in rows(document, "objectives") {
        objectives.insert(text(aim, "name").into(), json!("open"));
    }
    let mut known = Map::new();
    let here = text(document, "starting_location");
    for seat in seats {
        let mut places: Vec<Value> = rows(document, "party")
            .find(|row| text(row, "id") == seat || text(row, "name") == seat)
            .and_then(|row| row.get("known_places"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if !here.is_empty() && !places.contains(&json!(here)) {
            places.push(json!(here));
        }
        known.insert(seat.clone(), json!(places));
    }
    json!({
        "objectives": objectives,
        "known_places": known,
        "found": {},
        "journal": {},
        "held": {},
        "opened": [],
        "met": [],
        "defeated": [],
        "ai": [],
    })
}

/// Open the entries that unlock at the start and on arriving at the first place.
pub fn begin(campaign: &mut Value) {
    let here = text(campaign, "current_location").to_string();
    for seat in seats(campaign) {
        unlock(campaign, &seat, "start", "");
        unlock(campaign, &seat, "enter", &here);
        let facts: Vec<String> = learned_ids(campaign, &seat);
        for fact in facts {
            unlock(campaign, &seat, "learn", &fact);
        }
    }
    see(campaign);
}

/// Apply one scenario command. An error names the reason and changes nothing.
pub fn apply(campaign: &Value, command: &Value, by: Authority) -> Result<Value, String> {
    let kind = command_kind(command);
    if !is_scenario_command(kind) {
        return Err("The scenario has no such action.".into());
    }
    if by == Authority::Ai && !ai_allows(campaign, kind) {
        return Err(format!("The AI GM may not use \"{kind}\" at this table."));
    }
    if matches!(by, Authority::Seat("")) {
        return Err("Choose a seat first.".into());
    }
    // The journal can still be read once the story has ended.
    if by != Authority::Gm && kind != "review_journal" && over(campaign) {
        return Err(OVER.into());
    }
    let mut next = campaign.clone();
    if !next["progress"].is_object() {
        let names = seats(campaign);
        next["progress"] = start(document(campaign), &names);
    }
    match kind {
        "move" => walk(&mut next, command, by)?,
        "travel" | "teleport" => {
            gm_only(by)?;
            let to = place_named(campaign, command)?;
            if kind == "travel"
                && !exits_of(campaign, text(campaign, "current_location")).contains(&to)
            {
                return Err("No exit leads there from here.".into());
            }
            arrive(&mut next, &to);
        }
        "examine" => examine(&mut next, command, by)?,
        "take" | "read" => handle_item(&mut next, command, by, kind)?,
        "review_journal" => {
            let Authority::Seat(seat) = by else {
                return Err("Only a seated player reads their journal.".into());
            };
            let id = text(command, "entry");
            let card = SceneGraph::story(campaign)
                .codex(campaign, seat)
                .as_object()
                .into_iter()
                .flat_map(|pages| pages.values())
                .filter_map(Value::as_array)
                .flatten()
                .find(|card| text(card, "id") == id)
                .cloned()
                .ok_or("Your journal has no such entry.")?;
            next["progress"]["read"][seat][id] = json!(crate::graph_view::words_of(&card));
        }
        "choose_character" => {
            let Authority::Seat(seat) = by else {
                return Err("Only a seated player chooses their character.".into());
            };
            crate::own_creation::choose(&mut next, seat, command)?;
        }
        "talk" => {
            let Authority::Seat(seat) = by else {
                return Err("Only a seated player talks to someone.".into());
            };
            let person = text(command, "npc");
            // A hidden person gets the same answer as nobody, so a guess learns nothing.
            if !people_here(campaign)
                .iter()
                .any(|row| text(row, "id") == person && !flag(row, "hidden"))
            {
                return Err("Nobody by that name is here.".into());
            }
            unlock(&mut next, seat, "talk", person);
        }
        "reveal_place" => {
            gm_only(by)?;
            let place = place_named(campaign, command)?;
            for seat in chosen_seats(campaign, command)? {
                remember(&mut next, "known_places", &seat, &place);
            }
        }
        "reveal_feature" => {
            gm_only(by)?;
            let feature = text(command, "feature");
            if !every_feature(campaign).any(|row| text(row, "id") == feature) {
                return Err("This scenario has no such feature.".into());
            }
            for seat in chosen_seats(campaign, command)? {
                remember(&mut next, "found", &seat, feature);
                unlock(&mut next, &seat, "examine", feature);
            }
        }
        "open_exit" => {
            gm_only(by)?;
            let from = text(campaign, "current_location");
            let to = place_named(campaign, command)?;
            if !exits_of(campaign, from).contains(&to) {
                return Err("No exit leads there from here.".into());
            }
            push(&mut next["progress"]["opened"], &format!("{from}>{to}"));
        }
        "add_fact" => {
            gm_only(by)?;
            add_fact(&mut next, command)?;
        }
        "reveal_fact" => {
            gm_only(by)?;
            reveal_fact(&mut next, command)?;
        }
        "objective" => {
            if let Authority::Seat(_) = by {
                return Err("Only the GM changes an objective.".into());
            }
            let name = text(command, "name");
            let status = text(command, "status");
            if !rows(document(campaign), "objectives").any(|row| text(row, "name") == name) {
                return Err("This scenario has no such objective.".into());
            }
            if !OBJECTIVE_STATUSES.contains(&status) {
                return Err(format!(
                    "An objective is {}.",
                    OBJECTIVE_STATUSES.join(", ").replace('_', " ")
                ));
            }
            next["progress"]["objectives"][name] = json!(status);
        }
        "see_enemy" | "defeat" => {
            gm_only(by)?;
            let foe = [text(command, "enemy"), text(command, "target")]
                .into_iter()
                .find(|id| !id.is_empty())
                .unwrap_or("");
            let names = foe_names(campaign, foe);
            if names.is_empty() {
                return Err("This scenario has no such enemy.".into());
            }
            push(&mut next["progress"]["met"], foe);
            if kind == "defeat" {
                push(&mut next["progress"]["defeated"], foe);
            }
            for seat in seats(campaign) {
                for name in &names {
                    unlock(&mut next, &seat, kind, name);
                }
            }
        }
        "ai_permissions" => {
            gm_only(by)?;
            let allow = command
                .get("allow")
                .and_then(Value::as_array)
                .ok_or("List what the AI GM may do.")?;
            for row in allow {
                let name = row.as_str().unwrap_or("");
                if !AI_PERMISSIONS.contains(&name) {
                    return Err(format!(
                        "An AI GM cannot be allowed \"{name}\". It can be allowed {}.",
                        AI_PERMISSIONS.join(" and ")
                    ));
                }
            }
            next["progress"]["ai"] = json!(allow);
        }
        _ => unreachable!("checked by is_scenario_command"),
    }
    if matches!(kind, "move" | "travel" | "teleport" | "objective") {
        settle_ending(&mut next);
    }
    Ok(next)
}

/// The author marks the place where the story ends. The game ends when the
/// party stands there and no objective that a seat can see is still open. It
/// is lost when there were objectives and none was completed, and won
/// otherwise. If the GM opens an objective again, the game goes on. An ending
/// that a rule reached stays.
fn settle_ending(next: &mut Value) {
    let ending = text(document(next), "ending_location");
    if ending.is_empty() || !next["session"]["ended"].is_null() {
        return;
    }
    let here = text(next, "current_location");
    let arrived = ending == here || ending == place_name(next, here);
    let seats = seats(next);
    let aims: Vec<&str> = rows(document(next), "objectives")
        .filter(|aim| seats.iter().any(|seat| pursues(next, seat, aim)))
        .map(|aim| objective_status(next, text(aim, "name")))
        .collect();
    let open = aims
        .iter()
        .any(|status| matches!(*status, "open" | "in_progress"));
    if arrived && !open {
        let lost = !aims.is_empty() && aims.iter().all(|status| *status != "complete");
        next["status"] = json!(if lost { "lost" } else { "won" });
    } else if open && over(next) {
        next["status"] = json!("active");
    }
}

/// What a player reads when they act after the end.
pub const OVER: &str = "This game is over.";

/// Whether the game has ended. Only the GM changes the table after that.
pub fn over(campaign: &Value) -> bool {
    matches!(text(campaign, "status"), "won" | "lost" | "ended")
}

/// The table's status once a rule has played. A rule's own result, such as
/// "completed", says nothing about the game.
pub fn settle_rule(campaign: &mut Value) {
    let ended = &campaign["session"]["ended"];
    if ended.is_null() {
        if !over(campaign) {
            campaign["status"] = json!("active");
        }
        return;
    }
    // Authors name an outcome in their own words. One that is neither a win nor
    // a loss still ends the game.
    let status = match ended.as_str().unwrap_or("").to_lowercase().as_str() {
        "won" | "win" | "victory" | "success" | "passed" | "complete" => "won",
        "lost" | "lose" | "loss" | "defeat" | "failure" | "failed" | "dead" | "death" => "lost",
        _ => "ended",
    };
    campaign["status"] = json!(status);
}

/// Turn one proposal from a model into a scenario command. Anything the
/// scenario does not own is left for the caller to refuse.
pub fn from_proposal(action: &Value) -> Option<Value> {
    match text(action, "type") {
        "move" => Some(json!({"type": "move", "location": text(action, "location")})),
        "objective" => Some(json!({
            "type": "objective",
            "name": text(action, "name"),
            "status": text(action, "status"),
        })),
        "fact" => Some(json!({
            "type": "reveal_fact",
            "fact": action.get("fact").or_else(|| action.get("id")).cloned().unwrap_or(Value::Null),
            "to": action.get("to").cloned().unwrap_or(json!("all")),
        })),
        _ => None,
    }
}

/// A rule taught this seat a fact. A GM secret it learns stays off its view and
/// can still open an objective or a door.
pub fn learn(campaign: &mut Value, seat: &str, fact: &str) {
    let Some(row) = campaign["facts"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .find(|row| text(row, "id") == fact)
    else {
        return;
    };
    let mut known = words(row.get("known_by"));
    if !known.iter().any(|name| name == seat) {
        known.push(seat.to_string());
        row["known_by"] = json!(known);
    }
    unlock(campaign, seat, "learn", fact);
}

/// A rule set one of the adventure's aims, which can bring the story to its end.
pub fn set_aim(campaign: &mut Value, name: &str, status: &str) {
    let ours = rows(document(campaign), "objectives").any(|row| text(row, "name") == name);
    if ours && OBJECTIVE_STATUSES.contains(&status) {
        campaign["progress"]["objectives"][name] = json!(status);
        settle_ending(campaign);
    }
}

/// A rule found or opened something for this seat.
pub fn find(campaign: &mut Value, seat: &str, feature: &str) {
    if every_feature(campaign).any(|row| text(row, "id") == feature) {
        remember(campaign, "found", seat, feature);
        unlock(campaign, seat, "examine", feature);
    }
}

/// An encounter begins. Without a place its foes stand where the party is.
pub fn bring(campaign: &mut Value, fight: &str, place: &str) {
    if !rows(document(campaign), "encounters").any(|row| text(row, "id") == fight) {
        return;
    }
    let here = match place {
        "" => text(campaign, "current_location"),
        place => place,
    }
    .to_string();
    campaign["progress"]["moved"][fight] = json!(here);
    see(campaign);
}

/// The party sees the enemies that stand where it is.
pub(crate) fn see(campaign: &mut Value) {
    let here = text(campaign, "current_location").to_string();
    let fights: Vec<String> = rows(document(campaign), "encounters")
        .filter(|row| !here.is_empty() && stands(campaign, row) == here)
        .map(|row| text(row, "id").to_string())
        .collect();
    for fight in fights {
        push(&mut campaign["progress"]["met"], &fight);
        for seat in seats(campaign) {
            for name in foe_names(campaign, &fight) {
                unlock(campaign, &seat, "see_enemy", &name);
            }
        }
    }
}

/// Someone in the story goes to a place. Without one they leave it.
pub fn send(campaign: &mut Value, person: &str, place: &str) {
    if rows(document(campaign), "npcs").any(|row| text(row, "id") == person) {
        campaign["progress"]["moved"][person] = json!(place);
    }
}

/// Where a person or an encounter stands: where a rule moved it, or where the
/// author put it.
pub(crate) fn stands<'a>(campaign: &'a Value, row: &'a Value) -> &'a str {
    campaign["progress"]["moved"][text(row, "id")]
        .as_str()
        .unwrap_or(text(row, "location"))
}

/// The fact ids this table holds, for a rule that teaches one.
pub fn fact_ids(campaign: &Value) -> Vec<&str> {
    rows(campaign, "facts")
        .map(|row| text(row, "id"))
        .filter(|id| !id.is_empty())
        .collect()
}

/// "The Vault" and "vault" are one name.
pub(crate) fn bare_name(name: &str) -> &str {
    let name = name.trim();
    for article in ["the ", "an ", "a "] {
        if name
            .get(..article.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(article))
        {
            return name[article.len()..].trim();
        }
    }
    name
}

/// Swap the scenario on a player's projection for what that seat may see.
/// `shown` is the campaign after facts and secrets were already redacted.
pub fn redact(shown: &mut Value, campaign: &Value, seat: &str) {
    let Some(object) = shown.as_object_mut() else {
        return;
    };
    let had = object.remove("scenario").is_some();
    object.remove("progress");
    if !had {
        return;
    }
    let view = SceneGraph::story(campaign).view(campaign, seat);
    object.insert("locations".into(), view["places"].clone());
    object.insert("play".into(), view);
}

pub fn people_here(campaign: &Value) -> Vec<&Value> {
    people_at(campaign, text(campaign, "current_location"))
}

/// The people the scenario puts in one place.
pub(crate) fn people_at<'a>(campaign: &'a Value, place: &str) -> Vec<&'a Value> {
    rows(document(campaign), "npcs")
        .filter(|row| stands(campaign, row) == place && !place.is_empty())
        .collect()
}

/// The enemies the scenario puts in one place, and whether each is defeated.
pub(crate) fn foes_at(campaign: &Value, place: &str) -> Vec<(Value, bool)> {
    rows(document(campaign), "encounters")
        .filter(|row| stands(campaign, row) == place && !place.is_empty())
        .flat_map(|fight| rows(fight, "enemies").map(move |foe| foe_row(campaign, fight, foe)))
        .map(|(mut row, beaten)| {
            row["location"] = json!(place);
            (row, beaten)
        })
        .collect()
}

/// One enemy as the rules know it, and whether it is defeated.
pub(crate) fn foe_row(campaign: &Value, fight: &Value, foe: &Value) -> (Value, bool) {
    let defeated = &campaign["progress"]["defeated"];
    let name = text(foe, "name");
    let id = match text(foe, "id") {
        "" => format!("enemy-{name}"),
        id => id.to_string(),
    };
    let template = match text(foe, "template") {
        "" => text(foe, "template_id"),
        named => named,
    };
    let beaten = [text(fight, "id"), text(fight, "name"), &id, name]
        .iter()
        .any(|name| holds(defeated, name));
    let mut row = json!({"id": id, "name": if name.is_empty() { &id } else { name },
        "kind": "enemy", "present": true, "hidden": flag(foe, "hidden"), "template": template});
    for (key, value) in crate::journeys::card(foe).as_object().into_iter().flatten() {
        row[key] = value.clone();
    }
    (row, beaten)
}

pub fn document(campaign: &Value) -> &Value {
    match campaign.get("scenario") {
        Some(doc) if doc.is_object() => doc,
        _ => campaign,
    }
}

/// The status play has given an objective.
pub fn objective_status<'a>(campaign: &'a Value, name: &str) -> &'a str {
    campaign
        .pointer("/progress/objectives")
        .and_then(|rows| rows.get(name))
        .and_then(Value::as_str)
        .unwrap_or("open")
}

pub fn seats(campaign: &Value) -> Vec<String> {
    rows(campaign, "seats")
        .filter_map(|row| {
            row.as_str()
                .or_else(|| row.get("id").and_then(Value::as_str))
        })
        .map(str::to_string)
        .collect()
}

fn command_kind(command: &Value) -> &str {
    match text(command, "op") {
        "" => text(command, "type"),
        op => op,
    }
}

fn gm_only(by: Authority) -> Result<(), String> {
    match by {
        Authority::Gm => Ok(()),
        _ => Err("Only the GM can do that.".into()),
    }
}

fn ai_allows(campaign: &Value, kind: &str) -> bool {
    // The list is checked again here, so a hand-edited save grants nothing more.
    AI_PERMISSIONS.contains(&kind) && holds(&campaign["progress"]["ai"], kind)
}

fn walk(next: &mut Value, command: &Value, by: Authority) -> Result<(), String> {
    let from = text(next, "current_location").to_string();
    let to = [text(command, "location"), text(command, "to")]
        .into_iter()
        .find(|id| !id.is_empty())
        .unwrap_or("")
        .to_string();
    // The same words cover a place that exists elsewhere, so a guess learns nothing.
    if !exits_of(next, &from).contains(&to) {
        return Err("No exit leads there from here.".into());
    }
    if let Some(lock) = lock_on(next, &from, &to) {
        let open = match by {
            Authority::Seat(seat) => lock_open(next, lock, &from, &to, seat),
            _ => seats(next)
                .iter()
                .any(|seat| lock_open(next, lock, &from, &to, seat)),
        };
        if !open {
            let hint = text(lock, "hint");
            return Err(if hint.is_empty() {
                "That way is locked.".into()
            } else {
                hint.to_string()
            });
        }
    }
    arrive(next, &to);
    Ok(())
}

/// Put the party in a place its travel rules reached.
pub(crate) fn stand(campaign: &mut Value, place: &str) {
    if campaign["current_location"] != place {
        arrive(campaign, place);
    }
}

fn arrive(next: &mut Value, to: &str) {
    let from = text(next, "current_location").to_string();
    for been in [from.as_str(), to] {
        push(&mut next["progress"]["visited"], been);
    }
    next["current_location"] = json!(to);
    // The whole party is here now, so nobody is still somewhere else.
    if let Some(at) = next.pointer_mut("/session/journey/at") {
        *at = json!({});
    }
    for seat in seats(next) {
        remember(next, "known_places", &seat, to);
        unlock(next, &seat, "enter", to);
    }
    see(next);
}

fn examine(next: &mut Value, command: &Value, by: Authority) -> Result<(), String> {
    let Authority::Seat(seat) = by else {
        return Err("Only a seated player examines something.".into());
    };
    let id = text(command, "feature");
    let found = listed(next, "found", seat).iter().any(|name| name == id);
    let feature = place(next, text(next, "current_location"))
        .into_iter()
        .flat_map(|row| rows(row, "features"))
        .find(|row| text(row, "id") == id && (found || !flag(row, "hidden")))
        .ok_or("There is nothing like that here.")?;
    if !found
        && ["check", "cost", "blocked_by", "requires_item", "pool"]
            .iter()
            .any(|key| feature.get(key).is_some_and(|value| !value.is_null()))
    {
        return Err("The GM decides what comes of that.".into());
    }
    remember(next, "found", seat, id);
    unlock(next, seat, "examine", id);
    Ok(())
}

fn handle_item(next: &mut Value, command: &Value, by: Authority, kind: &str) -> Result<(), String> {
    let Authority::Seat(seat) = by else {
        return Err("Only a seated player handles an item.".into());
    };
    let id = text(command, "item").to_string();
    let held = holder(next, &id).as_deref() == Some(seat);
    let here = text(next, "current_location");
    let reach = rows(document(next), "items")
        .filter(|item| text(item, "id") == id && lies_at(next, item) == Some(here))
        .any(|item| item_noticed(next, item, seat));
    if !held && !reach {
        return Err("There is nothing like that here.".into());
    }
    if kind == "take" {
        if !held {
            next["progress"]["held"][&id] = json!(seat);
        }
        return Ok(());
    }
    if item_text(next, &id).is_empty() {
        return Err("There is nothing to read on that.".into());
    }
    unlock(next, seat, "read", &id);
    remember(next, "found", seat, &format!("page:{id}"));
    Ok(())
}

fn add_fact(next: &mut Value, command: &Value) -> Result<(), String> {
    let words = text(command, "text").trim().to_string();
    if words.is_empty() {
        return Err("A fact needs text.".into());
    }
    let id = text(command, "id");
    if id.is_empty() {
        return Err("A new fact needs a command id.".into());
    }
    let id = format!("fact-{id}");
    if rows(next, "facts").any(|row| text(row, "id") == id) {
        return Err("This command id already stored a fact.".into());
    }
    let names = seats(next);
    let reveal = flag(command, "reveal");
    let fact = json!({
        "id": id,
        "text": words,
        "kind": if flag(command, "secret") && !reveal { "gm_secret" } else { "world" },
        "known_by": if reveal { names } else { Vec::new() },
    });
    if !next["facts"].is_array() {
        next["facts"] = json!([]);
    }
    next["facts"].as_array_mut().expect("a list").push(fact);
    Ok(())
}

fn reveal_fact(next: &mut Value, command: &Value) -> Result<(), String> {
    let id = text(command, "fact").to_string();
    let everyone = matches!(text(command, "to"), "" | "all");
    let to = chosen_seats(next, command)?;
    let fact = next["facts"]
        .as_array_mut()
        .into_iter()
        .flatten()
        .find(|row| text(row, "id") == id)
        .ok_or("There is no such fact.")?;
    if text(fact, "kind") == "gm_secret" {
        // Known to one seat, so it is no longer the GM's alone.
        fact["kind"] = json!(if everyone { "world" } else { "character" });
    }
    let mut known = words(fact.get("known_by"));
    for seat in &to {
        if !known.contains(seat) {
            known.push(seat.clone());
        }
    }
    fact["known_by"] = json!(known);
    for seat in to {
        unlock(next, &seat, "learn", &id);
    }
    Ok(())
}

fn chosen_seats(campaign: &Value, command: &Value) -> Result<Vec<String>, String> {
    let names = seats(campaign);
    match text(command, "to") {
        "" | "all" => Ok(names),
        seat if names.iter().any(|name| name == seat) => Ok(vec![seat.to_string()]),
        _ => Err("There is no such seat.".into()),
    }
}

fn place_named(campaign: &Value, command: &Value) -> Result<String, String> {
    let id = text(command, "location");
    place(campaign, id)
        .map(|_| id.to_string())
        .ok_or_else(|| "This scenario has no such place.".into())
}

fn unlock(campaign: &mut Value, seat: &str, on: &str, target: &str) {
    if !campaign["scenario"].is_object() {
        return;
    }
    let ids: Vec<String> = rows(document(campaign), "journal")
        .filter(|entry| {
            let unlock = &entry["unlock"];
            let key = match on {
                "start" => return text(unlock, "on") == "start",
                "enter" => "location",
                "talk" => "npc",
                "read" => "item",
                "examine" | "recall" => "feature",
                "learn" => "fact",
                _ => "enemy",
            };
            // A later stage of a conversation is not counted here, so it stays shut.
            text(unlock, "on") == on
                && text(unlock, key) == target
                && unlock.get("stage").and_then(Value::as_i64).unwrap_or(1) <= 1
        })
        .flat_map(|entry| {
            [text(entry, "expands"), text(entry, "id")]
                .into_iter()
                .filter(|id| !id.is_empty())
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect();
    for id in ids {
        remember(campaign, "journal", seat, &id);
    }
}

/// Whether an objective is this seat's to see.
pub(crate) fn pursues(campaign: &Value, seat: &str, aim: &Value) -> bool {
    let need = text(aim, "requires_fact");
    (need.is_empty() || learned_ids(campaign, seat).iter().any(|id| id == need))
        && (text(aim, "when") != "noticed" || !listed(campaign, "found", seat).is_empty())
}

/// The place where a thing lies, while nobody has it and it is not used up.
pub(crate) fn lies_at<'a>(campaign: &Value, item: &'a Value) -> Option<&'a str> {
    let id = text(item, "id");
    [text(item, "at"), text(item, "location")]
        .into_iter()
        .find(|at| !at.is_empty())
        .filter(|_| !used_up(campaign, id) && holder(campaign, id).is_none())
}

/// Whether any player has learned this fact.
pub(crate) fn players_know(campaign: &Value, fact: &str) -> bool {
    seats(campaign)
        .iter()
        .any(|seat| learned_ids(campaign, seat).iter().any(|id| id == fact))
}

fn learned_ids(campaign: &Value, seat: &str) -> Vec<String> {
    rows(campaign, "facts")
        .filter(|fact| learned(fact, seat))
        .map(|fact| text(fact, "id").to_string())
        .collect()
}

/// Whether this seat has come across the item: it lies in the open, or the seat
/// found what it was behind.
pub(crate) fn item_noticed(campaign: &Value, item: &Value, seat: &str) -> bool {
    let feature = text(item, "feature");
    let behind = !feature.is_empty() || flag(item, "tucked");
    !behind
        || listed(campaign, "found", seat)
            .iter()
            .any(|id| id == feature)
}

fn item_text<'a>(campaign: &'a Value, id: &str) -> &'a str {
    rows(document(campaign), "items")
        .find(|row| text(row, "id") == id)
        .map(|row| text(row, "text"))
        .unwrap_or("")
}

/// The copies of an item that the adventure's rules handed out, once they have.
/// They can be used up, lost or given away, so they say who holds it now.
fn copies<'a>(campaign: &'a Value, item: &'a str) -> Option<impl Iterator<Item = &'a Value>> {
    let kept = &campaign["session"]["journey"];
    let ruled = rows(&campaign["scenario"]["play"], "items").any(|row| text(row, "id") == item);
    let dealt = holds(&kept["opened"], &format!("item:{item}"))
        || rows(document(campaign), "party").any(|sheet| {
            holds(&kept["opened"], text(sheet, "id")) && crate::journeys::carries(sheet, item)
        })
        // A rule handed it over.
        || rows(kept, "items").any(|row| text(row, "item") == item);
    (ruled && dealt).then(|| rows(kept, "items").filter(move |row| text(row, "item") == item))
}

fn used_up(campaign: &Value, item: &str) -> bool {
    copies(campaign, item).is_some_and(|mut left| left.next().is_none())
}

pub(crate) fn holder(campaign: &Value, item: &str) -> Option<String> {
    if let Some(mut held) = copies(campaign, item) {
        return held.next().map(|row| text(row, "owner").to_string());
    }
    let taken = campaign
        .pointer("/progress/held")
        .and_then(|rows| rows.get(item))
        .and_then(Value::as_str);
    if taken.is_some() {
        return taken.map(str::to_string);
    }
    rows(document(campaign), "items")
        .find(|row| text(row, "id") == item)
        .map(|row| text(row, "held_by"))
        .filter(|name| !name.is_empty())
        .or_else(|| {
            rows(document(campaign), "party")
                .find(|sheet| crate::journeys::carries(sheet, item))
                .map(|sheet| text(sheet, "id"))
        })
        .map(str::to_string)
}

pub(crate) fn lock_on<'a>(campaign: &'a Value, from: &str, to: &str) -> Option<&'a Value> {
    place(campaign, from)?.get("exit_locks")?.get(to)
}

/// Whether one seat may go this way now.
pub(crate) fn way_open(campaign: &Value, from: &str, to: &str, seat: &str) -> bool {
    lock_on(campaign, from, to).is_none_or(|lock| lock_open(campaign, lock, from, to, seat))
}

/// `any` lists alternatives. Every condition on one alternative has to hold.
fn lock_open(campaign: &Value, lock: &Value, from: &str, to: &str, seat: &str) -> bool {
    if holds(&campaign["progress"]["opened"], &format!("{from}>{to}")) {
        return true;
    }
    // A branch that asks for nothing is already met.
    let met = |branch: &Value| {
        for (key, value) in branch.as_object().into_iter().flatten() {
            let want = value.as_str().unwrap_or("");
            let ok = match key.as_str() {
                "requires_item" => holder(campaign, want).as_deref() == Some(seat),
                "requires_fact" => rows(campaign, "facts")
                    .any(|fact| text(fact, "id") == want && learned(fact, seat)),
                "requires_feature_open" => {
                    listed(campaign, "found", seat).iter().any(|id| id == want)
                }
                "hint" | "force" | "any" => continue,
                // Forcing a door is a roll, so only the GM opens it here. A
                // condition this build does not know keeps the door shut.
                _ => false,
            };
            if !ok {
                return false;
            }
        }
        true
    };
    match lock
        .get("any")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    {
        Some(branches) => branches.iter().any(met),
        None => met(lock),
    }
}

fn foe_names(campaign: &Value, foe: &str) -> Vec<String> {
    if foe.is_empty() {
        return Vec::new();
    }
    for encounter in rows(document(campaign), "encounters") {
        let mut names = vec![text(encounter, "id"), text(encounter, "name")];
        if !names.contains(&foe) {
            let Some(enemy) = rows(encounter, "enemies").find(|row| {
                let unnamed = foe
                    .strip_prefix("enemy-")
                    .filter(|_| text(row, "id").is_empty());
                [text(row, "id"), text(row, "name")].contains(&unnamed.unwrap_or(foe))
            }) else {
                continue;
            };
            names.extend([text(enemy, "id"), text(enemy, "name")]);
        }
        names.retain(|name| !name.is_empty());
        return names.into_iter().map(str::to_string).collect();
    }
    Vec::new()
}

pub(crate) fn place<'a>(campaign: &'a Value, id: &str) -> Option<&'a Value> {
    rows(document(campaign), "locations").find(|row| !id.is_empty() && text(row, "id") == id)
}

pub(crate) fn place_name(campaign: &Value, id: &str) -> String {
    place(campaign, id)
        .map(|row| text(row, "name"))
        .filter(|name| !name.is_empty())
        .unwrap_or(id)
        .to_string()
}

pub(crate) fn place_text(row: &Value) -> &str {
    match text(row, "description") {
        "" => text(row, "text"),
        words => words,
    }
}

pub(crate) fn feature_text(row: &Value) -> &str {
    match text(row, "text") {
        "" => text(row, "description"),
        words => words,
    }
}

pub(crate) fn every_feature(campaign: &Value) -> impl Iterator<Item = &Value> {
    rows(document(campaign), "locations").flat_map(|row| rows(row, "features"))
}

/// The places one step from another that nothing is written to bar, either way.
pub(crate) fn ways(campaign: &Value, from: &str) -> Vec<String> {
    let mut out = exits_of(campaign, from);
    out.retain(|to| lock_on(campaign, from, to).is_none() && lock_on(campaign, to, from).is_none());
    out
}

pub(crate) fn exits_of(campaign: &Value, id: &str) -> Vec<String> {
    words(place(campaign, id).and_then(|row| row.get("exits")))
}

fn listed(campaign: &Value, list: &str, seat: &str) -> Vec<String> {
    words(
        campaign
            .get("progress")
            .and_then(|progress| progress.get(list))
            .and_then(|seats| seats.get(seat)),
    )
}

fn remember(campaign: &mut Value, list: &str, seat: &str, id: &str) {
    push(&mut campaign["progress"][list][seat], id);
}

fn push(list: &mut Value, id: &str) {
    if !list.is_array() {
        *list = json!([]);
    }
    if !holds(list, id) {
        list.as_array_mut().expect("a list").push(json!(id));
    }
}

fn holds(list: &Value, id: &str) -> bool {
    list.as_array()
        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(id)))
}

pub(crate) fn rows<'a>(value: &'a Value, key: &str) -> impl DoubleEndedIterator<Item = &'a Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// A list of ids, or one id written without the list.
fn words(value: Option<&Value>) -> Vec<String> {
    match value {
        Some(Value::String(one)) => vec![one.clone()],
        Some(Value::Array(many)) => many
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

pub(crate) fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}
