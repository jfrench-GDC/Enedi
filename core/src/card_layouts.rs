//! Cards played or laid down together: pairs, sets, runs and bigger shapes.
//!
//! A book lists the shapes it knows in `groups`. A shape is made of cards of one
//! rank (`same`), of ranks that follow each other (`run`), or of any cards at all.
//! Ranks, suits and wild cards are marks an author puts on cards (`icons`).
//! `climbs` are plays where each must beat the one before it until everyone else
//! has passed. `layouts` are piles where groups lie apart and can be added to.
//! A card on the table keeps who played it in `by` and its group in `group`, so
//! play goes on after a restart with no other state.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::piles::{card_id, card_meta, personal, zone_meta};

/// The fields of one shape.
pub const GROUP_KEYS: [&str; 12] = [
    "id", "label", "like", "rank", "least", "most", "copies", "suits", "suit", "wild", "wilds",
    "over",
];
pub const LIKE: [&str; 3] = ["same", "run", "any"];
/// What the suits in a group must be to each other.
pub const SUIT: [&str; 2] = ["one", "differ"];
pub const CLIMB_KEYS: [&str; 8] = [
    "id", "label", "hand", "table", "taken", "groups", "low", "out",
];
pub const LAYOUT_KEYS: [&str; 6] = ["id", "label", "hand", "table", "groups", "own"];
/// The most cards one group can hold.
pub const MOST: i64 = 60;

pub fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

pub(crate) fn mark(doc: &Value, card: &str, name: &str) -> i64 {
    card_meta(doc, card).map_or(0, |row| row["icons"][name].as_i64().unwrap_or(0))
}

/// Cards that were found to be one of a book's shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    /// The shape, by its id.
    pub shape: String,
    pub size: usize,
    /// The highest rank in it.
    pub rank: i64,
    /// Whether it beats every shape that does not.
    pub over: bool,
    /// The cards in the order they are shown.
    pub cards: Vec<String>,
}

/// Read some cards as this shape. A wild card stands for whatever is missing.
fn read(doc: &Value, shape: &Value, cards: &[String]) -> Option<Group> {
    let size = cards.len();
    let least = shape["least"].as_i64().unwrap_or(1).max(1);
    let most = shape["most"].as_i64().unwrap_or(MOST);
    if size == 0 || !(least..=most).contains(&(size as i64)) {
        return None;
    }
    let rank_mark = shape["rank"].as_str().unwrap_or("");
    let wild_mark = shape["wild"].as_str().unwrap_or("");
    let (wild, plain): (Vec<&String>, Vec<&String>) =
        (cards.iter()).partition(|card| !wild_mark.is_empty() && mark(doc, card, wild_mark) > 0);
    let wilds = shape["wilds"].as_i64().unwrap_or(MOST);
    if plain.is_empty() || wild.len() as i64 > wilds || !suits_fit(doc, shape, &plain) {
        return None;
    }
    let mut by_rank: BTreeMap<i64, Vec<&String>> = BTreeMap::new();
    for card in &plain {
        let rank = mark(doc, card, rank_mark);
        by_rank.entry(rank).or_default().push(card);
    }
    let (low, high) = (*by_rank.keys().next()?, *by_rank.keys().next_back()?);
    let (rank, shown) = match shape["like"].as_str() {
        Some("same") if by_rank.len() == 1 => (high, [plain, wild].concat()),
        Some("run") => run(doc, shape, rank_mark, size, &by_rank, wild)?,
        Some("any") => (high, cards.iter().collect()),
        _ => return None,
    };
    debug_assert!(low <= high);
    Some(Group {
        shape: shape["id"].as_str().unwrap_or("").into(),
        size,
        rank,
        over: shape["over"] == true,
        cards: shown.into_iter().cloned().collect(),
    })
}

/// Ranks that follow each other, each of them `copies` times. Wild cards fill the
/// gaps first, then go on at the top, and at the bottom when the top is reached.
fn run<'a>(
    doc: &Value,
    shape: &Value,
    rank_mark: &str,
    size: usize,
    by_rank: &BTreeMap<i64, Vec<&'a String>>,
    wild: Vec<&'a String>,
) -> Option<(i64, Vec<&'a String>)> {
    let copies = shape["copies"].as_u64().unwrap_or(1).max(1) as usize;
    if !size.is_multiple_of(copies) || by_rank.values().any(|held| held.len() > copies) {
        return None;
    }
    let length = i64::try_from(size / copies).ok()?;
    let (low, high) = (*by_rank.keys().next()?, *by_rank.keys().next_back()?);
    if high.checked_sub(low)? >= length {
        return None;
    }
    // The ranks this book's cards have say how far a run can go.
    let ranks = rows(doc, "cards").filter_map(|card| card["icons"][rank_mark].as_i64());
    let ranks: BTreeSet<i64> = ranks.filter(|rank| *rank > 0).collect();
    let (bottom, top) = (*ranks.first()?, *ranks.last()?);
    let last = (low + length - 1).min(top);
    let first = last - length + 1;
    if first < bottom || last < high {
        return None;
    }
    let mut wild = wild.into_iter();
    let mut shown = Vec::with_capacity(size);
    for rank in first..=last {
        let held = by_rank.get(&rank).map_or(&[][..], Vec::as_slice);
        shown.extend(held);
        for _ in held.len()..copies {
            shown.push(wild.next()?);
        }
    }
    Some((last, shown))
}

fn suits_fit(doc: &Value, shape: &Value, cards: &[&String]) -> bool {
    let rule = shape["suit"].as_str().unwrap_or("");
    if rule.is_empty() {
        return true;
    }
    let suits: Option<Vec<&str>> = (cards.iter())
        .map(|card| {
            let mut named = rows(shape, "suits").filter_map(Value::as_str);
            named.find(|suit| mark(doc, card, suit) > 0)
        })
        .collect();
    let Some(suits) = suits else {
        return false;
    };
    let apart = suits.iter().collect::<BTreeSet<_>>().len();
    match rule {
        "one" => apart == 1,
        _ => apart == suits.len(),
    }
}

/// Every shape these cards make, of the ones a climb or a layout allows.
pub fn shapes(doc: &Value, allowed: &Value, cards: &[String]) -> Vec<Group> {
    let allowed: Vec<&Value> = allowed.as_array().into_iter().flatten().collect();
    rows(doc, "groups")
        .filter(|shape| allowed.contains(&&shape["id"]))
        .filter_map(|shape| read(doc, shape, cards))
        .collect()
}

/// Whether one play beats another. It must be the same shape and size with a better
/// rank, unless it is a shape that goes over the others.
pub fn beats(new: &Group, old: &Group, low: bool) -> bool {
    if new.over != old.over {
        return new.over;
    }
    if new.over && new.size != old.size {
        return new.size > old.size;
    }
    let better = if low {
        new.rank < old.rank
    } else {
        new.rank > old.rank
    };
    new.shape == old.shape && new.size == old.size && better
}

/// The groups in a pile, in the order they were laid.
pub fn laid(pile: &Value) -> Vec<(u64, Vec<&Value>)> {
    let mut out: Vec<(u64, Vec<&Value>)> = Vec::new();
    for card in pile.as_array().into_iter().flatten() {
        let Some(number) = card["group"].as_u64() else {
            continue;
        };
        match out.iter_mut().find(|(held, _)| *held == number) {
            Some((_, cards)) => cards.push(card),
            None => out.push((number, vec![card])),
        }
    }
    out
}

/// The number the next group in a pile gets.
pub fn next_group(pile: &Value) -> u64 {
    laid(pile).iter().map(|(at, _)| at + 1).max().unwrap_or(1)
}

/// Cards as they lie on the table: who played them, in which group, and on the
/// first of them which shape the group is.
pub fn placed(group: &Group, by: impl Fn(&str) -> String, number: u64) -> Vec<Value> {
    let mut cards: Vec<Value> = (group.cards.iter())
        .map(|id| json!({"id": id, "by": by(id), "group": number}))
        .collect();
    if let Some(first) = cards.first_mut() {
        first["shape"] = json!(group.shape);
    }
    cards
}

fn ids(cards: &[&Value]) -> Vec<String> {
    cards.iter().map(|card| card_id(card)).collect()
}

fn names(node: &Value) -> Vec<String> {
    let rows = node.as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).map(str::to_string).collect()
}

/// The play that is to be beaten.
pub struct Top {
    pub group: Group,
    pub by: String,
    /// Who has passed on it.
    pub passed: Vec<String>,
}

pub fn top(doc: &Value, pile: &Value) -> Option<Top> {
    let (_, cards) = laid(pile).pop()?;
    let first = cards.first()?;
    let shape = rows(doc, "groups").find(|row| row["id"] == first["shape"])?;
    Some(Top {
        group: read(doc, shape, &ids(&cards))?,
        by: first["by"].as_str()?.to_string(),
        passed: names(&first["passed"]),
    })
}

/// Keep who has passed on the last play in a pile.
pub fn keep_passed(pile: &mut Value, passed: &[String]) {
    let Some(last) = laid(pile).last().map(|(number, _)| *number) else {
        return;
    };
    let mut cards = pile.as_array_mut().into_iter().flatten();
    if let Some(card) = cards.find(|card| card["group"].as_u64() == Some(last)) {
        card["passed"] = json!(passed);
    }
}

/// The play these cards make in a climb, or why they make none.
pub fn play(
    doc: &Value,
    climb: &Value,
    top: Option<&Top>,
    cards: &[String],
) -> Result<Group, String> {
    let found = shapes(doc, &climb["groups"], cards);
    if found.is_empty() {
        return Err("Those cards cannot be played together".into());
    }
    let low = climb["low"] == true;
    (found.into_iter())
        .find(|group| top.is_none_or(|top| beats(group, &top.group, low)))
        .ok_or_else(|| "That does not beat the last play".into())
}

/// The group these cards make when they are added to one on the table.
pub fn added(
    doc: &Value,
    layout: &Value,
    pile: &Value,
    onto: &str,
    seat: &str,
    cards: &[String],
) -> Result<(u64, Group), String> {
    let (number, held) = (laid(pile).into_iter())
        .find(|(_, held)| held.iter().any(|card| card_id(card) == onto))
        .ok_or("Choose a group on the table")?;
    if layout["own"] == true && held.iter().any(|card| card["by"] != seat) {
        return Err("You can only add to your own groups".into());
    }
    let shape = json!([held[0]["shape"]]);
    let all = [ids(&held), cards.to_vec()].concat();
    let group = shapes(doc, &shape, &all).pop();
    Ok((number, group.ok_or("Those cards do not fit that group")?))
}

/// Say on a pile what was played last, and keep its groups apart.
pub fn show(view: &Value, doc: &Value, pile: &mut Value, cards: &Value) {
    let zone = pile["id"].clone();
    let climb = rows(view, "climbs").find(|row| row["table"] == zone);
    if climb.is_none() && !rows(view, "layouts").any(|row| row["table"] == zone) {
        return;
    }
    let shown = pile["cards"].as_array_mut().into_iter().flatten();
    for (shown, card) in shown.zip(cards.as_array().into_iter().flatten()) {
        if card["group"].is_u64() {
            shown["group"] = card["group"].clone();
        }
    }
    if let Some(top) = climb.and_then(|_| top(doc, cards)) {
        let shape = rows(doc, "groups").find(|row| row["id"] == top.group.shape);
        let label = shape.and_then(|row| row["label"].as_str());
        let seats = &view["seats"];
        let mut says = vec![format!(
            "{} by {} to beat",
            label.unwrap_or(&top.group.shape),
            crate::turns::name_of(&top.by, seats)
        )];
        if !top.passed.is_empty() {
            let passed: Vec<&str> = top
                .passed
                .iter()
                .map(|seat| crate::turns::name_of(seat, seats))
                .collect();
            says.push(format!("{} passed", passed.join(", ")));
        }
        pile["says"] = json!(says.join(" · "));
    }
}

/// The names of a pile's cards on one line, with a bar between two groups.
pub fn line(cards: &Value, names: &[String]) -> String {
    let mut out = String::new();
    let mut last = None;
    for (card, name) in cards.as_array().into_iter().flatten().zip(names) {
        if last.is_some_and(|group| group != &card["group"]) {
            out.push_str(" | ");
        } else if last.is_some() {
            out.push_str(", ");
        }
        out.push_str(name);
        last = Some(&card["group"]);
    }
    out
}

type Faults = Vec<(String, &'static str)>;

fn known<'a>(document: &'a Value, list: &str) -> BTreeSet<&'a str> {
    rows(document, list)
        .filter_map(|row| row["id"].as_str())
        .collect()
}

/// What is wrong with the shapes, climbs and layouts an author wrote, and with the
/// steps that use them.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    for (list, keys) in [
        ("groups", &GROUP_KEYS[..]),
        ("climbs", &CLIMB_KEYS[..]),
        ("layouts", &LAYOUT_KEYS[..]),
    ] {
        if !document[list].is_null() && !document[list].is_array() {
            out.push((list.into(), "this has to be a list"));
        }
        let mut ids = BTreeSet::new();
        for (index, row) in rows(document, list).enumerate() {
            let at = format!("{list}.{index}");
            let id = row["id"].as_str().unwrap_or("").trim();
            if id.is_empty() || !ids.insert(id) {
                out.push((format!("{at}.id"), "each of these needs an id of its own"));
            }
            for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
                if !keys.contains(&key.as_str()) {
                    out.push((format!("{at}.{key}"), "there is no such field here"));
                }
            }
            match list {
                "groups" => group_faults(document, row, &at, &mut out),
                _ => place_faults(document, row, list, &at, &mut out),
            }
        }
    }
    for row in rows(document, "procedures") {
        let at = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        step_faults(document, &row["steps"], &at, &mut out);
    }
    out
}

fn group_faults(document: &Value, row: &Value, at: &str, out: &mut Faults) {
    let mut fault = |field: &str, text: &'static str| out.push((format!("{at}.{field}"), text));
    let marked = |name: &Value| {
        let name = name.as_str().unwrap_or("");
        rows(document, "cards").any(|card| card["icons"][name].as_i64().unwrap_or(0) > 0)
    };
    let like = row["like"].as_str().unwrap_or("");
    if !LIKE.contains(&like) {
        fault("like", "choose what the cards have in common");
    }
    if like != "any" && !marked(&row["rank"]) {
        fault("rank", "choose the mark on the cards that ranks them");
    }
    if !row["wild"].is_null() && !marked(&row["wild"]) {
        fault("wild", "choose the mark that wild cards have");
    }
    let (least, most) = (
        row["least"].as_i64().unwrap_or(1),
        row["most"].as_i64().unwrap_or(MOST),
    );
    for (key, low) in [
        ("least", 1),
        ("most", least.max(1)),
        ("copies", 1),
        ("wilds", 0),
    ] {
        let whole = row[key]
            .as_i64()
            .is_some_and(|count| (low..=MOST).contains(&count));
        if !row[key].is_null() && !whole {
            fault(key, "give a whole number that the others allow");
        }
    }
    let copies = row["copies"].as_i64().unwrap_or(1).max(1);
    if like == "run" && (least..=most).all(|size| size % copies != 0) {
        fault(
            "copies",
            "no number of cards between the least and the most fits this",
        );
    }
    let suit = &row["suit"];
    if !suit.is_null() {
        if !suit.as_str().is_some_and(|rule| SUIT.contains(&rule)) {
            fault(
                "suit",
                "choose whether the suits are all one or all different",
            );
        }
        let mut suits = rows(row, "suits").peekable();
        if suits.peek().is_none() || !suits.all(marked) {
            fault("suits", "choose the marks on the cards that are suits");
        }
    }
}

fn place_faults(document: &Value, row: &Value, list: &str, at: &str, out: &mut Faults) {
    let mut fault = |field: &str, text: &'static str| out.push((format!("{at}.{field}"), text));
    let pile = |zone: &Value| zone_meta(document, zone.as_str().unwrap_or(""));
    if !pile(&row["hand"]).is_some_and(personal) {
        fault("hand", "choose the pile each player plays from");
    }
    let open = |zone: &Value| !personal(zone) && crate::piles::visible(zone, "", false);
    if !pile(&row["table"]).is_some_and(open) {
        fault("table", "choose a shared pile that everyone can see");
    }
    if list == "climbs" && (pile(&row["taken"]).is_none() || row["taken"] == row["table"]) {
        fault(
            "taken",
            "choose the pile where the cards go once everyone has passed",
        );
    }
    let shapes = known(document, "groups");
    let mut named = rows(row, "groups").peekable();
    if named.peek().is_none() || !named.all(|id| id.as_str().is_some_and(|id| shapes.contains(id)))
    {
        fault("groups", "choose the shapes that can be played here");
    }
    for key in ["low", "out", "own"] {
        if !row[key].is_null() && !row[key].is_boolean() {
            fault(key, "say yes or no");
        }
    }
}

fn step_faults(document: &Value, steps: &Value, path: &str, out: &mut Faults) {
    for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
        let at = format!("{path}.{index}");
        for (op, list) in [("climb", "climbs"), ("lay", "layouts")] {
            let named = step["of"].as_str().unwrap_or("");
            if step["op"] == op && !known(document, list).contains(named) {
                out.push((format!("{at}.of"), "choose one from the Groups page"));
            }
        }
        if step["op"] == "climb" && !step["pass"].is_null() && !step["pass"].is_boolean() {
            out.push((format!("{at}.pass"), "say yes or no"));
        }
        for key in ["steps", "then", "else"] {
            step_faults(document, &step[key], &format!("{at}.{key}"), out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book() -> Value {
        let mut cards = vec![];
        for suit in ["sun", "moon", "star"] {
            for rank in 1..=9 {
                cards
                    .push(json!({"id": format!("{suit}{rank}"), "icons": {suit: 1, "rank": rank}}));
            }
        }
        for id in ["fool", "jester"] {
            cards.push(json!({"id": id, "icons": {"wild": 1}}));
        }
        json!({"cards": cards, "groups": [
            {"id": "set", "like": "same", "rank": "rank", "least": 2, "most": 4, "wild": "wild",
                "suits": ["sun", "moon", "star"], "suit": "differ"},
            {"id": "run", "like": "run", "rank": "rank", "least": 3, "wild": "wild",
                "suits": ["sun", "moon", "star"], "suit": "one"},
            {"id": "stairs", "like": "run", "rank": "rank", "least": 4, "copies": 2},
            {"id": "bomb", "like": "same", "rank": "rank", "least": 3, "over": true},
        ]})
    }

    fn found(shape: &str, cards: &[&str]) -> Option<Group> {
        let cards: Vec<String> = cards.iter().map(|card| card.to_string()).collect();
        shapes(&book(), &json!([shape]), &cards).pop()
    }

    #[test]
    fn sets_and_runs_are_read_from_marks() {
        assert_eq!(found("set", &["sun4", "moon4"]).unwrap().rank, 4);
        assert!(found("set", &["sun4", "moon5"]).is_none());
        assert!(found("set", &["sun4"]).is_none(), "too short");
        let run = found("run", &["sun5", "sun3", "sun4"]).unwrap();
        assert_eq!(
            (run.rank, run.cards),
            (5, vec!["sun3".into(), "sun4".into(), "sun5".into()])
        );
        assert!(
            found("run", &["sun5", "moon3", "sun4"]).is_none(),
            "two suits"
        );
        assert!(found("run", &["sun5", "sun3", "sun6"]).is_none(), "a gap");
        let stairs = found("stairs", &["sun5", "moon5", "sun6", "star6"]).unwrap();
        assert_eq!(stairs.rank, 6);
        assert!(found("stairs", &["sun5", "moon5", "star5", "sun6"]).is_none());
    }

    #[test]
    fn a_wild_card_fills_a_gap_then_goes_on_at_the_top() {
        let gap = found("run", &["sun3", "fool", "sun5"]).unwrap();
        assert_eq!((gap.rank, gap.cards[1].as_str()), (5, "fool"));
        assert_eq!(found("run", &["sun3", "fool", "sun4"]).unwrap().rank, 5);
        let end = found("run", &["sun8", "sun9", "fool"]).unwrap();
        assert_eq!((end.rank, end.cards[0].as_str()), (9, "fool"));
        assert!(
            found("set", &["fool", "jester"]).is_none(),
            "nothing to copy"
        );
    }

    #[test]
    fn a_play_beats_its_own_shape_and_size_only() {
        let pair =
            |rank: i64| found("set", &[&format!("sun{rank}"), &format!("moon{rank}")]).unwrap();
        assert!(beats(&pair(5), &pair(4), false));
        assert!(!beats(&pair(4), &pair(4), false));
        assert!(beats(&pair(3), &pair(4), true));
        let three = found("set", &["sun9", "moon9", "star9"]).unwrap();
        assert!(!beats(&three, &pair(4), false), "another size");
        let bomb = found("bomb", &["sun1", "moon1", "star1"]).unwrap();
        assert!(beats(&bomb, &pair(9), false) && !beats(&pair(9), &bomb, false));
    }
}
