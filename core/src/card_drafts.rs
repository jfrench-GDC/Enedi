//! Drafting: every player picks from a pack in secret, and then the packs move on.
//!
//! A `draft` step goes round a pile that each player has. Everyone picks at the same
//! time, and nobody learns more than who is done. When all have picked, the cards go
//! to another pile of their own, the rest of each pack goes to a neighbour, and the
//! next round begins. It ends after a number of rounds, or with the last card. Players
//! can also hold on to nothing: then every round takes back what was picked before,
//! and one more card is picked from all of it.
//! The question is the same sealed one that [`crate::commitments`] puts.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::piles::{card_id, personal, zone_meta};

pub const KEYS: [&str; 9] = [
    "prompt", "from", "to", "picks", "rounds", "pass", "again", "change", "left",
];
/// Who the rest of a pack goes to.
pub const PASS: [&str; 2] = ["next", "previous"];

/// How many cards each player picks in this round, which is counted from 1.
fn picks(step: &Value, round: i64) -> i64 {
    match step["again"] == true {
        true => round,
        false => step["picks"].as_i64().unwrap_or(1).max(1),
    }
}

/// The sealed question of one round, as [`crate::commitments::opened`] reads it.
pub fn question(step: &Value, round: i64) -> Value {
    json!({"op": "choice", "sealed": {
        "picks": picks(step, round), "change": step["change"] == true}})
}

/// An answer for every card of a pack. Copies of one card are told apart.
pub fn answers(pack: &[Value], label: impl Fn(&str) -> String) -> Vec<Value> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let cards = pack.iter().map(|card| {
        let id = card_id(card);
        let copy = seen.entry(id.clone()).or_default();
        *copy += 1;
        let handle = match *copy {
            1 => id.clone(),
            copy => format!("{id}#{copy}"),
        };
        json!({"id": handle, "label": label(&id), "value": id})
    });
    cards.collect()
}

/// Everyone's pack, one place on.
pub fn passed(packs: Vec<Value>, way: &str) -> Vec<Value> {
    let mut packs = packs;
    if !packs.is_empty() {
        match way {
            "previous" => packs.rotate_left(1),
            _ => packs.rotate_right(1),
        }
    }
    packs
}

/// What is wrong with one draft step, by the field it is about.
pub fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let own = |key: &str| {
        let pile = zone_meta(document, step[key].as_str().unwrap_or(""));
        pile.is_some_and(personal)
    };
    if !own("from") {
        out.push(("from", "the packs are in a pile that each player has"));
    }
    if !own("to") || step["to"] == step["from"] {
        out.push(("to", "choose another pile that each player has"));
    }
    // Who can look at the packs or the picks would know what everybody chose.
    for key in ["from", "to"] {
        let pile = zone_meta(document, step[key].as_str().unwrap_or(""));
        if pile.is_some_and(|pile| personal(pile) && pile["visibility"] != "owner") {
            out.push((key, "only its owner may look into this pile"));
        }
    }
    let left = &step["left"];
    if !left.is_null() && zone_meta(document, left.as_str().unwrap_or("")).is_none() {
        out.push(("left", "choose a pile this book has"));
    }
    let most = crate::commitments::MOST_PICKS;
    let picks = &step["picks"];
    if !picks.is_null() && !picks.as_i64().is_some_and(|n| (1..=most).contains(&n)) {
        out.push(("picks", "a player picks from 1 to 12 cards"));
    }
    let rounds = &step["rounds"];
    if !rounds.is_null() && !rounds.as_i64().is_some_and(|n| (1..=99).contains(&n)) {
        out.push(("rounds", "a draft goes on for 1 to 99 rounds"));
    }
    if !step["pass"].is_null() && !step["pass"].as_str().is_some_and(|way| PASS.contains(&way)) {
        out.push(("pass", "choose who the packs go to"));
    }
    for key in ["again", "change"] {
        if !step[key].is_null() && !step[key].is_boolean() {
            out.push((key, "say yes or no"));
        }
    }
    if step["again"] == true && step["rounds"].is_null() {
        out.push(("rounds", "say how many rounds this goes on"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_go_round_and_copies_have_names_of_their_own() {
        let packs = || vec![json!("a"), json!("b"), json!("c")];
        assert_eq!(
            passed(packs(), "next"),
            [json!("c"), json!("a"), json!("b")]
        );
        assert_eq!(
            passed(packs(), "previous"),
            [json!("b"), json!("c"), json!("a")]
        );
        assert!(passed(vec![], "next").is_empty());
        let rows = answers(&[json!("coat"), json!({"id": "coat"})], str::to_uppercase);
        assert_eq!(
            rows[1],
            json!({"id": "coat#2", "label": "COAT", "value": "coat"})
        );
    }

    #[test]
    fn a_growing_draft_picks_one_more_each_round() {
        let step = json!({"again": true, "picks": 4});
        assert_eq!(question(&step, 3)["sealed"]["picks"], 3);
        assert_eq!(question(&json!({"picks": 2}), 3)["sealed"]["picks"], 2);
    }

    #[test]
    fn a_draft_that_would_show_the_picks_is_named() {
        let pile =
            |id: &str, seen: &str| json!({"id": id, "owner": "personal", "visibility": seen});
        let doc = json!({"zones": [pile("pack", "owner"), pile("table", "public")]});
        let said = |step: Value| step_faults(&doc, &step);
        assert_eq!(said(json!({"from": "pack", "to": "table"}))[0].0, "to");
        assert_eq!(said(json!({"from": "pack", "to": "pack"}))[0].0, "to");
        let more = json!({"from": "pack", "to": "table", "again": true, "pass": "up", "picks": 0});
        let fields: Vec<&str> = said(more).into_iter().map(|row| row.0).collect();
        assert_eq!(fields, ["to", "picks", "pass", "rounds"]);
    }
}
