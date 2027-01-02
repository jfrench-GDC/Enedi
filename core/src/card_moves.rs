//! Moving several cards at once, to a place in a pile that the author chooses.
//!
//! A `send` step takes the cards somebody picked, the next few of a pile or all of
//! it, and puts them in another pile. It says where they go: to be drawn next,
//! to be drawn last, or beside a card. Cards keep the order they came in, or the
//! order a player picked them in, unless the step turns them round. The front of a
//! pile is what is drawn next, so turning a pile over needs no shuffle.

use serde_json::Value;

use crate::card_layouts::rows;
use crate::piles::{card_id, zone_meta};

pub const KEYS: [&str; 7] = ["cards", "from", "to", "seat", "at", "beside", "turned"];
/// Where in the pile the cards go.
pub const AT: [&str; 4] = ["last", "next", "before", "after"];
/// Whose pile they go to, when each player has one.
pub const SEATS: [&str; 5] = ["target", "next", "previous", "others", "everyone"];
/// What play wrote on a card that lay on the table, which it does not take along.
const PLAYED: [&str; 4] = ["by", "group", "shape", "passed"];

/// A card as it leaves the table.
pub fn plain(mut card: Value) -> Value {
    if let Some(row) = card.as_object_mut() {
        for key in PLAYED {
            row.remove(key);
        }
        if row.len() == 1 && row.contains_key("id") {
            return row["id"].clone();
        }
    }
    card
}

/// A picked card's own handle, and the card it is a copy of.
fn named(row: &Value) -> (&str, &str) {
    let handle = row["id"].as_str().unwrap_or("");
    (handle, row["value"].as_str().unwrap_or(handle))
}

/// Take the picked cards out of a pile, in the order they were picked. Two copies
/// of a card are told apart by the handle each was picked with.
pub fn take(pile: &mut Vec<Value>, picked: &[&Value]) -> Result<Vec<Value>, String> {
    // Each copy by its own handle first, so that a stand-in never takes one of them.
    let mut places: Vec<Option<usize>> = Vec::new();
    for row in picked {
        let (handle, value) = named(row);
        let copy = handle
            .strip_prefix(value)
            .and_then(|rest| rest.strip_prefix('#'));
        let copy: usize = copy.and_then(|copy| copy.parse().ok()).unwrap_or(1);
        let place = (0..pile.len())
            .filter(|at| card_id(&pile[*at]) == value)
            .nth(copy.max(1) - 1);
        places.push(place.filter(|at| !places.contains(&Some(*at))));
    }
    // A pile can have lost a copy since, and then another copy stands for it.
    for (at, row) in picked.iter().enumerate() {
        if places[at].is_none() {
            let (_, value) = named(row);
            let free = (0..pile.len())
                .filter(|place| !places.contains(&Some(*place)))
                .find(|place| card_id(&pile[*place]) == value);
            places[at] = Some(free.ok_or("That card is no longer there")?);
        }
    }
    let places: Vec<usize> = places.into_iter().flatten().collect();
    let cards = places.iter().map(|at| pile[*at].clone()).collect();
    let mut at = 0;
    pile.retain(|_| {
        at += 1;
        !places.contains(&(at - 1))
    });
    Ok(cards)
}

/// Put cards into a pile where the step says.
pub fn put(pile: &mut Vec<Value>, cards: Vec<Value>, at: &str, beside: &str) -> Result<(), String> {
    let place = match at {
        "next" => 0,
        "before" | "after" => {
            let found = pile.iter().position(|card| card_id(card) == beside);
            let found = found.ok_or("The card to put them beside is not in that pile")?;
            found + usize::from(at == "after")
        }
        _ => pile.len(),
    };
    pile.splice(place..place, cards);
    Ok(())
}

/// Every step that sends cards, with where it stands in the document.
fn steps(document: &Value) -> Vec<(String, &Value)> {
    fn look<'a>(steps: &'a Value, path: &str, found: &mut Vec<(String, &'a Value)>) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            for key in ["steps", "then", "else"] {
                look(&step[key], &format!("{at}.{key}"), found);
            }
            if step["op"] == "send" {
                found.push((at, step));
            }
        }
    }
    let mut found = vec![];
    for row in rows(document, "procedures") {
        let id = row["id"].as_str().unwrap_or("?");
        look(&row["steps"], &format!("procedures.{id}.steps"), &mut found);
    }
    found
}

/// The piles that cards are sent from or to, whose cards a player who may see them
/// has to be able to tell apart.
pub fn piles(document: &Value) -> Vec<Value> {
    let steps = steps(document).into_iter();
    let mut found: Vec<Value> = steps
        .flat_map(|(_, step)| [step["from"].clone(), step["to"].clone()])
        .collect();
    found.sort_by_key(Value::to_string);
    found.dedup();
    found
}

pub fn faults(document: &Value) -> Vec<(String, &'static str)> {
    let steps = steps(document).into_iter();
    let wrong = steps.flat_map(|(at, step)| {
        let found = step_faults(document, step).into_iter();
        found.map(move |(key, text)| (format!("{at}.{key}"), text))
    });
    wrong.collect()
}

/// What is wrong with one step that sends cards.
fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let pile = |key: &str| zone_meta(document, step[key].as_str().unwrap_or(""));
    for key in ["from", "to"] {
        if pile(key).is_none() {
            out.push((key, "choose a pile this book has"));
        }
    }
    let cards = &step["cards"];
    let ways = ["picked", "first", "all"]
        .iter()
        .filter(|way| !cards[**way].is_null());
    if ways.count() != 1 {
        out.push(("cards", "choose which cards to send"));
    }
    let seat = &step["seat"];
    if !seat.is_null() {
        let named = seat.as_str().is_some_and(|who| SEATS.contains(&who));
        if !named && !crate::selection::finds_seats(seat) {
            out.push(("seat", "choose whose pile the cards go to"));
        }
        if !pile("to").is_some_and(crate::piles::personal) {
            out.push((
                "seat",
                "only a pile that each player has can be another player's",
            ));
        }
        let several = seat.as_str().is_some_and(crate::seats::several);
        if several && cards["first"].is_null() {
            out.push(("cards", "give each player the next few cards of a pile"));
        }
        if pile("from").is_some_and(crate::piles::personal) && step["from"] == step["to"] && several
        {
            out.push(("from", "deal from a pile that everyone shares"));
        }
    }
    let at = &step["at"];
    if !at.is_null() && !at.as_str().is_some_and(|at| AT.contains(&at)) {
        out.push(("at", "choose where in the pile the cards go"));
    }
    if (at == "before" || at == "after") && step["beside"].is_null() {
        out.push(("beside", "choose the card to put them beside"));
    }
    if !step["turned"].is_null() && !step["turned"].is_boolean() {
        out.push(("turned", "say yes or no"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn two_copies_of_a_card_are_told_apart() {
        let worn = json!({"id": "coat", "exhausted": true});
        let mut pile = vec![json!("coat"), json!("hat"), worn.clone()];
        let (coat, hat) = (
            json!({"id": "coat#2", "value": "coat"}),
            json!({"id": "hat", "value": "hat"}),
        );
        let taken = take(&mut pile, &[&coat, &hat]).unwrap();
        assert_eq!(taken, [worn, json!("hat")]);
        assert_eq!(pile, [json!("coat")]);
        assert!(take(&mut pile, &[&hat]).is_err());
    }

    #[test]
    fn another_copy_stands_in_for_one_that_has_gone() {
        let coat = |id: &str| json!({"id": id, "value": "coat"});
        let mut pile = vec![json!("hat"), json!("coat")];
        assert_eq!(take(&mut pile, &[&coat("coat#2")]).unwrap(), ["coat"]);
        assert!(take(&mut pile, &[&coat("coat#2")]).is_err());
        let worn = json!({"id": "coat", "exhausted": true});
        let mut pile = vec![json!("coat"), worn.clone()];
        let taken = take(&mut pile, &[&coat("coat#3"), &coat("coat")]).unwrap();
        assert_eq!(taken, [worn, json!("coat")]);
        assert!(pile.is_empty());
    }

    #[test]
    fn cards_go_where_the_step_says() {
        let put = |at: &str, beside: &str| {
            let mut pile = vec![json!("a"), json!("b")];
            put(&mut pile, vec![json!("x"), json!("y")], at, beside).map(|()| {
                let ids: Vec<String> = pile.iter().map(card_id).collect();
                ids.join("")
            })
        };
        assert_eq!(put("last", "").unwrap(), "abxy");
        assert_eq!(put("next", "").unwrap(), "xyab");
        assert_eq!(put("before", "b").unwrap(), "axyb");
        assert_eq!(put("after", "a").unwrap(), "axyb");
        assert!(put("after", "c").is_err());
    }

    #[test]
    fn a_card_leaves_what_play_wrote_on_it() {
        assert_eq!(plain(json!({"id": "a", "by": "ada", "group": 2})), "a");
        let worn = json!({"id": "a", "exhausted": true});
        assert_eq!(plain(worn.clone()), worn);
    }
}
