//! Claims: letting somebody object, and proving no more than was asked.
//!
//! What a player says is an ordinary answer, and nothing in the rules makes it
//! true. A `challenge` step gives other seats the chance to object before the
//! game goes on. It closes with the first objection, or once everyone has let
//! the claim stand. A `prove` step then holds the claim against what the player
//! really has: an answer that is still sealed, or cards an earlier step found.
//! The table learns whether the claim was true and, if the author wants it to,
//! the one thing that proves it. It never learns what else there was.

use serde_json::{json, Value};

/// Who gets to object: whoever is first, or each in turn.
pub const ORDERS: [&str; 2] = ["first", "turn"];
/// What the table is shown of a claim that was true.
pub const SHOWS: [&str; 2] = ["proof", "nothing"];
/// The answers a chance to object leaves behind.
pub const OBJECTED: &str = "objected";
pub const LET: &str = "let";

/// The words on the two buttons, where the author gives none.
pub const OBJECT: &str = "Challenge";
pub const PASS: &str = "Let it stand";

const STALE: &str = "That decision is no longer open";

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn int(node: &Value) -> i64 {
    node.as_i64().unwrap_or(0)
}

/// A new chance to object for these seats.
pub fn opened(step: &Value, seats: &[String]) -> Value {
    json!({
        "line": seats, "turn": step["order"] == "turn", "let": [], "by": null, "moves": 0,
        "yes": step["yes"].as_str().filter(|words| !words.is_empty()).unwrap_or(OBJECT),
        "no": step["no"].as_str().filter(|words| !words.is_empty()).unwrap_or(PASS),
    })
}

/// The seats that can still object.
pub fn waiting(window: &Value) -> Vec<&str> {
    if window["by"].is_string() {
        return vec![];
    }
    let open = rows(&window["line"])
        .filter(|seat| !rows(&window["let"]).any(|done| done == *seat))
        .filter_map(Value::as_str);
    match window["turn"] == true {
        true => open.take(1).collect(),
        false => open.collect(),
    }
}

/// Which moment a press belongs to. Where the first to object is heard, another
/// seat's answer does not take this one's away.
fn moment(window: &Value) -> i64 {
    match window["turn"] == true {
        true => int(&window["moves"]),
        false => 0,
    }
}

/// What a seat may press.
pub fn offers(pause: &Value, seat: &str, decision: &str) -> Vec<Value> {
    let window = &pause["window"];
    if !waiting(window).contains(&seat) {
        return vec![];
    }
    ["yes", "no"]
        .iter()
        .map(|press| {
            json!({"id": format!("answer-{decision}-s{}-{press}", moment(window)),
                "label": window[*press]})
        })
        .collect()
}

/// Take one press. Gives back what then stands, and the words the seat said.
pub fn take(window: &Value, seat: &str, choice: &Value) -> Result<(Value, Value), String> {
    if !waiting(window).contains(&seat) {
        return Err("Wrong seat".into());
    }
    if choice["at"].as_i64().is_some_and(|at| at != moment(window)) {
        return Err(STALE.into());
    }
    let mut next = window.clone();
    next["moves"] = json!(int(&window["moves"]) + 1);
    let does = choice["do"].as_str().or(choice["option"].as_str());
    match does {
        Some("yes") => next["by"] = json!(seat),
        Some("no") => {
            if let Some(done) = next["let"].as_array_mut() {
                done.push(json!(seat));
            }
        }
        _ => return Err("Unknown option".into()),
    }
    let said = window[does.unwrap_or("no")].clone();
    Ok((next, said))
}

/// What a stand-in does when an author tries a rule with nobody at the table.
pub fn stand_in(seat: &str, option: Option<&str>) -> Value {
    json!({"do": if option == Some("no") { "no" } else { "yes" }, "actor": seat})
}

fn known(node: &Value, names: &[&str]) -> bool {
    node.is_null() || node.as_str().is_some_and(|name| names.contains(&name))
}

/// What is wrong with a chance to object, and where.
pub fn faults(step: &Value) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name this so later steps can read who objected");
    }
    if !step["ask"].is_object() {
        fault("ask", "choose who can object");
    }
    if !known(&step["order"], &ORDERS) {
        fault("order", "choose whose objection counts");
    }
    for key in ["yes", "no"] {
        if !step[key].is_null() && !step[key].is_string() {
            fault(key, "write the words on the button");
        }
    }
    out
}

/// What is wrong with a proof, and where. `kept` says whether the question keeps
/// its answers sealed, and `found` whether an earlier step found these cards.
pub fn proof_faults(step: &Value, kept: bool, found: bool) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name the result so later steps can read it");
    }
    match (step["asked"].is_null(), step["picked"].is_null()) {
        (false, true) if !kept => fault("asked", "choose a question whose answers stay sealed"),
        (false, true) if step["is"].is_null() => fault("is", "say what the player claimed"),
        (true, false) if !found => fault("picked", "choose cards that an earlier step found"),
        (false, true) | (true, false) => {}
        _ => fault("asked", "choose what the claim is held against"),
    }
    if !known(&step["shows"], &SHOWS) {
        fault("shows", "choose what the table is shown");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(window: &Value, seat: &str, does: &str) -> Result<Value, String> {
        take(window, seat, &json!({ "do": does })).map(|(next, _)| next)
    }

    #[test]
    fn the_first_objection_closes_it_and_silence_does_too() {
        let seats = ["bo", "cy"].map(str::to_string);
        let open = opened(&json!({}), &seats);
        let after = press(&open, "cy", "no").unwrap();
        assert_eq!(waiting(&after), ["bo"]);
        assert!(press(&after, "cy", "yes").is_err());
        assert!(waiting(&press(&after, "bo", "no").unwrap()).is_empty());
        let caught = press(&open, "cy", "yes").unwrap();
        assert_eq!(caught["by"], "cy");
        assert!(press(&caught, "bo", "yes").is_err());
    }

    #[test]
    fn in_turn_nobody_objects_before_the_one_ahead_of_them() {
        let seats = ["bo", "cy"].map(str::to_string);
        let open = opened(&json!({"order": "turn"}), &seats);
        assert!(press(&open, "cy", "yes").is_err());
        let after = press(&open, "bo", "no").unwrap();
        assert_eq!(waiting(&after), ["cy"]);
        // A press made for the moment before does nothing now.
        assert!(take(&after, "cy", &json!({"do": "yes", "at": 0})).is_err());
    }
}
