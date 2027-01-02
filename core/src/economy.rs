//! Making, spending and running short.
//!
//! A `provide` step goes through characters in an order the author chose. Each
//! of them uses something up, gets something for it, or both, as many times as
//! it wants and while there is enough. So one step is a harvest, a wage, a feast
//! or the upkeep of an army. What is shared is used up as it goes round, and
//! what somebody makes is there for whoever comes after them.
//!
//! The step keeps two lists: who was served and how often, and who went short
//! and by how much. A later step can act on either of them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// How a `provide` step goes on when there is not enough for everyone. The
/// first in line gets all it can, they take one each in turn, only those who can
/// have all they want get any, or nobody does unless everybody can.
pub const SHARES: [&str; 4] = ["first", "turns", "full", "everyone"];
/// What becomes of something made when its keeper has no room for it.
pub const FULL: [&str; 2] = ["lose", "stop"];
/// Who comes first among equals.
pub const TIES: [&str; 2] = ["first", "chance"];
/// What becomes of what does not divide evenly: it stays where it is, those who
/// were rounded down the most get one more, or the first in line do.
pub const RESTS: [&str; 3] = ["keep", "largest", "first"];
pub const KEYS: [&str; 14] = [
    "from", "without", "where", "by", "order", "ties", "times", "total", "rest", "takes", "gives",
    "how", "full", "as",
];
/// The most often anyone can be served when they take it in turns.
pub const MOST_TURNS: i64 = 10_000;

/// The name that holds who went short, next to who was served.
pub fn short(name: &str) -> String {
    format!("{name}.short")
}

/// What one of them wants: how often, and what each time changes. The changes
/// name a balance, with what it loses and what it gains.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ask {
    pub times: i64,
    pub changes: BTreeMap<String, (i64, i64)>,
}

impl Ask {
    /// How often this can still happen, up to `want`.
    fn fits(&self, stock: &BTreeMap<String, Stock>, want: i64, stops: bool) -> i64 {
        let mut most = want;
        for (name, (takes, gives)) in &self.changes {
            let Some(stock) = stock.get(name) else {
                return 0;
            };
            if *takes > stock.left {
                return 0;
            }
            if takes > gives {
                most = most.min((stock.left - takes) / (takes - gives) + 1);
            }
            if let Some(room) = stock.room.filter(|_| stops && gives > takes) {
                most = most.min(room / (gives - takes));
            }
        }
        most
    }

    fn happens(&self, stock: &mut BTreeMap<String, Stock>, times: i64) {
        for (name, (takes, gives)) in &self.changes {
            let Some(stock) = stock.get_mut(name) else {
                continue;
            };
            let change = gives.saturating_sub(*takes).saturating_mul(times);
            let change = change.min(stock.room.unwrap_or(i64::MAX));
            stock.left = stock.left.saturating_add(change);
            stock.room = stock.room.map(|room| room.saturating_sub(change));
        }
    }
}

/// What a balance still has to give, and how much more it can hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stock {
    pub left: i64,
    pub room: Option<i64>,
}

/// Serve everyone in line. Gives back who is served how often, in the order it
/// happens, so that one place in the line can come up more than once.
pub fn serve(
    asks: &[Ask],
    mut stock: BTreeMap<String, Stock>,
    how: &str,
    stops: bool,
) -> Result<Vec<(usize, i64)>, String> {
    let mut served = vec![];
    if how == "turns" {
        if asks.iter().any(|ask| ask.times > MOST_TURNS) {
            return Err("That is too much to hand out one at a time".into());
        }
        let mut open: Vec<usize> = (0..asks.len()).filter(|at| asks[*at].times > 0).collect();
        let mut got = vec![0; asks.len()];
        loop {
            let before = served.len();
            for at in &open {
                // Somebody passed over can be served later, from what others made.
                if asks[*at].fits(&stock, 1, stops) > 0 {
                    asks[*at].happens(&mut stock, 1);
                    served.push((*at, 1));
                    got[*at] += 1;
                }
            }
            open.retain(|at| asks[*at].times > got[*at]);
            if served.len() == before {
                break;
            }
        }
        return Ok(served);
    }
    for (at, ask) in asks.iter().enumerate() {
        let times = ask.fits(&stock, ask.times, stops);
        if times < ask.times {
            match how {
                "everyone" => return Ok(vec![]),
                "full" => continue,
                _ => {}
            }
        }
        if times > 0 {
            ask.happens(&mut stock, times);
            served.push((at, times));
        }
    }
    Ok(served)
}

/// Divide a whole by how much each of them counts for. Nobody gets a part of one,
/// so the author says where the rest goes.
pub fn split(total: i64, counts: &[i64], rest: &str) -> Vec<i64> {
    let whole = i128::from(total.max(0));
    let counts: Vec<i128> = counts.iter().map(|n| i128::from((*n).max(0))).collect();
    let sum: i128 = counts.iter().sum();
    if sum == 0 {
        return vec![0; counts.len()];
    }
    // Each share is at most the whole, so it fits.
    let mut shares: Vec<i64> = (counts.iter())
        .map(|count| (whole * count / sum) as i64)
        .collect();
    let mut line: Vec<usize> = (0..counts.len()).filter(|at| counts[*at] > 0).collect();
    match rest {
        "largest" => line.sort_by_key(|at| std::cmp::Reverse(whole * counts[*at] % sum)),
        "first" => {}
        _ => return shares,
    }
    let over = total.max(0) - shares.iter().sum::<i64>();
    for at in line.into_iter().take(over as usize) {
        shares[at] += 1;
    }
    shares
}

/// What is wrong with a `provide` step, whatever its rules read. `others` says
/// whether a balance can be changed for somebody else.
pub fn faults(step: &Value, others: impl Fn(&str) -> Option<bool>) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut fault = |field: &str, text: &str| out.push((field.to_string(), text.to_string()));
    for (field, allowed, text) in [
        (
            "how",
            &SHARES[..],
            "say who gets it when there is too little",
        ),
        ("full", &FULL[..], "say what happens when there is no room"),
        ("rest", &RESTS[..], "say where the rest goes"),
    ] {
        let given = &step[field];
        if !given.is_null() && !given.as_str().is_some_and(|name| allowed.contains(&name)) {
            fault(field, text);
        }
    }
    if step["ties"]
        .as_str()
        .is_some_and(|ties| !TIES.contains(&ties))
    {
        fault("ties", "say who comes first among equals");
    }
    let alone = crate::selection::sources(&step["from"]) == ["self"];
    let mut changed = false;
    for field in ["takes", "gives"] {
        for (at, row) in step[field].as_array().into_iter().flatten().enumerate() {
            changed = true;
            let path = format!("{field}.{at}.resource");
            match others(row["resource"].as_str().unwrap_or("")) {
                None => fault(&path, "choose what is used up or made"),
                Some(false) if !alone => fault(
                    &path,
                    "let other players change this number, or choose one the table shares",
                ),
                _ => {}
            }
        }
    }
    if !changed {
        fault("takes", "choose what each of them uses up or gets");
    }
    out
}

/// What each of them wants of one thing, when a thing is named more than once.
pub fn add(changes: &mut BTreeMap<String, (i64, i64)>, name: &str, takes: i64, gives: i64) {
    let held = changes.entry(name.to_string()).or_default();
    held.0 = held.0.saturating_add(takes);
    held.1 = held.1.saturating_add(gives);
}

/// The words the table hears about who went short.
pub fn told(event: &Value, name: &impl Fn(&str) -> String) -> Option<String> {
    let rows = event["payload"]["short"].as_array()?;
    let seats: BTreeSet<&str> = rows.iter().filter_map(Value::as_str).collect();
    let mut rows = rows.iter().filter_map(Value::as_str);
    let names: Vec<String> = rows.by_ref().map(name).collect();
    if seats.is_empty() {
        return None;
    }
    let label = event["payload"]["label"].as_str().unwrap_or("");
    let of = match label.is_empty() {
        true => String::new(),
        false => format!("{label}: "),
    };
    Some(format!("{of}there is not enough for {}.", listed(&names)))
}

fn listed(names: &[String]) -> String {
    match names {
        [one] => one.clone(),
        [all @ .., last] => format!("{} and {last}", all.join(", ")),
        [] => String::new(),
    }
}

/// What the table hears of a step: who wanted more than they got.
pub fn event(step: &Value, procedure: Value, short: &[String]) -> Value {
    json!({"id": "went_short", "for": "table", "procedure": procedure,
        "payload": {"label": step["label"].as_str().unwrap_or(""), "short": short}})
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(times: i64, changes: &[(&str, i64, i64)]) -> Ask {
        let changes = changes
            .iter()
            .map(|(name, a, b)| (name.to_string(), (*a, *b)));
        Ask {
            times,
            changes: changes.collect(),
        }
    }

    fn stock(rows: &[(&str, i64, Option<i64>)]) -> BTreeMap<String, Stock> {
        let rows = rows.iter().map(|(name, left, room)| {
            let (left, room) = (*left, *room);
            (name.to_string(), Stock { left, room })
        });
        rows.collect()
    }

    fn eat(wants: &[i64], left: i64, how: &str) -> Vec<(usize, i64)> {
        let asks: Vec<Ask> = wants.iter().map(|n| ask(*n, &[("food", 1, 0)])).collect();
        serve(&asks, stock(&[("food", left, None)]), how, false).unwrap()
    }

    #[test]
    fn what_there_is_goes_round_the_way_the_author_says() {
        assert_eq!(eat(&[2, 1, 1], 3, "first"), [(0, 2), (1, 1)]);
        assert_eq!(eat(&[3, 1, 1], 3, "turns"), [(0, 1), (1, 1), (2, 1)]);
        assert_eq!(eat(&[3, 1], 3, "turns"), [(0, 1), (1, 1), (0, 1)]);
        assert_eq!(eat(&[4, 1, 2], 3, "full"), [(1, 1), (2, 2)]);
        assert_eq!(eat(&[2, 2], 3, "everyone"), []);
        assert_eq!(eat(&[2, 1], 3, "everyone"), [(0, 2), (1, 1)]);
        assert_eq!(eat(&[0, 0], 3, "turns"), []);
    }

    #[test]
    fn what_one_makes_is_there_for_the_next() {
        let mine = ask(2, &[("ore", 0, 1)]);
        let forge = ask(3, &[("ore", 1, 0), ("iron", 0, 1)]);
        let held = || stock(&[("ore", 0, None), ("iron", 0, Some(1))]);
        let asks = [mine.clone(), forge.clone()];
        assert_eq!(
            serve(&asks, held(), "first", false).unwrap(),
            [(0, 2), (1, 2)]
        );
        // With no room for what it makes it uses nothing up either.
        assert_eq!(
            serve(&asks, held(), "first", true).unwrap(),
            [(0, 2), (1, 1)]
        );
        assert_eq!(
            serve(&[forge, mine], held(), "first", false).unwrap(),
            [(1, 2)]
        );
    }

    #[test]
    fn somebody_passed_over_is_served_once_there_is_more() {
        let forge = ask(1, &[("ore", 1, 0)]);
        let mine = ask(1, &[("ore", 0, 1)]);
        let held = stock(&[("ore", 0, None)]);
        assert_eq!(
            serve(&[forge, mine], held, "turns", false).unwrap(),
            [(1, 1), (0, 1)]
        );
    }

    #[test]
    fn using_and_making_the_same_thing_needs_it_first() {
        let seed = ask(5, &[("grain", 2, 3)]);
        let run = |left| {
            serve(
                std::slice::from_ref(&seed),
                stock(&[("grain", left, None)]),
                "first",
                false,
            )
        };
        assert_eq!(run(1).unwrap(), []);
        assert_eq!(run(2).unwrap(), [(0, 5)]);
        let mill = ask(5, &[("grain", 3, 2)]);
        let run = serve(&[mill], stock(&[("grain", 5, None)]), "first", false);
        assert_eq!(run.unwrap(), [(0, 3)]);
        let many = ask(MOST_TURNS + 1, &[("grain", 0, 1)]);
        assert!(serve(&[many], stock(&[("grain", 0, None)]), "turns", false).is_err());
    }

    #[test]
    fn a_whole_is_divided_and_the_author_says_where_the_rest_goes() {
        let seven = |rest: &str| split(7, &[3, 2, 1], rest);
        assert_eq!(seven("keep"), [3, 2, 1]);
        assert_eq!(seven("first"), [4, 2, 1]);
        assert_eq!(split(7, &[1, 1, 3], "keep"), [1, 1, 4]);
        assert_eq!(split(7, &[1, 1, 3], "first"), [2, 1, 4]);
        // 1.4, 1.4 and 4.2: the first two were rounded down the most.
        assert_eq!(split(8, &[1, 1, 3], "largest"), [2, 1, 5]);
        assert_eq!(split(5, &[0, 1, 1], "first"), [0, 3, 2]);
        assert_eq!(split(5, &[0, 0], "first"), [0, 0]);
        assert_eq!(split(-5, &[1, 1], "largest"), [0, 0]);
        let most = i64::MAX;
        assert_eq!(split(most, &[most, 0], "keep"), [most, 0]);
    }

    #[test]
    fn a_step_says_what_is_missing() {
        let at = |step: Value| -> Vec<String> {
            let others = |id: &str| match id {
                "store" => Some(true),
                "coin" => Some(false),
                _ => None,
            };
            faults(&step, others)
                .into_iter()
                .map(|(at, _)| at)
                .collect()
        };
        assert_eq!(at(json!({"from": "everyone"})), ["takes"]);
        let coin = json!([{"resource": "coin"}]);
        assert_eq!(
            at(json!({"from": "everyone", "gives": coin})),
            ["gives.0.resource"]
        );
        assert!(at(json!({"from": "self", "gives": coin})).is_empty());
        let odd = json!({"from": "everyone", "how": "x", "full": "x", "ties": "x",
            "takes": [{"resource": "gone"}, {"resource": "store"}]});
        assert_eq!(at(odd), ["how", "full", "ties", "takes.0.resource"]);
    }

    #[test]
    fn the_table_hears_who_went_short() {
        let name = |seat: &str| seat.to_uppercase();
        let said = |label: &str, short: &[&str]| {
            let short: Vec<String> = short.iter().map(|seat| seat.to_string()).collect();
            told(
                &event(&json!({ "label": label }), Value::Null, &short),
                &name,
            )
        };
        let words = "Winter: there is not enough for A, B and C.";
        assert_eq!(said("Winter", &["a", "b", "c"]).unwrap(), words);
        assert_eq!(said("", &["a"]).unwrap(), "there is not enough for A.");
        assert_eq!(said("Winter", &[]), None);
    }
}
