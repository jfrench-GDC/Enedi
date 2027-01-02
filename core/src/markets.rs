//! Markets: what can be bought, at what price, and what that opens or closes.
//!
//! A book lists its `markets`. Each one has goods, and a good gives items or
//! numbers for a price. The price can be a list of steps, and a number of the book
//! says which step counts now. That number can be the stock itself, so the next
//! one costs more as there are fewer left. Stock and price are ordinary numbers,
//! so everybody sees them, and any other rule can fill up a market or cool it down.
//!
//! A good can need others first, and it can shut others out. So a market is also a
//! building yard or a development tree.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

pub const DOES: [&str; 2] = ["buy", "sell"];
pub const KEYS: [&str; 9] = [
    "market", "do", "goods", "amount", "choose", "may", "none", "prompt", "ask",
];
/// When the next price counts: after each one, or once the whole lot is paid.
pub const REPRICE: [&str; 2] = ["each", "all"];
/// The most of one good that changes hands at a time.
pub const MOST: i64 = 1000;
/// The most that a player picks from when they say how many, each with its price.
pub const PICKED: i64 = 50;
/// What a step leaves when nothing was traded.
pub const NOTHING: &str = "nothing";

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn text<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

pub fn market<'a>(book: &'a Value, id: &str) -> Option<&'a Value> {
    rows(book, "markets").find(|row| row["id"] == id)
}

pub fn good<'a>(market: &'a Value, id: &str) -> Option<&'a Value> {
    rows(market, "goods").find(|row| row["id"] == id)
}

/// The goods a step is about: the ones it names, or all of them.
pub fn goods<'a>(market: &'a Value, step: &Value) -> Vec<&'a Value> {
    let named: Vec<&str> = rows(step, "goods").filter_map(Value::as_str).collect();
    let selling = step["do"] == "sell";
    rows(market, "goods")
        .filter(|row| named.is_empty() || named.contains(&text(row, "id")))
        .filter(|row| !selling || row["back"] == true)
        .collect()
}

/// A number as one character has it, with the least and the most it can be.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Held {
    pub now: i64,
    pub least: i64,
    pub most: Option<i64>,
}

impl Held {
    fn left(&self) -> i64 {
        self.now.saturating_sub(self.least).max(0)
    }

    fn room(&self) -> i64 {
        self.most.map_or(i64::MAX, |most| most - self.now)
    }
}

/// What a market asks about whoever trades there.
pub trait Trader {
    fn held(&mut self, resource: &str) -> Result<Held, String>;
    /// How many of an item they have and could hand over.
    fn copies(&mut self, item: &str) -> i64;
    fn number(&mut self, node: &Value) -> Result<i64, String>;
    fn holds(&mut self, node: &Value) -> Result<bool, String>;
}

/// The price of some number of one good, and what the trade moves.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Deal {
    pub price: BTreeMap<String, i64>,
    /// Units that leave the stock, or go back to it.
    pub stock: i64,
    /// Steps that the price moves on, or back.
    pub moved: i64,
}

/// One good as it stands now.
#[derive(Clone, Debug, Default, PartialEq)]
struct Stand {
    pays: String,
    costs: BTreeMap<String, i64>,
    steps: Vec<i64>,
    /// The step counts what is left, and not how often it was bought.
    by_stock: bool,
    /// Where the price stands, when a number of its own says so.
    at: Option<i64>,
    each: bool,
    left: Option<i64>,
    room: i64,
    beyond: Option<i64>,
}

impl Stand {
    fn of(market: &Value, good: &Value, who: &mut dyn Trader) -> Result<Self, String> {
        let (stock, by) = (text(good, "stock"), text(good, "by"));
        let mut costs = BTreeMap::new();
        for cost in rows(good, "costs") {
            let amount = match &cost["amount"] {
                Value::Null => 1,
                node => who.number(node)?.max(0),
            };
            let held: &mut i64 = costs.entry(text(cost, "resource").to_string()).or_default();
            *held = held.saturating_add(amount);
        }
        let held = match stock.is_empty() {
            true => None,
            false => Some(who.held(stock)?),
        };
        Ok(Self {
            pays: text(market, "pays").to_string(),
            costs,
            steps: rows(good, "steps").filter_map(Value::as_i64).collect(),
            by_stock: !stock.is_empty() && by == stock,
            at: match by.is_empty() || by == stock {
                true => None,
                false => Some(who.held(by)?.left()),
            },
            each: good["reprice"] != "all",
            left: held.map(|held| held.left()),
            room: held.map_or(i64::MAX, |held| held.room()),
            beyond: match &good["beyond"] {
                Value::Null => None,
                node => Some(who.number(node)?.max(0)),
            },
        })
    }

    /// The price at one step. Before the first and past the last it stays there.
    fn step(&self, left: i64, at: i64) -> i64 {
        let place = if self.by_stock { left - 1 } else { at };
        let last = self.steps.len() as i64 - 1;
        let place = place.clamp(0, last.max(0)) as usize;
        self.steps.get(place).copied().unwrap_or(0).max(0)
    }

    fn deal(&self, count: i64, selling: bool) -> Option<Deal> {
        let (start_left, start_at) = (self.left.unwrap_or(i64::MAX), self.at.unwrap_or(0));
        let (mut left, mut at, mut sum) = (start_left, start_at, 0i64);
        let last = self.steps.len() as i64 - 1;
        for _ in 0..count {
            let now = (left, at);
            if selling {
                if self.left.is_some() {
                    left += 1;
                }
                at = (at.min(last) - 1).max(0);
                // What is sold one by one brings what it would cost to buy back.
                let (left, at) = if self.each {
                    (left, at)
                } else {
                    (start_left, start_at)
                };
                sum = sum.saturating_add(self.step(left, at));
                continue;
            }
            if left == 0 {
                sum = sum.saturating_add(self.beyond?);
                continue;
            }
            let (from, step) = if self.each {
                now
            } else {
                (start_left, start_at)
            };
            sum = sum.saturating_add(self.step(from, step));
            if self.left.is_some() {
                left -= 1;
            }
            at = (at + 1).min(last.max(0)).max(at);
        }
        let stock = (start_left - left).abs();
        if selling && stock > self.room {
            return None;
        }
        let mut price: BTreeMap<String, i64> = self
            .costs
            .iter()
            .map(|(id, each)| (id.clone(), each.saturating_mul(count)))
            .collect();
        if sum > 0 {
            let held = price.entry(self.pays.clone()).or_default();
            *held = held.saturating_add(sum);
        }
        price.retain(|_, amount| *amount > 0);
        Some(Deal {
            price,
            stock,
            moved: match self.at {
                Some(_) => at - start_at,
                None => 0,
            },
        })
    }
}

/// What one unit of a good gives: an item or a number, and how many.
pub fn gives(good: &Value) -> Vec<(&str, &str, i64)> {
    rows(good, "gives")
        .map(|row| {
            let amount = row["amount"].as_i64().unwrap_or(1).max(1);
            match text(row, "item") {
                "" => ("resource", text(row, "resource"), amount),
                item => ("item", item, amount),
            }
        })
        .collect()
}

/// Whether somebody has what this good gives.
fn has(good: &Value, who: &mut dyn Trader) -> Result<bool, String> {
    Ok(match gives(good).first() {
        Some(("item", id, _)) => who.copies(id) > 0,
        Some((_, id, _)) => who.held(id)?.left() > 0,
        None => false,
    })
}

/// Whether this good is open to somebody at all, whatever it costs.
fn open(market: &Value, good: &Value, who: &mut dyn Trader) -> Result<bool, String> {
    if !good["when"].is_null() && !who.holds(&good["when"])? {
        return Ok(false);
    }
    for id in rows(good, "needs").filter_map(Value::as_str) {
        let Some(other) = self::good(market, id) else {
            return Ok(false);
        };
        if !has(other, who)? {
            return Ok(false);
        }
    }
    for other in shut_by(market, text(good, "id")) {
        if has(other, who)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The goods that cannot be had together with this one. One of the two says so.
fn shut_by<'a>(market: &'a Value, id: &str) -> Vec<&'a Value> {
    let names = |row: &Value, id: &str| rows(row, "not_with").any(|other| *other == id);
    let own = good(market, id).unwrap_or(&Value::Null);
    rows(market, "goods")
        .filter(|row| text(row, "id") != id)
        .filter(|row| names(row, id) || names(own, text(row, "id")))
        .collect()
}

/// What this many of a good cost whoever buys them, or bring whoever sells them.
/// None when the trade cannot be made.
pub fn deal(
    market: &Value,
    good: &Value,
    count: i64,
    selling: bool,
    who: &mut dyn Trader,
) -> Result<Option<Deal>, String> {
    if !(1..=MOST).contains(&count) {
        return Ok(None);
    }
    if !selling && !open(market, good, who)? {
        return Ok(None);
    }
    let Some(deal) = Stand::of(market, good, who)?.deal(count, selling) else {
        return Ok(None);
    };
    for (kind, id, each) in gives(good) {
        let much = each.saturating_mul(count);
        let fits = match (kind, selling) {
            ("item", true) => who.copies(id) >= much,
            ("item", false) => true,
            (_, true) => who.held(id)?.left() >= much,
            (_, false) => who.held(id)?.room() >= much,
        };
        if !fits {
            return Ok(None);
        }
    }
    for (id, amount) in &deal.price {
        let held = who.held(id)?;
        let fits = if selling { held.room() } else { held.left() };
        if fits < *amount {
            return Ok(None);
        }
    }
    Ok(Some(deal))
}

/// How many of a good can change hands at once, up to `want`.
pub fn most(
    market: &Value,
    good: &Value,
    want: i64,
    selling: bool,
    who: &mut dyn Trader,
) -> Result<i64, String> {
    // More never costs less, so the first count that fails is the last to try.
    let (mut low, mut high) = (0, want.clamp(0, MOST));
    while low < high {
        let middle = low + (high - low + 1) / 2;
        match deal(market, good, middle, selling, who)? {
            Some(_) => low = middle,
            None => high = middle - 1,
        }
    }
    Ok(low)
}

/// What the next one costs, in what the market is paid with. A rule can show it or
/// reckon with it, whether or not anybody can pay it.
pub fn price(book: &Value, market: &str, good: &str, who: &mut dyn Trader) -> Result<i64, String> {
    let market = self::market(book, market).ok_or("That market is gone")?;
    let good = self::good(market, good).ok_or("That is not sold here")?;
    let stand = Stand::of(market, good, who)?;
    let pays = text(market, "pays");
    let paid = |deal: Deal| deal.price.get(pays).copied().unwrap_or(0);
    // With none left it is what the last one cost.
    let last = || stand.step(0, stand.at.unwrap_or(0));
    Ok(stand.deal(1, false).map_or_else(last, paid))
}

/// Every good a market step can end with, for a rule that asks which one it was.
pub fn named(book: &Value, step: &Value) -> Vec<String> {
    let market = market(book, text(step, "market")).unwrap_or(&Value::Null);
    let goods = goods(market, step).into_iter();
    let ids = goods.map(|row| text(row, "id").to_string());
    ids.chain([NOTHING.to_string()]).collect()
}

type Faults = Vec<(String, String)>;

/// What is wrong with the markets of a book, each fault with its path.
pub fn book_faults(book: &Value) -> Faults {
    let mut out = vec![];
    let items: BTreeSet<&str> = rows(&book["journeys"], "items")
        .map(|row| text(row, "id"))
        .collect();
    let numbers: BTreeMap<&str, &Value> = rows(book, "resources")
        .map(|row| (text(row, "id"), row))
        .collect();
    let mut seen = BTreeSet::new();
    for (slot, market) in rows(book, "markets").enumerate() {
        let id = text(market, "id");
        if id.is_empty() || !seen.insert(id) {
            out.push((
                format!("markets.{slot}.id"),
                "give this market a name of its own".into(),
            ));
        }
        let ids: Vec<&str> = rows(market, "goods").map(|row| text(row, "id")).collect();
        if ids.is_empty() {
            out.push((
                format!("markets.{slot}.goods"),
                "add something to buy here".into(),
            ));
        }
        for (at, good) in rows(market, "goods").enumerate() {
            let mut fault = |field: &str, words: &str| {
                out.push((format!("markets.{slot}.goods.{at}.{field}"), words.into()));
            };
            let id = text(good, "id");
            if id.is_empty() || ids[..at].contains(&id) || id == NOTHING {
                fault("id", "give this a name of its own");
            }
            if gives(good).is_empty() {
                fault("gives", "choose what the buyer gets");
            }
            for (row, (kind, id, _)) in gives(good).into_iter().enumerate() {
                let known = match kind {
                    "item" => items.contains(id),
                    _ => numbers.contains_key(id),
                };
                if !known {
                    fault(&format!("gives.{row}"), "choose what the buyer gets");
                }
            }
            for (row, cost) in rows(good, "costs").enumerate() {
                if !numbers.contains_key(text(cost, "resource")) {
                    fault(&format!("costs.{row}.resource"), "choose what this costs");
                }
            }
            let (stock, by) = (text(good, "stock"), text(good, "by"));
            for (field, name) in [("stock", stock), ("by", by)] {
                let row = numbers.get(name);
                if name.is_empty() {
                    continue;
                }
                match row {
                    None => fault(field, "choose a number this book has"),
                    // A price would give away what only the GM sees.
                    Some(row) if row["visibility"] == "gm" => fault(
                        field,
                        "players learn this number from the price, so they have to see it",
                    ),
                    _ => {}
                }
            }
            let steps: Vec<&Value> = rows(good, "steps").collect();
            if steps
                .iter()
                .any(|step| step.as_i64().is_none_or(|step| step < 0))
            {
                fault("steps", "a price is a whole number from 0 up");
            }
            let priced = !steps.is_empty() || !good["beyond"].is_null();
            if priced && !numbers.contains_key(text(market, "pays")) {
                fault("steps", "choose what this market is paid with");
            }
            if steps.is_empty() && !by.is_empty() {
                fault("steps", "write the prices, one for each step");
            }
            if !good["beyond"].is_null() && stock.is_empty() {
                fault("beyond", "choose the stock that can run out first");
            }
            if let Some(words) = good["reprice"]
                .as_str()
                .filter(|when| !REPRICE.contains(when))
            {
                fault("reprice", &format!("say when the price moves, not {words}"));
            }
            for field in ["needs", "not_with"] {
                for (row, other) in rows(good, field).enumerate() {
                    let other = other.as_str().unwrap_or("");
                    if other == id || !ids.contains(&other) {
                        fault(
                            &format!("{field}.{row}"),
                            "choose something else from this market",
                        );
                    }
                }
            }
            if !reachable(market, id) {
                fault("needs", "nobody can ever have all that this needs first");
            }
        }
    }
    out
}

/// Everything that has to be had before this, or None when it goes round in a
/// circle.
fn before(market: &Value, id: &str) -> Option<BTreeSet<String>> {
    fn walk(market: &Value, id: &str, path: &mut Vec<String>, out: &mut BTreeSet<String>) -> bool {
        if path.iter().any(|held| held == id) {
            return false;
        }
        if !out.insert(id.to_string()) {
            return true;
        }
        path.push(id.to_string());
        let needs = good(market, id).unwrap_or(&Value::Null);
        let needs = rows(needs, "needs").filter_map(Value::as_str);
        let fine = needs.into_iter().all(|next| walk(market, next, path, out));
        path.pop();
        fine
    }
    let mut out = BTreeSet::new();
    walk(market, id, &mut vec![], &mut out).then_some(out)
}

/// Whether what a good needs can be had, all at the same time.
fn reachable(market: &Value, id: &str) -> bool {
    let Some(all) = before(market, id) else {
        return false;
    };
    all.iter().all(|one| {
        let shut = shut_by(market, one);
        !shut.iter().any(|other| all.contains(text(other, "id")))
    })
}

/// What is wrong with a `market` step, whatever its rules read.
pub fn faults(book: &Value, step: &Value) -> Faults {
    let mut out = vec![];
    let mut fault = |field: &str, words: &str| out.push((field.to_string(), words.to_string()));
    let Some(market) = market(book, text(step, "market")) else {
        fault("market", "choose a market this book has");
        return out;
    };
    if !step["do"].as_str().is_none_or(|does| DOES.contains(&does)) {
        fault("do", "choose whether the player buys or sells");
    }
    for (at, id) in rows(step, "goods").enumerate() {
        if good(market, id.as_str().unwrap_or("")).is_none() {
            fault(&format!("goods.{at}"), "choose something this market has");
        }
    }
    if step["do"] == "sell" && goods(market, step).is_empty() {
        fault("do", "nothing in this market can be sold back yet");
    }
    let most = step["amount"]["lit"].as_i64().unwrap_or(1);
    if step["choose"] == true && most > PICKED {
        fault("amount", "a player can pick up to 50 at once");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[derive(Default)]
    struct Purse {
        numbers: BTreeMap<&'static str, Held>,
        items: BTreeMap<&'static str, i64>,
    }

    impl Trader for Purse {
        fn held(&mut self, resource: &str) -> Result<Held, String> {
            self.numbers
                .get(resource)
                .copied()
                .ok_or(format!("no {resource}"))
        }
        fn copies(&mut self, item: &str) -> i64 {
            self.items.get(item).copied().unwrap_or(0)
        }
        fn number(&mut self, node: &Value) -> Result<i64, String> {
            Ok(node["lit"].as_i64().unwrap_or(0))
        }
        fn holds(&mut self, node: &Value) -> Result<bool, String> {
            Ok(node["lit"] == true)
        }
    }

    fn held(now: i64, most: i64) -> Held {
        Held {
            now,
            least: 0,
            most: Some(most),
        }
    }

    fn purse(rows: &[(&'static str, i64, i64)]) -> Purse {
        let numbers = rows
            .iter()
            .map(|(id, now, most)| (*id, held(*now, *most)))
            .collect();
        Purse {
            numbers,
            ..Purse::default()
        }
    }

    fn coins(good: Value, count: i64, selling: bool, who: &mut Purse) -> Option<(i64, i64, i64)> {
        let mut good = good;
        good["id"] = json!("ore");
        good["gives"] = json!([{"resource": "ore"}]);
        let market = json!({"id": "m", "pays": "coin", "goods": [good]});
        let found = deal(&market, &market["goods"][0], count, selling, who).unwrap()?;
        let coins = found.price.get("coin").copied().unwrap_or(0);
        Some((coins, found.stock, found.moved))
    }

    #[test]
    fn each_one_left_has_its_price_and_then_it_comes_from_further_off() {
        let ore = json!({"stock": "pit", "by": "pit", "steps": [5, 3, 1], "beyond": {"lit": 8}});
        let who = || purse(&[("coin", 50, 99), ("pit", 2, 3), ("ore", 0, 9)]);
        assert_eq!(coins(ore.clone(), 1, false, &mut who()), Some((3, 1, 0)));
        assert_eq!(coins(ore.clone(), 3, false, &mut who()), Some((16, 2, 0)));
        let mut near = ore.clone();
        near["beyond"] = Value::Null;
        assert_eq!(coins(near, 3, false, &mut who()), None);
        // Selling fills the stock, up to what it holds.
        let mut owner = who();
        owner.numbers.insert("ore", held(5, 9));
        assert_eq!(coins(ore.clone(), 1, true, &mut owner), Some((1, 1, 0)));
        assert_eq!(coins(ore, 2, true, &mut owner), None);
    }

    #[test]
    fn a_lot_keeps_its_price_and_the_next_one_pays_more() {
        let ore =
            |when: &str| json!({"by": "rate", "steps": [2, 3, 5], "reprice": when, "back": true});
        let who = |rate| purse(&[("coin", 9, 99), ("rate", rate, 9), ("ore", 5, 9)]);
        assert_eq!(coins(ore("all"), 2, false, &mut who(0)), Some((4, 0, 2)));
        assert_eq!(coins(ore("each"), 2, false, &mut who(0)), Some((5, 0, 2)));
        assert_eq!(coins(ore("each"), 1, false, &mut who(2)), Some((5, 0, 0)));
        // Bought and sold again, one by one, comes to nothing.
        assert_eq!(coins(ore("each"), 2, true, &mut who(2)), Some((5, 0, -2)));
        assert_eq!(coins(ore("all"), 2, true, &mut who(2)), Some((10, 0, -2)));
        let market = json!({"pays": "coin", "goods": [
            {"id": "ore", "gives": [{"resource": "ore"}], "by": "rate", "steps": [2, 3, 5]}]});
        let good = &market["goods"][0];
        // 2 and 3 are paid, and 5 more are not there.
        assert_eq!(most(&market, good, 9, false, &mut who(0)).unwrap(), 2);
    }

    #[test]
    fn one_choice_opens_the_next_and_shuts_its_sibling() {
        let good = |id: &str, more: Value| {
            let mut row = json!({"id": id, "gives": [{"resource": id}]});
            row.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            row
        };
        let market = json!({"id": "m", "goods": [
            good("mill", json!({})),
            good("sails", json!({"needs": ["mill"], "not_with": ["wheel"]})),
            good("wheel", json!({"needs": ["mill"]})),
        ]});
        let open = |own: &[(&'static str, i64, i64)]| -> Vec<String> {
            let mut all = vec![("mill", 0, 1), ("sails", 0, 1), ("wheel", 0, 1)];
            all.retain(|(id, _, _)| !own.iter().any(|row| row.0 == *id));
            let mut who = purse(&[all, own.to_vec()].concat());
            let goods = rows(&market, "goods");
            let goods = goods.filter(|row| most(&market, row, 1, false, &mut who).unwrap() == 1);
            goods.map(|row| text(row, "id").to_string()).collect()
        };
        assert_eq!(open(&[]), ["mill"]);
        assert_eq!(open(&[("mill", 1, 1)]), ["sails", "wheel"]);
        assert!(open(&[("mill", 1, 1), ("sails", 1, 1)]).is_empty());
        assert!(open(&[("mill", 1, 1), ("wheel", 1, 1)]).is_empty());
    }

    #[test]
    fn a_market_that_cannot_work_says_where() {
        let at = |goods: Value| -> Vec<String> {
            let book = json!({"resources": [{"id": "coin"}, {"id": "secret", "visibility": "gm"}],
                "markets": [{"id": "m", "goods": goods}]});
            let found = book_faults(&book).into_iter();
            found
                .map(|(at, _)| at.trim_start_matches("markets.0.").to_string())
                .collect()
        };
        let coin = json!([{"resource": "coin"}]);
        assert_eq!(at(json!([])), ["goods"]);
        assert!(at(json!([{"id": "a", "gives": coin}])).is_empty());
        assert_eq!(
            at(
                json!([{"id": "a", "gives": [{"item": "gone"}], "costs": [{}], "stock": "secret",
                "by": "gone", "beyond": {"lit": 1}, "reprice": "x", "needs": ["a"]}])
            ),
            [
                "goods.0.gives.0",
                "goods.0.costs.0.resource",
                "goods.0.stock",
                "goods.0.by",
                "goods.0.steps",
                "goods.0.steps",
                "goods.0.reprice",
                "goods.0.needs.0",
                "goods.0.needs"
            ]
        );
        // The last needs two that shut each other out.
        let three = json!([{"id": "a", "gives": coin, "not_with": ["b"]}, {"id": "b", "gives": coin},
            {"id": "c", "gives": coin, "needs": ["a", "b"]}]);
        assert_eq!(at(three), ["goods.2.needs"]);
        let circle = json!([{"id": "a", "gives": coin, "needs": ["b"]},
            {"id": "b", "gives": coin, "needs": ["a"]}]);
        assert_eq!(at(circle), ["goods.0.needs", "goods.1.needs"]);
    }
}
