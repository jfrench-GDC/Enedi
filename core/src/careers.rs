//! Life paths and careers, what is learned in them, and getting better by doing.
//!
//! A character takes up a career and serves in it a term at a time. Each term
//! is played once: what it gave or cost stands, and one that failed gives none
//! of what a good one would have. Advances are bought while a career offers
//! them, once each, whichever career sold them. A study is the other way to get
//! better. Attempts are marked by how hard they were for this character on the
//! day, and a mark keeps that, however much better they become.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State};
use crate::journeys::{Deed, Effect, Journeys};

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Career {
    pub id: String,
    pub label: String,
    /// How it is taken up. Without this nothing stands in the way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joins: Option<Deed>,
    /// What one term is. A failed check is a failed term.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serves: Option<Deed>,
    /// How it is left, and what leaving gives.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves: Option<Deed>,
    /// Good terms needed before it can be left.
    #[serde(skip_serializing_if = "is_zero")]
    pub least: i64,
    /// The most terms. Zero is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub most: i64,
    /// Advances that have to be taken before it can be left.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Careers it leads to. Empty is any.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exits: Vec<String>,
    /// Nobody begins with it.
    #[serde(skip_serializing_if = "is_false")]
    pub later: bool,
}

/// Something bought while a career offers it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Advance {
    #[serde(flatten)]
    pub deed: Deed,
    /// Careers that offer it. Empty is any, and no career at all.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub careers: Vec<String>,
}

/// How hard an attempt was, by how far its difficulty is over the ability.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Level {
    pub id: String,
    pub label: String,
    pub over: i64,
    /// Marks of this kind needed.
    pub marks: i64,
}

/// Getting better at something by trying it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Study {
    #[serde(flatten)]
    pub deed: Deed,
    /// The number an attempt is measured against.
    pub ability: String,
    pub levels: Vec<Level>,
    /// The same attempt at the same thing counts again and again.
    #[serde(skip_serializing_if = "is_false")]
    pub repeats: bool,
}

/// A career somebody is done with.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Past {
    pub career: String,
    pub terms: i64,
    pub dismissed: bool,
}

/// One character's path so far.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Path {
    pub now: String,
    pub terms: i64,
    /// Every term, the failed ones too.
    pub served: i64,
    pub past: Vec<Past>,
    pub advances: Vec<String>,
}

/// An attempt that counted, as hard as it was then.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Mark {
    pub study: String,
    pub level: String,
    pub from: String,
}

fn of<T: for<'a> Deserialize<'a> + Default>(state: &State, key: &str, actor: &str) -> T {
    let row = state.get(key).and_then(|rows| rows.get(actor));
    row.and_then(|row| serde_json::from_value(row.clone()).ok())
        .unwrap_or_default()
}

pub(crate) fn path(state: &State, actor: &str) -> Path {
    of(state, "careers", actor)
}

fn keep(state: &mut State, actor: &str, path: &Path) {
    *state::nested(state, "careers", actor) = json!(path);
}

fn marks(state: &State, actor: &str) -> Vec<Mark> {
    of(state, "marks", actor)
}

pub(crate) fn career<'a>(book: &'a Journeys, id: &str) -> Option<&'a Career> {
    book.careers.iter().find(|row| row.id == id)
}

/// Whether this character could take a career up now.
pub(crate) fn opens(book: &Journeys, state: &State, actor: &str, id: &str) -> bool {
    let path = path(state, actor);
    let Some(row) = career(book, id).filter(|_| path.now.is_empty()) else {
        return false;
    };
    let Some(last) = path.past.last() else {
        return !row.later;
    };
    let exits = career(book, &last.career).map_or(&[][..], |row| &row.exits[..]);
    exits.is_empty() || exits.iter().any(|one| one == id)
}

/// Whether another term can be served.
pub(crate) fn goes_on(book: &Journeys, state: &State, actor: &str, id: &str) -> bool {
    let path = path(state, actor);
    path.now == id && career(book, id).is_some_and(|row| row.most == 0 || path.served < row.most)
}

/// Whether an advance is for sale to this character. Each is bought once.
pub(crate) fn offers(book: &Journeys, state: &State, actor: &str, id: &str) -> bool {
    let path = path(state, actor);
    let row = book.advances.iter().find(|row| row.deed.id == id);
    row.is_some_and(|row| row.careers.is_empty() || row.careers.contains(&path.now))
        && !path.advances.iter().any(|one| one == id)
}

/// Why a career cannot be left yet.
pub(crate) fn kept_in(book: &Journeys, state: &State, actor: &str, id: &str) -> Option<String> {
    let (row, path) = (career(book, id)?, path(state, actor));
    if path.terms < row.least {
        return Some(format!("Serve {} first", terms(row.least)));
    }
    let missing = row
        .requires
        .iter()
        .find(|one| !path.advances.contains(one))?;
    let label = book.advances.iter().find(|row| row.deed.id == *missing);
    let label = label.map_or(missing.as_str(), |row| &row.deed.label);
    Some(format!("First take: {label}"))
}

fn terms(count: i64) -> String {
    match count {
        1 => "1 term".into(),
        count => format!("{count} terms"),
    }
}

pub(crate) fn join(state: &mut State, actor: &str, id: &str) {
    let mut row = path(state, actor);
    row.now = id.into();
    (row.terms, row.served) = (0, 0);
    keep(state, actor, &row);
}

/// A term is over. Somebody dismissed in it has no career to count it in.
pub(crate) fn serve(state: &mut State, actor: &str, id: &str, well: bool) {
    let mut row = path(state, actor);
    if row.now == id {
        row.served += 1;
        row.terms += i64::from(well);
        keep(state, actor, &row);
    }
}

/// A career is over. Returns whether there was one.
pub(crate) fn leave(state: &mut State, actor: &str, dismissed: bool) -> bool {
    let mut row = path(state, actor);
    if row.now.is_empty() {
        return false;
    }
    row.past.push(Past {
        career: std::mem::take(&mut row.now),
        terms: row.terms,
        dismissed,
    });
    (row.terms, row.served) = (0, 0);
    keep(state, actor, &row);
    true
}

pub(crate) fn take(state: &mut State, actor: &str, id: &str) {
    let mut row = path(state, actor);
    if !row.advances.iter().any(|one| one == id) {
        row.advances.push(id.into());
    }
    keep(state, actor, &row);
}

pub(crate) fn has(state: &State, actor: &str, advance: &str) -> bool {
    path(state, actor).advances.iter().any(|one| one == advance)
}

/// Good terms in a career, or in any. `past` counts those somebody has left.
/// `None` is somebody who was never in it.
pub(crate) fn served(state: &State, actor: &str, career: &str, past: bool) -> Option<i64> {
    let path = path(state, actor);
    let fits = |id: &str| !id.is_empty() && (career.is_empty() || career == id);
    let now = fits(&path.now).then_some(path.terms);
    let before = path.past.iter().filter(|row| past && fits(&row.career));
    let all: Vec<i64> = before.map(|row| row.terms).chain(now).collect();
    (!all.is_empty()).then(|| all.iter().sum())
}

pub(crate) fn study<'a>(book: &'a Journeys, id: &str) -> Option<&'a Study> {
    book.studies.iter().find(|row| row.deed.id == id)
}

/// Mark an attempt, as hard as it was. Returns what kind it was, if it counted.
pub(crate) fn mark<'a>(
    book: &'a Journeys,
    state: &mut State,
    actor: &str,
    id: &str,
    over: i64,
    from: &str,
) -> Option<&'a str> {
    let study = study(book, id)?;
    let levels = study.levels.iter().filter(|row| over >= row.over);
    let level = levels.max_by_key(|row| row.over)?;
    let mut rows = marks(state, actor);
    let again = |row: &Mark| row.study == id && row.from == from;
    if !study.repeats && rows.iter().any(again) {
        return None;
    }
    rows.push(Mark {
        study: id.into(),
        level: level.id.clone(),
        from: from.into(),
    });
    *state::nested(state, "marks", actor) = json!(rows);
    Some(&level.label)
}

fn counted<'a>(state: &State, actor: &str, study: &'a Study) -> Vec<(&'a Level, i64)> {
    let rows = marks(state, actor);
    let count = |level: &Level| {
        let same = |row: &&Mark| row.study == study.deed.id && row.level == level.id;
        rows.iter().filter(same).count() as i64
    };
    let levels = study.levels.iter().filter(|level| level.marks > 0);
    levels.map(|level| (level, count(level))).collect()
}

/// Why a study is not done yet.
pub(crate) fn unready(book: &Journeys, state: &State, actor: &str, id: &str) -> Option<String> {
    let rows = counted(state, actor, study(book, id)?);
    let (level, have) = rows.into_iter().find(|(level, have)| *have < level.marks)?;
    Some(format!(
        "Needs {} marked {}, and there are {have}",
        level.marks, level.label
    ))
}

/// What was learned is used up, and the next step asks for new marks.
pub(crate) fn learned(state: &mut State, actor: &str, id: &str) {
    let mut rows = marks(state, actor);
    rows.retain(|row| row.study != id);
    *state::nested(state, "marks", actor) = json!(rows);
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "career", "part": name, "id": id})
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    let (mut ids, mut labels) = (BTreeSet::new(), BTreeSet::new());
    for (index, row) in book.careers.iter().enumerate() {
        let at = |field: &str| format!("careers.{index}.{field}");
        let fresh = !row.id.trim().is_empty() && ids.insert(&row.id);
        if row.label.trim().is_empty() || !fresh || !labels.insert(row.label.trim()) {
            out.push((
                format!("careers.{index}"),
                "Players could not tell these apart.",
                "Give each one a name of its own.",
            ));
        }
        let (least, most) = (row.least, row.most);
        if least < 0 || most < 0 || (most > 0 && least > most) {
            out.push((
                at("least"),
                "Nobody could serve long enough to leave this.",
                "Ask for fewer terms, or allow more.",
            ));
        }
        if least > 0 && row.serves.is_none() {
            out.push((
                at("serves"),
                "It asks for terms, and there is no way to serve one.",
                "Say what a term is, or ask for none.",
            ));
        }
        let sold = |id: &String| {
            let mut rows = book.advances.iter().filter(|one| one.deed.id == *id);
            rows.any(|one| one.careers.is_empty() || one.careers.contains(&row.id))
        };
        let known = |id: &String| book.advances.iter().any(|one| one.deed.id == *id);
        if row.requires.iter().any(|id| known(id) && !sold(id)) {
            out.push((
                at("requires"),
                "It asks for an advance that it does not offer.",
                "Offer it in this career, or stop asking for it.",
            ));
        }
        let leads = |other: &Career| {
            other.id != row.id && (other.exits.is_empty() || other.exits.contains(&row.id))
        };
        if row.later && !book.careers.iter().any(leads) {
            out.push((
                at("later"),
                "No career leads here, so nobody can ever reach it.",
                "Let another lead to it, or let somebody begin with it.",
            ));
        }
    }
    for (index, row) in book.studies.iter().enumerate() {
        let (mut ids, mut sizes) = (BTreeSet::new(), BTreeSet::new());
        let apart = |row: &Level| !row.id.is_empty() && !row.label.trim().is_empty();
        let mut fits =
            |row: &Level| apart(row) && ids.insert(row.id.clone()) && sizes.insert(row.over);
        if row.levels.is_empty() || !row.levels.iter().all(&mut fits) {
            out.push((
                format!("studies.{index}.levels"),
                "An attempt could not be told to be one of these.",
                "Give each a name and a difficulty of its own.",
            ));
        }
        if row.levels.iter().all(|row| row.marks < 1) {
            out.push((
                format!("studies.{index}.levels"),
                "It asks for no marks at all.",
                "Ask for one or more of some kind.",
            ));
        }
        let mut marked = false;
        crate::journeys::each_effect(book, &mut |_, effect| {
            marked |= matches!(effect, Effect::Mark { study, .. } if *study == row.deed.id);
        });
        if !marked {
            out.push((
                format!("studies.{index}"),
                "No action ever marks this, so nobody could learn it.",
                "Add a mark for it to something a player does.",
            ));
        }
    }
    out
}

/// A character's own path, as lines they can read.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, actor: &str) {
    let row = path(state, actor);
    let label = |id: &str| career(book, id).map_or(id, |row| &row.label).to_string();
    let mut lines = Vec::new();
    if !row.now.is_empty() {
        lines.push(format!("{}, {}", label(&row.now), terms(row.terms)));
    }
    for past in row.past.iter().rev() {
        let how = if past.dismissed { "dismissed" } else { "left" };
        let (name, served) = (label(&past.career), terms(past.terms));
        lines.push(format!("{name}, {served}, {how}"));
    }
    if !lines.is_empty() {
        out.insert("careers".into(), json!(lines));
    }
    let names: BTreeMap<&str, &str> = (book.advances.iter())
        .map(|row| (row.deed.id.as_str(), row.deed.label.as_str()))
        .collect();
    let taken = row.advances.iter();
    let taken: Vec<&str> = taken
        .filter_map(|id| names.get(id.as_str()).copied())
        .collect();
    if !taken.is_empty() {
        out.insert("advances".into(), json!(taken));
    }
    let studies = book.studies.iter().filter_map(|study| {
        let rows = counted(state, actor, study);
        if rows.iter().all(|(_, have)| *have == 0) {
            return None;
        }
        let rows = rows.iter();
        let rows = rows.map(|(level, have)| format!("{have} of {} {}", level.marks, level.label));
        let rows: Vec<String> = rows.collect();
        Some(format!("{}: {}", study.deed.label, rows.join(", ")))
    });
    let studies: Vec<String> = studies.collect();
    if !studies.is_empty() {
        out.insert("marks".into(), json!(studies));
    }
}
