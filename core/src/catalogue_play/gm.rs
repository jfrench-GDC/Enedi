//! The GM's side of a built-in game: the whole campaign on one screen, and the
//! powers that move it. The notes, calendar, maps and player screen are the
//! desk's own and are kept by `crate::gm_desk`.

use std::collections::{BTreeSet, HashMap};

use serde_json::{json, Value};

use super::clocks::clocks_of;
use super::desk::Desk;
use super::journal::Moment;
use super::table::{new_id, refuse, Play, Table};
use super::value::*;
use crate::gm_desk;

/// Who and what is where, for the desk. `stock` adds what its tables and shops
/// draw on.
pub(crate) fn scene(table: &Table, genre: &str, start: &str, show: &Value, stock: bool) -> Value {
    let known = known_places(table);
    let entities: Vec<Value> = table
        .entities()
        .map(|row| {
            let data = &row["data"];
            let mut out = json!({"id": row["id"], "name": row["name"], "kind": row["kind"]});
            let more = match row["kind"].as_str() {
                Some("location") => json!({
                    "art": raw_text(&data["art"]), "exits": ids(&data["exits"]),
                    "known": known.contains(&raw_text(&row["id"])),
                }),
                Some("pc" | "enemy" | "npc") => json!({
                    "location": raw_text(&data["location"]), "alive": Table::alive(row),
                    "hp": data["hp"], "max_hp": most_hp(data), "art": picture(data),
                }),
                _ => json!({}),
            };
            for (key, value) in fields(&more) {
                out[key] = value;
            }
            out
        })
        .collect();
    let here = table.here();
    let mut scene = json!({
        "genre": genre, "here": here, "start": either(start.to_string(), here.clone()),
        "entities": entities,
    });
    if show["kind"] == "card" {
        if let Some(shown) = table.by_id(&raw_text(&show["ref"])) {
            let kind = match shown["kind"].as_str() {
                Some("enemy") => "enemies",
                Some("npc") => "npcs",
                _ => "items",
            };
            scene["card"] = json!({"kind": kind, "row": card(shown)});
        }
    }
    if stock {
        for (key, value) in fields(&shelves(table)) {
            scene[key] = value;
        }
    }
    scene
}

/// What the desk's shops, tables and rumours can name.
fn shelves(table: &Table) -> Value {
    let called = |row: &Value| either(raw_text(&row["name"]), raw_text(&row["id"]));
    let items = kit_rows(table, "items");
    let mut stock: Vec<Value> = Vec::new();
    let mut loot: BTreeSet<String> = items.iter().map(called).collect();
    let mut shelve = |id: &Value, name: &Value, kind: &Value| {
        if !stock.iter().any(|row| row["id"] == *id) {
            stock.push(json!({"id": id, "name": raw_text(name), "kind": raw_text(kind)}));
        }
    };
    for row in &items {
        shelve(&row["id"], &row["name"], &row["kind"]);
    }
    for object in table.of_kind("object") {
        if !truthy(&object["data"]["improvised"]) {
            shelve(&object["id"], &object["name"], &object["data"]["kind"]);
            loot.insert(raw_text(&object["name"]));
        }
    }
    let bestiary = kit_rows(table, "enemies");
    let foes = bestiary.iter().map(called);
    let foes: BTreeSet<String> = foes
        .chain(table.of_kind("enemy").map(|foe| raw_text(&foe["name"])))
        .collect();
    let party = table.ids_of("pc");
    let rumours: Vec<&Value> = rows(&table.campaign["facts"])
        .iter()
        .filter(|fact| {
            matches!(fact["kind"].as_str(), Some("world" | "uncertain"))
                && !ids(&fact["known_by"]).iter().any(|who| has(&party, who))
        })
        .map(|fact| &fact["text"])
        .collect();
    json!({"stock": stock, "foes": foes, "loot": loot, "rumours": rumours})
}

/// The side of a card that players may read.
fn card(shown: &Value) -> Value {
    let data = &shown["data"];
    let mut row = json!({"id": shown["id"], "name": shown["name"]});
    for key in [
        "tier",
        "art",
        "kind",
        "notes",
        "journal",
        "personality",
        "portrait",
    ] {
        if truthy(&data[key]) {
            row[key] = data[key].clone();
        }
    }
    let or = |first: &str, second: &str| either(raw_text(&data[first]), raw_text(&data[second]));
    match shown["kind"].as_str() {
        Some("object") => {
            let abilities = rows(&data["abilities"]).iter().map(|ability| {
                if ability.is_object() {
                    ability.clone()
                } else {
                    json!({"name": raw_text(ability)})
                }
            });
            row["abilities"] = abilities.collect();
            if row.get("notes").is_none() {
                row["notes"] = json!(raw_text(&data["found"]));
            }
        }
        Some("enemy") => row["text"] = json!(raw_text(&data["journal"])),
        Some("npc") => {
            row["text"] = json!(or("notes", "personality"));
            if row.get("art").is_none() {
                row["art"] = json!(raw_text(&data["portrait"]));
            }
        }
        _ => {}
    }
    row
}

fn known_places(table: &Table) -> BTreeSet<String> {
    table
        .of_kind("pc")
        .flat_map(|pc| ids(&pc["data"]["known_places"]))
        .filter(|place| !place.trim().is_empty())
        .collect()
}

fn most_hp(data: &Value) -> &Value {
    data.get("max_hp").unwrap_or(&data["hp"])
}

fn picture(data: &Value) -> String {
    either(raw_text(&data["portrait"]), raw_text(&data["art"]))
}

/// The id of a carried card, which may be written as the id alone.
fn card_id(card: &Value) -> String {
    raw_text(if card.is_object() { &card["id"] } else { card })
}

fn kit_rows(table: &Table, kind: &str) -> Vec<Value> {
    fields(&table.profile["kit"][kind])
        .into_iter()
        .filter(|(_, row)| row.is_object())
        .map(|(id, mut row)| {
            row["id"] = json!(id);
            row
        })
        .collect()
}

fn template(table: &Table, kind: &str, id: &str) -> Option<Value> {
    let row = &table.profile["kit"][kind][id.trim().to_lowercase().as_str()];
    row.is_object().then(|| row.clone())
}

fn clock_rows(owner: &Value) -> Vec<Value> {
    clocks_of(&owner["data"])
        .iter()
        .filter(|clock| truthy(&clock["id"]))
        .map(|clock| {
            let id = raw_text(&clock["id"]);
            let held = &owner["data"]["clock_runtime"][id.as_str()];
            let shape = either(raw_text(&clock["shape"]), "schedule");
            let after = |beat: &Value| match whole(&beat["after"]) {
                0 => whole(&beat["after_round"]),
                after => after,
            };
            let beats: Vec<&Value> = rows(&clock["beats"])
                .iter()
                .filter(|b| b.is_object())
                .collect();
            let (current, maximum) = if shape == "progress" {
                let most = match whole(&clock["maximum"]) {
                    0 => whole(&held["maximum"]),
                    most => most,
                };
                let at = held.get("current").unwrap_or(&clock["current"]);
                (whole(at), if most == 0 { 1 } else { most })
            } else {
                (
                    whole(&held["token"]),
                    beats.iter().map(|beat| after(beat)).max().unwrap_or(0),
                )
            };
            json!({
                "id": id, "owner": owner["id"], "label": either(raw_text(&clock["label"]), &id),
                "shape": shape, "current": current, "maximum": maximum,
                "visibility": either(raw_text(&clock["visibility"]), "gm"),
                "cleared": truthy(&held["cleared"]),
                "beats": beats.iter().map(|beat| json!({
                    "after": after(beat), "text": raw_text(&beat["text"]),
                    "op": either(either(raw_text(&beat["op"]), raw_text(&beat["do"])), "note"),
                })).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// What an entry of the event log says to the GM.
fn event_text(table: &Table, kind: &str, about: &Value) -> String {
    let name = |id: &Value| {
        let id = raw_text(id);
        table
            .by_id(&id)
            .map_or(id.clone(), |row| raw_text(&row["name"]))
    };
    let word = |key: &str| raw_text(&about[key]);
    match kind {
        "move" => format!("Party moved to {}", name(&about["to"])),
        "damage" => format!(
            "{} took {} damage",
            name(&about["target"]),
            whole(&about["amount"])
        ),
        "heal" => format!(
            "{} healed {}",
            name(&about["target"]),
            whole(&about["amount"])
        ),
        "condition" => {
            let (verb, what) = if truthy(&about["add"]) {
                ("gained", word("add"))
            } else {
                ("lost", word("remove"))
            };
            format!("{} {verb} {what}", name(&about["entity"]))
        }
        "fact_learned" => format!("{} learned a fact", name(&about["entity"])),
        "fact" => {
            let start: String = word("text").chars().take(60).collect();
            format!("Fact recorded: {start}")
        }
        "objective" => format!("Objective {}: {}", word("name"), word("status")),
        "objective_update" => format!("Objective {}: {}", word("name"), word("description")),
        _ if kind.starts_with("gm_") => either(word("text"), kind.replace('_', " ")),
        _ => kind.replace('_', " "),
    }
}

fn by_name<'a>(table: &'a Table, kind: &'a str) -> Vec<&'a Value> {
    let mut found: Vec<&Value> = table.of_kind(kind).collect();
    found.sort_by_key(|row| raw_text(&row["name"]));
    found
}

fn objects(list: &Value) -> Vec<&Value> {
    rows(list).iter().filter(|row| row.is_object()).collect()
}

/// The whole campaign, linked by id, for the GM only.
pub(crate) fn world(desk: &mut Desk) -> Value {
    let stocked = desk.scene(true);
    let board = gm_desk::world(&desk.notes, &stocked);
    desk.notes["battle"] = board["desk"]["battle"].clone();
    let table = &desk.table;
    let campaign = &table.campaign;
    let here = table.here();
    let lead = table.first_pc();
    let scene = lead.as_ref().map_or(&Value::Null, |lead| table.scene(lead));
    let threat = truthy(&scene["threat"]);
    let known = known_places(table);
    let mut held: HashMap<String, String> = HashMap::new();
    for owner in table.entities() {
        for card in rows(&owner["data"]["inventory"]) {
            held.insert(card_id(card), raw_text(&owner["id"]));
        }
    }
    let mut revealed = BTreeSet::new();
    let mut seen = BTreeSet::new();
    for pc in table.of_kind("pc") {
        let data = &pc["data"];
        for (_, scene) in fields(&data["scenes"]) {
            revealed.extend(ids(&scene["revealed"]));
        }
        seen.extend(ids(&data["seen_enemies"]));
    }
    let log = rows(&campaign["event_log"]);
    let mut visited: BTreeSet<String> = log
        .iter()
        .filter(|event| event["type"] == "move")
        .map(|event| raw_text(&event["payload"]["to"]))
        .collect();
    visited.insert(here.clone());
    let met = rows(&desk.around["encounters"]);

    let locations: Vec<Value> = by_name(table, "location")
        .into_iter()
        .map(|place| {
            let (id, data) = (raw_text(&place["id"]), &place["data"]);
            let at = |kind: &str, field: &str| -> BTreeSet<String> {
                table
                    .of_kind(kind)
                    .filter(|row| row["data"][field] == id.as_str())
                    .map(|row| raw_text(&row["id"]))
                    .collect()
            };
            let mut items = at("object", "at");
            items.retain(|item| !held.contains_key(item));
            let meetings: BTreeSet<String> = met
                .iter()
                .filter(|row| row["location"] == id.as_str())
                .map(|row| raw_text(&row["id"]))
                .collect();
            json!({
                "id": id, "name": place["name"], "description": raw_text(&data["description"]),
                "art": raw_text(&data["art"]),
                "exits": ids(&data["exits"]).iter().map(|to| {
                    json!({"id": to, "name": table.by_id(to).map_or(to.clone(), |row| raw_text(&row["name"]))})
                }).collect::<Vec<_>>(),
                "features": objects(&data["features"]).iter().map(|row| json!({
                    "id": raw_text(&row["id"]),
                    "name": either(raw_text(&row["name"]), raw_text(&row["id"])),
                    "text": either(raw_text(&row["text"]), raw_text(&row["description"])),
                })).collect::<Vec<_>>(),
                "environment": raw_text(&data["environment"]), "ambience": raw_text(&data["ambience"]),
                "music": raw_text(&data["music"]), "clocks": clock_rows(place),
                "npcs": at("npc", "location"), "enemies": at("enemy", "location"),
                "items": items, "encounters": meetings, "known": known.contains(&id),
                "visited": visited.contains(&id), "here": id == here, "pos": board["positions"][&id],
            })
        })
        .collect();

    let npcs: Vec<Value> = by_name(table, "npc")
        .into_iter()
        .map(|person| {
            let data = &person["data"];
            json!({
                "id": person["id"], "name": person["name"],
                "personality": raw_text(&data["personality"]),
                "motivations": raw_text(&data["motivations"]), "notes": raw_text(&data["notes"]),
                "knowledge": ids(&data["knowledge"]), "relationships": ids(&data["relationships"]),
                "location": raw_text(&data["location"]), "art": picture(data),
                "template": either(raw_text(&data["template_id"]), raw_text(&data["template"])),
                "hp": data["hp"], "max_hp": most_hp(data), "alive": Table::alive(person),
                "conditions": rows(&data["conditions"]), "generated": truthy(&data["gm_made"]),
            })
        })
        .collect();

    let mut foes: Vec<&Value> = table.of_kind("enemy").collect();
    foes.sort_by_key(|foe| (raw_text(&foe["name"]), raw_text(&foe["id"])));
    let enemies: Vec<Value> = foes
        .into_iter()
        .map(|foe| {
            let data = &foe["data"];
            let kind = raw_text(&data["template"]);
            let mut row = json!({
                "id": foe["id"], "name": foe["name"], "template": kind,
                "tier": raw_text(&data["tier"]), "hp": data["hp"], "max_hp": most_hp(data),
                "ac": data["ac"], "to_hit": data.get("to_hit").unwrap_or(&json!(0)),
                "damage": data["damage"], "location": raw_text(&data["location"]),
                "encounter": raw_text(&data["encounter"]), "alive": Table::alive(foe),
                "conditions": rows(&data["conditions"]),
                "attack_table": objects(&data["attack_table"]),
                "weak_points": objects(&data["weak_points"]), "resist": fields(&data["resist"]),
                "art": raw_text(&data["art"]), "journal": raw_text(&data["journal"]),
                "seen": seen.contains(&raw_text(&foe["id"])) || seen.contains(&kind),
                "clocks": clock_rows(foe), "generated": truthy(&data["gm_made"]),
            });
            if truthy(&data["attacks"]) {
                row["attacks"] = json!(objects(&data["attacks"]));
                if data["attack_choice"].is_object() {
                    row["attack_choice"] = data["attack_choice"].clone();
                }
            }
            row
        })
        .collect();

    let encounters: Vec<Value> = met
        .iter()
        .map(|meeting| {
            let mut members: Vec<&Value> = table
                .of_kind("enemy")
                .filter(|foe| foe["data"]["encounter"] == meeting["id"])
                .collect();
            members.sort_by_key(|foe| raw_text(&foe["id"]));
            let mut living = members.iter().filter(|foe| Table::alive(foe)).peekable();
            let state = if living.peek().is_none() {
                "defeated"
            } else if threat && living.any(|foe| foe["data"]["location"] == here.as_str()) {
                "fighting"
            } else {
                "waiting"
            };
            let mut row = meeting.clone();
            row["enemies"] = members.iter().map(|foe| foe["id"].clone()).collect();
            row["state"] = json!(state);
            row
        })
        .collect();

    let items: Vec<Value> = by_name(table, "object")
        .into_iter()
        .map(|item| {
            let (id, data) = (raw_text(&item["id"]), &item["data"]);
            let holder = held.get(&id).cloned().unwrap_or_default();
            let abilities = rows(&data["abilities"]).iter();
            json!({
                "id": id, "name": item["name"], "kind": raw_text(&data["kind"]),
                "notes": either(either(raw_text(&data["journal"]), raw_text(&data["found"])),
                                raw_text(&data["description"])),
                "art": raw_text(&data["art"]),
                "abilities": abilities
                    .map(|row| raw_text(if row.is_object() { &row["name"] } else { row }))
                    .collect::<Vec<_>>(),
                "at": if holder.is_empty() { raw_text(&data["at"]) } else { String::new() },
                "holder": holder, "revealed": revealed.contains(&id),
                "template": either(raw_text(&data["template_id"]), raw_text(&data["template"])),
                "improvised": truthy(&data["improvised"]),
            })
        })
        .collect();

    let party: Vec<Value> = table
        .of_kind("pc")
        .map(|pc| {
            let data = &pc["data"];
            let places: BTreeSet<String> = ids(&data["known_places"]).into_iter().collect();
            json!({
                "id": pc["id"], "name": pc["name"], "hp": data["hp"], "max_hp": most_hp(data),
                "ac": data["ac"], "sanity": data["sanity"], "max_sanity": data["max_sanity"],
                "conditions": rows(&data["conditions"]),
                "dead": has(&ids(&data["conditions"]), "dead"),
                "portrait": raw_text(&data["portrait"]), "location": here,
                "inventory": rows(&data["inventory"]).iter().map(|card| json!({
                    "id": card_id(card),
                    "name": raw_text(if card.is_object() { &card["name"] } else { card }),
                })).collect::<Vec<_>>(),
                "known_places": places,
            })
        })
        .collect();

    let facts: Vec<Value> = rows(&campaign["facts"])
        .iter()
        .map(|fact| {
            let mut known = ids(&fact["known_by"]);
            known.retain(|who| table.by_id(who).is_some());
            json!({"id": fact["id"], "kind": fact["kind"], "text": fact["text"],
                   "known_by": known, "secret": fact["kind"] == "gm_secret"})
        })
        .collect();
    let objectives: Vec<Value> = fields(&campaign["objectives"])
        .iter()
        .map(|(name, aim)| {
            json!({"name": name, "status": either(raw_text(&aim["status"]), "open"),
                   "description": raw_text(&aim["description"]),
                   "when": either(raw_text(&aim["when"]), "start")})
        })
        .collect();
    let mut clocks: Vec<Value> = Vec::new();
    for owner in locations.iter().chain(&enemies) {
        clocks.extend(rows(&owner["clocks"]).iter().cloned());
    }
    clocks.extend(table.by_id("world").map(clock_rows).unwrap_or_default());
    let events: Vec<Value> = log[log.len().saturating_sub(40)..]
        .iter()
        .map(|event| {
            let kind = raw_text(&event["type"]);
            json!({"type": kind, "ts": event["ts"],
                   "text": event_text(table, &kind, &event["payload"])})
        })
        .collect();
    let round = match &lead {
        Some(lead) if threat || truthy(&table.data(lead)["pending_attack"]) => {
            whole(&scene["combat_round"]).max(1)
        }
        _ => 0,
    };
    let mut out = json!({
        "ok": true, "campaign_id": campaign["id"], "procedure_prompt": null,
        "scenario": desk.around["title"], "scenario_id": desk.around["scenario_id"],
        "ruleset": campaign["ruleset"], "status": campaign["status"], "here": here,
        "threat": threat, "combat_round": round, "party": party, "locations": locations,
        "npcs": npcs, "enemies": enemies, "encounters": encounters, "items": items,
        "facts": facts, "objectives": objectives, "clocks": clocks,
        "bestiary": kit_rows(table, "enemies"), "npc_library": kit_rows(table, "npcs"),
        "kit_items": kit_rows(table, "items"), "audio": desk.around["audio"], "events": events,
        "desk": desk.notes,
    });
    for key in [
        "genre",
        "tables",
        "environments",
        "calendar_label",
        "battles",
        "public",
    ] {
        out[key] = board[key].clone();
    }
    out
}

fn need(body: &Value, key: &str) -> Play<String> {
    let value = text(&body[key]);
    if value.is_empty() {
        return refuse(format!("{key} is required"));
    }
    Ok(value)
}

/// A whole number the GM typed, or `unset` where the field is empty.
fn count(body: &Value, key: &str, unset: i64) -> Play<i64> {
    let value = &body[key];
    match value {
        _ if !truthy(value) => Ok(unset),
        Value::Number(_) | Value::Bool(_) => Ok(whole(value)),
        Value::String(typed) if typed.trim().parse::<i64>().is_ok() => Ok(whole(value)),
        _ => refuse(format!("{key} must be a whole number")),
    }
}

/// The shortest road, from the first place to the last.
fn road(table: &Table, start: &str, goal: &str) -> Vec<String> {
    let mut before: HashMap<String, String> = HashMap::from([(start.into(), String::new())]);
    let mut reached = vec![start.to_string()];
    let mut next = 0;
    while next < reached.len() && !before.contains_key(goal) {
        let at = reached[next].clone();
        next += 1;
        for to in ids(&table.data(&at)["exits"]) {
            if !before.contains_key(&to) {
                before.insert(to.clone(), at.clone());
                reached.push(to);
            }
        }
    }
    let mut out = Vec::new();
    let mut at = goal.to_string();
    while let Some(back) = before.get(&at).filter(|_| !at.is_empty()) {
        out.insert(0, at.clone());
        at = back.clone();
    }
    out
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for letter in name.trim().to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            out.push(letter);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-');
    out.chars().take(40).collect()
}

impl Desk {
    pub(crate) fn scene(&self, stock: bool) -> Value {
        let around = &self.around;
        let (genre, start) = (raw_text(&around["genre"]), raw_text(&around["starts_at"]));
        scene(&self.table, &genre, &start, &self.notes["show"], stock)
    }

    fn told(&mut self, text: &str, role: &str) {
        if !text.is_empty() {
            self.say(json!({"role": role, "text": text}));
        }
    }

    /// Someone or something in the campaign, of one of these kinds.
    fn one(&self, wanted: &str, kinds: &[&str]) -> Play<String> {
        match self.table.find(wanted) {
            Some(row) if kinds.is_empty() || kinds.iter().any(|kind| row["kind"] == *kind) => {
                Ok(raw_text(&row["id"]))
            }
            _ => refuse(format!("there is nothing called {}", quoted(wanted))),
        }
    }

    fn named_in(&self, body: &Value, key: &str, kinds: &[&str]) -> Play<String> {
        self.one(&need(body, key)?, kinds)
    }

    /// Take hit points off as a play of its own, so that it is in the log.
    fn hurt(&mut self, who: &str, amount: i64) -> Play<()> {
        if truthy(&self.table.campaign["procedure_state"]["pending"]) {
            return refuse("Resolve the open choice before another action");
        }
        self.run(&json!({"type": "damage", "target": who, "amount": amount, "source": "gm"}))?;
        Ok(())
    }

    fn arrive(&mut self, to: &str, road: &[String]) -> Value {
        let table = &mut self.table;
        let from = table.campaign["current_location"].clone();
        table.campaign["current_location"] = json!(to);
        table.event("move", json!({"from": from, "to": to, "gm": true}));
        let mut seen = road.to_vec();
        seen.push(to.to_string());
        for pc in table.ids_of("pc") {
            table.learn_places(&pc, &seen);
            table.reveal_adjacent(&pc, to);
            table.unlock(&pc, &Moment::new("enter", to));
            table.see_foes(&pc);
        }
        let woke = table
            .first_pc()
            .map(|lead| table.wake_here(&lead))
            .unwrap_or_default();
        let mut said = vec![format!("You arrive at {}.", table.name(to))];
        said.push(text(&table.data(to)["description"]));
        said.push(woke.clone());
        said.retain(|line| !line.is_empty());
        self.told(&said.join(" "), "gm");
        json!({"location": to, "woke": woke})
    }

    /// A power that touches only the desk. Its dice are the campaign's own.
    fn desk_power(&mut self, body: &Value, stock: bool) -> Play<Value> {
        let scene = self.scene(stock);
        let mut draws = Vec::new();
        let done = loop {
            match gm_desk::act(&self.notes, body, &scene, &draws) {
                Ok(done) => break done,
                Err(gm_desk::Stop::Refused(why)) => return refuse(why),
                Err(gm_desk::Stop::Draw(draw)) => {
                    let formula = match draw["sides"].as_i64() {
                        Some(sides) => format!("1d{sides}"),
                        None => raw_text(&draw["formula"]),
                    };
                    match self.table.roll(&formula, "gm", &raw_text(&draw["purpose"])) {
                        Ok(rolled) => {
                            draws.push(json!({"total": rolled.total, "dice": rolled.dice}));
                        }
                        Err(why) => {
                            let formula = quoted(&formula);
                            return refuse(format!("cannot roll {formula}: {}", why.reason));
                        }
                    }
                }
            }
        };
        self.notes = done["desk"].clone();
        for line in rows(&done["say"]) {
            self.told(&raw_text(&line["text"]), &raw_text(&line["role"]));
        }
        let here = self.table.here();
        if truthy(&done["climate"]) && !here.is_empty() {
            self.table.data_mut(&here)["environment"] = done["climate"].clone();
        }
        Ok(done["out"].clone())
    }

    fn spawn(&mut self, from: &Value, place: &str, kind: &str) -> String {
        let mut resist = fields(&from["resist"]);
        for (key, value) in fields(&from["vuln"]) {
            let held = resist.get(&key).map_or(0, whole);
            resist.insert(key, json!(held - whole(&value)));
        }
        let hp = match whole(&from["max_hp"]) {
            0 => whole(&from["hp"]).max(1),
            hp => hp,
        };
        let or = |key: &str, unset: i64| from.get(key).cloned().unwrap_or(json!(unset));
        let mut data = json!({
            "hp": hp, "max_hp": hp, "ac": or("ac", 10), "to_hit": or("to_hit", 0),
            "damage": from["damage"], "resist": resist, "location": place, "gm_made": true,
            "tier": raw_text(&from["tier"]),
        });
        for key in [
            "journal",
            "art",
            "attack_table",
            "attacks",
            "attack_choice",
            "weak_points",
            "body_shot",
        ] {
            if truthy(&from[key]) {
                data[key] = from[key].clone();
            }
        }
        for key in ["pool", "soak"] {
            if !from[key].is_null() && from[key] != "" {
                data[key] = from[key].clone();
            }
        }
        if !kind.is_empty() {
            data["template"] = json!(kind);
        }
        let name = either(either(raw_text(&from["name"]), kind), "Foe");
        self.enter(&either(slug(kind), "foe"), "enemy", &name, data)
    }

    /// Someone or something new joins the campaign.
    fn enter(&mut self, stem: &str, kind: &str, name: &str, data: Value) -> String {
        let id = new_id(stem);
        self.table.campaign["entities"][id.as_str()] =
            json!({"id": id, "kind": kind, "name": name, "data": data});
        id
    }

    /// Nobody carries this any more.
    fn drop_from_packs(&mut self, item: &str, hands_too: bool) {
        let owners: Vec<String> = self
            .table
            .entities()
            .map(|row| raw_text(&row["id"]))
            .collect();
        for owner in owners {
            let data = self.table.data_mut(&owner);
            if let Some(pack) = data.get_mut("inventory").and_then(Value::as_array_mut) {
                pack.retain(|card| card_id(card) != item);
                if hands_too {
                    if let Some(hands) = data.get_mut("hands").and_then(Value::as_array_mut) {
                        hands.retain(|held| held != item);
                    }
                }
            }
        }
    }

    fn give(&mut self, wanted: &str, to: &str) -> Play<Value> {
        let id = match self.table.find(wanted) {
            Some(row) if row["kind"] != "object" => {
                return refuse(format!("{} is not an item", raw_text(&row["name"])));
            }
            Some(row) => raw_text(&row["id"]),
            None => {
                let Some(made) = template(&self.table, "items", wanted) else {
                    return refuse(format!("there is no item called {}", quoted(wanted)));
                };
                let mut data = json!({
                    "kind": either(raw_text(&made["kind"]), "generic"),
                    "abilities": rows(&made["abilities"]), "light": whole(&made["light"]),
                    "template_id": wanted,
                });
                for (key, from) in [("art", "art"), ("found", "notes")] {
                    if truthy(&made[from]) {
                        data[key] = made[from].clone();
                    }
                }
                data["gm_made"] = json!(true);
                let name = either(raw_text(&made["name"]), wanted);
                self.enter(&either(slug(wanted), "item"), "object", &name, data)
            }
        };
        self.drop_from_packs(&id, true);
        let table = &mut self.table;
        drop_key(table.data_mut(&id), "at");
        let (name, data) = (table.name(&id), table.data(&id).clone());
        let card = json!({
            "id": id, "name": name, "kind": data["kind"], "effect": data["effect"],
            "abilities": rows(&data["abilities"]),
        });
        let pack = &mut table.data_mut(to)["inventory"];
        if !pack.is_array() {
            *pack = json!([]);
        }
        if let Some(pack) = pack.as_array_mut() {
            pack.push(card);
        }
        table.event("item_transfer", json!({"from": "gm", "to": to, "item": id}));
        Ok(json!({"item": id, "name": name, "to": to}))
    }

    /// Run one GM power. The caller undoes it when it is refused.
    pub(crate) fn gm_act(&mut self, body: &Value) -> Play<Value> {
        let op = text(&body["op"]);
        if matches!(op.as_str(), "procedure_answer" | "procedure_cancel") {
            return self.table.answer_book();
        }
        if op == "end_turn" {
            let mut spec = json!({"type": "advance_turn"});
            if body["command_id"].is_string() && truthy(&body["command_id"]) {
                spec["command_id"] = body["command_id"].clone();
            }
            let result = if self.answered(&spec)? {
                self.prior["result"].clone()
            } else {
                let result = self.run(&spec)?;
                if let Some(step) = self.steps.last_mut() {
                    step["chooser"] = json!("gm");
                }
                result
            };
            return Ok(json!({"message": "Turn ended", "result": result}));
        }
        let mut out = match self.power(&op, body)? {
            Some(out) => out,
            None => self.desk_power(body, matches!(op.as_str(), "table_roll" | "generate_shop"))?,
        };
        if out.get("op").is_none() {
            out["op"] = json!(op);
        }
        self.table.settle();
        Ok(out)
    }

    /// The powers that change the game. Nothing means that the desk has to say.
    fn power(&mut self, op: &str, body: &Value) -> Play<Option<Value>> {
        let place: &[&str] = &["location"];
        let party = self.table.ids_of("pc");
        let lead = self.table.first_pc();
        let mut out = json!({});
        let mut add = |more: Value| {
            for (key, value) in fields(&more) {
                out[key] = value;
            }
        };
        let message = match op {
            "teleport" => {
                let to = self.named_in(body, "location", place)?;
                add(self.arrive(&to, &[]));
                format!("Party moved to {}.", self.table.name(&to))
            }
            "travel" => {
                let to = self.named_in(body, "location", place)?;
                let mut road = road(&self.table, &self.table.here(), &to);
                let name = self.table.name(&to);
                if road.pop().is_none() {
                    return refuse(format!(
                        "no road leads to {name}; use Move party there instead"
                    ));
                }
                let legs = road.len() as i64;
                let each = match whole(&self.notes["calendar"]["travel_minutes"]) {
                    0 => 30,
                    each => each,
                };
                let minutes = legs * each;
                self.desk_power(&json!({"op": "time", "minutes": minutes}), false)?;
                add(self.arrive(&to, &road));
                format!("Travelled to {name}: {legs} legs, {minutes} minutes.")
            }
            "reveal_place" => {
                let at = self.named_in(body, "location", place)?;
                for pc in &party {
                    self.table.learn_places(pc, std::slice::from_ref(&at));
                }
                format!("The party now knows {}.", self.table.name(&at))
            }
            "environment" => {
                let at = self.named_in(body, "location", place)?;
                let climate = text(&body["environment"]).to_lowercase();
                if !gm_desk::ENVIRONMENTS.contains(&climate.as_str()) {
                    let named: Vec<&str> = gm_desk::ENVIRONMENTS
                        .iter()
                        .map(|name| if name.is_empty() { "none" } else { *name })
                        .collect();
                    return refuse(format!("climate must be one of {}", named.join(", ")));
                }
                let name = self.table.name(&at);
                self.table.data_mut(&at)["environment"] = json!(climate);
                let now = either(climate.clone(), "clear");
                let text = format!("{name} is now {now}");
                self.table
                    .event("gm_environment", json!({"location": at, "text": text}));
                format!("{name}: {}.", either(climate, "no special climate"))
            }
            "damage" | "heal" => {
                let who = self.named_in(body, "target", &[])?;
                let amount = count(body, "amount", 0)?;
                if amount <= 0 {
                    return refuse("amount must be positive");
                }
                if op == "damage" {
                    self.hurt(&who, amount)?;
                } else {
                    self.table.heal(&who, amount, &json!("gm"))?;
                }
                let hp = whole(&self.table.data(&who)["hp"]);
                format!("{}: {hp} HP.", self.table.name(&who))
            }
            "set_hp" => {
                let who = self.named_in(body, "target", &[])?;
                let mut hp = count(body, "hp", 0)?;
                let data = self.table.data(&who);
                if !most_hp(data).is_null() {
                    hp = hp.min(whole(most_hp(data)));
                }
                let (hp, now) = (hp.max(0), whole(&data["hp"]));
                if hp < now {
                    self.hurt(&who, now - hp)?;
                } else if hp > now {
                    self.table.heal(&who, hp - now, &json!("gm"))?;
                }
                format!("{}: {hp} HP.", self.table.name(&who))
            }
            "condition" => {
                let who = self.named_in(body, "target", &[])?;
                let (gains, loses) = (text(&body["add"]), text(&body["remove"]));
                if gains.is_empty() && loses.is_empty() {
                    return refuse("name a condition to add or remove");
                }
                self.table
                    .condition(&json!({"target": who, "add": gains, "remove": loses}))?;
                let change = if gains.is_empty() {
                    format!("−{loses}")
                } else {
                    format!("+{gains}")
                };
                format!("{}: {change}.", self.table.name(&who))
            }
            "spawn" => {
                let wanted = either(raw_text(&body["location"]), self.table.here());
                let at = self.one(&wanted, place)?;
                let many = count(body, "count", 1)?.clamp(1, 12);
                let mut kind = text(&body["template"]);
                let copy = text(&body["copy"]);
                let from = if !kind.is_empty() {
                    match template(&self.table, "enemies", &kind) {
                        Some(from) => from,
                        None => return refuse(format!("the bestiary has no {}", quoted(&kind))),
                    }
                } else if !copy.is_empty() {
                    let copied = self.one(&copy, &["enemy"])?;
                    let mut from = self.table.data(&copied).clone();
                    from["name"] = json!(self.table.name(&copied));
                    kind = raw_text(&from["template"]);
                    from
                } else {
                    return refuse("pick a bestiary entry or a foe to copy");
                };
                let made: Vec<String> = (0..many).map(|_| self.spawn(&from, &at, &kind)).collect();
                let name = either(raw_text(&from["name"]), kind);
                let text = format!("{many} × {name} placed");
                self.table.event(
                    "gm_spawn",
                    json!({"location": at, "enemies": made, "text": text}),
                );
                add(json!({"spawned": made}));
                format!("Placed {many} × {name} at {}.", self.table.name(&at))
            }
            "start_fight" => {
                let Some(lead) = lead else {
                    return refuse("there is no party to fight");
                };
                if self.table.foes_here().is_empty() {
                    return refuse("no living foe is here; place one first");
                }
                self.table.raise_threat(&lead);
                let line = self.table.appearance();
                self.told(&either(line, "Steel is drawn. The fight begins."), "gm");
                "The fight is on.".into()
            }
            "end_fight" => {
                if lead.is_none() {
                    return refuse("there is no party");
                }
                for pc in &party {
                    if self.table.scene(pc).is_object() {
                        let scene = self.table.scene_mut(pc);
                        scene["threat"] = json!(false);
                        drop_key(scene, "combat_round");
                    }
                    drop_key(self.table.data_mut(pc), "pending_attack");
                }
                self.desk_power(&json!({"op": "init_clear"}), false)?;
                self.told("The fight is over.", "gm");
                "Fight ended.".into()
            }
            "defeat" => {
                let who = self.named_in(body, "target", &["enemy", "npc"])?;
                let hp = whole(&self.table.data(&who)["hp"]);
                if hp != 0 {
                    self.hurt(&who, hp)?;
                }
                self.table.settle_threat();
                format!("{} is down.", self.table.name(&who))
            }
            "revive" => {
                let who = self.named_in(body, "target", &["enemy", "npc", "pc"])?;
                let data = self.table.data_mut(&who);
                let mut held = ids(&data["conditions"]);
                held.retain(|word| word != "down" && word != "dead");
                data["conditions"] = json!(held);
                data["hp"] = json!(match whole(most_hp(data)) {
                    0 => 1,
                    hp => hp,
                });
                format!("{} is back at full strength.", self.table.name(&who))
            }
            "remove" => {
                let who = self.named_in(body, "target", &["enemy", "npc", "object"])?;
                let name = self.table.name(&who);
                let data = self.table.data_mut(&who);
                if truthy(&data["gm_made"]) {
                    drop_key(&mut self.table.campaign["entities"], &who);
                } else {
                    data["location"] = Value::Null;
                    drop_key(data, "at");
                }
                format!("{name} removed from play.")
            }
            "place" => {
                let who = self.named_in(body, "target", &["enemy", "npc", "object"])?;
                let at = self.named_in(body, "location", place)?;
                if self.table.campaign["entities"][who.as_str()]["kind"] == "object" {
                    self.drop_from_packs(&who, false);
                    self.table.data_mut(&who)["at"] = json!(at);
                } else {
                    self.table.data_mut(&who)["location"] = json!(at);
                }
                if at == self.table.here() {
                    for pc in &party {
                        if truthy(&self.table.scene(pc)["threat"]) {
                            self.table.see_foes(pc);
                        }
                    }
                }
                format!(
                    "{} is now at {}.",
                    self.table.name(&who),
                    self.table.name(&at)
                )
            }
            "add_npc" => {
                let name = need(body, "name")?;
                let at = either(raw_text(&body["location"]), self.table.here());
                let kind = text(&body["template"]);
                let from = template(&self.table, "npcs", &kind).unwrap_or_default();
                let word = |key: &str| either(raw_text(&body[key]), raw_text(&from[key]));
                let mut data = json!({
                    "personality": word("personality"), "motivations": word("motivations"),
                    "notes": word("notes"), "knowledge": [], "relationships": [],
                    "location": at, "gm_made": true,
                });
                if truthy(&from["art"]) {
                    data["portrait"] = from["art"].clone();
                }
                if !kind.is_empty() {
                    data["template_id"] = json!(kind);
                }
                let id = self.enter(&either(slug(&name), "npc"), "npc", &name, data);
                let text = format!("{name} joined the cast");
                self.table.event("gm_npc", json!({"npc": id, "text": text}));
                add(json!({"npc": id}));
                format!("{name} added.")
            }
            "give" => {
                let to = self.named_in(body, "to", &["pc", "npc"])?;
                let given = self.give(&need(body, "item")?, &to)?;
                let (who, what) = (self.table.name(&to), raw_text(&given["name"]));
                self.told(&format!("{who} receives {what}."), "gm");
                add(given);
                format!("{what} given to {who}.")
            }
            "take_away" => {
                let from = self.named_in(body, "from", &["pc", "npc"])?;
                let item = need(body, "item")?;
                let name = self.table.name(&from);
                let data = self.table.data_mut(&from);
                let mut pack = rows(&data["inventory"]).to_vec();
                let before = pack.len();
                pack.retain(|card| card_id(card) != item);
                if pack.len() == before {
                    return refuse(format!("{name} is not carrying that"));
                }
                let mut hands = ids(&data["hands"]);
                hands.retain(|held| *held != item);
                data["inventory"] = json!(pack);
                data["hands"] = json!(hands);
                format!("Taken from {name}.")
            }
            "reveal_fact" => {
                let id = need(body, "fact")?;
                let facts = rows(&self.table.campaign["facts"]);
                let Some(at) = facts.iter().position(|fact| fact["id"] == id.as_str()) else {
                    return refuse("there is no such fact");
                };
                let fact = facts[at].clone();
                let to = either(raw_text(&body["to"]), "all");
                let mut learned = if to == "all" {
                    party
                } else {
                    vec![self.one(&to, &["pc"])?]
                };
                learned.retain(|pc| self.table.impart(pc, &id));
                for pc in &learned {
                    self.table.facts_learned(pc, std::slice::from_ref(&id));
                }
                if fact["kind"] == "gm_secret" && !learned.is_empty() {
                    self.table.campaign["facts"][at]["kind"] = json!("character");
                }
                self.told(&raw_text(&fact["text"]), "gm");
                match learned.len() {
                    0 => "They already knew it.".into(),
                    many => format!("Revealed to {many} player(s)."),
                }
            }
            "add_fact" => {
                let text = need(body, "text")?;
                let secret = truthy(&body["secret"]);
                let known: Vec<&str> = if truthy(&body["reveal"]) {
                    party.iter().map(String::as_str).collect()
                } else {
                    Vec::new()
                };
                let kind = if secret { "gm_secret" } else { "world" };
                self.table.fact(kind, &text, &known);
                if !known.is_empty() {
                    self.told(&text, "gm");
                }
                if secret {
                    "Secret noted."
                } else {
                    "Fact recorded."
                }
                .into()
            }
            "objective" => {
                let name = need(body, "name")?;
                let status = either(raw_text(&body["status"]), "open");
                if !["open", "in_progress", "complete", "failed"].contains(&status.as_str()) {
                    return refuse("status must be open, in_progress, complete or failed");
                }
                self.table
                    .objective(&json!({"name": name, "status": status}));
                if matches!(status.as_str(), "complete" | "failed") {
                    self.told(&format!("Objective {status}: {name}."), "gm");
                }
                format!("{name}: {}.", status.replace('_', " "))
            }
            "clock" => {
                let owner = self.named_in(body, "owner", &[])?;
                let id = need(body, "clock")?;
                let clock = clocks_of(self.table.data(&owner))
                    .into_iter()
                    .find(|clock| raw_text(&clock["id"]) == id);
                let Some(clock) = clock else {
                    return refuse("there is no such clock");
                };
                let by = count(body, "amount", 1)?;
                let before = self.table.results.len();
                if by < 0 {
                    let held = self.table.clock_state(&owner, &id);
                    let key = if clock["shape"] == "progress" {
                        "current"
                    } else {
                        "token"
                    };
                    held[key] = json!((whole(&held[key]) + by).max(0));
                } else {
                    let who = lead.unwrap_or_else(|| owner.clone());
                    let now = json!({"kind": "manual", "amount": 1});
                    for _ in 0..by {
                        self.table.move_clock(&who, &owner, &clock, &now)?;
                    }
                }
                let fired: Vec<Value> = self.table.results[before..]
                    .iter()
                    .filter(|row| row["kind"] == "clock" && row["clock_id"] == clock["id"])
                    .cloned()
                    .collect();
                for row in &fired {
                    self.told(&raw_text(&row["line"]), "gm");
                }
                add(json!({"fired": fired}));
                format!("{} moved {by:+}.", either(raw_text(&clock["label"]), id))
            }
            "clock_reset" => {
                let owner = self.named_in(body, "owner", &[])?;
                let id = need(body, "clock")?;
                let data = self.table.data_mut(&owner);
                if data["clock_runtime"].is_object() {
                    drop_key(&mut data["clock_runtime"], &id);
                }
                "Clock reset.".into()
            }
            "export_log" => {
                let title = raw_text(&self.around["title"]);
                let mut said = rows(&self.around["told"]).to_vec();
                said.extend_from_slice(rows(&self.memory["transcript"]));
                self.session_log = Some(gm_desk::session_log(&title, &self.notes, &said));
                let path = raw_text(&self.around["log_file"]);
                let message = format!("Session log saved to {path}.");
                add(json!({"path": path}));
                message
            }
            _ => return Ok(None),
        };
        out["message"] = json!(message);
        Ok(Some(out))
    }
}
