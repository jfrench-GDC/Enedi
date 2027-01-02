//! Cards that lie in columns and move between them, as in games of patience.
//!
//! A book lists its kinds of pile in `columns`. Each row names the piles of one kind
//! and says what may be put on them, what may be lifted off them and what happens
//! after a move. The last card of a pile is the one on top. Ranks, suits and colours
//! are marks an author puts on cards (`icons`).
//! A `shift` step moves one card with every card on top of it. The answers
//! `lift.any` and `onto.<card>` offer the cards that can go somewhere and the piles
//! one of them can go to, so nobody is offered a move the rules refuse.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::card_layouts::{mark, rows, shapes, SUIT};
use crate::piles::{card_id, stored_key, zone_meta};

pub const KEYS: [&str; 17] = [
    "id", "label", "piles", "rank", "up", "suits", "suit", "first", "lift", "together", "most",
    "closed", "fixed", "spare", "uncover", "whole", "to",
];
/// How much of a pile can be lifted: its top card, cards that follow each other, or
/// any card with what lies on it.
pub const LIFT: [&str; 3] = ["one", "run", "any"];

/// Whether a card lies face down.
pub fn down(card: &Value) -> bool {
    card["down"] == true
}

/// A card laid face down. What else play wrote on it stays.
pub fn turn_down(mut card: Value) -> Value {
    if !card.is_object() {
        card = json!({"id": card_id(&card)});
    }
    card["down"] = json!(true);
    card
}

/// Turn a card up that lay face down. A card that lay open stays as it is.
pub fn turn_up(card: &mut Value) {
    let Some(row) = card.as_object_mut() else {
        return;
    };
    if row.remove("down").is_some() && row.len() == 1 {
        *card = json!(card_id(card));
    }
}

/// A pile as somebody sees it who may not look under its cards. A card that lies face
/// down keeps its place and nothing else.
pub fn veiled(cards: &Value) -> Value {
    let Some(rows) = cards.as_array().filter(|rows| rows.iter().any(down)) else {
        return cards.clone();
    };
    let seen = rows.iter().map(|card| match down(card) {
        true => json!({"down": true}),
        false => card.clone(),
    });
    seen.collect()
}

/// A move the rules allow.
#[derive(Debug, PartialEq)]
pub struct Move {
    pub from: String,
    /// How many cards stay where they are.
    pub stays: usize,
    /// The piles they can go to.
    pub onto: Vec<String>,
}

/// The columns of a book with what lies in them now.
pub struct Columns<'a> {
    doc: &'a Value,
    zones: &'a Map<String, Value>,
    actor: &'a str,
}

impl<'a> Columns<'a> {
    pub fn new(doc: &'a Value, zones: &'a Map<String, Value>, actor: &'a str) -> Self {
        Columns { doc, zones, actor }
    }

    fn pile(&self, id: &str) -> &'a [Value] {
        let held = self
            .zones
            .get(&stored_key(self.doc, self.zones, id, self.actor));
        held.and_then(Value::as_array).map_or(&[], Vec::as_slice)
    }

    /// Each pile of every row, with its row.
    fn piles(&self) -> impl Iterator<Item = (&'a Value, &'a str)> {
        rows(self.doc, "columns").flat_map(|row| {
            let piles = rows(row, "piles").filter_map(Value::as_str);
            piles.map(move |pile| (row, pile))
        })
    }

    pub fn row_of(&self, pile: &str) -> Option<&'a Value> {
        self.piles().find(|(_, id)| *id == pile).map(|(row, _)| row)
    }

    fn suit(&self, row: &'a Value, card: &str) -> Option<&'a str> {
        let mut suits = rows(row, "suits").filter_map(Value::as_str);
        suits.find(|suit| mark(self.doc, card, suit) > 0)
    }

    fn suits_fit(&self, row: &'a Value, rule: &Value, one: &str, two: &str) -> bool {
        let Some(rule) = rule.as_str() else {
            return true;
        };
        match (self.suit(row, one), self.suit(row, two)) {
            (Some(one), Some(two)) => (one == two) == (rule == "one"),
            _ => false,
        }
    }

    /// Whether a card can lie on another in a pile of this kind.
    fn follows(&self, row: &'a Value, under: &str, card: &str) -> bool {
        let Some(rank) = row["rank"].as_str() else {
            return true;
        };
        let step = if row["up"] == true { 1 } else { -1 };
        let next = mark(self.doc, under, rank).checked_add(step);
        next == Some(mark(self.doc, card, rank)) && self.suits_fit(row, &row["suit"], under, card)
    }

    /// Whether these cards can be lifted off a pile of this kind together.
    fn lifts(&self, row: &'a Value, cards: &[Value]) -> bool {
        if row["fixed"] == true || cards.is_empty() || cards.iter().any(down) {
            return false;
        }
        match row["lift"].as_str() {
            Some("any") => true,
            Some("run") => cards.windows(2).all(|pair| {
                let (under, card) = (card_id(&pair[0]), card_id(&pair[1]));
                self.follows(row, &under, &card)
                    && self.suits_fit(row, &row["together"], &under, &card)
            }),
            _ => cards.len() == 1,
        }
    }

    /// The most cards that can go to a pile when each has to be moved by itself. A
    /// place where one can wait adds one, and an empty column doubles them.
    fn room(&self, row: &'a Value, to: &str) -> usize {
        let free = |pile: &str| self.pile(pile).is_empty();
        let spare = || rows(row, "spare").filter_map(Value::as_str);
        if spare().next().is_none() {
            return usize::MAX;
        }
        let waits = spare().filter(|pile| free(pile)).count();
        let columns = rows(row, "piles").filter_map(Value::as_str);
        let empty = columns.filter(|pile| *pile != to && free(pile)).count();
        let doubled = 1usize.checked_shl(u32::try_from(empty).unwrap_or(u32::MAX));
        (waits + 1).saturating_mul(doubled.unwrap_or(usize::MAX))
    }

    fn takes(&self, row: &'a Value, pile: &str, cards: &[Value]) -> bool {
        let held = self.pile(pile);
        let first = card_id(&cards[0]);
        let most = row["most"].as_u64().unwrap_or(u64::MAX);
        if row["closed"] == true || (held.len() + cards.len()) as u64 > most {
            return false;
        }
        match held.last() {
            Some(top) if down(top) => false,
            Some(top) => self.follows(row, &card_id(top), &first),
            None => row["first"]
                .as_i64()
                .is_none_or(|rank| mark(self.doc, &first, text(&row["rank"])) == rank),
        }
    }

    /// Whether what is lifted stays in order where it lands.
    fn lands(&self, row: &'a Value, cards: &[Value]) -> bool {
        let mut pairs = cards.windows(2);
        pairs.all(|pair| self.follows(row, &card_id(&pair[0]), &card_id(&pair[1])))
    }

    /// Where a card can go, with every card that lies on it.
    pub fn moves(&self, card: &str) -> Option<Move> {
        let (row, from, stays) = self.piles().find_map(|(row, pile)| {
            let held = self.pile(pile).iter();
            let at = held
                .clone()
                .position(|held| !down(held) && card_id(held) == card);
            at.map(|at| (row, pile, at))
        })?;
        let cards = &self.pile(from)[stays..];
        let onto = match self.lifts(row, cards) {
            true => self
                .piles()
                .filter(|(to_row, to)| {
                    *to != from
                        && self.takes(to_row, to, cards)
                        && self.lands(to_row, cards)
                        && cards.len() <= self.room(row, to)
                })
                .map(|(_, to)| to.to_string())
                .collect(),
            false => vec![],
        };
        Some(Move {
            from: from.into(),
            stays,
            onto,
        })
    }

    /// Every card that can go somewhere now.
    pub fn open(&self) -> Vec<String> {
        let cards = self.piles().flat_map(|(_, pile)| self.pile(pile));
        cards
            .filter(|card| !down(card))
            .map(card_id)
            .filter(|card| self.moves(card).is_some_and(|found| !found.onto.is_empty()))
            .collect()
    }

    /// The cards on top of a pile that make the whole shape its row clears away.
    pub fn whole(&self, pile: &str) -> Option<usize> {
        let row = self.row_of(pile)?;
        let allowed = json!([row["whole"]]);
        let shape = rows(self.doc, "groups").find(|shape| shape["id"] == row["whole"])?;
        let count = usize::try_from(shape["least"].as_i64()?).ok()?;
        let held = self.pile(pile);
        let stays = held.len().checked_sub(count.max(1))?;
        let cards = &held[stays..];
        let ids: Vec<String> = cards.iter().map(card_id).collect();
        let found = !cards.iter().any(down)
            && self.lands(row, cards)
            && !shapes(self.doc, &allowed, &ids).is_empty();
        found.then_some(stays)
    }
}

fn text(node: &Value) -> &str {
    node.as_str().unwrap_or("")
}

/// Whether an answer stands for each card that can move, or each pile one can go to.
pub fn each(table: &Value) -> bool {
    let id = text(table);
    id == "lift.any" || id.starts_with("onto.")
}

/// Whether anything can move, as a player's own screen knows it.
pub fn may_move(view: &Value, seat: &str) -> bool {
    let doc = json!({"cards": view["cards"], "columns": view["columns"],
        "groups": view["groups"], "zones": view["zone_meta"]});
    let zones = view["zones"].as_object();
    zones.is_some_and(|zones| !Columns::new(&doc, zones, seat).open().is_empty())
}

type Faults = Vec<(String, &'static str)>;

/// What is wrong with the columns an author wrote, and with the steps that use them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    if !document["columns"].is_null() && !document["columns"].is_array() {
        out.push(("columns".into(), "list the columns cards lie in"));
    }
    let (mut ids, mut taken) = (BTreeSet::new(), BTreeSet::new());
    for (index, row) in rows(document, "columns").enumerate() {
        let at = format!("columns.{index}");
        let id = text(&row["id"]).trim();
        if id.is_empty() || !ids.insert(id) {
            out.push((format!("{at}.id"), "each of these needs an id of its own"));
        }
        if rows(row, "piles").any(|pile| !taken.insert(text(pile))) {
            out.push((format!("{at}.piles"), "a pile can be of one kind only"));
        }
        row_faults(document, row, &at, &mut out);
    }
    let listed = ids.iter().next().is_some();
    for row in rows(document, "procedures") {
        let at = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        step_faults(listed, &row["steps"], &at, &mut out);
    }
    out
}

fn row_faults(document: &Value, row: &Value, at: &str, out: &mut Faults) {
    let mut fault = |field: &str, text: &'static str| out.push((format!("{at}.{field}"), text));
    for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
        if !KEYS.contains(&key.as_str()) {
            fault(key, "there is no such field here");
        }
    }
    let known = |pile: &Value| zone_meta(document, text(pile));
    // What lies in a pile nobody sees would show in which moves are offered.
    let seen = |pile: &Value| known(pile).is_some_and(|zone| zone["visibility"] != "gm");
    let mut piles = rows(row, "piles").peekable();
    if piles.peek().is_none() || !piles.all(seen) {
        fault("piles", "choose piles whose players can see them");
    }
    if !rows(row, "spare").all(seen) {
        fault("spare", "choose piles whose players can see them");
    }
    let marked = |name: &Value| {
        let name = text(name);
        rows(document, "cards").any(|card| card["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    if !row["rank"].is_null() && !marked(&row["rank"]) {
        fault("rank", "choose the mark on the cards that ranks them");
    }
    for key in ["suit", "together"] {
        let rule = &row[key];
        if rule.is_null() {
            continue;
        }
        if !SUIT.contains(&text(rule)) {
            fault(key, "choose how the suits have to match");
        }
        if rows(row, "suits").next().is_none() || !rows(row, "suits").all(marked) {
            fault("suits", "choose the marks on the cards that are suits");
        }
    }
    if !row["first"].is_null() && (row["first"].as_i64().is_none() || row["rank"].is_null()) {
        fault("first", "give the number an empty pile starts with");
    }
    if !row["most"].is_null() && row["most"].as_i64().is_none_or(|most| most < 1) {
        fault("most", "give a whole number of at least 1");
    }
    if !row["lift"].is_null() && !LIFT.contains(&text(&row["lift"])) {
        fault("lift", "choose how many cards can be lifted");
    }
    for key in ["up", "closed", "fixed", "uncover"] {
        if !row[key].is_null() && !row[key].is_boolean() {
            fault(key, "this is on or off");
        }
    }
    if row["whole"].is_null() && row["to"].is_null() {
        return;
    }
    if !rows(document, "groups").any(|shape| shape["id"] == row["whole"]) {
        fault("whole", "choose a shape from the Groups page");
    }
    if known(&row["to"]).is_none() || rows(row, "piles").any(|pile| *pile == row["to"]) {
        fault("to", "choose the pile where a whole run goes");
    }
}

fn step_faults(listed: bool, steps: &Value, path: &str, out: &mut Faults) {
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        if step["op"] == "shift" && !listed {
            out.push((at.clone(), "say which piles are columns first"));
        }
        for (n, option) in rows(step, "options").enumerate() {
            let table = &option["each"];
            let gives = if table == "lift.any" {
                "card"
            } else {
                "entity"
            };
            if each(table) && (!listed || step["type"] != gives) {
                out.push((
                    format!("{at}.options.{n}.each"),
                    "these answers need columns, and give a card to move or a pile to move it to",
                ));
            }
        }
        for key in ["steps", "then", "else"] {
            step_faults(listed, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cards of four suits in two colours, numbered one to five.
    fn doc(rows: Value) -> Value {
        let suits = [
            ("rose", "red"),
            ("leaf", "black"),
            ("sun", "red"),
            ("crow", "black"),
        ];
        let cards: Vec<Value> = (suits.iter())
            .flat_map(|(suit, colour)| {
                (1..=5).map(move |rank| {
                    json!({"id": format!("{suit}{rank}"),
                        "icons": {*suit: 1, *colour: 1, "rank": rank}})
                })
            })
            .collect();
        let zones = ["a", "b", "c", "d", "cell", "done"].map(|id| json!({"id": id}));
        json!({"cards": cards, "zones": zones, "columns": rows, "groups": [
            {"id": "suite", "like": "run", "rank": "rank", "least": 3, "most": 3,
                "suits": ["rose", "leaf", "sun", "crow"], "suit": "one"}]})
    }

    fn column(more: Value) -> Value {
        let mut row = json!({"id": "column", "piles": ["a", "b", "c", "d"], "rank": "rank",
            "suits": ["red", "black"], "suit": "differ", "lift": "run"});
        for (key, value) in more.as_object().into_iter().flatten() {
            row[key] = value.clone();
        }
        row
    }

    fn goes(doc: &Value, zones: &Value, card: &str) -> String {
        let columns = Columns::new(doc, zones.as_object().unwrap(), "");
        columns
            .moves(card)
            .map_or("?".into(), |found| found.onto.join(" "))
    }

    #[test]
    fn a_run_moves_to_a_card_it_follows() {
        let doc = doc(json!([column(json!({"first": 5}))]));
        let zones = json!({"a": [{"id": "sun1", "down": true}, "rose4", "crow3", "sun2"],
            "b": ["leaf5"], "c": ["sun5"], "d": []});
        assert_eq!(goes(&doc, &zones, "rose4"), "b");
        // Three does not go on five, and only a five starts an empty column.
        assert_eq!(goes(&doc, &zones, "crow3"), "");
        assert_eq!(goes(&doc, &zones, "leaf5"), "d");
        // Nobody is told where the card lying face down is.
        assert_eq!(goes(&doc, &zones, "sun1"), "?");
        let broken = json!({"a": ["rose4", "sun2"], "b": ["leaf5"], "c": ["x"], "d": ["x"]});
        assert_eq!(goes(&doc, &broken, "rose4"), "");
    }

    #[test]
    fn a_run_of_one_suit_lifts_where_a_mixed_one_does_not() {
        let suits = json!(["rose", "leaf", "sun", "crow"]);
        let row = column(json!({"suits": suits, "suit": null, "together": "one"}));
        let doc = doc(json!([row]));
        let zones = json!({"a": ["rose4", "rose3"], "b": ["sun4", "rose3"], "c": ["leaf5"],
            "d": ["crow1"]});
        assert_eq!(goes(&doc, &zones, "rose4"), "c");
        assert_eq!(goes(&doc, &zones, "sun4"), "");
    }

    #[test]
    fn spare_places_limit_how_many_cards_move_together() {
        let cell = json!({"id": "cell", "piles": ["cell"], "most": 1});
        let doc = doc(json!([column(json!({"spare": ["cell"]})), cell]));
        let held = json!(["rose4", "crow3", "sun2", "leaf1"]);
        let zones = json!({"a": held, "b": ["leaf5"], "c": [], "d": ["x"], "cell": []});
        // One cell and one empty column carry four cards, but two into that column.
        assert_eq!(goes(&doc, &zones, "rose4"), "b");
        assert_eq!(goes(&doc, &zones, "sun2"), "c");
        assert_eq!(goes(&doc, &zones, "leaf1"), "c cell");
        let full = json!({"a": held, "b": ["leaf5"], "c": [], "d": ["x"], "cell": ["sun1"]});
        assert_eq!(goes(&doc, &full, "rose4"), "");
    }

    #[test]
    fn a_whole_run_is_found_on_top_of_a_column() {
        let row = column(json!({"suit": null, "whole": "suite", "to": "done"}));
        let doc = doc(json!([row]));
        let whole = |cards: Value| {
            let zones = json!({"a": cards});
            Columns::new(&doc, zones.as_object().unwrap(), "").whole("a")
        };
        assert_eq!(whole(json!(["sun5", "rose3", "rose2", "rose1"])), Some(1));
        assert_eq!(whole(json!(["rose3", "sun2", "rose1"])), None);
        assert_eq!(whole(json!(["rose1", "rose2", "rose3"])), None);
        assert_eq!(whole(json!(["rose2", "rose1"])), None);
    }

    #[test]
    fn faults_name_what_an_author_has_to_choose() {
        let good = doc(json!([column(json!({}))]));
        assert_eq!(faults(&good), vec![]);
        let bad = doc(json!([column(
            json!({"rank": "size", "lift": "two", "whole": "x",
            "piles": ["a", "a", "nowhere"]})
        )]));
        let found: Vec<String> = faults(&bad).into_iter().map(|(at, _)| at).collect();
        for field in ["rank", "lift", "whole", "to", "piles"] {
            assert!(
                found.contains(&format!("columns.0.{field}")),
                "{field}: {found:?}"
            );
        }
    }

    #[test]
    fn turning_a_card_keeps_what_play_wrote_on_it() {
        let host = json!({"id": "tree", "owner": "ada", "with": ["pair"]});
        let mut card = turn_down(host.clone());
        assert!(down(&card) && card["with"] == host["with"]);
        turn_up(&mut card);
        assert_eq!(card, host);
        turn_up(&mut card);
        assert_eq!(card, host, "a card that lay open stays as it is");
        let mut plain = turn_down(json!("sun"));
        turn_up(&mut plain);
        assert_eq!(plain, "sun");
    }
}
