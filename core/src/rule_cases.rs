//! Saved tests of a book's rules: who does what, from which start, with which
//! dice and answers, and what should come of it.
//!
//! A case is played on the trial table, by the same commands a live table
//! sends. The result keeps the table before and after, each step with what it
//! looked at, and the actions that opened or shut. Cases are a list under
//! `cases` in the book, outside the rules document, so a case never changes the
//! digest of a rule.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub use crate::journeys::desk::bench::{Draw, Held};
use crate::journeys::desk::{Desk, Person};
use crate::rule_index::{playable, How, Index, Unread};
use crate::rule_words;

/// The list in a book that holds its cases.
pub const LIST: &str = "cases";
/// Actions of a turn, which belong to no rule.
const END: &str = "end-turn";
const PASS: &str = "pass-turn";

/// An answer to a question, in the order the questions come.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Answer {
    /// Who answers. Empty is whoever was asked.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// The id of an option, `play` or `pass` for a reaction, `proceed` for the GM.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub option: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<i64>,
}

/// What should come of a case. What is left empty is not checked.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Expect {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub success: Option<bool>,
    /// The rule refuses to start, for a reason that has these words in it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub refused: Option<String>,
    /// Numbers, clocks, facts and so on as they should be afterwards.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub after: Vec<Held>,
    /// Actions that should become possible, and that should stop being possible.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub opens: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shuts: Vec<String>,
    /// Words the rule should say.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

/// What a case came to when it last ran, and the rule it ran against.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Last {
    pub status: Status,
    /// A digest of the rule, everything it uses and the case itself.
    pub basis: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Case {
    pub id: String,
    pub label: String,
    /// The definition being tested, such as `procedures.search` or
    /// `journeys.attacks.swing`.
    pub rule: String,
    /// The action to press, where a rule becomes more than one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub action: String,
    pub people: Vec<Person>,
    /// Who acts. Empty is the first player.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub actor: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// The numbers and answers that a rule takes, where only other rules run it.
    #[serde(skip_serializing_if = "Map::is_empty")]
    pub inputs: Map<String, Value>,
    /// Decides the dice and the shuffles that the case leaves open.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub seed: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub start: Vec<Held>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub draws: Vec<Draw>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Answer>,
    pub expect: Expect,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last: Option<Last>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Passed,
    Failed,
    /// It ran to its end, and the case expects nothing in particular.
    Ran,
    /// A question has no answer in the case.
    Unfinished,
    /// The case itself cannot be set up, for example because its rule is gone.
    #[default]
    Broken,
}

/// One thing that is different afterwards.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub who: String,
    /// Such as `resource.health`, `pile.hand` or `condition.dazed`.
    pub what: String,
    pub before: Value,
    pub after: Value,
}

/// An action that opened or shut.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Turned {
    pub who: String,
    pub action: String,
    pub label: String,
    /// Why it was shut before, or is shut now. Empty is out of reach.
    pub reason: String,
    /// The changes it depends on.
    pub because: Vec<String>,
}

/// One step that ran, and why it went as it did.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Step {
    pub rule: String,
    pub who: String,
    pub op: String,
    /// The step in words.
    pub says: String,
    /// What it looked at, such as `value.target` and the number it found.
    pub reads: Vec<Value>,
    /// For a step that decides: whether its condition held.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub met: Option<bool>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pub faces: Value,
    /// What the step worked out.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub made: Value,
    pub changes: Vec<Value>,
}

/// One thing the case expected.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub what: String,
    pub want: Value,
    pub got: Value,
    pub ok: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Outcome {
    pub case: String,
    pub status: Status,
    /// Why the rule refused, or what is wrong with the case.
    pub reason: String,
    pub success: Option<bool>,
    pub says: Vec<String>,
    pub before: BTreeMap<String, BTreeMap<String, Value>>,
    pub after: BTreeMap<String, BTreeMap<String, Value>>,
    pub changes: Vec<Change>,
    pub opened: Vec<Turned>,
    pub shut: Vec<Turned>,
    pub steps: Vec<Step>,
    pub rolls: Vec<Value>,
    pub checks: Vec<Check>,
    /// The question nobody answered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asking: Option<Value>,
    /// The rule this ran against.
    pub basis: String,
}

/// How well a rule is tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Cover {
    Tested,
    /// No case of its own, and a tested rule runs it.
    Through,
    Untested,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Covered {
    pub key: String,
    pub title: String,
    pub path: String,
    pub cover: Cover,
    pub cases: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Noted {
    pub case: String,
    pub label: String,
    pub rule: String,
    pub path: String,
    /// What it last came to. Nothing for a case that never ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
}

/// What still needs a test, a repair or another look.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub rules: Vec<Covered>,
    /// Cases whose last result was not what they expect.
    pub failed: Vec<Noted>,
    /// Cases never run, or last run before the rule or the case changed.
    pub older: Vec<Noted>,
    /// Numbers, settings, piles and facts that nothing reads.
    pub unread: Vec<Unread>,
}

/// The cases a book keeps.
pub fn cases(book: &Value) -> Result<Vec<Case>, String> {
    match &book[LIST] {
        Value::Null => Ok(Vec::new()),
        list => serde_json::from_value(list.clone()).map_err(|err| format!("cases: {err}")),
    }
}

/// The book in the one shape that the sentences and digests read.
fn shaped(book: &Value) -> Value {
    if book["mechanics"].is_object() {
        return book.clone();
    }
    let mut shaped = book.clone();
    let mut mechanics = book["rules"].as_object().cloned().unwrap_or_default();
    mechanics.insert("procedures".into(), book["procedures"].clone());
    shaped["mechanics"] = Value::Object(mechanics);
    shaped
}

/// What the result of a case depends on: the rule, what it uses, and the case.
pub fn basis(book: &Value, case: &Case) -> String {
    based(&Index::of(book), case)
}

fn based(index: &Index, case: &Case) -> String {
    let case = Case {
        last: None,
        label: String::new(),
        ..case.clone()
    };
    // The end of a turn is no rule of its own, and any rule can answer it.
    let behind = match case.action.as_str() {
        END | PASS => index.behind(""),
        _ if index.entry(&case.rule).is_none() => BTreeMap::new(),
        _ => index.behind(&case.rule),
    };
    rule_words::digest(&json!({"rules": behind, "case": case}))
}

/// Play one case. The book and the case stay as they are.
pub fn run(book: &Value, case: &Case) -> Outcome {
    let index = Index::of(book);
    play(book, &index, case)
}

/// Play every case of a book, in its order.
pub fn run_all(book: &Value) -> Result<Vec<Outcome>, String> {
    let index = Index::of(book);
    Ok(cases(book)?
        .iter()
        .map(|case| play(book, &index, case))
        .collect())
}

/// The case with this result kept on it.
pub fn kept(case: &Case, outcome: &Outcome) -> Case {
    Case {
        last: Some(Last {
            status: outcome.status,
            basis: outcome.basis.clone(),
        }),
        ..case.clone()
    }
}

/// The action that plays a rule, and the document it is played in.
fn pressed(book: &Value, index: &Index, case: &Case) -> Result<(String, Value), String> {
    let mut document = playable(book)?;
    if [END, PASS].contains(&case.action.as_str()) {
        return Ok((case.action.clone(), document));
    }
    let gone = || format!("{} is not in this book any more", case.rule);
    let rule = index.entry(&case.rule).ok_or_else(gone)?;
    let offers: Vec<&str> = (index.links())
        .filter(|link| link.from == rule.key && link.how == How::Offers)
        .filter_map(|link| link.to.strip_prefix("offers."))
        .collect();
    if !case.action.is_empty() {
        if offers.contains(&case.action.as_str()) {
            return Ok((case.action.clone(), document));
        }
        return Err(format!("{} does not offer {}", rule.title, case.action));
    }
    if let Some(action) = offers.first() {
        return Ok((action.to_string(), document));
    }
    if rule.kind != "procedures" {
        return Err(format!("{} is not something to press", rule.title));
    }
    // A rule that only other rules run is run here by a rule of the case's own.
    let rows = document["procedures"].as_array_mut();
    let rows = rows.ok_or("This book has no rules to run")?;
    let row = rows.iter().find(|row| row["id"] == rule.id.as_str());
    let row = row.ok_or_else(gone)?;
    let mut inputs = Map::new();
    for input in row["inputs"].as_array().into_iter().flatten() {
        let name = input["name"].as_str().unwrap_or("");
        let given = case.inputs.get(name);
        let given = given.ok_or_else(|| format!("Say what {name} is for {}", rule.title))?;
        inputs.insert(name.into(), json!({"lit": given}));
    }
    let own = format!("case-{}", rule.id);
    let caller = json!({
        "id": own, "label": rule.title, "actor": "self", "player_action": true,
        "automation_level": "automated", "inputs": [], "outputs": row["outputs"],
        "steps": [{"op": "call", "procedure": rule.id, "inputs": inputs}],
    });
    rows.push(caller);
    Ok((own, document))
}

fn play(book: &Value, index: &Index, case: &Case) -> Outcome {
    let shaped = shaped(book);
    let mut out = Outcome {
        case: case.id.clone(),
        basis: based(index, case),
        ..Outcome::default()
    };
    if let Err(reason) = played(book, &shaped, index, case, &mut out) {
        out.status = Status::Broken;
        out.reason = reason;
    }
    out
}

fn played(
    book: &Value,
    shaped: &Value,
    index: &Index,
    case: &Case,
    out: &mut Outcome,
) -> Result<(), String> {
    let (action, document) = pressed(book, index, case)?;
    let people = if case.people.is_empty() {
        vec![Person {
            id: "player".into(),
            name: "Player".into(),
            kind: "pc".into(),
            ..Person::default()
        }]
    } else {
        case.people.clone()
    };
    let actor = match case.actor.as_str() {
        "" => (people.iter().find(|one| one.kind == "pc"))
            .map(|one| one.id.clone())
            .ok_or("A case needs a player")?,
        actor => actor.to_string(),
    };
    for who in [&actor, &case.target] {
        if !who.is_empty() && !people.iter().any(|one| &one.id == who) {
            return Err(format!("{who} is not at this table"));
        }
    }
    let mut desk = Desk::new(&document, people, &case.seed)?;
    desk.lay(&case.start, &case.draws)?;
    out.before = desk.seen();
    let first = desk.offered()?;

    let target = Some(case.target.as_str()).filter(|who| !who.is_empty());
    let mut told = desk.press(&actor, &action, target);
    let mut answers = case.answers.iter();
    let mut left_over = 0;
    while let Ok(now) = &told {
        out.success = now.success;
        if desk.question().is_none() {
            left_over = answers.len();
            break;
        }
        let Some(answer) = answers.next() else {
            out.asking = desk.question();
            break;
        };
        let choice = match (answer.option.as_str(), answer.value) {
            ("", Some(value)) => json!({"value": value}),
            ("", None) => json!({"text": answer.text}),
            (option, _) => json!({"option": option}),
        };
        told = desk.say(&answer.who, &choice);
        if let Err(reason) = &told {
            // An answer that is not allowed is a fault of the case, not of the rule.
            if !desk.settle() {
                return Err(reason.clone());
            }
        }
    }
    let refused = told.err();
    desk.settle();
    (out.rolls, out.says) = desk.heard();
    out.after = desk.seen();
    out.changes = changes(&out.before, &out.after);
    let (walked, _) = desk.walked();
    let own = format!(
        "case-{}",
        index.entry(&case.rule).map_or("", |rule| &rule.id)
    );
    out.steps = (walked.iter())
        // A step that still waits for an answer has no note yet.
        .filter(|note| note["op"].is_string() && note["procedure"] != own.as_str())
        .map(|note| step(note, shaped))
        .collect();
    turned(&first, &desk.offered()?, index, out);
    out.reason = refused.clone().unwrap_or_default();
    check(case, refused, left_over, desk.unused(), out);
    Ok(())
}

fn step(note: &Value, shaped: &Value) -> Step {
    let only = json!({"steps": [note["step"]]});
    let says = rule_words::procedure("", &only, &shaped["mechanics"]);
    // The steps inside a step follow on their own, so it is said without them.
    let says = says
        .trim_start_matches(':')
        .trim()
        .replace(" (nothing)", "");
    let rows = |key: &str| note[key].as_array().cloned().unwrap_or_default();
    let text = |key: &str| note[key].as_str().unwrap_or("").to_string();
    Step {
        rule: text("procedure"),
        who: text("actor"),
        op: text("op"),
        says,
        reads: rows("reads"),
        met: note["met"].as_bool(),
        faces: note["faces"].clone(),
        made: note["made"].clone(),
        changes: rows("changes"),
    }
}

type Seen = BTreeMap<String, BTreeMap<String, Value>>;

fn changes(before: &Seen, after: &Seen) -> Vec<Change> {
    let none = BTreeMap::new();
    let everyone: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    let mut out = Vec::new();
    for who in everyone {
        let (old, new) = (
            before.get(who).unwrap_or(&none),
            after.get(who).unwrap_or(&none),
        );
        let names: BTreeSet<&String> = old.keys().chain(new.keys()).collect();
        for what in names {
            let (was, is) = (old.get(what), new.get(what));
            if was != is {
                out.push(Change {
                    who: who.clone(),
                    what: what.clone(),
                    before: was.cloned().unwrap_or(Value::Null),
                    after: is.cloned().unwrap_or(Value::Null),
                });
            }
        }
    }
    out
}

/// The actions that opened and shut for each player, and the changes behind it.
fn turned(
    first: &BTreeMap<String, Vec<Value>>,
    now: &BTreeMap<String, Vec<Value>>,
    index: &Index,
    out: &mut Outcome,
) {
    let changed: BTreeSet<String> = (out.changes.iter())
        .map(|change| change.what.clone())
        .collect();
    let none = Vec::new();
    let find = |rows: &Vec<Value>, id: &Value| rows.iter().find(|row| &row["id"] == id).cloned();
    let open = |row: &Value| row["blocked"].as_str().unwrap_or("").is_empty();
    let because = |id: &str| -> Vec<String> {
        let offer = format!("offers.{id}");
        let sources: BTreeSet<&str> = (index.links())
            .filter(|link| link.to == offer && link.how == How::Offers)
            .map(|link| link.from.as_str())
            .collect();
        let needs: BTreeSet<&str> = (index.links())
            .filter(|link| sources.contains(link.from.as_str()) && link.how == How::Needs)
            .map(|link| link.to.as_str())
            .collect();
        let named = |what: &str| -> Option<String> {
            let (kind, id) = what.split_once('.')?;
            let lists: &[&str] = match kind {
                "resource" => &["resources"],
                "clock" => &["tracks"],
                "fact" => &["facts"],
                "condition" => &["conditions"],
                "pile" => &["zones"],
                "phase" => &["phases"],
                "item" | "worn" => &["journeys.items"],
                _ => return None,
            };
            let found = lists
                .iter()
                .find_map(|list| index.entry(&format!("{list}.{id}")));
            found.map(|entry| entry.key.clone())
        };
        let hits = |what: &&String| named(what).is_some_and(|key| needs.contains(key.as_str()));
        changed.iter().filter(hits).cloned().collect()
    };
    for who in first.keys() {
        let (old, new) = (&first[who], now.get(who).unwrap_or(&none));
        let turn = |row: &Value, reason: &Value| {
            let id = row["id"].as_str().unwrap_or("");
            Turned {
                who: who.clone(),
                action: id.into(),
                label: row["label"].as_str().unwrap_or(id).into(),
                reason: reason.as_str().unwrap_or("").into(),
                because: because(id),
            }
        };
        for row in new.iter().filter(|row| open(row)) {
            let was = find(old, &row["id"]);
            if !was.as_ref().is_some_and(open) {
                let reason = was.map_or(Value::Null, |was| was["blocked"].clone());
                out.opened.push(turn(row, &reason));
            }
        }
        for row in old.iter().filter(|row| open(row)) {
            let is = find(new, &row["id"]);
            if !is.as_ref().is_some_and(open) {
                let reason = is.map_or(Value::Null, |is| is["blocked"].clone());
                out.shut.push(turn(row, &reason));
            }
        }
    }
}

fn check(
    case: &Case,
    refused: Option<String>,
    left_over: usize,
    unused: &[Draw],
    out: &mut Outcome,
) {
    let want = &case.expect;
    let asked = *want != Expect::default();
    let mut add = |what: &str, want: Value, got: Value, ok: bool| {
        let what = what.to_string();
        out.checks.push(Check {
            what,
            want,
            got,
            ok,
        });
    };
    match (&want.refused, &refused) {
        (Some(words), got) => {
            let ok = (got.as_ref())
                .is_some_and(|got| got.to_lowercase().contains(&words.to_lowercase()));
            add("refused", json!(words), json!(got), ok);
        }
        (None, Some(got)) => add("refused", Value::Null, json!(got), false),
        _ => {}
    }
    if let Some(success) = want.success {
        let ok = out.success == Some(success);
        add("success", json!(success), json!(out.success), ok);
    }
    for row in &want.after {
        let what = match row.is.as_str() {
            kind @ ("place" | "turn" | "round") => kind.to_string(),
            kind => format!("{kind}.{}", row.id),
        };
        let held = |who: &str| out.after.get(who).and_then(|all| all.get(&what));
        // Something the table shares is kept under nobody, whoever asks for it.
        let got = held(&row.who).or_else(|| held("")).cloned();
        let (hope, got) = match row.is.as_str() {
            "place" => (json!(row.id), got.unwrap_or(Value::Null)),
            "piece" => {
                // Where alike pieces stand, in whatever order they came there.
                let mut hope: Vec<&str> = match &row.value {
                    Value::String(place) => vec![place],
                    value => (value.as_array().into_iter().flatten())
                        .filter_map(Value::as_str)
                        .collect(),
                };
                hope.sort_unstable();
                (json!(hope), got.unwrap_or(Value::Null))
            }
            "fact" | "condition" | "phase" | "turn" => {
                let hope = row.value != json!(false);
                let got = if row.who.is_empty() {
                    // Known to, or on, anyone at the table.
                    out.after.values().any(|all| all.contains_key(&what))
                } else {
                    got.is_some()
                };
                (json!(hope), json!(got))
            }
            "item" => {
                // With no name given, every holder at the table counts.
                let count = |what: String| -> i64 {
                    (out.after.iter())
                        .filter(|(who, _)| row.who.is_empty() || **who == row.who)
                        .filter_map(|(_, all)| all.get(&what)?.as_i64())
                        .sum()
                };
                let worn = count(format!("worn.{}", row.id));
                let loose = count(what.clone());
                match row.value.as_i64() {
                    Some(many) => (json!(many), json!(worn + loose)),
                    None if row.value == "worn" => (json!(true), json!(worn > 0)),
                    None => (json!(row.value != json!(false)), json!(worn + loose > 0)),
                }
            }
            _ => (row.value.clone(), got.unwrap_or(Value::Null)),
        };
        // What the table does not have is never what was expected.
        let ok = hope == got && !got.is_null();
        let who = if row.who.is_empty() {
            String::new()
        } else {
            format!("{}: ", row.who)
        };
        add(&format!("{who}{what}"), hope, got, ok);
    }
    for (what, hope, got) in [
        ("opens", &want.opens, &out.opened),
        ("shuts", &want.shuts, &out.shut),
    ] {
        for action in hope {
            let all: Vec<&str> = got.iter().map(|row| row.action.as_str()).collect();
            let ok = all.contains(&action.as_str());
            add(what, json!(action), json!(all), ok);
        }
    }
    if !want.says.is_empty() {
        let said = out.says.join("\n");
        let ok = said.to_lowercase().contains(&want.says.to_lowercase());
        add("says", json!(want.says), json!(said), ok);
    }
    // A die or an answer that was never used means the rule went another way.
    if refused.is_none() && out.asking.is_none() {
        for draw in unused {
            add("unused dice", json!(draw), Value::Null, false);
        }
        if left_over > 0 {
            add("unused answers", json!(0), json!(left_over), false);
        }
    }
    let passed = out.checks.iter().all(|row| row.ok);
    out.status = match (out.asking.is_some(), passed) {
        (true, _) => Status::Unfinished,
        (_, false) => Status::Failed,
        _ if asked => Status::Passed,
        _ => Status::Ran,
    };
}

/// Every rule by how well it is tested, the cases that failed or are older
/// than their rule, and what nothing reads.
pub fn report(book: &Value) -> Result<Report, String> {
    let index = Index::of(book);
    let all = cases(book)?;
    let mut out = Report {
        unread: index.unread(),
        ..Report::default()
    };
    let mut own: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (at, case) in all.iter().enumerate() {
        let key = index.entry(&case.rule).map(|one| one.key.clone());
        if let Some(key) = &key {
            own.entry(key.clone()).or_default().push(case.id.clone());
        }
        let noted = |status| Noted {
            case: case.id.clone(),
            label: case.label.clone(),
            rule: key.clone().unwrap_or_else(|| case.rule.clone()),
            path: format!("/{LIST}/{at}"),
            status,
        };
        let basis = based(&index, case);
        match &case.last {
            // A case whose rule is gone fails, however it went before.
            _ if key.is_none() && ![END, PASS].contains(&case.action.as_str()) => {
                out.failed.push(noted(Some(Status::Broken)));
            }
            Some(last) => {
                if !matches!(last.status, Status::Passed | Status::Ran) {
                    out.failed.push(noted(Some(last.status)));
                }
                if last.basis != basis {
                    out.older.push(noted(Some(last.status)));
                }
            }
            None => out.older.push(noted(None)),
        }
    }
    // A rule that a tested rule runs is at least played.
    let mut played: BTreeSet<&str> = own.keys().map(String::as_str).collect();
    loop {
        let more: Vec<&str> = (index.links())
            .filter(|link| link.how == How::Calls && played.contains(link.from.as_str()))
            .map(|link| link.to.as_str())
            .filter(|to| !played.contains(to))
            .collect();
        if more.is_empty() {
            break;
        }
        played.extend(more);
    }
    let offering: BTreeSet<&str> = (index.links())
        .filter(|link| link.how == How::Offers)
        .map(|link| link.from.as_str())
        .collect();
    for entry in index.entries() {
        if entry.kind != "procedures" && !offering.contains(entry.key.as_str()) {
            continue;
        }
        let cases = own.get(&entry.key).cloned().unwrap_or_default();
        out.rules.push(Covered {
            key: entry.key.clone(),
            title: entry.title.clone(),
            path: entry.paths.first().cloned().unwrap_or_default(),
            cover: if !cases.is_empty() {
                Cover::Tested
            } else if played.contains(entry.key.as_str()) {
                Cover::Through
            } else {
                Cover::Untested
            },
            cases,
        });
    }
    Ok(out)
}

/// The book with its cases as they are now.
pub fn with_cases(book: &Value, cases: &[Case]) -> Value {
    let mut out = book.clone();
    if let Some(book) = out.as_object_mut() {
        if cases.is_empty() {
            book.remove(LIST);
        } else {
            book.insert(LIST.into(), json!(cases));
        }
    } else {
        out = Value::Object(Map::from_iter([(LIST.to_string(), json!(cases))]));
    }
    out
}
