//! A question put to a chosen seat.
//!
//! A `choice` step with an `ask` goes to another seat, or to several at once.
//! `ask.who` says where that seat sits (see `seats`), `ask.when` is a rule the
//! seat has to meet, and `ask.none` is the answer that stands when nobody fits.
//! Later steps read who answered what: a balance can change for the seats that
//! gave one answer, and a sum can count them.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::seats;

/// The fields of `ask`.
pub const ASK_KEYS: [&str; 3] = ["who", "when", "none"];
/// The kind of a question's answers when several seats gave them.
pub const ANSWERS: &str = "answers";

/// The name that holds who answered a question, and how.
pub fn ledger(question: &str) -> String {
    format!("asked.{question}")
}

/// Whether a rule anywhere in this document asks a chosen seat.
pub fn used(document: &Value) -> bool {
    fn asks(node: &Value) -> bool {
        match node {
            Value::Array(rows) => rows.iter().any(asks),
            Value::Object(map) => {
                (map.get("op").is_some_and(|op| op == "choice") && map.contains_key("ask"))
                    || (!map.contains_key("lit") && map.values().any(asks))
            }
            _ => false,
        }
    }
    asks(&document["procedures"])
        || crate::scenes::asks_a_seat(document)
        || crate::telling::asks_a_seat(document)
        || crate::bonds::asks_a_seat(document)
}

/// Whether a step or its open question waits for a list of seats. A list one
/// seat long counts only when a rule chose it.
pub fn together(node: &Value) -> bool {
    node["participants"]
        .as_array()
        .is_some_and(|seats| seats.len() >= 2 || (!seats.is_empty() && node["chosen"] == true))
}

/// The one seat a rule chose to answer.
pub fn asked(pause: &Value) -> Option<&str> {
    pause["asked"].as_str().filter(|seat| !seat.is_empty())
}

/// Whoever's action is waiting on a question.
pub fn asker(session: &Value) -> Option<&str> {
    let begun = &session["frames"][0];
    // Some steps run for each seat in turn, and the action is still its own.
    begun["began"].as_str().or(begun["actor"].as_str())
}

/// The one seat a request answers as. The table fixes who sends the request, so
/// a choice inside it that names somebody else is nobody's answer.
pub fn named_seat<'a>(command: &'a Value, choice: &'a Value) -> Option<&'a str> {
    let mut named = [command, choice]
        .into_iter()
        .flat_map(|row| [&row["actor"], &row["seat"]])
        .filter_map(Value::as_str)
        .filter(|seat| !seat.is_empty());
    let first = named.next()?;
    named.all(|seat| seat == first).then_some(first)
}

/// Refuse an answer from any seat but the one a rule chose.
pub fn require_seat(pause: &Value, command: &Value, choice: &Value) -> Result<(), String> {
    let Some(asked) = asked(pause) else {
        return Ok(());
    };
    if named_seat(command, choice) == Some(asked) {
        Ok(())
    } else {
        Err("Wrong seat".into())
    }
}

/// Whether a rule chose who answers. Their answer is the only way on: they
/// cannot call off an action that belongs to somebody else.
pub fn put_to_seats(pause: &Value) -> bool {
    asked(pause).is_some() || pause["chosen"] == true
}

/// A seat that a rule chose picks one of the answers it was given.
pub fn require_answer(pause: &Value, choice: &Value) -> Result<(), String> {
    let options = pause["options"].as_array().filter(|rows| !rows.is_empty());
    let Some(options) = options.filter(|_| put_to_seats(pause)) else {
        return Ok(());
    };
    let picked = choice.get("option").unwrap_or(choice);
    if options.iter().any(|row| row["id"] == *picked) {
        Ok(())
    } else {
        Err("Unknown option".into())
    }
}

/// Whether this seat still has to answer. `None` when no rule chose who answers.
pub fn waits_for(pause: &Value, seat: &str) -> Option<bool> {
    if let Some(asked) = asked(pause) {
        return Some(asked == seat);
    }
    (pause["chosen"] == true).then(|| {
        let listed = pause["participants"].as_array();
        listed.is_some_and(|seats| seats.iter().any(|name| name == seat))
            && pause["answers"][seat].is_null()
    })
}

/// What an action says while a question is with somebody else.
pub fn waiting(pause: &Value, seat: &str, seats: &Value) -> Option<String> {
    if waits_for(pause, seat)? {
        return None;
    }
    let Some(asked) = asked(pause) else {
        return Some("Waiting for the other seats".into());
    };
    Some(format!("Waiting for {} to answer", named(seats, asked)))
}

/// The name of a seat among those at the table.
pub fn named(seats: &Value, seat: &str) -> String {
    let mut rows = seats.as_array().into_iter().flatten();
    let found = rows.find(|row| row["id"] == seat);
    let name = found.and_then(|row| row["name"].as_str());
    name.unwrap_or(seat).to_string()
}

/// Take out what a question shows only to the seats it was put to: the answers
/// it offers, and what others have answered so far. Who has answered stays.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            for key in ["pause", "waiting"] {
                let Some(pause) = map.get_mut(key) else {
                    continue;
                };
                let Some(mine) = waits_for(pause, seat) else {
                    continue;
                };
                if !mine {
                    pause["options"] = json!([]);
                    pause["handles"] = json!([]);
                }
                for (name, given) in pause
                    .get_mut("answers")
                    .and_then(Value::as_object_mut)
                    .into_iter()
                    .flatten()
                {
                    if name != seat {
                        *given = json!(true);
                    }
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

/// The seats in a ledger that gave this answer, or every one that was asked.
pub fn gave<'a>(ledger: &'a Value, answer: &Value) -> Vec<&'a str> {
    ledger
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, given)| {
            let listed = given.as_array().is_some_and(|ids| ids.contains(answer));
            answer.is_null() || *given == answer || listed
        })
        .map(|(seat, _)| seat.as_str())
        .collect()
}

/// The question a step or a sum reads the answers of.
pub fn read(node: &Value) -> Option<&str> {
    node["asked"].as_str()
}

type Faults = Vec<(String, &'static str)>;

/// What is wrong with the `ask` on a step, and where.
pub fn faults(step: &Value) -> Faults {
    let ask = &step["ask"];
    let mut out = Faults::new();
    let mut fault = |field: &str, text: &'static str| out.push((format!("ask{field}"), text));
    let Some(map) = ask.as_object() else {
        fault("", "say which seat is asked");
        return out;
    };
    for key in map.keys().filter(|key| !ASK_KEYS.contains(&key.as_str())) {
        fault(&format!(".{key}"), "a question has no such field");
    }
    let who = ask["who"].as_str().unwrap_or("");
    if !seats::WHO.contains(&who) {
        fault(".who", "choose which seat is asked");
    }
    let options = step["options"].as_array();
    let offered = |id: &Value| options.is_some_and(|rows| rows.iter().any(|row| row["id"] == *id));
    if !ask["none"].is_null() && !offered(&ask["none"]) {
        fault(".none", "choose one of this question's answers");
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("", "name this question so later steps can read its answers");
    }
    for key in ["participant", "participants", "external"] {
        if !step[key].is_null() {
            fault(
                "",
                "a question is put to chosen seats, named seats or the GM, not two of them",
            );
        }
    }
    // Sealed answers are worked out for each seat on its own.
    if seats::several(who) && step["sealed"].is_null() {
        let own = |row: &Value| !row["when"].is_null() || !row["each"].is_null();
        if !step["write"].is_null() || options.is_some_and(|rows| rows.iter().any(own)) {
            fault(
                "",
                "several seats asked together all get the same answers to pick from",
            );
        }
    }
    out
}

/// What is wrong with reading the answers of a question, if anything.
pub fn unread(node: &Value, known: &BTreeMap<String, String>) -> Option<&'static str> {
    let question = read(node).unwrap_or("");
    (!known.contains_key(&ledger(question)))
        .then_some("choose a question an earlier step asked of another seat")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_is_answered_by_the_seat_it_was_put_to() {
        let pause = json!({"asked": "bo"});
        let said = |actor: &str| require_seat(&pause, &json!({"actor": actor}), &Value::Null);
        assert!(said("bo").is_ok());
        assert!(said("ada").is_err());
        assert!(said("").is_err(), "an answer says whose it is");
        let two = json!({"actor": "ada"});
        assert!(require_seat(&pause, &json!({"actor": "bo"}), &two).is_err());
        assert!(require_seat(&json!({}), &json!({}), &Value::Null).is_ok());
    }

    #[test]
    fn what_a_seat_answered_stays_with_it_until_all_have() {
        let mut seen = json!({"pending": {"session": {"pause": {
            "chosen": true, "participants": ["ada", "bo", "cy"],
            "options": [{"id": "yes"}], "handles": ["yes"],
            "answers": {"ada": "yes", "bo": "no"}}}}});
        let mut cy = seen.clone();
        hide(&mut cy, "cy");
        let pause = &cy["pending"]["session"]["pause"];
        assert_eq!(pause["answers"], json!({"ada": true, "bo": true}));
        assert_eq!(pause["options"], json!([{"id": "yes"}]));
        hide(&mut seen, "ada");
        let pause = &seen["pending"]["session"]["pause"];
        assert_eq!(pause["answers"], json!({"ada": "yes", "bo": true}));
        assert_eq!(pause["options"], json!([]));
    }

    #[test]
    fn answers_are_read_by_what_was_given() {
        let ledger = json!({"ada": "yes", "bo": "no", "cy": "yes"});
        assert_eq!(gave(&ledger, &json!("yes")), ["ada", "cy"]);
        assert_eq!(gave(&ledger, &Value::Null).len(), 3);
        assert!(gave(&Value::Null, &Value::Null).is_empty());
    }

    #[test]
    fn a_question_that_cannot_be_put_says_why() {
        let at = |step: Value| -> Vec<String> {
            let found = faults(&step);
            found.into_iter().map(|(at, _)| at).collect()
        };
        let good = json!({"as": "vote", "options": [{"id": "yes"}],
            "ask": {"who": "next", "none": "yes"}});
        assert!(at(good.clone()).is_empty());
        let with = |field: &str, value: Value| {
            let mut step = good.clone();
            step["ask"][field] = value;
            step
        };
        assert_eq!(at(with("who", json!("ogre"))), ["ask.who"]);
        assert_eq!(at(with("none", json!("maybe"))), ["ask.none"]);
        assert_eq!(at(with("extra", json!(1))), ["ask.extra"]);
        let mut all = with("who", json!("others"));
        all["options"][0]["each"] = json!("dice");
        assert_eq!(at(all), ["ask"]);
    }
}
