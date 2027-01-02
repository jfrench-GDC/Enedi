//! Opponents that play by rules an author wrote, with nobody at their controls.
//!
//! A book lists the kinds of opponent it has in `opponents`. Each kind says how
//! many there are, the numbers they begin with, and an ordered list of rules. A
//! rule has a condition, a way to choose whom it is aimed at, and the action it
//! takes. When an opponent's turn comes the rules are read from the top, and the
//! first that fits is played, or each that fits when the author wants that. The
//! table is told what was chosen and why. What the players may not see is left
//! out of the reason, and whoever runs the table reads it in full.
//!
//! An opponent has balances, conditions and piles as a character has, and it is
//! nobody's seat: what a rule asks is put to a player. Which ones are here is
//! kept with the seating, so the same table played again has the same ones.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

/// The fields of one kind of opponent, of its rules, and of how a rule aims.
pub const KEYS: [&str; 13] = [
    "id",
    "label",
    "count",
    "starts",
    "out_at",
    "falls",
    "plays",
    "acts",
    "rules",
    "otherwise",
    "knows",
    "shows",
    "notes",
];
pub const RULE_KEYS: [&str; 7] = ["id", "label", "when", "most", "aims", "does", "notes"];
pub const AIM_KEYS: [&str; 4] = ["from", "where", "by", "ties"];
pub const BY_KEYS: [&str; 3] = ["of", "order", "label"];
/// Play the first rule that fits, as often as the kind acts, or each that fits once.
pub const PLAYS: [&str; 2] = ["first", "all"];
/// Whom a rule can choose from.
pub const FROM: [&str; 3] = ["everyone", "opponents", "self"];
/// How a tie that every number leaves is settled.
pub const TIES: [&str; 2] = ["first", "chance"];
/// Where the table keeps them, beside the turn.
pub const KEPT: &str = "opponents";
/// The collection that holds the opponents in play.
pub const COLLECTION: &str = "opponents";
/// The most that can be in play at once.
pub const MOST: usize = 60;
/// How many opponent turns may end before a player does.
pub const IN_A_ROW: usize = 200;
/// How many follow steps a finite phase may take, including actions, falls and turn endings.
pub const MOST_PASSES: usize = 100_000;

type Faults = Vec<(String, &'static str)>;

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn words<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("").trim()
}

/// What an author calls something, or its id.
pub fn label(row: &Value) -> &str {
    match words(row, "label") {
        "" => words(row, "id"),
        label => label,
    }
}

/// The kinds of opponent in a book.
pub fn kinds(document: &Value) -> &[Value] {
    rows(document, "opponents")
}

/// Whether this book has opponents that play by rules.
pub fn used(document: &Value) -> bool {
    !kinds(document).is_empty()
}

pub fn kind<'a>(document: &'a Value, id: &str) -> Option<&'a Value> {
    kinds(document).iter().find(|row| row["id"] == id)
}

/// Every opponent the table remembers, also one that has just fallen.
pub fn roster(seating: &Value) -> &[Value] {
    rows(&seating[KEPT], "rows")
}

/// The opponents in play, in the order they came.
pub fn here(seating: &Value) -> Vec<String> {
    let up = roster(seating).iter().filter(|row| row["out"] != true);
    up.filter_map(|row| row["id"].as_str())
        .map(str::to_string)
        .collect()
}

pub fn is(seating: &Value, name: &str) -> bool {
    roster(seating).iter().any(|row| row["id"] == name)
}

/// The kind an opponent is of.
pub fn kind_of<'a>(document: &'a Value, seating: &Value, name: &str) -> Option<&'a Value> {
    let row = roster(seating).iter().find(|row| row["id"] == name)?;
    kind(document, row["kind"].as_str()?)
}

/// What to call whoever this is: an opponent, or a character by the names kept here.
pub fn called(seating: &Value, name: &str) -> String {
    let row = roster(seating).iter().find(|row| row["id"] == name);
    let kept = &seating[KEPT]["names"][name];
    row.map_or(kept, |row| &row["name"])
        .as_str()
        .unwrap_or(name)
        .to_string()
}

/// Keep what the characters are called, so that an opponent can say whom it chose.
pub fn name_seats<'a>(
    document: &Value,
    seating: &mut Value,
    names: impl Iterator<Item = (&'a str, &'a str)>,
) {
    if !used(document) {
        return;
    }
    let names: Map<String, Value> = names
        .map(|(id, name)| (id.to_string(), json!(name)))
        .collect();
    if !seating.is_object() {
        *seating = json!({});
    }
    seating[KEPT]["names"] = Value::Object(names);
}

/// Put one more opponent of a kind in play, and say what it is known by.
pub fn join(seating: &mut Value, kind: &Value, alone: bool) -> String {
    let id = words(kind, "id").to_string();
    let kept = &mut seating[KEPT];
    let mut number = kept["made"][&id].as_u64().unwrap_or(0) + 1;
    // A character may have the same name as an opponent would get.
    while kept["names"][format!("{id}-{number}")].is_string() {
        number += 1;
    }
    kept["made"][&id] = json!(number);
    let name = match alone {
        true => label(kind).to_string(),
        false => format!("{} {number}", label(kind)),
    };
    let own = format!("{id}-{number}");
    let row = json!({"id": own, "kind": id, "name": name});
    match kept["rows"].as_array_mut() {
        Some(rows) => rows.push(row),
        None => kept["rows"] = json!([row]),
    }
    own
}

/// What this table keeps of its opponents for one that is no longer there.
pub fn forget(seating: &mut Value, name: &str) {
    for part in ["rows", "due"] {
        if let Some(rows) = seating[KEPT][part].as_array_mut() {
            rows.retain(|row| row["id"] != name && *row != name);
        }
    }
}

/// Each opponent as the people of a scene are listed, standing where `place` is.
pub fn people(seating: &Value, place: &str) -> Vec<Value> {
    (roster(seating).iter())
        .map(|row| {
            json!({"id": row["id"], "name": row["name"], "kind": "enemy",
                "alive": row["out"] != true, "present": true, "location": place,
                "hidden": false, "template": "", "opponent": true})
        })
        .collect()
}

/// What only some can see, by the name a rule reads it under.
pub fn private(document: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (list, name) in [
        ("resources", "resource"),
        ("tracks", "track"),
        ("zones", "zone"),
        ("values", "value"),
    ] {
        for row in rows(document, list) {
            if matches!(row["visibility"].as_str(), Some("owner" | "gm")) {
                out.insert(format!("{name}.{}", words(row, "id")));
            }
        }
    }
    // A number worked out from something hidden gives it away.
    loop {
        let before = out.len();
        for row in rows(document, "derived") {
            if !reads(row, &out, true).is_empty() {
                out.insert(format!("derived.{}", words(row, "id")));
            }
        }
        if out.len() == before {
            return out;
        }
    }
}

/// Which of `names` a rule reads. What an opponent reads of itself is its own to
/// know, so that counts only with `own`.
pub fn reads(node: &Value, names: &BTreeSet<String>, own: bool) -> BTreeSet<String> {
    fn walk(node: &Value, names: &BTreeSet<String>, own: bool, out: &mut BTreeSet<String>) {
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| walk(row, names, own, out)),
            Value::Object(map) => {
                let open = node["reading"] == "count";
                let named = node["ref"].as_str().filter(|_| !open);
                let of = node["item"].as_str();
                let aimed = named.and_then(|name| name.strip_prefix("aim."));
                let found = of.or(aimed).or(named.filter(|_| own));
                if let Some(name) = found.filter(|name| names.contains(*name)) {
                    out.insert(name.to_string());
                }
                map.values().for_each(|child| walk(child, names, own, out));
            }
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(node, names, own, &mut out);
    out
}

/// Every condition and number an opponent's rules read, and where each stands.
/// The flag says that it looks at one character after another.
pub fn read_in(document: &Value) -> Vec<(String, &Value, &'static str, bool)> {
    let mut out = Vec::new();
    for (at, kind) in kinds(document).iter().enumerate() {
        let at = format!("opponents.{at}");
        for key in ["count", "acts"] {
            if !kind[key].is_null() {
                out.push((format!("{at}.{key}"), &kind[key], "number", false));
            }
        }
        for (id, number) in kind["starts"].as_object().into_iter().flatten() {
            out.push((format!("{at}.starts.{id}"), number, "number", false));
        }
        for (slot, rule) in rows(kind, "rules").iter().enumerate() {
            let at = format!("{at}.rules.{slot}");
            if !rule["when"].is_null() {
                out.push((format!("{at}.when"), &rule["when"], "boolean", false));
            }
            let aims = &rule["aims"];
            if !aims["where"].is_null() {
                let at = format!("{at}.aims.where");
                out.push((at, &aims["where"], "boolean", true));
            }
            for (n, by) in rows(aims, "by").iter().enumerate() {
                out.push((format!("{at}.aims.by.{n}.of"), &by["of"], "number", true));
            }
        }
    }
    out
}

fn extra_keys(row: &Value, known: &[&str], at: &str, out: &mut Faults) {
    for key in row.as_object().into_iter().flatten().map(|(key, _)| key) {
        if !known.contains(&key.as_str()) {
            out.push((format!("{at}.{key}"), "opponents have no such field"));
        }
    }
}

/// Whether the steps of an action wait for whoever takes it, which an opponent
/// cannot answer. Looks into the actions it calls.
fn asks_itself(document: &Value, id: &str, seen: &mut BTreeSet<String>) -> bool {
    if !seen.insert(id.to_string()) {
        return false;
    }
    let Some(rule) = rows(document, "procedures").iter().find(|r| r["id"] == id) else {
        return false;
    };
    if matches!(
        rule["automation_level"].as_str(),
        Some("assisted" | "manual")
    ) {
        return true;
    }
    fn walk(document: &Value, steps: &Value, seen: &mut BTreeSet<String>) -> bool {
        let mut steps = steps.as_array().into_iter().flatten();
        steps.any(|step| {
            let asks = match step["op"].as_str().unwrap_or("") {
                // What it pays with is settled for it: the first way it can.
                "choice" | "select" => {
                    let asked = step["ask"].is_object() || step["sealed"].is_object();
                    !asked && step["participant"].is_null()
                }
                "call" => asks_itself(document, step["procedure"].as_str().unwrap_or(""), seen),
                _ => false,
            };
            asks || ["steps", "then", "else"]
                .iter()
                .any(|key| walk(document, &step[*key], seen))
        })
    }
    walk(document, &rule["steps"], seen)
}

/// What is wrong with the opponents an author wrote, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let list = &document["opponents"];
    if list.is_null() {
        return out;
    }
    if !list.is_array() {
        out.push(("opponents".into(), "list the kinds of opponent"));
        return out;
    }
    let actions = rows(document, "procedures");
    let action = |id: &Value| actions.iter().find(|row| row["id"] == *id);
    let hidden = private(document);
    let known = |list: &str, id: &str| rows(document, list).iter().any(|row| row["id"] == id);
    let mut seen = BTreeSet::new();
    for (at, kind) in kinds(document).iter().enumerate() {
        let at = format!("opponents.{at}");
        extra_keys(kind, &KEYS, &at, &mut out);
        let id = words(kind, "id");
        if id.is_empty() || !seen.insert(id) {
            out.push((format!("{at}.id"), "each kind needs an id of its own"));
        }
        if words(kind, "label").is_empty() {
            out.push((format!("{at}.label"), "give this kind of opponent a name"));
        }
        let plays = &kind["plays"];
        if !plays.is_null() && !plays.as_str().is_some_and(|p| PLAYS.contains(&p)) {
            out.push((format!("{at}.plays"), "choose how the rules are read"));
        }
        for name in kind["starts"].as_object().into_iter().flatten() {
            if !known("resources", name.0) {
                let text = "choose a balance this book has";
                out.push((format!("{at}.starts.{}", name.0), text));
            }
        }
        let falls_at = &kind["out_at"];
        if !falls_at.is_null() {
            if !known("resources", words(falls_at, "resource")) {
                let text = "choose the balance that decides it";
                out.push((format!("{at}.out_at.resource"), text));
            }
            if !falls_at["at"].is_null() && !falls_at["at"].is_i64() {
                out.push((format!("{at}.out_at.at"), "give a whole number"));
            }
        }
        for (slot, id) in rows(kind, "knows").iter().enumerate() {
            if !id.as_str().is_some_and(|id| hidden.contains(id)) {
                let text = "choose something players keep hidden";
                out.push((format!("{at}.knows.{slot}"), text));
            }
        }
        for (slot, id) in rows(kind, "shows").iter().enumerate() {
            let at = format!("{at}.shows.{slot}");
            let id = id.as_str().unwrap_or("");
            if !known("resources", id) {
                out.push((at, "choose a balance this book has"));
            } else if hidden.contains(&format!("resource.{id}")) {
                out.push((at, "players cannot see this balance"));
            }
        }
        let mut does = Vec::new();
        for key in ["falls", "otherwise"] {
            if !kind[key].is_null() {
                does.push((format!("{at}.{key}"), &kind[key], false));
            }
        }
        if rows(kind, "rules").is_empty() && kind["otherwise"].is_null() {
            out.push((format!("{at}.rules"), "say what this opponent does"));
        }
        let mut named = BTreeSet::new();
        for (slot, rule) in rows(kind, "rules").iter().enumerate() {
            let at = format!("{at}.rules.{slot}");
            extra_keys(rule, &RULE_KEYS, &at, &mut out);
            let id = words(rule, "id");
            if id.is_empty() || !named.insert(id) {
                out.push((format!("{at}.id"), "each rule needs an id of its own"));
            }
            let most = &rule["most"];
            if !most.is_null() && !most.as_u64().is_some_and(|n| (1..=99).contains(&n)) {
                let text = "how often in a turn is a whole number, 1 to 99";
                out.push((format!("{at}.most"), text));
            }
            does.push((
                format!("{at}.does"),
                &rule["does"],
                rule["aims"].is_object(),
            ));
            let aims = &rule["aims"];
            if aims.is_null() {
                continue;
            }
            let at = format!("{at}.aims");
            extra_keys(aims, &AIM_KEYS, &at, &mut out);
            if !aims["from"].as_str().is_some_and(|f| FROM.contains(&f)) {
                out.push((format!("{at}.from"), "choose whom to choose from"));
            }
            let ties = &aims["ties"];
            if !ties.is_null() && !ties.as_str().is_some_and(|t| TIES.contains(&t)) {
                out.push((format!("{at}.ties"), "choose how a tie is settled"));
            }
            for (n, by) in rows(aims, "by").iter().enumerate() {
                let at = format!("{at}.by.{n}");
                extra_keys(by, &BY_KEYS, &at, &mut out);
                if by["of"].is_null() {
                    out.push((format!("{at}.of"), "choose the number to go by"));
                }
                if !matches!(by["order"].as_str(), None | Some("highest" | "lowest")) {
                    out.push((format!("{at}.order"), "choose the highest or the lowest"));
                }
            }
        }
        for (at, id, aims) in does {
            let Some(rule) = action(id) else {
                out.push((at, "choose an action for this opponent to take"));
                continue;
            };
            let aimed = crate::offers::target_use(document, rule).another;
            if aimed && !aims && !at.ends_with(".falls") {
                out.push((at.clone(), "say whom this is aimed at"));
            }
            let inputs = rows(rule, "inputs").iter();
            if inputs.clone().any(|slot| slot["source"].is_null()) {
                out.push((at.clone(), "nobody is there to fill in what this asks for"));
            }
            let id = id.as_str().unwrap_or("");
            if asks_itself(document, id, &mut BTreeSet::new()) {
                let text = "an opponent cannot answer a question, so have the action ask a player";
                out.push((at, text));
            }
        }
    }
    for (at, node, _, _) in read_in(document) {
        let slot: usize = at.split('.').nth(1).map_or(0, |n| n.parse().unwrap_or(0));
        let knows = rows(&kinds(document)[slot], "knows");
        let peeks = reads(node, &hidden, false);
        if peeks.iter().any(|name| !knows.iter().any(|id| id == name)) {
            let text = "players keep this hidden, so say that this opponent knows it first";
            out.push((at.clone(), text));
        }
        if reads_facts(node) {
            out.push((at, "an opponent does not know what the players found out"));
        }
    }
    out
}

fn reads_facts(node: &Value) -> bool {
    match node {
        Value::Array(rows) => rows.iter().any(reads_facts),
        Value::Object(map) => map.contains_key("fact") || map.values().any(reads_facts),
        _ => false,
    }
}

/// The opponents as every seat sees them: who is there, and the numbers the
/// author shows.
pub fn shown(view: &Value) -> Vec<Value> {
    let seating = &view["seating"];
    (roster(seating).iter())
        .filter(|row| row["out"] != true)
        .map(|row| {
            let id = words(row, "id");
            let kind = kind(view, words(row, "kind")).unwrap_or(&Value::Null);
            let numbers: Vec<Value> = (rows(kind, "shows").iter())
                .filter_map(Value::as_str)
                .map(|name| {
                    let meta = &view["resources"][name];
                    let label = meta["label"].as_str().unwrap_or(name);
                    json!({"label": label, "value": crate::offers::amount(view, name, id)})
                })
                .collect();
            json!({"id": id, "name": row["name"], "numbers": numbers})
        })
        .collect()
}
