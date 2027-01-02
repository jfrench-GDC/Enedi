//! Tricks: each player adds a card, and the best one takes them all.
//!
//! A book lists its tricks in `tricks`. Each names the pile players play from, the
//! pile on the table, the marks that are suits and the mark that ranks a card. It
//! also says what a player must follow with and which suit is trump. Suits and
//! ranks are marks an author puts on cards (`icons`), never a card's name.
//! A `trick` step plays one card. A card on the table keeps who played it in `by`,
//! so a trick needs no other state and goes on after a restart.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use crate::card_layouts::{mark, rows};
use crate::piles::{card_id, card_meta, personal, zone_meta};

/// What a book lists about playing cards, as each player's screen needs it.
pub const LISTS: [&str; 8] = [
    "tricks", "groups", "climbs", "layouts", "columns", "lists", "in_play", "offers",
];
/// The fields of one trick.
pub const TRICK_KEYS: [&str; 10] = [
    "id", "label", "hand", "table", "taken", "suits", "rank", "low", "follow", "trump",
];
/// What a player has to play while they can: the suit that was led, that suit and
/// then a trump, or anything.
pub const FOLLOW: [&str; 3] = ["suit", "trump", "free"];
/// What the winner of a trick is said to have answered, for the steps that read it.
pub const WON: &str = "won";

/// What the author calls a mark.
fn mark_name(doc: &Value, id: &str) -> String {
    doc["presents"]["studio_icons"][id]
        .as_str()
        .map_or_else(|| id.replace(['-', '_'], " "), str::to_string)
}

/// Give a player's screen what the book lists about playing cards.
pub fn carry(document: &Value, view: &mut Value) {
    let sent = crate::card_moves::piles(document);
    if !sent.is_empty() {
        view["card_piles"] = json!(sent);
    }
    for list in LISTS {
        if rows(document, list).next().is_some() {
            view[list] = document[list].clone();
        }
    }
}

/// Whether an answer stands for each card a trick lets a player play.
pub fn each(table: &Value) -> bool {
    table.as_str().is_some_and(|id| id.starts_with("trick."))
}

/// Who put a card on the table.
pub fn played_by(card: &Value) -> Option<&str> {
    card["by"].as_str()
}

/// One trick as it lies on the table.
pub struct Trick<'a> {
    row: &'a Value,
    /// The book, with what its cards say now.
    doc: &'a Value,
    table: Vec<Value>,
    trump: Option<String>,
}

impl<'a> Trick<'a> {
    pub fn find(doc: &'a Value, zones: &Map<String, Value>, id: &str) -> Option<Self> {
        let row = rows(doc, "tricks").find(|row| row["id"] == id)?;
        Some(Self::read(doc, zones, row))
    }

    fn read(doc: &'a Value, zones: &Map<String, Value>, row: &'a Value) -> Self {
        let pile = |zone: &Value| {
            let held = zones.get(zone.as_str().unwrap_or(""));
            held.and_then(Value::as_array).cloned().unwrap_or_default()
        };
        let mut trick = Trick {
            row,
            doc,
            table: pile(&row["table"]),
            trump: row["trump"].as_str().map(str::to_string),
        };
        // A card that lay there before anyone played goes to the winner, no more.
        trick.table.retain(|card| played_by(card).is_some());
        if let Some(card) = pile(&row["trump"]["last_in"]).last() {
            trick.trump = trick.suit(&card_id(card)).map(str::to_string);
        }
        trick
    }

    pub fn hand(&self) -> &'a str {
        self.row["hand"].as_str().unwrap_or("")
    }

    pub fn table(&self) -> &'a str {
        self.row["table"].as_str().unwrap_or("")
    }

    pub fn taken(&self) -> &'a str {
        self.row["taken"].as_str().unwrap_or("")
    }

    /// The first of this trick's suits that a card shows.
    fn suit(&self, card: &str) -> Option<&'a str> {
        rows(self.row, "suits")
            .filter_map(Value::as_str)
            .find(|suit| mark(self.doc, card, suit) > 0)
    }

    fn led(&self) -> Option<&'a str> {
        self.suit(&card_id(self.table.first()?))
    }

    /// The cards of a hand that may be played now.
    pub fn open(&self, hand: &[String]) -> Vec<String> {
        let (led, trump) = (self.led(), self.trump.as_deref());
        let suits = match self.row["follow"].as_str() {
            Some("free") => vec![],
            Some("trump") => vec![led, trump],
            _ => vec![led],
        };
        for suit in suits.into_iter().flatten() {
            let fits = |card: &&String| self.suit(card) == Some(suit);
            if !self.table.is_empty() && hand.iter().any(|card| fits(&card)) {
                return hand.iter().filter(fits).cloned().collect();
            }
        }
        hand.to_vec()
    }

    /// Why this seat may not play this card, if it may not.
    pub fn refuses(&self, seat: &str, hand: &[String], card: &str) -> Option<String> {
        if self.played(seat) {
            return Some("You have already played a card to this trick".into());
        }
        if !hand.iter().any(|held| held == card) {
            return Some("That card is not in your hand".into());
        }
        let open = self.open(hand);
        if open.iter().any(|held| held == card) {
            return None;
        }
        let owed = open.first().and_then(|card| self.suit(card)).unwrap_or("");
        Some(format!("You have to play {}", mark_name(self.doc, owed)))
    }

    pub fn played(&self, seat: &str) -> bool {
        self.table.iter().any(|card| played_by(card) == Some(seat))
    }

    /// Who takes the trick: the highest trump, or else the highest card of the suit
    /// that was led. Of two equal cards the one played first wins.
    pub fn winner(&self) -> Option<&str> {
        let led = self.led();
        let low = self.row["low"] == true;
        let worth = |card: &Value| {
            let id = card_id(card);
            let suit = self.suit(&id);
            let class = match suit {
                Some(suit) if self.trump.as_deref() == Some(suit) => 2,
                Some(_) if suit == led => 1,
                _ => 0,
            };
            let rank = mark(self.doc, &id, self.row["rank"].as_str().unwrap_or(""));
            (class, if low { rank.saturating_neg() } else { rank })
        };
        let mut best: Option<&Value> = None;
        for card in &self.table {
            if best.is_none_or(|held| worth(card) > worth(held)) {
                best = Some(card);
            }
        }
        played_by(best?)
    }

    /// What everyone at the table can see of it, in words.
    fn says(&self) -> String {
        let led = self.led().map(|suit| (suit, "led"));
        let trump = self.trump.as_deref().map(|suit| (suit, "trump"));
        [led, trump]
            .into_iter()
            .flatten()
            .map(|(suit, what)| format!("{} {what}", mark_name(self.doc, suit)))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// Whether a seat has a card to play to this trick, as its own screen knows it.
pub fn may_play(view: &Value, id: &str, seat: &str) -> bool {
    let doc = json!({"cards": view["cards"], "tricks": view["tricks"], "zones": view["zone_meta"]});
    let Some(zones) = view["zones"].as_object() else {
        return false;
    };
    Trick::find(&doc, zones, id).is_some_and(|trick| {
        let hand = zones.get(&crate::piles::stored_key(&doc, zones, trick.hand(), seat));
        let held = hand
            .and_then(Value::as_array)
            .is_some_and(|cards| !cards.is_empty());
        held && !trick.played(seat)
    })
}

/// Whether a book's own card rules lay this pile face down.
fn face_down(book: &Value, zone: &Value) -> bool {
    let piles = book["journeys"]["cards"]["face_down"].as_array();
    !zone.is_null() && piles.is_some_and(|piles| piles.contains(zone))
}

/// Show a pile that tricks use as the players see it: its cards, who played each to
/// the table, and what was led. `pile` is the row a seat reads, with its id.
pub fn show(view: &Value, pile: &mut Value, cards: &Value) {
    let zone = pile["id"].clone();
    let uses = |row: &&Value| {
        let piles = [&row["hand"], &row["table"], &row["taken"]];
        piles.contains(&&zone)
            || row["trump"]["last_in"] == zone
            || rows(row, "piles").any(|id| *id == zone)
            || rows(row, "parts").any(|part| part["pile"] == zone)
            || row["keep"] == zone
            || row["pile"] == zone
    };
    let sent = rows(view, "card_piles").any(|id| *id == zone);
    if !sent && !(LISTS.iter()).any(|list| rows(view, list).any(|row| uses(&row))) {
        return;
    }
    let doc = json!({"cards": view["cards"], "groups": view["groups"], "presents": view["presents"],
            "in_play": view["in_play"]});
    let held = || cards.as_array().into_iter().flatten();
    // A book with card rules of its own says which piles lie face down.
    if view["journeys"]["cards"].is_null() {
        let open = held().map(|card| {
            if crate::card_columns::down(card) {
                return json!({"id": "", "label": "Face down"});
            }
            let id = card_id(card);
            let label = card_meta(&doc, &id).and_then(|row| row["label"].as_str());
            json!({"id": id, "label": label.unwrap_or(&id)})
        });
        pile["cards"] = open.collect();
    }
    let hidden = |id: &Value| view["kind"] != "gm" && face_down(view, id);
    if hidden(&zone) {
        return;
    }
    for (shown, card) in (pile["cards"].as_array_mut().into_iter().flatten()).zip(held()) {
        if let Some(seat) = played_by(card) {
            shown["by"] = json!(crate::turns::name_of(seat, &view["seats"]));
        }
    }
    crate::card_layouts::show(view, &doc, pile, cards);
    crate::card_offers::show(&doc, &view["offers"], pile, cards);
    crate::card_ties::show(&doc, pile, cards);
    crate::card_lists::show(view, &doc, pile, view["actor"].as_str().unwrap_or(""));
    // The trump would tell what a pile lying face down holds.
    let trick =
        rows(view, "tricks").find(|row| row["table"] == zone && !hidden(&row["trump"]["last_in"]));
    if let (Some(row), Some(zones)) = (trick, view["zones"].as_object()) {
        let says = Trick::read(&doc, zones, row).says();
        if !says.is_empty() {
            pile["says"] = json!(says);
        }
    }
}

type Faults = Vec<(String, &'static str)>;

/// What is wrong with the tricks an author wrote, and with the steps that play them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    if !document["tricks"].is_null() && !document["tricks"].is_array() {
        out.push(("tricks".into(), "list the tricks this book plays"));
    }
    let mut ids = BTreeSet::new();
    for (index, row) in rows(document, "tricks").enumerate() {
        let id = row["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !ids.insert(id) {
            out.push((
                format!("tricks.{index}.id"),
                "each trick needs an id of its own",
            ));
        }
        trick_faults(document, row, &format!("tricks.{index}"), &mut out);
    }
    for row in rows(document, "procedures") {
        let id = row["id"].as_str().unwrap_or("?");
        step_faults(
            &ids,
            &row["steps"],
            &format!("procedures.{id}.steps"),
            &mut out,
        );
    }
    out
}

fn trick_faults(document: &Value, row: &Value, at: &str, out: &mut Faults) {
    let mut fault = |field: &str, text: &'static str| out.push((format!("{at}.{field}"), text));
    for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
        if !TRICK_KEYS.contains(&key.as_str()) {
            fault(key, "a trick has no such field");
        }
    }
    let pile = |zone: &Value| zone_meta(document, zone.as_str().unwrap_or(""));
    if !pile(&row["hand"]).is_some_and(personal) {
        fault("hand", "choose the pile each player plays from");
    }
    let open = |zone: &Value| !personal(zone) && crate::piles::visible(zone, "", false);
    if !pile(&row["table"]).is_some_and(open) {
        fault("table", "choose a shared pile that everyone can see");
    }
    if pile(&row["taken"]).is_none() || row["taken"] == row["table"] {
        fault("taken", "choose the pile where a finished trick goes");
    }
    let marked = |name: &Value| {
        let name = name.as_str().unwrap_or("");
        rows(document, "cards").any(|card| card["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    let suits: Vec<&Value> = rows(row, "suits").collect();
    if suits.is_empty() || !suits.iter().all(|name| marked(name)) {
        fault("suits", "choose the marks on the cards that are suits");
    }
    if !marked(&row["rank"]) {
        fault("rank", "choose the mark on the cards that ranks them");
    }
    if !row["low"].is_null() && !row["low"].is_boolean() {
        fault("low", "say whether the lowest card wins");
    }
    let follow = &row["follow"];
    if !follow.is_null() && !follow.as_str().is_some_and(|id| FOLLOW.contains(&id)) {
        fault("follow", "choose what a player has to follow with");
    }
    let secret = face_down(document, &row["table"])
        || (follow == "trump" && face_down(document, &row["trump"]["last_in"]));
    if secret && follow != "free" {
        fault(
            "follow",
            "let players play anything, or what they may play tells them what lies face down",
        );
    }
    let trump = &row["trump"];
    let turned = trump.is_object() && pile(&trump["last_in"]).is_some_and(open);
    if !trump.is_null() && !turned && !suits.contains(&trump) {
        fault(
            "trump",
            "choose one of the suits, or a shared pile whose last card shows it",
        );
    }
}

fn step_faults(tricks: &BTreeSet<&str>, steps: &Value, path: &str, out: &mut Faults) {
    let known = |id: &Value| id.as_str().is_some_and(|id| tricks.contains(id));
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        if step["op"] == "trick" && !known(&step["trick"]) {
            out.push((format!("{at}.trick"), "choose a trick from the Tricks page"));
        }
        for (n, option) in rows(step, "options").enumerate() {
            let trick = option["each"]
                .as_str()
                .and_then(|id| id.strip_prefix("trick."));
            if trick.is_some_and(|id| !known(&json!(id)) || step["type"] != "card") {
                out.push((
                    format!("{at}.options.{n}.each"),
                    "an answer for each card a trick allows names a trick and gives a card",
                ));
            }
        }
        for key in ["steps", "then", "else"] {
            step_faults(tricks, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(more: Value) -> Value {
        let card = |suit: &str, rank: i64| json!({"id": format!("{suit}{rank}"), "icons": {suit: 1, "rank": rank}});
        let cards: Vec<Value> = ["sun", "moon", "star"]
            .iter()
            .flat_map(|suit| (1..=3).map(move |rank| card(suit, rank)))
            .collect();
        let mut row = json!({"id": "t", "hand": "hand", "table": "table", "taken": "won",
            "suits": ["sun", "moon", "star"], "rank": "rank"});
        for (key, value) in more.as_object().into_iter().flatten() {
            row[key] = value.clone();
        }
        json!({"cards": cards, "tricks": [row], "zones": [
            {"id": "hand", "owner": "personal", "visibility": "owner"},
            {"id": "table"}, {"id": "won", "owner": "personal"}, {"id": "turned"}]})
    }

    fn rows_mut(book: &mut Value) -> &mut Vec<Value> {
        book["cards"].as_array_mut().unwrap()
    }

    fn zones(cards: &[(&str, &str)], turned: &[&str]) -> Map<String, Value> {
        let table: Vec<Value> = cards
            .iter()
            .map(|(by, id)| json!({"id": id, "by": by}))
            .collect();
        let zones = json!({"table": table, "turned": turned});
        zones.as_object().cloned().unwrap()
    }

    fn hand(cards: &[&str]) -> Vec<String> {
        cards.iter().map(|card| card.to_string()).collect()
    }

    #[test]
    fn a_player_follows_the_suit_that_was_led_while_they_can() {
        let doc = doc(json!({"trump": "star"}));
        let held = hand(&["sun1", "moon2", "star3"]);
        let open = |doc: &Value, led: &[(&str, &str)], held: &[String]| {
            let zones = zones(led, &[]);
            Trick::find(doc, &zones, "t").unwrap().open(held).join(" ")
        };
        assert_eq!(open(&doc, &[], &held), "sun1 moon2 star3");
        assert_eq!(open(&doc, &[("a", "moon1")], &held), "moon2");
        let void = hand(&["sun1", "star3"]);
        assert_eq!(open(&doc, &[("a", "moon1")], &void), "sun1 star3");
        let mut strict = doc.clone();
        strict["tricks"][0]["follow"] = json!("trump");
        assert_eq!(open(&strict, &[("a", "moon1")], &void), "star3");
        strict["tricks"][0]["follow"] = json!("free");
        assert_eq!(open(&strict, &[("a", "moon1")], &held), "sun1 moon2 star3");
    }

    #[test]
    fn a_refusal_names_the_suit_and_who_has_played() {
        let doc = doc(json!({}));
        let zones = zones(&[("a", "moon1")], &[]);
        let trick = Trick::find(&doc, &zones, "t").unwrap();
        let held = hand(&["sun1", "moon2"]);
        let said = |seat: &str, card: &str| trick.refuses(seat, &held, card);
        assert_eq!(said("b", "moon2"), None);
        assert_eq!(said("b", "sun1").unwrap(), "You have to play moon");
        assert_eq!(said("b", "star1").unwrap(), "That card is not in your hand");
        assert!(said("a", "moon2").unwrap().contains("already"));
    }

    #[test]
    fn the_best_card_wins_and_a_trump_beats_the_rest() {
        let played = [("a", "sun2"), ("b", "moon3"), ("c", "sun3"), ("d", "star1")];
        let wins = |more: Value, turned: &[&str]| {
            let doc = doc(more);
            let zones = zones(&played, turned);
            let trick = Trick::find(&doc, &zones, "t").unwrap();
            trick.winner().unwrap().to_string()
        };
        assert_eq!(wins(json!({}), &[]), "c");
        assert_eq!(wins(json!({"low": true}), &[]), "a");
        assert_eq!(wins(json!({"trump": "star"}), &[]), "d");
        let turned = json!({"trump": {"last_in": "turned"}});
        assert_eq!(wins(turned.clone(), &["star2", "moon1"]), "b");
        assert_eq!(wins(turned, &[]), "c", "no card shows a trump yet");

        // A card that was there first is nobody's, and a lead without a suit sets none.
        let mut book = doc(json!({"trump": null}));
        rows_mut(&mut book).push(json!({"id": "blank", "icons": {"rank": 9}}));
        let mut zones = zones(&[("a", "blank"), ("b", "sun2")], &[]);
        zones["table"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!("star3"));
        let trick = Trick::find(&book, &zones, "t").unwrap();
        assert_eq!((trick.led(), trick.winner()), (None, Some("a")));
    }

    #[test]
    fn a_trick_says_what_it_still_needs() {
        assert_eq!(faults(&doc(json!({}))), []);
        let wrong = |more: Value| {
            let found = faults(&doc(more));
            found.iter().map(|row| row.0.clone()).collect::<Vec<_>>()
        };
        assert_eq!(wrong(json!({"hand": "table"})), ["tricks.0.hand"]);
        assert_eq!(wrong(json!({"table": "hand"})), ["tricks.0.table"]);
        assert_eq!(wrong(json!({"taken": "table"})), ["tricks.0.taken"]);
        assert_eq!(wrong(json!({"suits": ["sun", "sea"]})), ["tricks.0.suits"]);
        assert_eq!(wrong(json!({"rank": "size"})), ["tricks.0.rank"]);
        assert_eq!(wrong(json!({"trump": "sea"})), ["tricks.0.trump"]);
        assert_eq!(
            wrong(json!({"trump": {"last_in": "hand"}})),
            ["tricks.0.trump"]
        );
        assert_eq!(wrong(json!({"follow": "maybe"})), ["tricks.0.follow"]);
        assert_eq!(wrong(json!({"bid": 1})), ["tricks.0.bid"]);
    }
}
