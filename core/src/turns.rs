//! Rounds, phases and whose turn it is.
//!
//! A book that wants more than one shared End turn button lists its phases in
//! `turns.phases`. A round runs them in order. In a phase for each player the
//! seats act one after another, and in a phase for everyone they all act until
//! each has finished. A phase can name the only actions it allows. When the last
//! phase is over a new round begins, and what lasts for rounds counts down.
//! A book with no `turns` plays as it always has.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::seats;

/// The fields of `turns`, and of one phase.
pub const TURN_KEYS: [&str; 1] = ["phases"];
pub const PHASE_KEYS: [&str; 4] = ["id", "label", "who", "actions"];
/// Who acts in a phase: one seat after another, or all of them.
pub const ACTS: [&str; 2] = ["each", "everyone"];

/// Where a table stands in its round.
#[derive(Clone, Debug, PartialEq)]
pub struct Now<'a> {
    pub round: u64,
    at: usize,
    phase: &'a Value,
    rows: &'a [Value],
    done: Vec<String>,
    order: Vec<String>,
}

fn phases(document: &Value) -> &[Value] {
    let rows = document["turns"]["phases"].as_array();
    rows.map_or(&[], Vec::as_slice)
}

/// Whether this book says whose turn it is.
pub fn used(document: &Value) -> bool {
    !phases(document).is_empty()
}

/// Where the table stands. `None` for a book that sets no turns, and for a
/// table with nobody at it. `book` is a document or a seat's view of one.
pub fn now<'a>(book: &'a Value, seating: &Value, seats: &[String]) -> Option<Now<'a>> {
    let rows = phases(book);
    let order = seats::order(seating, seats);
    if rows.is_empty() || order.is_empty() {
        return None;
    }
    let kept = &seating["turn"];
    let at = kept["phase"].as_str();
    let at = at.and_then(|id| rows.iter().position(|row| row["id"] == id));
    // A phase that is gone from the book starts the round's first one.
    let done = at.map_or(&Value::Null, |_| &kept["done"]);
    let at = at.unwrap_or(0);
    Some(Now {
        round: kept["round"].as_u64().unwrap_or(1).max(1),
        at,
        phase: &rows[at],
        done: done
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        rows,
        order,
    })
}

impl Now<'_> {
    /// The seats that may act, in the order they sit.
    pub fn acting(&self) -> Vec<&str> {
        let left = self.order.iter().filter(|seat| !self.done.contains(seat));
        let most = match self.phase["who"] == "everyone" {
            true => self.order.len(),
            false => 1,
        };
        left.take(most).map(String::as_str).collect()
    }

    pub fn phase(&self) -> &str {
        let id = self.phase["id"].as_str().unwrap_or("");
        self.phase["label"]
            .as_str()
            .filter(|label| !label.trim().is_empty())
            .unwrap_or(id)
    }

    /// Why this seat may not end its turn or act at all, if it may not.
    pub fn waits(&self, seat: &str, names: &Value) -> Option<String> {
        let acting = self.acting();
        if acting.contains(&seat) || !self.order.iter().any(|name| name == seat) {
            return None;
        }
        if self.phase["who"] == "everyone" {
            return Some("Waiting for the other players to finish".into());
        }
        let first = acting.first().copied().unwrap_or("");
        Some(format!("It is {}'s turn", name_of(first, names)))
    }

    /// Why this seat may not take this action now, if it may not.
    pub fn refuses(&self, seat: &str, action: &str, names: &Value) -> Option<String> {
        if let Some(reason) = self.waits(seat, names) {
            return Some(reason);
        }
        let allowed = self.phase["actions"].as_array()?;
        (!allowed.iter().any(|id| id == action))
            .then(|| format!("Not in the {} phase", self.phase()))
    }

    /// Whether the next turn to end is the last one of this round.
    pub fn closes(&self) -> bool {
        let left = self.order.iter().filter(|seat| !self.done.contains(seat));
        self.at + 1 >= self.rows.len() && left.count() <= 1
    }

    /// This seat has finished. What the table keeps, and whether a round is over.
    pub fn end(mut self, seat: &str) -> (Value, bool) {
        let over = self.closes();
        // Whoever runs the table can end the turn of a seat that does not.
        let seat = match self.order.iter().any(|name| name == seat) {
            true => seat.to_string(),
            false => self.acting().first().copied().unwrap_or("").to_string(),
        };
        self.done.push(seat);
        if !self.acting().is_empty() {
            return (self.kept(self.phase["id"].clone()), false);
        }
        self.done.clear();
        if over {
            self.round += 1;
        }
        let next = if over { 0 } else { self.at + 1 };
        (self.kept(self.rows[next]["id"].clone()), over)
    }

    fn kept(&self, phase: Value) -> Value {
        json!({"round": self.round, "phase": phase, "done": self.done})
    }

    /// What every seat sees of it.
    pub fn shown(&self, names: &Value) -> Value {
        let acting = self.acting();
        let who: Vec<Value> = acting
            .iter()
            .map(|seat| json!({"id": seat, "name": name_of(seat, names)}))
            .collect();
        let whose = match (self.phase["who"] == "everyone", acting.as_slice()) {
            (false, [seat]) => format!("{}'s turn", name_of(seat, names)),
            _ => {
                let names: Vec<&str> = acting.iter().map(|seat| name_of(seat, names)).collect();
                format!("{} to finish", names.join(", "))
            }
        };
        json!({"round": self.round, "phase": self.phase(), "acting": who,
            "says": format!("Round {} · {} · {whose}", self.round, self.phase())})
    }
}

fn name_of<'a>(seat: &'a str, names: &'a Value) -> &'a str {
    let mut rows = names.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == seat)
        .and_then(|row| row["name"].as_str())
        .unwrap_or(seat)
}

/// What is wrong with the turns an author wrote, and where.
pub fn faults(document: &Value, actions: &BTreeSet<String>) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let Some(turns) = document["turns"].as_object() else {
        if document.get("turns").is_some_and(|turns| !turns.is_null()) {
            out.push(("turns".into(), "list the phases of a round"));
        }
        return out;
    };
    let mut fault = |at: String, text: &'static str| out.push((at, text));
    for key in turns
        .keys()
        .filter(|key| !TURN_KEYS.contains(&key.as_str()))
    {
        fault(format!("turns.{key}"), "turns have no such field");
    }
    if phases(document).is_empty() {
        fault("turns.phases".into(), "a round needs at least one phase");
    }
    let mut seen = BTreeSet::new();
    for (index, phase) in phases(document).iter().enumerate() {
        let at = format!("turns.phases.{index}");
        for key in phase.as_object().into_iter().flatten().map(|(key, _)| key) {
            if !PHASE_KEYS.contains(&key.as_str()) {
                fault(format!("{at}.{key}"), "a phase has no such field");
            }
        }
        let id = phase["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !seen.insert(id) {
            fault(format!("{at}.id"), "each phase needs an id of its own");
        }
        if !phase["who"].as_str().is_some_and(|who| ACTS.contains(&who)) {
            fault(format!("{at}.who"), "choose who acts in this phase");
        }
        if phase["actions"].is_null() {
            continue;
        }
        let rows = phase["actions"].as_array();
        if rows.is_none_or(Vec::is_empty) {
            fault(
                format!("{at}.actions"),
                "choose an action, or allow every one",
            );
        }
        for (n, id) in rows.into_iter().flatten().enumerate() {
            if !id.as_str().is_some_and(|id| actions.contains(id)) {
                fault(
                    format!("{at}.actions.{n}"),
                    "choose an action players can take",
                );
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats() -> Vec<String> {
        ["ada", "bo", "cy"].map(str::to_string).to_vec()
    }

    fn book() -> Value {
        json!({"turns": {"phases": [
            {"id": "trade", "label": "Trade", "who": "each", "actions": ["sell"]},
            {"id": "rest", "who": "everyone"}]}})
    }

    #[test]
    fn seats_take_turns_then_everyone_acts_and_a_round_ends() {
        let (book, seats, names) = (book(), seats(), json!([{"id": "bo", "name": "Bo"}]));
        let mut kept = json!({});
        let mut ended = Vec::new();
        for seat in ["ada", "bo", "cy", "cy", "ada", "bo"] {
            let now = now(&book, &kept, &seats).unwrap();
            assert_eq!(now.waits(seat, &names), None, "{seat}");
            let (turn, over) = now.end(seat);
            kept["turn"] = turn;
            ended.push(over);
        }
        assert_eq!(ended, [false, false, false, false, false, true]);
        assert_eq!(
            kept["turn"],
            json!({"round": 2, "phase": "trade", "done": []})
        );
        kept["turn"]["done"] = json!(["ada"]);
        let now = now(&book, &kept, &seats).unwrap();
        assert_eq!(now.waits("ada", &names).unwrap(), "It is Bo's turn");
        assert_eq!(now.refuses("bo", "sell", &names), None);
        let other = now.refuses("bo", "sing", &names);
        assert_eq!(other.unwrap(), "Not in the Trade phase");
    }

    #[test]
    fn a_book_without_turns_has_none() {
        assert!(now(&json!({}), &json!({}), &seats()).is_none());
        assert!(now(&book(), &json!({}), &[]).is_none());
    }

    #[test]
    fn whoever_runs_the_table_ends_the_turn_of_the_seat_that_has_it() {
        let (book, seats) = (book(), seats());
        let (turn, _) = now(&book, &json!({}), &seats).unwrap().end("");
        assert_eq!(turn["done"], json!(["ada"]));
    }

    #[test]
    fn a_phase_that_cannot_be_played_says_why() {
        let can = BTreeSet::from(["sell".to_string()]);
        assert!(faults(&book(), &can).is_empty());
        assert!(faults(&json!({}), &can).is_empty());
        let mut bad = book();
        bad["turns"]["phases"][0]["actions"] = json!(["fly"]);
        bad["turns"]["phases"][1]["id"] = json!("trade");
        bad["turns"]["phases"][1]["who"] = json!("nobody");
        let at: Vec<String> = faults(&bad, &can).into_iter().map(|(at, _)| at).collect();
        assert_eq!(
            at,
            [
                "turns.phases.0.actions.0",
                "turns.phases.1.id",
                "turns.phases.1.who"
            ]
        );
    }
}
