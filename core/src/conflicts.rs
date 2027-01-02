//! A conflict that runs over several turns, such as a chase, an argument or a
//! battle between crowds.
//!
//! Two counts stand against each other. Reaching the end of one wins it, and
//! reaching the end of the other loses it. Those who are in it make the moves
//! the author wrote, and there is always a way out. Two groups can each be in
//! one of their own. When it ends, everyone goes back to where they were if the
//! author says so.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::body::{self, Life};
use crate::journeys::state::{self, State, Table};
use crate::journeys::{Deed, Effect, Journeys};

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn none<T>(rows: &[T]) -> bool {
    rows.is_empty()
}

/// A count from one number to another, up or down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Gauge {
    pub label: String,
    pub from: i64,
    pub to: i64,
}

impl Gauge {
    /// So many steps nearer its end, or further from it when they are negative.
    /// It never passes either end.
    pub(crate) fn step(&self, now: i64, by: i64) -> i64 {
        let (low, high) = (self.from.min(self.to), self.from.max(self.to));
        let by = if self.to < self.from { -by } else { by };
        now.saturating_add(by).clamp(low, high)
    }

    fn share(&self, now: i64) -> (i64, i64) {
        ((now - self.from).abs(), (self.to - self.from).abs().max(1))
    }
}

/// How one ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    #[default]
    Lost,
    Won,
    /// Whichever count is nearer its end. Level is lost.
    Ahead,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Move {
    #[serde(flatten)]
    pub deed: Deed,
    /// Steps nearer winning when it succeeds.
    #[serde(skip_serializing_if = "is_zero")]
    pub wins: i64,
    /// A number of whoever makes it that is added to those steps.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub adds: String,
    /// Steps nearer losing when it fails. Without a check it always counts.
    #[serde(skip_serializing_if = "is_zero")]
    pub loses: i64,
    /// Only whoever leads can make it.
    #[serde(skip_serializing_if = "is_false")]
    pub lead: bool,
    /// Whoever makes it leads from then on.
    #[serde(skip_serializing_if = "is_false")]
    pub takes_lead: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Conflict {
    pub id: String,
    pub label: String,
    /// How a player begins one. Without it only other rules do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begins: Option<Deed>,
    /// Everyone who is there is in it from the start.
    #[serde(skip_serializing_if = "is_false")]
    pub together: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joins: Option<Deed>,
    pub win: Gauge,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lose: Option<Gauge>,
    /// What happens when one move reaches both ends.
    pub both: End,
    pub moves: Vec<Move>,
    /// Each of them makes one move a turn.
    #[serde(skip_serializing_if = "is_false")]
    pub once: bool,
    /// Steps nearer losing as each turn ends.
    #[serde(skip_serializing_if = "is_zero")]
    pub presses: i64,
    #[serde(skip_serializing_if = "none")]
    pub each_turn: Vec<Effect>,
    /// Turns it can last. Zero is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: i64,
    /// What it is when the turns run out.
    pub late: End,
    /// How one character gets out of it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves: Option<Deed>,
    /// How whoever leads ends it for everyone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub yields: Option<Deed>,
    #[serde(skip_serializing_if = "none")]
    pub won: Vec<Effect>,
    #[serde(skip_serializing_if = "none")]
    pub lost: Vec<Effect>,
    /// What follows when the last one got out.
    #[serde(skip_serializing_if = "none")]
    pub left: Vec<Effect>,
    /// Everyone goes back to where they were when they came into it.
    #[serde(skip_serializing_if = "is_false")]
    pub returns: bool,
}

/// One that is going on now. Whoever leads is the first of `who`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Running {
    pub n: i64,
    pub conflict: String,
    pub win: i64,
    pub lose: i64,
    #[serde(skip_serializing_if = "is_zero")]
    pub turns: i64,
    pub who: Vec<String>,
    #[serde(skip_serializing_if = "none")]
    pub moved: Vec<String>,
    /// Where each of them came from.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub from: BTreeMap<String, String>,
}

/// What ended one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Over {
    Won,
    Lost,
    /// It was given up, or nobody is left in it.
    Left,
}

pub(crate) fn conflict<'a>(book: &'a Journeys, id: &str) -> Option<&'a Conflict> {
    book.conflicts.iter().find(|row| row.id == id)
}

pub(crate) fn running(state: &State) -> Vec<Running> {
    let rows = state.get("conflicts").cloned().unwrap_or_default();
    serde_json::from_value(rows).unwrap_or_default()
}

pub(crate) fn keep(state: &mut State, rows: &[Running]) {
    state.insert("conflicts".into(), json!(rows));
}

/// The one this character is in.
pub(crate) fn of(state: &State, actor: &str) -> Option<Running> {
    let mut rows = running(state).into_iter();
    rows.find(|row| row.who.iter().any(|one| one == actor))
}

/// Change one that is going on. A number that is gone changes nothing.
pub(crate) fn change(state: &mut State, n: i64, how: impl FnOnce(&mut Running)) {
    let mut rows = running(state);
    if let Some(row) = rows.iter_mut().find(|row| row.n == n) {
        how(row);
        keep(state, &rows);
    }
}

pub(crate) fn enter(book: &Journeys, state: &State, row: &mut Running, actor: &str) {
    row.who.push(actor.into());
    let at = state::place_of(book, state, actor);
    if !at.is_empty() {
        row.from.insert(actor.into(), at);
    }
}

/// Begin one with whoever started it, and with everyone who is there if it
/// takes them all. Somebody who is in another stays in that one.
pub(crate) fn begin(book: &Journeys, state: &mut State, conflict: &Conflict, actor: &str) {
    if of(state, actor).is_some() {
        return;
    }
    let mut rows = running(state);
    let held = state.get("conflict_n").and_then(Value::as_i64).unwrap_or(0);
    let n = held.max(rows.iter().map(|row| row.n).max().unwrap_or(0)) + 1;
    state.insert("conflict_n".into(), json!(n));
    let mut row = Running {
        n,
        conflict: conflict.id.clone(),
        win: conflict.win.from,
        lose: conflict.lose.as_ref().map_or(0, |row| row.from),
        ..Running::default()
    };
    enter(book, state, &mut row, actor);
    if conflict.together {
        for one in crate::powers::near(book, state, actor) {
            if one != actor && of(state, &one).is_none() && body::life(state, &one) == Life::Well {
                enter(book, state, &mut row, &one);
            }
        }
    }
    rows.push(row);
    keep(state, &rows);
}

/// Those of this kind that somebody here could come into.
pub(crate) fn beside(book: &Journeys, state: &State, actor: &str, id: &str) -> Vec<Running> {
    let here = state::place_of(book, state, actor);
    let near =
        |row: &Running| (row.who.iter()).any(|one| state::place_of(book, state, one) == here);
    let rows = running(state).into_iter();
    rows.filter(|row| row.conflict == id && near(row)).collect()
}

fn ahead(conflict: &Conflict, row: &Running) -> Over {
    let (have, of) = conflict.win.share(row.win);
    let (lost, out_of) = match &conflict.lose {
        Some(gauge) => gauge.share(row.lose),
        None => (0, 1),
    };
    // Compared as fractions, so counts of different lengths are fair.
    if have * out_of > lost * of {
        Over::Won
    } else {
        Over::Lost
    }
}

fn end(conflict: &Conflict, row: &Running, how: End) -> Over {
    match how {
        End::Won => Over::Won,
        End::Lost => Over::Lost,
        End::Ahead => ahead(conflict, row),
    }
}

/// Whether it is over as its counts stand now.
pub(crate) fn over(conflict: &Conflict, row: &Running) -> Option<Over> {
    if row.who.is_empty() {
        return Some(Over::Left);
    }
    let won = row.win == conflict.win.to;
    let lost = (conflict.lose.as_ref()).is_some_and(|gauge| row.lose == gauge.to);
    match (won, lost) {
        (true, true) => Some(end(conflict, row, conflict.both)),
        (true, false) => Some(Over::Won),
        (false, true) => Some(Over::Lost),
        _ if conflict.turns > 0 && row.turns >= conflict.turns => {
            Some(end(conflict, row, conflict.late))
        }
        _ => None,
    }
}

/// Somebody is out of whatever they were in.
pub(crate) fn forget(state: &mut State, actor: &str) {
    if let Some(row) = of(state, actor) {
        leave(state, row.n, actor);
    }
}

/// Somebody is out of this one, if they are still in it.
pub(crate) fn leave(state: &mut State, n: i64, actor: &str) {
    change(state, n, |row| row.who.retain(|one| one != actor));
}

fn the_move<'a>(conflict: &'a Conflict, id: &str) -> Option<&'a Move> {
    conflict.moves.iter().find(|row| row.deed.id == id)
}

/// A move that would do nothing for whoever leads already.
fn only_leads(row: &Move) -> bool {
    row.takes_lead && row.wins == 0 && row.adds.is_empty()
}

/// Whether this is something this character could do in or about a conflict.
pub(crate) fn offers(
    book: &Journeys,
    state: &State,
    actor: &str,
    (part, id, made): &(String, String, String),
) -> bool {
    let now = of(state, actor);
    match part.as_str() {
        "begin" => now.is_none(),
        "enter" => now.is_none() && !beside(book, state, actor, id).is_empty(),
        _ => now.is_some_and(|row| {
            let leads = row.who.first().is_some_and(|one| one == actor);
            let made = conflict(book, id).and_then(|conflict| the_move(conflict, made));
            row.conflict == *id && !(leads && made.is_some_and(only_leads))
        }),
    }
}

/// Why it cannot be done just now.
pub(crate) fn unready(
    book: &Journeys,
    state: &State,
    actor: &str,
    (part, id, made): &(String, String, String),
) -> Option<String> {
    let (conflict, row) = (conflict(book, id)?, of(state, actor)?);
    let first = row.who.first()?;
    let made = the_move(conflict, made);
    if (part == "yield" || made.is_some_and(|row| row.lead)) && first != actor {
        return Some(format!("{} leads this", body::called(state, first)));
    }
    let moved = conflict.once && row.moved.iter().any(|one| one == actor);
    (moved && made.is_some()).then(|| "You have made your move this turn".into())
}

/// Nobody walks away from one that is going on. They have to get out of it.
pub(crate) fn stays(book: &Journeys, state: &State, actor: &str) -> Option<String> {
    let row = of(state, actor)?;
    let label = &conflict(book, &row.conflict)?.label;
    Some(format!("You are in the middle of this: {label}"))
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "conflict", "part": name, "id": id})
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    // What other rules do to one: whether they begin, win or lose it.
    let mut others: BTreeMap<String, (bool, bool, bool)> = BTreeMap::new();
    crate::journeys::each_effect(book, &mut |_, effect| {
        if let Effect::Conflict {
            conflict,
            begin,
            wins,
            loses,
        } = effect
        {
            let row = others.entry(conflict.clone()).or_default();
            *row = (row.0 || *begin, row.1 || *wins > 0, row.2 || *loses > 0);
        }
    });
    for (index, row) in book.conflicts.iter().enumerate() {
        let at = |field: &str| format!("conflicts.{index}.{field}");
        let mut say = |field: &str, what, mend| out.push((at(field), what, mend));
        let (begins, wins, loses) = others.get(&row.id).copied().unwrap_or_default();
        if row.label.trim().is_empty() {
            say(
                "label",
                "This has no name.",
                "Name it as players will see it.",
            );
        }
        if row.begins.is_none() && !begins {
            say(
                "begins",
                "Nothing ever begins this.",
                "Say how a player begins it, or let an action begin it.",
            );
        }
        let mut gauges = vec![("win", &row.win)];
        gauges.extend(row.lose.as_ref().map(|gauge| ("lose", gauge)));
        for (field, gauge) in gauges {
            if gauge.label.trim().is_empty() {
                say(field, "This count has no name.", "Name what it counts.");
            }
            if gauge.from == gauge.to {
                say(
                    field,
                    "This count is at its end before anyone moves.",
                    "Let it begin and end at different numbers.",
                );
            }
        }
        let mut ids = BTreeSet::new();
        if row.moves.is_empty() {
            say("moves", "Nobody in this can do anything.", "Add a move.");
        } else if !(row.moves.iter())
            .all(|one| ids.insert(&one.deed.id) && ids.insert(&one.deed.label))
        {
            say(
                "moves",
                "Two moves here have one name.",
                "Give each a name of its own.",
            );
        }
        if !wins
            && !row
                .moves
                .iter()
                .any(|one| one.wins > 0 || !one.adds.is_empty())
        {
            say(
                "win",
                "Nothing brings this any nearer to its end, so it is never won.",
                "Let a move count towards it.",
            );
        }
        let loses = loses || row.presses > 0 || row.moves.iter().any(|one| one.loses > 0);
        match (&row.lose, loses) {
            (Some(_), false) => say(
                "lose",
                "Nothing brings this any nearer to its end, so it is never lost.",
                "Let a move or the turns count towards it, or take it away.",
            ),
            (None, true) => say(
                "lose",
                "Something counts towards losing, and there is no such count.",
                "Say what is lost, or take those steps away.",
            ),
            _ => {}
        }
        let out_of = row.leaves.is_some() || row.yields.is_some() || row.turns > 0;
        if !out_of && !(row.presses > 0 && row.lose.is_some()) {
            say(
                "leaves",
                "Nobody can get out of this, and it may never end.",
                "Say how somebody leaves it, or how many turns it lasts.",
            );
        }
        if row.turns < 0 || row.presses < 0 {
            say(
                "turns",
                "These cannot be fewer than none.",
                "Use zero or more.",
            );
        }
    }
    out
}

/// What everybody is told of the ones that are going on.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State) {
    let rows = running(state).into_iter().filter_map(|row| {
        let conflict = conflict(book, &row.conflict)?;
        let who: Vec<String> = row.who.iter().map(|one| body::called(state, one)).collect();
        let mut line = format!("{}: {}", conflict.label, who.join(", "));
        let mut count = |gauge: &Gauge, now: i64| {
            line.push_str(&format!(". {} {now}, to {}", gauge.label, gauge.to));
        };
        count(&conflict.win, row.win);
        if let Some(gauge) = &conflict.lose {
            count(gauge, row.lose);
        }
        if conflict.turns > 0 {
            let left = conflict.turns - row.turns;
            let turns = if left == 1 { "turn" } else { "turns" };
            line.push_str(&format!(". {left} {turns} left"));
        }
        Some(line)
    });
    let rows: Vec<String> = rows.collect();
    if !rows.is_empty() {
        out.insert("conflicts".into(), json!(rows));
    }
}

/// Whether a need about being in one holds. Without a name any will do.
pub(crate) fn within(state: &State, actor: &str, id: &str) -> bool {
    of(state, actor).is_some_and(|row| id.is_empty() || row.conflict == id)
}

/// What a move is worth to whoever makes it, now.
pub(crate) fn worth(row: &Move, table: &dyn Table, actor: &str) -> i64 {
    let own = match row.adds.is_empty() {
        true => 0,
        false => table.amount(&row.adds, actor).max(0),
    };
    row.wins + own
}
