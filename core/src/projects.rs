//! Work that takes more than one sitting, and the time away it is done in.
//!
//! A project keeps how far it has come. Work brings it nearer, a setback takes
//! some away, and an interruption stops it without losing anything. Others can
//! help with the next piece of work. In time away, everyone has so many things
//! they can do in each part of it, so nobody helps in two places at once.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::body::{self, Life};
use crate::journeys::state::{self, State};
use crate::journeys::{Deed, Effect, Journeys};

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_one(n: &i64) -> bool {
    *n == 1
}
fn is_false(value: &bool) -> bool {
    !*value
}

/// Something that happens as a project comes this far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Stage {
    pub at: i64,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Project {
    pub id: String,
    pub label: String,
    /// The whole party has one between them. Otherwise everyone has their own.
    #[serde(skip_serializing_if = "is_false")]
    pub common: bool,
    /// Without this it has begun as the game opens.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begins: Option<Deed>,
    /// Steps it takes.
    pub length: i64,
    pub work: Deed,
    /// Steps nearer when the work succeeds.
    #[serde(skip_serializing_if = "is_one")]
    pub adds: i64,
    /// Steps lost when it fails.
    #[serde(skip_serializing_if = "is_zero")]
    pub slips: i64,
    /// How somebody else helps with the next piece of work.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub helps: Option<Deed>,
    /// Steps each helper adds when that work succeeds.
    #[serde(skip_serializing_if = "is_one")]
    pub helped: i64,
    /// Helpers at once. Zero is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub most: i64,
    /// How it goes on after something interrupted it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resumes: Option<Deed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<Stage>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub finished: Vec<Effect>,
    /// It can be begun again once it is finished.
    #[serde(skip_serializing_if = "is_false")]
    pub again: bool,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            id: String::new(),
            label: String::new(),
            common: false,
            begins: None,
            length: 0,
            work: Deed::default(),
            adds: 1,
            slips: 0,
            helps: None,
            helped: 1,
            most: 0,
            resumes: None,
            stages: Vec::new(),
            finished: Vec::new(),
            again: false,
        }
    }
}

/// Time the party spends away from the story, in parts such as weeks.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TimeAway {
    /// What one part of it is called, such as a week.
    pub label: String,
    /// How a player calls it. Without it only other rules do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub begins: Option<Deed>,
    /// How many parts it has. Zero lasts until somebody goes back.
    #[serde(skip_serializing_if = "is_zero")]
    pub parts: i64,
    /// Things each character can do in one part.
    pub each: i64,
    /// What they can do besides projects. Each takes one of those.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pastimes: Vec<Deed>,
    /// Happens as each part ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_part: Vec<Effect>,
    /// How a player ends it early.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub returns: Option<Deed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub back: Vec<Effect>,
}

impl Default for TimeAway {
    fn default() -> Self {
        Self {
            label: String::new(),
            begins: None,
            parts: 0,
            each: 1,
            pastimes: Vec::new(),
            each_part: Vec::new(),
            returns: None,
            back: Vec::new(),
        }
    }
}

/// One that somebody has begun.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Begun {
    pub project: String,
    /// Empty when it is the party's.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub owner: String,
    pub steps: i64,
    /// The furthest it has come, so that no stage happens twice.
    pub furthest: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub helpers: Vec<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub halted: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub finished: bool,
}

/// The time away that the party is in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Away {
    /// Which part this is, counted from one.
    pub part: i64,
    /// Things each of them has done in it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub used: BTreeMap<String, i64>,
}

pub(crate) fn project<'a>(book: &'a Journeys, id: &str) -> Option<&'a Project> {
    book.projects.iter().find(|row| row.id == id)
}

fn kept(state: &State) -> Vec<Begun> {
    let rows = state.get("projects").cloned().unwrap_or_default();
    serde_json::from_value(rows).unwrap_or_default()
}

fn owner(row: &Project, actor: &str) -> String {
    match row.common {
        true => String::new(),
        false => actor.into(),
    }
}

/// How one stands for its owner. One that nobody has to begin is there.
pub(crate) fn of(state: &State, row: &Project, actor: &str) -> Option<Begun> {
    let owner = owner(row, actor);
    let mut rows = kept(state).into_iter();
    let found = rows.find(|one| one.project == row.id && one.owner == owner);
    found.or_else(|| {
        row.begins.is_none().then(|| Begun {
            project: row.id.clone(),
            owner,
            ..Begun::default()
        })
    })
}

pub(crate) fn keep(state: &mut State, row: Begun) {
    let mut rows = kept(state);
    let same = |one: &Begun| one.project == row.project && one.owner == row.owner;
    match rows.iter_mut().find(|one| same(one)) {
        Some(one) => *one = row,
        None => rows.push(row),
    }
    state.insert("projects".into(), json!(rows));
}

/// A project begins anew.
pub(crate) fn begin(state: &mut State, row: &Project, actor: &str) {
    keep(
        state,
        Begun {
            project: row.id.clone(),
            owner: owner(row, actor),
            ..Begun::default()
        },
    );
}

/// The projects of others that this character could help with, as the owner
/// each belongs to. The party's own has no owner.
pub(crate) fn to_help(state: &State, row: &Project, actor: &str) -> Vec<String> {
    let owners = match row.common {
        true => vec![String::new()],
        false => state::party(state),
    };
    let room = |one: &Begun| {
        !one.halted
            && !one.finished
            && !one.helpers.iter().any(|who| who == actor)
            && (row.most == 0 || (one.helpers.len() as i64) < row.most)
    };
    let owners = owners.into_iter().filter(|who| who != actor);
    owners
        .filter(|who| of(state, row, who).is_some_and(|one| room(&one)))
        .collect()
}

pub(crate) fn away(state: &State) -> Option<Away> {
    serde_json::from_value(state.get("away")?.clone()).ok()
}

pub(crate) fn set_away(state: &mut State, now: Option<&Away>) {
    match now {
        Some(now) => state.insert("away".into(), json!(now)),
        None => state.remove("away"),
    };
}

fn left(book: &Journeys, state: &State, actor: &str) -> i64 {
    let each = book.time_away.as_ref().map_or(0, |row| row.each);
    let used = away(state).and_then(|now| now.used.get(actor).copied());
    (each - used.unwrap_or(0)).max(0)
}

/// Uses up some of what this character can do in this part. `all` is the rest.
pub(crate) fn spend(book: &Journeys, state: &mut State, actor: &str, all: bool) {
    let Some(mut now) = away(state) else { return };
    let left = left(book, state, actor);
    *now.used.entry(actor.into()).or_default() += if all { left } else { left.min(1) };
    set_away(state, Some(&now));
}

/// Whether nobody who could do anything has something left to do.
pub(crate) fn part_over(book: &Journeys, state: &State) -> bool {
    let party = state::party(state).into_iter();
    let mut able = party.filter(|one| body::life(state, one) == Life::Well);
    away(state).is_some() && able.all(|one| left(book, state, &one) == 0)
}

/// Helpers go back to their own work as a part ends.
pub(crate) fn release(state: &mut State) {
    let mut rows = kept(state);
    rows.iter_mut().for_each(|row| row.helpers.clear());
    if !rows.is_empty() {
        state.insert("projects".into(), json!(rows));
    }
}

/// Whether this is something this character could see to.
pub(crate) fn offers(
    book: &Journeys,
    state: &State,
    actor: &str,
    (part, id): (&str, &str),
) -> bool {
    let time = away(state).is_some();
    match part {
        "away" => return !time,
        "while" | "rest" | "back" => return time,
        _ => {}
    }
    let Some(row) = project(book, id) else {
        return false;
    };
    let now = of(state, row, actor);
    let open = now.as_ref().is_some_and(|one| !one.finished);
    // Nobody begins one or takes it up again only in time away.
    let free = time || book.time_away.is_none();
    match part {
        "plan" => now.is_none_or(|one| one.finished && row.again),
        "labour" => free && open,
        "resume" => now.is_some_and(|one| one.halted && !one.finished),
        "assist" => free && !to_help(state, row, actor).is_empty(),
        _ => false,
    }
}

/// Why it cannot be done just now.
pub(crate) fn unready(
    book: &Journeys,
    state: &State,
    actor: &str,
    (part, id): (&str, &str),
) -> Option<String> {
    if away(state).is_some()
        && ["labour", "assist", "while", "rest"].contains(&part)
        && left(book, state, actor) < 1
    {
        return Some("You have no time left for that".into());
    }
    let now = of(state, project(book, id)?, actor)?;
    (part == "labour" && now.halted).then(|| "This was interrupted".into())
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "project", "part": name, "id": id})
}

/// What a need asks: one that is done, or one that has come this far.
pub(crate) fn stands(
    book: &Journeys,
    state: &State,
    actor: &str,
    (id, done, least): (&str, bool, i64),
) -> bool {
    let now = project(book, id).and_then(|row| of(state, row, actor));
    now.is_some_and(|one| (!done || one.finished) && one.steps >= least)
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    let (mut calls, mut halts) = (false, BTreeSet::new());
    crate::journeys::each_effect(book, &mut |_, effect| match effect {
        Effect::Away { ends } => calls |= !ends,
        Effect::Project { project, halt, .. } if *halt => {
            halts.insert(project.clone());
        }
        _ => {}
    });
    for (index, row) in book.projects.iter().enumerate() {
        let mut say = |field: &str, what, mend| {
            out.push((format!("projects.{index}.{field}"), what, mend));
        };
        if row.label.trim().is_empty() {
            say(
                "label",
                "This has no name.",
                "Name it as players will see it.",
            );
        }
        if row.length < 1 {
            say(
                "length",
                "This is finished before anybody works on it.",
                "Give it a step or more.",
            );
        }
        if row.adds < 0 || row.slips < 0 || row.helped < 0 || row.most < 0 {
            say(
                "adds",
                "These cannot be fewer than none.",
                "Use zero or more.",
            );
        }
        if row.adds == 0 && (row.helps.is_none() || row.helped == 0) {
            say(
                "adds",
                "Work brings this no nearer, so it is never finished.",
                "Let work add a step or more.",
            );
        }
        if row.slips > 0 && row.work.check.is_none() {
            say(
                "slips",
                "This work cannot fail, so nothing is ever lost.",
                "Add a check, or take the loss away.",
            );
        }
        let far = |stage: &Stage| stage.at < 1 || stage.at >= row.length;
        if row.stages.iter().any(far) {
            say(
                "stages",
                "There is a stage that comes before the start or after the end.",
                "Put each between the first step and the last.",
            );
        }
        if halts.contains(&row.id) && row.resumes.is_none() {
            say(
                "resumes",
                "Something interrupts this, and nobody can take it up again.",
                "Say how it goes on.",
            );
        }
        if row.again && row.begins.is_none() {
            say(
                "again",
                "Nobody begins this, so nobody begins it again.",
                "Say how it is begun.",
            );
        }
    }
    let Some(row) = &book.time_away else {
        return out;
    };
    let mut say = |field: &str, what, mend| out.push((format!("time_away.{field}"), what, mend));
    if row.label.trim().is_empty() {
        say(
            "label",
            "This has no name.",
            "Name one part of it, such as a week.",
        );
    }
    if row.begins.is_none() && !calls {
        say(
            "begins",
            "Nobody ever gets any time away.",
            "Say how it begins, or let an action begin it.",
        );
    }
    if row.each < 1 {
        say("each", "Nobody can do anything in it.", "Use one or more.");
    }
    if row.parts < 1 && row.returns.is_none() {
        say(
            "parts",
            "This never ends.",
            "Say how many parts it has, or how somebody ends it.",
        );
    }
    let mut ids = BTreeSet::new();
    if !row.pastimes.iter().all(|one| ids.insert(&one.id)) {
        say(
            "pastimes",
            "Two of these have one name.",
            "Give each a name of its own.",
        );
    }
    out
}

/// What a player is told of the work they can see, and of their time.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let mut lines = Vec::new();
    for row in &book.projects {
        let owners = match row.common {
            true => vec![String::new()],
            false => state::party(state),
        };
        for owner in owners {
            let Some(now) = of(state, row, &owner) else {
                continue;
            };
            let untouched = now
                == Begun {
                    project: now.project.clone(),
                    owner: now.owner.clone(),
                    ..Begun::default()
                };
            if row.begins.is_none() && untouched && !row.common && owner != actor {
                continue;
            }
            let mut line = row.label.clone();
            if !row.common && owner != actor {
                line = format!("{}: {line}", body::called(state, &owner));
            }
            if now.finished {
                line.push_str(", finished");
            } else {
                line.push_str(&format!(", {} of {}", now.steps, row.length));
            }
            if now.halted {
                line.push_str(", interrupted");
            }
            if !now.helpers.is_empty() {
                let who = now.helpers.iter().map(|one| body::called(state, one));
                let who: Vec<String> = who.collect();
                line.push_str(&format!(", with {}", who.join(" and ")));
            }
            lines.push(line);
        }
    }
    if !lines.is_empty() {
        out.insert("projects".into(), json!(lines));
    }
    if let (Some(now), Some(row)) = (away(state), &book.time_away) {
        let mut line = format!("{} {}", row.label, now.part);
        if row.parts > 0 {
            line.push_str(&format!(" of {}", row.parts));
        }
        let left = left(book, state, actor);
        let things = if left == 1 { "thing" } else { "things" };
        line.push_str(&format!(", {left} {things} left to do"));
        out.insert("away".into(), json!([line]));
    }
}

/// A project goes with whoever owned it, and so does a helper.
pub(crate) fn forget(state: &mut State, actor: &str) {
    let mut rows = kept(state);
    if rows.is_empty() {
        return;
    }
    rows.retain(|row| row.owner != actor);
    rows.iter_mut()
        .for_each(|row| row.helpers.retain(|one| one != actor));
    state.insert("projects".into(), json!(rows));
}
