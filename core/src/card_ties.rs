//! What a card in play is tied to: the player it belongs to, the cards that lie under
//! it, and the time it came into play.
//!
//! A book names its piles in play in `in_play`. A card that enters one remembers whose
//! pile it came from, and counts as a new card each time it comes in, so an effect that
//! was aimed at it before it left no longer finds it. `joins` say how a card can lie
//! under another one: what both must be, which half of it shows, and which of its marks
//! still count. A card that leaves play takes nothing along. Every card under it goes
//! its own way, and copies that were made for play are gone.
//!
//! In a pile such a card is `{"id", "owner", "n", "with": [card, …]}`, and a card that
//! lies under it also has `join` and `side`. Nothing here knows a game's own words.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::card_layouts::{mark, rows};
use crate::piles::{card_id, card_meta, personal, zone_meta};

pub const KEYS: [&str; 4] = ["id", "label", "piles", "joins"];
const JOIN_KEYS: [&str; 8] = [
    "id", "label", "host", "card", "over", "same", "most", "shows",
];
pub const STEP: [&str; 6] = ["cards", "from", "to", "onto", "how", "side"];

/// Whether this book keeps track of cards in play at all.
pub fn used(doc: &Value) -> bool {
    rows(doc, "in_play").next().is_some()
}

pub fn in_play(doc: &Value, zone: &str) -> bool {
    rows(doc, "in_play").any(|row| rows(row, "piles").any(|pile| pile == zone))
}

pub fn join<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    rows(doc, "in_play")
        .flat_map(|row| rows(row, "joins"))
        .find(|row| row["id"] == id)
}

/// The cards that lie under this one.
pub fn under(card: &Value) -> impl Iterator<Item = &Value> {
    rows(card, "with")
}

/// How much of a mark one card shows by itself, as it lies.
fn shown(doc: &Value, card: &Value, icon: &str) -> i64 {
    let id = card_id(card);
    let Some(how) = card["join"].as_str() else {
        return mark(doc, &id, icon);
    };
    let counts = join(doc, how)
        .is_none_or(|row| row["shows"].is_null() || rows(row, "shows").any(|shown| shown == icon));
    if !counts {
        return 0;
    }
    match card["side"].as_str() {
        None => mark(doc, &id, icon),
        Some(side) => {
            side_of(doc, &id, side).map_or(0, |side| side["icons"][icon].as_i64().unwrap_or(0))
        }
    }
}

/// How much of a mark a card shows with all that lies under it.
pub fn marks(doc: &Value, card: &Value, icon: &str) -> i64 {
    let below = under(card).map(|card| shown(doc, card, icon));
    below.fold(shown(doc, card, icon), i64::saturating_add)
}

/// How many cards of a pile fit the one before them: the last side of the earlier card
/// and the first side of the next both show this mark. Cards face down fit nothing.
pub fn joined(doc: &Value, pile: &[Value], icon: &str) -> i64 {
    let edge = |card: &Value, last: bool| {
        let meta = card_meta(doc, &card_id(card))?;
        let sides: Vec<&Value> = rows(meta, "sides").collect();
        let side = if last { sides.last() } else { sides.first() };
        side.and_then(|side| side["icons"][icon].as_i64())
    };
    let fits = |pair: &&[Value]| {
        !pair.iter().any(crate::card_columns::down)
            // A gap between two numbered places keeps the cards apart.
            && pair[1]["slot"].as_i64().unwrap_or(1) - pair[0]["slot"].as_i64().unwrap_or(0) == 1
            && edge(&pair[0], true) > Some(0)
            && edge(&pair[1], false) > Some(0)
    };
    pile.windows(2).filter(fits).count() as i64
}

fn side_of<'a>(doc: &'a Value, card: &str, side: &str) -> Option<&'a Value> {
    rows(card_meta(doc, card)?, "sides").find(|row| row["id"] == side)
}

/// A card as an object, so that something can be written on it.
fn open(card: Value) -> Value {
    match card.is_object() {
        true => card,
        false => json!({"id": card_id(&card)}),
    }
}

/// The next number for a card that comes into play. Every copy of it counts, wherever
/// it lies, so no number comes back.
fn next(zones: &Map<String, Value>, card: &Value) -> i64 {
    let id = card_id(card);
    let piles = zones.values().filter_map(Value::as_array).flatten();
    let all = piles.flat_map(|card| std::iter::once(card).chain(under(card)));
    let held = all.filter(|held| card_id(held) == id).chain([card]);
    held.filter_map(|card| card["n"].as_i64())
        .max()
        .unwrap_or(0)
        + 1
}

/// The seat a card belongs to, when it remembers one.
pub fn owner(card: &Value) -> Option<&str> {
    card["owner"].as_str()
}

/// A card on its way from one pile to another: what arrives there. `seat` has the pile
/// that it leaves, when each player has one.
pub fn arrive(
    doc: &Value,
    zones: &Map<String, Value>,
    card: Value,
    (from, seat): (&str, &str),
    to: &str,
) -> Vec<Value> {
    if !used(doc) {
        return vec![card];
    }
    let mut card = card;
    if owner(&card).is_none() && zone_meta(doc, from).is_some_and(personal) {
        card = open(card);
        card["owner"] = json!(seat);
    }
    match (in_play(doc, from), in_play(doc, to)) {
        (true, true) => vec![card],
        (false, true) => {
            card = open(card);
            card["n"] = json!(next(zones, &card));
            vec![card]
        }
        (true, false) => apart(card)
            .into_iter()
            .filter(|card| card["copy"] != true)
            .collect(),
        (false, false) => vec![card],
    }
}

/// A card that is back with the player it belongs to needs no note of it.
pub fn home(mut card: Value, seat: &str) -> Value {
    if owner(&card) == Some(seat) {
        if let Some(row) = card.as_object_mut() {
            row.remove("owner");
        }
    }
    crate::card_moves::plain(card)
}

/// Forget how a card lay under another.
fn loose(mut card: Value) -> Value {
    if let Some(row) = card.as_object_mut() {
        row.remove("join");
        row.remove("side");
    }
    card
}

/// A card and every card that lay under it, each by itself.
fn apart(mut card: Value) -> Vec<Value> {
    let with = card.as_object_mut().and_then(|row| row.remove("with"));
    let with = with.and_then(|with| with.as_array().cloned());
    let below = with.into_iter().flatten().map(loose);
    std::iter::once(loose(card)).chain(below).collect()
}

/// Put a card under another, or over it. Returns the pile's card as it lies then.
pub fn attach(
    doc: &Value,
    host: &Value,
    card: Value,
    how: &str,
    side: Option<&str>,
) -> Result<Value, String> {
    let rule = join(doc, how).ok_or("There is no such way to put cards together")?;
    let label = |card: &Value| {
        let id = card_id(card);
        let label = card_meta(doc, &id).and_then(|row| row["label"].as_str());
        label.unwrap_or(&id).to_string()
    };
    for (key, card) in [("host", host), ("card", &card)] {
        let fits = rule[key]
            .as_str()
            .is_none_or(|icon| mark(doc, &card_id(card), icon) > 0);
        if !fits {
            return Err(format!("{} does not fit there", label(card)));
        }
    }
    let count = under(host).filter(|card| card["join"] == how).count() as i64;
    if rule["most"].as_i64().is_some_and(|most| count >= most) {
        return Err(format!("{} takes no more cards", label(host)));
    }
    let (mut top, mut low) = match rule["over"] == true {
        true => (open(card), open(host.clone())),
        false => (open(host.clone()), open(card)),
    };
    if let Some(side) = side {
        if side_of(doc, &card_id(&low), side).is_none() {
            return Err(format!("{} has no such side", label(&low)));
        }
    }
    if rule["over"] == true && rule["same"] == true {
        // It is still the card it was, with what was done to it.
        for key in ["n", "exhausted", "owner"] {
            match (low[key].is_null(), top.as_object_mut()) {
                (true, Some(top)) => drop(top.remove(key)),
                _ => top[key] = low[key].clone(),
            }
        }
    }
    let mut pieces = apart_keeping(&mut low);
    low["join"] = json!(how);
    match (side, low.as_object_mut()) {
        (Some(side), Some(low)) => drop(low.insert("side".into(), json!(side))),
        (None, Some(low)) => drop(low.remove("side")),
        _ => {}
    }
    let mut with = under(&top).cloned().collect::<Vec<Value>>();
    with.push(low);
    with.append(&mut pieces);
    top["with"] = json!(with);
    Ok(top)
}

/// Lift off the cards under this one, as they lay.
fn apart_keeping(card: &mut Value) -> Vec<Value> {
    let with = card.as_object_mut().and_then(|row| row.remove("with"));
    with.and_then(|with| with.as_array().cloned())
        .unwrap_or_default()
}

/// The cards under others in a pile, each with the card it lies under.
pub fn layers(pile: &[Value]) -> Vec<(&Value, &Value)> {
    let cards = pile.iter();
    cards
        .flat_map(|host| under(host).map(move |card| (host, card)))
        .collect()
}

/// Take a card out from under another one. `row` is how a player picked it.
pub fn lift(pile: &mut [Value], row: &Value) -> Option<Value> {
    for host in pile {
        let Some(with) = host.get_mut("with").and_then(Value::as_array_mut) else {
            continue;
        };
        let Some(at) = with.iter().position(|card| {
            let id = card_id(card) == card_id(&row["lay"]);
            *card == row["lay"] || (id && !card["n"].is_null() && same(row, card))
        }) else {
            continue;
        };
        let card = with.remove(at);
        if with.is_empty() {
            if let Some(host) = host.as_object_mut() {
                host.remove("with");
            }
        }
        return Some(loose(card));
    }
    None
}

/// Whether a card in a pile is still the one that was picked.
pub fn same(row: &Value, card: &Value) -> bool {
    row["lay"]["n"].is_null() || row["lay"]["n"] == card["n"]
}

/// Cards as players see them. The number a card came into play with would tell them
/// which copy it is after a shuffle.
pub fn veiled(mut cards: Value) -> Value {
    for card in cards.as_array_mut().into_iter().flatten() {
        if let Some(row) = card.as_object_mut() {
            row.remove("n");
            for card in row
                .get_mut("with")
                .and_then(Value::as_array_mut)
                .into_iter()
                .flatten()
            {
                if let Some(row) = card.as_object_mut() {
                    row.remove("n");
                }
            }
            if row.len() == 1 && row.contains_key("id") {
                *card = row["id"].clone();
            }
        }
    }
    cards
}

/// Say on the pile what lies under its cards.
pub fn show(doc: &Value, pile: &mut Value, cards: &Value) {
    if !in_play(doc, pile["id"].as_str().unwrap_or("")) {
        return;
    }
    let name = |card: &Value| {
        let id = card_id(card);
        let meta = card_meta(doc, &id);
        let label = meta.and_then(|row| row["label"].as_str()).unwrap_or(&id);
        let side = card["side"]
            .as_str()
            .and_then(|side| side_of(doc, &id, side));
        match side.and_then(|side| side["label"].as_str()) {
            Some(side) => format!("{label}, {side}"),
            None => label.to_string(),
        }
    };
    let hosts = cards.as_array().into_iter().flatten();
    let says: Vec<String> = hosts
        .filter(|card| under(card).next().is_some())
        .map(|card| {
            let below: Vec<String> = under(card).map(name).collect();
            format!("Under {}: {}", name(card), below.join("; "))
        })
        .collect();
    if !says.is_empty() {
        let was = pile["says"].as_str().map(str::to_string);
        let says: Vec<String> = was.into_iter().chain(says).collect();
        pile["says"] = json!(says.join(" · "));
    }
}

type Faults = Vec<(String, String)>;

/// What is wrong with the piles in play, and with the steps that use them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    if !document["in_play"].is_null() && !document["in_play"].is_array() {
        out.push(("in_play".into(), "name the piles that are in play".into()));
    }
    let marked = |name: &Value| {
        let name = name.as_str().unwrap_or("");
        rows(document, "cards").any(|card| card["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    // A mark can be on one side of a card only.
    let sided = |name: &Value| {
        let name = name.as_str().unwrap_or("");
        let mut sides = rows(document, "cards").flat_map(|card| rows(card, "sides"));
        sides.any(|side| side["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    for (index, card) in rows(document, "cards").enumerate() {
        let mut ids = BTreeSet::new();
        for (n, side) in rows(card, "sides").enumerate() {
            let at = format!("cards.{index}.sides.{n}");
            let id = side["id"].as_str().unwrap_or("").trim();
            if id.is_empty() || !ids.insert(id.to_string()) {
                out.push((
                    format!("{at}.id"),
                    "each side needs an id of its own".into(),
                ));
            }
            let icons = side["icons"].as_object().into_iter().flatten();
            if !side["icons"].is_null() && !side["icons"].is_object()
                || icons
                    .into_iter()
                    .any(|(_, count)| count.as_i64().is_none_or(|n| n < 0))
            {
                out.push((format!("{at}.icons"), "give how many of each mark".into()));
            }
        }
        if !card["sides"].is_null() && !card["sides"].is_array() {
            out.push((
                format!("cards.{index}.sides"),
                "name the sides of this card".into(),
            ));
        }
    }
    let (mut ids, mut joins, mut piles) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for (index, row) in rows(document, "in_play").enumerate() {
        let at = format!("in_play.{index}");
        let mut fault = |field: &str, text: &str| out.push((format!("{at}.{field}"), text.into()));
        for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
            if !KEYS.contains(&key.as_str()) {
                fault(key, "there is no such field here");
            }
        }
        let id = row["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !ids.insert(id.to_string()) {
            fault("id", "each of these needs an id of its own");
        }
        let fits = |pile: &Value| {
            let zone = zone_meta(document, pile.as_str().unwrap_or(""));
            zone.is_some_and(|zone| zone["visibility"] != "owner" && zone["visibility"] != "gm")
        };
        let mut any = false;
        for pile in rows(row, "piles") {
            any = true;
            if !fits(pile) || !piles.insert(pile.to_string()) {
                fault("piles", "choose piles that everyone can see, each once");
            }
        }
        if !any {
            fault("piles", "choose the piles where cards are in play");
        }
        for (n, join) in rows(row, "joins").enumerate() {
            for key in join.as_object().into_iter().flatten().map(|(key, _)| key) {
                if !JOIN_KEYS.contains(&key.as_str()) {
                    fault(&format!("joins.{n}.{key}"), "there is no such field here");
                }
            }
            let id = join["id"].as_str().unwrap_or("").trim();
            if id.is_empty() || !joins.insert(id.to_string()) {
                fault(&format!("joins.{n}.id"), "each way needs an id of its own");
            }
            for key in ["host", "card"] {
                if !join[key].is_null() && !marked(&join[key]) {
                    fault(&format!("joins.{n}.{key}"), "choose a mark the cards have");
                }
            }
            if !rows(join, "shows").all(|icon| marked(icon) || sided(icon)) {
                fault(&format!("joins.{n}.shows"), "choose marks the cards have");
            }
            if !join["most"].is_null() && join["most"].as_i64().is_none_or(|most| most < 1) {
                fault(
                    &format!("joins.{n}.most"),
                    "give a whole number of at least 1",
                );
            }
        }
    }
    for row in rows(document, "procedures") {
        let at = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        step_faults(document, &joins, &row["steps"], &at, &mut out);
    }
    out
}

fn step_faults(doc: &Value, joins: &BTreeSet<String>, steps: &Value, path: &str, out: &mut Faults) {
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        let mut fault = |key: &str, text: &str| out.push((format!("{at}.{key}"), text.into()));
        let text = |key: &str| step[key].as_str().unwrap_or("");
        match step["op"].as_str() {
            Some("attach") => {
                if zone_meta(doc, text("from")).is_none() {
                    fault("from", "choose a pile this book has");
                }
                if !in_play(doc, text("to")) {
                    fault("to", "choose a pile from the In play page");
                }
                if !joins.contains(text("how")) {
                    fault("how", "choose a way from the In play page");
                }
                let named = rows(doc, "cards")
                    .flat_map(|card| rows(card, "sides"))
                    .any(|side| side["id"] == step["side"]);
                let none = step["side"].is_null() || step["side"] == "";
                if !none && !named {
                    fault("side", "choose a side that a card has");
                }
            }
            Some("select" | "gather") => {
                for source in crate::selection::sources(&step["from"]) {
                    let (sort, pile) = source.split_once('.').unwrap_or(("", ""));
                    let zone = zone_meta(doc, pile);
                    if sort == "under" && !in_play(doc, pile) {
                        fault("from", "only cards in play have others under them");
                    }
                    let open = |zone: &Value| personal(zone) && zone["visibility"] == "public";
                    if sort == "theirs" && !zone.is_some_and(open) {
                        fault(
                            "from",
                            "choose a pile that each player has and everyone can see",
                        );
                    }
                }
            }
            Some("send") if step["seat"] == "owner" && !used(doc) => {
                fault(
                    "seat",
                    "cards only know their owner once some piles are in play",
                );
            }
            _ => {}
        }
        for key in ["steps", "then", "else"] {
            step_faults(doc, joins, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc() -> Value {
        let zone =
            |id: &str, seen: &str| json!({"id": id, "owner": "personal", "visibility": seen});
        json!({"zones": [zone("hand", "owner"), zone("front", "public"), zone("gone", "public")],
            "cards": [
                {"id": "tree", "label": "Tree", "icons": {"host": 1, "leaf": 1}},
                {"id": "pair", "label": "Pair", "icons": {"small": 1}, "sides": [
                    {"id": "left", "label": "Fox", "icons": {"fur": 2}},
                    {"id": "right", "label": "Jay", "icons": {"wing": 3}}]},
                {"id": "pup", "label": "Pup", "icons": {"host": 1, "bark": 1, "bite": 1}},
                {"id": "wolf", "label": "Wolf", "icons": {"bite": 4}}],
            "in_play": [{"id": "play", "piles": ["front"], "joins": [
                {"id": "tuck", "host": "host", "card": "small", "most": 1},
                {"id": "grow", "over": true, "same": true, "shows": ["bark"]}]}]})
    }

    #[test]
    fn half_a_card_shows_and_the_other_half_does_not() {
        let doc = doc();
        assert_eq!(faults(&doc), vec![]);
        let put = |side: &str| attach(&doc, &json!("tree"), json!("pair"), "tuck", Some(side));
        let left = put("left").unwrap();
        let read = |card: &Value| ["leaf", "fur", "wing"].map(|icon| marks(&doc, card, icon));
        assert_eq!(read(&left), [1, 2, 0]);
        assert_eq!(read(&put("right").unwrap()), [1, 0, 3]);
        assert!(put("top").is_err());
        let full = attach(&doc, &left, json!("pair"), "tuck", Some("left"));
        assert_eq!(full.unwrap_err(), "Tree takes no more cards");
        let wrong = attach(&doc, &json!("wolf"), json!("pair"), "tuck", None);
        assert_eq!(wrong.unwrap_err(), "Wolf does not fit there");
        // The same card the other way round.
        let mut pile = vec![left.clone()];
        let card = lift(&mut pile, &json!({"lay": left["with"][0]})).unwrap();
        assert_eq!(read(&pile[0]), [1, 0, 0]);
        assert_eq!(crate::card_moves::plain(card), "pair");
    }

    #[test]
    fn a_grown_card_is_still_the_card_it_was() {
        let doc = doc();
        let pup = json!({"id": "pup", "n": 3, "owner": "ada", "exhausted": true});
        let wolf = attach(&doc, &pup, json!({"id": "wolf", "n": 1}), "grow", None).unwrap();
        assert_eq!(wolf["n"], 3);
        assert_eq!(wolf["exhausted"], true);
        let read = |icon: &str| marks(&doc, &wolf, icon);
        assert_eq!((read("bite"), read("bark")), (4, 1));
        let zones = Map::new();
        let parts = arrive(&doc, &zones, wolf, ("front", "ada"), "gone");
        let ids: Vec<String> = parts.iter().map(card_id).collect();
        assert_eq!(ids, ["wolf", "pup"]);
        assert!(parts.iter().all(|card| card["with"].is_null()));
    }

    #[test]
    fn a_card_that_comes_back_is_another_one() {
        let doc = doc();
        let mut zones = Map::new();
        let enter = |zones: &Map<String, Value>, card: Value| {
            arrive(&doc, zones, card, ("hand", "ada"), "front").remove(0)
        };
        let first = enter(&zones, json!("wolf"));
        assert_eq!(first, json!({"id": "wolf", "owner": "ada", "n": 1}));
        let back = arrive(&doc, &zones, first.clone(), ("front", "bo"), "hand").remove(0);
        assert_eq!(owner(&back), Some("ada"));
        let back = home(back, "ada");
        let again = enter(&zones, back);
        let picked = json!({"lay": first});
        assert!(!same(&picked, &again) && same(&picked, &picked["lay"]));
        zones.insert("ada/front".into(), json!([again]));
        assert_eq!(enter(&zones, json!("wolf"))["n"], 3);
        let seen = veiled(json!([{"id": "wolf", "n": 3}]));
        assert_eq!(seen, json!(["wolf"]));
    }
}
