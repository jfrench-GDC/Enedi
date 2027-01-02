//! Injuries, recovery, death and whoever comes after.
//!
//! A blow lands somewhere. What it does there is separate from the number it
//! takes away, so an arm can be useless while its owner is well, and the other
//! way round. Each injury is kept on its own, with where it is, so one can be
//! tended and the rest stay. A character whose health runs out is dying, and
//! whoever stands beside them has so many turns to help. The dead do nothing
//! and no healing brings them back, unless the author wrote a way. Otherwise
//! the player goes on as somebody who follows them, with only what is handed on.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State, Table};
use crate::journeys::{Bonus, Deed, Effect, Journeys, Need};

/// How long the name of whoever follows may be.
pub(crate) const NAME: i64 = 60;

fn one() -> i64 {
    1
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

/// Somewhere a blow can land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Spot {
    pub id: String,
    pub label: String,
    /// How many chances it has beside the others.
    pub weight: i64,
    pub hurts: Vec<Hurt>,
}

impl Default for Spot {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            weight: 1,
            hurts: Vec::new(),
        }
    }
}

/// The injury a blow of this size leaves. Of several, the hardest counts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hurt {
    #[serde(default = "one")]
    pub at_least: i64,
    #[serde(default)]
    pub injury: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Injury {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    /// Applied for each of them as each turn ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_turn: Vec<Effect>,
    /// How somebody here tends it. Without this it stays.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub care: Option<Deed>,
    /// What is left once it is tended, such as a scar.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub leaves: String,
}

/// What happens as a character's health runs out.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Body {
    /// The number that runs out.
    pub health: String,
    /// Turns that end before somebody dying is dead. Zero is at once.
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: i64,
    /// How somebody here keeps the dying alive.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<Deed>,
    /// How the dead are brought back. Without this nobody can be.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub revive: Option<Deed>,
    /// The health somebody brought back has.
    #[serde(skip_serializing_if = "is_zero")]
    pub rises: i64,
    /// Words for the table when somebody dies.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
    /// The numbers, clocks, tokens and items that whoever follows is given.
    /// Nothing else is theirs.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub keeps: Vec<String>,
}

/// Somebody a player can go on as. Each follows once in a line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Heir {
    pub id: String,
    pub label: String,
    /// Read from whoever died, before anything is handed on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
}

/// One injury somebody has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Wound {
    pub id: i64,
    pub injury: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub spot: String,
}

fn row<'a>(state: &'a State, key: &str, actor: &str) -> &'a Value {
    let rows = state.get(key).and_then(|rows| rows.get(actor));
    rows.unwrap_or(&Value::Null)
}

pub(crate) fn wounds(state: &State, actor: &str) -> Vec<Wound> {
    serde_json::from_value(row(state, "wounds", actor).clone()).unwrap_or_default()
}

pub(crate) fn injury<'a>(book: &'a Journeys, id: &str) -> Option<&'a Injury> {
    book.injuries.iter().find(|row| row.id == id)
}

/// Every injury somebody has, as the book describes it.
pub(crate) fn hurting<'a>(
    book: &'a Journeys,
    state: &State,
    actor: &str,
) -> Vec<(Wound, &'a Injury)> {
    let rows = wounds(state, actor).into_iter();
    rows.filter_map(|row| Some((row.clone(), injury(book, &row.injury)?)))
        .collect()
}

/// Whether somebody has this injury, or any, here or anywhere.
pub(crate) fn has(state: &State, actor: &str, injury: &str, spot: &str) -> bool {
    wounds(state, actor).iter().any(|row| {
        (injury.is_empty() || row.injury == injury) && (spot.is_empty() || row.spot == spot)
    })
}

/// Where a blow lands, by the chance each place has. `drawn` is below `chances`.
pub(crate) fn chances(book: &Journeys) -> i64 {
    book.spots.iter().map(|row| row.weight.max(0)).sum()
}

pub(crate) fn struck(book: &Journeys, mut drawn: i64) -> Option<&Spot> {
    book.spots.iter().find(|row| {
        drawn -= row.weight.max(0);
        drawn < 0
    })
}

/// What a blow of this size does there.
pub(crate) fn leaves(spot: &Spot, amount: i64) -> Option<&str> {
    let rows = spot.hurts.iter().filter(|row| amount >= row.at_least);
    rows.max_by_key(|row| row.at_least)
        .map(|row| row.injury.as_str())
}

pub(crate) fn wound(state: &mut State, actor: &str, injury: &str, spot: &str) {
    let next = state.get("wound").and_then(Value::as_i64).unwrap_or(0) + 1;
    state.insert("wound".into(), json!(next));
    let mut rows = wounds(state, actor);
    rows.push(Wound {
        id: next,
        injury: injury.into(),
        spot: spot.into(),
    });
    *state::nested(state, "wounds", actor) = json!(rows);
}

/// One injury is tended. What it leaves stays in the same place.
pub(crate) fn mend(book: &Journeys, state: &mut State, actor: &str, id: i64) {
    let mut rows = wounds(state, actor);
    let Some(at) = rows.iter().position(|row| row.id == id) else {
        return;
    };
    let gone = rows.remove(at);
    *state::nested(state, "wounds", actor) = json!(rows);
    let left = injury(book, &gone.injury).map_or("", |row| row.leaves.as_str());
    if !left.is_empty() {
        wound(state, actor, left, &gone.spot);
    }
}

/// An injury's name, with where it is.
pub(crate) fn name(book: &Journeys, wound: &Wound) -> String {
    let label = injury(book, &wound.injury).map_or(wound.injury.as_str(), |row| &row.label);
    match book.spots.iter().find(|row| row.id == wound.spot) {
        Some(spot) => format!("{label} ({})", spot.label),
        None => label.into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Life {
    Well,
    /// Turns left. Nobody who has been helped is counting.
    Dying(i64),
    Helped,
    Dead,
}

pub(crate) fn life(state: &State, actor: &str) -> Life {
    let row = row(state, "life", actor);
    match row["is"].as_str() {
        Some("dying") => Life::Dying(row["turns"].as_i64().unwrap_or(0)),
        Some("helped") => Life::Helped,
        Some("dead") => Life::Dead,
        _ => Life::Well,
    }
}

pub(crate) fn set_life(state: &mut State, actor: &str, life: Life) {
    *state::nested(state, "life", actor) = match life {
        Life::Well => Value::Null,
        Life::Dying(turns) => json!({"is": "dying", "turns": turns}),
        Life::Helped => json!({"is": "helped"}),
        Life::Dead => json!({"is": "dead"}),
    };
}

/// Somebody dying or dead does nothing.
pub(crate) fn stopped(state: &State, actor: &str) -> Option<&'static str> {
    match life(state, actor) {
        Life::Well => None,
        Life::Dying(_) => Some("You are dying"),
        Life::Helped => Some("You are out of the fight until you are healed"),
        Life::Dead => Some("You are dead"),
    }
}

/// Everyone seated who stands where this character does, themselves included.
fn beside(book: &Journeys, state: &State, actor: &str) -> Vec<String> {
    let here = state::place_of(book, state, actor);
    let mut rows = state::party(state);
    rows.retain(|one| one == actor || state::place_of(book, state, one) == here);
    rows
}

/// Everyone here with this injury, and which of theirs it is.
pub(crate) fn tended(
    book: &Journeys,
    state: &State,
    actor: &str,
    injury: &str,
) -> Vec<(String, Wound)> {
    let mut out = Vec::new();
    for one in beside(book, state, actor) {
        if life(state, &one) == Life::Dead {
            continue;
        }
        let rows = wounds(state, &one).into_iter();
        out.extend(
            rows.filter(|row| row.injury == injury)
                .map(|row| (one.clone(), row)),
        );
    }
    out
}

/// Everyone here who is dying, or who is dead.
pub(crate) fn fallen(book: &Journeys, state: &State, actor: &str, dead: bool) -> Vec<String> {
    let mut rows = beside(book, state, actor);
    rows.retain(|one| match life(state, one) {
        Life::Dying(_) => !dead,
        Life::Dead => dead,
        _ => false,
    });
    rows
}

/// Who can follow somebody now.
pub(crate) fn heirs<'a>(book: &'a Journeys, table: &dyn Table, actor: &str) -> Vec<&'a Heir> {
    let line = row(table.state(), "line", actor);
    let been = |id: &str| {
        let rows = line["heirs"].as_array().into_iter().flatten();
        rows.clone().any(|row| row == id)
    };
    let rows = book.heirs.iter().filter(|row| !been(&row.id));
    rows.filter(|row| {
        let meets = |need: &Need| state::met(book, table, actor, "", need);
        row.needs.iter().all(meets)
    })
    .collect()
}

/// The name this player's character goes by now.
pub(crate) fn called(state: &State, actor: &str) -> String {
    let own = row(state, "line", actor)["name"].as_str();
    let own = own.or_else(|| state::cast(state, actor)["name"].as_str());
    own.unwrap_or(actor).into()
}

/// The player goes on as somebody else. Whoever they were stays in the line.
pub(crate) fn succeed(state: &mut State, actor: &str, heir: &str, name: &str) {
    let was = called(state, actor);
    let line = state::nested(state, "line", actor);
    if !line.is_object() {
        *line = json!({"before": [], "heirs": []});
    }
    line["name"] = json!(name);
    for (key, value) in [("before", was.as_str()), ("heirs", heir)] {
        if let Some(rows) = line[key].as_array_mut() {
            rows.push(json!(value));
        }
    }
}

/// What each of the actions here does, in steps. The deed's own steps run
/// between choosing who it is for and what it does for them.
pub(crate) fn part(name: &str, injury: &str) -> Value {
    json!({"op": "journey", "do": "body", "part": name, "injury": injury})
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    let mut apart = |list: &str, rows: Vec<(&str, &str)>| {
        let (mut ids, mut labels) = (BTreeSet::new(), BTreeSet::new());
        for (index, (id, label)) in rows.into_iter().enumerate() {
            let fresh = !id.trim().is_empty() && ids.insert(id);
            if label.trim().is_empty() || !fresh || !labels.insert(label.trim()) {
                out.push((
                    format!("{list}.{index}"),
                    "Players could not tell these apart.",
                    "Give each one a name of its own.",
                ));
            }
        }
    };
    let pair = |id, label| -> (&str, &str) { (id, label) };
    apart(
        "spots",
        (book.spots.iter())
            .map(|row| pair(&row.id, &row.label))
            .collect(),
    );
    apart(
        "injuries",
        (book.injuries.iter())
            .map(|row| pair(&row.id, &row.label))
            .collect(),
    );
    apart(
        "heirs",
        (book.heirs.iter())
            .map(|row| pair(&row.id, &row.label))
            .collect(),
    );
    for (index, spot) in book.spots.iter().enumerate() {
        if spot.weight < 1 {
            out.push((
                format!("spots.{index}.weight"),
                "No blow could land here.",
                "Give it a chance of 1 or more.",
            ));
        }
        let mut sizes = BTreeSet::new();
        for (row, hurt) in spot.hurts.iter().enumerate() {
            if hurt.at_least < 1 || !sizes.insert(hurt.at_least) {
                out.push((
                    format!("spots.{index}.hurts.{row}.at_least"),
                    "Two injuries answer the same blow here, or one answers no blow.",
                    "Give each a size of its own, 1 or more.",
                ));
            }
        }
    }
    for (index, injury) in book.injuries.iter().enumerate() {
        let mut seen = BTreeSet::from([injury.id.as_str()]);
        let mut next = injury.leaves.as_str();
        while !next.is_empty() && seen.insert(next) {
            next = book
                .injuries
                .iter()
                .find(|row| row.id == next)
                .map_or("", |row| &row.leaves);
        }
        if next == injury.id {
            out.push((
                format!("injuries.{index}.leaves"),
                "Tending this leads back to it, so it could never be gone.",
                "Leave something else, or nothing.",
            ));
        }
    }
    if let Some(body) = &book.body {
        if body.turns < 0 {
            out.push((
                "body.turns".into(),
                "Nobody can die before they are hurt.",
                "Use 0 to die at once, or a number of turns.",
            ));
        }
        if body.help.is_some() && body.turns < 1 {
            out.push((
                "body.help".into(),
                "Nobody is ever dying here, so nobody can be helped.",
                "Give the dying one turn or more.",
            ));
        }
        if body.revive.is_some() && body.rises < 1 {
            out.push((
                "body.rises".into(),
                "Somebody brought back would die again at once.",
                "Say what health they have, above its lowest.",
            ));
        }
    } else {
        for (list, used) in [
            ("spots", !book.spots.is_empty()),
            ("heirs", !book.heirs.is_empty()),
        ] {
            if used {
                out.push((
                    list.into(),
                    "Nothing says which number is a character's health.",
                    "Choose it under Dying.",
                ));
            }
        }
    }
    out
}

/// Where somebody is hurt, whether they live, and who came before them.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let hurts = |one: &str| -> Vec<String> {
        let rows = wounds(state, one);
        rows.iter().map(|row| name(book, row)).collect()
    };
    if !hurts(actor).is_empty() {
        out.insert("injuries".into(), json!(hurts(actor)));
    }
    let fate = |one: &str| match life(state, one) {
        Life::Well => None,
        Life::Dying(1) => Some("dying, 1 turn left".to_string()),
        Life::Dying(turns) => Some(format!("dying, {turns} turns left")),
        Life::Helped => Some("no longer dying".to_string()),
        Life::Dead => Some("dead".to_string()),
    };
    let fates: Vec<String> = state::party(state)
        .iter()
        .filter_map(|one| Some(format!("{}: {}", called(state, one), fate(one)?)))
        .collect();
    if !fates.is_empty() {
        out.insert("fates".into(), json!(fates));
    }
    let lines: Vec<String> = state::party(state)
        .iter()
        .filter_map(|one| {
            let before = row(state, "line", one)["before"].as_array()?.clone();
            let before: Vec<&str> = before.iter().filter_map(Value::as_str).collect();
            Some(format!(
                "{}, after {}",
                called(state, one),
                before.join(", ")
            ))
        })
        .collect();
    if !lines.is_empty() {
        out.insert("line".into(), json!(lines));
    }
}
