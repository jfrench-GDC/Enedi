//! Things that really stand on somebody's table: a tower of blocks, a track of cards.
//!
//! The rules cannot see such a thing, so the book says what it takes to build it, who
//! looks after it, and when it has to be there. A `physical` step has people set it
//! up, stop with a note of how it stands, and say later whether it stands like that
//! again. A thing that does not is lost, and what needs it waits until the book's own
//! rule has it built anew. What people say here is their word, never a measurement.

use serde_json::{json, Map, Value};

pub const KEYS: [&str; 6] = ["do", "thing", "by", "agree", "prompt", "as"];
pub const DOES: [&str; 5] = ["set_up", "stop", "resume", "fall", "need"];
pub const PROP_KEYS: [&str; 5] = ["id", "label", "needs", "holds", "notes"];
pub const READY: &str = "ready";
pub const STOPPED: &str = "stopped";
pub const LOST: &str = "lost";
/// The most characters in the note of how a thing was left.
pub const MOST_WORDS: i64 = 300;
pub const MOST_NEEDS: usize = 20;

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn label(prop: &Value) -> &str {
    prop["label"]
        .as_str()
        .filter(|words| !words.trim().is_empty())
        .or(prop["id"].as_str())
        .unwrap_or("It")
}

pub fn find<'a>(document: &'a Value, id: &Value) -> Option<&'a Value> {
    rows(&document["props"]).find(|prop| prop["id"] == *id)
}

pub fn is_ready(held: &Value) -> bool {
    held["state"] == READY
}

/// What somebody is asked at one turn of the step.
pub fn asks(prop: &Value, held: &Value, does: &str, own: &str) -> String {
    let (what, own) = (label(prop), own.trim());
    let needs: Vec<&str> = rows(&prop["needs"]).filter_map(Value::as_str).collect();
    let left = held["as_left"].as_str().unwrap_or("").trim();
    let mut line = match does {
        "stop" => {
            format!("{what}: how does it stand now? Describe it so that it can be built again.")
        }
        "resume" => format!("{what}: does it stand as it was left?"),
        _ => format!("{what}: is it set up and ready?"),
    };
    if !own.is_empty() {
        line = own.to_string();
    }
    if does == "set_up" && !needs.is_empty() {
        line.push_str(&format!(" You need: {}.", needs.join(", ")));
    }
    if does == "resume" && !left.is_empty() {
        line.push_str(&format!(" It was left like this: \u{201c}{left}\u{201d}"));
    }
    line
}

/// What everybody can read about the things on the table.
pub fn lines(document: &Value, kept: &Value, name: impl Fn(&str) -> String) -> Vec<String> {
    rows(&document["props"])
        .filter_map(|prop| {
            let held = &kept[prop["id"].as_str()?];
            let what = label(prop);
            let keeper = held["by"].as_str().map(|by| match by {
                "gm" => "The GM".to_string(),
                by => name(by),
            });
            let keeper = keeper.map_or(String::new(), |by| format!(" {by} looks after it."));
            Some(match held["state"].as_str()? {
                READY => format!("{what} is ready.{keeper}"),
                STOPPED => {
                    let left = held["as_left"].as_str().unwrap_or("");
                    format!("{what} is put aside. \u{201c}{left}\u{201d}{keeper}")
                }
                _ => format!("{what} has to be built again.{keeper}"),
            })
        })
        .collect()
}

fn wait(prop: &Value, held: &Value) -> String {
    let what = label(prop);
    match held["state"].as_str() {
        Some(STOPPED) => format!("{what} is put aside. Set it up as it was left first"),
        Some(LOST) => format!("{what} has to be built again first"),
        _ => format!("{what} has to be set up first"),
    }
}

/// Whether this rule gets the thing back on the table.
fn mends(procedure: &Value, prop: &Value) -> bool {
    rows(&procedure["steps"]).any(|step| {
        step["op"] == "physical"
            && step["thing"] == prop["id"]
            && ["set_up", "resume"].iter().any(|does| step["do"] == *does)
    })
}

/// Why this action has to wait for something on somebody's table.
pub fn blocked(document: &Value, kept: &Value, procedure: &Value) -> Option<String> {
    for prop in rows(&document["props"]) {
        let held = &kept[prop["id"].as_str().unwrap_or("")];
        let needed = rows(&procedure["steps"]).any(|step| {
            step["op"] == "physical"
                && step["thing"] == prop["id"]
                && ["need", "stop"].iter().any(|does| step["do"] == *does)
        });
        // Before it is first set up nothing waits for it but what needs it.
        let held_up = prop["holds"] == true && held["state"].is_string();
        if (needed || held_up) && !is_ready(held) && !mends(procedure, prop) {
            return Some(wait(prop, held));
        }
        let resumes = rows(&procedure["steps"]).any(|step| {
            step["op"] == "physical" && step["thing"] == prop["id"] && step["do"] == "resume"
        });
        if resumes && held["state"] != STOPPED {
            return Some(format!("{} is not put aside", label(prop)));
        }
    }
    None
}

/// Why a step cannot go on now.
pub fn refused(prop: &Value, held: &Value, does: &str) -> Result<(), String> {
    match does {
        "need" | "stop" if !is_ready(held) => Err(wait(prop, held)),
        "resume" if held["state"] != STOPPED => Err(format!("{} is not put aside", label(prop))),
        _ => Ok(()),
    }
}

/// The line that the table hears when a thing changes.
pub fn told(event: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    let said = event.get("payload").filter(|said| said.is_object())?;
    let what = said["label"].as_str()?;
    let by = said["by"].as_str().map_or(String::new(), |by| match by {
        "gm" => " The GM says so.".into(),
        by => format!(" {} says so.", name(by)),
    });
    Some(match said["state"].as_str() {
        Some(READY) => format!("{what} is ready.{by}"),
        Some(STOPPED) => format!("{what} is put aside as it stands.{by}"),
        Some(LOST) => format!("{what} does not stand any more.{by}"),
        _ => format!("{what} is not ready yet.{by}"),
    })
}

/// What is wrong with a `physical` step, and where.
pub fn faults(step: &Value, known: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let does = step["do"].as_str().unwrap_or("");
    if !DOES.contains(&does) {
        out.push(("do", "choose what happens to the thing"));
    }
    if !known {
        out.push(("thing", "choose a thing of this book"));
    }
    for key in ["by", "agree"] {
        let who = step[key]["who"].as_str().unwrap_or("");
        let gm = who == crate::table_talk::GM;
        if step[key].is_null() || (gm && !(key == "by" && does == "stop")) {
            continue;
        }
        if gm {
            out.push((
                "by",
                "the GM\u{2019}s desk takes no words, so a player describes it",
            ));
        } else if !crate::seats::WHO.contains(&who) {
            out.push((key, "choose which seats are asked"));
        }
    }
    out
}

/// What is wrong with the things of a book, and where.
pub fn prop_faults(document: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut named = vec![];
    for (at, prop) in rows(&document["props"]).enumerate() {
        let mut fault = |field: &str, text: &str| {
            out.push((format!("props.{at}.{field}"), text.to_string()));
        };
        let id = prop["id"].as_str().unwrap_or("");
        if id.is_empty() || named.contains(&id) {
            fault("id", "give this thing a name of its own");
        }
        named.push(id);
        for key in prop.as_object().into_iter().flat_map(Map::keys) {
            if !PROP_KEYS.contains(&key.as_str()) {
                fault(key, "a thing on the table has no such setting");
            }
        }
        let listed = prop["needs"].is_null()
            || rows(&prop["needs"]).count() <= MOST_NEEDS
                && (prop["needs"].as_array()).is_some_and(|all| all.iter().all(Value::is_string));
        if !listed {
            fault("needs", "list what it takes, at most 20 things");
        }
        if !prop["holds"].is_null() && !prop["holds"].is_boolean() {
            fault("holds", "this is on or off");
        }
        // Once it is put aside or lost, the game needs a way on.
        let all = || rows(&document["procedures"]);
        let does = |what: &str| {
            crate::table_talk::any_step(document, |step| {
                step["op"] == "physical" && step["thing"] == prop["id"] && step["do"] == what
            })
        };
        if (does("need") || does("resume") || does("fall")) && !does("set_up") {
            fault(
                "id",
                "no action sets this up, so what needs it could never be played",
            );
        } else if (does("stop") || does("fall") || prop["holds"] == true)
            && !all().any(|row| row["player_action"] == true && mends(row, prop))
        {
            fault("id", "give the players an action that sets this up again");
        }
    }
    out
}

/// A record of how a thing stands from now on.
pub fn record(held: &Value, state: &str, by: &str, as_left: &Value) -> Value {
    let mut row = json!({"state": state, "by": by});
    let left = match as_left.is_null() {
        true => &held["as_left"],
        false => as_left,
    };
    if state != READY && !left.is_null() {
        row["as_left"] = left.clone();
    }
    row
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_needs_a_thing_waits_and_what_mends_it_does_not() {
        let step = |does: &str| json!({"op": "physical", "do": does, "thing": "tower"});
        let (pull, build) = (
            json!({"steps": [step("need")]}),
            json!({"steps": [step("set_up")]}),
        );
        let other = json!({"steps": []});
        for (holds, state, waits) in [
            (false, json!({}), [true, false, false]),
            (false, json!({"tower": {"state": "ready"}}), [false; 3]),
            (
                false,
                json!({"tower": {"state": "lost"}}),
                [true, false, false],
            ),
            (
                true,
                json!({"tower": {"state": "lost"}}),
                [true, false, true],
            ),
            (true, json!({}), [true, false, false]),
        ] {
            let book = json!({"props": [{"id": "tower", "holds": holds}]});
            let found = [&pull, &build, &other].map(|row| blocked(&book, &state, row).is_some());
            assert_eq!(found, waits, "{holds} {state}");
        }
    }
}
