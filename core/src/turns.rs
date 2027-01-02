//! Rounds, phases and whose turn it is.
//!
//! A book that wants more than one shared End turn button lists its phases in
//! `turns.phases`. A round runs them in order. In a phase for each player the
//! seats act one after another, and in a phase for everyone they all act until
//! each has finished. Seats act in the order they sit, in reverse, with the first
//! player moving on each round, or by a number each of them has. A phase can go
//! round until everyone has passed, and it can name the only actions it allows. When the last
//! phase is over a new round begins, and what lasts for rounds counts down.
//! A book with no `turns` plays as it always has.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use crate::seats;

/// The fields of `turns`, and of one phase.
pub const TURN_KEYS: [&str; 1] = ["phases"];
pub const PHASE_KEYS: [&str; 6] = ["id", "label", "who", "actions", "order", "until"];
/// Who acts in a phase: one seat after another, or all of them.
pub const ACTS: [&str; 2] = ["each", "everyone"];
/// Orders that only need to know how the seats sit. Another is `{"by": number}`.
pub const ORDERS: [&str; 2] = ["reverse", "rotate"];

/// Where a table stands in its round.
#[derive(Clone, Debug, PartialEq)]
pub struct Now<'a> {
    pub round: u64,
    at: usize,
    phase: &'a Value,
    rows: &'a [Value],
    /// Seats that have had their turn, this time round.
    done: Vec<String>,
    /// Seats that are out until the phase is over.
    passed: Vec<String>,
    order: Vec<String>,
    /// What a rule worked the order out as when this phase began.
    ranked: Value,
}

fn names(rows: &Value) -> Vec<String> {
    let rows = rows.as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).map(str::to_string).collect()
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
    let mut order = seats::order(seating, seats);
    if rows.is_empty() || order.is_empty() {
        return None;
    }
    let kept = &seating["turn"];
    let at = kept["phase"].as_str();
    let at = at.and_then(|id| rows.iter().position(|row| row["id"] == id));
    // A phase that is gone from the book starts the round's first one.
    let kept = at.map_or(&Value::Null, |_| kept);
    let at = at.unwrap_or(0);
    let phase = &rows[at];
    let round = seating["turn"]["round"].as_u64().unwrap_or(1).max(1);
    match phase["order"].as_str() {
        Some("reverse") => order.reverse(),
        Some("rotate") => {
            let by = (round - 1) % order.len() as u64;
            order.rotate_left(by as usize);
        }
        _ => {
            // A seat that joined since the order was worked out acts last.
            let ranked = names(&kept["order"]);
            let place = |seat: &String| ranked.iter().position(|name| name == seat);
            order.sort_by_key(|seat| place(seat).unwrap_or(ranked.len()));
        }
    }
    Some(Now {
        round,
        at,
        phase,
        rows,
        done: names(&kept["done"]),
        passed: names(&kept["passed"]),
        order,
        ranked: kept["order"].clone(),
    })
}

impl Now<'_> {
    /// The number that puts this phase's seats in order, while it is not worked out.
    pub fn unranked(&self) -> Option<&Value> {
        let by = &self.phase["order"]["by"];
        (!by.is_null() && self.ranked.is_null()).then_some(by)
    }

    /// Put the seats in order by the number each has. Equal ones act as they sit.
    pub fn rank(mut self, mut numbers: Vec<i64>) -> Value {
        if self.phase["order"]["low"] != true {
            numbers.iter_mut().for_each(|n| *n = n.saturating_neg());
        }
        let mut rows: Vec<(i64, String)> = numbers.into_iter().zip(self.order.clone()).collect();
        rows.sort_by_key(|(number, _)| *number);
        let order: Vec<String> = rows.into_iter().map(|(_, seat)| seat).collect();
        self.ranked = json!(order);
        self.kept(self.phase["id"].clone())
    }

    /// The characters in this phase, in the order they act.
    pub fn order(&self) -> &[String] {
        &self.order
    }

    /// Whether this phase goes round until every player has passed.
    pub fn passes(&self) -> bool {
        self.phase["until"] == "passed" && self.phase["who"] != "everyone"
    }

    fn left(&self) -> impl Iterator<Item = &String> {
        let out = |seat: &&String| !self.done.contains(seat) && !self.passed.contains(seat);
        self.order.iter().filter(out)
    }

    /// The seats that may act, in the order they act.
    pub fn acting(&self) -> Vec<&str> {
        let left = self.left();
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
        if self.passed.iter().any(|name| name == seat) {
            return Some("You have passed".into());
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

    /// This seat has finished, or passes. What the table keeps, and whether a
    /// round is over.
    pub fn end(mut self, seat: &str, pass: bool) -> (Value, bool) {
        // Whoever runs the table can end the turn of a seat that does not.
        let seat = match self.order.iter().any(|name| name == seat) {
            true => seat.to_string(),
            false => self.acting().first().copied().unwrap_or("").to_string(),
        };
        let again = self.passes();
        match pass && again {
            true => self.passed.push(seat),
            false => self.done.push(seat),
        }
        if again && self.acting().is_empty() {
            // Whoever has not passed goes round again.
            self.done.clear();
        }
        if !self.acting().is_empty() {
            return (self.kept(self.phase["id"].clone()), false);
        }
        self.done.clear();
        self.passed.clear();
        self.ranked = Value::Null;
        let over = self.at + 1 >= self.rows.len();
        if over {
            self.round += 1;
        }
        let next = if over { 0 } else { self.at + 1 };
        (self.kept(self.rows[next]["id"].clone()), over)
    }

    fn kept(&self, phase: Value) -> Value {
        let mut kept = json!({"round": self.round, "phase": phase, "done": self.done});
        if !self.passed.is_empty() {
            kept["passed"] = json!(self.passed);
        }
        if !self.ranked.is_null() {
            kept["order"] = self.ranked.clone();
        }
        kept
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
        let order = &phase["order"];
        let listed = order.as_str().is_some_and(|name| ORDERS.contains(&name));
        if !order.is_null() && !listed && !order["by"].is_object() {
            fault(format!("{at}.order"), "choose the order players act in");
        }
        let until = &phase["until"];
        if !until.is_null() && (until != "passed" || phase["who"] == "everyone") {
            fault(
                format!("{at}.until"),
                "only a phase with one player after another can go round until all have passed",
            );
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
            let (turn, over) = now.end(seat, false);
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
        let (turn, _) = now(&book, &json!({}), &seats).unwrap().end("", false);
        assert_eq!(turn["done"], json!(["ada"]));
    }

    #[test]
    fn seats_act_in_the_order_the_phase_gives() {
        let who = |order: Value, kept: Value| -> Vec<String> {
            let book = json!({"turns": {"phases": [{"id": "go", "who": "each", "order": order}]}});
            now(&book, &kept, &seats()).unwrap().order().to_vec()
        };
        assert_eq!(who(json!("reverse"), json!({})), ["cy", "bo", "ada"]);
        let third = json!({"turn": {"round": 3, "phase": "go"}});
        assert_eq!(who(json!("rotate"), third), ["cy", "ada", "bo"]);

        let by = json!({"by": {"ref": "resource.speed"}});
        let book = json!({"turns": {"phases": [{"id": "go", "who": "each", "order": by.clone()}]}});
        let open = now(&book, &json!({}), &seats()).unwrap();
        assert!(open.unranked().is_some());
        let turn = open.rank(vec![1, 4, 4]);
        assert_eq!(turn["order"], json!(["bo", "cy", "ada"]));
        assert_eq!(who(by, json!({"turn": turn})), ["bo", "cy", "ada"]);
    }

    #[test]
    fn a_phase_goes_round_until_all_have_passed() {
        let phase = json!({"id": "bid", "who": "each", "until": "passed"});
        let book = json!({"turns": {"phases": [phase]}});
        let mut kept = json!({});
        let mut ended = Vec::new();
        for (seat, pass) in [
            ("ada", false),
            ("bo", true),
            ("cy", false),
            ("ada", true),
            ("cy", false),
            ("cy", true),
        ] {
            let now = now(&book, &kept, &seats()).unwrap();
            assert_eq!(now.acting(), [seat]);
            let (turn, over) = now.end(seat, pass);
            kept["turn"] = turn;
            ended.push(over);
        }
        assert_eq!(ended, [false, false, false, false, false, true]);
        assert_eq!(
            kept["turn"],
            json!({"round": 2, "phase": "bid", "done": []})
        );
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
