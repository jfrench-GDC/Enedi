//! What a GM changes by hand at a table that plays by its own book.
//!
//! A number, a condition, an item or a clock is moved by the same effects the
//! book's own steps use, so a foe brought to nothing falls and a rule that
//! listens for the change still hears it. Who stands where, and who is in the
//! story at all, is the scenario's own record and is changed there.

use serde_json::{json, Map, Value};

use crate::executor::{self, py_key};
use crate::scenario_play;
use crate::seat_view;

const OPS: &[&str] = &[
    "damage",
    "heal",
    "set_hp",
    "number",
    "condition",
    "clock",
    "clock_reset",
    "give",
    "take_away",
    "environment",
    "spawn",
    "place",
    "remove",
    "revive",
    "add_npc",
    "start_fight",
    "bond",
];

/// The holder of a thing the GM took out of play.
const NOBODY: &str = "-";

pub fn is_op(op: &str) -> bool {
    OPS.contains(&op)
}

/// The changed campaign, and the lines the rules said while it changed.
pub struct Changed {
    pub campaign: Value,
    pub said: Vec<String>,
}

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn text<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn or<'a>(first: &'a str, then: &'a str) -> &'a str {
    if first.is_empty() {
        then
    } else {
        first
    }
}

fn whole(node: &Value, key: &str) -> Option<i64> {
    let value = &node[key];
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
}

/// The table as its rules read it now.
struct Table {
    book: Value,
    session: Value,
    people: Vec<Value>,
}

impl Table {
    fn read(campaign: &Value) -> Result<Self, String> {
        let view = seat_view::view(campaign, "", "gm", &Value::Null)?;
        let session = seat_view::session(campaign, &session_of(campaign))?;
        let mut people = everyone(campaign);
        for row in &mut people {
            if let Some(seen) = rows(&view, "scene_actors").find(|seen| seen["id"] == row["id"]) {
                row["location"] = seen["location"].clone();
            }
        }
        Ok(Self {
            book: view,
            session,
            people,
        })
    }

    fn person(&self, named: &str) -> Result<&Value, String> {
        self.people
            .iter()
            .find(|row| row["id"] == named)
            .or_else(|| self.people.iter().find(|row| row["name"] == named))
            .ok_or_else(|| "Nobody by that name is at this table.".into())
    }

    fn resources(&self) -> impl Iterator<Item = &Value> {
        self.book["resources"]
            .as_object()
            .into_iter()
            .flat_map(Map::values)
    }

    /// The foe entry of the book that this enemy plays by.
    fn foe(&self, row: &Value) -> Option<&Value> {
        let foes = || rows(&self.book["journeys"]["fight"], "foes");
        [text(row, "id"), text(row, "template")]
            .into_iter()
            .filter(|name| !name.is_empty())
            .find_map(|name| foes().find(|foe| foe["id"] == name))
            .or_else(|| foes().find(|foe| foe["others"] == true))
    }

    /// The balance that decides whether somebody is still up.
    fn health(&self, row: &Value) -> Option<&str> {
        if row["kind"] == "enemy" {
            return self
                .foe(row)
                .map(|foe| text(foe, "health"))
                .filter(|id| !id.is_empty());
        }
        self.resources()
            .find(|row| crate::sheet::is_health(row))
            .map(|row| text(row, "id"))
            .or_else(|| {
                self.book["journeys"]["fight"]["defeat"]["resource"]
                    .as_str()
                    .filter(|id| !id.is_empty())
            })
    }

    fn held(&self, who: &str, resource: &str) -> Option<i64> {
        self.session["values"][py_key(&[json!(who), json!(resource)])].as_i64()
    }

    /// What somebody holds of a balance, by the table or, before the rules have
    /// met them, by what is written on them.
    fn now(&self, row: &Value, resource: &str) -> i64 {
        self.held(text(row, "id"), resource)
            .or_else(|| self.written(row, resource))
            .or_else(|| self.book["resources"][resource]["initial"].as_i64())
            .unwrap_or(0)
    }

    fn written(&self, row: &Value, resource: &str) -> Option<i64> {
        let foe = self.foe(row).filter(|_| row["kind"] == "enemy")?;
        foe["reads"][resource]
            .as_str()
            .and_then(|field| row["numbers"][field].as_i64())
            .or_else(|| foe["starts"][resource].as_i64())
    }

    /// The most somebody has of the balance that keeps them up, where it is written.
    fn most(&self, row: &Value, resource: &str) -> Option<i64> {
        whole(&row["numbers"], "max_hp").or_else(|| self.written(row, resource))
    }

    fn floor(&self, resource: &str) -> i64 {
        let row = &self.book["resources"][resource];
        row["out_at"].as_i64().or(row["min"].as_i64()).unwrap_or(0)
    }

    fn up(&self, row: &Value) -> bool {
        let down = |list: &Value| {
            list.as_array()
                .into_iter()
                .flatten()
                .any(|name| [&row["id"], &row["name"], &row["fight"]].contains(&name) && name != "")
        };
        row["beaten"] != true
            && !down(&self.session["journey"]["down"])
            && self
                .health(row)
                .is_none_or(|id| self.now(row, id) > self.floor(id))
    }

    fn conditions(&self, who: &str) -> Vec<Value> {
        rows(&self.session, "conditions")
            .filter(|row| row["owner"] == who)
            .map(|row| {
                let known = rows(&self.book, "condition_meta").find(|meta| meta["id"] == row["id"]);
                let id = text(row, "id");
                json!(known.map_or(id, |meta| or(text(meta, "label"), id)))
            })
            .collect()
    }

    /// Every number of the book that is this person's own, as the GM may change it.
    fn numbers(&self, row: &Value) -> Vec<Value> {
        let foe = (row["kind"] == "enemy").then(|| self.foe(row)).flatten();
        self.resources()
            .filter(|held| matches!(text(held, "owner"), "" | "personal") && held["each"] != true)
            .filter(|held| {
                // A foe has only the numbers its entry gives it.
                let id = text(held, "id");
                row["kind"] != "enemy"
                    || foe.is_some_and(|foe| {
                        !foe["reads"][id].is_null() || !foe["starts"][id].is_null()
                    })
            })
            .map(|held| {
                let id = text(held, "id");
                json!({"id": id, "label": or(text(held, "label"), id), "current": self.now(row, id)})
            })
            .collect()
    }
}

/// The play so far. Before the first action there is only the rulebook.
fn session_of(campaign: &Value) -> Value {
    let mut session = match &campaign["session"] {
        kept @ Value::Object(_) => kept.clone(),
        _ => json!({}),
    };
    if !session["document"].is_object() {
        session["document"] = campaign["document"].clone();
    }
    session
}

/// The party, the people and the foes of the whole scenario, wherever they are.
fn everyone(campaign: &Value) -> Vec<Value> {
    let doc = scenario_play::document(campaign);
    let mut out = Vec::new();
    for id in scenario_play::seats(campaign) {
        let sheet = rows(doc, "party")
            .find(|row| row["id"] == id.as_str() || row["name"] == id.as_str())
            .cloned()
            .unwrap_or(json!({}));
        let mut row = crate::journeys::card(&sheet);
        row["id"] = json!(id);
        row["name"] = json!(or(text(&sheet, "name"), &id));
        row["kind"] = json!("pc");
        row["portrait"] = json!(or(text(&sheet, "portrait"), text(&sheet, "art")));
        out.push(row);
    }
    for (kind, list) in [("npc", "npcs"), ("enemy", "encounters")] {
        for place in rows(doc, list) {
            let at = scenario_play::stands(campaign, place);
            if kind == "npc" {
                let mut row = crate::journeys::card(place);
                row["id"] = place["id"].clone();
                row["name"] = json!(or(text(place, "name"), text(place, "id")));
                row["kind"] = json!(kind);
                row["location"] = json!(at);
                out.push(row);
                continue;
            }
            for foe in rows(place, "enemies") {
                let (mut row, beaten) = scenario_play::foe_row(campaign, place, foe);
                row["location"] = json!(at);
                row["beaten"] = json!(beaten);
                row["fight"] = place["id"].clone();
                row["written"] = foe.clone();
                out.push(row);
            }
        }
    }
    out
}

/// The parts of the GM's world that come from the rules: who has what left, what
/// they carry, which conditions hold, and the clocks.
pub fn world(campaign: &Value) -> Result<Value, String> {
    let table = Table::read(campaign)?;
    let doc = scenario_play::document(campaign);
    let journey = &table.session["journey"];
    let here = text(campaign, "current_location");
    let person = |row: &Value| {
        let id = text(row, "id");
        let mut out = json!({
            "id": id, "name": row["name"], "location": row["location"],
            "conditions": table.conditions(id), "alive": table.up(row),
            "numbers": table.numbers(row), "hp": null, "max_hp": null,
        });
        if let Some(health) = table.health(row).filter(|_| row["kind"] != "npc") {
            let now = table.now(row, health);
            out["hp"] = json!(now);
            out["max_hp"] = json!(table.most(row, health).unwrap_or(now).max(now));
            out["health"] = json!(health);
        }
        out
    };
    let of = |kind: &'static str| table.people.iter().filter(move |row| row["kind"] == kind);
    let party: Vec<Value> = of("pc")
        .map(|row| {
            let mut out = person(row);
            let id = text(row, "id").to_string();
            out["dead"] = json!(out["alive"] == false);
            out["portrait"] = row["portrait"].clone();
            out["known_places"] = campaign["progress"]["known_places"][&id].clone();
            out["inventory"] = carried(campaign, &table, &id).into();
            out
        })
        .collect();
    let enemies: Vec<Value> = of("enemy")
        .map(|row| {
            let mut out = row["written"].clone();
            for (key, value) in person(row).as_object().into_iter().flatten() {
                out[key] = value.clone();
            }
            out["encounter"] = row["fight"].clone();
            out["template"] = row["template"].clone();
            out["seen"] = json!(rows(&campaign["progress"], "met").any(|met| *met == row["fight"]));
            out
        })
        .collect();
    let npcs: Vec<Value> = of("npc")
        .map(|row| {
            let written = rows(doc, "npcs").find(|npc| npc["id"] == row["id"]);
            let mut out = written.cloned().unwrap_or(json!({}));
            out["location"] = row["location"].clone();
            out["conditions"] = table.conditions(text(row, "id")).into();
            out["alive"] = json!(true);
            out
        })
        .collect();
    let encounters: Vec<Value> = rows(doc, "encounters")
        .map(|fight| {
            let foes: Vec<&Value> = enemies
                .iter()
                .filter(|foe| foe["encounter"] == fight["id"])
                .collect();
            let beaten = !foes.is_empty() && foes.iter().all(|foe| foe["alive"] == false);
            let mut out = fight.clone();
            out["location"] = json!(scenario_play::stands(campaign, fight));
            out["enemies"] = foes.iter().map(|foe| foe["id"].clone()).collect();
            out["state"] = json!(if beaten { "defeated" } else { "waiting" });
            out
        })
        .collect();
    let mut bestiary: Vec<Value> = Vec::new();
    for foe in &enemies {
        let id = or(text(foe, "template"), text(foe, "id")).to_string();
        if !bestiary.iter().any(|row| row["id"] == id.as_str()) {
            let from = table.person(text(foe, "id"))?;
            let mut row = from["written"].clone();
            row["id"] = json!(id);
            row["name"] = foe["name"].clone();
            bestiary.push(row);
        }
    }
    let items: Vec<Value> = rows(doc, "items")
        .map(|item| {
            let id = text(item, "id");
            let gone = scenario_play::holder(campaign, id).as_deref() == Some(NOBODY);
            let holder = scenario_play::holder(campaign, id)
                .filter(|_| !gone)
                .unwrap_or_default();
            let at = or(text(item, "at"), text(item, "location"));
            let mut row = item.clone();
            row["holder"] = json!(holder);
            row["at"] = json!(if holder.is_empty() && !gone { at } else { "" });
            row["revealed"] = json!(
                !holder.is_empty()
                    || scenario_play::seats(campaign)
                        .iter()
                        .any(|seat| scenario_play::item_noticed(campaign, item, seat))
            );
            row
        })
        .collect();
    let climates: Vec<Value> = rows(&table.book["journeys"], "climates")
        .map(|row| json!({"id": row["id"], "label": or(text(row, "label"), text(row, "id"))}))
        .collect();
    let weather = |place: &str| {
        journey["weather"][place]
            .as_str()
            .or(journey["climate"].as_str())
            .map(str::to_string)
            .or_else(|| {
                rows(&table.book["journeys"]["travel"], "places")
                    .find(|row| row["id"] == place)
                    .map(|row| text(row, "climate").to_string())
            })
            .unwrap_or_default()
    };
    let places: Map<String, Value> = rows(doc, "locations")
        .map(|row| {
            let id = text(row, "id");
            let at = |list: &[Value]| -> Vec<Value> {
                list.iter()
                    .filter(|one| one["location"] == id)
                    .map(|one| one["id"].clone())
                    .collect()
            };
            let lying: Vec<Value> = items
                .iter()
                .filter(|item| item["at"] == id)
                .map(|item| item["id"].clone())
                .collect();
            let row = json!({
                "environment": weather(id), "npcs": at(&npcs), "enemies": at(&enemies),
                "encounters": at(&encounters), "items": lying,
            });
            (id.to_string(), row)
        })
        .collect();
    let fighting = enemies
        .iter()
        .any(|foe| foe["location"] == here && foe["alive"] == true);
    Ok(json!({
        "here": here, "party": party, "enemies": enemies, "npcs": npcs,
        "encounters": encounters, "bestiary": bestiary, "items": items,
        "bonds": crate::bonds::listed(&table.book, &table.session["journey"]),
        "clocks": clocks(&table), "places_now": places, "threat": false,
        "fighting": fighting, "rulebook": true, "climates": climates,
        "conditions": rows(&table.book, "condition_meta")
            .map(|row| json!({"id": row["id"], "label": or(text(row, "label"), text(row, "id"))}))
            .collect::<Vec<_>>(),
    }))
}

fn carried(campaign: &Value, table: &Table, who: &str) -> Vec<Value> {
    let named = |id: &str| {
        rows(&table.book["journeys"], "items")
            .find(|item| item["id"] == id)
            .map(|item| or(text(item, "label"), id).to_string())
    };
    let doc = scenario_play::document(campaign);
    let mut out: Vec<Value> = rows(doc, "items")
        .filter(|item| scenario_play::holder(campaign, text(item, "id")).as_deref() == Some(who))
        .map(|item| json!({"id": item["id"], "name": item["name"]}))
        .collect();
    for copy in rows(&table.session["journey"], "items").filter(|copy| copy["owner"] == who) {
        if !out.iter().any(|row| row["id"] == copy["item"]) {
            let id = text(copy, "item");
            out.push(json!({"id": id, "name": named(id).unwrap_or_else(|| id.to_string())}));
        }
    }
    out
}

fn clocks(table: &Table) -> Vec<Value> {
    let party: Vec<&Value> = table
        .people
        .iter()
        .filter(|row| row["kind"] == "pc")
        .collect();
    let mut out = Vec::new();
    for track in table.book["tracks"]
        .as_object()
        .into_iter()
        .flat_map(Map::values)
    {
        let id = text(track, "id");
        let owners: Vec<&str> = if track["owner"] == "personal" {
            party.iter().map(|row| text(row, "id")).collect()
        } else {
            vec![""]
        };
        for owner in owners {
            let slot = py_key(&crate::offers::track_slot(track, id, owner));
            let start = track["initial"].as_i64().unwrap_or(0);
            out.push(json!({
                "id": id, "owner": owner, "label": or(text(track, "label"), id),
                "current": table.session["values"][slot].as_i64().unwrap_or(start),
                "maximum": track["max"].as_i64().unwrap_or(0), "beats": [],
            }));
        }
    }
    out
}

/// Do one thing the GM asked for. An error names the reason and changes nothing.
pub fn change(campaign: &Value, command: &Value) -> Result<Changed, String> {
    let table = Table::read(campaign)?;
    let op = or(text(command, "op"), text(command, "type"));
    let amount = || {
        whole(command, "amount")
            .filter(|amount| *amount > 0 && *amount <= 1_000_000)
            .ok_or("Name an amount above nothing.")
    };
    match op {
        "damage" | "heal" | "set_hp" => {
            let who = table.person(text(command, "target"))?;
            let health = table
                .health(who)
                .filter(|_| who["kind"] != "npc")
                .ok_or("This book gives them no health to change.")?;
            let now = table.now(who, health);
            let most = table
                .most(who, health)
                .or_else(|| table.book["resources"][health]["max"].as_i64())
                .unwrap_or(i64::MAX);
            let floor = table.floor(health);
            let by = match op {
                "damage" => -amount()?.min((now - floor).max(0)),
                "heal" => amount()?.min((most - now).max(0)),
                _ => whole(command, "hp").unwrap_or(0).clamp(floor, most) - now,
            };
            if by == 0 {
                return Err("That is what they have already.".into());
            }
            rise(campaign, &table, who, health, by)
        }
        "number" => {
            let who = table.person(text(command, "target"))?;
            let resource = text(command, "resource");
            if !table.numbers(who).iter().any(|row| row["id"] == resource) {
                return Err("They have no such number.".into());
            }
            let by = whole(command, "by")
                .filter(|by| *by != 0 && by.abs() <= 1_000_000)
                .ok_or("Name how much it changes by.")?;
            rise(campaign, &table, who, resource, by)
        }
        "revive" => {
            let who = table.person(text(command, "target"))?;
            let health = table
                .health(who)
                .filter(|_| who["kind"] != "npc")
                .ok_or("This book gives them no health to change.")?;
            let mut next = campaign.clone();
            if let Some(beaten) = next["progress"]["defeated"].as_array_mut() {
                beaten.retain(|name| {
                    ![&who["id"], &who["name"], &who["fight"]].contains(&name) || name == ""
                });
            }
            let now = table.now(who, health);
            let most = table.most(who, health).unwrap_or(table.floor(health) + 1);
            let by = (most - now).max(0);
            rise(&next, &table, who, health, by)
        }
        "condition" => {
            let who = table.person(text(command, "target"))?;
            let (add, remove) = (text(command, "add"), text(command, "remove"));
            let named = or(add, remove).trim();
            let known: Vec<&Value> = rows(&table.book, "condition_meta").collect();
            let Some(found) = known.iter().find(|row| {
                [text(row, "id"), text(row, "label")]
                    .iter()
                    .any(|name| !name.is_empty() && name.eq_ignore_ascii_case(named))
            }) else {
                let names: Vec<&str> = known
                    .iter()
                    .map(|row| or(text(row, "label"), text(row, "id")))
                    .collect();
                return Err(if names.is_empty() {
                    "This book has no conditions.".into()
                } else {
                    format!("This book's conditions are {}.", names.join(", "))
                });
            };
            let effect = json!({"do": "status", "status": found["id"], "remove": add.is_empty(),
                "who": "target"});
            by_rules(campaign, &table, text(who, "id"), json!([effect]), false)
        }
        "clock" | "clock_reset" => {
            let id = text(command, "clock");
            let owner = text(command, "owner");
            let clock = clocks(&table)
                .into_iter()
                .find(|row| row["id"] == id && row["owner"] == owner)
                .ok_or("This book has no such clock.")?;
            let by = if op == "clock" {
                whole(command, "amount").unwrap_or(1)
            } else {
                let start = table.book["tracks"][id]["initial"].as_i64().unwrap_or(0);
                start - clock["current"].as_i64().unwrap_or(0)
            };
            let effect = json!({"do": "clock", "track": id, "by": by});
            by_rules(campaign, &table, owner, json!([effect]), false)
        }
        "give" => give(campaign, &table, command),
        "take_away" => {
            let who = table.person(text(command, "from"))?;
            let item = text(command, "item");
            if !carried(campaign, &table, text(who, "id"))
                .iter()
                .any(|row| row["id"] == item)
            {
                return Err(format!("{} is not carrying that.", text(who, "name")));
            }
            let ruled = rows(&table.book["journeys"], "items").any(|row| row["id"] == item);
            if ruled {
                let effect = json!({"do": "lose", "item": item, "who": "target"});
                return by_rules(campaign, &table, text(who, "id"), json!([effect]), false);
            }
            let mut next = campaign.clone();
            // Nobody, which is not the same as where it first lay.
            next["progress"]["held"][item] = json!(NOBODY);
            plain(next)
        }
        "bond" => {
            let mut next = campaign.clone();
            crate::bonds::by_hand(&mut next, &table.book, &table.session["journey"], command)?;
            plain(next)
        }
        "environment" => {
            let place = or(
                text(command, "location"),
                text(campaign, "current_location"),
            );
            place_id(campaign, place)?;
            let climate = text(command, "environment");
            if !rows(&table.book["journeys"], "climates").any(|row| row["id"] == climate) {
                return Err("This book has no such climate.".into());
            }
            let effect = json!({"do": "climate", "climate": climate, "place": place});
            by_rules(campaign, &table, "", json!([effect]), false)
        }
        "spawn" => spawn(campaign, &table, command),
        "place" => {
            let to = place_id(campaign, text(command, "location"))?;
            let mut next = campaign.clone();
            let target = text(command, "target");
            if let Ok(who) = table.person(target) {
                match text(who, "kind") {
                    "pc" => return Err("The party moves together. Take them there.".into()),
                    "npc" => next["progress"]["moved"][text(who, "id")] = json!(to),
                    _ => {
                        let foe = part(&mut next, who).ok_or("That foe has left play.")?;
                        join(&mut next, foe, text(who, "name"), to, command);
                    }
                }
                scenario_play::see(&mut next);
                return plain(next);
            }
            let items = next["scenario"]["items"].as_array_mut();
            let item = items
                .into_iter()
                .flatten()
                .find(|row| row["id"] == target)
                .ok_or("Nothing by that name is in this scenario.")?;
            if scenario_play::holder(campaign, target).is_some() {
                return Err("Somebody is carrying that. Take it from them first.".into());
            }
            item["at"] = json!(to);
            if let Some(item) = item.as_object_mut() {
                item.remove("feature");
                item.remove("tucked");
            }
            plain(next)
        }
        "remove" => {
            let who = table.person(text(command, "target"))?;
            let mut next = campaign.clone();
            match text(who, "kind") {
                "pc" => return Err("A character is removed by their player.".into()),
                "npc" => next["progress"]["moved"][text(who, "id")] = json!(""),
                _ => {
                    part(&mut next, who).ok_or("That foe has left play.")?;
                }
            }
            plain(next)
        }
        "add_npc" => {
            let name = text(command, "name").trim();
            if name.is_empty() {
                return Err("Name who is joining.".into());
            }
            let at = place_id(
                campaign,
                or(
                    text(command, "location"),
                    text(campaign, "current_location"),
                ),
            )?;
            let id = fresh(campaign, name);
            let mut next = campaign.clone();
            let doc = &mut next["scenario"];
            if !doc["npcs"].is_array() {
                doc["npcs"] = json!([]);
            }
            if let Some(npcs) = doc["npcs"].as_array_mut() {
                npcs.push(json!({"id": id, "name": name, "location": at,
                    "personality": text(command, "personality"), "notes": text(command, "notes")}));
            }
            plain(next)
        }
        // The book's own attacks and foes' turns run a fight, so it is on as soon
        // as the foes are here.
        "start_fight" => {
            let fight = text(command, "encounter");
            if fight.is_empty() {
                return Err("Pick the encounter that begins.".into());
            }
            if !rows(scenario_play::document(campaign), "encounters").any(|row| row["id"] == fight)
            {
                return Err("This scenario has no such encounter.".into());
            }
            let mut next = campaign.clone();
            scenario_play::bring(&mut next, fight, "");
            plain(next)
        }
        _ => Err("The GM's desk has no such power at this table.".into()),
    }
}

fn plain(campaign: Value) -> Result<Changed, String> {
    Ok(Changed {
        campaign,
        said: Vec::new(),
    })
}

/// Change somebody's number. One who was down and has something left again is up.
fn rise(
    campaign: &Value,
    table: &Table,
    who: &Value,
    resource: &str,
    by: i64,
) -> Result<Changed, String> {
    let up = table.health(who) == Some(resource)
        && table.now(who, resource) + by > table.floor(resource);
    let effects = if by == 0 {
        json!([])
    } else {
        json!([{"do": "change", "resource": resource, "by": by, "who": "target"}])
    };
    by_rules(campaign, table, text(who, "id"), effects, up)
}

fn give(campaign: &Value, table: &Table, command: &Value) -> Result<Changed, String> {
    let to = table.person(text(command, "to"))?;
    if to["kind"] != "pc" {
        return Err("Only a character carries things here.".into());
    }
    let to = text(to, "id");
    let item = text(command, "item");
    let lies = rows(scenario_play::document(campaign), "items").any(|row| row["id"] == item);
    let ruled = rows(&table.book["journeys"], "items").any(|row| row["id"] == item);
    if !lies && !ruled {
        return Err("Neither the scenario nor the book has that item.".into());
    }
    let holder = scenario_play::holder(campaign, item).filter(|_| lies);
    if holder.as_deref() == Some(to) {
        return Err("They have it already.".into());
    }
    if !ruled {
        let mut next = campaign.clone();
        next["progress"]["held"][item] = json!(to);
        return plain(next);
    }
    // The one in the story changes hands. The rulebook's own kit is made anew.
    let mut from = campaign.clone();
    if let Some(holder) = holder.filter(|name| !name.is_empty() && name != NOBODY) {
        let effect = json!({"do": "lose", "item": item, "who": "target"});
        from = by_rules(&from, table, &holder, json!([effect]), false)?.campaign;
    }
    let table = Table::read(&from)?;
    let effect = json!({"do": "gain", "item": item, "who": "target"});
    let mut done = by_rules(&from, &table, to, json!([effect]), false)?;
    let opened = &mut done.campaign["session"]["journey"]["opened"];
    if let (true, Some(opened)) = (lies, opened.as_array_mut()) {
        let mark = json!(format!("item:{item}"));
        if !opened.contains(&mark) {
            opened.push(mark);
        }
    }
    Ok(done)
}

fn place_id<'a>(campaign: &Value, place: &'a str) -> Result<&'a str, String> {
    let known = rows(scenario_play::document(campaign), "locations").any(|row| row["id"] == place);
    if known {
        Ok(place)
    } else {
        Err("This scenario has no such place.".into())
    }
}

/// An id nothing in the scenario has, made from a name.
fn fresh(campaign: &Value, name: &str) -> String {
    let slug: String = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    let doc = scenario_play::document(campaign);
    let taken = |id: &str| {
        ["npcs", "encounters", "items", "locations", "party"]
            .iter()
            .any(|list| rows(doc, list).any(|row| row["id"] == id))
            || everyone(campaign).iter().any(|row| row["id"] == id)
            || !campaign["session"]["journey"]["cast"][id].is_null()
    };
    let mut id = or(&slug, "new").to_string();
    let mut next = 2;
    while taken(&id) {
        id = format!("{}-{next}", or(&slug, "new"));
        next += 1;
    }
    id
}

fn spawn(campaign: &Value, table: &Table, command: &Value) -> Result<Changed, String> {
    let at = place_id(
        campaign,
        or(
            text(command, "location"),
            text(campaign, "current_location"),
        ),
    )?;
    let many = whole(command, "count").unwrap_or(1).clamp(1, 12);
    let (template, copy) = (text(command, "template"), text(command, "copy"));
    let from = table
        .people
        .iter()
        .filter(|row| row["kind"] == "enemy")
        .find(|row| {
            if copy.is_empty() {
                !template.is_empty() && [&row["template"], &row["id"]].contains(&&json!(template))
            } else {
                row["id"] == copy
            }
        })
        .ok_or("Pick a foe of this scenario to copy.")?;
    let mut next = campaign.clone();
    for _ in 0..many {
        let mut foe = from["written"].clone();
        let name = or(text(&foe, "name"), text(from, "id")).to_string();
        let id = fresh(&next, &name);
        foe["name"] = json!(numbered(&next, &name));
        foe["id"] = json!(id);
        if text(&foe, "template").is_empty() && text(&foe, "template_id").is_empty() {
            foe["template"] = from["id"].clone();
        }
        join(&mut next, foe, &name, at, command);
    }
    scenario_play::see(&mut next);
    plain(next)
}

/// "Rat", then "Rat 2": two foes of one name could not be told apart.
fn numbered(campaign: &Value, name: &str) -> String {
    let people = everyone(campaign);
    let taken = |name: &str| people.iter().any(|row| row["name"] == name);
    if !taken(name) {
        return name.into();
    }
    (2..)
        .map(|n| format!("{name} {n}"))
        .find(|name| !taken(name))
        .unwrap_or_else(|| name.into())
}

/// Take a foe out of the encounter it stands in.
fn part(campaign: &mut Value, who: &Value) -> Option<Value> {
    let fights = campaign["scenario"]["encounters"].as_array_mut()?;
    let fight = fights.iter_mut().find(|row| row["id"] == who["fight"])?;
    let foes = fight["enemies"].as_array_mut()?;
    let at = foes.iter().position(|foe| *foe == who["written"])?;
    let mut foe = foes.remove(at);
    // It is still the same foe, with what the rules know of it.
    foe["id"] = who["id"].clone();
    Some(foe)
}

/// Put a foe in an encounter of its own at a place.
fn join(campaign: &mut Value, foe: Value, name: &str, at: &str, command: &Value) {
    let id = fresh(campaign, &format!("gm {name}"));
    let doc = &mut campaign["scenario"];
    if !doc["encounters"].is_array() {
        doc["encounters"] = json!([]);
    }
    if let Some(fights) = doc["encounters"].as_array_mut() {
        fights.push(json!({"id": id, "name": name, "location": at,
            "trigger": text(command, "trigger"), "enemies": [foe]}));
    }
}

/// Run effects on one person through the book's own rules.
fn by_rules(
    campaign: &Value,
    table: &Table,
    target: &str,
    effects: Value,
    rises: bool,
) -> Result<Changed, String> {
    if campaign["pending"].is_object() {
        return Err("A question is still open at the table. Answer it first.".into());
    }
    let seats = scenario_play::seats(campaign);
    let actor = if seats.iter().any(|seat| seat == target) {
        target
    } else {
        seats.first().map_or("table", String::as_str)
    };
    let mut session = seat_view::session(campaign, &session_of(campaign))?;
    session["seats"] = seat_view::command_view(campaign, actor, target)?["seats"].clone();
    // Someone who is not where the party is still has to be known to the rules.
    if let Some(row) = table.people.iter().find(|row| row["id"] == target) {
        if session["journey"].is_object() && session["journey"]["cast"][target].is_null() {
            let mut row = row.clone();
            row["alive"] = json!(true);
            row["present"] = json!(true);
            session["journey"]["cast"][target] = row;
        }
    }
    let done = executor::by_hand(&session, actor, target, effects, rises)?;
    if done["status"] != "completed" {
        return Err("The rules ask a question about that, so it is left for play.".into());
    }
    let mut next = campaign.clone();
    crate::session_host::keep_session(&mut next, campaign, &done)?;
    let said = rows(&done, "events")
        .filter(|event| event["id"] == "say")
        .filter_map(|event| event["payload"]["text"].as_str())
        .map(str::to_string)
        .collect();
    crate::session_host::keep_story(&mut next, &done, seats.first().map(String::as_str));
    Ok(Changed {
        campaign: next,
        said,
    })
}
