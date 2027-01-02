//! Trades: offers, counter-offers, and what the players still owe each other.
//!
//! A `trade` step sits two to four players down to agree on who gives whom what.
//! One of them makes an offer. Each of the others in turn agrees, says no, or
//! changes it into an offer of their own, which everyone has to agree to anew.
//! Nothing moves before all of them have agreed, and then everything moves at
//! once. What is promised for later is kept with the table until a `collect`
//! step calls it in.
//!
//! What a seat could give is known only to that seat, and so is an offer it is
//! still writing.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// How a trade can hold something given later.
pub const LATER: [&str; 2] = ["promise", "deposit"];
/// The answers a trade leaves behind, for steps that act on who gave them.
pub const SIGNED: &str = "signed";
pub const REFUSED: &str = "refused";
/// Who owes and who is owed, while a broken promise is acted on.
pub const OWES: &str = "owes";
pub const OWED: &str = "owed";
pub const MOST_PARTIES: usize = 4;
/// What one line may name of a resource that has no highest value.
pub const UNCAPPED: i64 = 999_999_999;
pub const TOO_MANY: &str = "No more than four players can make one trade";
pub const MOST_GOODS: usize = 6;
pub const MOST_ROUNDS: i64 = 20;
pub const ROUNDS: i64 = 3;

const STALE: &str = "That decision is no longer open";
const SHORT: &str = "You cannot give that much";
const FULL: &str = "You cannot hold that much";

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn int(node: &Value) -> i64 {
    node.as_i64().unwrap_or(0)
}

/// What one seat has of one thing, and how much more it can hold.
#[derive(Clone, Copy, Debug)]
pub struct Stock {
    pub has: i64,
    pub room: i64,
}

/// A new trade. `goods` are what may change hands, each with an `id`, a `label`
/// and the `most` a player can have of it.
pub fn opened(
    step: &Value,
    parties: &[String],
    goods: Vec<Value>,
    stock: &BTreeMap<(String, String), Stock>,
    due: i64,
) -> Value {
    let mut own = Map::new();
    for ((seat, good), stock) in stock {
        let of = own.entry(seat.clone()).or_insert_with(|| json!({}));
        of[good.as_str()] = json!({"has": stock.has, "room": stock.room});
    }
    json!({
        "parties": parties, "goods": goods, "stock": own, "later": step["later"],
        "due": due.max(1), "private": step["private"] == true,
        "left": step["rounds"].as_i64().unwrap_or(ROUNDS), "terms": [], "draft": null,
        "by": null, "yes": [], "at": 0, "moves": 0,
        "over": if parties.len() < 2 { json!(REFUSED) } else { Value::Null },
    })
}

/// The seat that has to say something.
pub fn speaker(trade: &Value) -> Option<&str> {
    let open = trade["over"].is_null();
    let at = int(&trade["at"]) as usize;
    open.then(|| trade["parties"][at].as_str()).flatten()
}

/// Everything that one party could give another.
fn lines(trade: &Value) -> Vec<Value> {
    let mut found = vec![];
    for from in rows(&trade["parties"]) {
        for to in rows(&trade["parties"]).filter(|to| *to != from) {
            for good in rows(&trade["goods"]) {
                for later in [false, true] {
                    if !later || trade["later"].is_string() {
                        found.push(json!({"from": from, "to": to, "good": good["id"],
                            "label": good["label"], "most": good["most"], "later": later}));
                    }
                }
            }
        }
    }
    found
}

fn same(row: &Value, line: &Value) -> bool {
    ["from", "to", "good", "later"]
        .iter()
        .all(|key| row[*key] == line[*key])
}

/// Whether the giver hands this over, or puts it down, as soon as all agree.
fn leaves(trade: &Value, row: &Value) -> bool {
    row["later"] != true || trade["later"] == "deposit"
}

fn draft(trade: &Value) -> &Value {
    match trade["draft"].is_array() {
        true => &trade["draft"],
        false => &trade["terms"],
    }
}

/// The most this seat can write on a line. What another seat has is not said.
fn limit(trade: &Value, seat: &str, line: &Value) -> i64 {
    let most = int(&line["most"]);
    if line["from"] != seat || !leaves(trade, line) {
        return most;
    }
    let good = line["good"].as_str().unwrap_or("");
    most.min(int(&trade["stock"][seat][good]["has"]))
}

/// What these terms do to one seat's stock at once: what it gives, and gets.
fn moved(trade: &Value, terms: &Value, seat: &str, good: &str) -> (i64, i64) {
    let mut sum = (0i64, 0i64);
    for row in rows(terms).filter(|row| row["good"] == good) {
        if row["from"] == seat && leaves(trade, row) {
            sum.0 = sum.0.saturating_add(int(&row["n"]));
        }
        if row["to"] == seat && row["later"] != true {
            sum.1 = sum.1.saturating_add(int(&row["n"]));
        }
    }
    sum
}

/// Whether a seat can do its own part, or why not.
fn can(trade: &Value, terms: &Value, seat: &str, stock: &Value) -> Result<(), &'static str> {
    for good in rows(&trade["goods"]) {
        let id = good["id"].as_str().unwrap_or("");
        let (gives, gets) = moved(trade, terms, seat, id);
        if gives > int(&stock[id]["has"]) {
            return Err(SHORT);
        }
        if gets - gives > int(&stock[id]["room"]) {
            return Err(FULL);
        }
    }
    Ok(())
}

/// Terms in words: "Ada gives Bo 3 Coin, Bo promises Ada 1 Wood".
pub fn words(terms: &Value, name: &dyn Fn(&str) -> String) -> String {
    let said = rows(terms).map(|row| {
        let who = |key: &str| name(row[key].as_str().unwrap_or(""));
        let does = if row["later"] == true {
            "promises"
        } else {
            "gives"
        };
        format!(
            "{} {does} {} {} {}",
            who("from"),
            who("to"),
            row["n"],
            row["label"].as_str().unwrap_or("")
        )
    });
    said.collect::<Vec<_>>().join(", ")
}

/// What the seat in front may press.
pub fn offers(
    pause: &Value,
    seat: &str,
    decision: &str,
    name: &dyn Fn(&str) -> String,
) -> Vec<Value> {
    let trade = &pause["trade"];
    if speaker(trade) != Some(seat) {
        return vec![];
    }
    let id = |press: &str| format!("answer-{decision}-s{}-{press}", int(&trade["moves"]));
    let (made, edited) = (trade["by"].is_string(), trade["draft"].is_array());
    let now = draft(trade);
    let mut found = vec![];
    if made && !edited {
        let label = format!("Agree: {}", words(now, name));
        found.push(json!({"id": id("yes"), "label": label}));
    }
    if edited && now.as_array().is_some_and(|rows| !rows.is_empty()) {
        let label = format!("Offer this: {}", words(now, name));
        found.push(json!({"id": id("send"), "label": label}));
    }
    if !made || int(&trade["left"]) > 0 {
        for (index, line) in lines(trade).iter().enumerate() {
            let most = limit(trade, seat, line);
            let held = rows(now).find(|row| same(row, line));
            if most < 1 && held.is_none() {
                continue;
            }
            let who = |key: &str| name(line[key].as_str().unwrap_or(""));
            let does = match (line["later"] == true, trade["later"] == "deposit") {
                (false, _) => "gives",
                (true, false) => "promises",
                (true, true) => "puts down for",
            };
            let held = held.map_or(String::new(), |row| format!(", now {}", row["n"]));
            let label = format!(
                "{} {does} {}: {} (0 to {most}{held})",
                who("from"),
                who("to"),
                line["label"].as_str().unwrap_or("")
            );
            found.push(json!({"id": id(&format!("{index}-write")), "label": label,
                "write": most.to_string().len(), "number": {"from": 0, "to": most}}));
        }
    }
    if made && edited {
        found.push(json!({"id": id("undo"), "label": "Go back to their offer"}));
    }
    found.push(json!({"id": id("no"), "label": "No deal"}));
    found
}

/// What one of the [`offers`] stands for, by the end of its id.
pub fn press(press: &str, text: &Value) -> Option<Value> {
    if let Some(line) = press.strip_suffix("-write") {
        return Some(json!({"line": line.parse::<u64>().ok()?, "text": text}));
    }
    ["yes", "no", "send", "undo"]
        .contains(&press)
        .then(|| json!({ "do": press }))
}

/// Take one press from a party. Gives back the trade as it then stands, and what
/// it did if the others hear of it.
pub fn take(
    trade: &Value,
    seat: &str,
    choice: &Value,
) -> Result<(Value, Option<&'static str>), String> {
    if speaker(trade) != Some(seat) {
        return Err("Wrong seat".into());
    }
    let moves = int(&trade["moves"]);
    if choice["at"].as_i64().is_some_and(|at| at != moves) {
        return Err(STALE.into());
    }
    let mut next = trade.clone();
    next["moves"] = json!(moves + 1);
    let (made, edited) = (trade["by"].is_string(), trade["draft"].is_array());
    let open = !made || int(&trade["left"]) > 0;
    let own = &trade["stock"][seat];
    if !choice["line"].is_null() {
        let listed = lines(trade);
        let at = choice["line"].as_u64().map(|at| at as usize);
        let line = at
            .and_then(|at| listed.get(at))
            .filter(|_| open)
            .ok_or("Unknown option")?;
        let most = limit(trade, seat, line);
        let n = match choice["text"].as_str() {
            Some(words) => words.trim().parse::<i64>().ok(),
            None => choice["value"].as_i64(),
        };
        let n = n
            .filter(|n| (0..=most).contains(n))
            .ok_or_else(|| format!("Choose a number from 0 to {most}"))?;
        let mut terms: Vec<Value> = rows(draft(trade))
            .filter(|row| !same(row, line))
            .cloned()
            .collect();
        if n > 0 {
            let mut row = line.clone();
            row["n"] = json!(n);
            terms.push(row);
        }
        // The same terms are the same offer, whatever order they were written in.
        terms.sort_by_key(|row| listed.iter().position(|line| same(row, line)));
        next["draft"] = match made && json!(terms) == trade["terms"] {
            true => Value::Null,
            false => json!(terms),
        };
        return Ok((next, None));
    }
    let does = choice["do"].as_str().or(choice["option"].as_str());
    match does {
        Some("yes") if made && !edited => {
            can(trade, &trade["terms"], seat, own)?;
            if let Some(yes) = next["yes"].as_array_mut() {
                yes.push(json!(seat));
            }
            if next["yes"].as_array().map(Vec::len) == trade["parties"].as_array().map(Vec::len) {
                next["over"] = json!(SIGNED);
            }
            advance(&mut next);
            Ok((next, Some("yes")))
        }
        Some("send") if edited && open && trade["draft"] != json!([]) => {
            can(trade, &trade["draft"], seat, own)?;
            if made {
                next["left"] = json!(int(&trade["left"]) - 1);
            }
            next["terms"] = next["draft"].take();
            next["by"] = json!(seat);
            next["yes"] = json!([seat]);
            advance(&mut next);
            Ok((next, Some("send")))
        }
        Some("undo") if made && edited => {
            next["draft"] = Value::Null;
            Ok((next, None))
        }
        Some("no") => {
            next["over"] = json!(REFUSED);
            next["no"] = json!(seat);
            next["draft"] = Value::Null;
            Ok((next, Some("no")))
        }
        _ => Err("Unknown option".into()),
    }
}

/// Go to the next party that has not agreed yet.
fn advance(trade: &mut Value) {
    let count = trade["parties"].as_array().map_or(1, Vec::len).max(1);
    for _ in 0..count {
        let at = (int(&trade["at"]) as usize + 1) % count;
        trade["at"] = json!(at);
        let seat = &trade["parties"][at];
        if !rows(&trade["yes"]).any(|yes| yes == seat) {
            return;
        }
    }
}

/// How a trade ended, once it has.
pub fn result(trade: &Value) -> Option<Value> {
    (!trade["over"].is_null()).then(|| {
        json!({"over": trade["over"], "no": trade["no"], "terms": trade["terms"],
            "goods": trade["goods"], "parties": trade["parties"], "later": trade["later"],
            "due": trade["due"], "private": trade["private"]})
    })
}

/// Whether every party can do its part as things stand now, and how much each
/// one's stock changes.
pub fn settle(
    trade: &Value,
    stock: &BTreeMap<(String, String), Stock>,
) -> Option<Vec<(String, String, i64)>> {
    let mut changes = vec![];
    for seat in rows(&trade["parties"]).filter_map(Value::as_str) {
        for good in rows(&trade["goods"]).filter_map(|good| good["id"].as_str()) {
            let now = stock.get(&(seat.to_string(), good.to_string()))?;
            let (gives, gets) = moved(trade, &trade["terms"], seat, good);
            if gives > now.has || gets - gives > now.room {
                return None;
            }
            if gets != gives {
                changes.push((seat.to_string(), good.to_string(), gets - gives));
            }
        }
    }
    Some(changes)
}

/// What is still to be given once a trade is made.
pub fn promises(name: &str, trade: &Value) -> Vec<Value> {
    rows(&trade["terms"])
        .filter(|row| row["later"] == true)
        .map(|row| {
            json!({"trade": name, "from": row["from"], "to": row["to"], "good": row["good"],
                "label": row["label"], "n": row["n"], "later": true, "held": trade["later"] == "deposit",
                "wait": int(&trade["due"]) - 1, "private": trade["private"]})
        })
        .collect()
}

/// Take out what the other parties have, and what nobody else may read yet.
pub fn hide(pause: &mut Value, seat: &str) {
    let Some(trade) = pause.pointer_mut("/trade").filter(|row| row.is_object()) else {
        return;
    };
    if let Some(stock) = trade["stock"].as_object_mut() {
        stock.retain(|name, _| name == seat);
    }
    if speaker(trade) != Some(seat) {
        trade["draft"] = Value::Null;
    }
    if trade["private"] == true && !rows(&trade["parties"]).any(|name| name == seat) {
        trade["terms"] = json!([]);
    }
}

/// Take out the promises of a private trade that this seat has no part in.
pub fn hide_promises(list: &mut Value, seat: &str) {
    if let Some(list) = list.as_array_mut() {
        list.retain(|row| row["private"] != true || row["from"] == seat || row["to"] == seat);
    }
}

/// What the table hears of a trade, or of a promise.
pub fn told(event: &Value, name: &dyn Fn(&str) -> String) -> Option<String> {
    let said = &event["payload"];
    let who = name(said["seat"].as_str().unwrap_or(""));
    let terms = words(&said["terms"], name);
    let part = |line: String| {
        if terms.is_empty() {
            format!("{line}.")
        } else {
            format!("{line}: {terms}.")
        }
    };
    Some(match said["does"].as_str()? {
        "send" => part(format!("{who} makes an offer")),
        "yes" => format!("{who} agrees."),
        "no" => format!("{who} says no deal."),
        "signed" => part("The trade is made".into()),
        "void" => "The trade falls through. Nothing changes hands.".into(),
        "kept" => part("A promise is kept".into()),
        "broken" => part("A promise is broken".into()),
        "over" => part("A promise no longer holds".into()),
        _ => return None,
    })
}

/// What a stand-in does when an author tries a rule with nobody at the table: it
/// offers one of the first thing it has, and agrees to what it is offered.
pub fn stand_in(trade: &Value, seat: &str) -> Value {
    let made = trade["by"].is_string();
    if made && trade["draft"].is_null() {
        let fits = can(trade, &trade["terms"], seat, &trade["stock"][seat]).is_ok();
        return json!({"do": if fits { "yes" } else { "no" }, "actor": seat});
    }
    if trade["draft"].is_array() {
        return json!({"do": "send", "actor": seat});
    }
    let first = lines(trade)
        .iter()
        .position(|line| line["from"] == seat && limit(trade, seat, line) > 0);
    match first {
        Some(line) => json!({"line": line, "value": 1, "actor": seat}),
        None => json!({"do": "no", "actor": seat}),
    }
}

/// What is wrong with a trade, and where.
pub fn faults(step: &Value, resources: impl Fn(&str) -> bool) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name this trade so later steps can read how it ended");
    }
    if !step["ask"].is_object() {
        fault("ask", "choose who to trade with");
    }
    let goods: Vec<&Value> = rows(&step["goods"]).collect();
    let mut seen = std::collections::BTreeSet::new();
    if goods.is_empty() {
        fault("goods", "choose what can change hands");
    } else if goods.len() > MOST_GOODS {
        fault("goods", "a trade is about 6 things at most");
    } else if !goods.iter().all(|id| {
        id.as_str()
            .is_some_and(|id| resources(id) && seen.insert(id))
    }) {
        fault(
            "goods",
            "choose values that each player has, each of them once",
        );
    }
    let later = &step["later"];
    if !later.is_null() && !later.as_str().is_some_and(|how| LATER.contains(&how)) {
        fault("later", "choose how something is given later");
    }
    if later.is_null() && !step["due"].is_null() {
        fault("due", "nothing is given later in this trade");
    }
    let rounds = step["rounds"].as_i64();
    if !step["rounds"].is_null() && rounds.is_none_or(|n| !(0..=MOST_ROUNDS).contains(&n)) {
        fault("rounds", "there can be 0 to 20 counter-offers");
    }
    if !step["private"].is_null() && !step["private"].is_boolean() {
        fault("private", "this is on or off");
    }
    out
}

/// The trade that made the promises a step calls in, wherever it is.
pub fn made_by<'a>(node: &'a Value, name: &str) -> Option<&'a Value> {
    match node {
        Value::Array(rows) => rows.iter().find_map(|row| made_by(row, name)),
        Value::Object(map) => {
            if node["op"] == "trade" && node["as"] == name && !name.is_empty() {
                return Some(node);
            }
            let open = !map.contains_key("lit");
            open.then(|| map.values().find_map(|row| made_by(row, name)))?
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sat(step: Value, parties: &[&str], has: i64) -> Value {
        let parties: Vec<String> = parties.iter().map(|seat| seat.to_string()).collect();
        let goods = vec![
            json!({"id": "coin", "label": "Coin", "most": 9}),
            json!({"id": "wood", "label": "Wood", "most": 9}),
        ];
        let mut stock = BTreeMap::new();
        for seat in &parties {
            for good in ["coin", "wood"] {
                let own = Stock { has, room: 9 - has };
                stock.insert((seat.clone(), good.to_string()), own);
            }
        }
        opened(&step, &parties, goods, &stock, 1)
    }

    fn line(trade: &Value, from: &str, to: &str, good: &str, later: bool) -> usize {
        let wanted = json!({"from": from, "to": to, "good": good, "later": later});
        let found = lines(trade).iter().position(|row| same(row, &wanted));
        found.unwrap()
    }

    fn go(trade: &Value, seat: &str, choice: Value) -> Value {
        take(trade, seat, &choice).unwrap().0
    }

    #[test]
    fn a_counter_offer_takes_the_first_offer_off_the_table() {
        let mut trade = sat(json!({"rounds": 1}), &["ada", "bo"], 5);
        let coin = line(&trade, "ada", "bo", "coin", false);
        trade = go(&trade, "ada", json!({"line": coin, "text": "3"}));
        trade = go(&trade, "ada", json!({"do": "send"}));
        let old = trade.clone();
        let wood = line(&trade, "bo", "ada", "wood", false);
        trade = go(&trade, "bo", json!({"line": wood, "text": "2"}));
        assert!(take(&trade, "bo", &json!({"do": "yes"})).is_err());
        trade = go(&trade, "bo", json!({"do": "send"}));
        // Bo cannot settle the old offer, and it is Ada who has to agree now.
        let late = json!({"do": "yes", "at": old["moves"]});
        assert!(take(&trade, "bo", &late).is_err());
        assert!(take(&trade, "ada", &late).is_err());
        // There was one counter-offer, and it is used up.
        let again = json!({"line": wood, "text": "4"});
        assert!(take(&trade, "ada", &again).is_err());
        trade = go(&trade, "ada", json!({"do": "yes"}));
        let end = result(&trade).unwrap();
        assert_eq!(end["over"], SIGNED);
        assert_eq!(end["terms"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn nobody_agrees_to_give_what_they_do_not_have() {
        let mut trade = sat(json!({}), &["ada", "bo"], 2);
        let wood = line(&trade, "bo", "ada", "wood", false);
        // Ada does not know what Bo has.
        trade = go(&trade, "ada", json!({"line": wood, "text": "7"}));
        trade = go(&trade, "ada", json!({"do": "send"}));
        let refused = take(&trade, "bo", &json!({"do": "yes"}));
        assert_eq!(refused.unwrap_err(), SHORT);
        let coin = line(&trade, "bo", "ada", "coin", false);
        assert!(take(&trade, "bo", &json!({"line": coin, "text": "3"})).is_err());
    }

    #[test]
    fn three_players_settle_a_ring_at_once_or_not_at_all() {
        let mut trade = sat(json!({}), &["ada", "bo", "cy"], 5);
        for (from, to) in [("ada", "bo"), ("bo", "cy"), ("cy", "ada")] {
            let at = line(&trade, from, to, "coin", false);
            trade = go(&trade, "ada", json!({"line": at, "text": "5"}));
        }
        trade = go(&trade, "ada", json!({"do": "send"}));
        trade = go(&trade, "bo", json!({"do": "yes"}));
        assert!(result(&trade).is_none());
        trade = go(&trade, "cy", json!({"do": "yes"}));
        let end = result(&trade).unwrap();
        let now = |has: i64| {
            let mut stock = BTreeMap::new();
            for seat in ["ada", "bo", "cy"] {
                for good in ["coin", "wood"] {
                    let has = if seat == "cy" { has } else { 5 };
                    stock.insert((seat.into(), good.into()), Stock { has, room: 9 - has });
                }
            }
            stock
        };
        assert_eq!(settle(&end, &now(5)), Some(vec![]));
        assert_eq!(settle(&end, &now(4)), None);
    }

    #[test]
    fn another_seat_sees_no_draft_and_nobodys_purse() {
        let mut trade = sat(json!({"private": true}), &["ada", "bo"], 5);
        let coin = line(&trade, "ada", "bo", "coin", false);
        trade = go(&trade, "ada", json!({"line": coin, "text": "3"}));
        let seen = |trade: &Value, seat: &str| {
            let mut pause = json!({ "trade": trade });
            hide(&mut pause, seat);
            pause["trade"].clone()
        };
        assert!(seen(&trade, "bo")["draft"].is_null());
        assert!(seen(&trade, "bo")["stock"]["ada"].is_null());
        assert!(seen(&trade, "ada")["draft"].is_array());
        trade = go(&trade, "ada", json!({"do": "send"}));
        assert_eq!(seen(&trade, "bo")["terms"].as_array().unwrap().len(), 1);
        assert_eq!(seen(&trade, "cy")["terms"], json!([]));
        let mut other = json!({"kind": "waiting_choice"});
        hide(&mut other, "ada");
        assert_eq!(other, json!({"kind": "waiting_choice"}));
    }
}
