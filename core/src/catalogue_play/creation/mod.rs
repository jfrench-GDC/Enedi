//! The rules for making a character: what a player's choices add up to, and
//! what is still missing before the character may be played.
//!
//! Each kind of sheet has a function that takes the player's draft, works out
//! every number that follows from it, spends the budgets, and says what is
//! wrong. The lists they read (classes, skills, weapons and their numbers) are
//! data, in `core/data/character_tables.json`.

mod form;
mod plain;
mod points;
mod scores;
mod trades;

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Map, Value};

use super::dice::Dice;
use super::forge::own_die;
use super::start;
use super::table::{refuse, Play, Table};
use super::value::*;

static TABLES: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/character_tables.json")).unwrap_or_default()
});
static ROUND_COST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(.*?)\s*\((\d+)\)\s*$").ok());
static SQUARE_COST: LazyLock<Option<Regex>> =
    LazyLock::new(|| Regex::new(r"^(.*?)\s*\[\s*([+-]?\d+)\s*\]\s*$").ok());
static LAST_COST: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\((\d+)\)\s*$").ok());

pub(super) use form::{ready, sheet, starts_from};

/// No sheet holds a number past this, and sums of such numbers stay whole.
const MOST: i64 = 1_000_000_000;

/// Numbers by name, in the order they were written.
#[derive(Clone, Default)]
struct Rated(Vec<(String, i64)>);

impl Rated {
    fn get(&self, name: &str) -> Option<i64> {
        self.0.iter().find(|row| row.0 == name).map(|row| row.1)
    }

    fn or(&self, name: &str, unset: i64) -> i64 {
        self.get(name).unwrap_or(unset)
    }

    fn of(&self, name: &str) -> i64 {
        self.or(name, 0)
    }

    fn set(&mut self, name: &str, value: i64) {
        match self.0.iter_mut().find(|row| row.0 == name) {
            Some(row) => row.1 = value,
            None => self.0.push((name.into(), value)),
        }
    }

    fn add(&mut self, name: &str, more: i64) {
        self.set(name, self.of(name) + more);
    }

    fn values(&self) -> impl Iterator<Item = i64> + '_ {
        self.0.iter().map(|row| row.1)
    }

    fn sum(&self) -> i64 {
        self.values().sum()
    }

    /// Without the entries that are zero.
    fn filled(&self) -> Self {
        Self(self.0.iter().filter(|row| row.1 != 0).cloned().collect())
    }

    fn json(&self) -> Value {
        let map: Map<String, Value> = self
            .0
            .iter()
            .map(|(name, value)| (name.clone(), json!(value)))
            .collect();
        json!(map)
    }
}

/// The names a list holds, or the names a table is kept by.
fn names(table: &Value) -> Vec<String> {
    match table {
        Value::Object(map) => map.keys().cloned().collect(),
        _ => ids(table),
    }
}

fn numbers(table: &Value) -> Rated {
    let map = table.as_object().into_iter().flatten();
    Rated(map.map(|(name, n)| (name.clone(), whole(n))).collect())
}

/// Every name under every heading of a grouped list.
fn grouped(table: &Value) -> Vec<String> {
    let groups = table.as_object().into_iter().flatten();
    groups.flat_map(|(_, group)| ids(group)).collect()
}

fn number_or(value: &Value, unset: i64) -> i64 {
    let read = match value {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::Bool(yes) => Some(i64::from(*yes)),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    };
    read.unwrap_or(unset).clamp(-MOST, MOST)
}

/// A die with what is always added to it.
fn with_sign(die: &str, more: i64) -> String {
    if more == 0 {
        die.into()
    } else {
        format!("{die}{more:+}")
    }
}

fn cost_in(pattern: &Option<Regex>, line: &str) -> Option<(String, i64)> {
    let found = pattern.as_ref()?.captures(line)?;
    let cost = found[2].parse().unwrap_or(MOST).clamp(-MOST, MOST);
    Some((found[1].trim().to_string(), cost))
}

/// `Name (3)`.
fn round_cost(line: &str) -> Option<(String, i64)> {
    cost_in(&ROUND_COST, line)
}

/// `Name [-10]`.
fn square_cost(line: &str) -> Option<(String, i64)> {
    cost_in(&SQUARE_COST, line)
}

/// The number in brackets that ends a line, or nothing.
fn last_cost(line: &str) -> i64 {
    let found = LAST_COST.as_ref().and_then(|cost| cost.captures(line));
    found.map_or(0, |found| {
        found[1].parse().unwrap_or(MOST).clamp(-MOST, MOST)
    })
}

fn plural(count: i64) -> &'static str {
    if count == 1 {
        ""
    } else {
        "s"
    }
}

fn distinct(list: &[String]) -> i64 {
    let mut seen: Vec<&String> = list.iter().collect();
    seen.sort();
    seen.dedup();
    seen.len() as i64
}

/// The ruleset's own budgets and lists for a new character.
fn tuned(profile: &Value) -> Value {
    let mut rules = fields(&profile["rules"]["creation"]);
    rules.extend(fields(&profile["creation"]));
    json!(rules)
}

/// Whether this ruleset is `id`, or a copy of it.
fn descends(profile: &Value, id: &str) -> bool {
    profile["id"] == id || profile["forked_from"] == id
}

struct Draft<'a> {
    profile: &'a Value,
    rules: Value,
    sheet: Value,
    issues: Vec<String>,
    budgets: Vec<Value>,
    roll: &'a str,
    dice: Dice,
}

impl Draft<'_> {
    fn issue(&mut self, text: impl Into<String>) {
        let text = text.into();
        if !self.issues.contains(&text) {
            self.issues.push(text);
        }
    }

    fn budget(&mut self, label: &str, used: i64, total: i64, section: &str) {
        self.budgets
            .push(json!({"label": label, "used": used, "total": total, "section": section}));
        if used > total {
            self.issue(format!("{label}: {used} spent of {total}."));
        } else if used < total {
            self.issue(format!("{label}: {} still to spend.", total - used));
        }
    }

    fn rule(&self, key: &str, unset: i64) -> i64 {
        number_or(&self.rules[key], unset)
    }

    fn put(&mut self, key: &str, value: impl Into<Value>) {
        self.sheet[key] = value.into();
    }

    fn hp(&mut self, hp: i64) {
        self.put("hp", hp);
        self.put("max_hp", hp);
    }

    fn said(&self, key: &str) -> String {
        raw_text(&self.sheet[key])
    }

    fn blank(&self, key: &str) -> bool {
        text(&self.sheet[key]).is_empty()
    }

    fn number(&self, key: &str, unset: i64) -> i64 {
        number_or(&self.sheet[key], unset)
    }

    fn need_name(&mut self, noun: &str) {
        if self.blank("name") {
            self.issue(format!("Name your {noun}."));
        }
    }

    fn rated(&self, key: &str) -> Rated {
        let rows = self.sheet[key].as_object().into_iter().flatten();
        Rated(
            rows.filter(|(name, _)| !name.trim().is_empty())
                .map(|(name, value)| (name.clone(), number_or(value, 0)))
                .collect(),
        )
    }

    fn list(&self, key: &str) -> Vec<String> {
        let line = |row: &Value| match row {
            Value::Object(row) => either(
                text(row.get("name").unwrap_or(&Value::Null)),
                text(row.get("text").unwrap_or(&Value::Null)),
            ),
            row => text(row),
        };
        let lines: Vec<String> = match &self.sheet[key] {
            Value::String(text) => text.lines().map(|row| row.trim().to_string()).collect(),
            Value::Array(rows) => rows.iter().map(line).collect(),
            _ => Vec::new(),
        };
        lines.into_iter().filter(|row| !row.is_empty()).collect()
    }

    /// Keep a list as its lines.
    fn tidy(&mut self, key: &str) -> Vec<String> {
        let list = self.list(key);
        self.put(key, list.clone());
        list
    }

    /// The option picked at `key`, when it is one of these rules' options.
    fn choice(&mut self, key: &str, options: &[String], label: &str) -> Option<String> {
        let picked = text(&self.sheet[key]);
        let noun = label.to_lowercase();
        let article = if noun.starts_with(['a', 'e', 'i', 'o', 'u']) {
            "an"
        } else {
            "a"
        };
        if picked.is_empty() {
            self.issue(format!("Choose {article} {noun}."));
            return None;
        }
        if !options.contains(&picked) {
            self.issue(format!("{picked} is not {article} {noun} in these rules."));
            return None;
        }
        self.put(key, picked.clone());
        Some(picked)
    }

    fn within(&mut self, key: &str, names: &[String], low: i64, high: i64, label: &str) -> Rated {
        let rated = self.rated(key);
        for (name, _) in &rated.0 {
            if !names.contains(name) {
                let label = label.to_lowercase();
                self.issue(format!("{name} is not one of the {label}."));
            }
        }
        let mut kept = Rated::default();
        for name in names {
            let value = rated.or(name, low);
            if value < low || value > high {
                self.issue(format!(
                    "{name} must be {low}–{high} at creation (it is {value})."
                ));
            }
            kept.set(name, value);
        }
        kept
    }

    fn die(&mut self, sides: i64) -> i64 {
        self.dice.draw(&json!([[1, sides]])).iter().sum()
    }

    fn dice(&mut self, count: usize) -> i64 {
        (0..count).map(|_| self.die(6)).sum()
    }
}

/// Run a sheet's rules over a draft. `roll` names a part of it to throw for.
fn check(kind: &str, profile: &Value, sheet: &Value, roll: &str, seed: &Value) -> Value {
    let mut draft = Draft {
        profile,
        rules: tuned(profile),
        sheet: json!(fields(sheet)),
        issues: Vec::new(),
        budgets: Vec::new(),
        roll,
        dice: Dice::of(&json!({"seed": seed})),
    };
    let tables = &TABLES[kind];
    match kind {
        "amber" => trades::ranks(&mut draft, tables),
        "d20" => scores::d20(&mut draft, tables),
        "dicebound" => plain::dice(&mut draft),
        "ember" => plain::modifiers(&mut draft, tables),
        "fate" => plain::aspects(&mut draft, tables),
        "fifth" => scores::fifth(&mut draft, tables),
        "fitd" => plain::playbook(&mut draft, tables),
        "fourth" => scores::fourth(&mut draft, tables),
        "gumshoe" => trades::abilities(&mut draft, tables),
        "gurps" => trades::advantages(&mut draft, tables),
        "icrpg" => trades::cards(&mut draft, tables),
        "ore" => trades::sets(&mut draft, tables),
        "osr" => scores::rolled(&mut draft, tables),
        "percentile" => points::percentile(&mut draft, tables),
        "pool" => trades::archetype(&mut draft, tables),
        "quorum" => plain::seat(&mut draft, tables),
        "storyteller" => points::dots(&mut draft, tables),
        "tiny" => plain::traits(&mut draft, tables),
        _ => plain::written(&mut draft),
    }
    let name = text(&draft.sheet["name"]);
    draft.put("name", name);
    json!({
        "ok": draft.issues.is_empty(), "sheet": draft.sheet, "issues": draft.issues,
        "budgets": draft.budgets,
    })
}

pub(super) fn checked(kind: &str, profile: &Value, sheet: &Value) -> Value {
    check(kind, profile, sheet, "", &Value::Null)
}

/// Check a draft, throwing for a part of it first when asked. A throw keeps only
/// what the dice changed; the draft comes back with it.
pub(super) fn check_draft(
    kind: &str,
    profile: &Value,
    sheet: &Value,
    roll: &str,
    seed: &Value,
) -> (Value, Value) {
    let mut draft = json!(fields(sheet));
    let mut result = checked(kind, profile, &draft);
    if !roll.is_empty() {
        let rolled = check(kind, profile, &draft, roll, seed);
        for (key, value) in fields(&rolled["sheet"]) {
            if result["sheet"][&key] != value {
                draft[&key] = value;
            }
        }
        result = checked(kind, profile, &draft);
    }
    (draft, result)
}

/// What a request for a check on its own answers.
pub(super) fn answer(asked: &Value, profile: &Value) -> Value {
    let (draft, result) = check_draft(
        &raw_text(&asked["template"]),
        profile,
        &asked["sheet"],
        &raw_text(&asked["roll"]),
        &asked["seed"],
    );
    json!({"draft": draft, "result": result})
}

/// Numbers the ruleset declares for its own characters, as the seated sheet reads them.
fn own_numbers(member: &Value, profile: &Value, kind: &str) -> Map<String, Value> {
    let mut kept = fields(&member[kind]);
    for row in rows(&profile["character"][kind]) {
        let key = text(&row["id"]);
        if let Some(value) = member.get(&key).filter(|_| !key.is_empty()) {
            kept.entry(key).or_insert_with(|| value.clone());
        }
    }
    kept
}

impl Table {
    /// Lay a chosen character over this one. Where they stand, what they carry and
    /// what they know stay.
    fn become_member(&mut self, who: &str, member: &Value) {
        let mut sheet = fields(&start::sheet(member));
        for kind in ["fields", "tracks"] {
            let own = own_numbers(member, &self.profile, kind);
            if !own.is_empty() {
                sheet.insert(kind.into(), json!(own));
            }
        }
        // What a debate has used up is not part of the sheet.
        sheet.retain(|key, _| !key.starts_with("quorum_free_"));
        if let Some(data) = self.data_mut(who).as_object_mut() {
            for key in start::CREATED.iter().chain(&["fields", "tracks"]) {
                if !sheet.contains_key(*key) {
                    data.shift_remove(*key);
                }
            }
            data.extend(sheet);
        }
        let name = text(&member["name"]);
        if !name.is_empty() {
            self.campaign["entities"][who]["name"] = json!(name);
        }
    }

    /// Settle who the player is: the scenario's character as written, a ready-made
    /// one, or one they built, which has to pass the ruleset's rules.
    pub fn choose_character(&mut self, spec: &Value) -> Play<Value> {
        let actor = either(raw_text(&spec["actor"]), "pc");
        let who = &self.resolve(&actor)?;
        if self.data(who).get("sheet_chosen").is_none_or(truthy) {
            return refuse("This character is already chosen");
        }
        let kind = raw_text(&self.cast["template"]);
        let forged = kind == "dicebound";
        let mode = text(&spec["mode"]);
        let (member, source) = match mode.as_str() {
            "written" => (None, "written".to_string()),
            "forge" if forged => (None, "built".into()),
            "premade" => {
                let id = raw_text(&spec["premade"]);
                let row = rows(&self.cast["premades"])
                    .iter()
                    .find(|row| row["id"] == id.as_str());
                let issues = ids(&self.cast["unfit"][id.as_str()]);
                if !issues.is_empty() {
                    return refuse(issues[..issues.len().min(4)].join("; "));
                }
                let Some(row) = row else {
                    let id = quoted(&id);
                    return refuse(format!("No premade character {id} for this ruleset"));
                };
                (Some(row["sheet"].clone()), format!("premade:{id}"))
            }
            "build" => {
                let mut checked = checked(&kind, &self.profile, &spec["sheet"]);
                let issues = ids(&checked["issues"]);
                if !issues.is_empty() {
                    return refuse(issues[..issues.len().min(4)].join("; "));
                }
                (Some(checked["sheet"].take()), "built".into())
            }
            _ => {
                let mode = quoted(&mode);
                return refuse(format!("Unknown character choice {mode}"));
            }
        };
        if let Some(member) = &member {
            self.become_member(who, member);
        }
        let data = self.data_mut(who);
        data["sheet_chosen"] = json!(true);
        data["sheet_source"] = json!(source);
        if let Some(member) = member.filter(|_| forged) {
            let dice: Vec<Value> = rows(&member["dice"]).iter().map(own_die).collect();
            data["dice"] = json!(dice);
            data["dice_chosen"] = json!(true);
            data["vitals_chosen"] = json!(true);
            data["pool"] = json!({});
            self.count_faces(who);
        }
        let source = if mode == "forge" { mode } else { source };
        let told = json!({"actor": who, "name": self.name(who), "source": source});
        self.event("character_chosen", told.clone());
        let mut done = json!({"kind": "character_chosen"});
        for (key, value) in fields(&told) {
            done[&key] = value;
        }
        self.results.push(done.clone());
        self.settle();
        Ok(done)
    }
}
