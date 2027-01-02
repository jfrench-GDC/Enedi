//! Showing that nobody can do better, from what everyone can see.
//!
//! A `prove` step compares the cards a player has laid in a pile with every set the
//! other player could still lay in theirs. The cards that could come are all those that
//! nobody can see, in hands and decks alike. They are put together before anything is
//! looked at, so the answer is the same whoever holds which of them, and it tells
//! nothing about a hand. Shapes are ranked in the order the step names them, and within
//! a shape the sum of a mark decides. A search that would be too long is refused.

use std::cmp::Ordering;

use serde_json::{Map, Value};

use crate::card_layouts::{mark, rows, shapes};
use crate::piles::{card_id, zone_meta};

pub const KEYS: [&str; 6] = ["pile", "against", "size", "groups", "rank", "ties"];
/// The most sets one proof looks at.
pub const MOST: u64 = 60_000;
pub const TOO_MANY: &str = "Too many cards are still unseen to prove this";

/// Every card that not everyone can see, in an order that says nothing of where it lies.
pub fn unseen(doc: &Value, zones: &Map<String, Value>) -> Vec<String> {
    let mut out = vec![];
    for (key, pile) in zones {
        let zone = key.rsplit_once('/').map_or(key.as_str(), |(_, zone)| zone);
        let meta = zone_meta(doc, zone);
        let hidden =
            meta.is_some_and(|meta| matches!(meta["visibility"].as_str(), Some("gm" | "owner")));
        for card in pile.as_array().into_iter().flatten() {
            if hidden || crate::card_columns::down(card) {
                out.push(card_id(card));
                // Nobody is told what lies under a card they cannot see.
                out.extend(crate::card_ties::under(card).map(card_id));
            }
        }
    }
    out.sort();
    out
}

/// How good a set is: a lower shape number is better, then a higher sum.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Worth(usize, i64);

fn worth(doc: &Value, step: &Value, cards: &[String]) -> Worth {
    let found = shapes(doc, &step["groups"], cards);
    let order: Vec<&str> = rows(step, "groups").filter_map(Value::as_str).collect();
    let best = found.iter().filter_map(|group| {
        let mut order = order.iter();
        order.position(|id| *id == group.shape)
    });
    let rank = step["rank"].as_str().unwrap_or("");
    let sum = cards.iter().map(|card| mark(doc, card, rank)).sum();
    // A set that makes none of the shapes comes after all of them.
    Worth(best.min().unwrap_or(order.len()), sum)
}

fn against(new: Worth, old: Worth) -> Ordering {
    old.0.cmp(&new.0).then(new.1.cmp(&old.1))
}

/// How many ways there are to choose so many things, as far as it matters here.
fn ways(from: usize, take: usize) -> u64 {
    let (from, take) = (from as u64, take as u64);
    (0..take).fold(1u64, |ways, n| {
        (ways.saturating_mul(from.saturating_sub(n))) / (n + 1)
    })
}

/// Whether no set the other player could still have beats this one.
pub fn holds(
    doc: &Value,
    step: &Value,
    mine: &[String],
    theirs: &[String],
    unseen: &[String],
) -> Result<bool, String> {
    let size = step["size"].as_u64().unwrap_or(0) as usize;
    if mine.len() != size {
        return Err(format!("Lay {size} cards here first"));
    }
    let own = worth(doc, step, mine);
    let missing = size.saturating_sub(theirs.len());
    if missing > unseen.len() {
        return Ok(true);
    }
    if ways(unseen.len(), missing) > MOST {
        return Err(TOO_MANY.into());
    }
    let beaten = |cards: &[String]| match against(worth(doc, step, cards), own) {
        Ordering::Greater => true,
        Ordering::Equal => step["ties"] == true,
        Ordering::Less => false,
    };
    let mut at: Vec<usize> = (0..missing).collect();
    let mut set = theirs.to_vec();
    loop {
        set.truncate(theirs.len());
        set.extend(at.iter().map(|at| unseen[*at].clone()));
        if beaten(&set) {
            return Ok(false);
        }
        // The next choice, in order: raise the last place that can still go up.
        let last = (0..missing)
            .rev()
            .find(|n| at[*n] + missing - n < unseen.len());
        let Some(last) = last else {
            return Ok(true);
        };
        at[last] += 1;
        for n in last + 1..missing {
            at[n] = at[n - 1] + 1;
        }
    }
}

/// What is wrong with one `prove` step, by the field it is about.
pub fn step_faults(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let pile = zone_meta(document, step["pile"].as_str().unwrap_or(""));
    let open = pile.is_some_and(|zone| {
        crate::piles::personal(zone) && !matches!(zone["visibility"].as_str(), Some("gm" | "owner"))
    });
    if !open {
        out.push((
            "pile",
            "choose a pile that each player has and everyone can see",
        ));
    }
    let who = step["against"].as_str();
    if !step["against"].is_null() && !who.is_some_and(|who| ["next", "target"].contains(&who)) {
        out.push(("against", "choose which other player this is against"));
    }
    if !step["size"].as_i64().is_some_and(|n| (1..=5).contains(&n)) {
        out.push(("size", "a set has from 1 to 5 cards"));
    }
    let known = |id: &Value| rows(document, "groups").any(|row| row["id"] == *id);
    if rows(step, "groups").next().is_none() || !rows(step, "groups").all(known) {
        out.push(("groups", "name the shapes, the best first"));
    }
    if step["rank"].as_str().is_none_or(str::is_empty) {
        out.push((
            "rank",
            "choose the mark that decides between two of a shape",
        ));
    }
    if !step["ties"].is_null() && !step["ties"].is_boolean() {
        out.push(("ties", "say yes or no"));
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        out.push(("as", "name the answer so later steps can use it"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn book() -> Value {
        let cards: Vec<Value> = (1..=6)
            .flat_map(|n| {
                ["oak", "elm"].map(
                    |suit| json!({"id": format!("{suit}-{n}"), "icons": {suit: 1, "height": n}}),
                )
            })
            .collect();
        json!({"cards": cards, "groups": [
            {"id": "same", "like": "same", "rank": "height", "least": 2, "most": 2},
            {"id": "run", "like": "run", "rank": "height", "least": 2, "most": 2}]})
    }

    fn step() -> Value {
        json!({"size": 2, "groups": ["run", "same"], "rank": "height"})
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_claim_waits_for_the_last_card_that_could_beat_it() {
        let (mine, theirs) = (ids(&["oak-4", "oak-5"]), ids(&["elm-5"]));
        let holds = |left: &[&str]| holds(&book(), &step(), &mine, &theirs, &ids(left)).unwrap();
        // A five and a six make the better run.
        assert!(!holds(&["elm-1", "elm-6", "oak-1"]));
        assert!(
            holds(&["elm-1", "elm-4", "oak-1"]),
            "a tie does not beat it"
        );
        assert!(holds(&[]));
        let ties = json!({"size": 2, "groups": ["run", "same"], "rank": "height", "ties": true});
        let even = super::holds(&book(), &ties, &mine, &theirs, &ids(&["elm-4"]));
        assert_eq!(even, Ok(false));
    }

    #[test]
    fn every_set_is_looked_at_and_a_long_search_is_refused() {
        let left = ids(&["elm-1", "elm-2", "elm-3", "elm-5", "elm-6"]);
        let mine = ids(&["oak-4", "oak-5"]);
        assert_eq!(holds(&book(), &step(), &mine, &[], &left), Ok(false));
        assert_eq!(holds(&book(), &step(), &mine, &[], &left[..4]), Ok(true));
        let many: Vec<String> = (0..400).map(|n| format!("card-{n}")).collect();
        let long = holds(&book(), &step(), &mine, &[], &many);
        assert_eq!(long, Err(TOO_MANY.to_string()));
        assert!(holds(&book(), &step(), &mine[..1], &[], &left).is_err());
        assert_eq!((ways(5, 2), ways(60, 3)), (10, 34220));
    }

    #[test]
    fn what_is_unseen_does_not_say_who_holds_it() {
        let doc = json!({"zones": [{"id": "hand", "owner": "personal", "visibility": "owner"},
            {"id": "row", "visibility": "public"}, {"id": "deck", "visibility": "gm"}]});
        let deal = |ada: Value, bo: Value, deck: Value| {
            let zones = json!({"ada/hand": ada, "bo/hand": bo, "deck": deck,
                "row": ["x", {"id": "y", "down": true}]});
            unseen(&doc, zones.as_object().unwrap())
        };
        let one = deal(json!(["a", "b"]), json!(["c"]), json!(["d"]));
        assert_eq!(one, ["a", "b", "c", "d", "y"]);
        assert_eq!(one, deal(json!(["d"]), json!(["a"]), json!(["c", "b"])));
    }

    #[test]
    fn cards_under_a_face_down_host_are_unseen() {
        let doc = json!({"zones": [
            {"id": "hand", "owner": "personal", "visibility": "owner"},
            {"id": "row", "visibility": "public"}]});
        let zones = json!({
            "ada/hand": [{"id": "stone", "with": ["bear"]}],
            "row": [
                {"id": "tree", "down": true, "with": [{"id": "pair", "join": "tuck"}]},
                {"id": "wolf", "with": ["pup"]},
                "open"]});
        // The host and what lies under it are unseen. A card under a face-up host stays seen.
        assert_eq!(
            unseen(&doc, zones.as_object().unwrap()),
            ["bear", "pair", "stone", "tree"]
        );
    }
}
