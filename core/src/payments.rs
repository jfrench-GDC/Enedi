//! Ways to pay, and pots that several characters pay into.
//!
//! A `pay` step lists `ways`, each a bundle of costs. The payer chooses between
//! the ways they can afford, and the one they chose is read back like a graded
//! result. A `pot` holds what was set aside. It leaves a balance when it goes in,
//! so nobody can spend it twice. Until the pot is locked each can take their own
//! share back, and settling empties the pot, so it pays once.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// What a pot step does.
pub const DOES: [&str; 5] = ["add", "take_back", "return", "lock", "settle"];
/// The result of a payment that was not made.
pub const UNPAID: &str = "unpaid";

/// Where a book's values hold one character's share of a pot.
pub fn share(pot: &str, who: &str, resource: &str) -> Vec<Value> {
    vec![json!("pot"), json!(pot), json!(who), json!(resource)]
}

pub fn lock(pot: &str) -> Vec<Value> {
    vec![json!("pot-lock"), json!(pot)]
}

#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub who: String,
    pub resource: String,
    pub amount: i64,
}

/// What a pot holds, each character's share of each resource on its own row.
pub fn shares<'a>(
    values: impl IntoIterator<Item = (&'a String, &'a Value)>,
    pot: &str,
) -> Vec<Share> {
    let held = values
        .into_iter()
        .filter(|(key, _)| key.starts_with("[\"pot\""));
    let mut rows: Vec<Share> = held
        .filter_map(|(key, amount)| {
            let parts: Vec<String> = serde_json::from_str(key).ok()?;
            let [_, name, who, resource] = parts.try_into().ok()?;
            let amount = amount.as_i64().filter(|amount| *amount > 0)?;
            (name == pot).then_some(Share {
                who,
                resource,
                amount,
            })
        })
        .collect();
    rows.sort_by(|a, b| (&a.resource, &a.who).cmp(&(&b.resource, &b.who)));
    rows
}

pub fn total(shares: &[Share], resource: Option<&str>, who: Option<&str>) -> i64 {
    let mine = shares.iter().filter(|row| {
        resource.is_none_or(|name| name == row.resource) && who.is_none_or(|who| who == row.who)
    });
    mine.map(|row| row.amount).sum()
}

/// What goes back when a pot held more than its price: to whoever put in the most
/// first, and by name when two put in the same.
pub fn extra(shares: &[Share], price: &BTreeMap<String, i64>) -> Vec<Share> {
    let mut out = Vec::new();
    let names: BTreeSet<&String> = shares.iter().map(|row| &row.resource).collect();
    for name in names {
        let mut rows: Vec<&Share> = shares.iter().filter(|row| row.resource == *name).collect();
        rows.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.who.cmp(&b.who)));
        let held: i64 = rows.iter().map(|row| row.amount).sum();
        let mut left = held - price.get(name).copied().unwrap_or(0);
        for row in rows {
            let amount = left.clamp(0, row.amount);
            left -= amount;
            if amount > 0 {
                out.push(Share {
                    amount,
                    ..row.clone()
                });
            }
        }
    }
    out
}

/// The price of one way, with each resource added up.
pub fn price(
    costs: &Value,
    mut amount: impl FnMut(&Value) -> Result<i64, String>,
) -> Result<BTreeMap<String, i64>, String> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for cost in costs.as_array().into_iter().flatten() {
        let need = match &cost["amount"] {
            Value::Null => 1,
            node => amount(node)?.max(0),
        };
        let name = cost["resource"].as_str().unwrap_or("").to_string();
        let held = out.entry(name).or_default();
        *held = held.checked_add(need).ok_or("Total overflow")?;
    }
    Ok(out)
}

/// How a way reads on its button: what the author calls it, and what it costs.
pub fn said(way: &Value, price: &BTreeMap<String, i64>, resources: &Value) -> String {
    let parts = price.iter().filter(|(_, need)| **need > 0);
    let parts: Vec<String> = parts
        .map(|(id, need)| format!("{need} {}", resources[id]["label"].as_str().unwrap_or(id)))
        .collect();
    let parts = match parts.is_empty() {
        true => "nothing".to_string(),
        false => parts.join(" and "),
    };
    match way["label"].as_str().filter(|label| !label.is_empty()) {
        Some(label) => format!("{label} ({parts})"),
        None => parts,
    }
}

/// The results a payment can leave, for the rules that read it.
pub fn known_ways(step: &Value, known: &mut BTreeMap<String, String>) {
    let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) else {
        return;
    };
    let ways = step["ways"].as_array().into_iter().flatten();
    let mut ids: Vec<&str> = ways.filter_map(|way| way["id"].as_str()).collect();
    ids.push(UNPAID);
    known.insert(crate::contests::ledger(name), json!(ids).to_string());
}

type Faults = Vec<(String, String)>;

fn costs(rows: &Value, at: &str, out: &mut Faults) {
    for (index, cost) in rows.as_array().into_iter().flatten().enumerate() {
        if cost["resource"].as_str().unwrap_or("").is_empty() {
            out.push((
                format!("{at}.{index}.resource"),
                "choose what this costs".into(),
            ));
        }
    }
}

/// What is wrong with a `pay` or `pot` step, whatever its rules read.
pub fn faults(step: &Value, pots: &BTreeSet<&str>) -> Faults {
    let mut out = Faults::new();
    if step["op"] == "pay" {
        let ways = step["ways"].as_array().map_or(&[][..], Vec::as_slice);
        if ways.is_empty() {
            out.push(("ways".into(), "give at least one way to pay".into()));
        }
        let mut seen = BTreeSet::from([UNPAID]);
        for (at, way) in ways.iter().enumerate() {
            let id = way["id"].as_str().unwrap_or("");
            if id.is_empty() || !seen.insert(id) {
                let text = "give this way to pay a name of its own";
                out.push((format!("ways.{at}.id"), text.into()));
            }
            if !way["costs"].is_array() {
                out.push((format!("ways.{at}.costs"), "choose what this costs".into()));
            }
            costs(&way["costs"], &format!("ways.{at}.costs"), &mut out);
        }
        if !matches!(step["none"].as_str(), None | Some("refuse" | "skip")) {
            out.push(("none".into(), "say what happens when nobody can pay".into()));
        }
        return out;
    }
    let does = step["do"].as_str().unwrap_or("");
    let mut fault = |field: &str, text: &str| out.push((field.into(), text.into()));
    if !DOES.contains(&does) {
        fault("do", "choose what this does with the pot");
    }
    if !step["pot"].as_str().is_some_and(|pot| pots.contains(pot)) {
        fault("pot", "choose a pot this book has");
    }
    if does == "add" && step["resource"].as_str().unwrap_or("").is_empty() {
        fault("resource", "choose what goes into the pot");
    }
    if !step["target"].is_null() && !matches!(does, "add" | "settle") {
        fault("target", "this changes nobody's balance but the pot's own");
    }
    if does == "settle" && step["target"].is_object() {
        fault("target", "a pot is paid out to one character");
    }
    if !matches!(step["extra"].as_str(), None | Some("spend" | "return")) {
        fault("extra", "say what happens to what is left over");
    }
    costs(&step["costs"], "costs", &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(who: &str, resource: &str, amount: i64) -> Share {
        let (who, resource) = (who.to_string(), resource.to_string());
        Share {
            who,
            resource,
            amount,
        }
    }

    #[test]
    fn a_pot_is_read_out_of_the_books_values() {
        let key = |parts: Vec<Value>| crate::offers::py_key(&parts);
        let values = json!({
            (key(share("fund", "bo", "coin"))): 2, (key(share("fund", "ada", "coin"))): 1,
            (key(share("fund", "cy", "coin"))): 0, (key(share("other", "ada", "coin"))): 9,
            (key(lock("fund"))): 1, (key(vec![json!("ada"), json!("coin")])): 5,
        });
        let held = shares(values.as_object().unwrap(), "fund");
        assert_eq!(held, [row("ada", "coin", 1), row("bo", "coin", 2)]);
        assert_eq!(total(&held, Some("coin"), None), 3);
        assert_eq!(total(&held, None, Some("bo")), 2);
        assert_eq!(total(&held, Some("wood"), None), 0);
    }

    #[test]
    fn what_is_over_goes_back_to_whoever_put_in_the_most() {
        let held = [
            row("ada", "coin", 2),
            row("bo", "coin", 4),
            row("bo", "wood", 1),
        ];
        let price = BTreeMap::from([("coin".to_string(), 1)]);
        let back = extra(&held, &price);
        assert_eq!(
            back,
            [
                row("bo", "coin", 4),
                row("ada", "coin", 1),
                row("bo", "wood", 1)
            ]
        );
        let dear = BTreeMap::from([("coin".to_string(), 6), ("wood".to_string(), 1)]);
        assert!(extra(&held, &dear).is_empty());
    }

    #[test]
    fn a_way_says_what_it_costs() {
        let way = json!({"id": "a", "label": "In kind", "costs": [
            {"resource": "wood", "amount": 2}, {"resource": "coin"}, {"resource": "wood"}]});
        let price = price(&way["costs"], |node| Ok(node.as_i64().unwrap())).unwrap();
        let named = json!({"wood": {"label": "Wood"}, "coin": {"label": "Coin"}});
        assert_eq!(said(&way, &price, &named), "In kind (1 Coin and 3 Wood)");
        assert_eq!(said(&json!({}), &BTreeMap::new(), &named), "nothing");
    }

    #[test]
    fn a_payment_or_a_pot_says_what_is_missing() {
        let pots = BTreeSet::from(["fund"]);
        let at = |step: Value| -> Vec<String> {
            faults(&step, &pots).into_iter().map(|(at, _)| at).collect()
        };
        assert_eq!(at(json!({"op": "pay"})), ["ways"]);
        let twice = json!({"id": "a", "costs": []});
        assert_eq!(
            at(json!({"op": "pay", "ways": [twice, twice]})),
            ["ways.1.id"]
        );
        let free = json!({"op": "pay", "ways": [{"id": "unpaid", "costs": [{}]}]});
        assert_eq!(at(free), ["ways.0.id", "ways.0.costs.0.resource"]);
        assert_eq!(
            at(json!({"op": "pot", "do": "add", "pot": "gone"})),
            ["pot", "resource"]
        );
        assert!(at(json!({"op": "pot", "do": "settle", "pot": "fund"})).is_empty());
    }
}
