//! Offers: cards laid out for players to take from, which change as they are taken.
//!
//! A book names its offers in `offers`. Each is a pile with a number of places. Where
//! gaps close, the cards move up and new ones join at the end. Where they stay, every
//! card keeps the place it was laid in, and only an empty place is filled again. A card
//! can lie over others: those cannot be taken until the last card over them has gone,
//! and may lie face down till then.
//! A place is a number a rule can read, so the strength of an action can depend on
//! where its card lay, and a second offer can give the card at the same place.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::card_layouts::rows;
use crate::piles::{card_id, card_meta, personal, zone_meta};

pub const KEYS: [&str; 9] = [
    "id", "label", "pile", "from", "size", "stay", "auto", "covers", "out",
];
const COVER_KEYS: [&str; 3] = ["place", "by", "down"];

pub fn of_pile<'a>(doc: &'a Value, zone: &str) -> Option<&'a Value> {
    rows(doc, "offers").find(|row| row["pile"] == zone)
}

/// Whether cards keep the place they were laid in.
fn stays(row: &Value) -> bool {
    row["stay"] == true || rows(row, "covers").next().is_some()
}

/// Where a card of a pile lies, counted from 1.
pub fn place(card: &Value, at: usize) -> i64 {
    card["slot"].as_i64().unwrap_or(at as i64 + 1)
}

fn places(pile: &[Value]) -> BTreeSet<i64> {
    let cards = pile.iter().enumerate();
    cards.map(|(at, card)| place(card, at)).collect()
}

/// Whether a card still lies over this place.
fn covered(row: &Value, held: &BTreeSet<i64>, place: i64) -> bool {
    let over = rows(row, "covers").filter(|cover| cover["place"] == place);
    over.flat_map(|cover| rows(cover, "by"))
        .any(|by| by.as_i64().is_some_and(|by| held.contains(&by)))
}

/// Which cards of a pile can be taken.
pub fn open(doc: &Value, zone: &str, pile: &[Value]) -> Vec<bool> {
    let Some(row) = of_pile(doc, zone) else {
        return vec![true; pile.len()];
    };
    let held = places(pile);
    let cards = pile.iter().enumerate();
    cards
        .map(|(at, card)| !covered(row, &held, place(card, at)))
        .collect()
}

/// Turn up the cards that nothing lies over any more.
pub fn uncover(row: &Value, pile: &mut [Value]) {
    let held = places(pile);
    for (at, card) in pile.iter_mut().enumerate() {
        let free = !covered(row, &held, place(card, at));
        if let (true, Some(card)) = (free && stays(row), card.as_object_mut()) {
            card.remove("down");
        }
    }
}

/// Fill the empty places from a supply, the first place first. Returns the new cards.
pub fn fill(row: &Value, pile: &mut Vec<Value>, supply: &mut Vec<Value>) -> Vec<Value> {
    let size = row["size"].as_i64().unwrap_or(0);
    let held = places(pile);
    let empty: Vec<i64> = match stays(row) {
        true => (1..=size).filter(|place| !held.contains(place)).collect(),
        false => (pile.len() as i64 + 1..=size).collect(),
    };
    let count = empty.len().min(supply.len());
    let mut came = vec![];
    for (place, card) in empty.into_iter().zip(supply.drain(..count)) {
        let mut card = crate::card_moves::plain(card);
        if stays(row) {
            if !card.is_object() {
                card = json!({"id": card_id(&card)});
            }
            card["slot"] = json!(place);
            let down = rows(row, "covers").any(|row| row["place"] == place && row["down"] == true);
            if down {
                card["down"] = json!(true);
            }
        }
        came.push(card.clone());
        pile.push(card);
    }
    if stays(row) {
        pile.sort_by_key(|card| card["slot"].as_i64());
    }
    uncover(row, pile);
    came
}

/// The cards of a pile that lie where the picked ones lay in theirs.
pub fn matching(pile: &mut Vec<Value>, picked: &[&Value]) -> Vec<Value> {
    let places = picked.iter().filter_map(|row| row["place"].as_i64());
    let wanted: Vec<i64> = places.collect();
    let mut taken: Vec<(usize, Value)> = vec![];
    let mut at = 0;
    pile.retain(|card| {
        at += 1;
        let found = wanted.iter().position(|want| *want == place(card, at - 1));
        taken.extend(found.map(|order| (order, card.clone())));
        found.is_none()
    });
    taken.sort_by_key(|(order, _)| *order);
    taken.into_iter().map(|(_, card)| card).collect()
}

/// Say which place each card has, and which cannot be taken yet.
pub fn show(doc: &Value, offers: &Value, pile: &mut Value, cards: &Value) {
    let zone = pile["id"].as_str().unwrap_or("").to_string();
    let offers = json!({"offers": offers});
    let Some(row) = of_pile(&offers, &zone).filter(|row| stays(row)) else {
        return;
    };
    let empty = vec![];
    let held = cards.as_array().unwrap_or(&empty);
    let taken = places(held);
    let size = row["size"].as_i64().unwrap_or(0).max(held.len() as i64);
    let says = (1..=size).map(|spot| {
        let mut cards = held.iter().enumerate();
        let card = cards.find(|(at, card)| place(card, *at) == spot);
        let Some((_, card)) = card else {
            return format!("{spot}: empty");
        };
        let id = card_id(card);
        let label = card_meta(doc, &id).and_then(|row| row["label"].as_str());
        let label = match card["down"] == true {
            true => "Face down",
            false => label.unwrap_or(&id),
        };
        match covered(row, &taken, spot) {
            true => format!("{spot}: {label} (covered)"),
            false => format!("{spot}: {label}"),
        }
    });
    let says: Vec<String> = says.collect();
    pile["says"] = json!(says.join(" · "));
}

type Faults = Vec<(String, String)>;

/// Whether a place lies, in the end, over itself.
fn circular(row: &Value, from: i64) -> bool {
    let mut seen = BTreeSet::new();
    let mut open = vec![from];
    while let Some(place) = open.pop() {
        let over = rows(row, "covers").filter(|cover| cover["place"] == place);
        for by in over
            .flat_map(|cover| rows(cover, "by"))
            .filter_map(Value::as_i64)
        {
            if by == from {
                return true;
            }
            if seen.insert(by) {
                open.push(by);
            }
        }
    }
    false
}

/// What is wrong with the offers an author wrote, and with the steps that fill them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    if !document["offers"].is_null() && !document["offers"].is_array() {
        out.push(("offers".into(), "name the offers players take from".into()));
    }
    let (mut ids, mut piles) = (BTreeSet::new(), BTreeSet::new());
    for (index, row) in rows(document, "offers").enumerate() {
        let at = format!("offers.{index}");
        let mut fault = |field: &str, text: &str| out.push((format!("{at}.{field}"), text.into()));
        let known = |row: &Value, keys: &[&str]| -> Vec<String> {
            let keys = |key: &&String| !keys.contains(&key.as_str());
            row.as_object()
                .map(|row| row.keys().filter(keys).cloned().collect())
                .unwrap_or_default()
        };
        for key in known(row, &KEYS) {
            fault(&key, "there is no such field here");
        }
        let id = row["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !ids.insert(id.to_string()) {
            fault("id", "each offer needs an id of its own");
        }
        let zone = |key: &str| zone_meta(document, row[key].as_str().unwrap_or(""));
        // A line that no supply fills can be a player's own.
        let line = row["stay"] == true && row["from"].is_null() && row["auto"] != true;
        let shown = zone("pile")
            .is_some_and(|zone| (line || !personal(zone)) && zone["visibility"] != "gm");
        if !shown || !piles.insert(row["pile"].to_string()) {
            fault(
                "pile",
                "choose a pile that everyone can see, used by one offer",
            );
        }
        let out = &row["out"];
        if !out.is_null() && (zone("out").is_none() || *out == row["pile"]) {
            fault("out", "choose another pile this book has");
        }
        if !line
            && (!zone("from").is_some_and(|zone| !personal(zone)) || row["from"] == row["pile"])
        {
            fault("from", "choose the pile that new cards come from");
        }
        let size = row["size"].as_i64().unwrap_or(0);
        if !(1..=60).contains(&size) {
            fault("size", "give a number of places from 1 to 60");
        }
        for (n, cover) in rows(row, "covers").enumerate() {
            for key in known(cover, &COVER_KEYS) {
                fault(&format!("covers.{n}.{key}"), "there is no such field here");
            }
            let fits = |place: &Value| place.as_i64().is_some_and(|n| (1..=size).contains(&n));
            if !fits(&cover["place"]) || !rows(cover, "by").all(fits) {
                fault(&format!("covers.{n}.by"), "choose places this offer has");
            } else if circular(row, cover["place"].as_i64().unwrap_or(0)) {
                fault(
                    &format!("covers.{n}.by"),
                    "these cards lie over each other, so none could be taken",
                );
            }
        }
    }
    let filled = rows(document, "offers").filter(|row| !row["from"].is_null());
    let filled: BTreeSet<&str> = filled.filter_map(|row| row["id"].as_str()).collect();
    for row in rows(document, "procedures") {
        let at = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        step_faults(&filled, &row["steps"], &at, &mut out);
    }
    out
}

fn step_faults(offers: &BTreeSet<&str>, steps: &Value, path: &str, out: &mut Faults) {
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        let known = step["of"].as_str().is_some_and(|id| offers.contains(id));
        if step["op"] == "refill" && !known {
            out.push((
                format!("{at}.of"),
                "choose an offer that new cards come to".into(),
            ));
        }
        for key in ["steps", "then", "else"] {
            step_faults(offers, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

/// The offers whose pile is one of these, as the table holds them.
pub fn touched<'a>(doc: &'a Value, zones: &Map<String, Value>, piles: &[&str]) -> Vec<&'a Value> {
    let found = rows(doc, "offers").filter(|row| piles.iter().any(|pile| row["pile"] == *pile));
    found
        .filter(|row| zones.contains_key(row["pile"].as_str().unwrap_or("")))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(pile: &[Value]) -> Vec<String> {
        pile.iter().map(card_id).collect()
    }

    #[test]
    fn a_card_under_two_is_free_when_the_last_has_gone() {
        let row = json!({"id": "pyramid", "pile": "row", "size": 3,
            "covers": [{"place": 1, "by": [2, 3], "down": true}]});
        let doc = json!({"offers": [row]});
        let (mut pile, mut deck) = (vec![], vec![json!("a"), json!("b"), json!("c")]);
        fill(&row, &mut pile, &mut deck);
        assert_eq!(pile[0], json!({"id": "a", "slot": 1, "down": true}));
        assert_eq!(open(&doc, "row", &pile), [false, true, true]);
        pile.remove(1);
        uncover(&row, &mut pile);
        assert_eq!(open(&doc, "row", &pile), [false, true]);
        pile.remove(1);
        uncover(&row, &mut pile);
        assert_eq!(pile, [json!({"id": "a", "slot": 1})]);
        assert_eq!(open(&doc, "row", &pile), [true]);
    }

    #[test]
    fn gaps_close_or_stay() {
        let deck = || vec![json!("d"), json!("e")];
        let close = json!({"pile": "row", "size": 3});
        let mut pile = vec![json!("a"), json!("c")];
        let mut from = deck();
        fill(&close, &mut pile, &mut from);
        assert_eq!(
            (ids(&pile), ids(&from)),
            (vec!["a".into(), "c".into(), "d".into()], vec!["e".into()])
        );
        let stay = json!({"pile": "row", "size": 3, "stay": true});
        let mut pile = vec![];
        fill(
            &stay,
            &mut pile,
            &mut vec![json!("a"), json!("b"), json!("c")],
        );
        let picked = json!({"place": 2});
        assert_eq!(ids(&matching(&mut pile, &[&picked])), ["b"]);
        fill(&stay, &mut pile, &mut deck());
        assert_eq!(ids(&pile), ["a", "d", "c"]);
    }

    #[test]
    fn cards_that_lie_over_each_other_are_a_mistake() {
        let zone = |id: &str| json!({"id": id, "visibility": "public"});
        let doc = |by: i64| {
            json!({"zones": [zone("row"), zone("deck")], "offers": [
            {"id": "a", "pile": "row", "from": "deck", "size": 3, "covers": [
                {"place": 1, "by": [2]}, {"place": 2, "by": [by]}]}]})
        };
        assert_eq!(faults(&doc(3)), vec![]);
        assert_eq!(faults(&doc(1)).len(), 2);
    }
}
