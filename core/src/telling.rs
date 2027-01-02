//! What players add to the story, and who agrees to it.
//!
//! The author says what may be added to a kind of scene, who may speak, and who
//! has to agree. A player's words change nothing until they are agreed to. An
//! objection leaves them open, and their author can put them another way. What
//! stands can open and close later choices, here and anywhere a rule asks for
//! it. When somebody rewrites a thing, whatever was built on it is open again.
//! A scene can also be set before something already told. The order things
//! happened in and the order they were told in are both kept.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::journeys::state::{self, State, Table};
use crate::journeys::{Cost, Effect, Journeys, Need};

/// How long one addition may be, and how many a table keeps.
pub(crate) const WORDS: i64 = 400;
const KEPT: usize = 200;

/// Who has to agree before an addition stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Agrees {
    /// Every other player. Somebody playing alone agrees with themselves.
    #[default]
    Others,
    Next,
    Gm,
    /// It stands as soon as it is said.
    Nobody,
}

/// One thing that may be added.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Add {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Follows once it stands.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Scene {
    pub id: String,
    pub label: String,
    /// What the player is asked. Empty asks what happens.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asks: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Paid to speak. An objection does not give it back, and putting the same
    /// thing another way is free.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cost: Vec<Cost>,
    pub adds: Vec<Add>,
    pub agrees: Agrees,
    /// Once somebody has spoken, the right to speak goes round the table.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub round: bool,
    /// It may be set before something that has already been told.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub earlier: bool,
}

/// Something a player added. They are kept in the order they happened.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Told {
    /// Its place in the order they were told.
    pub id: i64,
    pub scene: String,
    pub add: String,
    pub words: String,
    pub by: String,
    /// Agreed to, so rules may count on it.
    pub stands: bool,
    /// What it said before, oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub was: Vec<String>,
}

pub(crate) fn scene<'a>(book: &'a Journeys, id: &str) -> Option<&'a Scene> {
    book.scenes.iter().find(|row| row.id == id)
}

pub(crate) fn told(state: &State) -> Vec<Told> {
    let rows = state.get("story").and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect()
}

fn keep(state: &mut State, rows: &[Told]) {
    state.insert("story".into(), json!(rows));
}

/// The name a rule uses for one kind of addition.
pub(crate) fn name(scene: &str, add: &str) -> String {
    format!("{scene}/{add}")
}

/// Everything the book lets a player add, by the name a rule uses.
pub(crate) fn names(book: &Journeys) -> BTreeSet<String> {
    let rows = book.scenes.iter();
    rows.flat_map(|scene| scene.adds.iter().map(|add| name(&scene.id, &add.id)))
        .collect()
}

/// Whether something of this kind has been agreed to.
pub(crate) fn stands(state: &State, said: &str) -> bool {
    told(state)
        .iter()
        .any(|row| row.stands && name(&row.scene, &row.add) == said)
}

/// What this character may add now.
pub(crate) fn open<'a>(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    scene: &'a Scene,
) -> Vec<&'a Add> {
    let meets = |need: &Need| state::met(book, table, actor, "", need);
    let adds = scene.adds.iter();
    adds.filter(|add| add.needs.iter().all(meets)).collect()
}

/// Whether this seat may speak now.
pub(crate) fn may_speak(book: &Journeys, table: &dyn Table, actor: &str, id: &str) -> bool {
    let Some(scene) = scene(book, id) else {
        return false;
    };
    let state = table.state();
    voice(state, scene).is_none_or(|seat| seat == actor)
        && told(state).len() < KEPT
        && !open(book, table, actor, scene).is_empty()
}

/// The seat whose turn to speak it is. Nobody has it until somebody has spoken.
/// Someone who has left the table does not hold it up.
pub(crate) fn voice<'a>(state: &'a State, scene: &Scene) -> Option<&'a str> {
    let seat = state.get("voice")?.get(&scene.id)?.as_str()?;
    (scene.round && state::party(state).iter().any(|row| row == seat)).then_some(seat)
}

pub(crate) fn hand_on(state: &mut State, scene: &Scene, actor: &str, order: &[String]) {
    if !scene.round {
        return;
    }
    let next = crate::seats::meant("next", order, actor, "", &Value::Null);
    let next = next.first().map_or(actor, String::as_str);
    let voice = state.entry("voice").or_insert_with(|| json!({}));
    if let Some(voice) = voice.as_object_mut() {
        voice.insert(scene.id.clone(), json!(next));
    }
}

/// What this character has said here and may put another way.
/// While what it was built on is open, it has to wait.
pub(crate) fn own(book: &Journeys, state: &State, actor: &str, id: &str) -> Vec<Told> {
    let Some(scene) = scene(book, id) else {
        return Vec::new();
    };
    let held = |row: &Told| {
        let add = scene.adds.iter().find(|add| add.id == row.add);
        add.is_some_and(|add| based_on(scene, add).all(|said| stands(state, said)))
    };
    let mut rows = told(state);
    rows.retain(|row| row.by == actor && row.scene == id && held(row));
    rows
}

/// What has to stand before this can be added.
fn based_on<'a>(scene: &'a Scene, add: &'a Add) -> impl Iterator<Item = &'a String> {
    let needs = scene.needs.iter().chain(&add.needs);
    needs.filter_map(|need| match need {
        Need::Said { said, not: false } => Some(said),
        _ => None,
    })
}

/// Add something, set before `before` or after everything. Returns its number.
pub(crate) fn add(state: &mut State, mut new: Told, before: Option<i64>) -> i64 {
    let mut rows = told(state);
    new.id = rows.iter().map(|row| row.id).max().unwrap_or(0) + 1;
    let id = new.id;
    let at = before.and_then(|id| rows.iter().position(|row| row.id == id));
    rows.insert(at.unwrap_or(rows.len()), new);
    keep(state, &rows);
    id
}

/// An addition was agreed to. Returns whether it stands for the first time.
/// New words for something that stood open up whatever was built on it.
pub(crate) fn settle(book: &Journeys, state: &mut State, id: i64, words: &str) -> bool {
    let mut rows = told(state);
    let Some(at) = rows.iter().position(|row| row.id == id) else {
        return false;
    };
    let before = rows[at].clone();
    if before.words != words {
        rows[at].was.push(before.words.clone());
        rows[at].words = words.into();
    }
    rows[at].stands = true;
    if before.stands && before.words != words {
        let built = built_on(book, &name(&before.scene, &before.add));
        for row in rows.iter_mut().filter(|row| row.id != id) {
            if built.contains(&name(&row.scene, &row.add)) {
                row.stands = false;
            }
        }
    }
    keep(state, &rows);
    // Agreed to once before, so what it gave is not given again.
    let given = state.entry("given").or_insert_with(|| json!([]));
    let Some(given) = given.as_array_mut() else {
        return false;
    };
    let fresh = !given.contains(&json!(id));
    if fresh {
        given.push(json!(id));
    }
    fresh
}

/// Every kind of addition that needs this one, directly or through another.
fn built_on(book: &Journeys, said: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::from([said.to_string()]);
    loop {
        let before = found.len();
        for scene in &book.scenes {
            for add in &scene.adds {
                if based_on(scene, add).any(|said| found.contains(said)) {
                    found.insert(name(&scene.id, &add.id));
                }
            }
        }
        if found.len() == before {
            break;
        }
    }
    found.remove(said);
    found
}

/// The steps a scene becomes. `again` puts something already said another way.
pub(crate) fn steps(
    scene: &Scene,
    again: bool,
    effects: &mut dyn FnMut(&[Effect]) -> Vec<Value>,
) -> Vec<Value> {
    let part = |name: &str| json!({"op": "journey", "do": "tell", "part": name, "scene": scene.id});
    let mut out = match again {
        true => vec![part("which")],
        false => vec![part("add")],
    };
    out.push(part("words"));
    if scene.earlier && !again {
        out.push(part("when"));
    }
    if scene.agrees != Agrees::Nobody {
        out.push(part("agree"));
    }
    out.push(part("settle"));
    for add in &scene.adds {
        let gives = effects(&add.gives);
        if !gives.is_empty() {
            let same = json!({"calc": "eq", "of": [{"ref": "add"}, {"lit": add.id}]});
            out.push(json!({"op": "branch", "when": same, "else": [],
                "then": [{"op": "branch", "when": {"ref": "fresh"}, "then": gives, "else": []}]}));
        }
    }
    out
}

/// What is wrong with the form of a scene: where, what and how to mend it.
pub(crate) fn faults(scene: &Scene) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    if scene.adds.is_empty() {
        out.push((
            "adds".into(),
            "There is nothing a player may add here.",
            "Say what they may add.",
        ));
    }
    let (mut ids, mut labels) = (BTreeSet::new(), BTreeSet::new());
    for (index, add) in scene.adds.iter().enumerate() {
        let (id, label) = (add.id.trim(), add.label.trim());
        let fresh = !id.is_empty() && !id.contains('/') && ids.insert(id);
        if label.is_empty() || !fresh || !labels.insert(label) {
            out.push((
                format!("adds.{index}"),
                "Players could not tell these apart.",
                "Give each one a name of its own.",
            ));
        }
    }
    out
}

/// The name of an addition, as a requirement on it reads.
pub(crate) fn label(doc: &Value, said: &str) -> String {
    let (scene, add) = said.split_once('/').unwrap_or((said, ""));
    let find = |rows: &Value, id: &str| {
        let rows = rows.as_array().into_iter().flatten();
        rows.clone().find(|row| row["id"] == id).cloned()
    };
    find(&doc["journeys"]["scenes"], scene)
        .and_then(|row| find(&row["adds"], add))
        .and_then(|row| row["label"].as_str().map(str::to_string))
        .unwrap_or_else(|| add.to_string())
}

/// The story as the whole table reads it, in the order it happened.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State) {
    let name = |seat: &str| {
        let name = state::cast(state, seat)["name"].as_str();
        name.unwrap_or(seat).to_string()
    };
    let row = |row: Told| {
        let add = scene(book, &row.scene)?.adds.iter();
        let label = add.clone().find(|add| add.id == row.add)?.label.clone();
        Some(
            json!({"id": row.id, "label": label, "words": row.words, "by": name(&row.by),
            "stands": row.stands}),
        )
    };
    let rows: Vec<Value> = told(state).into_iter().filter_map(row).collect();
    if !rows.is_empty() {
        out.insert("story".into(), json!(rows));
    }
    let voices = book.scenes.iter().filter_map(|scene| {
        let seat = voice(state, scene)?;
        Some(json!({"scene": scene.label, "seat": name(seat)}))
    });
    let voices: Vec<Value> = voices.collect();
    if !voices.is_empty() {
        out.insert("voices".into(), json!(voices));
    }
}

/// Whether this book ever asks other players to agree.
pub(crate) fn asks_a_seat(document: &Value) -> bool {
    let rows = document["journeys"]["scenes"].as_array();
    rows.into_iter().flatten().any(|row| {
        let agrees = row["agrees"].as_str().unwrap_or("others");
        matches!(agrees, "others" | "next")
    })
}
