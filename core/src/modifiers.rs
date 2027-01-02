//! Numbers and permissions that are worked out each time they are read.
//!
//! A `derived` value starts from a base. Each `modifiers` row changes one of
//! them, in the order the author listed the rows, for as long as its `when` rule
//! holds. So a change lasts exactly as long as its source does, and nothing has
//! to be undone when the source goes. A row can also switch other rows off. A
//! step that stores the value keeps what it was at that moment.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// What a row does to a number.
pub const NUMBER: [&str; 6] = ["add", "multiply", "divide", "set", "at_least", "at_most"];
/// What a row does to a permission.
pub const PERMISSION: [&str; 2] = ["allow", "forbid"];
/// The row that switches others off.
pub const SUPPRESS: &str = "suppress";
/// Which of two rows wins when one allows what the other forbids.
pub const WINS: [&str; 3] = ["forbid", "allow", "last"];
pub const DERIVED_KEYS: &[&str] = &["id", "label", "type", "base", "wins", "min", "max", "shown"];
pub const MODIFIER_KEYS: &[&str] = &["id", "label", "on", "do", "by", "when", "of", "group"];

const PREFIX: &str = "derived.";

/// A derived value, and each row that shaped it.
#[derive(Debug)]
pub struct Worked {
    pub value: Value,
    /// The base, then what each row that counted made of it.
    pub steps: Vec<Value>,
}

/// Works out a number, or a yes or no when the flag is set.
pub type Read<'a> = dyn FnMut(&Value, bool) -> Result<Value, String> + 'a;

thread_local! {
    /// What is being worked out now. A book that is still a draft can hold a ring.
    static OPEN: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

struct Opened;

impl Opened {
    fn new(id: &str) -> Result<Self, String> {
        OPEN.with_borrow_mut(|open| {
            if open.iter().any(|one| one == id) {
                return Err(format!("{id} is worked out from itself"));
            }
            open.push(id.to_string());
            Ok(Self)
        })
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        OPEN.with_borrow_mut(|open| {
            open.pop();
        });
    }
}

fn rows<'a>(document: &'a Value, group: &str) -> &'a [Value] {
    document[group].as_array().map_or(&[], Vec::as_slice)
}

fn whole(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

/// Work out one derived value for whoever `read` looks at.
pub fn value(document: &Value, id: &str, read: &mut Read) -> Result<Worked, String> {
    let row = rows(document, "derived").iter().find(|row| row["id"] == id);
    let row = row.ok_or_else(|| format!("missing reference {PREFIX}{id}"))?;
    let _open = Opened::new(id)?;
    let permission = row["type"] == "boolean";
    let base = match &row["base"] {
        Value::Null if permission => json!(false),
        Value::Null => json!(0),
        node => read(node, permission)?,
    };
    let all = rows(document, "modifiers");
    let mut states = BTreeMap::new();
    let mut live = Vec::new();
    for (at, change) in all.iter().enumerate() {
        if change["on"] == id && counts(all, at, &mut states, read)? {
            let by = match &change["by"] {
                Value::Null => Value::Null,
                node => read(node, false)?,
            };
            live.push((change, whole(&by)));
        }
    }
    if permission {
        return Ok(permitted(row, base == true, &live));
    }
    number(row, whole(&base), live)
}

/// Whether a row's own rule holds, and nothing that counts switches it off.
fn counts(
    all: &[Value],
    at: usize,
    states: &mut BTreeMap<usize, Option<bool>>,
    read: &mut Read,
) -> Result<bool, String> {
    match states.get(&at) {
        Some(Some(known)) => return Ok(*known),
        Some(None) => return Err("two changes switch each other off".into()),
        None => {}
    }
    states.insert(at, None);
    let row = &all[at];
    let mut on = row["when"].is_null() || read(&row["when"], true)? == true;
    if on {
        for (other, rule) in all.iter().enumerate() {
            if switches_off(rule, row) && counts(all, other, states, read)? {
                on = false;
                break;
            }
        }
    }
    states.insert(at, Some(on));
    Ok(on)
}

fn switches_off(rule: &Value, row: &Value) -> bool {
    rule["do"] == SUPPRESS
        && (rule["of"].as_array().into_iter().flatten()).any(|id| *id == row["id"])
}

fn step(row: &Value, now: &Value) -> Value {
    let label = row["label"].as_str().or(row["id"].as_str()).unwrap_or("");
    json!({"label": label, "now": now})
}

fn permitted(row: &Value, base: bool, live: &[(&Value, i64)]) -> Worked {
    let mut steps = vec![json!({"label": "", "now": base})];
    steps.extend((live.iter()).map(|(change, _)| step(change, &json!(change["do"] == "allow"))));
    let says: Vec<bool> = live.iter().map(|(row, _)| row["do"] == "allow").collect();
    let value = match row["wins"].as_str() {
        _ if says.is_empty() => base,
        Some("allow") => says.contains(&true),
        Some("last") => says.last() == Some(&true),
        // What is forbidden stays so until the author says otherwise.
        _ => !says.contains(&false),
    };
    let value = json!(value);
    Worked { value, steps }
}

fn number(row: &Value, base: i64, mut live: Vec<(&Value, i64)>) -> Result<Worked, String> {
    // Of the changes in one group only the greatest counts, where it is listed.
    let mut best: BTreeMap<&str, (usize, i64)> = BTreeMap::new();
    for (at, (change, by)) in live.iter().enumerate() {
        if let Some(group) = change["group"].as_str().filter(|group| !group.is_empty()) {
            let held = best.entry(group).or_insert((at, *by));
            if *by > held.1 {
                *held = (at, *by);
            }
        }
    }
    let mut at = 0;
    live.retain(|(change, _)| {
        at += 1;
        let group = change["group"].as_str().and_then(|group| best.get(group));
        group.is_none_or(|(held, _)| *held == at - 1)
    });
    let mut now = base;
    let mut steps = vec![json!({"label": "", "now": now})];
    for (change, by) in live {
        let next = match change["do"].as_str().unwrap_or("") {
            "multiply" => now.checked_mul(by),
            "divide" if by == 0 => return Err("Cannot divide by zero".into()),
            "divide" => now.checked_div_euclid(by),
            "set" => Some(by),
            "at_least" => Some(now.max(by)),
            "at_most" => Some(now.min(by)),
            _ => now.checked_add(by),
        };
        now = next.ok_or("Total overflow")?;
        steps.push(step(change, &json!(now)));
    }
    let held = now
        .max(row["min"].as_i64().unwrap_or(i64::MIN))
        .min(row["max"].as_i64().unwrap_or(i64::MAX));
    let value = json!(held);
    Ok(Worked { value, steps })
}

/// How a value came about, in a line a player can follow.
pub fn says(worked: &Worked) -> String {
    let said = |value: &Value| match value {
        Value::Bool(true) => "yes".to_string(),
        Value::Bool(false) => "no".to_string(),
        other => other.to_string(),
    };
    let lines = worked.steps.iter().map(|step| {
        let label = step["label"].as_str().unwrap_or("");
        match label.is_empty() {
            true => said(&step["now"]),
            false => format!("{label}: {}", said(&step["now"])),
        }
    });
    lines.collect::<Vec<_>>().join(", ")
}

/// The derived values that a rule reads.
fn reads(node: &Value, out: &mut BTreeSet<String>) {
    match node {
        Value::Object(map) => {
            let named = ["ref", "item"]
                .iter()
                .filter_map(|key| map.get(*key)?.as_str());
            out.extend(named.filter_map(|name| {
                let name = name.strip_prefix("aim.").unwrap_or(name);
                name.strip_prefix(PREFIX).map(str::to_string)
            }));
            map.values().for_each(|child| reads(child, out));
        }
        Value::Array(rows) => rows.iter().for_each(|row| reads(row, out)),
        _ => {}
    }
}

/// Every rule that one derived value rests on: its own base, what changes it,
/// what switches those off, and the same for each derived value any of them read.
pub fn rests_on<'a>(document: &'a Value, id: &str) -> Vec<&'a Value> {
    let changes = rows(document, "modifiers");
    let (mut seen, mut open, mut out) = (BTreeSet::new(), vec![id.to_string()], Vec::new());
    while let Some(id) = open.pop() {
        if !seen.insert(id.clone()) {
            continue;
        }
        let base = (rows(document, "derived").iter()).filter(|row| row["id"] == id.as_str());
        let mut found: Vec<&Value> = base.map(|row| &row["base"]).collect();
        let mut behind: Vec<&Value> = (changes.iter())
            .filter(|row| row["on"] == id.as_str())
            .collect();
        let mut at = 0;
        while let Some(row) = behind.get(at).copied() {
            at += 1;
            for rule in changes {
                let known = behind.iter().any(|one| std::ptr::eq(*one, rule));
                if !known && switches_off(rule, row) {
                    behind.push(rule);
                }
            }
        }
        found.extend(behind.iter().flat_map(|row| [&row["by"], &row["when"]]));
        for node in found {
            let mut more = BTreeSet::new();
            reads(node, &mut more);
            open.extend(more);
            out.push(node);
        }
    }
    out
}

/// Whether following these arrows from one name leads back to it.
fn ring(arrows: &BTreeMap<String, BTreeSet<String>>, from: &str) -> bool {
    let mut seen = BTreeSet::new();
    let mut open: Vec<&String> = arrows.get(from).into_iter().flatten().collect();
    while let Some(next) = open.pop() {
        if next == from {
            return true;
        }
        if seen.insert(next) {
            open.extend(arrows.get(next).into_iter().flatten());
        }
    }
    false
}

type Faults = Vec<(String, String)>;

/// What is wrong with a book's derived values and the rows that change them. The
/// types of their rules are checked where every other rule's are.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let mut fault = |at: String, text: &str| out.push((at, text.to_string()));
    let (values, changes) = (rows(document, "derived"), rows(document, "modifiers"));
    for (group, list, keys) in [
        ("derived", values, DERIVED_KEYS),
        ("modifiers", changes, MODIFIER_KEYS),
    ] {
        let mut seen = BTreeSet::new();
        for (at, row) in list.iter().enumerate() {
            let id = row["id"].as_str().unwrap_or("");
            if id.is_empty() || !seen.insert(id) {
                fault(format!("{group}.{at}.id"), "give this a name of its own");
            }
            for key in row.as_object().into_iter().flat_map(|row| row.keys()) {
                if !keys.contains(&key.as_str()) {
                    fault(
                        format!("{group}.{at}.{key}"),
                        &format!("unknown field {key}"),
                    );
                }
            }
        }
    }
    // What each row switches off.
    let mut off: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for (at, row) in changes.iter().enumerate() {
        let does = row["do"].as_str().unwrap_or("");
        if does == SUPPRESS {
            let of = row["of"].as_array().into_iter().flatten();
            let of: BTreeSet<String> = of.filter_map(|id| Some(id.as_str()?.into())).collect();
            let known = |id: &String| changes.iter().any(|row| row["id"] == id.as_str());
            if of.is_empty() || !of.iter().all(known) {
                fault(
                    format!("modifiers.{at}.of"),
                    "choose the changes this switches off",
                );
            }
            off.insert(row["id"].as_str().unwrap_or("").into(), of);
            continue;
        }
        let Some(on) = values.iter().find(|value| value["id"] == row["on"]) else {
            fault(format!("modifiers.{at}.on"), "choose what this changes");
            continue;
        };
        let permission = on["type"] == "boolean";
        let allowed: &[&str] = if permission { &PERMISSION } else { &NUMBER };
        if !allowed.contains(&does) {
            fault(
                format!("modifiers.{at}.do"),
                "choose what this does to the value",
            );
        }
        if !permission && row["by"].is_null() {
            fault(format!("modifiers.{at}.by"), "say by how much");
        }
    }
    for (at, row) in changes.iter().enumerate() {
        if ring(&off, row["id"].as_str().unwrap_or("")) {
            fault(
                format!("modifiers.{at}.of"),
                "two changes switch each other off",
            );
        }
    }
    let mut arrows: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for row in values {
        let id = row["id"].as_str().unwrap_or("");
        let found = arrows.entry(id.into()).or_default();
        reads(&row["base"], found);
        for change in changes.iter().filter(|change| change["on"] == id) {
            reads(change, found);
            // So does whatever can switch the change off, however far back.
            let mut behind = vec![change["id"].as_str().unwrap_or("").to_string()];
            let mut seen = BTreeSet::new();
            while let Some(name) = behind.pop() {
                for rule in changes {
                    let other = rule["id"].as_str().unwrap_or("").to_string();
                    if off.get(&other).is_some_and(|of| of.contains(&name))
                        && seen.insert(other.clone())
                    {
                        reads(&rule["when"], found);
                        behind.push(other);
                    }
                }
            }
        }
    }
    for (at, row) in values.iter().enumerate() {
        let id = row["id"].as_str().unwrap_or("");
        if ring(&arrows, id) {
            fault(
                format!("derived.{at}.base"),
                "this is worked out from itself",
            );
        }
        let does =
            |what: &str| (changes.iter()).any(|change| change["on"] == id && change["do"] == what);
        let wins = row["wins"].as_str();
        if wins.is_some_and(|wins| !WINS.contains(&wins))
            || (!row["wins"].is_null() && wins.is_none())
        {
            fault(format!("derived.{at}.wins"), "choose which one wins");
        } else if wins.is_none() && does("allow") && does("forbid") {
            fault(
                format!("derived.{at}.wins"),
                "one change allows this and another forbids it, so choose which one wins",
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader that knows which sources are there.
    fn worked(document: &Value, id: &str, here: &[&str]) -> Result<Value, String> {
        fn look(document: &Value, here: &[&str], node: &Value) -> Result<Value, String> {
            if let Some(name) = node["held"].as_str() {
                return Ok(json!(here.contains(&name)));
            }
            if let Some(name) = node["ref"].as_str() {
                let name = name.strip_prefix(PREFIX).unwrap();
                let mut read = |node: &Value, _: bool| look(document, here, node);
                return Ok(value(document, name, &mut read)?.value);
            }
            Ok(node["lit"].clone())
        }
        let mut read = |node: &Value, _: bool| look(document, here, node);
        Ok(value(document, id, &mut read)?.value)
    }

    fn change(id: &str, does: &str, by: i64) -> Value {
        json!({"id": id, "on": "might", "do": does, "by": {"lit": by}, "when": {"held": id}})
    }

    fn book(changes: Value) -> Value {
        json!({"derived": [{"id": "might", "base": {"lit": 3}}], "modifiers": changes})
    }

    #[test]
    fn the_order_of_the_rows_is_the_order_they_count_in() {
        let (ring, rage) = (change("ring", "add", 2), change("rage", "multiply", 2));
        let first = book(json!([ring, rage]));
        let second = book(json!([rage, ring]));
        let both = ["ring", "rage"];
        assert_eq!(worked(&first, "might", &both), Ok(json!(10)));
        assert_eq!(worked(&second, "might", &both), Ok(json!(8)));
        // Take the source away and its change is gone with it.
        assert_eq!(worked(&first, "might", &["rage"]), Ok(json!(6)));
        assert_eq!(worked(&first, "might", &[]), Ok(json!(3)));
    }

    #[test]
    fn a_change_can_be_switched_off_and_on_again() {
        let quiet = |id: &str, of: &str| json!({"id": id, "do": "suppress", "of": [of], "when": {"held": id}});
        let rows = json!([
            change("ring", "add", 2),
            quiet("hush", "ring"),
            quiet("shout", "hush")
        ]);
        let rows = book(rows);
        assert_eq!(worked(&rows, "might", &["ring", "hush"]), Ok(json!(3)));
        let all = ["ring", "hush", "shout"];
        assert_eq!(worked(&rows, "might", &all), Ok(json!(5)));
        assert!(faults(&rows).is_empty(), "{:?}", faults(&rows));
        let ring = book(json!([quiet("hush", "shout"), quiet("shout", "hush")]));
        assert_eq!(faults(&ring).len(), 2);
    }

    #[test]
    fn only_the_greatest_of_a_group_counts() {
        let mut rows = [
            change("ring", "add", 2),
            change("belt", "add", 3),
            change("song", "add", 1),
        ];
        for row in &mut rows[..2] {
            row["group"] = json!("gear");
        }
        let rows = book(json!(rows));
        let all = ["ring", "belt", "song"];
        assert_eq!(worked(&rows, "might", &all), Ok(json!(7)));
        assert_eq!(worked(&rows, "might", &["ring", "song"]), Ok(json!(6)));
    }

    #[test]
    fn two_sources_allow_the_same_thing_and_one_can_forbid_it() {
        let rule =
            |id: &str, does: &str| json!({"id": id, "on": "fly", "do": does, "when": {"held": id}});
        let mut book = json!({
            "derived": [{"id": "fly", "type": "boolean"}],
            "modifiers": [rule("wings", "allow"), rule("spell", "allow"), rule("net", "forbid"),
                {"id": "dispel", "do": "suppress", "of": ["spell"], "when": {"held": "dispel"}}]});
        assert_eq!(faults(&book)[0].0, "derived.0.wins");
        let can = |book: &Value, here: &[&str]| worked(book, "fly", here).unwrap() == true;
        for (wins, netted) in [("forbid", false), ("allow", true), ("last", false)] {
            book["derived"][0]["wins"] = json!(wins);
            assert!(faults(&book).is_empty());
            assert!(can(&book, &["wings", "spell", "dispel"]));
            assert!(!can(&book, &["spell", "dispel"]));
            assert!(!can(&book, &[]));
            assert_eq!(can(&book, &["wings", "net"]), netted, "{wins}");
        }
    }

    #[test]
    fn a_ring_is_reported_and_never_followed() {
        let book = json!({"derived": [
            {"id": "a", "base": {"ref": "derived.b"}}, {"id": "b", "base": {"lit": 1}}],
            "modifiers": [{"id": "odd", "on": "b", "do": "add", "by": {"ref": "derived.a"}}]});
        let at: Vec<String> = faults(&book).into_iter().map(|(at, _)| at).collect();
        assert_eq!(at, ["derived.0.base", "derived.1.base"]);
        let why = worked(&book, "a", &[]).unwrap_err();
        assert!(why.contains("from itself"), "{why}");
        // The next one is not mistaken for part of that ring.
        assert!(worked(&super::tests::book(json!([])), "might", &[]).is_ok());
    }
}
