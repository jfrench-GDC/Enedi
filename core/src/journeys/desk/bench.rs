//! The parts of the trial table that only a saved test case uses: dice that are
//! decided ahead, a starting state, answers from any seat, and a full look at
//! the table before and after.
use super::{Desk, Told};
use crate::journeys::{state, Journeys};
use crate::{questions, turns};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

/// Faces decided ahead for one roll of a rule.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Draw {
    /// The rule that rolls. Empty is whichever rule throws this roll first.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub rule: String,
    /// The roll's own name. Empty is any roll.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub roll: String,
    /// The number each die shows. For a die with drawn faces this counts its
    /// faces from 1. Dice past the end of the list fall as the seed says.
    pub faces: Vec<i64>,
}

/// A number, a clock, a fact, a state, a pile or an item that someone has.
/// Nobody named is the whole table.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub who: String,
    /// `resource`, `clock`, `fact`, `condition`, `pile`, `item`, `place`, `phase`,
    /// `turn`, `round`, or `piece` and `crossing` with an id such as `board.pawn`.
    /// A table starts in a phase, at the turn of whoever is named.
    pub is: String,
    pub id: String,
    /// The number, how many, the cards or places in order, `open` or `close`, or
    /// `false` for not at all.
    #[serde(skip_serializing_if = "Value::is_null")]
    pub value: Value,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Bench {
    on: bool,
    draws: Vec<Draw>,
    /// The notes of the last command, step by step.
    steps: Vec<Value>,
    outputs: Value,
    /// What the table holds after a rule that ended without finishing.
    stopped: Option<Value>,
    /// The dice and the words since they were last asked for.
    rolls: Vec<Value>,
    says: Vec<String>,
}

fn face_value(face: &Value) -> Result<Value, String> {
    // One face on its own always falls.
    let rows = crate::executor::weighted_faces(&json!([face]), vec![1])?;
    Ok(rows[0].clone())
}

impl Bench {
    pub(super) fn watch(&self, session: &mut Value) {
        if self.on {
            session["watch"] = json!([]);
        }
    }

    /// The faces decided for this roll, and uses them up.
    pub(super) fn given(&mut self, pause: &Value) -> Result<Vec<Value>, String> {
        let fits = |draw: &Draw| {
            (draw.rule.is_empty() || pause["procedure"] == draw.rule.as_str())
                && (draw.roll.is_empty() || pause["name"] == draw.roll.as_str())
        };
        let Some(at) = self.draws.iter().position(fits) else {
            return Ok(Vec::new());
        };
        let want = pause["count"].as_u64().unwrap_or(0) as usize;
        let left = &mut self.draws[at].faces;
        let taken: Vec<i64> = left.drain(..want.min(left.len())).collect();
        if left.is_empty() {
            self.draws.remove(at);
        }
        let supply = pause["supply"].as_array().filter(|rows| !rows.is_empty());
        let sides = supply.map_or(pause["sides"].as_i64().unwrap_or(0), |rows| {
            rows.len() as i64
        });
        let show = |face: i64| match supply {
            _ if !(1..=sides).contains(&face) => {
                let name = pause["name"].as_str().unwrap_or("roll");
                Err(format!(
                    "{name} has faces 1 to {sides}, so it cannot show {face}"
                ))
            }
            Some(rows) => face_value(&rows[face as usize - 1]),
            None => Ok(json!(face)),
        };
        taken.into_iter().map(show).collect()
    }

    pub(super) fn replace(&mut self, given: Vec<Value>, faces: &mut Value) {
        for (at, face) in given.into_iter().enumerate() {
            faces[at] = face;
        }
        if self.on {
            self.rolls.push(faces.clone());
        }
    }

    pub(super) fn keep(&mut self, body: &Value) {
        if self.on {
            let steps = body["session"]["watch"].as_array();
            self.steps = steps.cloned().unwrap_or_default();
            self.outputs = body["outputs"].clone();
            let status = &body["status"];
            self.stopped = (status == "cancelled" || status == "refused")
                .then(|| body["receipt"]["state"].clone());
            if status
                .as_str()
                .is_some_and(|now| !now.starts_with("waiting"))
            {
                self.says.extend(super::spoken(body));
            }
        }
    }
}

/// Everything a table holds, by who holds it. This is for the author of a book,
/// so nothing is hidden.
pub(crate) type Seen = BTreeMap<String, BTreeMap<String, Value>>;

impl Desk {
    /// Set the table as a case starts: opened and dealt, then as the case says.
    pub(crate) fn lay(&mut self, start: &[Held], draws: &[Draw]) -> Result<(), String> {
        self.bench = Bench {
            on: true,
            draws: draws.to_vec(),
            ..Bench::default()
        };
        let first = self.seats().first().map_or("", |seat| *seat).to_string();
        let view = self.view(&first);
        let view = super::super::offer::seat(&view)?.into_owned();
        for key in ["zones", "values", "journey"] {
            self.state.insert(key.into(), view[key].clone());
        }
        // What the whole table shares opens at its first number.
        for (list, pool) in [("resources", false), ("tracks", true)] {
            for row in self.list(list).as_array().into_iter().flatten() {
                let id = row["id"].as_str().unwrap_or("");
                let owner = row["owner"].as_str().unwrap_or("personal");
                let whole = if pool {
                    owner != "personal"
                } else {
                    owner == "shared"
                };
                if whole {
                    let key = self.slot(pool, id, "");
                    let first = row["initial"].as_i64().unwrap_or(0);
                    let values = &mut self.state["values"];
                    if values[&key].is_null() {
                        values[&key] = json!(first);
                    }
                }
            }
        }
        for row in start {
            self.set(row)?;
        }
        Ok(())
    }

    /// Who sits here and where the round stands, with its order worked out.
    fn round(&self) -> Value {
        self.at_turn(self.turn())
    }

    fn at_turn(&self, turn: Value) -> Value {
        let mut seating = self.seating();
        seating["turn"] = turn;
        seating
    }

    /// Where a number or a clock is kept.
    fn slot(&self, clock: bool, id: &str, who: &str) -> String {
        if clock {
            let tracks = self.by_id("tracks");
            return crate::offers::py_key(&crate::offers::track_slot(&tracks[id], id, who));
        }
        let owner = self.by_id("resources")[id]["owner"]
            .as_str()
            .unwrap_or("personal")
            .to_string();
        let book = Journeys::shared(&self.document).ok().flatten();
        let journey = self.journey();
        let keeper = state::keeper(book.as_deref(), journey.as_object(), &owner, who);
        crate::offers::py_key(&[json!(keeper), json!(id)])
    }

    fn set(&mut self, row: &Held) -> Result<(), String> {
        let gone = |what: &str| format!("The case starts with {what} that is not in this book");
        let has = |desk: &Self, list: &str| {
            let rows = desk.list(list);
            let mut rows = rows.as_array().into_iter().flatten();
            rows.any(|one| one["id"] == row.id.as_str() || *one == row.id.as_str())
        };
        if !row.who.is_empty() && !self.people.iter().any(|one| one.id == row.who) {
            return Err(gone(&format!("someone ({})", row.who)));
        }
        let many = row.value.as_i64().unwrap_or(1).max(0);
        let not = row.value == json!(false);
        match row.is.as_str() {
            "resource" | "clock" => {
                let clock = row.is == "clock";
                let list = if clock { "tracks" } else { "resources" };
                let value = row.value.as_i64().ok_or("Write the number it starts at")?;
                // A number of a family, such as skill.climb, has no row of its own.
                let known = has(self, list) || (!clock && row.id.contains('.'));
                if !known {
                    return Err(gone(&format!("a number ({})", row.id)));
                }
                let key = self.slot(clock, &row.id, &row.who);
                self.state["values"][&key] = json!(value);
            }
            "fact" => {
                let seats: Vec<String> = match row.who.as_str() {
                    "" => self.seats().iter().map(|seat| seat.to_string()).collect(),
                    who => vec![who.into()],
                };
                for seat in seats {
                    let known = self.facts.entry(seat).or_default();
                    if not {
                        known.remove(&row.id);
                    } else {
                        known.insert(row.id.clone());
                    }
                }
            }
            "condition" => {
                let list = self.state.entry("conditions").or_insert(json!([]));
                let rows = list.as_array_mut().ok_or("Conditions are a list")?;
                rows.retain(|one| one["id"] != row.id.as_str() || one["owner"] != row.who.as_str());
                if !not {
                    rows.push(json!({"id": row.id, "owner": row.who, "source": "start",
                        "duration": {"until": "removed"}, "type": "condition"}));
                }
            }
            "pile" => {
                if !has(self, "zones") {
                    return Err(gone(&format!("a pile ({})", row.id)));
                }
                let cards = row.value.as_array().ok_or("List the cards in the pile")?;
                let key = crate::piles::pile_key(&self.document, &row.id, &row.who);
                // A card is in one pile at a time, so it leaves where it was.
                for card in cards {
                    let piles = self.state["zones"].as_object_mut().into_iter().flatten();
                    for (_, pile) in piles.filter(|(name, _)| **name != key) {
                        let Some(pile) = pile.as_array_mut() else {
                            continue;
                        };
                        if let Some(at) = pile.iter().position(|one| one == card) {
                            pile.remove(at);
                            break;
                        }
                    }
                }
                self.state["zones"][&key] = json!(cards);
            }
            "item" => {
                let book = Journeys::shared(&self.document)?;
                let item = (book.iter().flat_map(|book| &book.items))
                    .find(|item| item.id == row.id)
                    .ok_or_else(|| gone(&format!("an item ({})", row.id)))?;
                let journey = self.state["journey"].as_object_mut();
                let journey = journey.ok_or("This book has no items in play")?;
                if let Some(held) = journey.get_mut("items").and_then(Value::as_array_mut) {
                    held.retain(|one| {
                        one["item"] != row.id.as_str() || one["owner"] != row.who.as_str()
                    });
                }
                let worn = row.value == "worn";
                for _ in 0..if not { 0 } else { many.min(99) } {
                    state::add_copy(journey, item, &row.who, worn);
                }
            }
            "place" => {
                let at = self.people.iter_mut().find(|one| one.id == row.who);
                at.ok_or_else(|| gone("someone"))?.location = row.id.clone();
                if self.state["journey"]["at"][&row.who].is_string() {
                    self.state["journey"]["at"][&row.who] = json!(row.id);
                }
            }
            "phase" => {
                let phases = self.document["turns"]["phases"].as_array();
                let known = phases.is_some_and(|rows| rows.iter().any(|one| one["id"] == row.id));
                if !known {
                    return Err(gone(&format!("a phase ({})", row.id)));
                }
                let round = row.value.as_u64().unwrap_or(1).max(1);
                let begun = self.at_turn(json!({"round": round, "phase": row.id}));
                self.state.insert("seating".into(), begun);
                // Whoever acts before them has had their turn.
                for _ in 0..self.people.len() {
                    let seating = self.round();
                    let now = turns::now(&self.document, &seating, &[]);
                    let now = now.ok_or("A case with turns needs a player")?;
                    if row.who.is_empty() || now.acting().contains(&row.who.as_str()) {
                        return Ok(());
                    }
                    let first = now.acting().first().map_or("", |seat| *seat).to_string();
                    let (turn, _) = now.end(&first, false);
                    let next = self.at_turn(turn);
                    self.state.insert("seating".into(), next);
                }
                return Err(format!("{} has no turn in the {} phase", row.who, row.id));
            }
            "piece" | "crossing" => {
                let (board, id) = row.id.split_once('.').unwrap_or((&row.id, ""));
                let boards = self.boards();
                let set = crate::boards::set::set(
                    &self.document,
                    &boards,
                    (board, id),
                    &row.who,
                    &row.value,
                )?;
                self.state.insert("boards".into(), set);
            }
            other => return Err(format!("A case cannot start with a {other}")),
        }
        Ok(())
    }

    /// The question on the table: who has to answer it and what they can say.
    pub(crate) fn question(&self) -> Option<Value> {
        let pause = &self.open.as_ref()?["pause"];
        let who = match pause["participants"].as_array() {
            Some(seats) if questions::together(pause) => {
                let open = seats
                    .iter()
                    .filter(|seat| pause["answers"][seat.as_str().unwrap_or("")].is_null());
                json!(open.collect::<Vec<_>>())
            }
            _ => match questions::asked(pause) {
                Some(seat) => json!([seat]),
                None => json!([pause["recipient"]]),
            },
        };
        // In a sealed question each seat has answers of its own.
        let own = &pause["sealed"]["open"][who[0].as_str().unwrap_or("")];
        let listed = if own.is_object() { own } else { pause };
        let mut options: Vec<Value> = listed["options"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| json!({"id": row["id"], "label": row["label"]}))
            .collect();
        // The GM picks words that the rules list, where they list any.
        let allowed = pause["external"]["allowed"].as_array();
        let words = allowed.into_iter().flatten().filter(|row| row.is_string());
        options.extend(words.map(|row| json!({"id": row, "label": row})));
        if pause["time"].is_object() {
            options.push(json!({"id": super::TIME_UP, "label": "Time runs out"}));
        }
        Some(
            json!({"who": who, "prompt": pause["prompt"], "rule": pause["procedure"],
            "options": options, "writes": listed["write"].is_i64(),
            "approval": pause["automation"].is_string(),
            "number": (pause["external"].is_object() && allowed.is_none()) || own["to"].is_i64()}),
        )
    }

    /// The dice that fell and what was said, also where the rule then stopped itself.
    pub(crate) fn heard(&mut self) -> (Vec<Value>, Vec<String>) {
        let bench = &mut self.bench;
        (
            std::mem::take(&mut bench.rolls),
            std::mem::take(&mut bench.says),
        )
    }

    /// Take over what a rule left that refused or cancelled itself, such as a cost
    /// it gave back. This says whether a rule did, and not the one who answered.
    pub(crate) fn settle(&mut self) -> bool {
        let Some(state) = self.bench.stopped.take() else {
            return false;
        };
        if let Some(state) = state.as_object() {
            self.state = state.clone();
        }
        self.open = None;
        self.asked = Value::Null;
        true
    }

    /// Answer the open question as the seat it was put to, whoever that is.
    pub(crate) fn say(&mut self, who: &str, choice: &Value) -> Result<Told, String> {
        let open = self.open.clone().ok_or("Nobody is asking anything")?;
        let question = self.question().ok_or("Nobody is asking anything")?;
        let asked: Vec<&str> = question["who"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let who = if who.is_empty() {
            asked.first().copied().unwrap_or("").to_string()
        } else {
            who.to_string()
        };
        if !asked.contains(&who.as_str()) {
            return Err(format!("This question is for {}", asked.join(", ")));
        }
        let pause = &open["pause"];
        if choice["option"] == super::TIME_UP && pause["time"].is_object() {
            return self.answer(&who, super::TIME_UP, None, "");
        }
        let mut choice = choice.clone();
        if let Some(pick) = choice["option"].as_str() {
            let listed = question["options"].as_array().into_iter().flatten();
            // The rules say what may be picked in a sealed question.
            let known = pause["sealed"].is_object()
                || listed.into_iter().any(|row| row["id"] == pick)
                || pause["handles"]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|row| row == pick))
                || (question["approval"] == true && pick == "proceed");
            if !known {
                return Err(format!("{pick} is not one of the answers"));
            }
        }
        if pause["external"]["allowed"].is_array() && choice["option"].is_string() {
            choice = json!({"value": choice["option"]});
        }
        if questions::together(pause)
            || questions::put_to_seats(pause)
            || pause["kind"] == "waiting_reaction"
        {
            choice["actor"] = json!(who);
        }
        let actor = self.asked["actor"].as_str().unwrap_or("").to_string();
        let mut session = open;
        session["document"] = self.document.clone();
        let mut command = json!({"schema": 1, "type": "answer", "choice": choice,
            "facts": self.story_facts()});
        if self.asked["target"].is_string() {
            command["view"] = self.view(&actor);
            command["target"] = self.asked["target"].clone();
        }
        self.apply(session, command, &actor)
    }

    /// What the last rule did, step by step, and what it reports.
    pub(crate) fn walked(&self) -> (&[Value], &Value) {
        (&self.bench.steps, &self.bench.outputs)
    }

    /// Faces that were decided ahead and never fell.
    pub(crate) fn unused(&self) -> &[Draw] {
        &self.bench.draws
    }

    pub(crate) fn seen(&self) -> Seen {
        let mut out = Seen::new();
        let mut note = |who: &str, what: String, value: Value| {
            out.entry(who.into()).or_default().insert(what, value);
        };
        let empty = Map::new();
        let values = self.state.get("values").and_then(Value::as_object);
        let values = values.unwrap_or(&empty);
        let mut told = std::collections::BTreeSet::new();
        for (list, clock) in [("resources", false), ("tracks", true)] {
            for row in self.list(list).as_array().into_iter().flatten() {
                let id = row["id"].as_str().unwrap_or("");
                let kind = if clock { "clock" } else { "resource" };
                let own = row["owner"].as_str().unwrap_or("personal");
                let whole = if clock {
                    own != "personal"
                } else {
                    own == "shared"
                };
                let everyone = self.people.iter().map(|one| one.id.as_str());
                let holders: Vec<&str> = if whole { vec![""] } else { everyone.collect() };
                for who in holders {
                    let key = self.slot(clock, id, who);
                    let value = values.get(&key).cloned();
                    let value =
                        value.unwrap_or_else(|| json!(row["initial"].as_i64().unwrap_or(0)));
                    note(who, format!("{kind}.{id}"), value);
                    told.insert(key);
                }
            }
        }
        for (key, value) in values.iter().filter(|(key, _)| !told.contains(*key)) {
            note("", format!("other.{key}"), value.clone());
        }
        for (who, known) in &self.facts {
            for fact in known {
                note(who, format!("fact.{fact}"), json!(true));
            }
        }
        for row in self.state.get("conditions").into_iter().flat_map(rows) {
            let who = row["owner"].as_str().unwrap_or("");
            note(who, format!("condition.{}", text(&row["id"])), json!(true));
        }
        let zones = self.state.get("zones").and_then(Value::as_object);
        for (key, cards) in zones.into_iter().flatten() {
            let (who, zone) = key.split_once('/').unwrap_or(("", key));
            let cards: Vec<String> = rows(cards)
                .map(|card| match card["id"].as_str() {
                    Some(id) => id.to_string(),
                    None => text(card),
                })
                .collect();
            note(who, format!("pile.{zone}"), json!(cards));
        }
        for one in &self.people {
            let place = self.place(one);
            note(&one.id, "place".into(), json!(place));
        }
        if let Some(now) = turns::now(&self.document, &self.round(), &[]) {
            note("", format!("phase.{}", now.id()), json!(true));
            note("", "round".into(), json!(now.round));
            for who in now.acting() {
                note(who, "turn".into(), json!(true));
            }
        }
        if crate::boards::play::used(&self.document) {
            for (who, what, value) in crate::boards::set::told(&self.document, &self.boards()) {
                note(&who, what, value);
            }
        }
        let journey = self.state.get("journey").and_then(Value::as_object);
        let mut items: BTreeMap<(String, String), i64> = BTreeMap::new();
        for (key, value) in journey.into_iter().flatten() {
            match key.as_str() {
                // The seed, the cast and what was dealt are how the table is made.
                "rng" | "seed" | "cast" | "opened" | "copies" | "at" => {}
                "items" => {
                    for row in rows(value) {
                        let worn = if row["worn"] == true { "worn" } else { "item" };
                        let name = format!("{worn}.{}", text(&row["item"]));
                        *items.entry((text(&row["owner"]), name)).or_default() += 1;
                        if let Some(left) = row["charges"].as_i64() {
                            let name = format!("charges.{}", text(&row["item"]));
                            *items.entry((text(&row["owner"]), name)).or_default() += left;
                        }
                    }
                }
                _ => match value.as_object() {
                    Some(held) => {
                        for (who, value) in held {
                            let person = self.people.iter().any(|one| &one.id == who);
                            let (who, name) = if person {
                                (who.as_str(), key.clone())
                            } else {
                                ("", format!("{key}.{who}"))
                            };
                            note(who, name, value.clone());
                        }
                    }
                    None => note("", key.clone(), value.clone()),
                },
            }
        }
        for ((who, name), count) in items {
            note(&who, name, json!(count));
        }
        out
    }

    /// What each player can press: the action, and why not if it is shut.
    pub(crate) fn offered(&self) -> Result<BTreeMap<String, Vec<Value>>, String> {
        let mut out = BTreeMap::new();
        for seat in self.seats() {
            let panel = self.panel(seat)?;
            out.insert(seat.into(), rows(&panel["actions"]).cloned().collect());
        }
        Ok(out)
    }
}

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn text(node: &Value) -> String {
    node.as_str()
        .map_or_else(|| node.to_string(), str::to_string)
}
