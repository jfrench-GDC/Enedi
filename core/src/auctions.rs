//! Auctions: who bids, what a bid may be, and who pays what.
//!
//! An `auction` step asks the seats its `ask` names. Bids rise in turn, a price
//! falls until somebody takes it, or everyone bids in secret through
//! [`crate::commitments`]. This file holds the open auctions while they wait and
//! settles all three. What a seat could pay is known only to that seat.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

pub const STYLES: [&str; 3] = ["rising", "sealed", "falling"];
/// What the winner pays, or everyone.
pub const PRICES: [&str; 3] = ["own", "second", "all"];
/// Who wins when the highest sealed bids are the same.
pub const TIES: [&str; 2] = ["first", "nobody"];
pub const MOST_ROUNDS: i64 = 20;
/// The answers an auction leaves behind, for steps that act on who gave them.
pub const WON: &str = "won";
pub const LOST: &str = "lost";

const PASS: &str = "Pass";
const STALE: &str = "That decision is no longer open";

/// The numbers an author gave, worked out as the auction opens.
#[derive(Clone, Copy, Debug)]
pub struct Terms {
    pub from: i64,
    pub raise: i64,
    pub reserve: i64,
}

pub fn style(step: &Value) -> &str {
    step["style"].as_str().unwrap_or(STYLES[0])
}

fn names(node: &Value) -> impl Iterator<Item = &str> {
    node.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn int(node: &Value) -> i64 {
    node.as_i64().unwrap_or(0)
}

/// A new open auction. `line` is who bids, in order, and `most` what each can pay.
pub fn opened(step: &Value, line: &[String], most: Map<String, Value>, terms: Terms) -> Value {
    let falling = style(step) == "falling";
    json!({
        "style": style(step), "line": line, "most": most, "out": [], "at": 0, "round": 0,
        "rounds": step["rounds"], "back": step["back"] == true, "high": null, "bids": {},
        "price": if falling { terms.from } else { terms.from.max(1) },
        "raise": terms.raise.max(1), "reserve": terms.reserve.max(1), "moves": 0,
        "over": line.is_empty() || (falling && terms.from < terms.reserve.max(1)),
    })
}

/// The seat whose bid it is.
pub fn bidder(auction: &Value) -> Option<&str> {
    let open = auction["over"] != true;
    let at = int(&auction["at"]) as usize;
    open.then(|| auction["line"][at].as_str()).flatten()
}

fn lowest(auction: &Value) -> i64 {
    match auction["high"].is_object() {
        true => int(&auction["high"]["bid"]).saturating_add(int(&auction["raise"])),
        false => int(&auction["price"]),
    }
}

/// What the seat in front may press.
pub fn offers(pause: &Value, seat: &str, decision: &str) -> Vec<Value> {
    let auction = &pause["auction"];
    if bidder(auction) != Some(seat) {
        return vec![];
    }
    let id = |press: &str| format!("answer-{decision}-s{}-{press}", int(&auction["moves"]));
    let most = int(&auction["most"][seat]);
    let prompt = pause["prompt"].as_str().filter(|words| !words.is_empty());
    let mut found = vec![];
    if auction["style"] == "falling" {
        let price = int(&auction["price"]);
        if price <= most {
            found.push(json!({"id": id("take"), "label": format!("Take it for {price}")}));
        }
    } else if lowest(auction) <= most {
        let from = lowest(auction);
        let lead = match auction["high"].is_object() {
            true => format!(". The highest bid is {}", auction["high"]["bid"]),
            false => String::new(),
        };
        let asks = prompt.unwrap_or("Your bid");
        found.push(
            json!({"id": id("write"), "label": format!("{asks} ({from} to {most}){lead}"),
            "write": from.to_string().len().max(most.to_string().len()),
            "number": {"from": from, "to": most}}),
        );
    }
    found.push(json!({"id": id("pass"), "label": PASS}));
    found
}

/// Take one bid or pass. Gives back the auction as it then stands, and what the
/// table hears.
pub fn take(auction: &Value, seat: &str, choice: &Value) -> Result<(Value, String), String> {
    if bidder(auction) != Some(seat) {
        return Err("Wrong seat".into());
    }
    if choice["at"]
        .as_i64()
        .is_some_and(|at| at != int(&auction["moves"]))
    {
        return Err(STALE.into());
    }
    let falling = auction["style"] == "falling";
    let most = int(&auction["most"][seat]);
    let mut next = auction.clone();
    next["moves"] = json!(int(&auction["moves"]) + 1);
    // A saved test names a pass as it names any other answer.
    let named = choice["option"].as_str();
    let said = match choice["do"].as_str().or(named) {
        Some("pass") => {
            if auction["back"] != true {
                if let Some(out) = next["out"].as_array_mut() {
                    out.push(json!(seat));
                }
            }
            PASS.to_string()
        }
        Some("take") if falling => {
            let price = int(&auction["price"]);
            if price > most {
                return Err("You cannot pay that".into());
            }
            next["bids"][seat] = json!(price);
            next["high"] = json!({"seat": seat, "bid": price});
            next["over"] = json!(true);
            return Ok((next, price.to_string()));
        }
        None if !falling => {
            let bid = match choice["text"].as_str() {
                Some(words) => words.trim().parse::<i64>().ok(),
                None => choice["option"].as_i64().or(choice["value"].as_i64()),
            };
            let from = lowest(auction);
            let bid = bid
                .filter(|bid| (from..=most).contains(bid))
                .ok_or_else(|| match from > most {
                    true => "You cannot pay more than the highest bid".to_string(),
                    false => format!("Choose a number from {from} to {most}"),
                })?;
            next["bids"][seat] = json!(bid);
            next["high"] = json!({"seat": seat, "bid": bid});
            bid.to_string()
        }
        _ => return Err("Unknown option".into()),
    };
    advance(&mut next);
    Ok((next, said))
}

/// Go to the next seat that still bids, or end.
fn advance(auction: &mut Value) {
    let line: Vec<String> = names(&auction["line"]).map(str::to_string).collect();
    let out: Vec<String> = names(&auction["out"]).map(str::to_string).collect();
    let falling = auction["style"] == "falling";
    // Once round the table meets every seat there is.
    for _ in 0..=line.len() {
        let at = int(&auction["at"]) as usize + 1;
        auction["at"] = json!(at % line.len().max(1));
        if at >= line.len() {
            let round = int(&auction["round"]) + 1;
            auction["round"] = json!(round);
            if falling {
                let price = int(&auction["price"]) - int(&auction["raise"]);
                auction["price"] = json!(price);
                auction["over"] = json!(price < int(&auction["reserve"]));
                // A lower price is a new question, so everyone hears it.
                auction["out"] = json!([]);
                return;
            }
            let last = auction["rounds"].as_i64().is_some_and(|last| round >= last);
            // A whole round without a bid ends it too.
            if last || auction["high"].is_null() {
                break;
            }
        }
        let seat = &line[int(&auction["at"]) as usize];
        if auction["high"]["seat"] == *seat {
            break;
        }
        if falling || !out.contains(seat) {
            return;
        }
    }
    auction["over"] = json!(true);
}

/// How an auction ended.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sale {
    pub winner: Option<String>,
    pub price: i64,
    pub pays: BTreeMap<String, i64>,
}

/// Who won and what each seat pays. `bids` is every seat's best bid, in the order
/// they sit.
pub fn settle(step: &Value, bids: &[(String, i64)], reserve: i64) -> Sale {
    let reserve = reserve.max(1);
    let mut line: Vec<&(String, i64)> = bids.iter().filter(|(_, bid)| *bid > 0).collect();
    // The sort keeps seats with one bid in the order they sit.
    line.sort_by_key(|(_, bid)| -bid);
    let mut sale = Sale::default();
    let price = step["price"].as_str().unwrap_or(PRICES[0]);
    if let Some((seat, bid)) = line.first().filter(|(_, bid)| *bid >= reserve) {
        let second = line.get(1).map_or(0, |(_, bid)| *bid);
        if second != *bid || step["tie"] != "nobody" {
            sale.winner = Some(seat.clone());
            sale.price = match price {
                "second" => second.max(reserve),
                _ => *bid,
            };
            sale.pays.insert(seat.clone(), sale.price);
        }
    }
    // A lot that stays unsold costs nobody anything.
    if price == "all" && sale.winner.is_some() {
        sale.pays = line.into_iter().cloned().collect();
    }
    sale
}

/// Every seat's best bid in an open auction that has ended.
pub fn bids(auction: &Value) -> Vec<(String, i64)> {
    names(&auction["line"])
        .map(|seat| (seat.to_string(), int(&auction["bids"][seat])))
        .collect()
}

/// What a stand-in does when an author tries a rule with nobody at the table. It
/// bids as little as it can, once.
pub fn stand_in(auction: &Value, seat: &str) -> Value {
    let most = int(&auction["most"][seat]);
    if auction["style"] == "falling" && int(&auction["price"]) <= most {
        return json!({"do": "take", "actor": seat});
    }
    if auction["style"] != "falling" && auction["high"].is_null() && lowest(auction) <= most {
        return json!({"option": lowest(auction), "actor": seat});
    }
    json!({"do": "pass", "actor": seat})
}

/// Take out what the other seats could pay.
pub fn hide(pause: &mut Value, seat: &str) {
    // Reading through an index would leave an empty auction in every question.
    let most = pause.pointer_mut("/auction/most");
    if let Some(most) = most.and_then(Value::as_object_mut) {
        most.retain(|name, _| name == seat);
    }
}

/// The expressions of an auction and whether each has to be there.
pub fn numbers(step: &Value) -> Vec<(&'static str, bool)> {
    let style = style(step);
    vec![
        ("from", style == "falling"),
        ("raise", false),
        ("reserve", false),
        ("most", step["resource"].is_null()),
    ]
}

/// What is wrong with an auction, and where.
pub fn faults(step: &Value, resources: impl Fn(&str) -> bool) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name this auction so later steps can read who won");
    }
    if !step["ask"].is_object() {
        fault("ask", "choose who can bid");
    }
    let known = |node: &Value, names: &[&str]| {
        node.is_null() || node.as_str().is_some_and(|name| names.contains(&name))
    };
    if !known(&step["style"], &STYLES) {
        fault("style", "choose how players bid");
    }
    if !known(&step["price"], &PRICES) {
        fault("price", "choose what the winner pays");
    }
    if !known(&step["tie"], &TIES) {
        fault("tie", "choose who wins when two bids are the same");
    }
    let style = style(step);
    if style != "sealed" && step["price"] == "second" {
        fault("price", "only a secret auction has a second highest bid");
    }
    if style != "sealed" && !step["tie"].is_null() {
        fault("tie", "only secret bids can be the same");
    }
    if style != "rising" && !(step["rounds"].is_null() && step["back"].is_null()) {
        let field = if step["rounds"].is_null() {
            "back"
        } else {
            "rounds"
        };
        fault(field, "only rising bids go round the table");
    }
    let rounds = step["rounds"].as_i64();
    if !step["rounds"].is_null() && rounds.is_none_or(|n| !(1..=MOST_ROUNDS).contains(&n)) {
        fault("rounds", "bids go round from 1 to 20 times");
    }
    if !step["back"].is_null() && !step["back"].is_boolean() {
        fault("back", "this is on or off");
    }
    match step["resource"].as_str() {
        Some(id) if !resources(id) => {
            fault("resource", "bids are paid from a value each player has")
        }
        None if !step["resource"].is_null() => fault("resource", "choose what bids are paid from"),
        None if step["price"] == "all" => fault("price", "choose what bids are paid from first"),
        _ => {}
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(step: &Value, most: [i64; 3], terms: [i64; 3]) -> Value {
        let line = ["a", "b", "c"].map(String::from);
        let most = line.iter().cloned().zip(most.map(Value::from)).collect();
        let [from, raise, reserve] = terms;
        let terms = Terms {
            from,
            raise,
            reserve,
        };
        opened(step, &line, most, terms)
    }

    /// Play presses like `a5` and `bp`, and say who leads when it is over.
    fn run(mut auction: Value, presses: &str) -> String {
        for press in presses.split_whitespace() {
            let (seat, does) = press.split_at(1);
            let choice = match does {
                "p" => json!({"do": "pass"}),
                "t" => json!({"do": "take"}),
                bid => json!({"text": bid}),
            };
            match take(&auction, seat, &choice) {
                Ok((next, _)) => auction = next,
                Err(why) => return format!("{press}: {why}"),
            }
        }
        match bidder(&auction) {
            Some(seat) => format!("{seat} to bid"),
            None => match auction["high"]["seat"].as_str() {
                Some(seat) => format!("{seat} {}", auction["high"]["bid"]),
                None => "unsold".into(),
            },
        }
    }

    #[test]
    fn bids_rise_until_everyone_else_has_passed() {
        let open = || table(&json!({}), [9, 9, 6], [2, 2, 0]);
        assert_eq!(run(open(), "a2 b4"), "c to bid");
        assert_eq!(run(open(), "a2 b4 cp a6 bp"), "a 6");
        assert_eq!(run(open(), "ap bp cp"), "unsold");
        assert_eq!(run(open(), "ap bp c2"), "c 2");
        assert_eq!(run(open(), "a2 b3"), "b3: Choose a number from 4 to 9");
        assert_eq!(
            run(open(), "a2 b6 c9"),
            "c9: You cannot pay more than the highest bid"
        );
        assert_eq!(run(open(), "b2"), "b2: Wrong seat");
    }

    #[test]
    fn passing_and_rounds_go_as_the_author_says() {
        let back = table(&json!({"back": true}), [9, 9, 9], [1, 1, 0]);
        assert_eq!(run(back.clone(), "ap b1 c2"), "a to bid");
        assert_eq!(run(back, "ap b1 c2 a3 bp cp"), "a 3");
        let out = table(&json!({}), [9, 9, 9], [1, 1, 0]);
        assert_eq!(run(out, "ap b1 c2"), "b to bid");
        let once = table(&json!({"rounds": 1}), [9, 9, 9], [1, 1, 0]);
        assert_eq!(run(once, "a1 bp c2"), "c 2");
    }

    #[test]
    fn a_falling_price_stops_at_the_reserve() {
        let step = json!({"style": "falling"});
        let open = || table(&step, [3, 9, 9], [5, 2, 2]);
        assert_eq!(run(open(), "at"), "at: You cannot pay that");
        assert_eq!(run(open(), "ap bp cp at"), "a 3");
        assert_eq!(run(open(), "ap bp cp ap bp cp"), "unsold");
        assert_eq!(run(open(), "ap bt"), "b 5");
    }

    #[test]
    fn a_sale_is_settled_as_the_author_says() {
        let bids = |rows: [i64; 3]| -> Vec<_> {
            ["a", "b", "c"]
                .map(String::from)
                .into_iter()
                .zip(rows)
                .collect()
        };
        let pays = |step: Value, rows, reserve| {
            let sale = settle(&step, &bids(rows), reserve);
            (sale.winner.unwrap_or_default(), json!(sale.pays))
        };
        assert_eq!(pays(json!({}), [5, 7, 0], 0), ("b".into(), json!({"b": 7})));
        let second = json!({"price": "second"});
        assert_eq!(
            pays(second.clone(), [5, 7, 0], 0),
            ("b".into(), json!({"b": 5}))
        );
        assert_eq!(pays(second, [0, 7, 0], 3), ("b".into(), json!({"b": 3})));
        let all = json!({"price": "all"});
        assert_eq!(
            pays(all, [5, 7, 0], 0),
            ("b".into(), json!({"a": 5, "b": 7}))
        );
        let all = json!({"price": "all", "tie": "nobody"});
        for (rows, reserve) in [([5, 7, 0], 8), ([5, 7, 7], 0)] {
            let unsold = (String::new(), json!({}));
            assert_eq!(pays(all.clone(), rows, reserve), unsold);
        }
        assert_eq!(pays(json!({}), [5, 7, 7], 0).0, "b");
        assert_eq!(
            pays(json!({"tie": "nobody"}), [5, 7, 7], 0),
            (String::new(), json!({}))
        );
        assert_eq!(pays(json!({}), [5, 7, 0], 8).0, "");
    }
}
