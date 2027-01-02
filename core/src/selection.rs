//! Choosing from a collection, sorting one, and checking a choice again.
//!
//! A `gather` step lets the rules pick: it filters a collection, groups it, puts
//! it in order and takes the first few. A `select` step asks a player: to choose
//! some of it, to share a number out over it, or to give each thing a job. Both
//! keep what was picked under a name, for a repeat, a sum or a change to each.
//! A `recheck` step looks again at something picked earlier and says what
//! happens when part of it can no longer be.
//!
//! A collection holds characters, cards or dice. What a rule reads from each of
//! them is `{"item": field}`, so one rule can compare it with whoever is acting.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// How a player picks: which things, how much for each, or what each is for.
pub const HOW: [&str; 3] = ["some", "share", "assign"];
/// What happens when there is nothing to pick from, or too little.
pub const NONE: [&str; 2] = ["refuse", "skip"];
/// Who wins a tie for the last place a `gather` step fills.
pub const TIES: [&str; 4] = ["first", "all", "none", "chance"];
/// What a `recheck` step does about a thing that can no longer be picked.
pub const GONE: [&str; 3] = ["drop", "again", "stop"];
/// What a sum over picked things can work out.
pub const DOES: [&str; 4] = ["count", "sum", "highest", "lowest"];
/// The characters a collection can hold, by where they stand.
pub const PEOPLE: [&str; 5] = ["others", "everyone", "foes", "self", "target"];
/// The most things one question puts in front of a player.
pub const MOST: usize = 200;
/// The name that stands for the thing a rule is looking at.
pub const ITEM: &str = "item";

/// The name that holds what was picked, with the amount or the job of each.
pub fn ledger(name: &str) -> String {
    format!("picked.{name}")
}

/// Whether a rule anywhere in this document picks from a collection.
pub fn used(document: &Value) -> bool {
    fn picks(node: &Value) -> bool {
        match node {
            Value::Array(rows) => rows.iter().any(picks),
            Value::Object(map) => {
                matches!(
                    map.get("op").and_then(Value::as_str),
                    Some("select" | "gather" | "contest")
                ) || (!map.contains_key("lit") && map.values().any(picks))
            }
            _ => false,
        }
    }
    picks(&document["procedures"])
}

/// Whether a step changes the characters that another step found.
pub fn finds_seats(target: &Value) -> bool {
    ["asked", "picked", "event"]
        .iter()
        .any(|found| target[*found].is_string())
}

/// Whether a step picks from whoever the action is aimed at.
pub fn needs_aim(step: &Value) -> bool {
    ["from", "without"]
        .iter()
        .any(|field| sources(&step[*field]).contains(&"target"))
}

/// The collections a step picks from, in the order the author named them.
pub fn sources(from: &Value) -> Vec<&str> {
    match from {
        Value::Array(rows) => rows.iter().filter_map(Value::as_str).collect(),
        one => one.as_str().into_iter().collect(),
    }
}

/// What a collection holds. A list an earlier step made holds what that did.
pub fn kind_of(source: &str, known: &BTreeMap<String, String>) -> Option<String> {
    if PEOPLE.contains(&source) {
        return Some("seat".into());
    }
    let (sort, name) = source.split_once('.')?;
    match sort {
        // Cards under those of a pile, and cards in the piles of the other players.
        "under" | "theirs" => known
            .contains_key(&format!("zone.{name}"))
            .then(|| "card".into()),
        "asked" => {
            let question = name.split('.').next().unwrap_or("");
            (known.contains_key(&crate::questions::ledger(question))).then(|| "seat".into())
        }
        "zone" => known.contains_key(source).then(|| "card".into()),
        "roll" => known
            .get(name)
            .is_some_and(|kind| kind.starts_with("roll"))
            .then(|| "die".into()),
        "list" => known.get(&ledger(name)).cloned(),
        "regions" => known.contains_key(source).then(|| "region".into()),
        _ => None,
    }
}

/// Whether a rule can read this from a thing of this kind, and what it gives.
pub fn field_type(kind: &str, field: &str) -> Option<&'static str> {
    match field {
        "self" => return Some("entity"),
        "amount" | "place" => return Some("number"),
        _ => {}
    }
    if kind == "seat" && field.starts_with("condition.") {
        return Some("boolean");
    }
    let found = match kind {
        "card" => field == "bonus" || field.starts_with("icon."),
        "seat" => {
            field.starts_with("derived.")
                || field.starts_with("resource.")
                || field.starts_with("track.")
        }
        "die" => matches!(field, "face" | "sides") || field.starts_with("symbol."),
        "region" => field == "worth",
        _ => false,
    };
    found.then_some("number")
}

/// Give every thing its own handle. Two copies of a card are two things, and the
/// same character found twice is one.
pub fn distinct(rows: Vec<Value>) -> Vec<Value> {
    let mut seen: BTreeMap<String, usize> = BTreeMap::new();
    let mut out = Vec::new();
    for mut row in rows {
        let id = row["id"].as_str().unwrap_or("").to_string();
        let copies = seen.entry(id.clone()).or_default();
        *copies += 1;
        if *copies > 1 {
            if row["kind"] != "card" {
                continue;
            }
            row["id"] = json!(format!("{id}#{copies}"));
        }
        out.push(row);
    }
    out
}

/// A thing as the question about it offers it.
pub fn option(row: &Value) -> Value {
    let mut out = json!({"id": row["id"], "label": row["label"]});
    if row["theirs"] == true {
        out["theirs"] = json!(true);
        out["seat"] = row["seat"].clone();
    }
    out
}

/// The picked things that are still there. Copies of a card have no identity of
/// their own, so one copy stands for another when the first has gone.
pub fn still_there(held: &[Value], mut open: Vec<Value>) -> Vec<Value> {
    let same = |row: &Value, one: &Value| crate::card_ties::same(row, &one["lay"]);
    // The very same handles first, so that a stand-in never takes one of them.
    let mut there: Vec<bool> = (held.iter())
        .map(|row| {
            let mut one = open.iter();
            let at = one.position(|one| one["id"] == row["id"] && same(row, one));
            at.map(|at| open.remove(at)).is_some()
        })
        .collect();
    for (row, there) in held.iter().zip(&mut there) {
        if !*there && row["kind"] == "card" {
            let at = open
                .iter()
                .position(|one| one["value"] == row["value"] && same(row, one));
            *there = at.map(|at| open.remove(at)).is_some();
        }
    }
    (held.iter().zip(there))
        .filter(|(_, there)| *there)
        .map(|(row, _)| row.clone())
        .collect()
}

/// One thing that a `gather` step weighs.
pub struct Weighed {
    pub row: Value,
    /// What it is sorted by.
    pub by: i64,
    /// What it shares with the others of its group.
    pub same: Value,
}

/// Keep only the things that come in a group of this size or more.
pub fn grouped(rows: Vec<Weighed>, size: i64) -> Vec<Weighed> {
    let sizes = rows.iter().fold(BTreeMap::new(), |mut sizes, row| {
        *sizes.entry(row.same.to_string()).or_insert(0i64) += 1;
        sizes
    });
    rows.into_iter()
        .filter(|row| sizes[&row.same.to_string()] >= size)
        .collect()
}

/// Put things in order and take the first few. Equal things keep the order they
/// were found in, unless `chance` mixes them first.
pub fn taken(
    mut rows: Vec<Weighed>,
    lowest: bool,
    take: Option<i64>,
    ties: &str,
    mut chance: impl FnMut(usize) -> usize,
) -> Vec<Value> {
    if ties == "chance" && take.is_some() {
        for at in (1..rows.len()).rev() {
            rows.swap(at, chance(at + 1));
        }
    }
    rows.sort_by(|a, b| match lowest {
        true => a.by.cmp(&b.by),
        false => b.by.cmp(&a.by),
    });
    let Some(take) = take else {
        return rows.into_iter().map(|row| row.row).collect();
    };
    let take = usize::try_from(take).unwrap_or(0);
    if take > 0 && take < rows.len() && rows[take - 1].by == rows[take].by {
        let edge = rows[take].by;
        match ties {
            "all" => rows.retain({
                let mut at = 0;
                move |row| {
                    at += 1;
                    at <= take || row.by == edge
                }
            }),
            "none" => {
                let mut at = 0;
                rows.retain(|row| {
                    at += 1;
                    at <= take && row.by != edge
                });
            }
            _ => rows.truncate(take),
        }
    } else {
        rows.truncate(take);
    }
    rows.into_iter().map(|row| row.row).collect()
}

/// The numbers a question holds its answer to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Limits {
    pub how: String,
    /// How many different things may be picked.
    pub least: i64,
    pub most: i64,
    /// What is shared out, and how much one thing may get.
    pub total: i64,
    pub each_least: i64,
    pub each_most: i64,
    /// Some of the total may be left over.
    pub spare: bool,
    pub ordered: bool,
    /// Each job: its id, its label, and how many things it takes.
    pub slots: Vec<Value>,
}

impl Limits {
    /// The same numbers, as a question carries them to its player.
    pub fn of(node: &Value) -> Self {
        Self {
            how: node["how"].as_str().unwrap_or("some").into(),
            least: number(&node["least"]),
            most: number(&node["most"]),
            total: number(&node["total"]),
            each_least: number(&node["each_least"]),
            each_most: number(&node["each_most"]),
            spare: node["spare"] == true,
            ordered: node["ordered"] == true,
            slots: node["slots"].as_array().cloned().unwrap_or_default(),
        }
    }

    pub fn to_value(&self) -> Value {
        let mut out = json!({"how": self.how, "least": self.least, "most": self.most});
        if self.how == "share" {
            out["total"] = json!(self.total);
            out["each_least"] = json!(self.each_least);
            out["each_most"] = json!(self.each_most);
            out["spare"] = json!(self.spare);
        }
        if self.how == "assign" {
            out["slots"] = json!(self.slots);
        }
        if self.ordered {
            out["ordered"] = json!(true);
        }
        out
    }

    /// Hold the limits to what so many things allow. `None` when no answer could
    /// meet them.
    pub fn fitted(mut self, things: usize) -> Option<Self> {
        let things = things as i64;
        self.most = self.most.min(things);
        if things == 0 || self.least > self.most {
            return None;
        }
        if self.how == "share" {
            self.each_most = self.each_most.min(self.total);
            self.shares().next()?;
        }
        if self.how == "assign" {
            let need: i64 = self.slots.iter().map(|slot| number(&slot["least"])).sum();
            if need > self.most {
                return None;
            }
        }
        Some(self)
    }

    /// How many things can share the total out. Five points at three or more
    /// apiece cannot all go out to two, unless some may be left over.
    fn shares(&self) -> impl Iterator<Item = i64> + '_ {
        (self.least..=self.most).filter(|count| {
            let reach = |each: i64| count.saturating_mul(each);
            (*count == 0 || self.each_least <= self.each_most)
                && reach(self.each_least) <= self.total
                && (self.spare || reach(self.each_most) >= self.total)
        })
    }
}

fn number(node: &Value) -> i64 {
    node.as_i64().unwrap_or(0)
}

fn things(count: i64) -> String {
    match count {
        1 => "1 thing".into(),
        count => format!("{count} things"),
    }
}

/// Hold an answer to its question. Gives back the things picked, each with its
/// amount or its job, or the reason the answer does not stand.
pub fn check(limits: &Limits, options: &[Value], picked: &Value) -> Result<Vec<Value>, String> {
    let given = picked.as_array().ok_or("Unknown option")?;
    let mut seen = BTreeSet::new();
    let mut rows: Vec<(usize, Value)> = Vec::new();
    for pick in given {
        let id = pick.get("id").unwrap_or(pick).as_str().unwrap_or("");
        if !seen.insert(id.to_string()) {
            return Err("Choose each one only once".into());
        }
        let Some(at) = options.iter().position(|row| row["id"] == id) else {
            return Err("That can no longer be chosen".into());
        };
        let mut row = options[at].clone();
        match limits.how.as_str() {
            "share" => {
                let amount = pick["amount"]
                    .as_i64()
                    .ok_or("Say how much each one gets")?;
                if amount == 0 {
                    continue;
                }
                if amount < limits.each_least.max(1) {
                    return Err(format!(
                        "Give each one at least {}",
                        limits.each_least.max(1)
                    ));
                }
                if amount > limits.each_most {
                    return Err(format!("Give each one at most {}", limits.each_most));
                }
                row["amount"] = json!(amount);
            }
            "assign" => {
                let slot = pick["slot"].as_str().unwrap_or("");
                if !limits.slots.iter().any(|row| row["id"] == slot) {
                    return Err("Unknown option".into());
                }
                row["slot"] = json!(slot);
            }
            _ => {}
        }
        rows.push((at, row));
    }
    let count = rows.len() as i64;
    if count < limits.least {
        return Err(format!("Choose at least {}", things(limits.least)));
    }
    if count > limits.most {
        return Err(format!("Choose at most {}", things(limits.most)));
    }
    if limits.how == "share" {
        let spent: i64 = rows.iter().map(|(_, row)| number(&row["amount"])).sum();
        if spent > limits.total || (spent < limits.total && !limits.spare) {
            let most = if limits.spare { "at most" } else { "exactly" };
            return Err(format!("Share out {most} {}", limits.total));
        }
    }
    for slot in &limits.slots {
        let held = rows.iter().filter(|(_, row)| row["slot"] == slot["id"]);
        let held = held.count() as i64;
        let name = slot["label"].as_str().or(slot["id"].as_str()).unwrap_or("");
        if held < number(&slot["least"]) {
            return Err(format!("{name} needs {}", things(number(&slot["least"]))));
        }
        if slot["most"].as_i64().is_some_and(|most| held > most) {
            return Err(format!("{name} takes {}", things(number(&slot["most"]))));
        }
    }
    if !limits.ordered {
        // The order of the presses means nothing here, so it changes nothing.
        rows.sort_by_key(|(at, _)| *at);
    }
    Ok(rows.into_iter().map(|(_, row)| row).collect())
}

/// One answer that stands, for a try-out where nobody is there to choose. It
/// picks as few things as it can, in the order they are listed.
pub fn simplest(limits: &Limits, options: &[Value]) -> Vec<Value> {
    let named = |count: i64| {
        let count = usize::try_from(count).unwrap_or(0);
        options.iter().take(count).map(|row| row["id"].clone())
    };
    match limits.how.as_str() {
        "share" => {
            let count = limits.shares().next().unwrap_or(0);
            let mut left = match limits.spare {
                true => 0,
                false => limits.total - count * limits.each_least,
            };
            named(count)
                .map(|id| {
                    let more = left.min(limits.each_most - limits.each_least).max(0);
                    left -= more;
                    json!({"id": id, "amount": limits.each_least + more})
                })
                .collect()
        }
        "assign" => {
            let needs = limits.slots.iter().flat_map(|slot| {
                let least = usize::try_from(number(&slot["least"])).unwrap_or(0);
                std::iter::repeat_n(&slot["id"], least)
            });
            named(limits.most)
                .zip(needs)
                .map(|(id, slot)| json!({"id": id, "slot": slot}))
                .collect()
        }
        _ => named(limits.least).map(|id| json!({"id": id})).collect(),
    }
}

/// What a request picked, when it answers a question of this kind.
pub fn answer(pause: &Value, command: &Value) -> Option<Value> {
    (pause["pick"].is_object() && command["picked"].is_array())
        .then(|| json!({"picked": command["picked"], "actor": command["actor"]}))
}

/// Only whoever chooses sees what there is to choose from.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            hide_workings(map);
            for key in ["pause", "waiting"] {
                let pause = map.get_mut(key).filter(|pause| pause["pick"].is_object());
                if let Some(pause) = pause.filter(|pause| pause["recipient"] != seat) {
                    for field in ["options", "handles"] {
                        pause[field] = json!([]);
                    }
                    pause["pick"] = json!({});
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

/// Take out what an unfinished rule has worked out so far. It names the cards
/// somebody looked at or picked, and no player's table reads it.
fn hide_workings(map: &mut serde_json::Map<String, Value>) {
    let Some(frames) = map.get_mut("frames").and_then(Value::as_array_mut) else {
        return;
    };
    for frame in frames.iter_mut().filter_map(Value::as_object_mut) {
        frame.retain(|key, _| matches!(key.as_str(), "procedure" | "actor" | "began"));
    }
    for key in ["projection", "snapshots", "tape"] {
        map.remove(key);
    }
}

/// The picked things a sum or a change is about: all of them, or one job's.
pub fn rows<'a>(held: &'a Value, node: &Value) -> Vec<&'a Value> {
    held["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| node["slot"].is_null() || row["slot"] == node["slot"])
        .collect()
}

/// The roll step that made a result.
pub fn made_by<'a>(steps: &'a Value, name: &str) -> Option<&'a Value> {
    steps.as_array()?.iter().find_map(|step| {
        if step["op"] == "roll" && step["as"] == name {
            return Some(step);
        }
        ["steps", "then", "else"]
            .iter()
            .find_map(|key| made_by(&step[*key], name))
    })
}

type Faults = Vec<(String, String)>;

/// What is wrong with a step that picks, and where. `kind` is what its
/// collections hold, when that is known.
pub fn faults(step: &Value, known: &BTreeMap<String, String>) -> (Option<String>, Faults) {
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &str| out.push((field.to_string(), text.to_string()));
    let op = step["op"].as_str().unwrap_or("");
    let one_of = |field: &str, allowed: &[&str]| {
        let given = &step[field];
        given.is_null() || given.as_str().is_some_and(|name| allowed.contains(&name))
    };
    if op == "recheck" {
        let name = step["of"].as_str().unwrap_or("");
        let kind = known.get(&ledger(name)).cloned();
        if kind.is_none() {
            fault("of", "choose something an earlier step picked");
        }
        if !one_of("gone", &GONE) {
            fault("gone", "choose what happens when something is gone");
        }
        return (kind, out);
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name what is picked so later steps can use it");
    }
    let mut kinds = BTreeSet::new();
    let from = sources(&step["from"]);
    if from.is_empty() {
        fault("from", "choose what to pick from");
    }
    for source in from {
        match kind_of(source, known) {
            Some(kind) => {
                kinds.insert(kind);
            }
            None => fault("from", &format!("missing reference {source}")),
        }
    }
    for source in sources(&step["without"]) {
        if kind_of(source, known).is_none() {
            fault("without", &format!("missing reference {source}"));
        }
    }
    if kinds.len() > 1 {
        fault("from", "pick from things of one kind at a time");
    }
    if op == "gather" {
        if !one_of("ties", &TIES) {
            fault("ties", "choose who wins a tie");
        }
        if !one_of("order", &["highest", "lowest"]) {
            fault("order", "choose which comes first");
        }
        if !step["size"].is_null() && step["same"].is_null() {
            fault("same", "say what the things in a group share");
        }
        return (kinds.pop_first(), out);
    }
    if !one_of("how", &HOW) {
        fault("how", "choose how the player picks");
    }
    if !one_of("none", &NONE) {
        fault("none", "choose what happens when there is nothing to pick");
    }
    if step["how"] == "share" && step["total"].is_null() {
        fault("total", "say how much is shared out");
    }
    if step["how"] == "assign" {
        let slots = step["slots"].as_array();
        let ids: Vec<&str> = (slots.into_iter().flatten())
            .filter_map(|slot| slot["id"].as_str().filter(|id| !id.is_empty()))
            .collect();
        let unique: BTreeSet<&&str> = ids.iter().collect();
        if ids.is_empty() || Some(ids.len()) != slots.map(Vec::len) || unique.len() != ids.len() {
            fault("slots", "give each job a name of its own");
        }
        for (at, slot) in slots.into_iter().flatten().enumerate() {
            let most = slot["most"].as_i64();
            if most.is_some_and(|most| most < number(&slot["least"]).max(1)) {
                fault(
                    &format!("slots.{at}.most"),
                    "a job takes at least as many as it needs",
                );
            }
        }
    }
    if let Some(ask) = step.get("ask").filter(|ask| !ask.is_null()) {
        let who = ask["who"].as_str().unwrap_or("");
        if !crate::seats::WHO.contains(&who) || crate::seats::several(who) {
            fault("ask.who", "one player picks. Choose which seat is asked");
        }
        let extra = ask.as_object().into_iter().flatten();
        for (key, _) in extra.filter(|(key, _)| !matches!(key.as_str(), "who" | "when")) {
            fault(&format!("ask.{key}"), "a question has no such field");
        }
    }
    (kinds.pop_first(), out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats(names: &[&str]) -> Vec<Value> {
        names
            .iter()
            .map(|name| json!({"id": name, "value": name, "kind": "seat"}))
            .collect()
    }

    fn five() -> Limits {
        Limits {
            how: "share".into(),
            least: 2,
            most: 2,
            total: 5,
            each_least: 1,
            each_most: 5,
            ..Limits::default()
        }
    }

    #[test]
    fn a_question_opens_only_when_an_answer_could_stand() {
        let share = |least, total, each_least, each_most, spare| {
            let limits = Limits {
                least,
                total,
                each_least,
                each_most,
                spare,
                ..five()
            };
            limits.fitted(3).is_some()
        };
        assert!(
            !share(1, 5, 1, 2, false),
            "two at two apiece leave one over"
        );
        assert!(share(1, 5, 1, 2, true), "and that one may be left over");
        assert!(!share(2, 5, 3, 5, true), "two cannot have three each");
        assert!(share(0, 0, 1, 5, false), "nothing can go to nobody");
        assert!(!share(1, 0, 1, 5, false));
        let jobs = |most| {
            let slots = vec![json!({"id": "hit", "least": 2})];
            let limits = Limits {
                how: "assign".into(),
                most,
                slots,
                ..Limits::default()
            };
            limits.fitted(3).is_some()
        };
        assert!(jobs(2));
        assert!(!jobs(1), "one thing cannot fill two places");
    }

    #[test]
    fn a_copy_that_stays_is_still_there_when_another_leaves() {
        let cards = |ids: &[&str]| -> Vec<Value> {
            let rows = ids.iter();
            distinct(
                rows.map(|id| json!({"id": id, "value": id, "kind": "card"}))
                    .collect(),
            )
        };
        let held = cards(&["ash", "ash", "elm"]);
        let left = |ids: &[&str]| still_there(&held[1..], cards(ids)).len();
        assert_eq!(
            left(&["ash", "elm"]),
            2,
            "one ash was picked, and one is left"
        );
        assert_eq!(left(&["elm"]), 1);
        assert_eq!(still_there(&held, cards(&["ash", "elm"])).len(), 2);
    }

    #[test]
    fn the_simplest_answer_stands() {
        let there = seats(&["bo", "cy", "di"]);
        let slots = vec![
            json!({"id": "hit", "least": 2}),
            json!({"id": "hold", "least": 1}),
        ];
        let share = |each_least, each_most| Limits {
            least: 1,
            most: 3,
            each_least,
            each_most,
            ..five()
        };
        let all = [
            five(),
            share(1, 2),
            share(2, 3),
            Limits {
                how: "assign".into(),
                most: 3,
                slots,
                ..Limits::default()
            },
            Limits {
                how: "some".into(),
                least: 2,
                most: 3,
                ..Limits::default()
            },
        ];
        for limits in all {
            let limits = limits.fitted(there.len()).unwrap();
            let picked = Value::Array(simplest(&limits, &there));
            let held = check(&limits, &there, &picked);
            assert!(held.is_ok(), "{limits:?} {picked} {held:?}");
        }
    }

    #[test]
    fn a_share_is_held_to_its_total_and_its_targets() {
        let there = seats(&["bo", "cy", "di"]);
        let say = |rows: Value| check(&five(), &there, &rows);
        let good = say(json!([{"id": "cy", "amount": 2}, {"id": "bo", "amount": 3}])).unwrap();
        // Which one was pressed first changes nothing.
        assert_eq!(good[0]["id"], "bo");
        assert_eq!(good[1]["amount"], 2);
        for (rows, why) in [
            (
                json!([{"id": "bo", "amount": 2}, {"id": "bo", "amount": 3}]),
                "Choose each one only once",
            ),
            (
                json!([{"id": "bo", "amount": 3}, {"id": "cy", "amount": 3}]),
                "Share out exactly 5",
            ),
            (
                json!([{"id": "bo", "amount": 1}, {"id": "cy", "amount": 3}]),
                "Share out exactly 5",
            ),
            (
                json!([{"id": "bo", "amount": 5}]),
                "Choose at least 2 things",
            ),
            (
                json!([{"id": "bo", "amount": 5}, {"id": "cy", "amount": 0}]),
                "Choose at least 2 things",
            ),
            (
                json!([{"id": "bo", "amount": 6}, {"id": "cy", "amount": -1}]),
                "Give each one at most 5",
            ),
            (
                json!([{"id": "ogre", "amount": 5}]),
                "That can no longer be chosen",
            ),
            (json!([{"id": "bo"}]), "Say how much each one gets"),
            (json!("bo"), "Unknown option"),
        ] {
            assert_eq!(say(rows.clone()).unwrap_err(), why, "{rows}");
        }
    }

    #[test]
    fn limits_that_nothing_can_meet_leave_no_question() {
        assert!(five().fitted(2).is_some());
        assert!(five().fitted(1).is_none(), "two different targets");
        let apart = Limits {
            each_least: 3,
            each_most: 4,
            ..five()
        };
        assert!(apart.fitted(3).is_none());
        let tight = Limits {
            each_most: 2,
            ..five()
        };
        assert!(tight.fitted(9).is_none());
        let loose = Limits {
            how: "some".into(),
            least: 0,
            most: 9,
            ..Limits::default()
        };
        assert_eq!(loose.fitted(3).unwrap().most, 3);
    }

    #[test]
    fn a_tie_for_the_last_place_goes_as_the_author_says() {
        let rows = || {
            [("a", 3), ("b", 5), ("c", 3), ("d", 1)]
                .map(|(id, by)| Weighed {
                    row: json!(id),
                    by,
                    same: json!(by),
                })
                .into_iter()
                .collect::<Vec<_>>()
        };
        let take = |ties: &str| {
            let found = taken(rows(), false, Some(2), ties, |_| 0);
            found.iter().filter_map(Value::as_str).collect::<String>()
        };
        assert_eq!(take("first"), "ba");
        assert_eq!(take("all"), "bac");
        assert_eq!(take("none"), "b");
        assert!(["ba", "bc"].contains(&take("chance").as_str()));
        let low = taken(rows(), true, None, "first", |_| 0);
        assert_eq!(json!(low), json!(["d", "a", "c", "b"]));
        let pair = grouped(rows(), 2);
        assert_eq!(pair.len(), 2);
        assert!(taken(vec![], false, Some(2), "all", |_| 0).is_empty());
    }

    #[test]
    fn a_job_takes_the_things_it_needs() {
        let jobs = Limits {
            how: "assign".into(),
            most: 3,
            slots: vec![
                json!({"id": "total", "label": "Total", "least": 2, "most": 2}),
                json!({"id": "effect", "label": "Effect", "least": 0, "most": 1}),
            ],
            ..Limits::default()
        };
        let dice = seats(&["1", "2", "3"]);
        let say = |rows: Value| check(&jobs, &dice, &rows);
        let put = |id: &str, slot: &str| json!({"id": id, "slot": slot});
        assert!(say(json!([
            put("1", "total"),
            put("2", "total"),
            put("3", "effect")
        ]))
        .is_ok());
        let short = say(json!([put("1", "total"), put("3", "effect")]));
        assert_eq!(short.unwrap_err(), "Total needs 2 things");
        let twice = say(json!([put("1", "total"), put("1", "effect")]));
        assert_eq!(twice.unwrap_err(), "Choose each one only once");
        assert!(jobs.clone().fitted(1).is_none());
    }

    #[test]
    fn two_copies_of_a_card_are_two_things() {
        let card = json!({"id": "ace", "value": "ace", "kind": "card"});
        let rows = distinct(vec![card.clone(), card]);
        assert_eq!(rows[1]["id"], "ace#2");
        assert_eq!(rows[1]["value"], "ace");
        assert_eq!(distinct([seats(&["bo"]), seats(&["bo"])].concat()).len(), 1);
    }

    #[test]
    fn what_there_is_to_choose_from_stays_with_whoever_chooses() {
        let mut seen = json!({"pause": {"recipient": "ada", "pick": {"how": "some"},
            "options": [{"id": "ace"}], "handles": ["ace"]}});
        hide(&mut seen, "ada");
        assert_eq!(seen["pause"]["options"][0]["id"], "ace");
        hide(&mut seen, "bo");
        assert_eq!(seen["pause"]["options"], json!([]));
        assert!(!seen.to_string().contains("ace"));
    }
}
