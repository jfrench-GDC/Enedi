//! What a player's typed line does at a table.
//!
//! The model is shown what this seat could press on its desk now and says which
//! of them the words ask for. The host then plays that as the player's own
//! press, so the rules decide what comes of it, and the model decides nothing
//! else. A line that asks for nothing on the desk changes nothing.

use serde_json::{json, Value};

use crate::native_desk::authored_panel;
use crate::scenario_play;
use crate::scene_graph::SceneGraph;
use crate::table_facts::{self, seat_name};

/// What the request for a choice starts with.
pub const ASKING: &str = "You match a player's typed words to the choices on their desk.";

const RULES: &str = "
- Pick the choice that the player says their character does, now. Go by meaning, not by the same words.
- Asking a person something is a choice only when a listed choice asks them the same thing.
- Pick 0 when the words are a greeting, small talk, a thought, a question about the scene, or an action that is not listed. When in doubt, pick 0.
- Never pick a choice because it would be wise or useful. The player must have asked for it.
- A choice marked \"not now\" may be picked when it is what the player tries.
- When the words hold several steps, take them in order. Going to a place comes before what the player does or asks there.
- Some steps may be done already. Pick the next one only if the words ask for it. When they ask for no more, pick 0.
- \"to\" is the number of the person the player speaks to, or 0 when they speak to nobody.

Answer with JSON only, in this form: {\"asks\": \"<what the player does next, in a few words>\", \"to\": <number>, \"choice\": <number>}";

/// Marks a choice that the same words have already played.
pub const DONE: &str = "already done";

/// One thing the seat could do.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub label: String,
    /// Why the table would refuse it now. Empty when it may be done.
    pub blocked: String,
    /// The host's operation, `scenario` or `submit`, and its command.
    pub op: &'static str,
    pub command: Value,
}

/// What the model made of a line.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Reading {
    /// An index into the choices.
    pub choice: Option<usize>,
    /// The id of the person spoken to.
    pub to: Option<String>,
}

fn text<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

fn rows<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    row[key].as_array().into_iter().flatten()
}

/// Everything this seat could do now, as its desk would show it.
pub fn choices(campaign: &Value, seat: &str, line: &str) -> Vec<Choice> {
    if seat.is_empty() || scenario_play::over(campaign) {
        return Vec::new();
    }
    let waiting = campaign.get("pending").is_some_and(|row| !row.is_null());
    // A line that only asks something moves nobody and strikes nobody.
    let asking = only_asks(line);
    let mut out = Vec::new();
    if !waiting && !asking {
        go_and_handle(campaign, seat, &mut out);
    }
    let desk = authored_panel(campaign, campaign, seat, "player");
    let doc = crate::seat_view::document_of(campaign);
    for row in rows(&desk, "actions") {
        let id = text(row, "id");
        // While a question is open, only its answers can be given.
        let answers = text(row, "blocked").is_empty() && id != "end-turn";
        let talk = rows(&doc, "procedures")
            .find(|rule| rule["id"] == id)
            .and_then(crate::offers::spoken_to)
            .is_some();
        if (waiting && !answers) || (asking && !talk && !waiting) || id == "cancel" {
            continue;
        }
        let command = |target: Option<&str>| {
            if id == "end-turn" {
                return json!({"type": "end_turn", "schema": 1, "actor": seat});
            }
            let mut command = json!({"type": "play", "schema": 1, "procedure": id,
                                     "actor": seat, "inputs": {}});
            if let Some(target) = target {
                command["target"] = json!(target);
            }
            if row["write"].is_i64() {
                command["text"] = json!(line);
            }
            command
        };
        let label = text(row, "label");
        let mut add = |label: String, target: Option<&str>| {
            out.push(Choice {
                label,
                blocked: text(row, "blocked").to_string(),
                op: "submit",
                command: command(target),
            });
        };
        let mut aimed = false;
        for target in rows(row, "targets") {
            aimed = true;
            let id = text(target, "id");
            let name = match text(target, "name") {
                "" => text(target, "label"),
                name => name,
            };
            add(format!("{label}, at {name}"), Some(id));
        }
        if !aimed {
            add(label.to_string(), None);
        }
    }
    out
}

/// Ways to go, and the things lying here.
fn go_and_handle(campaign: &Value, seat: &str, out: &mut Vec<Choice>) {
    let view = scenario_play::view(campaign, seat);
    let mut add = |label: String, blocked: String, command: Value| {
        out.push(Choice {
            label,
            blocked,
            op: "scenario",
            command,
        });
    };
    let place = &view["location"];
    for exit in rows(place, "exits") {
        // Only the number of a choice comes back, so the name tells nobody
        // where a way leads. It lets the words "to the bridge" find the bridge.
        let id = text(exit, "id");
        let shut = match (exit["locked"] == true, text(exit, "hint")) {
            (false, _) => String::new(),
            (true, "") => "That way is locked.".into(),
            (true, hint) => hint.into(),
        };
        add(
            format!("Go to {}", scenario_play::place_name(campaign, id)),
            shut,
            json!({"type": "move", "location": id}),
        );
    }
    for feature in rows(place, "features").filter(|row| row["found"] != true) {
        add(
            format!("Look closely at {}", text(feature, "name")),
            String::new(),
            json!({"type": "examine", "feature": feature["id"]}),
        );
    }
    for item in rows(&view, "items") {
        let name = text(item, "name");
        add(
            format!("Take {name}"),
            String::new(),
            json!({"type": "take", "item": item["id"]}),
        );
    }
    let unread = rows(&view, "items").chain(rows(&view, "held"));
    for item in unread.filter(|row| row["readable"] == true && text(row, "text").is_empty()) {
        add(
            format!("Read {}", text(item, "name")),
            String::new(),
            json!({"type": "read", "item": item["id"]}),
        );
    }
}

/// Whether the words themselves ask for one more step after those that are done.
/// The first step may be put in any words. A later one has to share a word with
/// its choice that no step before it had, so that a model which goes on
/// choosing does not walk the party on past where they said.
pub fn asks_for_more(line: &str, choice: &Choice, done: &[&Choice]) -> bool {
    let words = |words: &str| -> Vec<String> {
        words
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|word| word.chars().count() > 3)
            // "stones" and "stone" are one word here.
            .map(|word| word.trim_end_matches('s').to_string())
            .collect()
    };
    let spent: Vec<String> = done.iter().flat_map(|done| words(&done.label)).collect();
    let said = words(line);
    words(&choice.label)
        .iter()
        .any(|word| said.contains(word) && !spent.contains(word))
}

/// Whether every sentence of a line is a question.
fn only_asks(line: &str) -> bool {
    let sentences = crate::provider::split_sentences(line.trim());
    let mut said = sentences
        .iter()
        .map(|words| words.trim())
        .filter(|words| words.chars().any(char::is_alphanumeric))
        .peekable();
    said.peek().is_some() && said.all(|words| words.ends_with('?'))
}

/// The people here a line may be spoken to, by id.
pub fn people(campaign: &Value) -> Vec<(String, String)> {
    let graph = SceneGraph::of(campaign);
    let scene = graph.scene();
    graph
        .people()
        .into_iter()
        .filter(|id| scene.contains(*id) && graph.stands_here(id))
        .map(|id| (id.to_string(), graph.name(id).to_string()))
        .collect()
}

/// The one person here whom a line names, if it names just one.
pub fn addressed(people: &[(String, String)], line: &str) -> Option<String> {
    let line = line.to_lowercase();
    let words: Vec<&str> = line
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let mut named = people.iter().filter(|(_, name)| {
        let last = name.to_lowercase();
        let last = last.split_whitespace().last().unwrap_or("");
        last.len() > 2 && words.contains(&last)
    });
    let first = named.next()?;
    named.next().is_none().then(|| first.0.clone())
}

/// The question put to the model. `done` is what these words did already.
pub fn question(
    campaign: &Value,
    seat: &str,
    line: &str,
    choices: &[Choice],
    people: &[(String, String)],
    last_spoken_to: Option<&str>,
    done: &[String],
) -> Vec<Value> {
    let mut lines = vec![format!("{ASKING}{RULES}\n\nCHOICES\n0. None of these")];
    for (at, choice) in choices.iter().enumerate() {
        let now = match choice.blocked.as_str() {
            "" => String::new(),
            DONE => format!(" ({DONE})"),
            why => format!(" (not now: {why})"),
        };
        lines.push(format!("{}. {}{now}", at + 1, choice.label));
    }
    lines.push("\nPEOPLE HERE\n0. Nobody".into());
    for (at, (_, name)) in people.iter().enumerate() {
        lines.push(format!("{}. {name}", at + 1));
    }
    if let Some((_, name)) = people
        .iter()
        .find(|(id, _)| Some(id.as_str()) == last_spoken_to)
    {
        lines.push(format!("The player was last speaking to {name}."));
    }
    let here = campaign["current_location"].as_str().unwrap_or("");
    lines.push(format!(
        "\nThe player is {}, at {}.",
        seat_name(campaign, seat),
        scenario_play::place_name(campaign, here)
    ));
    if !done.is_empty() {
        lines.push(format!("ALREADY DONE for these words: {}", done.join(" ")));
    }
    vec![
        json!({"role": "system", "content": lines.join("\n")}),
        json!({"role": "user", "content": line}),
    ]
}

/// The form a local model is held to.
pub fn form(choices: usize, people: usize) -> Value {
    let whole = |most: usize| json!({"type": "integer", "enum": (0..=most).collect::<Vec<_>>()});
    json!({
        "type": "object",
        "properties": {"asks": {"type": "string"}, "to": whole(people), "choice": whole(choices)},
        "required": ["asks", "to", "choice"],
    })
}

/// Read what came back. Anything unclear is no choice.
pub fn reading(raw: &str, choices: usize, people: &[(String, String)]) -> Reading {
    let found = raw.rfind('}').and_then(|end| {
        let start = raw[..=end].find('{')?;
        serde_json::from_str::<Value>(&raw[start..=end]).ok()
    });
    let Some(found) = found else {
        return Reading::default();
    };
    let number = |key: &str, most: usize| {
        let row = &found[key];
        let at = row
            .as_u64()
            .or_else(|| row.as_str().and_then(|word| word.trim().parse().ok()))?;
        (1..=most as u64).contains(&at).then(|| at as usize - 1)
    };
    Reading {
        choice: number("choice", choices),
        to: number("to", people.len()).map(|at| people[at].0.clone()),
    }
}

/// Whom the players last spoke to here, by the topic they pressed.
pub fn last_spoken_to(campaign: &Value) -> Option<String> {
    table_facts::lately(campaign)
        .rev()
        .take_while(|entry| entry["moved"] != true)
        .map(|entry| text(entry, "with"))
        .find(|with| !with.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_that_is_not_a_choice_does_nothing() {
        let people = vec![("maren".to_string(), "Old Maren".to_string())];
        let read = |raw: &str| reading(raw, 3, &people);
        assert_eq!(read("I think they want to go."), Reading::default());
        assert_eq!(read("{\"choice\": 9, \"to\": 4}"), Reading::default());
        assert_eq!(read("{\"choice\": 0, \"to\": 0}"), Reading::default());
        let picked = read("```json\n{\"asks\": \"asks her\", \"to\": \"1\", \"choice\": 2}\n```");
        assert_eq!(picked.choice, Some(1));
        assert_eq!(picked.to.as_deref(), Some("maren"));
    }

    #[test]
    fn a_question_is_not_a_deed() {
        assert!(only_asks("Is the bridge safe? Who guards it?"));
        assert!(!only_asks("I walk to the bridge. Is it safe?"));
        assert!(!only_asks("..."));
    }

    #[test]
    fn a_later_step_needs_words_of_its_own() {
        let choice = |label: &str| Choice {
            label: label.into(),
            blocked: String::new(),
            op: "submit",
            command: Value::Null,
        };
        let more = |line: &str, next: &str, done: &[&str]| {
            let done: Vec<Choice> = done.iter().map(|label| choice(label)).collect();
            asks_for_more(line, &choice(next), &done.iter().collect::<Vec<_>>())
        };
        let cottage = "I walk over to the cottage.";
        assert!(!more(
            cottage,
            "Go to The Square",
            &["Go to Maren's Cottage"]
        ));
        let bridge = "I head for the bridge.";
        assert!(more(bridge, "Go to The Cold Bridge", &["Go to The Square"]));
        assert!(!more(
            bridge,
            "Go to The Hollow",
            &["Go to The Square", "Go to The Cold Bridge"]
        ));
        let ask = "I go back to the square and ask Maren for a warm hearthstone.";
        assert!(more(
            ask,
            "Ask for a hearthstone that is still warm",
            &["Go to The Square"]
        ));
        assert!(!more(
            "I hit Halven.",
            "Finesse, at Halven",
            &["Brawn, at Halven"]
        ));
    }

    #[test]
    fn a_name_in_the_line_says_who_is_spoken_to() {
        let people = vec![
            ("maren".to_string(), "Old Maren".to_string()),
            ("halven".to_string(), "Guard Halven".to_string()),
        ];
        let to = |line: &str| addressed(&people, line);
        assert_eq!(to("Maren, who is there?").as_deref(), Some("maren"));
        assert_eq!(to("I wave at Maren and Halven."), None);
        assert_eq!(to("I walk on."), None);
    }
}
