//! What characters hold over one another, and what it can be used for.
//!
//! A bond runs one way: somebody holds it, and it is about somebody else, who
//! may be another player's character, a person in the story or a faction. Each
//! is kept on its own, so what Ada holds over Ben says nothing of what Ben
//! holds over Ada. It can be made with the other's agreement, spent, let run
//! out or broken, and one that is over stays in the record without being worth
//! anything. Who may read a bond is apart from who may use it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::body::{self, Life};
use crate::journeys::state::{self, State};
use crate::journeys::{Deed, Journeys, Need, Pick, Who};

/// How long the words written about a bond may be.
pub(crate) const WORDS: i64 = 400;
/// Marks words, and a question that holds them, as for these seats alone.
pub(crate) const BETWEEN: &str = "between";

fn is_zero(n: &i64) -> bool {
    *n == 0
}
fn is_false(value: &bool) -> bool {
    !*value
}

/// Whom a bond can be about.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum With {
    #[default]
    Players,
    People,
    Factions,
}

/// Who can read a bond at the table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seen {
    #[default]
    Everyone,
    /// The one who holds it and the one it is about.
    Both,
    Holder,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bond {
    pub id: String,
    pub label: String,
    pub with: With,
    /// How strong it is before anything has happened. Zero is no bond yet.
    #[serde(skip_serializing_if = "is_zero")]
    pub starts: i64,
    /// The strongest it can be. Zero is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub most: i64,
    /// Turns it lasts once made. Zero is until it is broken or used up.
    #[serde(skip_serializing_if = "is_zero")]
    pub lasts: i64,
    pub seen: Seen,
    /// Goes on with whoever follows when the one it is about dies.
    #[serde(skip_serializing_if = "is_false")]
    pub passes: bool,
    /// How a player makes one. Without this only rules do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<Deed>,
    /// The other has to agree before it is made.
    #[serde(skip_serializing_if = "is_false")]
    pub agreed: bool,
    /// What whoever makes it is asked to write. Empty asks nothing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asks: String,
}

/// Something a bond lets its holder do to the one it is about.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Claim {
    #[serde(flatten)]
    pub deed: Deed,
    pub bond: String,
    /// How much of it is used up. It is gone as soon as it is asked for.
    #[serde(skip_serializing_if = "is_zero")]
    pub spends: i64,
    /// The bond is over afterwards.
    #[serde(skip_serializing_if = "is_false")]
    pub ends: bool,
    /// Only where both stand in the same place.
    #[serde(skip_serializing_if = "is_false")]
    pub here: bool,
    /// Only with whoever the holder's bond is strongest with.
    #[serde(skip_serializing_if = "is_false")]
    pub strongest: bool,
    /// The bond's strength is added to the check.
    #[serde(skip_serializing_if = "is_false")]
    pub adds: bool,
    /// What the holder is asked to write. Empty asks nothing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub asks: String,
    /// What the other can answer. A person in the story or a faction is
    /// answered for by the GM.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<Pick>,
    /// If the bond is broken while the answer is waited for, nothing follows.
    #[serde(skip_serializing_if = "is_false")]
    pub falls: bool,
}

/// A roll against everything the party holds of one bond. Each character has
/// as many numbers of the die as their own bonds are worth, one after another,
/// so the roll also says whose is called in.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Due {
    #[serde(flatten)]
    pub deed: Deed,
    pub bond: String,
    pub sides: i64,
}

/// People of the story who stand together.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Faction {
    pub id: String,
    pub label: String,
}

/// One bond somebody holds.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Tie {
    pub bond: String,
    pub by: String,
    pub to: String,
    pub amount: i64,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub words: String,
    /// Turns left. Zero counts nothing down.
    #[serde(skip_serializing_if = "is_zero")]
    pub left: i64,
    /// It is over, and stays only as something that was.
    #[serde(skip_serializing_if = "is_false")]
    pub over: bool,
    /// It was over before its holder ever met the other, so no seat is shown it.
    #[serde(skip_serializing_if = "is_false")]
    pub unmet: bool,
}

pub(crate) fn bond<'a>(book: &'a Journeys, id: &str) -> Option<&'a Bond> {
    book.bonds.iter().find(|row| row.id == id)
}

pub(crate) fn claim<'a>(book: &'a Journeys, id: &str) -> Option<&'a Claim> {
    book.claims.iter().find(|row| row.deed.id == id)
}

pub(crate) fn ties(state: &State) -> Vec<Tie> {
    let rows = state.get("bonds").and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter_map(|row| serde_json::from_value(row.clone()).ok())
        .collect()
}

fn keep(state: &mut State, rows: &[Tie]) {
    state.insert("bonds".into(), json!(rows));
}

fn kept(state: &State, bond: &str, by: &str, to: &str) -> Option<Tie> {
    let mut rows = ties(state).into_iter();
    rows.find(|row| row.bond == bond && row.by == by && row.to == to)
}

fn kind<'a>(state: &'a State, who: &str) -> &'a str {
    state::cast(state, who)["kind"].as_str().unwrap_or("")
}

/// Whether this can be one end of such a bond now. Somebody who has left the
/// table, or is dead, can not be, and what was held stays as it was.
fn stands_for(book: &Journeys, state: &State, with: With, who: &str) -> bool {
    match with {
        With::Players => {
            state::party(state).iter().any(|one| one == who) && body::life(state, who) != Life::Dead
        }
        With::People => {
            let row = state::cast(state, who);
            kind(state, who) == "npc" && row["alive"] != false && row["hidden"] != true
        }
        With::Factions => book.factions.iter().any(|row| row.id == who),
    }
}

/// How strong a bond is. One nobody has touched is as strong as it starts.
pub(crate) fn strength(book: &Journeys, state: &State, id: &str, by: &str, to: &str) -> i64 {
    let Some(row) = bond(book, id) else { return 0 };
    match kept(state, id, by, to) {
        Some(tie) if tie.over => 0,
        Some(tie) => tie.amount,
        None if by != to && state::party(state).iter().any(|one| one == by) => row.starts,
        None => 0,
    }
}

/// Everyone a character could have this bond with, each with its strength.
fn others(book: &Journeys, state: &State, row: &Bond, by: &str) -> Vec<(String, i64)> {
    let mut ids: Vec<String> = match row.with {
        With::Players => state::party(state),
        With::People => {
            let here = state::place_of(book, state, by);
            let cast = state.get("cast").and_then(Value::as_object);
            let mut ids: Vec<String> = (cast.into_iter().flatten())
                .map(|(id, _)| id.clone())
                .filter(|id| state::place_of(book, state, id) == here)
                .collect();
            let held = ties(state).into_iter();
            ids.extend(
                held.filter(|tie| tie.bond == row.id && tie.by == by)
                    .map(|tie| tie.to),
            );
            ids.sort();
            ids.dedup();
            ids
        }
        With::Factions => book.factions.iter().map(|row| row.id.clone()).collect(),
    };
    ids.retain(|id| id != by && stands_for(book, state, row.with, id));
    ids.into_iter()
        .map(|id| {
            let worth = strength(book, state, &row.id, by, &id);
            (id, worth)
        })
        .collect()
}

/// Everyone this can be asked of by this character now. Somebody elsewhere is
/// named only once something has happened between them, so that the choice does
/// not tell a player of people they have not met.
pub(crate) fn claimed(book: &Journeys, state: &State, by: &str, id: &str) -> Vec<String> {
    let Some(claim) = claim(book, id) else {
        return Vec::new();
    };
    let Some(row) = bond(book, &claim.bond) else {
        return Vec::new();
    };
    let mut rows = others(book, state, row, by);
    rows.retain(|(_, worth)| *worth >= claim.spends.max(1));
    if claim.here && row.with != With::Factions {
        let here = state::place_of(book, state, by);
        rows.retain(|(id, _)| state::place_of(book, state, id) == here);
    }
    if claim.strongest {
        let top = rows.iter().map(|(_, worth)| *worth).max();
        rows.retain(|(_, worth)| Some(*worth) == top);
    }
    rows.into_iter().map(|(id, _)| id).collect()
}

/// Everyone this character has no such bond with yet.
pub(crate) fn unbound(book: &Journeys, state: &State, by: &str, id: &str) -> Vec<String> {
    let rows = bond(book, id).map(|row| others(book, state, row, by));
    let rows = rows.into_iter().flatten();
    rows.filter(|(_, worth)| *worth == 0)
        .map(|(id, _)| id)
        .collect()
}

/// What one character holds of a bond, over everyone it is about.
fn holds(book: &Journeys, state: &State, by: &str, id: &str) -> i64 {
    let rows = bond(book, id).map(|row| others(book, state, row, by));
    rows.into_iter().flatten().map(|(_, worth)| worth).sum()
}

/// Whose numbers are which, in the order of the table: who, first and last.
pub(crate) fn ranges(book: &Journeys, state: &State, id: &str) -> Vec<(String, i64, i64)> {
    let mut next = 1;
    let mut out = Vec::new();
    for one in state::party(state) {
        let worth = holds(book, state, &one, id);
        if worth > 0 {
            out.push((one, next, next + worth - 1));
            next += worth;
        }
    }
    out
}

/// What a rule asks of a bond. Without somebody named it is about the target,
/// or about anyone when there is none.
pub(crate) fn amount(
    book: &Journeys,
    state: &State,
    id: &str,
    actor: &str,
    target: &str,
    about: &str,
    who: Who,
) -> i64 {
    let one = |by: &str, to: &str| match to {
        "" => {
            let rows = bond(book, id).map(|row| others(book, state, row, by));
            let rows = rows.into_iter().flatten();
            rows.map(|(_, worth)| worth).max().unwrap_or(0)
        }
        to => strength(book, state, id, by, to),
    };
    match who {
        Who::Actor if about.is_empty() => one(actor, target),
        Who::Actor => one(actor, about),
        Who::Target if about.is_empty() => one(target, actor),
        Who::Target => one(target, about),
        Who::Party => {
            let party = state::party(state);
            party
                .iter()
                .map(|by| match about {
                    "" => holds(book, state, by, id),
                    to => strength(book, state, id, by, to),
                })
                .sum()
        }
    }
}

/// Make a bond stronger or weaker. One that was over begins again.
pub(crate) fn change(
    book: &Journeys,
    state: &mut State,
    id: &str,
    (by, to): (&str, &str),
    change: i64,
) {
    let Some(row) = bond(book, id) else { return };
    if by == to || by.is_empty() || to.is_empty() {
        return;
    }
    let was = strength(book, state, id, by, to);
    let most = if row.most > 0 { row.most } else { i64::MAX };
    let amount = was.saturating_add(change).clamp(0, most);
    let mut rows = ties(state);
    let at = rows
        .iter()
        .position(|row| row.bond == id && row.by == by && row.to == to);
    let at = at.unwrap_or_else(|| {
        rows.push(Tie {
            bond: id.into(),
            by: by.into(),
            to: to.into(),
            left: row.lasts,
            ..Tie::default()
        });
        rows.len() - 1
    });
    let tie = &mut rows[at];
    // One that is over stays over until there is something to it again.
    if tie.over && amount == 0 {
        return;
    }
    if tie.over || (was == 0 && amount > 0) {
        tie.left = row.lasts;
        if tie.over {
            tie.words.clear();
        }
    }
    tie.amount = amount;
    tie.over = false;
    tie.unmet = false;
    keep(state, &rows);
}

/// Put words on a bond.
pub(crate) fn write(state: &mut State, id: &str, by: &str, to: &str, words: &str) {
    let mut rows = ties(state);
    for row in &mut rows {
        if row.bond == id && row.by == by && row.to == to {
            row.words = words.into();
        }
    }
    keep(state, &rows);
}

/// A bond is over. It stays in the record. Returns whether there was one.
pub(crate) fn end(book: &Journeys, state: &mut State, id: &str, by: &str, to: &str) -> bool {
    if kept(state, id, by, to).is_none() {
        if strength(book, state, id, by, to) == 0 {
            return false;
        }
        change(book, state, id, (by, to), 0);
    }
    let mut rows = ties(state);
    let mut ended = false;
    for row in &mut rows {
        if row.bond == id && row.by == by && row.to == to && !row.over {
            row.over = true;
            ended = true;
        }
    }
    keep(state, &rows);
    ended
}

pub(crate) fn is_over(state: &State, id: &str, by: &str, to: &str) -> bool {
    kept(state, id, by, to).is_some_and(|row| row.over)
}

/// A turn ended. Returns the bonds that ran out with it.
pub(crate) fn ebb(state: &mut State) -> Vec<Tie> {
    let mut rows = ties(state);
    let mut out = Vec::new();
    for row in rows.iter_mut().filter(|row| !row.over && row.left > 0) {
        row.left -= 1;
        if row.left == 0 {
            row.over = true;
            out.push(row.clone());
        }
    }
    if !rows.is_empty() {
        keep(state, &rows);
    }
    out
}

/// Somebody new goes on in a dead character's seat. What the dead one held is
/// over unless it is handed on, and so is what others held about them unless it
/// passes.
pub(crate) fn succeed(
    book: &Journeys,
    state: &mut State,
    actor: &str,
    kept: &dyn Fn(&str) -> bool,
) {
    for row in &book.bonds {
        let about = || ties(state).into_iter().filter(|tie| tie.bond == row.id);
        let mut gone: Vec<(String, String)> = Vec::new();
        if !kept(&row.id) {
            let held = others(book, state, row, actor).into_iter();
            gone.extend(held.map(|(to, _)| (actor.to_string(), to)));
            gone.extend(
                about()
                    .filter(|tie| tie.by == actor)
                    .map(|tie| (tie.by, tie.to)),
            );
        }
        if !row.passes {
            let party = state::party(state).into_iter();
            if row.with == With::Players {
                gone.extend(party.map(|by| (by, actor.to_string())));
            }
            gone.extend(
                about()
                    .filter(|tie| tie.to == actor)
                    .map(|tie| (tie.by, tie.to)),
            );
        }
        for (by, to) in gone {
            end(book, state, &row.id, &by, &to);
        }
        if !kept(&row.id) {
            unmet(book, state, row, actor);
        }
    }
}

/// End what a character would hold over those who are elsewhere, hidden or dead
/// now, so that none of it begins when they are met.
fn unmet(book: &Journeys, state: &mut State, row: &Bond, actor: &str) {
    let near = others(book, state, row, actor);
    let cast = state.get("cast").and_then(Value::as_object);
    let everyone: Vec<String> = match row.with {
        With::Players => state::party(state),
        With::People => (cast.into_iter().flatten())
            .filter(|(_, one)| one["kind"] == "npc")
            .map(|(id, _)| id.clone())
            .collect(),
        With::Factions => Vec::new(),
    };
    for to in everyone {
        let met =
            near.iter().any(|(id, _)| *id == to) || kept(state, &row.id, actor, &to).is_some();
        if met || !end(book, state, &row.id, actor, &to) {
            continue;
        }
        let mut rows = ties(state);
        for tie in &mut rows {
            tie.unmet |= tie.bond == row.id && tie.by == actor && tie.to == to;
        }
        keep(state, &rows);
    }
}

/// What somebody is called, whether they are a character or a faction.
pub(crate) fn called(book: &Journeys, state: &State, who: &str) -> String {
    match book.factions.iter().find(|row| row.id == who) {
        Some(row) => row.label.clone(),
        None => body::called(state, who),
    }
}

/// Names to choose between. Two people of one name are told apart by number.
pub(crate) fn options(book: &Journeys, state: &State, ids: &[String]) -> Vec<(String, String)> {
    let names: Vec<String> = ids.iter().map(|id| called(book, state, id)).collect();
    let many = |name: &String| names.iter().filter(|one| *one == name).count() > 1;
    let nth = |at: usize| names[..=at].iter().filter(|one| **one == names[at]).count();
    (ids.iter().zip(&names).enumerate())
        .map(|(at, (id, name))| {
            let label = match many(name) {
                true => format!("{name} ({})", nth(at)),
                false => name.clone(),
            };
            (id.clone(), label)
        })
        .collect()
}

pub(crate) fn part(name: &str, id: &str) -> Value {
    json!({"op": "journey", "do": "bond", "part": name, "id": id})
}

/// What is wrong with the form of these rules: where, what and how to mend it.
pub(crate) fn faults(book: &Journeys) -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    for (list, rows) in [
        (
            "bonds",
            (book.bonds.iter().map(|row| (&row.id, &row.label))).collect::<Vec<_>>(),
        ),
        (
            "factions",
            (book.factions.iter().map(|row| (&row.id, &row.label))).collect(),
        ),
    ] {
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
    }
    for (index, row) in book.bonds.iter().enumerate() {
        let at = |field: &str| format!("bonds.{index}.{field}");
        if row.starts < 0 || row.most < 0 || row.lasts < 0 {
            out.push((
                format!("bonds.{index}"),
                "A bond cannot be worth less than nothing, or last less than a turn.",
                "Use 0 or more.",
            ));
        }
        if row.most > 0 && row.starts > row.most {
            out.push((
                at("starts"),
                "It starts stronger than it can be.",
                "Start lower, or raise the most.",
            ));
        }
        if row.lasts > 0 && row.starts > 0 {
            out.push((
                at("lasts"),
                "It is there from the start, so nothing begins the count.",
                "Start it at 0 and let a rule make it, or let it last.",
            ));
        }
        if row.with == With::Factions && book.factions.is_empty() {
            out.push((
                at("with"),
                "There are no factions to have this with.",
                "Name one under Factions.",
            ));
        }
        if row.made.is_none() && (row.agreed || !row.asks.trim().is_empty()) {
            out.push((
                at("made"),
                "No player makes this, so nobody is asked.",
                "Say how a player makes it, or remove the question.",
            ));
        }
    }
    for (index, row) in book.claims.iter().enumerate() {
        let at = |field: &str| format!("claims.{index}.{field}");
        if row.spends < 0 {
            out.push((
                at("spends"),
                "This would make the bond stronger by using it.",
                "Use 0 or more here, and change the bond in what follows.",
            ));
        }
        if let Some(most) = bond(book, &row.bond).map(|row| row.most) {
            if most > 0 && row.spends > most {
                out.push((
                    at("spends"),
                    "No bond is ever worth this much.",
                    "Spend less, or raise the most the bond can be.",
                ));
            }
        }
        let mut seen = BTreeSet::new();
        let named = |pick: &Pick| !pick.id.is_empty() && !pick.label.trim().is_empty();
        if row.answers.len() == 1
            || !(row.answers.iter()).all(|pick| named(pick) && seen.insert(&pick.id))
        {
            out.push((
                at("answers"),
                "The other could not choose between these answers.",
                "Write two or more, each with a name of its own.",
            ));
        }
        if row.falls && row.answers.is_empty() {
            out.push((
                at("falls"),
                "Nothing is waited for here, so the bond cannot break meanwhile.",
                "Add answers, or turn this off.",
            ));
        }
        if row.adds && row.deed.check.is_none() {
            out.push((
                at("adds"),
                "There is no roll for the bond to add to.",
                "Add a check, or turn this off.",
            ));
        }
    }
    for (index, row) in book.dues.iter().enumerate() {
        if !(2..=1000).contains(&row.sides) {
            out.push((
                format!("dues.{index}.sides"),
                "Roll a die with 2 to 1000 sides.",
                "Change the die.",
            ));
        }
    }
    out
}

/// What a requirement on a bond reads as.
pub(crate) fn describe(doc: &Value, need: &Need) -> String {
    let Need::Bond {
        bond,
        at_least,
        about,
        who,
        not,
    } = need
    else {
        return String::new();
    };
    let name = crate::journeys::label(doc, "bonds", bond);
    let with = match about.as_str() {
        "" => String::new(),
        id => format!(" with {}", about_label(doc, id)),
    };
    let whose = match who {
        Who::Actor => "Needs",
        Who::Target => "The target needs",
        Who::Party => "The party needs",
    };
    match not {
        true => format!("{whose} less than {at_least} {name}{with}"),
        false => format!("{whose} {at_least} {name}{with}"),
    }
}

pub(crate) fn about_label(doc: &Value, id: &str) -> String {
    match crate::journeys::label(doc, "factions", id) {
        name if name == id => crate::journeys::label(doc, "people", id),
        name => name,
    }
}

fn shows(row: &Bond, tie: (&str, &str), seat: &str) -> bool {
    match row.seen {
        Seen::Everyone => true,
        Seen::Both => tie.0 == seat || tie.1 == seat,
        Seen::Holder => tie.0 == seat,
    }
}

/// Who may read what is written about a bond as it is made or called in, where
/// not everybody may. Nobody is told what only its holder can read.
pub(crate) fn readers(row: &Bond, actor: &str, to: &str) -> Option<Vec<String>> {
    match row.seen {
        Seen::Everyone => None,
        Seen::Both => Some(vec![actor.into(), to.into()]),
        Seen::Holder => Some(vec![actor.into()]),
    }
}

fn kept_from(node: &Value, seat: &str) -> bool {
    let readers = node[BETWEEN].as_array();
    readers.is_some_and(|rows| !rows.iter().any(|one| one == seat))
}

/// Take the words of a bond out of a question and out of the action that asks
/// it, for a seat that may not read them.
fn hide_words(map: &mut Map<String, Value>, seat: &str) {
    for key in ["pause", "waiting"] {
        if let Some(pause) = map.get_mut(key).filter(|pause| kept_from(pause, seat)) {
            pause["prompt"] = pause["without_words"].clone();
        }
    }
    let meta = map.get_mut("locals_meta").and_then(Value::as_object_mut);
    if let Some(meta) = meta.filter(|meta| meta.get("words").is_some_and(|w| kept_from(w, seat))) {
        meta.remove("words");
        map.remove("mem");
        if let Some(locals) = map.get_mut("locals").and_then(Value::as_object_mut) {
            locals.remove("words");
        }
    }
}

/// Leave out of a player's campaign what the table would not show them: bonds
/// they cannot read and the words of them, and what other characters learned,
/// made ready, gather or worked out.
pub(crate) fn hide(view: &mut Value, campaign: &Value, seat: &str) {
    let found = [&campaign["document"], &campaign["session"]["document"]];
    let mut found = found.into_iter();
    let Some(document) = found.find(|document| document["journeys"].is_object()) else {
        return;
    };
    // A book that cannot be read names no bond, so nobody reads one.
    let book = Journeys::shared(document).ok().flatten();
    hide_in(view, book.as_deref(), seat);
}

fn hide_in(value: &mut Value, book: Option<&Journeys>, seat: &str) {
    match value {
        Value::Object(map) => {
            hide_words(map, seat);
            for (key, child) in map {
                if key == "journey" && child.is_object() {
                    own_only(child, book, seat);
                }
                hide_in(child, book, seat);
            }
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide_in(row, book, seat)),
        _ => {}
    }
}

fn own_only(state: &mut Value, book: Option<&Journeys>, seat: &str) {
    if let Some(rows) = state.get_mut("bonds").and_then(Value::as_array_mut) {
        rows.retain(|tie| {
            let text = |key: &str| tie[key].as_str().unwrap_or("");
            let row = book.and_then(|book| bond(book, text("bond")));
            row.is_some_and(|row| shows(row, (text("by"), text("to")), seat))
                && tie["unmet"] != true
        });
    }
    // A power being gathered is known to whoever gathers it, as on their panel.
    if let Some(rows) = state.get_mut("held").and_then(Value::as_array_mut) {
        rows.retain(|row| {
            let waits = row["waits"].as_i64().unwrap_or(0) > 0;
            row["by"] == seat || (row["on"] == seat && !waits)
        });
    }
    let mut keep = |at: &str| {
        if let Some(Value::Object(held)) = state.pointer_mut(at) {
            held.retain(|who, _| who == seat);
        }
    };
    for at in [
        "careers",
        "marks",
        "powers/known",
        "powers/ready",
        "powers/rests",
        "powers/designs",
    ] {
        keep(&format!("/{at}"));
    }
}

/// Every bond there is or could be now, for the GM to change by hand.
pub(crate) fn listed(book: &Value, state: &Value) -> Vec<Value> {
    let (Ok(Some(book)), Some(state)) = (Journeys::shared(book), state.as_object()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for row in &book.bonds {
        for by in state::party(state) {
            for (to, amount) in others(&book, state, row, &by) {
                let name = |who: &str| called(&book, state, who);
                out.push(
                    json!({"id": format!("{}/{by}/{to}", row.id), "bond": row.id,
                    "name": format!("{}: {}, with {}", row.label, name(&by), name(&to)),
                    "by": by, "to": to, "amount": amount}),
                );
            }
        }
    }
    out
}

/// The GM changes a bond or ends it. This works while somebody is thinking
/// about an answer too, and what becomes of their answer is the author's to say.
pub(crate) fn by_hand(
    campaign: &mut Value,
    book: &Value,
    state: &Value,
    command: &Value,
) -> Result<(), String> {
    let text = |key: &str| command[key].as_str().unwrap_or("");
    let (id, by, to) = (text("bond"), text("target"), text("about"));
    let book = Journeys::shared(book)?.ok_or("This book has no such bond.")?;
    let row = bond(&book, id).ok_or("This book has no such bond.")?;
    let mut state = state.as_object().cloned().unwrap_or_default();
    let seated = state::party(&state).iter().any(|one| one == by);
    if !seated || by == to || !stands_for(&book, &state, row.with, to) {
        return Err("They cannot have that bond.".into());
    }
    if command["end"] == true {
        if !end(&book, &mut state, id, by, to) {
            return Err("There is no such bond between them.".into());
        }
    } else {
        let amount = command["amount"].as_i64().filter(|n| *n != 0);
        let amount = amount.ok_or("Name how much it changes by.")?;
        change(&book, &mut state, id, (by, to), amount);
    }
    let rows = state.get("bonds").cloned().unwrap_or(json!([]));
    if !campaign["session"].is_object() {
        campaign["session"] = json!({});
    }
    campaign["session"]["journey"]["bonds"] = rows.clone();
    if campaign["pending"]["session"].is_object() {
        campaign["pending"]["session"]["journey"]["bonds"] = rows;
    }
    Ok(())
}

/// Add the bonds that hold from the start and that nothing has changed yet.
fn untouched(row: &Bond, book: &Journeys, state: &State, rows: &mut Vec<Tie>) {
    for by in state::party(state) {
        for (to, amount) in others(book, state, row, &by) {
            let is = |tie: &Tie| tie.bond == row.id && tie.by == by && tie.to == to;
            if !rows.iter().any(is) {
                rows.push(Tie {
                    bond: row.id.clone(),
                    by: by.clone(),
                    to,
                    amount,
                    ..Tie::default()
                });
            }
        }
    }
}

/// The bonds a seat may read, with those that are over last.
pub(crate) fn add_shown(out: &mut Map<String, Value>, book: &Journeys, state: &State, seat: &str) {
    let name = |id: &str| called(book, state, id);
    let (mut now, mut past) = (Vec::new(), Vec::new());
    for row in &book.bonds {
        let held = ties(state).into_iter().filter(|tie| tie.bond == row.id);
        let mut rows: Vec<Tie> = held.collect();
        untouched(row, book, state, &mut rows);
        for tie in rows {
            if tie.unmet || !shows(row, (&tie.by, &tie.to), seat) || (!tie.over && tie.amount == 0)
            {
                continue;
            }
            let mut line = json!({"label": row.label, "by": name(&tie.by), "about": name(&tie.to),
                "amount": tie.amount, "words": tie.words});
            if tie.left > 0 && !tie.over {
                line["left"] = json!(tie.left);
            }
            if tie.over {
                line["over"] = json!(true);
                past.push(line);
            } else {
                now.push(line);
            }
        }
    }
    now.extend(past);
    if !now.is_empty() {
        out.insert("bonds".into(), json!(now));
    }
    let open = |due: &&Due| bond(book, &due.bond).is_some_and(|row| row.seen == Seen::Everyone);
    let dues = book.dues.iter().filter(open).filter_map(|due| {
        let rows = ranges(book, state, &due.bond);
        let rows = rows.iter().map(
            |(who, from, to)| json!({"who": body::called(state, who), "from": from, "to": to}),
        );
        let rows: Vec<Value> = rows.collect();
        (!rows.is_empty())
            .then(|| json!({"label": due.deed.label, "sides": due.sides, "parts": rows}))
    });
    let dues: Vec<Value> = dues.collect();
    if !dues.is_empty() {
        out.insert("dues".into(), json!(dues));
    }
}

/// What a person in the story knows of the bonds they are one end of, as the
/// knowledge graph keeps it. One only its holder can read is not known to the
/// other.
pub(crate) fn known_to(campaign: &Value, person: &str) -> Vec<String> {
    let Some(state) = campaign["session"]["journey"].as_object() else {
        return Vec::new();
    };
    let documents = [&campaign["document"], &campaign["session"]["document"]];
    let section = documents.into_iter().find(|doc| !doc["journeys"].is_null());
    let Some(doc) = section else {
        return Vec::new();
    };
    let mut held = ties(state);
    if let Ok(Some(book)) = Journeys::shared(doc) {
        for row in &book.bonds {
            untouched(row, &book, state, &mut held);
        }
    }
    held.retain(|tie| tie.by == person || tie.to == person);
    held.retain(|tie| !tie.unmet && (tie.over || tie.amount > 0));
    let doc = &doc["journeys"];
    let cast = ["party", "npcs"].map(|list| campaign["scenario"][list].as_array());
    let cast: Vec<&Value> = cast.into_iter().flatten().flatten().collect();
    let name = |id: &str| {
        let row = cast.iter().find(|row| row["id"] == id);
        let own = body::called(state, id);
        match row.and_then(|row| row["name"].as_str()) {
            Some(name) if own == id => name.to_string(),
            _ => own,
        }
    };
    let line = |tie: &Tie| {
        let rows = doc["bonds"].as_array().into_iter().flatten();
        let row = rows.clone().find(|row| row["id"] == tie.bond)?;
        let row: Bond = serde_json::from_value(row.clone()).ok()?;
        if !shows(&row, (&tie.by, &tie.to), person) {
            return None;
        }
        let worth = match tie.over {
            true => "which is over".to_string(),
            false => format!("worth {}", tie.amount),
        };
        let words = match tie.words.as_str() {
            "" => String::new(),
            words => format!(". {} said of it: \u{201c}{words}\u{201d}", name(&tie.by)),
        };
        let (by, to) = (name(&tie.by), name(&tie.to));
        Some(format!(
            "{}: {by} has this with {to}, {worth}{words}",
            row.label
        ))
    };
    held.iter().filter_map(line).collect()
}

/// Whether an action is done to somebody its own steps found.
pub(crate) fn names_its_own(row: &Value) -> bool {
    let kind = row.pointer("/journey/kind").and_then(Value::as_str);
    let asks = matches!(kind, Some("power" | "craft")) && row["target"] != "other_actor";
    asks || matches!(kind, Some("bind" | "claim" | "due"))
}

/// Whether this book ever puts a bond to another player.
pub(crate) fn asks_a_seat(document: &Value) -> bool {
    let rows = |list: &str| document["journeys"][list].as_array().cloned();
    let agreed = rows("bonds").into_iter().flatten();
    let answered = rows("claims").into_iter().flatten();
    agreed.into_iter().any(|row| row["agreed"] == true)
        || (answered.into_iter())
            .any(|row| row["answers"].as_array().is_some_and(|r| !r.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_knows_the_bonds_they_are_in_and_no_secret_one() {
        let campaign = json!({
            "document": {"journeys": {"bonds": [
                {"id": "debt", "label": "A debt", "with": "people"},
                {"id": "grudge", "label": "A grudge", "with": "people", "seen": "holder"}]}},
            "scenario": {"party": [{"id": "ada", "name": "Ada"}],
                "npcs": [{"id": "keeper", "name": "The keeper"}]},
            "session": {"journey": {"bonds": [
                {"bond": "debt", "by": "ada", "to": "keeper", "amount": 2, "words": "For the boat"},
                {"bond": "grudge", "by": "ada", "to": "keeper", "amount": 1},
                {"bond": "debt", "by": "ada", "to": "clerk", "amount": 1}]}}
        });
        assert_eq!(
            known_to(&campaign, "keeper"),
            ["A debt: Ada has this with The keeper, worth 2. Ada said of it: \u{201c}For the boat\u{201d}"]
        );
        assert!(known_to(&campaign, "nobody").is_empty());
    }

    #[test]
    fn a_players_campaign_holds_only_the_bonds_they_may_read() {
        let bond = |id: &str, seen: &str| json!({"id": id, "label": id, "seen": seen});
        let tie = |id: &str| json!({"bond": id, "by": "ada", "to": "bo", "amount": 1, "words": id});
        let book = json!({"bonds": [bond("open", "everyone"), bond("pact", "both"), bond("grudge", "holder")]});
        let campaign = json!({"session": {"document": {"journeys": book}, "journey": {
            "bonds": [tie("open"), tie("pact"), tie("grudge"), tie("gone")],
            "powers": {"known": {"ada": ["light"], "bo": ["dark"]}}}}});
        let read = |seat: &str, role: &str| {
            let sent = crate::session_host::project_campaign(&campaign, seat, role);
            let state = &sent["session"]["journey"];
            let words = state["bonds"].as_array().unwrap().iter();
            let words: Vec<String> = words
                .map(|row| row["words"].as_str().unwrap().into())
                .collect();
            (words.join(" "), state["powers"]["known"].clone())
        };
        assert_eq!(
            read("ada", "player"),
            ("open pact grudge".into(), json!({"ada": ["light"]}))
        );
        assert_eq!(
            read("bo", "player"),
            ("open pact".into(), json!({"bo": ["dark"]}))
        );
        assert_eq!(read("cy", "player"), ("open".into(), json!({})));
        assert_eq!(read("", "gm").0, "open pact grudge gone");
        // The answer to a command carries the same state.
        let sent = crate::session_host::visible_result(&campaign, &campaign, "cy", "player");
        let bonds = sent["session"]["journey"]["bonds"].as_array().unwrap();
        assert_eq!(bonds.len(), 1, "{sent}");
    }

    #[test]
    fn what_two_players_write_to_each_other_stays_between_them() {
        let book = json!({"bonds": [{"id": "pact", "label": "Pact", "seen": "both"}]});
        let words = json!({"value": "by night", "between": ["ada", "bo"]});
        let held = |by: &str, on: &str, waits: i64| json!({"power": "storm", "by": by, "on": on, "waits": waits});
        let campaign = json!({"session": {"document": {"journeys": book},
            "journey": {"held": [held("ada", "cy", 1), held("ada", "cy", 0), held("ada", "bo", 0)]},
            "pause": {"prompt": "Pact: by night", "without_words": "Pact", "between": ["ada", "bo"]},
            "projection": [{"locals_meta": {"words": words}}],
            "frames": [{"locals": {"words": "by night", "whom": "bo"}, "locals_meta": {"words": words},
                "mem": {"1": {"value": {"text": "by night"}}}}]}});
        let read = |seat: &str| {
            let sent = crate::session_host::project_campaign(&campaign, seat, "player");
            let applied = crate::session_host::visible_result(&campaign, &campaign, seat, "player");
            assert_eq!(sent["session"], applied["session"]);
            let held = sent["session"]["journey"]["held"].as_array().unwrap().len();
            (
                sent.to_string().contains("by night"),
                sent["session"]["pause"]["prompt"].clone(),
                held,
            )
        };
        assert_eq!(read("ada"), (true, json!("Pact: by night"), 3));
        assert_eq!(read("bo"), (true, json!("Pact: by night"), 1));
        assert_eq!(read("cy"), (false, json!("Pact"), 1));
    }

    #[test]
    fn who_follows_keeps_no_bond_with_somebody_not_met_and_people_know_what_holds_from_the_start() {
        let doc = json!({"journeys": {"bonds": [
            {"id": "debt", "label": "A debt", "with": "people", "starts": 2}]}});
        let cast = |away: bool| {
            json!({"ada": {"kind": "pc"}, "keeper": {"kind": "npc", "hidden": away},
            "clerk": {"kind": "npc"}})
        };
        let mut campaign = json!({"document": doc, "session": {"journey": {
            "party": ["ada"], "cast": cast(true)}}});
        assert!(known_to(&campaign, "keeper").is_empty());
        assert_eq!(known_to(&campaign, "clerk").len(), 1);
        let book = Journeys::shared(&doc).unwrap().unwrap();
        let state = campaign["session"]["journey"].as_object_mut().unwrap();
        succeed(&book, state, "ada", &|_| false);
        let mut shown = Map::new();
        add_shown(&mut shown, &book, state, "ada");
        assert_eq!(shown["bonds"].as_array().unwrap().len(), 1, "{shown:?}");
        state.insert("cast".into(), cast(false));
        assert_eq!(strength(&book, state, "debt", "ada", "keeper"), 0);
        add_shown(&mut shown, &book, state, "ada");
        assert!(!json!(shown).to_string().contains("keeper"));
        assert!(known_to(&campaign, "keeper").is_empty());
    }
}
