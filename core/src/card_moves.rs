//! Moving several cards at once, to a place in a pile that the author chooses.
//!
//! A `send` step takes the cards somebody picked, the next few of a pile or all of
//! it, and puts them in another pile. It says where they go: to be drawn next,
//! to be drawn last, or beside a card. Cards keep the order they came in, or the
//! order a player picked them in, unless the step turns them round. The front of a
//! pile is what is drawn next, so turning a pile over needs no shuffle.

use serde_json::{json, Value};

use crate::card_layouts::rows;
use crate::piles::{card_id, zone_meta};

pub const KEYS: [&str; 11] = [
    "cards",
    "from",
    "to",
    "seat",
    "at",
    "beside",
    "turned",
    "down",
    "copy",
    "reshuffle_from",
    "in_order",
];
/// Where in the pile the cards go.
pub const AT: [&str; 4] = ["last", "next", "before", "after"];
/// Whose pile they go to, when each player has one.
pub const SEATS: [&str; 6] = ["target", "next", "previous", "others", "everyone", "owner"];
/// What play wrote on a card that lay on the table, which it does not take along.
const PLAYED: [&str; 8] = [
    "by", "group", "shape", "passed", "down", "join", "side", "slot",
];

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

/// Which copy of its card a handle names, counted from 0.
fn copy_of(row: &Value) -> usize {
    if let Some(copy) = row["copy"].as_u64() {
        return copy as usize;
    }
    let (handle, value) = named(row);
    let copy = handle
        .strip_prefix(value)
        .and_then(|rest| rest.strip_prefix('#'));
    let copy: usize = copy.and_then(|copy| copy.parse().ok()).unwrap_or(1);
    copy.max(1) - 1
}

/// Write down in which pile each picked card lay and how, so that the very same copy is
/// found again after other copies have come or gone. Its handle counts through all the
/// piles it was picked from, and what is kept counts in its own.
pub fn remember(rows: &mut [Value], piles: &[(String, Vec<Value>)]) {
    for row in rows.iter_mut().filter(|row| row["kind"] == "card") {
        if !row["lay"].is_null() {
            continue;
        }
        let (mut copy, value) = (copy_of(row), named(row).1.to_string());
        for (name, pile) in piles {
            let same: Vec<&Value> = pile.iter().filter(|card| card_id(card) == value).collect();
            if let Some(card) = same.get(copy) {
                row["lay"] = (*card).clone();
                row["copies"] = json!(same.len());
                row["copy"] = json!(copy);
                row["in"] = json!(name);
                break;
            }
            copy -= same.len();
        }
    }
}

/// Whether a card was picked from another pile than this one, and still lies there.
pub fn elsewhere(row: &Value, pile: &str, zones: &serde_json::Map<String, Value>) -> bool {
    let Some(own) = row["in"].as_str().filter(|own| *own != pile) else {
        return false;
    };
    let held = zones.get(own).and_then(Value::as_array);
    let same = held.into_iter().flatten();
    let same = same.filter(|card| card_id(card) == named(row).1).count() as u64;
    row["copies"].as_u64().is_some_and(|copies| same >= copies)
}

/// Take the picked cards out of a pile, in the order they were picked. While a pile
/// holds as many copies of a card as then, each is where its handle says, whatever was
/// done to it since. After that, copies are told apart by how they lay.
pub fn take(pile: &mut Vec<Value>, picked: &[&Value]) -> Result<Vec<Value>, String> {
    let mut places: Vec<Option<usize>> = vec![None; picked.len()];
    // The surest sign goes first for every card, so that no copy stands in for
    // another one that was picked too.
    for sign in 0..4 {
        for (at, row) in picked.iter().enumerate() {
            if places[at].is_some() {
                continue;
            }
            let same: Vec<usize> = (0..pile.len())
                .filter(|place| card_id(&pile[*place]) == named(row).1)
                .filter(|place| crate::card_ties::same(row, &pile[*place]))
                .collect();
            let own = same.get(copy_of(row)).copied();
            let free = |place: &usize| !places.contains(&Some(*place));
            let all_there = row["copies"].as_u64() == Some(same.len() as u64);
            let as_it_lay = |place: &usize| pile[*place] == row["lay"];
            places[at] = match sign {
                0 => own
                    .filter(|place| all_there || as_it_lay(place))
                    .filter(free),
                1 => same.into_iter().filter(as_it_lay).find(free),
                2 => own.filter(free),
                _ => same.into_iter().find(free),
            };
        }
    }
    if places.contains(&None) {
        return Err("That card is no longer there".into());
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

/// Every step that moves several cards or looks at them, with where it stands in the document.
fn steps(document: &Value) -> Vec<(String, &Value)> {
    fn look<'a>(steps: &'a Value, path: &str, found: &mut Vec<(String, &'a Value)>) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            for key in ["steps", "then", "else"] {
                look(&step[key], &format!("{at}.{key}"), found);
            }
            if [
                "send", "attach", "draft", "perform", "slide", "pull", "prove",
            ]
            .iter()
            .any(|op| step["op"] == *op)
            {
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
        let found = match step["op"].as_str() {
            Some("send") => step_faults(document, step),
            Some("draft") => crate::card_drafts::step_faults(document, step),
            Some("perform") => crate::card_parts::step_faults(document, step),
            Some("slide") => crate::card_slots::step_faults(document, step),
            Some("pull") => crate::card_pulls::step_faults(document, step),
            Some("prove") => crate::card_proofs::step_faults(document, step),
            _ => vec![],
        };
        found
            .into_iter()
            .map(move |(key, text)| (format!("{at}.{key}"), text))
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
    let ways = ["picked", "first", "all", "matching"]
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
    let refill = &step["reshuffle_from"];
    if !refill.is_null() {
        if pile("reshuffle_from").is_none() || refill == &step["from"] {
            out.push(("reshuffle_from", "choose another pile this book has"));
        }
        if cards["first"].is_null() {
            out.push(("cards", "only the next few cards can run out"));
        }
    }
    let at = &step["at"];
    if !at.is_null() && !at.as_str().is_some_and(|at| AT.contains(&at)) {
        out.push(("at", "choose where in the pile the cards go"));
    }
    if (at == "before" || at == "after") && step["beside"].is_null() {
        out.push(("beside", "choose the card to put them beside"));
    }
    for key in ["turned", "down", "copy", "in_order"] {
        if !step[key].is_null() && !step[key].is_boolean() {
            out.push((key, "say yes or no"));
        }
    }
    let shared = |zone: &Value| !crate::piles::personal(zone) && zone["visibility"] != "gm";
    if step["down"] == true && !pile("to").is_some_and(shared) {
        out.push((
            "down",
            "lay cards face down in a pile that everyone can see",
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn a_picked_copy_is_found_after_an_earlier_one_has_gone() {
        let worn = json!({"id": "coat", "exhausted": true});
        let all = [json!("coat"), json!("coat"), worn.clone(), json!("coat")];
        let mut rows = vec![json!({"id": "coat#3", "value": "coat", "kind": "card"})];
        remember(&mut rows, &[("rack".into(), all.to_vec())]);
        let mut pile = vec![json!("coat"), worn.clone(), json!("coat")];
        assert_eq!(take(&mut pile, &[&rows[0]]).unwrap(), [worn]);
        assert_eq!(pile, ["coat", "coat"]);
        // The copy itself changed, and another one now lies as it did.
        let worn = json!({"id": "coat", "exhausted": true});
        let mut pile = vec![worn.clone(), json!("coat"), json!("coat"), json!("coat")];
        let taken = take(
            &mut pile,
            &[&json!({"id": "coat", "value": "coat", "lay": "coat",
            "copies": 4})],
        );
        assert_eq!(taken.unwrap(), [worn]);
    }

    #[test]
    fn a_copy_from_a_second_pile_is_counted_there() {
        let worn = json!({"id": "coat", "exhausted": true});
        let rack = vec![json!("coat"), json!("hat")];
        let chest = vec![json!("coat"), worn.clone()];
        let mut rows = vec![json!({"id": "coat#3", "value": "coat", "kind": "card"})];
        remember(
            &mut rows,
            &[
                ("rack".into(), rack.clone()),
                ("chest".into(), chest.clone()),
            ],
        );
        assert_eq!(
            (&rows[0]["in"], &rows[0]["copy"]),
            (&json!("chest"), &json!(1))
        );
        let mut pile = chest.clone();
        assert_eq!(take(&mut pile, &[&rows[0]]).unwrap(), [worn]);
        // While it lies in the chest, a coat on the rack is not the one that was picked.
        let zones = json!({"rack": rack, "chest": chest});
        let zones = zones.as_object().unwrap();
        assert!(elsewhere(&rows[0], "rack", zones) && !elsewhere(&rows[0], "chest", zones));
        let zones = json!({"rack": rack, "chest": pile});
        assert!(!elsewhere(&rows[0], "rack", zones.as_object().unwrap()));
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

    const WOOD: [&str; 6] = ["ash", "birch", "cedar", "dogwood", "elm", "hazel"];

    /// A table of two players, played the way their own programs play it.
    struct Seats {
        host: crate::native_host::NativeHost,
        path: String,
        tokens: std::collections::BTreeMap<&'static str, Value>,
        said: i64,
    }

    impl Seats {
        fn open(name: &str, steps: Value) -> Seats {
            let name = format!("enedi-{name}-{}.sqlite", std::process::id());
            let path = std::env::temp_dir().join(name);
            let path = path.to_str().unwrap().to_string();
            let _ = std::fs::remove_file(&path);
            let cards = WOOD.map(|id| json!({"id": id, "label": id.to_uppercase()}));
            let own = |id: &str| json!({"id": id, "owner": "personal", "visibility": "owner"});
            let campaign = json!({"id": "t", "seats": ["ada", "bo"], "document": {
                "version": 1, "cards": cards, "journeys": {"version": 1},
                "procedures": [{"id": "go", "label": "Go", "player_action": true, "steps": steps}],
                "zones": [
                    {"id": "stock", "owner": "shared", "visibility": "gm", "initial": WOOD},
                    own("hand"), own("eyes")]}});
            let host = crate::native_host::NativeHost::open(&path, "t", campaign).unwrap();
            host.request(json!({"op": "tokens", "host_token": "h", "guest_token": "g"}))
                .unwrap();
            let mut table = Seats {
                host,
                path,
                tokens: Default::default(),
                said: 0,
            };
            for seat in ["ada", "bo"] {
                let said = table.ask(seat, json!({"op": "join", "token": "g"}));
                table.tokens.insert(seat, said["connection_token"].clone());
            }
            table
        }

        /// What one seat is sent back.
        fn ask(&self, seat: &str, mut request: Value) -> Value {
            request["connection_token"] = json!(self.tokens.get(seat));
            request["connection_id"] = json!(seat);
            request["seat"] = json!(seat);
            let said = self.host.client_request(request).unwrap();
            assert_eq!(said["ok"], true, "{said}");
            said
        }

        fn play(&mut self, seat: &str, mut command: Value) -> Value {
            self.said += 1;
            command["schema"] = json!(1);
            command["id"] = json!(format!("c{}", self.said));
            command["actor"] = json!(seat);
            if command["type"] == "answer" {
                command["decision"] = self.kept()["pending"]["decision"].clone();
            }
            self.ask(seat, json!({"op": "submit", "command": command}))
        }

        fn kept(&self) -> Value {
            self.host.table()["campaigns"]["t"].clone()
        }

        fn sees(&self, seat: &str) -> Vec<&'static str> {
            named(self.ask(seat, json!({"op": "view"})))
        }
    }

    impl Drop for Seats {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    /// The cards that are named anywhere but in the book, which every player has.
    fn named(mut said: Value) -> Vec<&'static str> {
        fn written(value: &mut Value) {
            match value {
                Value::Object(map) => {
                    map.remove("document");
                    map.values_mut().for_each(written);
                }
                Value::Array(rows) => rows.iter_mut().for_each(written),
                _ => {}
            }
        }
        written(&mut said);
        let said = said.to_string();
        let found = WOOD.into_iter().filter(|card| said.contains(card));
        found.collect()
    }

    #[test]
    fn what_somebody_looks_at_and_keeps_is_in_nothing_another_seat_is_sent() {
        let send = |cards: Value, from: &str, to: &str| json!({"op": "send", "cards": cards, "from": from, "to": to});
        let pick = |name: &str| {
            json!({"op": "select", "as": name, "prompt": "Pick", "from": "zone.eyes",
            "least": {"lit": 1}, "most": {"lit": 1}})
        };
        let steps = json!([
            send(json!({"first": {"lit": 3}}), "stock", "eyes"),
            pick("kept"),
            send(json!({"picked": "kept"}), "eyes", "hand"),
            pick("back"),
            send(json!({"picked": "back"}), "eyes", "stock"),
        ]);
        let mut table = Seats::open("look", steps);
        table.play("ada", json!({"type": "play", "procedure": "go"}));
        assert!(table.sees("ada").contains(&"birch"));
        for card in ["birch", "cedar"] {
            assert!(table.sees("bo").is_empty(), "{:?}", table.sees("bo"));
            let choice = json!({"picked": [{"id": card}]});
            table.play("ada", json!({"type": "answer", "choice": choice}));
        }
        assert!(table.sees("bo").is_empty(), "{:?}", table.sees("bo"));
        assert_eq!(
            table.kept()["session"]["zones"]["ada/hand"],
            json!(["birch"])
        );
    }

    #[test]
    fn a_pick_in_a_draft_is_in_nothing_another_seat_is_sent() {
        let steps = json!([
            {"op": "send", "cards": {"first": {"lit": 2}}, "from": "stock", "to": "eyes",
                "seat": "everyone"},
            {"op": "draft", "prompt": "Take one", "from": "eyes", "to": "hand"},
        ]);
        let mut table = Seats::open("draft", steps);
        table.play("ada", json!({"type": "play", "procedure": "go"}));
        let (ada, bo) = (table.sees("ada"), table.sees("bo"));
        assert_eq!((ada.len(), bo.len()), (2, 2), "{ada:?} {bo:?}");
        assert!(ada.iter().all(|card| !bo.contains(card)));
        let choice = json!({"option": ada[0], "actor": "ada"});
        let said = table.play("ada", json!({"type": "answer", "choice": choice}));
        assert_eq!(named(said), ada);
        assert_eq!(table.sees("bo"), bo);
        // When the packs have gone round, each has seen one card of the other.
        let choice = json!({"option": bo[0], "actor": "bo"});
        let said = named(table.play("bo", json!({"type": "answer", "choice": choice})));
        assert!(!said.contains(&ada[0]), "{said:?}");
        assert!(!table.sees("bo").contains(&ada[0]));
        assert!(!table.sees("ada").contains(&bo[0]));
    }
}
