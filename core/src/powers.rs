//! Powers that are learned, made ready, held and let go.
//!
//! What somebody can do, how many uses of it they have ready, and what they are
//! holding now are three things. Losing the book a power was learned from stops
//! the next preparation and leaves the uses that were ready. Each power that is
//! held is kept on its own, with who holds it and on whom, so one ends and the
//! rest go on.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State, Table};
use crate::journeys::{Bonus, Cost, Deed, Effect, Journeys, Need};

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(value: &bool) -> bool {
    !*value
}

/// Whom a power is used on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Onto {
    #[default]
    Myself,
    /// Anyone in the party who is here, whoever uses it too.
    Party,
    Foe,
}

fn is_self(onto: &Onto) -> bool {
    *onto == Onto::Myself
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Power {
    /// Using it.
    #[serde(flatten)]
    pub deed: Deed,
    #[serde(skip_serializing_if = "is_self")]
    pub onto: Onto,
    /// Nobody has it until they learn it or something gives it to them.
    #[serde(skip_serializing_if = "is_false")]
    pub taught: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub learns: Option<Deed>,
    /// How one use is made ready. Without this it needs no preparing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prepares: Option<Deed>,
    /// The number of uses somebody can have ready at once, over every power
    /// that reads the same number.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub room: String,
    /// Turns that end before it happens. It can be broken until then.
    #[serde(skip_serializing_if = "is_zero")]
    pub charge: i64,
    /// Happens when it is broken while it gathers.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub broken: Vec<Effect>,
    /// It goes on once it has happened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holds: Option<Hold>,
    /// Only one such power is held at a time, and harm breaks it.
    #[serde(skip_serializing_if = "is_false")]
    pub focus: bool,
    /// Turns before it can be used again.
    #[serde(skip_serializing_if = "is_zero")]
    pub rests: i64,
}

/// What a power does for as long as it is held.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Hold {
    /// Turns it lasts. Zero is until it is let go.
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: i64,
    /// Paid as each turn ends by whoever holds it. Without it, the power ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub upkeep: Vec<Cost>,
    /// What must stay true of whoever holds it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// For whoever it is on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_turn: Vec<Effect>,
    /// However it ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub falls: Vec<Effect>,
}

/// What can be asked of somebody and a power.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Stand {
    #[default]
    Known,
    Ready,
    Held,
    /// Somebody holds it on them.
    Under,
}

/// One power that somebody holds or is gathering.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Held {
    pub id: i64,
    pub power: String,
    pub by: String,
    pub on: String,
    /// Turns before it happens.
    #[serde(skip_serializing_if = "is_zero")]
    pub waits: i64,
    /// Turns it still lasts, where it ends by itself.
    #[serde(skip_serializing_if = "is_zero")]
    pub left: i64,
}

pub(crate) fn power<'a>(book: &'a Journeys, id: &str) -> Option<&'a Power> {
    book.powers.iter().find(|row| row.deed.id == id)
}

fn kept<'a>(state: &'a State, key: &str, actor: &str) -> &'a Value {
    state
        .get("powers")
        .map_or(&Value::Null, |rows| &rows[key][actor])
}

fn store(state: &mut State, key: &str, actor: &str, value: Value) {
    let rows = state::nested(state, "powers", key);
    if !rows.is_object() {
        *rows = json!({});
    }
    rows[actor] = value;
}

pub(crate) fn knows(book: &Journeys, state: &State, actor: &str, id: &str) -> bool {
    let learned = kept(state, "known", actor).as_array();
    power(book, id).is_some_and(|row| !row.taught)
        || learned.is_some_and(|rows| rows.iter().any(|one| one == id))
}

/// Somebody has a power from now on, or has it no longer.
pub(crate) fn teach(state: &mut State, actor: &str, id: &str, has: bool) {
    let known = kept(state, "known", actor).as_array().cloned();
    let mut known = known.unwrap_or_default();
    known.retain(|one| one != id);
    if has {
        known.push(json!(id));
    }
    store(state, "known", actor, json!(known));
}

pub(crate) fn ready(state: &State, actor: &str, id: &str) -> i64 {
    kept(state, "ready", actor)[id].as_i64().unwrap_or(0)
}

fn count(state: &mut State, key: &str, actor: &str, id: &str, to: i64) {
    let rows = kept(state, key, actor).as_object().cloned();
    let mut rows = rows.unwrap_or_default();
    rows.remove(id);
    if to > 0 {
        rows.insert(id.into(), json!(to));
    }
    store(state, key, actor, Value::Object(rows));
}

pub(crate) fn make_ready(state: &mut State, actor: &str, id: &str, by: i64) {
    let now = ready(state, actor, id) + by;
    count(state, "ready", actor, id, now);
}

fn resting(state: &State, actor: &str, id: &str) -> i64 {
    kept(state, "rests", actor)[id].as_i64().unwrap_or(0)
}

pub(crate) fn rest(state: &mut State, actor: &str, id: &str, turns: i64) {
    count(state, "rests", actor, id, turns);
}

/// A turn ended, and every power that rests is nearer.
pub(crate) fn rested(state: &mut State) {
    let rows = state
        .get("powers")
        .and_then(|rows| rows["rests"].as_object());
    let rows: Vec<(String, String, i64)> = rows
        .into_iter()
        .flatten()
        .flat_map(|(actor, held)| {
            let held = held.as_object().into_iter().flatten();
            held.map(move |(id, left)| (actor.clone(), id.clone(), left.as_i64().unwrap_or(0)))
        })
        .collect();
    for (actor, id, left) in rows {
        rest(state, &actor, &id, left - 1);
    }
}

pub(crate) fn held(state: &State) -> Vec<Held> {
    let rows = state.get("held").cloned().unwrap_or_default();
    serde_json::from_value(rows).unwrap_or_default()
}

pub(crate) fn keep(state: &mut State, rows: &[Held]) {
    state.insert("held".into(), json!(rows));
}

/// Somebody begins to hold a power, or to gather it.
pub(crate) fn hold(state: &mut State, row: &Power, by: &str, on: &str) {
    let mut rows = held(state);
    rows.push(Held {
        id: rows.iter().map(|row| row.id).max().unwrap_or(0) + 1,
        power: row.deed.id.clone(),
        by: by.into(),
        on: on.into(),
        waits: row.charge,
        left: row.holds.as_ref().map_or(0, |hold| hold.turns),
    });
    keep(state, &rows);
}

/// What somebody's own line leaves behind goes with them, and so does what was
/// done to them.
pub(crate) fn forget(state: &mut State, actor: &str) {
    let mut rows = held(state);
    let was = rows.len();
    rows.retain(|row| row.by != actor && row.on != actor);
    if rows.len() != was {
        keep(state, &rows);
    }
    for key in ["known", "ready", "rests", "designs"] {
        if !kept(state, key, actor).is_null() {
            store(state, key, actor, Value::Null);
        }
    }
}

/// The powers that are at work on somebody now.
pub(crate) fn upon<'a>(
    book: &'a Journeys,
    state: &State,
    actor: &str,
) -> Vec<(&'a Power, &'a Hold)> {
    let rows = held(state).into_iter();
    let rows = rows.filter(|row| row.on == actor && row.waits == 0);
    rows.filter_map(|row| {
        let power = power(book, &row.power)?;
        Some((power, power.holds.as_ref()?))
    })
    .collect()
}

pub(crate) fn stands(book: &Journeys, state: &State, actor: &str, id: &str, how: Stand) -> bool {
    let any = |test: &dyn Fn(&Held) -> bool| {
        held(state)
            .iter()
            .any(|row| row.power == id && row.waits == 0 && test(row))
    };
    match how {
        Stand::Known => knows(book, state, actor, id),
        Stand::Ready => ready(state, actor, id) > 0,
        Stand::Held => any(&|row| row.by == actor),
        Stand::Under => any(&|row| row.on == actor),
    }
}

/// Those in the party who are here, whoever acts first.
pub(crate) fn near(book: &Journeys, state: &State, actor: &str) -> Vec<String> {
    let here = state::place_of(book, state, actor);
    let mut out = vec![actor.to_string()];
    out.extend(state::party(state).into_iter().filter(|one| {
        one != actor
            && state::place_of(book, state, one) == here
            && crate::body::life(state, one) != crate::body::Life::Dead
    }));
    out
}

/// Whether this part of a power is something this character could see to.
pub(crate) fn offers(
    book: &Journeys,
    state: &State,
    actor: &str,
    (part, id): (&str, &str),
) -> bool {
    match part {
        "learn" => !knows(book, state, actor, id),
        "drop" => held(state)
            .iter()
            .any(|row| row.by == actor && row.power == id),
        _ => knows(book, state, actor, id),
    }
}

/// Why it cannot be done just now.
pub(crate) fn unready(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    (part, id): (&str, &str),
) -> Option<String> {
    let (row, state) = (power(book, id)?, table.state());
    match part {
        "ready" if !row.room.is_empty() => {
            let same = book.powers.iter().filter(|one| one.room == row.room);
            let used: i64 = same.map(|one| ready(state, actor, &one.deed.id)).sum();
            (used >= table.amount(&row.room, actor))
                .then(|| "You can make no more ready".to_string())
        }
        "power" => {
            let left = resting(state, actor, id);
            if left > 0 {
                let turns = if left == 1 { "turn" } else { "turns" };
                return Some(format!("Ready again in {left} {turns}"));
            }
            if row.prepares.is_some() && ready(state, actor, id) < 1 {
                return Some("You have none of these ready".into());
            }
            let gathers = |one: &Held| one.by == actor && one.power == id && one.waits > 0;
            let gathers = held(state).iter().any(gathers);
            gathers.then(|| "You are gathering this already".into())
        }
        _ => None,
    }
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "power", "part": name, "id": id})
}

/// The deed without what waits until the power happens.
pub(crate) fn begun(row: &Power) -> Deed {
    let mut deed = row.deed.clone();
    if row.charge > 0 {
        deed.gives = Vec::new();
        deed.success = Vec::new();
    }
    deed
}

/// Everything a power does when it happens by itself, as a turn ends.
pub(crate) fn lands(row: &Power) -> Vec<Effect> {
    let deed = &row.deed;
    deed.gives.iter().chain(&deed.success).cloned().collect()
}

pub(crate) fn rolls(effect: &Effect) -> bool {
    matches!(
        effect,
        Effect::Table { .. } | Effect::Change { dice: Some(_), .. }
    )
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    let mut taught = BTreeSet::new();
    crate::journeys::each_effect(book, &mut |_, effect| {
        if let Effect::Teach { power, .. } = effect {
            taught.insert(power.clone());
        }
    });
    for (index, row) in book.powers.iter().enumerate() {
        let at = |field: &str| format!("powers.{index}.{field}");
        let mut say = |field: &str, what, mend| out.push((at(field), what, mend));
        if row.charge < 0 || row.rests < 0 || row.holds.as_ref().is_some_and(|one| one.turns < 0) {
            say(
                "charge",
                "Turns cannot be fewer than none.",
                "Use zero or more.",
            );
        }
        if row.taught && row.learns.is_none() && !taught.contains(&row.deed.id) {
            say(
                "taught",
                "Nobody could ever learn this.",
                "Say how it is learned, or let an action teach it.",
            );
        }
        if row.learns.is_some() && !row.taught {
            say(
                "learns",
                "Everyone has this already, so nobody would learn it.",
                "Say that it has to be learned.",
            );
        }
        if !row.room.is_empty() && row.prepares.is_none() {
            say(
                "room",
                "This is never made ready, so nothing fills that number.",
                "Say how it is made ready, or take the number away.",
            );
        }
        if row.charge > 0 && !row.deed.choose.is_empty() {
            say(
                "choose",
                "This happens as a turn ends, when nobody can be asked.",
                "Take the choice away, or let it happen at once.",
            );
        }
        if row.charge > 0 && lands(row).iter().any(rolls) {
            say(
                "gives",
                "This happens as a turn ends, so nobody can roll for it.",
                "Use a fixed amount.",
            );
        }
        if row.charge == 0 && !row.broken.is_empty() {
            say(
                "broken",
                "This happens at once, so nothing can break it.",
                "Give it turns to gather, or take this away.",
            );
        }
        if row.focus && row.charge == 0 && row.holds.is_none() {
            say(
                "focus",
                "This is never held, so there is nothing to keep your mind on.",
                "Let it gather or go on, or turn this off.",
            );
        }
    }
    out
}

/// A character's own powers, and what is held on them, as lines they can read.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let known = book.powers.iter().filter(|row| {
        knows(book, state, actor, &row.deed.id) && (row.taught || row.prepares.is_some())
    });
    let known = known.map(
        |row| match (&row.prepares, ready(state, actor, &row.deed.id)) {
            (Some(_), count) => format!("{}, {count} ready", row.deed.label),
            _ => row.deed.label.clone(),
        },
    );
    let known: Vec<String> = known.collect();
    if !known.is_empty() {
        out.insert("powers".into(), json!(known));
    }
    let turns = |count: i64| match count {
        1 => "1 turn".to_string(),
        count => format!("{count} turns"),
    };
    let name = |who: &str| crate::body::called(state, who);
    let rows = held(state).into_iter();
    let rows = rows.filter(|row| row.by == actor || (row.on == actor && row.waits == 0));
    let rows = rows.filter_map(|row| {
        let mut line = power(book, &row.power)?.deed.label.clone();
        if row.by != actor {
            line.push_str(&format!(", from {}", name(&row.by)));
        } else if row.on != actor {
            line.push_str(&format!(", on {}", name(&row.on)));
        }
        if row.waits > 0 {
            line.push_str(&format!(", in {}", turns(row.waits)));
        } else if row.left > 0 {
            line.push_str(&format!(", {} left", turns(row.left)));
        }
        Some(line)
    });
    let rows: Vec<String> = rows.collect();
    if !rows.is_empty() {
        out.insert("held".into(), json!(rows));
    }
}
