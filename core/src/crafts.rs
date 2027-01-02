//! Powers somebody puts together from parts the author allows.
//!
//! The player picks one option of each part, such as what it does, to how many
//! and for how long. Each option can add to the price and the difficulty. They
//! hear both before anything is paid, and can walk away. What goes together is
//! only ever what the author wrote. A design that was worked out can be kept
//! and used again.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State, Table};
use crate::journeys::{Cost, Deed, Effect, Journeys, Need};
use crate::powers::Onto;

/// How long the name of a design may be.
pub(crate) const NAME: i64 = 60;
/// Designs one character can keep.
const KEPT: usize = 40;

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_one(n: &i64) -> bool {
    *n == 1
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn is_self(onto: &Onto) -> bool {
    *onto == Onto::Myself
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Craft {
    /// Using one. Its cost is the least that one costs, and its check is the
    /// easiest.
    #[serde(flatten)]
    pub deed: Deed,
    #[serde(skip_serializing_if = "is_self")]
    pub onto: Onto,
    pub parts: Vec<Part>,
    /// The number that the options' prices are paid from.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pays: String,
    /// As much of the price as this number is free.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub covers: String,
    /// How a design is worked out and kept, without using it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub works_out: Option<Deed>,
    /// How much easier one is that was worked out before.
    #[serde(skip_serializing_if = "is_zero")]
    pub easier: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Part {
    pub id: String,
    pub label: String,
    pub options: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Choice {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Added to the price.
    #[serde(skip_serializing_if = "is_zero")]
    pub price: i64,
    /// Added to what the check has to reach.
    #[serde(skip_serializing_if = "is_zero")]
    pub harder: i64,
    /// A number of the character's that helps the check.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub adds: String,
    /// Everything is this many times as much.
    #[serde(skip_serializing_if = "is_one")]
    pub times: i64,
    /// Conditions last this many turns.
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: i64,
    /// Options of other parts that it does not go with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub never_with: Vec<String>,
    /// The GM has to agree to it each time.
    #[serde(skip_serializing_if = "is_false")]
    pub asks: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            needs: Vec::new(),
            price: 0,
            harder: 0,
            adds: String::new(),
            times: 1,
            turns: 0,
            never_with: Vec::new(),
            asks: false,
            gives: Vec::new(),
        }
    }
}

/// A power somebody worked out. It holds the options by their names, so it is
/// worth what the book says of them on the day.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Design {
    pub id: i64,
    pub craft: String,
    pub name: String,
    pub picks: BTreeMap<String, String>,
}

pub(crate) fn craft<'a>(book: &'a Journeys, id: &str) -> Option<&'a Craft> {
    book.crafts.iter().find(|row| row.deed.id == id)
}

pub(crate) fn designs(state: &State, actor: &str) -> Vec<Design> {
    let rows = state.get("powers").map(|rows| &rows["designs"][actor]);
    let rows = rows.and_then(|rows| serde_json::from_value(rows.clone()).ok());
    rows.unwrap_or_default()
}

pub(crate) fn keep(
    state: &mut State,
    actor: &str,
    craft: &str,
    name: &str,
    picks: BTreeMap<String, String>,
) {
    let mut rows = designs(state, actor);
    rows.push(Design {
        id: rows.iter().map(|row| row.id).max().unwrap_or(0) + 1,
        craft: craft.into(),
        name: name.into(),
        picks,
    });
    let held = state::nested(state, "powers", "designs");
    if !held.is_object() {
        *held = json!({});
    }
    held[actor] = json!(rows);
}

/// Why no more can be worked out.
pub(crate) fn full(state: &State, actor: &str) -> Option<String> {
    (designs(state, actor).len() >= KEPT).then(|| "You can keep no more of these".into())
}

/// The options picked so far, in the order of the parts.
pub(crate) fn picked<'a>(row: &'a Craft, picks: &BTreeMap<String, String>) -> Vec<&'a Choice> {
    let parts = row.parts.iter();
    parts
        .filter_map(|part| {
            let id = picks.get(&part.id)?;
            part.options.iter().find(|option| option.id == *id)
        })
        .collect()
}

fn apart(one: &Choice, other: &Choice) -> bool {
    one.never_with.contains(&other.id) || other.never_with.contains(&one.id)
}

/// The options of one part that go with those already picked.
pub(crate) fn open<'a>(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    row: &'a Craft,
    part: &'a Part,
    picks: &BTreeMap<String, String>,
) -> Vec<&'a Choice> {
    let before = picked(row, picks);
    let fits = |option: &&Choice| {
        !before.iter().any(|one| apart(one, option))
            && (option.needs.iter()).all(|need| state::met(book, table, actor, "", need))
    };
    part.options.iter().filter(fits).collect()
}

/// Whether a design that was kept can still be used as it is.
pub(crate) fn whole(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    row: &Craft,
    picks: &BTreeMap<String, String>,
) -> bool {
    let all = picked(row, picks);
    all.len() == row.parts.len()
        && all.iter().enumerate().all(|(at, one)| {
            one.needs
                .iter()
                .all(|need| state::met(book, table, actor, "", need))
                && !all[..at].iter().any(|other| apart(one, other))
        })
}

/// What it costs this character: the deed's own cost, and what the options add.
pub(crate) fn costs(row: &Craft, table: &dyn Table, actor: &str, all: &[&Choice]) -> Vec<Cost> {
    let mut out = row.deed.cost.clone();
    let mut price: i64 = all.iter().map(|one| one.price).sum();
    if !row.covers.is_empty() {
        price -= table.amount(&row.covers, actor).max(0);
    }
    if price > 0 && !row.pays.is_empty() {
        out.push(Cost {
            resource: row.pays.clone(),
            amount: price,
            when: None,
            refund: false,
        });
    }
    out
}

/// What a design does, with every amount and length as it was picked.
pub(crate) fn does(all: &[&Choice]) -> Vec<Effect> {
    let times = all
        .iter()
        .fold(1i64, |sum, one| sum.saturating_mul(one.times.max(1)));
    let lasts = all.iter().map(|one| one.turns).max().unwrap_or(0);
    let gives = all.iter().flat_map(|one| &one.gives).cloned();
    gives
        .map(|mut effect| {
            match &mut effect {
                Effect::Change { by, .. } | Effect::Token { by, .. } | Effect::Clock { by, .. } => {
                    *by = by.saturating_mul(times);
                }
                Effect::Status {
                    turns,
                    remove: false,
                    ..
                } if lasts > 0 => *turns = Some(lasts),
                _ => {}
            }
            effect
        })
        .collect()
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "craft", "part": name, "id": id})
}

/// The questions that put one together. A kept one skips the picking.
pub(crate) fn picks(row: &Craft) -> Vec<Value> {
    let parts = row.parts.iter().map(|one| {
        let mut step = part("pick", &row.deed.id);
        step["at"] = json!(one.id);
        step
    });
    parts.collect()
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (index, row) in book.crafts.iter().enumerate() {
        let at = |field: &str| format!("crafts.{index}.{field}");
        let mut say = |path: String, what, mend| out.push((path, what, mend));
        let mut ids = BTreeSet::new();
        let options = || row.parts.iter().flat_map(|part| &part.options);
        if row.parts.is_empty() || row.parts.iter().any(|part| part.options.is_empty()) {
            say(
                at("parts"),
                "There is a part here with nothing to pick.",
                "Give each part an option or more.",
            );
        }
        let mut names = BTreeSet::new();
        let apart = |label: &str| !label.trim().is_empty();
        let mut fits = |part: &Part| {
            let mut own = BTreeSet::new();
            let mut fits = |one: &Choice| apart(&one.label) && own.insert(one.label.clone());
            apart(&part.label)
                && names.insert(part.id.clone())
                && part.options.iter().all(&mut fits)
        };
        if !row.parts.iter().all(&mut fits) {
            say(
                at("parts"),
                "Players could not tell these apart.",
                "Give each part and each option a name of its own.",
            );
        }
        if !options().all(|one| !one.id.is_empty() && ids.insert(one.id.clone())) {
            say(
                at("parts"),
                "Two options here are kept under one name.",
                "Name one of them anew.",
            );
        }
        let strange = |one: &Choice| one.never_with.iter().any(|id| !ids.contains(id));
        if options().any(strange) {
            say(
                at("parts"),
                "An option that this does not go with is gone.",
                "Choose from the options that are here.",
            );
        }
        if options().any(|one| one.times < 1 || one.turns < 0 || one.price < 0) {
            say(
                at("parts"),
                "An option here is worth less than nothing.",
                "Use zero or more, and at least one time.",
            );
        }
        if options().any(|one| one.price > 0) && row.pays.is_empty() {
            say(
                at("pays"),
                "The options have a price, and nothing says what is paid.",
                "Choose the number it is paid from.",
            );
        }
        let rolled = row
            .deed
            .check
            .as_ref()
            .is_some_and(|check| check.uses.is_none());
        let asks = |one: &Choice| one.harder != 0 || !one.adds.is_empty();
        if !rolled && (row.easier != 0 || options().any(asks)) {
            say(
                at("check"),
                "The options change a roll, and there is none to change.",
                "Add a check with dice of its own.",
            );
        }
        if options()
            .flat_map(|one| &one.gives)
            .any(crate::powers::rolls)
        {
            say(
                at("parts"),
                "What an option does cannot be rolled for.",
                "Use a fixed amount.",
            );
        }
        if options().all(|one| one.gives.is_empty()) {
            say(
                at("parts"),
                "Nothing here does anything.",
                "Say what an option does.",
            );
        }
        // Every option has to belong to one whole power at least.
        let alone = options().any(|one| !goes(row, one));
        if row.parts.len() <= 6 && alone {
            say(
                at("parts"),
                "There is an option that goes with nothing.",
                "Let it go with an option of each other part.",
            );
        }
        if row.easier != 0 && row.works_out.is_none() {
            say(
                at("easier"),
                "Nobody can work one out, so none is ever easier.",
                "Say how one is worked out, or use zero.",
            );
        }
    }
    out
}

/// Whether some whole set of options has this one in it.
fn goes(row: &Craft, one: &Choice) -> bool {
    fn fill<'a>(parts: &'a [Part], set: &mut Vec<&'a Choice>, one: &'a Choice) -> bool {
        let Some((part, rest)) = parts.split_first() else {
            return true;
        };
        let own = part.options.iter().any(|option| option.id == one.id);
        part.options.iter().any(|option| {
            if (own && option.id != one.id) || set.iter().any(|other| apart(option, other)) {
                return false;
            }
            set.push(option);
            let done = fill(rest, set, one);
            set.pop();
            done
        })
    }
    fill(&row.parts, &mut Vec::new(), one)
}

/// The designs a character has kept.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let rows = designs(state, actor).into_iter();
    let rows = rows.filter_map(|row| {
        let all = picked(craft(book, &row.craft)?, &row.picks);
        let all: Vec<&str> = all.iter().map(|one| one.label.as_str()).collect();
        Some(format!("{}: {}", row.name, all.join(", ")))
    });
    let rows: Vec<String> = rows.collect();
    if !rows.is_empty() {
        out.insert("designs".into(), json!(rows));
    }
}
