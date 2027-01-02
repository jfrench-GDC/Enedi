//! Lists of cards that players build, and what such a list must and must not hold.
//!
//! A book names its lists in `lists`. Each has parts, which are piles every player
//! has, with the fewest and the most cards in each. It limits how many copies of a
//! card a whole list holds, which cards are allowed, and how many cards with a mark
//! or how many points there can be. Two printings of one card count together when one
//! names the other in `of`: a name on a card is only a name.
//! Players fill the parts with ordinary steps. A `register` step checks a list,
//! refuses it with every reason, or keeps a copy of it in the pile the list names.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::card_layouts::{mark, rows};
use crate::piles::{card_id, card_meta, personal, stored_key, zone_meta};

pub const KEYS: [&str; 13] = [
    "id", "label", "parts", "copies", "limited", "banned", "sets", "reprints", "limits", "lead",
    "sides", "outside", "keep",
];
const PART_KEYS: [&str; 4] = ["pile", "label", "least", "most"];
const LIMIT_KEYS: [&str; 6] = ["mark", "label", "least", "most", "points", "pile"];
const OUTSIDE_KEYS: [&str; 2] = ["mark", "most"];

/// One thing that is wrong with a list a player built.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    /// The pile it is about, when it is about one.
    pub pile: Option<String>,
    /// The card it is about, when it is about one.
    pub card: Option<String>,
    /// The rule that says so, as a field of the list.
    pub rule: String,
    pub text: String,
}

/// The card that a printing is a printing of.
fn kind<'a>(doc: &'a Value, card: &'a str) -> &'a str {
    let of = card_meta(doc, card).and_then(|row| row["of"].as_str());
    of.filter(|of| !of.is_empty()).unwrap_or(card)
}

fn name(doc: &Value, card: &str) -> String {
    let label = card_meta(doc, card).and_then(|row| row["label"].as_str());
    label.unwrap_or(card).to_string()
}

fn cards(count: i64) -> String {
    match count {
        1 => "1 card".into(),
        count => format!("{count} cards"),
    }
}

/// The list as it lies in a player's piles: each part with its cards.
pub type Built = Vec<(String, Vec<String>)>;

pub fn built(doc: &Value, zones: &Map<String, Value>, row: &Value, seat: &str) -> Built {
    let parts = rows(row, "parts").filter_map(|part| part["pile"].as_str());
    parts
        .map(|pile| {
            let held = zones.get(&stored_key(doc, zones, pile, seat));
            let held = held.and_then(Value::as_array).into_iter().flatten();
            (pile.to_string(), held.map(card_id).collect())
        })
        .collect()
}

/// Everything that is wrong with a list, in the order its rules are written.
pub fn issues(doc: &Value, row: &Value, list: &Built) -> Vec<Issue> {
    let mut out = vec![];
    for part in rows(row, "parts") {
        let pile = part["pile"].as_str().unwrap_or("");
        let held = list.iter().find(|(id, _)| id == pile);
        let count = held.map_or(0, |(_, cards)| cards.len() as i64);
        let label = part["label"].as_str().unwrap_or(pile);
        if let Some(text) = off(part, count, label, cards) {
            out.push(Issue {
                pile: Some(pile.into()),
                card: None,
                rule: "parts".into(),
                text,
            });
        }
    }
    let mut counted: BTreeMap<&str, (i64, &str)> = BTreeMap::new();
    for card in list.iter().flat_map(|(_, cards)| cards) {
        counted.entry(kind(doc, card)).or_insert((0, card)).0 += 1;
    }
    let mut issue = |card: &str, rule: &str, text: String| {
        out.push(Issue {
            pile: None,
            card: Some(card.into()),
            rule: rule.into(),
            text,
        });
    };
    for (of, (count, card)) in &counted {
        let called = name(doc, card);
        if rows(row, "banned").any(|id| id == of) {
            issue(card, "banned", format!("{called} is not allowed"));
            continue;
        }
        if !in_sets(doc, row, of, card) {
            let text = format!("{called} is from a set that is not allowed");
            issue(card, "sets", text);
        }
        let own = row["limited"][*of].as_i64();
        if let Some(most) = own.or(row["copies"].as_i64()).filter(|most| count > most) {
            let rule = if own.is_some() { "limited" } else { "copies" };
            let text = format!("{count} copies of {called}, and {most} can be used");
            issue(card, rule, text);
        }
        let needs = card_meta(doc, card)
            .into_iter()
            .flat_map(|row| rows(row, "needs"));
        for need in needs.filter_map(Value::as_str) {
            if !counted.contains_key(kind(doc, need)) {
                let text = format!("{called} needs {} in the list", name(doc, need));
                issue(card, "needs", text);
            }
        }
    }
    out.extend(limits(doc, row, list));
    out.extend(sides(doc, row, list));
    out
}

/// Whether a card belongs to an allowed set, itself or as an older printing of one.
fn in_sets(doc: &Value, row: &Value, of: &str, card: &str) -> bool {
    let sets: Vec<&str> = rows(row, "sets").filter_map(Value::as_str).collect();
    let within = |card: &str| sets.iter().any(|set| mark(doc, card, set) > 0);
    if sets.is_empty() || within(card) {
        return true;
    }
    let printings = || rows(doc, "cards").filter_map(|row| row["id"].as_str());
    row["reprints"] == true && printings().any(|id| kind(doc, id) == of && within(id))
}

/// Say how a count misses its least or its most.
fn off(row: &Value, count: i64, label: &str, say: impl Fn(i64) -> String) -> Option<String> {
    let least = row["least"].as_i64().filter(|least| count < *least);
    let most = row["most"].as_i64().filter(|most| count > *most);
    match (least, most) {
        (Some(least), _) => Some(format!("{label} has {} and needs {least}", say(count))),
        (_, Some(most)) => Some(format!("{label} has {} and takes {most}", say(count))),
        _ => None,
    }
}

fn limits(doc: &Value, row: &Value, list: &Built) -> Vec<Issue> {
    rows(row, "limits")
        .filter_map(|limit| {
            let id = limit["mark"].as_str().unwrap_or("");
            let within = list
                .iter()
                .filter(|(pile, _)| limit["pile"].is_null() || limit["pile"] == **pile);
            let marks = within
                .flat_map(|(_, cards)| cards)
                .map(|card| mark(doc, card, id));
            let count: i64 = match limit["points"] == true {
                true => marks.fold(0, i64::saturating_add),
                false => marks.filter(|count| *count > 0).count() as i64,
            };
            let label = limit["label"].as_str().unwrap_or(id);
            let text = off(limit, count, label, |count| count.to_string())?;
            Some(Issue {
                pile: limit["pile"].as_str().map(str::to_string),
                card: None,
                rule: "limits".into(),
                text,
            })
        })
        .collect()
}

/// Cards of a side that the card leading the list is not on. They are refused, or
/// they use up a budget.
fn sides(doc: &Value, row: &Value, list: &Built) -> Vec<Issue> {
    let Some(lead) = row["lead"].as_str() else {
        return vec![];
    };
    let all = || list.iter().flat_map(|(_, cards)| cards);
    let sides: Vec<&str> = rows(row, "sides").filter_map(Value::as_str).collect();
    let on = |card: &String| -> Vec<&str> {
        let marks = sides.iter().filter(|side| mark(doc, card, side) > 0);
        marks.copied().collect()
    };
    let leads: Vec<&String> = all().filter(|card| mark(doc, card, lead) > 0).collect();
    let own: BTreeSet<&str> = leads.iter().flat_map(|card| on(card)).collect();
    let strange: Vec<&String> = all()
        .filter(|card| {
            let sides = on(card);
            !sides.is_empty() && !sides.iter().any(|side| own.contains(side))
        })
        .collect();
    let issue = |card: Option<&String>, text: String| Issue {
        pile: None,
        card: card.cloned(),
        rule: "sides".into(),
        text,
    };
    if leads.is_empty() {
        return vec![issue(None, "Choose the card that leads this list".into())];
    }
    let Some(cost) = row["outside"]["mark"].as_str() else {
        let mut told = BTreeSet::new();
        let apart = strange.into_iter().filter(|card| told.insert(*card));
        return apart
            .map(|card| {
                let text = format!("{} is of another side than the lead", name(doc, card));
                issue(Some(card), text)
            })
            .collect();
    };
    let spent = strange.iter().map(|card| mark(doc, card, cost));
    let spent = spent.fold(0i64, i64::saturating_add);
    let most = row["outside"]["most"].as_i64().unwrap_or(0);
    match spent > most {
        true => vec![issue(
            None,
            format!("Cards of other sides use {spent} points of {most}"),
        )],
        false => vec![],
    }
}

/// A list as it was registered: its cards, each with the part it belongs to.
pub fn kept(list: &Built) -> Vec<Value> {
    let cards = list
        .iter()
        .flat_map(|(pile, cards)| cards.iter().map(move |id| json!({"id": id, "part": pile})));
    cards.collect()
}

/// Tell the player who is building a list what is still wrong with it, on its first
/// part. `view` holds what that player may see.
pub fn show(view: &Value, doc: &Value, pile: &mut Value, seat: &str) {
    let first = |row: &&Value| row["parts"][0]["pile"] == pile["id"];
    let Some(row) = rows(view, "lists").find(first) else {
        return;
    };
    let Some(zones) = view["zones"].as_object() else {
        return;
    };
    let mut doc = doc.clone();
    doc["zones"] = view["zone_meta"].clone();
    let keep = row["keep"].as_str().unwrap_or("");
    let kept = zones.get(&stored_key(&doc, zones, keep, seat));
    let list = built(&doc, zones, row, seat);
    if !list.iter().all(|(_, cards)| cards.is_empty()) && kept == Some(&json!(self::kept(&list))) {
        pile["says"] = json!("This list is registered");
        return;
    }
    let found = issues(&doc, row, &list);
    let says: Vec<String> = found.into_iter().map(|issue| issue.text).collect();
    pile["says"] = match says.is_empty() {
        true => json!("This list can be used"),
        false => json!(says.join(" · ")),
    };
}

type Faults = Vec<(String, String)>;

/// What is wrong with the lists an author wrote, and with the steps that check them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    if !document["lists"].is_null() && !document["lists"].is_array() {
        out.push(("lists".into(), "name the lists players build".into()));
    }
    let known: BTreeSet<&str> = rows(document, "cards")
        .filter_map(|row| row["id"].as_str())
        .collect();
    for (index, row) in rows(document, "cards").enumerate() {
        let mut fault = |key: &str, text: &str| {
            out.push((format!("cards.{index}.{key}"), text.to_string()));
        };
        if !row["of"].is_null() {
            let of = row["of"].as_str().unwrap_or("");
            let first = card_meta(document, of).is_some_and(|card| card["of"].is_null());
            if !first || row["id"] == of {
                fault("of", "choose the card that this is another printing of");
            }
        }
        let listed = row["needs"].is_null() || row["needs"].is_array();
        let needs = || rows(row, "needs");
        if !listed || !needs().all(|id| id.as_str().is_some_and(|id| known.contains(id))) {
            fault("needs", "choose cards this book has");
        }
    }
    let mut ids = BTreeSet::new();
    for (index, row) in rows(document, "lists").enumerate() {
        let at = format!("lists.{index}");
        let id = row["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !ids.insert(id.to_string()) {
            out.push((
                format!("{at}.id"),
                "each list needs an id of its own".into(),
            ));
        }
        list_faults(document, row, &at, &known, &mut out);
    }
    for row in rows(document, "procedures") {
        let at = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        step_faults(&ids, &row["steps"], &at, &mut out);
    }
    out
}

fn list_faults(document: &Value, row: &Value, at: &str, known: &BTreeSet<&str>, out: &mut Faults) {
    let mut fault = |field: &str, text: &str| out.push((format!("{at}.{field}"), text.into()));
    let mut fields = |node: &Value, at: &str, keys: &[&str]| {
        for key in node.as_object().into_iter().flatten().map(|(key, _)| key) {
            if !keys.contains(&key.as_str()) {
                fault(&format!("{at}{key}"), "there is no such field here");
            }
        }
    };
    fields(row, "", &KEYS);
    for (list, keys) in [("parts", &PART_KEYS[..]), ("limits", &LIMIT_KEYS[..])] {
        for (n, node) in rows(row, list).enumerate() {
            fields(node, &format!("{list}.{n}."), keys);
        }
    }
    fields(&row["outside"], "outside.", &OUTSIDE_KEYS);

    let marked = |name: &Value| {
        let name = name.as_str().unwrap_or("");
        rows(document, "cards").any(|card| card["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    let own = |zone: &Value| zone_meta(document, zone.as_str().unwrap_or("")).is_some_and(personal);
    let whole = |node: &Value| node.is_null() || node.as_i64().is_some_and(|count| count >= 0);
    let range = |node: &Value| {
        let most = node["most"].as_i64().unwrap_or(i64::MAX);
        whole(&node["least"]) && whole(&node["most"]) && node["least"].as_i64().unwrap_or(0) <= most
    };
    let mut used = BTreeSet::new();
    if rows(row, "parts").next().is_none() {
        fault("parts", "choose the piles this list is made of");
    }
    for (n, part) in rows(row, "parts").enumerate() {
        if !own(&part["pile"]) || !used.insert(part["pile"].to_string()) {
            fault(
                &format!("parts.{n}.pile"),
                "choose a pile that each player has, once",
            );
        }
        if !range(part) {
            fault(&format!("parts.{n}.least"), "give whole numbers that fit");
        }
    }
    for (n, limit) in rows(row, "limits").enumerate() {
        if !marked(&limit["mark"]) {
            fault(&format!("limits.{n}.mark"), "choose a mark the cards have");
        }
        if !range(limit) || (limit["least"].is_null() && limit["most"].is_null()) {
            fault(&format!("limits.{n}.most"), "give whole numbers that fit");
        }
        if !limit["pile"].is_null() && !used.contains(&limit["pile"].to_string()) {
            fault(&format!("limits.{n}.pile"), "choose a part of this list");
        }
    }
    if row["copies"].as_i64().is_none_or(|most| most < 1) && !row["copies"].is_null() {
        fault("copies", "give a whole number of at least 1");
    }
    // A limit is on a card, and holds for all of its printings.
    let first = |id: &str| known.contains(id) && kind(document, id) == id;
    let banned = || rows(row, "banned");
    if !banned().all(|id| id.as_str().is_some_and(first)) {
        fault("banned", "choose cards, not other printings of them");
    }
    let limited = row["limited"].as_object().into_iter().flatten();
    for (id, most) in limited {
        if !first(id) || most.as_i64().is_none_or(|most| most < 0) {
            fault(
                &format!("limited.{id}"),
                "choose a card and how many copies can be used",
            );
        }
    }
    for key in ["sets", "sides"] {
        if !rows(row, key).all(marked) {
            fault(key, "choose marks the cards have");
        }
    }
    if !row["lead"].is_null() {
        if !marked(&row["lead"]) {
            fault("lead", "choose the mark of the card that leads a list");
        }
        if rows(row, "sides").next().is_none() {
            fault("sides", "choose the marks that are sides");
        }
    }
    let outside = &row["outside"];
    if !outside.is_null() && (!marked(&outside["mark"]) || !whole(&outside["most"])) {
        fault("outside", "choose what a card of another side costs");
    }
    let hidden = |zone: &Value| {
        let zone = zone_meta(document, zone.as_str().unwrap_or(""));
        zone.is_some_and(|zone| zone["visibility"] == "owner")
    };
    let keep = &row["keep"];
    if !keep.is_null() && (!own(keep) || !hidden(keep) || used.contains(&keep.to_string())) {
        fault(
            "keep",
            "choose another pile that each player has and nobody else sees",
        );
    }
}

fn step_faults(lists: &BTreeSet<String>, steps: &Value, path: &str, out: &mut Faults) {
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        let known = step["of"].as_str().is_some_and(|id| lists.contains(id));
        if step["op"] == "register" && !known {
            out.push((
                format!("{at}.of"),
                "choose a list from the Lists page".into(),
            ));
        }
        for key in ["steps", "then", "else"] {
            step_faults(lists, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str, icons: Value, more: Value) -> Value {
        let mut row = json!({"id": id, "label": id, "icons": icons});
        for (key, value) in more.as_object().into_iter().flatten() {
            row[key] = value.clone();
        }
        row
    }

    fn doc(list: Value) -> Value {
        let mut row = json!({"id": "deck", "keep": "kept", "parts": [
            {"pile": "main", "label": "Main deck", "least": 2, "most": 4},
            {"pile": "side", "label": "Reserves", "most": 2}]});
        for (key, value) in list.as_object().into_iter().flatten() {
            row[key] = value.clone();
        }
        let zone = |id: &str| json!({"id": id, "owner": "personal", "visibility": "owner"});
        json!({"lists": [row], "zones": [zone("main"), zone("side"), zone("kept")], "cards": [
            card("fox", json!({"first": 1, "wood": 1, "price": 2}), json!({})),
            card("fox-again", json!({"second": 1, "wood": 1, "price": 2}),
                json!({"of": "fox", "label": "fox"})),
            card("fox-two", json!({"second": 1, "price": 3}), json!({"label": "fox"})),
            card("crow", json!({"first": 1, "sky": 1, "price": 4}), json!({"needs": ["nest"]})),
            card("nest", json!({"second": 1, "sky": 1}), json!({})),
            card("elder", json!({"second": 1, "wood": 1, "chief": 1}), json!({})),
        ]})
    }

    fn said(doc: &Value, main: &[&str], side: &[&str]) -> Vec<String> {
        let cards = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
        let list = vec![("main".into(), cards(main)), ("side".into(), cards(side))];
        let found = issues(doc, &doc["lists"][0], &list).into_iter();
        found
            .map(|issue| format!("{}: {}", issue.rule, issue.text))
            .collect()
    }

    #[test]
    fn two_printings_count_together_and_a_shared_name_does_not() {
        let doc = doc(json!({"copies": 2}));
        assert_eq!(faults(&doc), vec![]);
        assert!(said(&doc, &["fox", "fox-again"], &["fox-two", "fox-two"]).is_empty());
        assert_eq!(
            said(&doc, &["fox", "fox-again"], &["fox"]),
            ["copies: 3 copies of fox, and 2 can be used"]
        );
        let doc = super::tests::doc(json!({"copies": 2, "limited": {"fox": 1}}));
        assert_eq!(
            said(&doc, &["fox", "fox-again"], &[]),
            ["limited: 2 copies of fox, and 1 can be used"]
        );
    }

    #[test]
    fn a_reprint_keeps_an_older_card_allowed_until_it_is_banned() {
        let strict = doc(json!({"sets": ["second"]}));
        let old = ["sets: fox is from a set that is not allowed"];
        assert_eq!(said(&strict, &["fox", "nest"], &[]), old);
        let kind = doc(json!({"sets": ["second"], "reprints": true}));
        assert!(said(&kind, &["fox", "nest"], &[]).is_empty());
        let banned = doc(json!({"sets": ["second"], "reprints": true, "banned": ["fox"]}));
        let gone = ["banned: fox is not allowed"];
        assert_eq!(said(&banned, &["fox-again", "nest"], &[]), gone);
    }

    #[test]
    fn sizes_companions_and_points_are_checked() {
        let doc = doc(
            json!({"limits": [{"mark": "price", "label": "Price", "points": true,
            "most": 7}, {"mark": "chief", "label": "Chiefs", "least": 1}]}),
        );
        assert_eq!(
            said(&doc, &["crow"], &["fox", "fox", "elder"]),
            [
                "parts: Main deck has 1 card and needs 2",
                "parts: Reserves has 3 cards and takes 2",
                "needs: crow needs nest in the list",
                "limits: Price has 8 and takes 7"
            ]
        );
    }

    #[test]
    fn cards_of_another_side_are_refused_or_paid_for() {
        let side = json!({"lead": "chief", "sides": ["wood", "sky"]});
        let doc = doc(side.clone());
        assert!(said(&doc, &["elder", "fox", "fox-two"], &[]).is_empty());
        assert_eq!(
            said(&doc, &["elder", "nest", "nest"], &[]),
            ["sides: nest is of another side than the lead"]
        );
        assert_eq!(
            said(&doc, &["fox", "fox"], &[]),
            ["sides: Choose the card that leads this list"]
        );
        let mut paid = side;
        paid["outside"] = json!({"mark": "price", "most": 5});
        let doc = super::tests::doc(paid);
        assert!(said(&doc, &["elder", "crow", "nest"], &[]).is_empty());
        assert_eq!(
            said(&doc, &["elder", "crow", "nest", "crow"], &[]),
            ["sides: Cards of other sides use 8 points of 5"]
        );
    }
}
