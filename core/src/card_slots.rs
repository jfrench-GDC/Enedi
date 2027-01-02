//! Numbered places that cards move along.
//!
//! An offer whose cards keep their place is a line of numbered places. A `slide` step
//! puts a card at one of them. If a card lies there, it moves one on and pushes the
//! next, until a place is empty. Without a card, everything moves a number of places.
//! What is pushed past either end goes to the pile the line names in `out`, so a line
//! can count down until a card comes back, and no push can go round for ever.

use serde_json::{json, Value};

use crate::card_offers::place;
use crate::piles::{card_id, zone_meta};

pub const KEYS: [&str; 7] = ["of", "card", "from", "at", "way", "by", "as"];
/// Which way the cards move: to higher numbers or to lower ones.
pub const WAYS: [&str; 2] = ["up", "down"];

fn set(mut card: Value, place: i64) -> Value {
    if !card.is_object() {
        card = json!({"id": card_id(&card)});
    }
    card["slot"] = json!(place);
    card
}

/// Put cards in the order of their places, and take out those past either end.
fn settle(pile: &mut Vec<Value>, size: i64, way: &str) -> Vec<Value> {
    pile.sort_by_key(|card| card["slot"].as_i64());
    let (kept, mut gone): (Vec<Value>, Vec<Value>) = pile
        .drain(..)
        .partition(|card| (1..=size).contains(&card["slot"].as_i64().unwrap_or(0)));
    *pile = kept;
    // What was nearest the end left first.
    if way != "down" {
        gone.reverse();
    }
    gone.into_iter().map(crate::card_moves::plain).collect()
}

fn forward(way: &str) -> i64 {
    match way {
        "down" => -1,
        _ => 1,
    }
}

/// Everything moves this many places. Returns what left the line.
pub fn slide(pile: &mut Vec<Value>, size: i64, way: &str, by: i64) -> Vec<Value> {
    let by = by.clamp(0, size) * forward(way);
    for (at, card) in pile.iter_mut().enumerate() {
        let now = place(card, at);
        *card = set(card.take(), now + by);
    }
    settle(pile, size, way)
}

/// Put a card at this place and push on whatever is in the way.
pub fn insert(
    pile: &mut Vec<Value>,
    size: i64,
    way: &str,
    card: Value,
    at: i64,
) -> Result<Vec<Value>, String> {
    if !(1..=size).contains(&at) {
        return Err(format!("This line has places 1 to {size}"));
    }
    for (index, card) in pile.iter_mut().enumerate() {
        let now = place(card, index);
        *card = set(card.take(), now);
    }
    // Everything from here to the first empty place moves one on.
    let mut end = at;
    while pile.iter().any(|card| card["slot"] == end) {
        end += forward(way);
    }
    let (low, high) = (at.min(end + 1), at.max(end - 1));
    for card in pile.iter_mut().filter(|_| end != at) {
        let now = card["slot"].as_i64().unwrap_or(0);
        if (low..=high).contains(&now) {
            card["slot"] = json!(now + forward(way));
        }
    }
    pile.push(set(crate::card_moves::plain(card), at));
    Ok(settle(pile, size, way))
}

/// What is wrong with one `slide` step, by the field it is about.
pub fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let row = crate::card_layouts::rows(document, "offers").find(|row| row["id"] == step["of"]);
    if !row.is_some_and(|row| row["stay"] == true) {
        out.push(("of", "choose an offer whose cards keep their place"));
    }
    if !step["way"].is_null() && !step["way"].as_str().is_some_and(|way| WAYS.contains(&way)) {
        out.push(("way", "choose which way the cards move"));
    }
    if !step["card"].is_null() {
        if zone_meta(document, step["from"].as_str().unwrap_or("")).is_none() {
            out.push(("from", "choose the pile the card comes from"));
        }
        if step["at"].is_null() {
            out.push(("at", "say at which place the card goes"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(cards: &[(&str, i64)]) -> Vec<Value> {
        let cards = cards.iter();
        cards
            .map(|(id, slot)| json!({"id": id, "slot": slot}))
            .collect()
    }

    #[test]
    fn a_card_pushes_the_others_until_a_place_is_empty() {
        let mut pile = line(&[("a", 1), ("b", 2), ("d", 4)]);
        let gone = insert(&mut pile, 4, "up", json!("x"), 1).unwrap();
        assert_eq!(pile, line(&[("x", 1), ("a", 2), ("b", 3), ("d", 4)]));
        assert!(gone.is_empty());
        let gone = insert(&mut pile, 4, "up", json!("y"), 2).unwrap();
        assert_eq!(pile, line(&[("x", 1), ("y", 2), ("a", 3), ("b", 4)]));
        assert_eq!(gone, ["d"]);
        let gone = insert(&mut pile, 4, "down", json!("z"), 2).unwrap();
        assert_eq!(pile, line(&[("y", 1), ("z", 2), ("a", 3), ("b", 4)]));
        assert_eq!(gone, ["x"]);
        assert!(insert(&mut pile, 4, "up", json!("q"), 5).is_err());
    }

    #[test]
    fn a_line_counts_down_and_gives_its_cards_back() {
        let mut pile = line(&[("a", 1), ("b", 2), ("c", 4)]);
        assert_eq!(slide(&mut pile, 4, "down", 2), ["a", "b"]);
        assert_eq!(pile, line(&[("c", 2)]));
        assert_eq!(slide(&mut pile, 4, "down", 999), ["c"]);
        let mut pile = line(&[("a", 3), ("b", 4)]);
        assert_eq!(slide(&mut pile, 4, "up", 9), ["b", "a"]);
    }

    #[test]
    fn a_step_says_what_it_needs() {
        let doc = json!({"zones": [{"id": "hand"}], "offers": [{"id": "line", "stay": true}]});
        let said = |step: Value| -> Vec<&str> {
            let found = step_faults(&doc, &step).into_iter();
            found.map(|row| row.0).collect()
        };
        assert!(said(json!({"of": "line", "by": {"lit": 1}})).is_empty());
        let card = json!({"ref": "card"});
        assert_eq!(said(json!({"of": "line", "card": card})), ["from", "at"]);
        assert_eq!(
            said(json!({"of": "row", "way": "left", "at": 1})),
            ["of", "way"]
        );
    }
}
