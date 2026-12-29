//! Making a character from what a rulebook sets out.
//!
//! A rulebook's `creation` section is the form the player fills in, with the
//! rules beside each control: what an option gives, how many to pick, what a
//! rating costs, how a number is worked out and what must be true at the end.
//! Nothing here knows a game. [`form`] is what a builder draws, [`check`] reads
//! a draft, and [`faults`] tells an author what to repair.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::executor;

pub const VERSION: i64 = 1;

const KINDS: [&str; 6] = ["fields", "ratings", "picks", "list", "derived", "rules"];
const FIELDS: [&str; 4] = ["text", "longtext", "choice", "number"];
const SUMS: [&str; 14] = [
    "add", "sub", "mul", "div", "half", "cap", "min", "max", "eq", "gt", "lt", "gte", "lte", "in",
];
/// No sheet holds a number past this, so sums of them stay whole.
const MOST: i64 = 1_000_000_000;

/// A place in the section an author has to repair.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    pub path: String,
    pub message: String,
}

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

/// A line without what it says in brackets.
fn general(line: &str) -> &str {
    line.split_once(" (").map_or(line, |(name, _)| name)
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
        let held = match &self.sheet[key] {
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
                        self.sheet[key] = match &option["saves"] {
                            Value::Null => json!(option_id(option)),
                            saves => saves.clone(),
                        };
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
                let value = whole(&self.sheet[key]);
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
        let held = self.sheet[key].as_object().cloned().unwrap_or_default();
        let items = rows(section, "items");
        for name in held.keys() {
            if !items.iter().any(|item| word(item, "name") == name) {
                self.issue(format!(
                    "{name} is not one of the {}.",
                    title.to_lowercase()
                ));
            }
        }
        if section["dice"].is_object()
            && items
                .iter()
                .any(|item| !held.contains_key(word(item, "name")))
        {
            self.issue(format!("Roll for your {}.", title.to_lowercase()));
        }
        let mut kept = Map::new();
        let mut spent = 0;
        for item in items {
            let name = word(item, "name");
            self.sheet["each"] = item.clone();
            // What the part says for all its ratings holds where one says nothing.
            let part = |key: &str| {
                if item[key].is_null() {
                    &section[key]
                } else {
                    &item[key]
                }
            };
            let low = number(part("min"), &self.sheet, 0);
            let high = number(part("max"), &self.sheet, MOST);
            let start = number(part("start"), &self.sheet, low);
            let value = held.get(name).and_then(whole).unwrap_or(start);
            if value < low || value > high {
                self.issue(format!(
                    "{name} must be {low}–{high} at creation (it is {value})."
                ));
            }
            // A price list says what each value costs. Otherwise each point costs one.
            spent += match section["budget"]["prices"].as_object() {
                Some(prices) => prices.get(&value.to_string()).and_then(whole).unwrap_or(0),
                None => {
                    (value - number(&section["budget"]["from"], &self.sheet, 0))
                        * number(&section["budget"]["rate"], &self.sheet, 1)
                }
            };
            kept.insert(name.into(), json!(value));
        }
        self.forget_each();
        self.sheet[key] = Value::Object(kept);
        let budget = &section["budget"];
        if budget.is_object() {
            let label = match word(budget, "label") {
                "" => title,
                label => label,
            };
            let total = number(&budget["total"], &self.sheet, 0);
            self.budgets
                .push(json!({"label": label, "used": spent, "total": total,
                                     "section": section["id"]}));
            if spent > total {
                self.issue(format!("{label}: {spent} spent of {total}."));
            } else if spent < total && budget["spare"] != true {
                self.issue(format!("{label}: {} still to spend.", total - spent));
            }
        }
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

    fn picks(&mut self, section: &Value, given: &BTreeMap<String, Vec<String>>) {
        let (key, title) = (word(section, "key"), word(section, "title"));
        let gifts = given.get(key).map_or(&[][..], Vec::as_slice);
        let mut picked = lines(&self.sheet[key]);
        picked.retain(|name| !gifts.contains(name));
        let low = number(&section["min"], &self.sheet, 0);
        let high = number(&section["max"], &self.sheet, MOST);
        if section["own"] != true {
            let offered = offered(section, &self.sheet);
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
/// that an earlier choice filled in.
fn offered(section: &Value, sheet: &Value) -> Vec<String> {
    match section["from"].as_str() {
        Some(list) if !list.is_empty() => lines(at(sheet, list)),
        _ => rows(section, "options")
            .iter()
            .map(|option| option_id(option).to_string())
            .collect(),
    }
}

fn applies(section: &Value, sheet: &Value) -> bool {
    section["when"].is_null() || truth(&section["when"], sheet).unwrap_or(false)
}

/// Read a draft by the rulebook's rules. The answer has the finished sheet, what
/// was spent, and every reason the character cannot be played yet.
pub fn check(plan: &Value, sheet: &Value) -> Value {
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
            let held = draft.sheet[word(field, "key")].clone();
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
        draft.picks(section, &given);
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
                draft.sheet[key] = json!(held);
                if count < low || count > high {
                    draft.issue(format!(
                        "{title} takes {low}–{high} lines ({count} written)."
                    ));
                }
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

/// Throw the dice one part of the form is filled in by. The faces
/// come from `throw`, so a table's own dice decide.
pub fn roll(
    plan: &Value,
    sheet: &Value,
    asked: &str,
    mut throw: impl FnMut(i64, i64) -> i64,
) -> Result<Value, String> {
    let read = check(plan, sheet)["sheet"].take();
    let mut out = json!(sheet.as_object().cloned().unwrap_or_default());
    let mut cast = |dice: &Value| {
        let count = number(&dice["count"], &read, 1).clamp(1, 100);
        let sides = number(&dice["sides"], &read, 6).clamp(2, 1000);
        json!(throw(count, sides) + number(&dice["plus"], &read, 0))
    };
    let asked = rows(plan, "sections")
        .iter()
        .find(|row| word(row, "id") == asked && rolls(row) && applies(row, &read));
    let Some(section) = asked else {
        return Err("There is nothing to roll here.".into());
    };
    if section["dice"].is_object() {
        let mut held = Map::new();
        for item in rows(section, "items") {
            held.insert(word(item, "name").into(), cast(&section["dice"]));
        }
        for key in [word(section, "key"), word(section, "copies")] {
            if !key.is_empty() {
                out[key] = Value::Object(held.clone());
            }
        }
    }
    for field in rows(section, "fields") {
        if field["dice"].is_object() && applies(field, &read) {
            out[word(field, "key")] = cast(&field["dice"]);
        }
    }
    Ok(out)
}

/// The form a builder draws, with every limit worked out for this draft.
pub fn form(plan: &Value, sheet: &Value) -> Value {
    let read = check(plan, sheet);
    let sheet = &read["sheet"];
    let sections: Vec<Value> = rows(plan, "sections")
        .iter()
        .filter(|section| word(section, "kind") != "rules" && applies(section, sheet))
        .map(|section| {
            let mut section = section.clone();
            let (low, high) = (section["min"].clone(), section["max"].clone());
            for key in ["min", "max"] {
                if section[key].is_object() {
                    section[key] = json!(number(&section[key], sheet, 0));
                }
            }
            if let Some(items) = section["items"].as_array_mut() {
                items.retain(|item| item["hidden"] != true);
                for item in items {
                    let mut seen = sheet.clone();
                    seen["each"] = item.clone();
                    for (key, whole) in [("min", &low), ("max", &high)] {
                        let limit = if item[key].is_null() {
                            whole.clone()
                        } else {
                            item[key].clone()
                        };
                        if !limit.is_null() {
                            item[key] = json!(number(&limit, &seen, 0));
                        }
                    }
                }
            }
            if rolls(&section) {
                section["roll"] = json!(true);
            }
            if section["kind"] == "picks" {
                section["options"] = json!(offered(&section, sheet));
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

/// What an author has to repair before anyone can make a character.
pub fn faults(plan: &Value) -> Vec<Fault> {
    let mut out = Vec::new();
    let mut fault = |path: &str, message: &str| {
        out.push(Fault {
            path: path.into(),
            message: message.into(),
        });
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
        if word(section, "title").is_empty() && kind != "rules" {
            fault(&format!("{path}.title"), "give this part a title");
        }
        formulas.push((format!("{path}.when"), &section["when"]));
        if matches!(kind, "picks" | "list") {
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
        if matches!(kind, "ratings" | "picks" | "list") {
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
            if shape == "choice" && rows(field, "options").is_empty() {
                fault(&format!("{path}.options"), "add something to choose");
            }
            for key in ["when", "min", "max"] {
                formulas.push((format!("{path}.{key}"), &field[key]));
            }
            for part in ["count", "sides", "plus"] {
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
            for part in ["count", "sides", "plus"] {
                formulas.push((format!("{path}.dice.{part}"), &section["dice"][part]));
            }
            if word(section, "id").is_empty() {
                fault(&format!("{path}.id"), "name the part these dice fill in");
            }
        }
        if section["budget"].is_object() {
            formulas.push((format!("{path}.budget.total"), &section["budget"]["total"]));
            formulas.push((format!("{path}.budget.from"), &section["budget"]["from"]));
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
    for key in ["ref", "has", "count", "sum"] {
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
