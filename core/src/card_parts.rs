//! Cards with parts that each do something else.
//!
//! A card can have sides (`sides`), and a side can name an action in `does`. A
//! `perform` step goes through cards that were picked: one answer says which card comes
//! first and which of its parts is used, then the action of that part is played, then the
//! card goes where that part says. Each card is used once. With `differ` every part is
//! used once too, so the top of one card goes with the bottom of another. Parts that
//! stand for the same place on a card, as two ways to use its top, share a `part`.
//! A part whose action cannot be played now is not offered. `instead` names an action
//! that can stand in for any part, and `skip` lets a player stop early.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::card_layouts::rows;
use crate::piles::{card_meta, zone_meta};

pub const KEYS: [&str; 7] = ["prompt", "cards", "from", "to", "differ", "skip", "instead"];
/// The answer that stops early.
pub const STOP: &str = "stop";

/// One card that is still to be used, and a part of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// Which of the picked cards it is.
    pub at: usize,
    pub part: String,
    pub does: String,
    /// Where the card goes, when this part says so itself.
    pub to: Option<String>,
    pub option: Value,
}

fn name<'a>(row: &'a Value, otherwise: &'a str) -> &'a str {
    row["label"].as_str().unwrap_or(otherwise)
}

/// Which place on the card a side is.
fn part(side: &Value) -> &str {
    let part = side["part"].as_str().filter(|part| !part.is_empty());
    part.or(side["id"].as_str()).unwrap_or("")
}

/// Every way to go on. `used` has each card that was used, by its place in `picked`,
/// with the part it was used for.
pub fn ways(
    doc: &Value,
    step: &Value,
    picked: &[String],
    used: &[(usize, String)],
    mut open: impl FnMut(&str) -> bool,
) -> Vec<Way> {
    let gone = |part: &str| step["differ"] == true && used.iter().any(|(_, old)| old == part);
    let called = |id: &str| {
        let row = rows(doc, "procedures").find(|row| row["id"] == id);
        row.map_or(id, |row| name(row, id)).to_string()
    };
    let mut out = vec![];
    for (at, card) in picked.iter().enumerate() {
        if used.iter().any(|(old, _)| *old == at) {
            continue;
        }
        let Some(meta) = card_meta(doc, card) else {
            continue;
        };
        let mut stood_in = BTreeSet::new();
        for side in rows(meta, "sides") {
            let (id, place) = (side["id"].as_str().unwrap_or(""), part(side));
            if gone(place) {
                continue;
            }
            let label = format!("{}: {}", name(meta, card), name(side, id));
            let to = side["to"].as_str().map(str::to_string);
            let mut add = |handle: String, label: String, does: &str| {
                out.push(Way {
                    at,
                    part: place.into(),
                    does: does.into(),
                    to: to.clone(),
                    option: json!({"id": handle, "label": label}),
                })
            };
            if let Some(does) = side["does"].as_str().filter(|does| open(does)) {
                add(format!("{at}/{id}"), label, does);
            }
            let other = step["instead"].as_str().filter(|does| open(does));
            if let Some(does) = other.filter(|_| stood_in.insert(place.to_string())) {
                let words = format!("{}, {}: {}", name(meta, card), name(side, id), called(does));
                add(format!("{at}/{id}/instead"), words, does);
            }
        }
    }
    out
}

/// What is wrong with the parts of the cards in a book.
pub fn faults(document: &Value) -> Vec<(String, &'static str)> {
    let mut out = vec![];
    for (index, card) in rows(document, "cards").enumerate() {
        for (n, side) in rows(card, "sides").enumerate() {
            let at = format!("cards.{index}.sides.{n}");
            let does = &side["does"];
            if !does.is_null() && !rows(document, "procedures").any(|row| row["id"] == *does) {
                out.push((format!("{at}.does"), "choose an action this book has"));
            }
            let to = &side["to"];
            if !to.is_null() && zone_meta(document, to.as_str().unwrap_or("")).is_none() {
                out.push((format!("{at}.to"), "choose a pile this book has"));
            }
            if !side["part"].is_null() && !side["part"].is_string() {
                out.push((format!("{at}.part"), "name the place on the card"));
            }
        }
    }
    out
}

/// The actions a `perform` step can play.
pub fn calls(document: &Value, step: &Value) -> Vec<String> {
    let sides = rows(document, "cards").flat_map(|card| rows(card, "sides"));
    let does = sides.filter_map(|side| side["does"].as_str());
    let mut found: Vec<String> = does.map(str::to_string).collect();
    found.extend(step["instead"].as_str().map(str::to_string));
    found.sort();
    found.dedup();
    found
}

/// The actions that the `perform` steps among these can play.
pub fn played(document: &Value, steps: &Value) -> Vec<String> {
    let steps = steps.as_array().into_iter().flatten();
    let found = steps.flat_map(|step| {
        let mut found = match step["op"] == "perform" {
            true => calls(document, step),
            false => vec![],
        };
        for key in ["steps", "then", "else"] {
            found.extend(played(document, &step[key]));
        }
        found
    });
    found.collect()
}

/// What is wrong with one `perform` step, by the field it is about.
pub fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    for key in ["from", "to"] {
        if zone_meta(document, step[key].as_str().unwrap_or("")).is_none() {
            out.push((key, "choose a pile this book has"));
        }
    }
    if step["cards"]["picked"].as_str().is_none_or(str::is_empty) {
        out.push(("cards", "choose cards that an earlier step picked"));
    }
    let instead = &step["instead"];
    if !instead.is_null() && !rows(document, "procedures").any(|row| row["id"] == *instead) {
        out.push(("instead", "choose an action this book has"));
    }
    if calls(document, step).is_empty() {
        out.push((
            "cards",
            "no card has a part that does something yet. Give its sides an action",
        ));
    }
    for key in ["differ", "skip"] {
        if !step[key].is_null() && !step[key].is_boolean() {
            out.push((key, "say yes or no"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Value {
        let side = |id: &str, does: &str| json!({"id": id, "label": id, "does": does});
        json!({
            "zones": [{"id": "hand"}, {"id": "worn"}],
            "procedures": [{"id": "dig", "label": "Dig"}, {"id": "swim"}, {"id": "rest", "label": "Rest"}],
            "cards": [
                {"id": "mole", "label": "Mole", "sides": [side("top", "dig"), side("bottom", "swim")]},
                {"id": "otter", "label": "Otter", "sides": [side("top", "swim"), side("bottom", "dig")]},
            ],
        })
    }

    fn ids(ways: &[Way]) -> Vec<&str> {
        ways.iter()
            .filter_map(|way| way.option["id"].as_str())
            .collect()
    }

    #[test]
    fn the_top_of_one_goes_with_the_bottom_of_the_other() {
        let picked = ["mole".to_string(), "otter".to_string()];
        let step = json!({"differ": true});
        let all = ways(&book(), &step, &picked, &[], |_| true);
        assert_eq!(ids(&all), ["0/top", "0/bottom", "1/top", "1/bottom"]);
        let used = [(1, "top".to_string())];
        assert_eq!(
            ids(&ways(&book(), &step, &picked, &used, |_| true)),
            ["0/bottom"]
        );
        let free = ways(&book(), &json!({}), &picked, &used, |_| true);
        assert_eq!(ids(&free), ["0/top", "0/bottom"]);
    }

    #[test]
    fn a_part_that_cannot_be_played_leaves_what_stands_in_for_it() {
        let picked = ["mole".to_string()];
        let step = json!({"instead": "rest"});
        let left = ways(&book(), &step, &picked, &[], |id| id != "dig");
        assert_eq!(
            ids(&left),
            ["0/top/instead", "0/bottom", "0/bottom/instead"]
        );
        assert_eq!(left[0].option["label"], "Mole, top: Rest");
        assert_eq!(left[0].does, "rest");
    }

    #[test]
    fn a_part_with_no_action_or_pile_is_named() {
        let mut doc = book();
        doc["cards"][0]["sides"][1]["does"] = json!("fly");
        doc["cards"][1]["sides"][0]["to"] = json!("moon");
        let found: Vec<String> = faults(&doc).into_iter().map(|row| row.0).collect();
        assert_eq!(found, ["cards.0.sides.1.does", "cards.1.sides.0.to"]);
        let step =
            json!({"cards": {"picked": "pair"}, "from": "hand", "to": "moon", "instead": "fly"});
        let found: Vec<&str> = step_faults(&book(), &step)
            .into_iter()
            .map(|row| row.0)
            .collect();
        assert_eq!(found, ["to", "instead"]);
    }
}
