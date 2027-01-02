//! An attempt nobody wrote a rule for, and the ruling that settles it.
//!
//! The author lists what such an attempt may become: the tests it may use, how
//! hard they may be and what may be at stake. At the table a player says what
//! they try and how. Whoever rules picks from those lists, or turns it down, and
//! the player hears the terms before anything is paid or rolled. Nothing outside
//! the lists can be ruled, so a book plays the same with or without a model.
//! A ruling can be kept, and then the same attempt needs no second one.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State};
use crate::journeys::{Check, Cost, Effect, Journeys, Need};

/// How long a player's words may be, and how many rulings a table keeps.
const WORDS: i64 = 240;
const KEPT: usize = 60;
/// The answer that turns an attempt down, and the one that walks away from it.
pub(crate) const NO: &str = "no";

/// Who decides which test an attempt takes, how hard it is and what is at stake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Ruler {
    #[default]
    Gm,
    /// The next player round the table. Somebody playing alone rules for themselves.
    Next,
    Previous,
    /// Whoever tries it picks from what the author allows.
    Player,
    /// The player picks the test and chance decides the rest.
    Dice,
}

impl Ruler {
    /// Where the seat that rules sits, when it is another player's.
    pub(crate) fn seat(self) -> Option<&'static str> {
        match self {
            Self::Next => Some("next"),
            Self::Previous => Some("previous"),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Test {
    pub id: String,
    pub label: String,
    pub check: Check,
    /// The input of the check in `uses` that the ruled difficulty goes into.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub sets: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Level {
    pub id: String,
    pub label: String,
    pub against: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stakes {
    pub id: String,
    /// What the player is told before they agree.
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cost: Vec<Cost>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub success: Vec<Effect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failure: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Attempt {
    pub id: String,
    pub label: String,
    /// What the player is asked. Empty asks what they try, and how.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asks: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    pub ruled: Ruler,
    pub tests: Vec<Test>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<Level>,
    pub stakes: Vec<Stakes>,
    /// A ruling stays, and the same thing can be tried again where it was made.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub kept: bool,
}

/// What a table has settled on for one attempt.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Ruling {
    pub attempt: String,
    pub intent: String,
    pub test: String,
    pub level: String,
    pub stakes: String,
    /// Where it was made. Empty in a book without places.
    pub at: String,
}

impl Ruling {
    /// Whether the book still allows everything this ruling names.
    fn stands(&self, attempt: &Attempt) -> bool {
        self.attempt == attempt.id
            && attempt.tests.iter().any(|row| row.id == self.test)
            && attempt.stakes.iter().any(|row| row.id == self.stakes)
            && (attempt.levels.is_empty() || attempt.levels.iter().any(|row| row.id == self.level))
    }
}

pub(crate) fn attempt<'a>(book: &'a Journeys, id: &str) -> Option<&'a Attempt> {
    book.attempts.iter().find(|row| row.id == id)
}

fn here(book: &Journeys, state: &State, actor: &str) -> String {
    match book.travel {
        Some(_) => state::place_of(book, state, actor),
        None => String::new(),
    }
}

/// The rulings this character can go by where they stand, oldest first.
pub(crate) fn rulings(book: &Journeys, state: &State, actor: &str, id: &str) -> Vec<Ruling> {
    let Some(attempt) = attempt(book, id).filter(|row| row.kept) else {
        return Vec::new();
    };
    let at = here(book, state, actor);
    let rows = state.get("rulings").and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value::<Ruling>(row.clone()).ok())
        .filter(|row| row.stands(attempt) && row.at == at)
        .collect()
}

/// Keep a ruling. A later one for the same words in the same place replaces it.
pub(crate) fn keep(book: &Journeys, state: &mut State, actor: &str, mut ruling: Ruling) {
    if !attempt(book, &ruling.attempt).is_some_and(|row| row.kept) {
        return;
    }
    ruling.at = here(book, state, actor);
    let rows = state.entry("rulings").or_insert_with(|| json!([]));
    let Some(rows) = rows.as_array_mut() else {
        return;
    };
    let said = ruling.intent.to_lowercase();
    rows.retain(|row| {
        let same = row["intent"].as_str().map(str::to_lowercase) == Some(said.clone());
        !(same && row["attempt"] == ruling.attempt && row["at"] == ruling.at)
    });
    rows.push(json!(ruling));
    let over = rows.len().saturating_sub(KEPT);
    rows.drain(..over);
}

/// What a seat is shown of the rulings it could go by.
pub(crate) fn shown(book: &Journeys, state: &State, actor: &str) -> Vec<Value> {
    let all = book.attempts.iter().flat_map(|attempt| {
        let rows = rulings(book, state, actor, &attempt.id);
        rows.into_iter()
            .map(|row| json!({"tried": row.intent, "terms": terms(attempt, &row)}))
    });
    all.collect()
}

fn full_stop(words: &str) -> String {
    let words = words.trim();
    match words.ends_with(['.', '!', '?']) || words.is_empty() {
        true => words.into(),
        false => format!("{words}."),
    }
}

/// A ruling in the author's own words: the test, how hard it is and the stakes.
pub(crate) fn terms(attempt: &Attempt, ruling: &Ruling) -> String {
    let test = attempt.tests.iter().find(|row| row.id == ruling.test);
    let level = attempt.levels.iter().find(|row| row.id == ruling.level);
    let stakes = attempt.stakes.iter().find(|row| row.id == ruling.stakes);
    let mut out = test.map_or(String::new(), |row| row.label.clone());
    if let Some(level) = level {
        out.push_str(&format!(", {} ({})", level.label, level.against));
    }
    let stakes = stakes.map_or(String::new(), |row| full_stop(&row.label));
    format!("{} {stakes}", full_stop(&out)).trim().into()
}

fn options<'a>(rows: impl Iterator<Item = (&'a String, String)>) -> Vec<Value> {
    rows.map(|(id, label)| json!({"id": id, "label": label}))
        .collect()
}

/// One of the questions that settle an attempt, as a `choice` step. `None` when
/// there is only one answer, which then stands.
pub(crate) enum Put {
    Ask(Value),
    Stands(String),
}

/// The question a part of the ruling puts, and to whom.
pub(crate) fn question(attempt: &Attempt, part: &str, intent: &str, alone: bool) -> Put {
    let (ask, mut rows) = match part {
        "intent" => {
            let asks = match attempt.asks.trim() {
                "" => "What do you try, and how?",
                asks => asks,
            };
            return Put::Ask(json!({"op": "choice", "as": "intent", "type": "text",
                "prompt": asks, "write": WORDS}));
        }
        "test" => (
            "Which test fits?",
            options(attempt.tests.iter().map(|row| (&row.id, row.label.clone()))),
        ),
        "level" => (
            "How hard is it?",
            options(
                (attempt.levels.iter())
                    .map(|row| (&row.id, format!("{} ({})", row.label, row.against))),
            ),
        ),
        _ => (
            "What is at stake?",
            options(
                attempt
                    .stakes
                    .iter()
                    .map(|row| (&row.id, row.label.clone())),
            ),
        ),
    };
    let other = match attempt.ruled {
        Ruler::Gm => true,
        ruler => ruler.seat().is_some() && !alone,
    };
    // Somebody else may say no. Whoever tries it just does not go on.
    if part == "test" && other {
        rows.push(json!({"id": NO, "label": "That cannot be tried"}));
    }
    if rows.len() < 2 {
        let only = rows.first().and_then(|row| row["id"].as_str());
        return Put::Stands(only.unwrap_or("").into());
    }
    let prompt = match other {
        true => format!("\u{201c}{intent}\u{201d} {ask}"),
        false => ask.into(),
    };
    let mut step = json!({"op": "choice", "as": part, "type": "text", "prompt": prompt});
    if attempt.ruled == Ruler::Gm {
        for row in &mut rows {
            row["value"] = row["id"].clone();
        }
        step["participant"] = json!("gm");
        step["visibility"] = json!("public");
        step["external"] = json!({"allowed": rows});
        return Put::Ask(step);
    }
    step["options"] = json!(rows);
    if let Some(who) = attempt.ruled.seat().filter(|_| other) {
        step["ask"] = json!({"who": who});
    }
    Put::Ask(step)
}

/// Whether this book ever has one player rule for another.
pub(crate) fn asks_a_seat(document: &Value) -> bool {
    let rows = document["journeys"]["attempts"].as_array();
    rows.into_iter()
        .flatten()
        .any(|row| row["ruled"] == "next" || row["ruled"] == "previous")
}

/// The steps an attempt becomes. `again` goes by a ruling that was kept.
pub(crate) fn steps(
    attempt: &Attempt,
    again: bool,
    check: &dyn Fn(&Check) -> Vec<Value>,
    effects: &mut dyn FnMut(&[Effect]) -> Vec<Value>,
) -> Vec<Value> {
    let part =
        |name: &str| json!({"op": "journey", "do": "ruling", "part": name, "attempt": attempt.id});
    let same = |name: &str, id: &str| json!({"calc": "eq", "of": [{"ref": name}, {"lit": id}]});
    let mut out = Vec::new();
    if again {
        out.push(part("again"));
    } else {
        out.extend([part("intent"), part("test")]);
        let dice = attempt.ruled == Ruler::Dice;
        if dice {
            // Said before the dice fall, so nobody can look first and walk away.
            out.push(part("agree"));
        }
        for (name, many) in [
            ("level", attempt.levels.len()),
            ("stakes", attempt.stakes.len()),
        ] {
            let mut step = part(name);
            if dice && many > 1 {
                let odds = format!("odds-{name}");
                out.push(json!({"op": "roll", "as": odds, "count": {"lit": 1},
                    "sides": many, "mode": "sum"}));
                step["roll"] = json!(odds);
            }
            out.push(step);
        }
    }
    if again || attempt.ruled != Ruler::Dice {
        out.push(part("agree"));
    }
    out.push(part("keep"));
    for test in &attempt.tests {
        let mut rolled = check(&test.check);
        if !attempt.levels.is_empty() {
            for step in &mut rolled {
                if step["op"] == "call" && !test.sets.is_empty() {
                    step["inputs"] = json!({ test.sets.as_str(): {"ref": "against"} });
                } else if step["op"] == "roll" {
                    let against = json!({"ref": "against"});
                    step["against"] = match step["against"]["of"].as_array() {
                        Some(of) => json!({"calc": "add", "of": [against, of[1]]}),
                        None => against,
                    };
                }
            }
        }
        out.push(
            json!({"op": "branch", "when": same("test", &test.id), "then": rolled, "else": []}),
        );
    }
    for stakes in &attempt.stakes {
        let won = effects(&stakes.success);
        let mut lost = effects(&stakes.failure);
        let back: Vec<&str> = (stakes.cost.iter())
            .filter(|cost| cost.refund)
            .map(|cost| cost.resource.as_str())
            .collect();
        if !back.is_empty() {
            lost.insert(
                0,
                json!({"op": "journey", "do": "refund", "resources": back}),
            );
        }
        if won.is_empty() && lost.is_empty() {
            continue;
        }
        out.push(
            json!({"op": "branch", "when": same("stakes", &stakes.id), "else": [],
            "then": [{"op": "branch", "when": {"ref": "success"}, "then": won, "else": lost}]}),
        );
    }
    out
}

/// Everything in an attempt that can change the table.
pub(crate) fn each_effect(book: &Journeys, see: &mut dyn FnMut(&Effect)) {
    for stakes in book.attempts.iter().flat_map(|row| &row.stakes) {
        stakes
            .success
            .iter()
            .chain(&stakes.failure)
            .for_each(&mut *see);
    }
}

/// What is wrong with the form of an attempt: where, what and how to mend it.
/// What it names in the rest of the book is checked with everything else.
pub(crate) fn faults(
    attempt: &Attempt,
    document: &Value,
) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    let mut say = |at: String, what, mend| out.push((at, what, mend));
    if attempt.tests.is_empty() {
        say(
            "tests".into(),
            "Nobody can rule on this, because no test is allowed.",
            "Add a test it may become.",
        );
    }
    if attempt.stakes.is_empty() {
        say(
            "stakes".into(),
            "Nothing is at stake here.",
            "Say what may follow a success and a failure.",
        );
    }
    let names: [(&str, Vec<(&String, &String)>); 3] = [
        (
            "tests",
            attempt.tests.iter().map(|r| (&r.id, &r.label)).collect(),
        ),
        (
            "levels",
            attempt.levels.iter().map(|r| (&r.id, &r.label)).collect(),
        ),
        (
            "stakes",
            attempt.stakes.iter().map(|r| (&r.id, &r.label)).collect(),
        ),
    ];
    for (list, rows) in names {
        let (mut ids, mut labels) = (BTreeSet::new(), BTreeSet::new());
        for (index, (id, label)) in rows.into_iter().enumerate() {
            let label = label.trim();
            let id = id.trim();
            let fresh = !id.is_empty() && id != NO && ids.insert(id);
            if label.is_empty() || !fresh || !labels.insert(label) {
                say(
                    format!("{list}.{index}"),
                    "Whoever rules could not tell these apart.",
                    "Give each one a name of its own.",
                );
            }
        }
    }
    for (index, test) in attempt.tests.iter().enumerate() {
        let at = format!("tests.{index}");
        let Some(uses) = &test.check.uses else {
            continue;
        };
        let rows = document["procedures"].as_array().into_iter().flatten();
        let inputs = rows
            .filter(|row| row["id"] == *uses)
            .flat_map(|row| row["inputs"].as_array().into_iter().flatten());
        let numbers: BTreeSet<&str> = inputs
            .filter(|row| row["type"] == "number")
            .filter_map(|row| row["name"].as_str())
            .collect();
        if !test.sets.is_empty() && !numbers.contains(test.sets.as_str()) {
            say(
                at,
                "The check does not take the number this sets.",
                "Choose one of the numbers the check asks for.",
            );
        } else if !attempt.levels.is_empty() && test.sets.is_empty() {
            say(
                at,
                "The difficulty that is ruled would not reach this check.",
                "Choose which number of the check it sets, or remove the difficulties.",
            );
        }
    }
    for (index, stakes) in attempt.stakes.iter().enumerate() {
        if attempt.ruled == Ruler::Dice && !stakes.cost.is_empty() {
            say(
                format!("stakes.{index}.cost"),
                "The dice pick the stakes after the player has agreed, so these cannot cost anything.",
                "Remove the cost, or let somebody rule.",
            );
        }
    }
    out
}

/// The part of a seat's state that the rules of this file keep.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let rows = shown(book, state, actor);
    if !rows.is_empty() {
        out.insert("rulings".into(), json!(rows));
    }
}
