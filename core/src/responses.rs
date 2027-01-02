//! Something is about to happen, and others get to answer it first.
//!
//! A `respond` step names an event, with a number and whom it is about. Seats may
//! answer with a procedure that `responds` to that event. An answer is something
//! others can answer too, so the answers stack, and the last one happens first.
//! Once everybody has passed, the event is settled: the step leaves what became
//! of it for the steps after. An answer changes its event with an `affect` step.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

/// The event that any answer is. `response.<procedure>` is one of them.
pub const ANY: &str = "response";
pub const DOES: [&str; 4] = ["prevent", "make", "counter", "redirect"];
/// What a rule reads about an event, and whether it is a number.
pub const READS: [(&str, bool); 6] = [
    ("amount", true),
    ("was", true),
    ("prevented", true),
    ("countered", false),
    ("at_me", false),
    ("by_me", false),
];
/// How many answers can wait on each other.
pub const DEEPEST: usize = 12;
pub const PASS: &str = "pass";

/// The name that holds what became of an event.
pub fn ledger(name: &str) -> String {
    format!("event.{name}")
}

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

/// Whether a procedure answers this event.
pub fn answers(procedure: &Value, event: &Value) -> bool {
    let named = event["event"].as_str().unwrap_or("");
    rows(&procedure["responds"], "to").any(|to| match event["procedure"].as_str() {
        Some(id) => to == ANY || to.as_str() == Some(&format!("{ANY}.{id}")),
        None => to == named,
    })
}

fn comes_first(row: &Value) -> i64 {
    -row["responds"]["priority"].as_i64().unwrap_or(0)
}

/// The answer that happens by itself and comes first, whoever has it.
pub fn forced(seats: &[(String, Vec<Value>)]) -> Option<(String, Value)> {
    let rows = seats
        .iter()
        .flat_map(|(seat, rows)| rows.iter().map(move |row| (seat, row)));
    let forced = rows.filter(|(_, row)| row["responds"]["must"] == true);
    let (seat, row) = forced.min_by_key(|(_, row)| comes_first(row))?;
    Some((seat.clone(), row.clone()))
}

/// Who goes first among the seats that could answer: whoever holds the answer that
/// comes first, then as they were given. A seat's own answers go the same way.
pub fn in_turn(mut seats: Vec<(String, Vec<Value>)>) -> Vec<(String, Vec<Value>)> {
    for (_, rows) in &mut seats {
        rows.sort_by_key(comes_first);
    }
    seats.sort_by_key(|(_, rows)| rows.first().map_or(i64::MAX, comes_first));
    seats
}

/// What a rule reads from an event, as whoever is looking at it.
pub fn read(event: &Value, what: &str, me: &str) -> Value {
    let number = |key: &str| event[key].as_i64().unwrap_or(0);
    match what {
        "was" => json!(number("was")),
        "prevented" => json!((number("was") - number("amount")).max(0)),
        "countered" => json!(event["countered"] == true),
        "at_me" => json!(event["target"] == me),
        "by_me" => json!(event["by"] == me),
        _ => json!(number("amount")),
    }
}

/// Every event a book announces, by name.
pub fn events(document: &Value) -> BTreeMap<String, String> {
    fn find(node: &Value, out: &mut BTreeMap<String, String>) {
        match node {
            Value::Array(rows) => rows.iter().for_each(|row| find(row, out)),
            Value::Object(map) => {
                if node["op"] == "respond" {
                    if let Some(name) = node["event"].as_str().filter(|name| !name.is_empty()) {
                        let label = node["label"].as_str().unwrap_or(name);
                        out.entry(name.into()).or_insert_with(|| label.into());
                    }
                }
                map.values().for_each(|child| find(child, out));
            }
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    rows(document, "procedures").for_each(|row| find(&row["steps"], &mut out));
    out
}

type Faults = Vec<(String, String)>;

/// What is wrong with what a procedure says it answers.
pub fn procedure_faults(
    row: &Value,
    events: &BTreeMap<String, String>,
    known: &BTreeSet<&str>,
) -> Faults {
    let held = &row["responds"];
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &str| out.push((field.into(), text.into()));
    let Some(map) = held.as_object() else {
        if !held.is_null() {
            fault("responds", "say what this answers");
        }
        return out;
    };
    for key in map.keys() {
        if !matches!(key.as_str(), "to" | "priority" | "must") {
            fault(&format!("responds.{key}"), &format!("unknown field {key}"));
        }
    }
    if rows(held, "to").next().is_none() {
        fault("responds.to", "choose what this answers");
    }
    for to in rows(held, "to") {
        let to = to.as_str().unwrap_or("");
        let other = to.strip_prefix("response.");
        if to != ANY && !events.contains_key(to) && !other.is_some_and(|id| known.contains(id)) {
            fault("responds.to", "nothing in this book announces that");
        }
    }
    if !held["priority"].is_null() && held["priority"].as_i64().is_none() {
        fault("responds.priority", "the order is a whole number");
    }
    if rows(row, "inputs").next().is_some() {
        fault(
            "inputs",
            "an answer is played as it is, so it takes no inputs",
        );
    }
    out
}

/// What is wrong with a `respond` or `affect` step, whatever its rules read.
pub fn faults(step: &Value) -> Faults {
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &str| out.push((field.into(), text.into()));
    if step["op"] == "respond" {
        if step["event"].as_str().unwrap_or("").is_empty() {
            fault("event", "name what is about to happen");
        }
        let who = step["who"].as_str().unwrap_or("everyone");
        if !crate::seats::WHO.contains(&who) {
            fault("who", "choose who can answer");
        }
        return out;
    }
    let does = step["do"].as_str().unwrap_or("");
    if !DOES.contains(&does) {
        fault("do", "choose what this does to it");
    }
    if matches!(does, "prevent" | "make") && step["amount"].is_null() {
        fault("amount", "say how much");
    }
    let to = &step["to"];
    let named = matches!(to.as_str(), Some("self" | "by")) || to["picked"].is_string();
    if does == "redirect" && !named {
        fault("to", "choose whom it goes to");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_to_an_event_or_to_another_answer() {
        let row = |to: Value| json!({"responds": {"to": to}});
        let hit = json!({"event": "hit"});
        let dodge = json!({"event": "response", "procedure": "dodge"});
        assert!(answers(&row(json!(["hit"])), &hit));
        assert!(!answers(&row(json!(["hit"])), &dodge));
        assert!(!answers(&row(json!(["response"])), &hit));
        assert!(answers(&row(json!(["response"])), &dodge));
        assert!(answers(&row(json!(["response.dodge"])), &dodge));
        assert!(!answers(&row(json!(["response.parry"])), &dodge));
        assert!(!answers(&json!({}), &hit));
    }

    #[test]
    fn the_answer_that_comes_first_is_offered_first() {
        let row = |id: &str, priority: i64| json!({"id": id, "responds": {"priority": priority}});
        let seats = vec![
            ("ada".to_string(), vec![row("a", 0), row("b", 2)]),
            ("bo".to_string(), vec![]),
            ("cy".to_string(), vec![row("c", 5)]),
        ];
        let turns = in_turn(seats);
        let names: Vec<&str> = turns.iter().map(|(seat, _)| seat.as_str()).collect();
        assert_eq!(names, ["cy", "ada", "bo"]);
        assert_eq!(turns[1].1[0]["id"], "b");
    }

    #[test]
    fn what_has_to_happen_goes_by_priority_before_seat() {
        let row = |id: &str, priority: i64, must: bool| json!({"id": id, "responds": {"priority": priority, "must": must}});
        // Ada is first because of a choice of their own, yet Bo's forced answer comes before Ada's.
        let seats = vec![
            (
                "ada".to_string(),
                vec![row("may", 9, false), row("low", 1, true)],
            ),
            ("bo".to_string(), vec![row("high", 4, true)]),
        ];
        let (seat, answer) = forced(&seats).unwrap();
        assert_eq!((seat.as_str(), &answer["id"]), ("bo", &json!("high")));
        assert!(forced(&seats[..0]).is_none());
    }

    #[test]
    fn a_book_lists_its_events_and_what_is_missing() {
        let book = json!({"procedures": [{"id": "hit", "steps": [{"op": "branch", "then": [
            {"op": "respond", "event": "blow", "label": "A blow lands"}]}]}]});
        let events = events(&book);
        assert_eq!(events["blow"], "A blow lands");
        let known = BTreeSet::from(["hit"]);
        let at = |row: Value| procedure_faults(&row, &events, &known).len();
        assert_eq!(
            at(json!({"responds": {"to": ["blow", "response", "response.hit"]}})),
            0
        );
        assert_eq!(at(json!({"responds": {"to": ["gone"]}})), 1);
        assert_eq!(at(json!({"responds": {"to": []}})), 1);
        assert_eq!(at(json!({"id": "plain"})), 0);
        let step = |step: Value| {
            faults(&step)
                .into_iter()
                .map(|(at, _)| at)
                .collect::<Vec<_>>()
        };
        assert_eq!(step(json!({"op": "respond"})), ["event"]);
        assert_eq!(step(json!({"op": "affect", "do": "prevent"})), ["amount"]);
        assert_eq!(step(json!({"op": "affect", "do": "redirect"})), ["to"]);
        assert!(
            step(json!({"op": "affect", "do": "redirect", "to": {"picked": "one"}})).is_empty()
        );
    }

    #[test]
    fn a_rule_reads_what_is_left_of_an_event() {
        let event = json!({"was": 6, "amount": 2, "target": "bo", "by": "ada"});
        for (what, want) in [
            ("amount", json!(2)),
            ("was", json!(6)),
            ("prevented", json!(4)),
            ("countered", json!(false)),
            ("at_me", json!(true)),
            ("by_me", json!(false)),
        ] {
            assert_eq!(read(&event, what, "bo"), want, "{what}");
        }
    }
}
