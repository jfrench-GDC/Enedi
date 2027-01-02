//! An adventure's own talk, items, foes and events. They are written beside its
//! places and people, and join the rulebook's when a table opens, so one book
//! can run many adventures and holds none of their names.
use super::{Journeys, Named, Place, Start, VERSION};
use serde_json::{json, Value};

/// The lists an adventure may add to. An entry with an id the book already has
/// takes that entry's place.
const LISTS: &[&str] = &[
    "rewards", "topics", "doings", "attempts", "scenes", "climates", "statuses", "tokens",
    "alarms", "beats", "tables", "slots", "items", "spots", "injuries", "heirs", "bonds", "claims",
    "dues", "factions", "careers", "advances", "studies", "powers", "crafts",
];
const FIGHT: &[&str] = &["attacks", "defences", "foes"];

fn rows<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value[key].as_array().into_iter().flatten()
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value[key].as_str().unwrap_or("")
}

fn join(into: &mut Value, more: &Value) {
    if !into.is_array() {
        *into = json!([]);
    }
    let Some(list) = into.as_array_mut() else {
        return;
    };
    for row in more.as_array().into_iter().flatten() {
        match list.iter_mut().find(|held| held["id"] == row["id"]) {
            Some(held) => *held = row.clone(),
            None => list.push(row.clone()),
        }
    }
}

const RULES: &[&str] = &["resources", "tracks", "conditions", "values", "cards"];
/// What lies in the book's piles as this adventure opens, by pile.
const PILES: &str = "piles";

/// What is wrong with the form of an adventure's own rules. What they name in
/// the rulebook is checked where both are at hand.
pub fn misshapen(scenario: &Value) -> Vec<String> {
    let play = &scenario["play"];
    if play.is_null() {
        return Vec::new();
    }
    let Some(rows) = play.as_object() else {
        return vec!["the adventure's own rules must be named lists".into()];
    };
    let mut out: Vec<String> = rows
        .keys()
        .filter(|key| {
            !["fight", "next", PILES].contains(&key.as_str())
                && ![LISTS, RULES].concat().contains(&key.as_str())
        })
        .map(|key| format!("the adventure's own rules have no list named \"{key}\""))
        .collect();
    for key in play["fight"]
        .as_object()
        .into_iter()
        .flat_map(|fight| fight.keys())
    {
        if !FIGHT.contains(&key.as_str()) {
            out.push(format!(
                "the adventure's own fights have no list named \"{key}\""
            ));
        }
    }
    // Only the rulebook can say which piles there are.
    let mut alone = scenario.clone();
    if let Some(rows) = alone["play"].as_object_mut() {
        rows.remove("next");
    }
    out.extend(crate::campaign_path::misshapen(scenario));
    let piles = alone["play"]
        .as_object_mut()
        .and_then(|rows| rows.remove(PILES));
    for (pile, cards) in piles.iter().flat_map(Value::as_object).flatten() {
        let named = |card: &Value| !crate::piles::card_id(card).is_empty();
        if !cards
            .as_array()
            .is_some_and(|cards| cards.iter().all(named))
        {
            out.push(format!(
                "the adventure's own pile \"{pile}\" must be a list of cards"
            ));
        }
    }
    if let Err(problem) = bring(&json!({}), &alone) {
        out.push(format!(
            "the adventure's own rules cannot be read: {problem}"
        ));
    }
    out
}

/// The book's rules with what `scenario` adds under `play`.
pub fn bring(doc: &Value, scenario: &Value) -> Result<Value, String> {
    let play = &scenario["play"];
    if play.is_null() {
        return Ok(doc.clone());
    }
    let mut out = doc.clone();
    for list in RULES {
        if play[*list].is_array() {
            join(&mut out[*list], &play[*list]);
        }
    }
    for (pile, cards) in play[PILES].as_object().into_iter().flatten() {
        let held = out["zones"].as_array_mut().into_iter().flatten();
        let zone = (held.into_iter().find(|row| row["id"] == pile.as_str()))
            .ok_or_else(|| format!("the rulebook has no pile \"{pile}\""))?;
        let ids = cards.as_array().into_iter().flatten();
        zone["initial"] = ids
            .clone()
            .map(|card| json!(crate::piles::card_id(card)))
            .collect();
        let written: Vec<&Value> = ids.filter(|card| card.is_object()).collect();
        join(&mut out["cards"], &json!(written));
    }
    let facts: Vec<Value> = rows(scenario, "facts")
        .map(|row| json!({"id": row["id"], "label": row["text"]}))
        .collect();
    join(&mut out["facts"], &json!(facts));
    if let Some(gone) = crate::campaign_path::missing(&out, scenario) {
        return Err(format!(
            "what comes next: the rulebook has no number \"{gone}\""
        ));
    }

    if out["journeys"].is_null() {
        out["journeys"] = json!({"version": VERSION});
    }
    let section = &mut out["journeys"];
    for list in LISTS {
        if play[*list].is_array() {
            join(&mut section[*list], &play[*list]);
        }
    }
    for list in FIGHT {
        if play["fight"][*list].is_array() {
            join(&mut section["fight"][*list], &play["fight"][*list]);
        }
    }
    let mut book: Journeys =
        serde_json::from_value(section.take()).map_err(|err| format!("play: {err}"))?;
    book.aims = rows(scenario, "objectives")
        .map(|row| text(row, "name").to_string())
        .collect();
    let named = |row: &Value| Named {
        id: text(row, "id").into(),
        name: text(row, "name").into(),
    };
    book.features = rows(scenario, "locations")
        .flat_map(|place| rows(place, "features"))
        .map(named)
        .collect();
    book.people = rows(scenario, "npcs").map(named).collect();
    book.encounters = rows(scenario, "encounters").map(named).collect();
    if book.travel.is_none() {
        // The adventure's own places can be asked for. Its exits move the party.
        let known = |id: &str| book.climates.iter().any(|row| row.id == id);
        book.places = rows(scenario, "locations")
            .map(|row| Place {
                climate: Some(text(row, "environment"))
                    .filter(|id| known(id))
                    .unwrap_or_default()
                    .into(),
                id: text(row, "id").into(),
                name: text(row, "name").into(),
                ..Place::default()
            })
            .collect();
    }
    let mine = |list: &str, id: &str| rows(play, list).any(|row| row["id"] == id);
    for item in &mut book.items {
        if !mine("items", &item.id) {
            continue;
        }
        if let Some(row) = rows(scenario, "items").find(|row| row["id"] == item.id) {
            if item.label.is_empty() {
                item.label = text(row, "name").into();
            }
        }
        if item.starts.is_empty() {
            item.starts = rows(scenario, "party")
                .filter(|sheet| carries(sheet, &item.id))
                .map(|sheet| Start {
                    who: text(sheet, "id").into(),
                    count: 1,
                    worn: false,
                })
                .collect();
        }
    }
    // An enemy of this adventure is played like any other, apart from what is
    // written here.
    if let Some(fight) = &mut book.fight {
        let usual = fight.foes.iter().find(|foe| foe.others).cloned();
        for foe in &mut fight.foes {
            if foe.others || !rows(&play["fight"], "foes").any(|row| row["id"] == foe.id) {
                continue;
            }
            if let Some(usual) = &usual {
                if foe.health.is_empty() {
                    foe.health = usual.health.clone();
                }
                if foe.starts.is_empty() && foe.reads.is_empty() {
                    foe.starts = usual.starts.clone();
                    foe.reads = usual.reads.clone();
                }
                if foe.moves.is_empty() {
                    foe.moves = usual.moves.clone();
                }
                if foe.parts.is_empty() {
                    foe.parts = usual.parts.clone();
                }
            }
            if foe.label.is_empty() {
                foe.label = enemy_name(scenario, &foe.id);
            }
        }
    }
    out["journeys"] = serde_json::to_value(&book).map_err(|err| err.to_string())?;
    Ok(out)
}

/// Whether a character's written inventory names this item.
pub(crate) fn carries(sheet: &Value, item: &str) -> bool {
    rows(sheet, "inventory").any(|row| row.as_str().unwrap_or(text(row, "id")) == item)
}

fn enemy_name(scenario: &Value, id: &str) -> String {
    rows(scenario, "encounters")
        .flat_map(|fight| rows(fight, "enemies"))
        .find(|row| {
            ["id", "template", "template_id"]
                .iter()
                .any(|key| row[*key] == id)
        })
        .map(|row| text(row, "name").to_string())
        .unwrap_or_default()
}
