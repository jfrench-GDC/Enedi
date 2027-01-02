//! Making a character from what a rulebook sets out.
//!
//! A rulebook's `creation` section is the form the player fills in, with the
//! rules beside each control: what an option gives, how many to pick, what a
//! rating costs, how a number is worked out and what must be true at the end.
//! Nothing here knows a game. [`form`] is what a builder draws, [`check`] reads
//! a draft, and [`faults`] tells an author what to repair.

use crate::diagnostic::{Diagnostic, INVALID};
use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::executor;

pub const VERSION: i64 = 1;

const KINDS: [&str; 9] = [
    "fields", "ratings", "picks", "list", "table", "derived", "points", "rules", "dice",
];
/// Numbers kept under this name are only for working out the others.
const WORK: &str = "work";
const FIELDS: [&str; 4] = ["text", "longtext", "choice", "number"];
const SUMS: [&str; 14] = [
    "add", "sub", "mul", "div", "half", "cap", "min", "max", "eq", "gt", "lt", "gte", "lte", "in",
];
const DICE: [&str; 5] = ["count", "sides", "plus", "times", "tries"];
/// No sheet holds a number past this, so sums of them stay whole.
const MOST: i64 = 1_000_000_000;

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn word<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or_default().trim()
}

/// Words that keep the space the author left at their end.
fn words_as_written<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or_default()
}

fn named<'a>(node: &'a Value, key: &str) -> &'a str {
    match word(node, "label") {
        "" => word(node, key),
        label => label,
    }
}

/// An option may be written as a bare word.
fn option_id(option: &Value) -> &str {
    option.as_str().unwrap_or_else(|| word(option, "id"))
}

fn whole(value: &Value) -> Option<i64> {
    let read = match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    read.map(|n| n.clamp(-MOST, MOST))
}

/// What a sheet holds at a path such as `abilities.STR`.
pub(crate) fn at<'a>(sheet: &'a Value, path: &str) -> &'a Value {
    // A rating may have a dot in its own name, so the whole rest is tried first.
    match path.split_once('.') {
        Some((head, rest)) if sheet.get(path).is_none() => at(&sheet[head], rest),
        _ => &sheet[path],
    }
}

/// Write at a path such as `scores.STR`, which is one entry of `scores`.
fn put(sheet: &mut Value, path: &str, value: Value) {
    match path.split_once('.') {
        Some((head, rest)) if sheet.get(path).is_none() => {
            if !sheet[head].is_object() {
                sheet[head] = json!({});
            }
            sheet[head][rest] = value;
        }
        _ => sheet[path] = value,
    }
}

fn lines(value: &Value) -> Vec<String> {
    let text = |row: &Value| match row {
        Value::Object(row) => ["name", "text"]
            .iter()
            .filter_map(|key| row.get(*key)?.as_str())
            .find(|text| !text.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_string(),
        Value::String(text) => text.trim().to_string(),
        _ => String::new(),
    };
    let all: Vec<String> = match value {
        Value::String(text) => text.lines().map(|line| line.trim().to_string()).collect(),
        Value::Array(rows) => rows.iter().map(text).collect(),
        _ => Vec::new(),
    };
    all.into_iter().filter(|line| !line.is_empty()).collect()
}

/// Read a formula against a sheet.
fn value_of(node: &Value, sheet: &Value) -> Result<Value, String> {
    let Some(map) = node.as_object() else {
        return Ok(node.clone());
    };
    let list = |key: &str| -> Result<Vec<Value>, String> {
        rows(node, key)
            .iter()
            .map(|row| value_of(row, sheet))
            .collect()
    };
    if let Some(value) = map.get("lit") {
        return Ok(value.clone());
    }
    if let Some(path) = map.get("ref").and_then(Value::as_str) {
        // `by` names which entry of a set of numbers to read.
        let found = match map.get("by") {
            Some(by) => at(at(sheet, path), &plain(&value_of(by, sheet)?)),
            None => at(sheet, path),
        };
        return Ok(match found {
            Value::Bool(_) | Value::Array(_) => found.clone(),
            Value::String(text) if whole(found).is_none() => json!(text),
            _ => json!(whole(found).unwrap_or(0)),
        });
    }
    if let Some(key) = map.get("has").and_then(Value::as_str) {
        let held = at(sheet, key);
        // `detail` also takes a line that says more in brackets.
        let has = |wanted: &str| match held {
            Value::Object(held) => held.get(wanted).and_then(whole).unwrap_or(0) != 0,
            held => lines(held).iter().any(|line| {
                line == wanted
                    || (node["detail"] == true
                        && (general(line) == wanted || line == general(wanted)))
            }),
        };
        // Every line of another list, or at least one of them.
        if let Some(other) = map.get("every").and_then(Value::as_str) {
            return Ok(json!(lines(at(sheet, other)).iter().all(|line| has(line))));
        }
        if let Some(other) = map.get("some").and_then(Value::as_str) {
            return Ok(json!(lines(at(sheet, other)).iter().any(|line| has(line))));
        }
        let wanted = plain(&value_of(&node["name"], sheet)?);
        return Ok(json!(has(wanted.trim())));
    }
    if let Some(key) = map.get("count").and_then(Value::as_str) {
        return Ok(json!(match at(sheet, key) {
            Value::Object(held) => held.values().filter(|n| whole(n).unwrap_or(0) != 0).count(),
            held => lines(held).len(),
        }));
    }
    if let Some(key) = map.get("sum").and_then(Value::as_str) {
        let held = at(sheet, key).as_object();
        let total: i64 = held
            .into_iter()
            .flat_map(Map::values)
            .filter_map(whole)
            .sum();
        return Ok(json!(total));
    }
    // What a list says its lines cost, such as "Luck [15]".
    if let Some(key) = map.get("costs").and_then(Value::as_str) {
        let held = lines(at(sheet, key));
        return Ok(json!(held
            .iter()
            .filter_map(|line| cost(line))
            .sum::<i64>()));
    }
    // The largest of several numbers, the second largest, and so on.
    if map.contains_key("rank") {
        let mut held: Vec<i64> = match map.get("among").and_then(Value::as_str) {
            Some(key) => at(sheet, key)
                .as_object()
                .into_iter()
                .flat_map(Map::values)
                .filter_map(whole)
                .collect(),
            None => list("of")?.iter().filter_map(whole).collect(),
        };
        held.sort_unstable_by(|a, b| b.cmp(a));
        let place = whole(&value_of(&node["rank"], sheet)?).unwrap_or(1).max(1);
        let place = usize::try_from(place - 1).unwrap_or(usize::MAX);
        return Ok(json!(held.get(place).copied().unwrap_or(0)));
    }
    if map.contains_key("if") {
        let part = if truth(&node["if"], sheet)? {
            "then"
        } else {
            "else"
        };
        return value_of(&node[part], sheet);
    }
    if map.contains_key("not") {
        return Ok(json!(!truth(&node["not"], sheet)?));
    }
    for (key, all) in [("all", true), ("any", false)] {
        if map.contains_key(key) {
            for row in rows(node, key) {
                if truth(row, sheet)? != all {
                    return Ok(json!(!all));
                }
            }
            return Ok(json!(all));
        }
    }
    // A die with what is added to it, the way a weapon writes its damage.
    if let Some(die) = map.get("die") {
        let die = value_of(die, sheet)?;
        let more = whole(&value_of(&node["plus"], sheet)?).unwrap_or(0);
        let die = die.as_str().unwrap_or_default();
        return Ok(json!(match more {
            0 => die.to_string(),
            more => format!("{die}{more:+}"),
        }));
    }
    // Several lines and lists as one list.
    if map.contains_key("lines") {
        let mut out = Vec::new();
        for row in rows(node, "lines") {
            let held = match row["ref"].as_str().map(|path| at(sheet, path)) {
                Some(held) if held.is_array() => held.clone(),
                _ => value_of(row, sheet)?,
            };
            match held {
                Value::Array(_) => out.extend(lines(&held)),
                Value::Null => {}
                held => out.extend(Some(plain(&held)).filter(|text| !text.is_empty())),
            }
        }
        let before = words_as_written(node, "before");
        if !before.is_empty() {
            out.iter_mut().for_each(|line| line.insert_str(0, before));
        }
        if node["sort"] == true {
            out.sort();
            out.dedup();
        }
        return Ok(json!(out));
    }
    // A number written with its sign, the way a bonus is.
    if let Some(number) = map.get("signed") {
        let number = whole(&value_of(number, sheet)?).unwrap_or(0);
        return Ok(json!(format!("{number:+}")));
    }
    // A number written with commas, the way a sum of money is.
    if let Some(number) = map.get("commas") {
        let number = whole(&value_of(number, sheet)?).unwrap_or(0);
        let digits = number.unsigned_abs().to_string();
        let mut out = String::from(if number < 0 { "-" } else { "" });
        for (at, digit) in digits.chars().enumerate() {
            if at > 0 && (digits.len() - at).is_multiple_of(3) {
                out.push(',');
            }
            out.push(digit);
        }
        return Ok(json!(out));
    }
    // One entry with its own named parts, such as a weapon.
    if map.contains_key("card") {
        let mut card = Map::new();
        for row in rows(node, "card") {
            card.insert(word(row, "key").into(), value_of(&row["use"], sheet)?);
        }
        return Ok(json!([card]));
    }
    // Words and numbers run together, such as "Starting ability: Healer".
    if map.contains_key("text") {
        let parts = list("text")?;
        return Ok(json!(parts.iter().map(plain).collect::<String>()));
    }
    // A table: the last row a number has reached, or the row a word names.
    if map.contains_key("look") {
        let found = value_of(&node["look"], sheet)?;
        let row = match whole(&found) {
            Some(n) => rows(node, "rows")
                .iter()
                .filter(|row| whole(&row["at"]).is_some_and(|at| at <= n))
                .max_by_key(|row| whole(&row["at"])),
            None => rows(node, "rows").iter().find(|row| row["at"] == found),
        };
        return match row {
            Some(row) => value_of(&row["use"], sheet),
            None => value_of(&node["else"], sheet),
        };
    }
    match map.get("calc").and_then(Value::as_str) {
        Some("in") => {
            let of = list("of")?;
            Ok(json!(of
                .first()
                .is_some_and(|first| of[1..].contains(first))))
        }
        Some("eq") => {
            let of = list("of")?;
            Ok(json!(of.windows(2).all(|pair| pair[0] == pair[1])))
        }
        Some(op) => executor::calc(op, &list("of")?, node["round"].as_str().unwrap_or("floor")),
        None => Err("unknown formula".into()),
    }
}

/// The number a line ends with in brackets, such as "Status (3)".
fn cost(line: &str) -> Option<i64> {
    let line = line.trim_end().strip_suffix([')', ']'])?;
    let (_, said) = line.rsplit_once(['(', '['])?;
    said.trim().parse().ok()
}

/// One line of a list, in the parts a rule may ask about.
fn parts_of(line: &str) -> Value {
    let cost = cost(line);
    let name = match cost {
        Some(_) => line.rsplit_once(['(', '[']).map_or(line, |(name, _)| name),
        None => line,
    };
    let name = name.trim();
    let kind = name.split_once(':').map_or("", |(kind, _)| kind.trim());
    json!({"name": name, "text": line, "cost": cost.unwrap_or(0), "kind": kind})
}

/// The places a slot can be filled by: "Climb or Swim", "any", or
/// "Language other than Language (Own)".
pub(crate) fn fits(slot: &str, name: &str) -> bool {
    let (slot, never) = slot.split_once(" other than ").unwrap_or((slot, ""));
    let is = |wanted: &str| wanted == name || general(name) == wanted;
    !never.split(" or ").any(is)
        && slot
            .split(" or ")
            .any(|wanted| wanted.trim() == "any" || is(wanted.trim()))
}

/// Slots that no arrangement of these names can fill. The narrowest slots are
/// served first, and a name moves over when that lets another slot be filled.
fn unfilled<'a>(slots: &'a [String], names: &[String]) -> Vec<&'a String> {
    fn seat(
        slot: usize,
        slots: &[&String],
        names: &[String],
        held: &mut [Option<usize>],
        tried: &mut [bool],
    ) -> bool {
        for name in 0..names.len() {
            if tried[name] || !fits(slots[slot], &names[name]) {
                continue;
            }
            tried[name] = true;
            let free = match held[name] {
                Some(other) => seat(other, slots, names, held, tried),
                None => true,
            };
            if free {
                held[name] = Some(slot);
                return true;
            }
        }
        false
    }
    let mut order: Vec<&String> = slots.iter().collect();
    order.sort_by_key(|slot| names.iter().filter(|name| fits(slot, name)).count());
    let mut held = vec![None; names.len()];
    (0..order.len())
        .filter(|slot| {
            !seat(
                *slot,
                &order,
                names,
                &mut held,
                &mut vec![false; names.len()],
            )
        })
        .map(|slot| order[slot])
        .collect()
}

/// A line without what it says in brackets.
fn general(line: &str) -> &str {
    let at = [" (", " ["].iter().filter_map(|open| line.find(open)).min();
    at.map_or(line, |at| &line[..at])
}

fn plain(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn truth(node: &Value, sheet: &Value) -> Result<bool, String> {
    Ok(match value_of(node, sheet)? {
        Value::Bool(yes) => yes,
        Value::Number(n) => n.as_i64() != Some(0),
        Value::String(text) => !text.is_empty(),
        _ => false,
    })
}

/// A number from a formula that [`faults`] has already accepted.
fn number(node: &Value, sheet: &Value, unset: i64) -> i64 {
    if node.is_null() {
        return unset;
    }
    value_of(node, sheet)
        .ok()
        .as_ref()
        .and_then(whole)
        .unwrap_or(unset)
}

fn an(noun: &str) -> &'static str {
    if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
        "an"
    } else {
        "a"
    }
}

struct Draft {
    sheet: Value,
    issues: Vec<String>,
    budgets: Vec<Value>,
}

impl Draft {
    fn issue(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.issues.contains(&text) {
            self.issues.push(text);
        }
    }

    /// Hand over what an option brings. A list it adds to keeps the gift first.
    fn give(&mut self, option: &Value) {
        for gift in rows(option, "gives") {
            let key = word(gift, "key");
            if !gift["add"].is_null() {
                let mut held = lines(&gift["add"]);
                let before = lines(at(&self.sheet, key));
                held.extend(
                    before
                        .into_iter()
                        .filter(|line| !lines(&gift["add"]).contains(line)),
                );
                put(&mut self.sheet, key, json!(held));
            } else if !gift["by"].is_null() {
                let more = number(&gift["by"], &self.sheet, 0);
                let held = whole(at(&self.sheet, key)).unwrap_or(0);
                put(
                    &mut self.sheet,
                    key,
                    json!((held + more).clamp(-MOST, MOST)),
                );
            } else if let Ok(value) = value_of(&gift["set"], &self.sheet) {
                put(&mut self.sheet, key, value);
            }
        }
    }

    fn field(&mut self, field: &Value) {
        let (key, label) = (word(field, "key"), named(field, "key"));
        let noun = label.to_lowercase();
        if at(&self.sheet, key).is_null() && !field["start"].is_null() {
            if let Ok(start) = value_of(&field["start"], &self.sheet) {
                put(&mut self.sheet, key, start);
            }
        }
        let held = match at(&self.sheet, key) {
            Value::String(text) => text.trim().to_string(),
            Value::Null => String::new(),
            other => other.to_string(),
        };
        match word(field, "type") {
            "choice" => {
                let options = rows(field, "options");
                let picked = options
                    .iter()
                    .find(|row| option_id(row) == held || row["saves"] == held.as_str());
                match picked {
                    _ if held.is_empty() && field["required"] == false => {}
                    None if held.is_empty() => {
                        self.issue(format!("Choose {} {noun}.", an(&noun)));
                    }
                    None => self.issue(format!(
                        "{held} is not {} {noun} in these rules.",
                        an(&noun)
                    )),
                    Some(option) => {
                        let saved = match &option["saves"] {
                            Value::Null => json!(option_id(option)),
                            saves => saves.clone(),
                        };
                        put(&mut self.sheet, key, saved);
                        if !option["needs"].is_null()
                            && !truth(&option["needs"], &self.sheet).unwrap_or(false)
                        {
                            let other = format!("{} cannot be chosen here.", named(option, "id"));
                            self.issue(match word(option, "says") {
                                "" => other,
                                says => says.into(),
                            });
                        }
                    }
                }
            }
            "number" => {
                let value = whole(at(&self.sheet, key));
                let (low, high) = (
                    number(&field["min"], &self.sheet, -MOST),
                    number(&field["max"], &self.sheet, MOST),
                );
                match value {
                    None if field["required"] == true => {
                        self.issue(format!("Give your {noun}."));
                    }
                    Some(value) if value < low || value > high => {
                        self.issue(format!("{label} must be {low}–{high} (it is {value})."));
                    }
                    _ => {}
                }
            }
            _ if held.is_empty() && field["required"] == true => {
                self.issue(match word(field, "says") {
                    "" => format!("Write your {noun}."),
                    says => says.into(),
                });
            }
            _ => {}
        }
    }

    fn ratings(&mut self, section: &Value) {
        let (key, title) = (word(section, "key"), word(section, "title"));
        let mut held = self.sheet[key].as_object().cloned().unwrap_or_default();
        // Names picked elsewhere that this part also rates.
        for name in lines(at(&self.sheet, word(section, "also"))) {
            held.entry(name).or_insert(Value::Null);
        }
        let items = rows(section, "items");
        let mut rated: Vec<(String, &Value)> = items
            .iter()
            .filter(|item| item["named"] != true)
            .map(|item| (word(item, "name").to_string(), item))
            .collect();
        for name in held.keys() {
            if rated.iter().any(|(have, _)| have == name) {
                continue;
            }
            // "Science (Astronomy)" follows what this part says of Science.
            let named = items.iter().find(|item| {
                item["named"] == true
                    && general(name) == word(item, "name")
                    && name.len() > general(name).len()
            });
            if let Some(item) = named {
                rated.push((name.clone(), item));
            } else {
                self.issue(format!(
                    "{name} is not one of the {}.",
                    title.to_lowercase()
                ));
            }
        }
        if section["dice"].is_object()
            && applies(&section["dice"], &self.sheet)
            && items
                .iter()
                .any(|item| item["named"] != true && !held.contains_key(word(item, "name")))
        {
            self.issue(format!("Roll for your {}.", title.to_lowercase()));
        }
        for tally in rows(section, "tallies") {
            put(&mut self.sheet, word(tally, "key"), json!(0));
        }
        let mut kept = Map::new();
        let mut spent = 0;
        for (name, item) in rated {
            self.sheet["each"] = item.clone();
            self.sheet["each"]["name"] = json!(name);
            // What the part says for all its ratings holds where one says nothing.
            let part = |key: &str| {
                if item[key].is_null() {
                    &section[key]
                } else {
                    &item[key]
                }
            };
            // Its least and most may be read from where it starts.
            let begins = number(part("start"), &self.sheet, 0);
            self.sheet["each"]["start"] = json!(begins);
            let low = number(part("min"), &self.sheet, 0);
            let high = number(part("max"), &self.sheet, MOST);
            let start = if part("start").is_null() { low } else { begins };
            let value = held.get(&name).and_then(whole).unwrap_or(start);
            self.sheet["each"]["start"] = json!(start);
            self.sheet["each"]["value"] = json!(value);
            if value < low || value > high {
                let range = if high < MOST {
                    format!("{low}–{high}")
                } else {
                    format!("{low} or more")
                };
                self.issue(format!(
                    "{name} must be {range} at creation (it is {value})."
                ));
            }
            self.must(section, &name);
            for tally in rows(section, "tallies") {
                if tally["only"].is_null() || truth(&tally["only"], &self.sheet).unwrap_or(false) {
                    let key = word(tally, "key");
                    let more = number(&tally["add"], &self.sheet, 1);
                    let now = whole(at(&self.sheet, key)).unwrap_or(0) + more;
                    put(&mut self.sheet, key, json!(now.clamp(-MOST, MOST)));
                }
            }
            // A price list says what each value costs. Otherwise each point costs one.
            spent += match section["budget"]["prices"].as_object() {
                Some(prices) => prices.get(&value.to_string()).and_then(whole).unwrap_or(0),
                None => {
                    (value - number(&section["budget"]["from"], &self.sheet, 0))
                        * number(&section["budget"]["rate"], &self.sheet, 1)
                }
            };
            kept.insert(name, json!(value));
        }
        self.forget_each();
        self.sheet[key] = Value::Object(kept);
        let budget = &section["budget"];
        if budget.is_object() && applies(budget, &self.sheet) {
            self.spend(budget, title, spent, &section["id"]);
        }
    }

    /// Points spent out of what there is to spend.
    fn spend(&mut self, budget: &Value, title: &str, spent: i64, section: &Value) {
        let label = match word(budget, "label") {
            "" => title,
            label => label,
        };
        let total = number(&budget["total"], &self.sheet, 0);
        let party = budget["party"] == true;
        let mut row = json!({"label": label, "used": spent, "total": total, "section": section});
        if party {
            row["party"] = json!(true);
        }
        self.budgets.push(row);
        if spent > total {
            self.issue(format!("{label}: {spent} spent of {total}."));
        } else if spent < total && budget["spare"] != true && !party {
            self.issue(format!("{label}: {} still to spend.", total - spent));
        }
    }

    /// What must be true of each rating or line of a part. The one being read
    /// is `each`.
    fn must(&mut self, section: &Value, name: &str) {
        if !section["must"].is_null() && !truth(&section["must"], &self.sheet).unwrap_or(false) {
            self.issue(format!("{name}: {}", word(section, "says")));
        }
    }

    fn must_each(&mut self, section: &Value, held: &[String]) {
        for line in held {
            self.sheet["each"] = parts_of(line);
            self.must(section, line);
        }
        self.forget_each();
    }

    /// Rows with named parts, such as weapons, and the rows everyone has.
    fn table(&mut self, section: &Value) {
        let (key, title) = (word(section, "key"), word(section, "title"));
        let columns: Vec<&str> = rows(section, "columns")
            .iter()
            .map(|column| word(column, "key"))
            .collect();
        let first = columns.first().copied().unwrap_or("name");
        let mut held: Vec<Value> = at(&self.sheet, key).as_array().cloned().unwrap_or_default();
        held.retain(|row| !plain(&row[first]).trim().is_empty());
        let mut always = Vec::new();
        for row in rows(section, "always") {
            let Ok(Value::Array(card)) = value_of(row, &self.sheet) else {
                continue;
            };
            let has = |row: &Value| {
                held.iter()
                    .any(|have| plain(&have[first]).eq_ignore_ascii_case(&plain(&row[first])))
            };
            always.extend(card.into_iter().filter(|row| !has(row)));
        }
        always.extend(held);
        let low = number(&section["min"], &self.sheet, 0);
        let high = number(&section["max"], &self.sheet, MOST);
        let count = always.len() as i64;
        if count < low || count > high {
            self.issue(format!(
                "{title} takes {low}–{high} rows ({count} written)."
            ));
        }
        put(&mut self.sheet, key, json!(always));
    }

    /// Dice the player makes: which symbol each face shows, out of a budget of
    /// points. How many faces show a symbol is kept beside them.
    fn dice(&mut self, section: &Value) {
        let (key, title) = (word(section, "key"), word(section, "title"));
        let want = |name: &str, unset: i64| section[name].as_i64().unwrap_or(unset);
        let (count, sides) = (want("dice", 1), want("faces", 6));
        let (most, budget) = (want("face_max", 1), want("budget", 0));
        let symbols: Vec<&str> = (rows(section, "attributes").iter())
            .filter_map(Value::as_str)
            .collect();
        let held = self.sheet[key].as_array().cloned().unwrap_or_default();
        if held.len() as i64 != count {
            self.issue(format!("{title}: make {count} dice ({} made).", held.len()));
        }
        let mut shown: Map<String, Value> = (symbols.iter())
            .map(|name| ((*name).to_string(), json!(0)))
            .collect();
        let (mut spent, mut kept) = (0, Vec::new());
        for (n, die) in held.iter().enumerate() {
            let name = match word(die, "id") {
                "" => format!("die-{}", n + 1),
                id => id.to_string(),
            };
            let faces = rows(die, "faces");
            if faces.len() as i64 != sides {
                self.issue(format!("{title}: {name} needs {sides} faces."));
            }
            let mut row = json!(die.as_object().cloned().unwrap_or_default());
            row["id"] = json!(name);
            row["faces"] = json!([]);
            for (at, face) in faces.iter().enumerate() {
                let face = crate::symbol_dice::saved_pips(face);
                let points: i64 = face.values().sum();
                spent += points;
                if points > most || face.values().any(|points| *points < 0) {
                    self.issue(format!(
                        "{title}: {name}, face {}, takes at most {most}.",
                        at + 1
                    ));
                }
                for (symbol, points) in &face {
                    match shown.get_mut(symbol) {
                        Some(faces) if *points > 0 => {
                            *faces = json!(faces.as_i64().unwrap_or(0) + 1);
                        }
                        Some(_) => {}
                        None => self.issue(format!("{title}: {symbol} is not a symbol here.")),
                    }
                }
                if let Some(faces) = row["faces"].as_array_mut() {
                    faces.push(json!(face));
                }
            }
            kept.push(row);
        }
        self.sheet[key] = json!(kept);
        if !word(section, "counts").is_empty() {
            put(&mut self.sheet, word(section, "counts"), json!(shown));
        }
        let budget = json!({"label": "Face points", "total": budget});
        self.spend(&budget, title, spent, &section["id"]);
    }

    fn forget_each(&mut self) {
        if let Some(sheet) = self.sheet.as_object_mut() {
            sheet.remove("each");
        }
    }

    /// One number of the finished sheet, or one for each of several names.
    fn derive(&mut self, item: &Value) -> Result<(), String> {
        let key = word(item, "key");
        if !item["each"].is_array() {
            let value = value_of(&item["value"], &self.sheet)?;
            put(&mut self.sheet, key, value);
            return Ok(());
        }
        if !at(&self.sheet, key).is_object() {
            put(&mut self.sheet, key, json!({}));
        }
        for each in rows(item, "each") {
            self.sheet["each"] = each.clone();
            let name = plain(&value_of(&each["name"], &self.sheet)?);
            self.sheet["each"]["name"] = json!(name);
            if item["only"].is_null() || truth(&item["only"], &self.sheet)? {
                let value = value_of(&item["value"], &self.sheet)?;
                put(&mut self.sheet, &format!("{key}.{name}"), value);
            }
        }
        Ok(())
    }

    fn picks(&mut self, plan: &Value, section: &Value, given: &BTreeMap<String, Vec<String>>) {
        let (key, title) = (word(section, "key"), word(section, "title"));
        let gifts = given.get(key).map_or(&[][..], Vec::as_slice);
        let mut picked = lines(&self.sheet[key]);
        picked.retain(|name| !gifts.contains(name));
        let low = number(&section["min"], &self.sheet, 0);
        let high = number(&section["max"], &self.sheet, MOST);
        if section["own"] != true {
            let offered = offered(plan, section, &self.sheet);
            for name in &picked {
                let name = if section["detail"] == true && !offered.contains(name) {
                    general(name)
                } else {
                    name
                };
                if !offered.iter().any(|row| row == name) {
                    self.issue(format!(
                        "{name} is not one of the {}.",
                        title.to_lowercase()
                    ));
                }
            }
        }
        self.must_each(section, &picked);
        let slots = lines(at(&self.sheet, word(section, "slots")));
        for slot in unfilled(&slots, &picked) {
            self.issue(match slot.as_str() {
                "any" => format!("{title}: choose one more of any kind."),
                slot => format!("{title} still need {slot}."),
            });
        }
        if picked.iter().collect::<BTreeSet<_>>().len() != picked.len() {
            self.issue(format!("{title} must be unique."));
        }
        let count = picked.len() as i64;
        if count < low || count > high {
            let many = if low == high {
                low.to_string()
            } else {
                format!("{low}–{high}")
            };
            let noun = title.to_lowercase();
            self.issue(format!("Choose {many} {noun} ({count} chosen)."));
        }
        let mut all = gifts.to_vec();
        all.extend(picked);
        self.sheet[key] = json!(all);
    }
}

/// What a part lets the player pick: its own options, or the lines of a list
/// that an earlier choice filled in, or what another part rates.
fn offered(plan: &Value, section: &Value, sheet: &Value) -> Vec<String> {
    let rated = |key: &str| {
        rows(plan, "sections")
            .iter()
            .find(|part| word(part, "kind") == "ratings" && word(part, "key") == key)
    };
    match section["from"].as_str() {
        Some(from) if rated(from).is_some() => {
            let items = rated(from).map_or(&[][..], |part| rows(part, "items"));
            let mut out: Vec<String> = items
                .iter()
                .filter(|item| item["unpicked"] != true)
                .map(|item| word(item, "name").to_string())
                .collect();
            let own = at(sheet, from).as_object().into_iter().flat_map(Map::keys);
            let own = own.filter(|name| {
                items
                    .iter()
                    .any(|item| item["named"] == true && word(item, "name") == general(name))
            });
            let own: Vec<String> = own.filter(|name| !out.contains(name)).cloned().collect();
            out.extend(own);
            out
        }
        Some(list) if !list.is_empty() => lines(at(sheet, list)),
        _ => rows(section, "options")
            .iter()
            .map(|option| option_id(option).to_string())
            .collect(),
    }
}

pub(crate) fn applies(section: &Value, sheet: &Value) -> bool {
    section["when"].is_null() || truth(&section["when"], sheet).unwrap_or(false)
}

/// Read a draft by the rulebook's rules. The answer has the finished sheet, what
/// was spent, and every reason the character cannot be played yet.
pub fn check(plan: &Value, sheet: &Value) -> Value {
    let mut read = read(plan, sheet);
    if let Some(sheet) = read["sheet"].as_object_mut() {
        sheet.remove(WORK);
    }
    read
}

/// [`check`], with the numbers it used on the way still on the sheet.
fn read(plan: &Value, sheet: &Value) -> Value {
    let mut draft = Draft {
        sheet: json!(sheet.as_object().cloned().unwrap_or_default()),
        issues: Vec::new(),
        budgets: Vec::new(),
    };
    // A sheet that was read before comes back with its numbers. They start again.
    for (key, start) in plan["starts"].as_object().into_iter().flatten() {
        put(&mut draft.sheet, key, start.clone());
    }
    let name = word(&draft.sheet, "name").to_string();
    draft.sheet["name"] = json!(name);
    let sections: Vec<&Value> = rows(plan, "sections").iter().collect();

    let mut given: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for section in &sections {
        if word(section, "kind") != "fields" || !applies(section, &draft.sheet) {
            continue;
        }
        for field in rows(section, "fields") {
            if applies(field, &draft.sheet) {
                draft.field(field);
            }
        }
    }
    for section in &sections {
        if word(section, "kind") != "fields" || !applies(section, &draft.sheet) {
            continue;
        }
        for field in rows(section, "fields") {
            let held = at(&draft.sheet, word(field, "key")).clone();
            let option = rows(field, "options").iter().find(|row| {
                applies(field, &draft.sheet)
                    && (json!(option_id(row)) == held || (!held.is_null() && row["saves"] == held))
            });
            let Some(option) = option else {
                continue;
            };
            for gift in rows(option, "gives") {
                given
                    .entry(word(gift, "key").into())
                    .or_default()
                    .extend(lines(&gift["add"]));
            }
            draft.give(option);
        }
    }
    for section in &sections {
        if word(section, "kind") != "picks" || !applies(section, &draft.sheet) {
            continue;
        }
        draft.picks(plan, section, &given);
        let held = lines(&draft.sheet[word(section, "key")]);
        for option in rows(section, "options") {
            let id = option_id(option);
            let detail = section["detail"] == true;
            if held
                .iter()
                .any(|name| name == id || (detail && general(name) == id))
            {
                draft.give(option);
            }
        }
    }
    for section in &sections {
        if !applies(section, &draft.sheet) {
            continue;
        }
        match word(section, "kind") {
            "ratings" => draft.ratings(section),
            "list" => {
                let (key, title) = (word(section, "key"), word(section, "title"));
                let held = lines(&draft.sheet[key]);
                let low = number(&section["min"], &draft.sheet, 0);
                let high = number(&section["max"], &draft.sheet, MOST);
                let count = held.len() as i64;
                draft.must_each(section, &held);
                draft.sheet[key] = json!(held);
                if count < low || count > high {
                    draft.issue(format!(
                        "{title} takes {low}–{high} lines ({count} written)."
                    ));
                }
            }
            "table" => draft.table(section),
            "dice" => draft.dice(section),
            "points" => {
                let used = number(&section["used"], &draft.sheet, 0);
                let shown = match word(section, "beside") {
                    "" => &section["id"],
                    _ => &section["beside"],
                };
                draft.spend(section, word(section, "title"), used, shown);
            }
            "derived" => {
                for item in rows(section, "items") {
                    if item["value"].is_null() {
                        continue;
                    }
                    if let Err(why) = draft.derive(item) {
                        draft.issue(format!(
                            "{} could not be worked out: {why}.",
                            named(item, "key")
                        ));
                    }
                    draft.forget_each();
                }
            }
            "rules" => {
                for rule in rows(section, "rules") {
                    if !truth(&rule["must"], &draft.sheet).unwrap_or(false) {
                        draft.issue(word(rule, "says"));
                    }
                }
            }
            _ => {}
        }
    }
    json!({"ok": draft.issues.is_empty(), "sheet": draft.sheet, "issues": draft.issues,
           "budgets": draft.budgets})
}

/// Whether dice fill in some of this part.
fn rolls(section: &Value) -> bool {
    section["dice"].is_object()
        || rows(section, "fields")
            .iter()
            .any(|field| field["dice"].is_object())
}

/// Dice that fill in a number: how many, how large, and what happens to them.
fn thrown(dice: &Value, sheet: &Value, throw: &mut impl FnMut(i64, i64) -> i64) -> Value {
    let count = number(&dice["count"], sheet, 1).clamp(1, 100);
    let sides = number(&dice["sides"], sheet, 6).clamp(2, 1000);
    let tries = number(&dice["tries"], sheet, 1).clamp(1, 10);
    let best = (0..tries).map(|_| throw(count, sides)).max().unwrap_or(0);
    json!((best + number(&dice["plus"], sheet, 0)) * number(&dice["times"], sheet, 1))
}

/// Throw the dice one part of the form is filled in by. The faces
/// come from `throw`, so a table's own dice decide.
pub fn roll(
    plan: &Value,
    sheet: &Value,
    asked: &str,
    mut throw: impl FnMut(i64, i64) -> i64,
) -> Result<Value, String> {
    let read = read(plan, sheet)["sheet"].take();
    let mut out = json!(sheet.as_object().cloned().unwrap_or_default());
    let asked = rows(plan, "sections")
        .iter()
        .find(|row| word(row, "id") == asked && rolls(row) && applies(row, &read));
    let Some(section) = asked else {
        return Err("There is nothing to roll here.".into());
    };
    // A roll may also answer a question, such as how the numbers were made.
    if !word(&section["marks"], "key").is_empty() {
        put(
            &mut out,
            word(&section["marks"], "key"),
            section["marks"]["set"].clone(),
        );
    }
    if section["dice"].is_object() {
        let mut held = Map::new();
        for item in rows(section, "items") {
            let dice = if item["dice"].is_object() {
                &item["dice"]
            } else {
                &section["dice"]
            };
            held.insert(word(item, "name").into(), thrown(dice, &read, &mut throw));
        }
        for key in [word(section, "key"), word(section, "copies")] {
            if !key.is_empty() {
                out[key] = Value::Object(held.clone());
            }
        }
    }
    for field in rows(section, "fields") {
        if field["dice"].is_object() && applies(field, &read) {
            let rolled = thrown(&field["dice"], &read, &mut throw);
            put(&mut out, word(field, "key"), rolled);
        }
    }
    Ok(out)
}

/// Say how a builder lays a part's ratings out: by group, and with room for a
/// name the player finishes, such as Science.
fn shape(section: &mut Value) {
    let mut groups = Map::new();
    for item in rows(section, "items") {
        let group = word(item, "group");
        if !group.is_empty() {
            let names = groups.entry(group).or_insert_with(|| json!([]));
            names
                .as_array_mut()
                .into_iter()
                .for_each(|names| names.push(item["name"].clone()));
        }
    }
    let named = rows(section, "items")
        .iter()
        .find(|item| item["named"] == true)
        .map(|item| format!("Add your own, such as {} (…)", word(item, "name")));
    if !groups.is_empty() {
        section["groups"] = Value::Object(groups);
    }
    if let Some(hint) = named {
        section["open"] = json!(true);
        if section["open_hint"].is_null() {
            section["open_hint"] = json!(hint);
        }
    }
}

/// The form a builder draws, with every limit worked out for this draft.
pub fn form(plan: &Value, sheet: &Value) -> Value {
    let read = read(plan, sheet);
    let sheet = &read["sheet"];
    let sections: Vec<Value> = rows(plan, "sections")
        .iter()
        .filter(|section| {
            !matches!(word(section, "kind"), "rules" | "points") && applies(section, sheet)
        })
        .map(|section| {
            let mut section = section.clone();
            let (low, high) = (section["min"].clone(), section["max"].clone());
            let begins = section["start"].clone();
            for key in ["min", "max"] {
                if section[key].is_object() {
                    section[key] = json!(number(&section[key], sheet, 0));
                }
            }
            shape(&mut section);
            if let Some(items) = section["items"].as_array_mut() {
                items.retain(|item| item["hidden"] != true && item["named"] != true);
                for item in items {
                    let mut seen = sheet.clone();
                    seen["each"] = item.clone();
                    // The start first, since the other two may read it.
                    for (key, whole) in [("start", &begins), ("min", &low), ("max", &high)] {
                        let limit = if item[key].is_null() {
                            whole.clone()
                        } else {
                            item[key].clone()
                        };
                        if !limit.is_null() {
                            item[key] = json!(number(&limit, &seen, 0));
                            seen["each"][key] = item[key].clone();
                        }
                    }
                }
            }
            if rolls(&section) {
                section["roll"] = json!(true);
            }
            if section["kind"] == "picks" {
                section["options"] = json!(offered(plan, &section, sheet));
            }
            section
        })
        .collect();
    json!({"title": plan["title"], "summary": plan["summary"], "sections": sections,
           "buildable": true})
}

/// Each number a finished character has, by its path on the sheet, for a rule
/// that reads one.
pub fn numbers(plan: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for section in rows(plan, "sections") {
        for item in rows(section, "items") {
            let (path, label) = match word(section, "kind") {
                "ratings" => {
                    let name = word(item, "name");
                    (format!("{}.{name}", word(section, "key")), name)
                }
                "derived" if item["value"].get("die").is_none() => {
                    (word(item, "key").to_string(), word(item, "label"))
                }
                _ => continue,
            };
            out.push((
                path.clone(),
                if label.is_empty() { path } else { label.into() },
            ));
        }
        for field in rows(section, "fields")
            .iter()
            .filter(|row| word(row, "type") == "number")
        {
            out.push((word(field, "key").into(), word(field, "label").into()));
        }
    }
    out
}

/// The parts of a finished sheet that hold a number for each of several names.
pub fn tables(plan: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for section in rows(plan, "sections") {
        let found = match word(section, "kind") {
            "ratings" => vec![(word(section, "key"), word(section, "title"))],
            "derived" => rows(section, "items")
                .iter()
                .filter(|item| item["each"].is_array())
                .map(|item| (word(item, "key"), named(item, "key")))
                .collect(),
            _ => vec![],
        };
        for (path, label) in found {
            if !path.is_empty() && !out.iter().any(|(have, _)| have == path) {
                out.push((path.into(), label.into()));
            }
        }
    }
    out
}

/// What an author has to repair before anyone can make a character.
pub fn faults(plan: &Value) -> Vec<Diagnostic> {
    let mut out = Vec::new();
    let mut fault = |path: &str, message: &str| {
        out.push(Diagnostic::error(path, INVALID, message));
    };
    if plan["version"] != VERSION {
        fault("creation.version", "version 1 is required");
    }
    if rows(plan, "sections").is_empty() {
        fault("creation.sections", "add a part for the player to fill in");
    }
    // Every number and list a formula may read, wherever it is written.
    let mut known: BTreeSet<String> = plan["starts"]
        .as_object()
        .into_iter()
        .flat_map(|map| map.keys().cloned())
        .collect();
    known.extend(["name".into(), "each.*".into()]);
    // Anything may be read from a set the starting sheet opens, by its entry.
    let sets = plan["starts"].as_object().into_iter().flatten();
    let sets = sets.filter(|(_, held)| held.is_object());
    known.extend(sets.map(|(key, _)| format!("{key}.*")));
    let mut asked: BTreeSet<&str> = BTreeSet::new();
    let mut formulas: Vec<(String, &Value)> = Vec::new();
    let mut lists_read: Vec<(String, &str)> = Vec::new();
    for (at, section) in rows(plan, "sections").iter().enumerate() {
        let path = format!("creation.sections.{at}");
        let kind = word(section, "kind");
        if !KINDS.contains(&kind) {
            fault(&format!("{path}.kind"), "choose what this part asks for");
            continue;
        }
        if word(section, "title").is_empty() && !matches!(kind, "rules" | "points") {
            fault(&format!("{path}.title"), "give this part a title");
        }
        formulas.push((format!("{path}.when"), &section["when"]));
        if matches!(kind, "picks" | "list" | "table") {
            formulas.push((format!("{path}.min"), &section["min"]));
            formulas.push((format!("{path}.max"), &section["max"]));
        }
        if kind == "ratings" {
            for key in ["min", "max", "start"] {
                formulas.push((format!("{path}.{key}"), &section[key]));
            }
            formulas.push((format!("{path}.budget.rate"), &section["budget"]["rate"]));
        }
        if let Some(list) = section["from"].as_str().filter(|list| !list.is_empty()) {
            lists_read.push((format!("{path}.from"), list));
        }
        for key in ["slots", "also"] {
            if let Some(list) = section[key].as_str().filter(|list| !list.is_empty()) {
                lists_read.push((format!("{path}.{key}"), list));
            }
        }
        if !section["must"].is_null() {
            formulas.push((format!("{path}.must"), &section["must"]));
            if word(section, "says").is_empty() {
                fault(
                    &format!("{path}.says"),
                    "write what the player reads when this is not met",
                );
            }
        }
        for (n, tally) in rows(section, "tallies").iter().enumerate() {
            let path = format!("{path}.tallies.{n}");
            if word(tally, "key").is_empty() {
                fault(&format!("{path}.key"), "name this running total");
            }
            known.insert(word(tally, "key").into());
            formulas.push((format!("{path}.only"), &tally["only"]));
            formulas.push((format!("{path}.add"), &tally["add"]));
        }
        if kind == "points" {
            for key in ["used", "total"] {
                if section[key].is_null() {
                    fault(&format!("{path}.{key}"), "say how many points");
                }
                formulas.push((format!("{path}.{key}"), &section[key]));
            }
        }
        if kind == "table" {
            if rows(section, "columns").is_empty() {
                fault(&format!("{path}.columns"), "give the table a column");
            }
            for (n, row) in rows(section, "always").iter().enumerate() {
                formulas.push((format!("{path}.always.{n}"), row));
            }
        }
        if kind == "dice" {
            let whole = |key: &str| section[key].as_i64().unwrap_or(0);
            if !(1..=20).contains(&whole("dice")) || !(2..=100).contains(&whole("faces")) {
                fault(
                    &format!("{path}.dice"),
                    "ask for 1 to 20 dice of 2 to 100 faces",
                );
            }
            if whole("face_max") < 1 || whole("budget") < 1 {
                fault(&format!("{path}.budget"), "say how many points to spend");
            }
            let symbols = rows(section, "attributes");
            if symbols.is_empty()
                || symbols
                    .iter()
                    .any(|name| name.as_str().is_none_or(str::is_empty))
            {
                fault(
                    &format!("{path}.attributes"),
                    "name what a face of these dice can show",
                );
            }
            let counts = word(section, "counts");
            if !counts.is_empty() {
                known.extend([counts.to_string(), format!("{counts}.*")]);
            }
        }
        if matches!(kind, "ratings" | "picks" | "list" | "table" | "dice") {
            let key = word(section, "key");
            if key.is_empty() {
                fault(&format!("{path}.key"), "say where the sheet keeps this");
            } else if !asked.insert(key) {
                fault(&format!("{path}.key"), "another part already fills this in");
            }
            known.insert(key.into());
        }
        for (n, item) in rows(section, "items").iter().enumerate() {
            let path = format!("{path}.items.{n}");
            if kind == "ratings" {
                if word(item, "name").is_empty() {
                    fault(&format!("{path}.name"), "name this rating");
                }
                known.insert(format!("{}.{}", word(section, "key"), word(item, "name")));
                for key in ["min", "max", "start"] {
                    formulas.push((format!("{path}.{key}"), &item[key]));
                }
                for part in DICE {
                    formulas.push((format!("{path}.dice.{part}"), &item["dice"][part]));
                }
            } else {
                if word(item, "key").is_empty() {
                    fault(&format!("{path}.key"), "say where the sheet keeps this");
                }
                known.insert(word(item, "key").into());
                if item["each"].is_array() {
                    known.insert(format!("{}.*", word(item, "key")));
                }
                formulas.push((format!("{path}.value"), &item["value"]));
                formulas.push((format!("{path}.only"), &item["only"]));
                for (n, each) in rows(item, "each").iter().enumerate() {
                    if each["name"].is_null() || each["name"] == "" {
                        fault(&format!("{path}.each.{n}"), "name each one");
                    }
                    formulas.push((format!("{path}.each.{n}.name"), &each["name"]));
                }
            }
        }
        let mut lists: Vec<(String, &Value)> = Vec::new();
        for (n, field) in rows(section, "fields").iter().enumerate() {
            let path = format!("{path}.fields.{n}");
            let key = word(field, "key");
            if key.is_empty() {
                fault(&format!("{path}.key"), "say where the sheet keeps this");
            } else if !asked.insert(key) {
                fault(&format!("{path}.key"), "another part already fills this in");
            }
            known.insert(key.into());
            let shape = word(field, "type");
            if !FIELDS.contains(&shape) {
                fault(
                    &format!("{path}.type"),
                    "choose text, long text, a choice or a number",
                );
            }
            if shape == "choice"
                && rows(field, "options").is_empty()
                && word(field, "from").is_empty()
            {
                fault(&format!("{path}.options"), "add something to choose");
            }
            for key in ["when", "min", "max", "start"] {
                formulas.push((format!("{path}.{key}"), &field[key]));
            }
            for part in DICE {
                formulas.push((format!("{path}.dice.{part}"), &field["dice"][part]));
            }
            lists.push((path, field));
        }
        if kind == "picks" {
            lists.push((path.clone(), section));
        }
        for (path, holder) in lists {
            let mut seen = BTreeSet::new();
            for (n, option) in rows(holder, "options").iter().enumerate() {
                let path = format!("{path}.options.{n}");
                let id = option_id(option);
                if id.is_empty() || !seen.insert(id) {
                    fault(&path, "each option needs its own name");
                }
                formulas.push((format!("{path}.needs"), &option["needs"]));
                for (n, gift) in rows(option, "gives").iter().enumerate() {
                    let path = format!("{path}.gives.{n}");
                    let key = word(gift, "key");
                    let sorts = ["by", "set", "add"]
                        .iter()
                        .filter(|sort| !gift[**sort].is_null())
                        .count();
                    if key.is_empty() || sorts != 1 {
                        fault(
                            &path,
                            "say what this gives: a number, a value or a line in a list",
                        );
                    }
                    // Without a start, a second reading of the sheet would add it twice.
                    if !gift["by"].is_null() && !resets(&plan["starts"], key) {
                        fault(&path, "set the number this adds to in the starting sheet");
                    }
                    known.insert(key.into());
                    formulas.push((format!("{path}.by"), &gift["by"]));
                    formulas.push((format!("{path}.set"), &gift["set"]));
                }
            }
        }
        if section["dice"].is_object() {
            for part in DICE {
                formulas.push((format!("{path}.dice.{part}"), &section["dice"][part]));
            }
            if word(section, "id").is_empty() {
                fault(&format!("{path}.id"), "name the part these dice fill in");
            }
        }
        if section["budget"].is_object() {
            formulas.push((format!("{path}.budget.total"), &section["budget"]["total"]));
            formulas.push((format!("{path}.budget.from"), &section["budget"]["from"]));
            formulas.push((format!("{path}.dice.when"), &section["dice"]["when"]));
            formulas.push((format!("{path}.budget.when"), &section["budget"]["when"]));
        }
        for (n, rule) in rows(section, "rules").iter().enumerate() {
            let path = format!("{path}.rules.{n}");
            if word(rule, "says").is_empty() {
                fault(
                    &format!("{path}.says"),
                    "write what the player reads when this is not met",
                );
            }
            if rule["must"].is_null() {
                fault(&format!("{path}.must"), "say what must be true");
            }
            formulas.push((format!("{path}.must"), &rule["must"]));
        }
    }
    for (path, message) in crate::creation_party::faults(plan) {
        fault(&path, message);
    }
    for (path, list) in lists_read {
        if !known.contains(list) {
            fault(&path, &format!("nothing here fills in {list}"));
        }
    }
    for (path, node) in formulas {
        if let Some(message) = wrong(node, &known) {
            fault(&path, &message);
        }
    }
    out
}

/// Whether the starting sheet sets this number, or empties what holds it.
fn resets(starts: &Value, key: &str) -> bool {
    starts[key].is_i64()
        || key
            .split_once('.')
            .is_some_and(|(head, _)| starts[head].is_object())
}

/// Why a formula cannot be read, if it cannot.
fn wrong(node: &Value, known: &BTreeSet<String>) -> Option<String> {
    let map = node.as_object()?;
    let missing = |name: &str| {
        let set = name.split_once('.').map(|(head, _)| format!("{head}.*"));
        (!known.contains(name) && !set.is_some_and(|set| known.contains(&set)))
            .then(|| format!("nothing here fills in {name}"))
    };
    for key in ["every", "some"] {
        if let Some(why) = map.get(key).and_then(Value::as_str).and_then(missing) {
            return Some(why);
        }
    }
    if let Some(why) = map.get("by").and_then(|by| wrong(by, known)) {
        return Some(why);
    }
    if map.contains_key("has") {
        if let Some(why) = wrong(&node["name"], known) {
            return Some(why);
        }
    }
    if map.contains_key("card") {
        return rows(node, "card")
            .iter()
            .find_map(|row| wrong(&row["use"], known));
    }
    if map.contains_key("rank") {
        if let Some(why) = map.get("among").and_then(Value::as_str).and_then(missing) {
            return Some(why);
        }
        if let Some(why) = wrong(&node["rank"], known) {
            return Some(why);
        }
        return rows(node, "of").iter().find_map(|row| wrong(row, known));
    }
    for key in ["ref", "has", "count", "sum", "costs"] {
        if let Some(name) = map.get(key) {
            return match name.as_str() {
                Some(name) => missing(name),
                None => Some("choose what to read".into()),
            };
        }
    }
    if map.contains_key("lit") {
        return None;
    }
    if map.contains_key("look") {
        let missing = rows(node, "rows").iter().any(|row| row["at"].is_null());
        if missing || rows(node, "rows").is_empty() {
            return Some("give the table a row, and each row what it is for".into());
        }
        return wrong(&node["look"], known)
            .or_else(|| wrong(&node["else"], known))
            .or_else(|| {
                rows(node, "rows")
                    .iter()
                    .find_map(|row| wrong(&row["use"], known))
            });
    }
    let parts: &[&str] = if map.contains_key("signed") {
        &["signed"]
    } else if map.contains_key("commas") {
        &["commas"]
    } else if map.contains_key("lines") {
        &["lines"]
    } else if map.contains_key("text") {
        &["text"]
    } else if map.contains_key("if") {
        &["if", "then", "else"]
    } else if map.contains_key("not") {
        &["not"]
    } else if map.contains_key("die") {
        &["die", "plus"]
    } else if map.contains_key("all") {
        &["all"]
    } else if map.contains_key("any") {
        &["any"]
    } else {
        match map.get("calc").and_then(Value::as_str) {
            Some(op) if SUMS.contains(&op) => &["of"],
            Some(op) => return Some(format!("unknown arithmetic {op}")),
            None => return Some("unknown formula".into()),
        }
    };
    parts.iter().find_map(|part| match &node[*part] {
        Value::Array(rows) => rows.iter().find_map(|row| wrong(row, known)),
        row => wrong(row, known),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> Value {
        json!({"version": 1, "title": "Diver", "starts": {"air": 4, "bold": false}, "sections": [
            {"id": "who", "title": "Diver", "kind": "fields", "fields": [
                {"key": "name", "label": "Name", "type": "text", "required": true},
                {"key": "home", "label": "Home", "type": "choice", "options": [
                    {"id": "reef", "gives": [{"key": "air", "by": 2}, {"key": "gear", "add": "Shell"}]},
                    {"id": "deep", "needs": {"has": "nerve", "name": "Calm"}},
                ]},
            ]},
            {"id": "nerve", "title": "Nerve", "kind": "ratings", "key": "nerve",
             "items": [{"name": "Calm", "min": 0, "max": 3}, {"name": "Grit", "min": 0, "max": 3}],
             "budget": {"total": {"ref": "air"}, "prices": {"0": 0, "1": 1, "2": 3, "3": 6}}},
            {"id": "gear", "title": "Gear", "kind": "picks", "key": "gear", "own": true,
             "options": ["Rope"], "min": 0, "max": 2},
            {"id": "sums", "title": "Sums", "kind": "derived", "items": [
                {"key": "depth", "label": "Depth", "value":
                    {"calc": "div", "of": [{"sum": "nerve"}, {"lit": 2}], "round": "ceil"}},
            ]},
            {"id": "last", "kind": "rules", "rules": [
                {"must": {"calc": "gte", "of": [{"count": "nerve"}, {"lit": 2}]}, "says": "Spread your nerve."},
            ]},
        ]})
    }

    #[test]
    fn choices_prices_and_sums_make_a_finished_sheet_that_reads_the_same_again() {
        let plan = plan();
        assert_eq!(faults(&plan), []);
        let draft = json!({"name": " Ada ", "home": "reef", "nerve": {"Calm": 2, "Grit": 2},
                           "gear": ["Rope"]});
        let read = check(&plan, &draft);
        assert_eq!(read["issues"], json!([]));
        let sheet = json!({"name": "Ada", "home": "reef", "air": 6, "bold": false, "depth": 2,
                           "nerve": {"Calm": 2, "Grit": 2}, "gear": ["Shell", "Rope"]});
        assert_eq!(read["sheet"], sheet);
        assert_eq!(
            read["budgets"][0],
            json!({"label": "Nerve", "used": 6, "total": 6, "section": "nerve"})
        );
        assert_eq!(check(&plan, &sheet), read);
    }

    #[test]
    fn every_broken_rule_is_named_and_an_empty_draft_is_only_unfinished() {
        let plan = plan();
        let read = check(
            &plan,
            &json!({"home": "deep", "nerve": {"Calm": 0, "Grit": 4, "Luck": 1},
                                        "gear": ["Rope", "Rope", "Line"]}),
        );
        assert_eq!(
            read["issues"],
            json!([
                "Write your name.",
                "deep cannot be chosen here.",
                "Gear must be unique.",
                "Choose 0–2 gear (3 chosen).",
                "Luck is not one of the nerve.",
                "Grit must be 0–3 at creation (it is 4).",
                "Nerve: 4 still to spend.",
                "Spread your nerve.",
            ])
        );
        assert_eq!(check(&plan, &json!(null))["ok"], json!(false));
        assert_eq!(check(&json!({}), &json!([]))["ok"], json!(true));
    }

    #[test]
    fn the_form_has_worked_out_limits_and_keeps_the_rules_to_itself() {
        let mut plan = plan();
        plan["sections"][2]["max"] = json!({"ref": "air"});
        let shown = form(&plan, &json!({"home": "reef"}));
        assert_eq!(shown["sections"].as_array().map(Vec::len), Some(4));
        assert_eq!(shown["sections"][2]["max"], json!(6));
        assert_eq!(shown["sections"][2]["options"], json!(["Rope"]));
    }

    #[test]
    fn tables_lists_words_and_dice_fill_in_a_sheet() {
        let plan = json!({"version": 1, "starts": {"bonus.STR": 0}, "sections": [
            {"id": "who", "title": "Who", "kind": "fields", "fields": [
                {"key": "die", "type": "number", "label": "Die", "min": 1, "max": 8,
                 "dice": {"count": 1, "sides": {"lit": 8}}},
                {"key": "kin", "type": "choice", "label": "Kin", "options": [
                    {"id": "Orc", "gives": [{"key": "bonus.STR", "by": 2}]}]}]},
            {"id": "rolled", "title": "Rolled", "kind": "ratings", "key": "rolled", "copies": "scores",
             "dice": {"count": 3, "sides": 6}, "items": [{"name": "STR", "min": 3, "max": 18}]},
            {"id": "scores", "title": "Scores", "kind": "ratings", "key": "scores",
             "items": [{"name": "STR", "min": 3, "max": 18}]},
            {"id": "sums", "title": "Sums", "kind": "derived", "items": [
                {"key": "mods.STR", "value": {"look": {"ref": "scores.STR"}, "rows": [
                    {"at": 3, "use": {"lit": -3}}, {"at": 9, "use": {"lit": 0}}, {"at": 13, "use": {"lit": 1}}]}},
                {"key": "small", "value": {"look": {"ref": "kin"}, "rows": [
                    {"at": "Gnome", "use": {"lit": true}}], "else": {"lit": false}}},
                {"key": "notes", "value": {"lines": [
                    {"text": [{"lit": "Kin: "}, {"ref": "kin"}]}, {"ref": "gear"}, {"lit": ""}]}}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear"},
        ]});
        assert_eq!(faults(&plan), []);
        let draft = json!({"kin": "Orc", "gear": ["Rope", "Lamp"]});
        let draft = roll(&plan, &draft, "rolled", |count, sides| count * sides - 4).unwrap();
        let draft = roll(&plan, &draft, "who", |_, sides| sides).unwrap();
        assert_eq!(roll(&plan, &draft, "gear", |_, _| 1).ok(), None);
        let read = check(&plan, &draft);
        assert_eq!(read["issues"], json!([]));
        let sheet = &read["sheet"];
        assert_eq!(
            (&sheet["die"], &sheet["rolled"]),
            (&json!(8), &json!({"STR": 14}))
        );
        assert_eq!(sheet["mods"], json!({"STR": 1}));
        assert_eq!(
            (&sheet["bonus"], &sheet["small"]),
            (&json!({"STR": 2}), &json!(false))
        );
        assert_eq!(sheet["notes"], json!(["Kin: Orc", "Rope", "Lamp"]));
        assert_eq!(check(&plan, sheet), read);
        let broken = json!({"look": {"lit": 1}, "rows": [{"use": {"lit": 1}}]});
        assert!(wrong(&broken, &BTreeSet::new()).is_some());
    }

    #[test]
    fn one_rule_works_out_a_number_for_each_name() {
        let plan = json!({"version": 1, "starts": {"bonus": {}, "skills": {}, "may": []}, "sections": [
            {"id": "who", "title": "Who", "kind": "fields", "fields": [
                {"key": "trade", "type": "choice", "label": "Trade", "options": [
                    {"id": "Scout", "gives": [{"key": "may", "add": ["Hide", "Spot"]}, {"key": "bonus.Spot", "by": 2}]},
                    {"id": "Sage", "gives": [{"key": "may", "add": ["Lore"]}]}]}]},
            {"id": "limbs", "title": "Limbs", "kind": "ratings", "key": "limbs", "start": 2,
             "items": [{"name": "Eye"}, {"name": "Head", "start": {"ref": "limbs.Eye"}}]},
            {"id": "ranks", "title": "Ranks", "kind": "ratings", "key": "ranks", "min": 0,
             "max": {"if": {"has": "may", "name": {"ref": "each.name"}}, "then": {"lit": 4}, "else": {"lit": 1}},
             "budget": {"total": 6, "spare": true, "rate":
                {"if": {"has": "may", "name": {"ref": "each.name"}}, "then": {"lit": 1}, "else": {"lit": 2}}},
             "items": [{"name": "Hide"}, {"name": "Lore"}]},
            {"id": "picked", "title": "Skills", "kind": "picks", "key": "picked", "from": "may", "detail": true, "max": 2},
            {"id": "sums", "title": "Sums", "kind": "derived", "items": [
                {"key": "skills", "each": [{"name": "Hide", "uses": "Eye"}, {"name": "Spot", "uses": "Eye"},
                                           {"name": "Lore", "uses": "Head"}],
                 "only": {"has": "may", "name": {"ref": "each.name"}},
                 "value": {"calc": "add", "of": [{"ref": "limbs", "by": {"ref": "each.uses"}},
                                                  {"ref": "bonus", "by": {"ref": "each.name"}}]}},
                {"key": "told", "value": {"before": "May: ", "lines": [{"ref": "may"}]}},
                {"key": "sorted", "value": {"sort": true, "lines": [{"ref": "picked"}, {"ref": "may"}, {"ref": "may"}]}},
                {"key": "kit", "value": {"card": [{"key": "name", "use": {"lit": "Bow"}},
                                                    {"key": "hit", "use": {"signed": {"ref": "skills.Spot"}}}]}}]},
            {"id": "rules", "kind": "rules", "rules": [
                {"must": {"has": "may", "every": "picked", "detail": true}, "says": "Out of your trade."},
                {"must": {"has": "picked", "some": "may"}, "says": "Pick one of your own."}]},
        ]});
        assert_eq!(faults(&plan), []);
        let draft = json!({"trade": "Scout", "limbs": {"Eye": 3}, "ranks": {"Hide": 4, "Lore": 1},
                           "picked": ["Hide", "Spot (far)"]});
        let read = check(&plan, &draft);
        assert_eq!(read["issues"], json!([]));
        assert_eq!(read["budgets"][0]["used"], json!(6));
        let sheet = &read["sheet"];
        assert_eq!(sheet["skills"], json!({"Hide": 3, "Spot": 5}));
        assert_eq!(sheet["sorted"], json!(["Hide", "Spot", "Spot (far)"]));
        assert_eq!(sheet["told"], json!(["May: Hide", "May: Spot"]));
        assert_eq!(sheet["kit"], json!([{"name": "Bow", "hit": "+5"}]));
        assert_eq!(sheet["each"], Value::Null);
        assert_eq!(check(&plan, sheet), read);
        let shown = form(&plan, &draft);
        assert_eq!(shown["sections"][3]["options"], json!(["Hide", "Spot"]));
        assert_eq!(shown["sections"][2]["items"][0]["max"], json!(4));
        assert_eq!(shown["sections"][2]["items"][1]["max"], json!(1));
        let read = check(
            &plan,
            &json!({"trade": "Sage", "ranks": {"Hide": 2}, "picked": ["Spot"]}),
        );
        assert_eq!(
            read["issues"],
            json!([
                "Spot is not one of the skills.",
                "Hide must be 0–1 at creation (it is 2).",
                "Out of your trade.",
                "Pick one of your own."
            ])
        );
        assert_eq!(read["sheet"]["limbs"], json!({"Eye": 2, "Head": 0}));
    }

    #[test]
    fn slots_running_totals_and_named_skills_share_out_two_pots_of_points() {
        let plan = json!({"version": 1, "starts": {"work.slots": []}, "sections": [
            {"id": "who", "title": "Who", "kind": "fields", "fields": [
                {"key": "age", "label": "Age", "type": "number", "start": 25},
                {"key": "past.home", "label": "Home", "type": "text"},
                {"key": "job", "label": "Job", "type": "choice", "options": [
                    {"id": "Healer", "gives": [{"key": "work.slots", "add": [
                        "any", "Lore", "Climb or Swim", "Lore other than Lore (Own)"]}]}]}]},
            {"id": "trained", "title": "Trained skills", "kind": "picks", "key": "trained", "from": "skills", "detail": true,
             "slots": "work.slots"},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills", "also": "trained",
             "must": {"calc": "lte", "of": [{"ref": "each.value"}, {"lit": 60}]}, "says": "nobody starts past 60.",
             "tallies": [
                {"key": "work.trained", "only": {"has": "trained", "name": {"ref": "each.name"}},
                 "add": {"calc": "sub", "of": [{"ref": "each.value"}, {"ref": "each.start"}]}},
                {"key": "work.other", "only": {"not": {"has": "trained", "name": {"ref": "each.name"}}},
                 "add": {"calc": "sub", "of": [{"ref": "each.value"}, {"ref": "each.start"}]}},
                {"key": "work.high", "only": {"calc": "gte", "of": [{"ref": "each.value"}, {"lit": 50}]}}],
             "items": [{"name": "Climb", "start": 20, "group": "Body"}, {"name": "Swim", "start": 20, "group": "Body"},
                       {"name": "Lore (Own)", "start": 40, "min": {"ref": "each.start"}}, {"name": "Lore", "named": true, "start": 5}]},
            {"kind": "points", "label": "Trained points", "beside": "skills",
             "used": {"calc": "min", "of": [{"ref": "work.trained"}, {"lit": 40}]}, "total": 40},
            {"kind": "points", "label": "Other points", "beside": "skills", "spare": true, "total": 30,
             "used": {"calc": "add", "of": [{"ref": "work.other"}, {"calc": "max", "of": [{"lit": 0},
                {"calc": "sub", "of": [{"ref": "work.trained"}, {"lit": 40}]}]}]}},
            {"id": "perks", "title": "Perks", "kind": "list", "key": "perks",
             "must": {"calc": "gt", "of": [{"ref": "each.cost"}, {"lit": 0}]}, "says": "write what it costs."},
            {"id": "arms", "title": "Arms", "kind": "table", "key": "arms",
             "columns": [{"key": "name", "label": "Arm"}, {"key": "harm", "label": "Harm"}],
             "always": [{"card": [{"key": "name", "use": "Fist"}, {"key": "harm", "use": "1d3"}]}]},
            {"id": "sums", "title": "Sums", "kind": "derived", "items": [
                {"key": "high", "label": "High", "value": {"ref": "work.high"}},
                {"key": "spent", "label": "Spent", "value": {"costs": "perks"}},
                {"key": "second", "label": "Second", "value": {"rank": 2, "among": "skills"}},
                {"key": "least", "label": "Least", "value": {"rank": 3, "of": [{"lit": 4}, {"lit": 9}, {"lit": 6}]}},
                {"key": "purse", "label": "Purse", "value": {"text": ["$", {"commas": 1234500}, " and ", {"commas": -999}]}}]},
        ]});
        assert_eq!(faults(&plan), []);
        let draft = json!({"job": "Healer", "past.home": "ignored", "past": {"home": "Hill"},
            "trained": ["Climb", "Lore (Own)", "Lore (Sea)", "Swim"],
            "skills": {"Climb": 60, "Lore (Moon)": 15}, "perks": ["Rich (3)", "Kin: Old aunt [2]"],
            "arms": [{"name": "Oar", "harm": "1d6"}, {"name": " "}]});
        let read = check(&plan, &draft);
        assert_eq!(read["issues"], json!([]));
        assert_eq!(read["budgets"][1]["used"], json!(10));
        let sheet = &read["sheet"];
        assert_eq!(
            sheet["skills"],
            json!({"Climb": 60, "Swim": 20, "Lore (Own)": 40,
                                           "Lore (Moon)": 15, "Lore (Sea)": 5})
        );
        assert_eq!(
            [
                &sheet["age"],
                &sheet["high"],
                &sheet["spent"],
                &sheet["second"],
                &sheet["least"]
            ],
            [&json!(25), &json!(1), &json!(5), &json!(40), &json!(4)]
        );
        assert_eq!(sheet["purse"], "$1,234,500 and -999");
        assert_eq!(
            sheet["arms"],
            json!([{"name": "Fist", "harm": "1d3"}, {"name": "Oar", "harm": "1d6"}])
        );
        assert_eq!(sheet["work"], Value::Null);
        assert_eq!(check(&plan, sheet), read);
        let shown = form(&plan, &draft);
        assert_eq!(
            shown["sections"][1]["options"],
            json!([
                "Climb",
                "Swim",
                "Lore (Own)",
                "Lore",
                "Lore (Moon)",
                "Lore (Sea)"
            ])
        );
        assert_eq!(shown["sections"][2]["items"][2]["min"], 40);
        assert_eq!(
            (
                &shown["sections"][2]["open"],
                &shown["sections"][2]["groups"]
            ),
            (&json!(true), &json!({"Body": ["Climb", "Swim"]}))
        );
        let read = check(
            &plan,
            &json!({"job": "Healer", "perks": ["Rich"],
            "trained": ["Climb", "Swim", "Lore (Own)"], "skills": {"Climb": 61, "Lore": 6, "Lore (Own)": 39}}),
        );
        assert_eq!(
            read["issues"],
            json!([
                "Trained skills still need Lore other than Lore (Own).",
                "Lore is not one of the skills.",
                "Climb: nobody starts past 60.",
                "Lore (Own) must be 40 or more at creation (it is 39).",
                "Rich: write what it costs."
            ])
        );
    }

    #[test]
    fn dice_may_be_multiplied_thrown_again_and_say_how_the_numbers_were_made() {
        let plan = json!({"version": 1, "sections": [
            {"id": "stats", "title": "Stats", "kind": "ratings", "key": "stats", "max": 99,
             "marks": {"key": "how", "set": "rolled"}, "dice": {"count": 3, "sides": 6, "times": 5, "when": {"calc": "eq", "of": [{"ref": "how"}, {"lit": "rolled"}]}},
             "budget": {"total": 9, "when": {"calc": "eq", "of": [{"ref": "how"}, {"lit": "points"}]}},
             "items": [{"name": "Might"}, {"name": "Mind", "dice": {"count": 2, "sides": 6, "plus": 6, "times": 5}}]},
            {"id": "how", "title": "How", "kind": "fields", "fields": [
                {"key": "how", "type": "choice", "label": "How", "start": "points", "options": ["points", "rolled"]},
                {"key": "luck", "type": "number", "label": "Luck", "dice": {"tries": 2, "count": 1, "sides": 20}}]},
        ]});
        assert_eq!(faults(&plan), []);
        let draft = roll(&plan, &json!({}), "stats", |count, sides| count * sides).unwrap();
        assert_eq!(
            draft,
            json!({"how": "rolled", "stats": {"Might": 90, "Mind": 90}})
        );
        assert_eq!(check(&plan, &draft)["issues"], json!([]));
        assert_eq!(
            check(&plan, &json!({}))["issues"],
            json!(["Stats: 9 still to spend."])
        );
        let mut faces = [4, 11].into_iter();
        let draft = roll(&plan, &json!({}), "how", |_, _| faces.next().unwrap()).unwrap();
        assert_eq!(draft["luck"], json!(11));
    }

    #[test]
    fn an_author_is_told_where_each_mistake_is() {
        let broken = json!({"version": 1, "sections": [
            {"title": "A", "kind": "fields", "fields": [
                {"key": "x", "type": "choice", "options": [
                    {"id": "one", "gives": [{"key": "hp", "by": 1}]}, {"id": "one"}]},
                {"key": "x", "type": "rune"}]},
            {"title": "B", "kind": "derived", "items": [{"key": "y", "value": {"ref": "nothing"}},
                {"key": "z", "value": {"calc": "power", "of": []}}]},
            {"kind": "rules", "rules": [{}]},
            {"kind": "spell"},
        ]});
        let mut found: Vec<String> = faults(&broken).into_iter().map(|row| row.path).collect();
        found.sort();
        assert_eq!(
            found,
            [
                "creation.sections.0.fields.0.options.0.gives.0",
                "creation.sections.0.fields.0.options.1",
                "creation.sections.0.fields.1.key",
                "creation.sections.0.fields.1.type",
                "creation.sections.1.items.0.value",
                "creation.sections.1.items.1.value",
                "creation.sections.2.rules.0.must",
                "creation.sections.2.rules.0.says",
                "creation.sections.3.kind",
            ]
        );
    }
}
