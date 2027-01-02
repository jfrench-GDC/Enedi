//! Whether everybody who is asked something at the table has somewhere to answer.
//!
//! An author may take any control off a page, and an action that nobody then starts is
//! their choice. A question that the rules wait for is not: without its control the
//! game would stop there. A book with such a question is not published, and the
//! problem names the question and the control that answers it.

use crate::diagnostic::{Diagnostic, Repair};
use serde_json::{Map, Value};

/// The code that Studio looks up to offer the repair.
pub const NO_CONTROL: &str = "NO_ANSWER_CONTROL";
/// The controls that answer a question of the rules. Either will do.
pub const ANSWERS: [&str; 2] = ["authored_actions", "actions"];

/// Whether a page set shows one of these controls.
pub fn shows(zones: &Map<String, Value>, controls: &[&str]) -> bool {
    zones.iter().any(|(zone, items)| {
        zone != "off"
            && (items.as_array().into_iter().flatten())
                .any(|item| controls.iter().any(|control| item == control))
    })
}

/// Whether the game waits for a player at this step.
fn waits(step: &Value) -> bool {
    let for_gm = |who: &Value| who == "gm";
    match step["op"].as_str().unwrap_or("") {
        "choice" => !for_gm(&step["participant"]),
        "observe" => !for_gm(&step["by"]["who"]) || step["agree"].is_object(),
        "launch" => matches!(step["do"].as_str(), None | Some("push")),
        "sketch" => step["do"] != "count",
        "physical" => ["set_up", "stop", "resume"]
            .iter()
            .any(|does| step["do"] == *does),
        "select" | "recheck" => true,
        "pay" => step["ways"].as_array().is_some_and(|ways| ways.len() > 1) || step["may"] == true,
        "wait" => step["optional"] != true,
        _ => false,
    }
}

fn first_question(node: &Value) -> Option<&Value> {
    match node {
        Value::Array(rows) => rows.iter().find_map(first_question),
        Value::Object(map) if waits(node) => Some(node).filter(|_| !map.is_empty()),
        Value::Object(map) => map.values().find_map(first_question),
        _ => None,
    }
}

/// The first question of each action that no page of the players can answer.
pub fn unanswered(procedures: &Value, layout: &Value) -> Vec<Diagnostic> {
    let Some(zones) = layout["player"]
        .as_object()
        .filter(|zones| !zones.is_empty())
    else {
        return vec![];
    };
    if shows(zones, &ANSWERS) {
        return vec![];
    }
    let rows = procedures["procedures"].as_array().into_iter().flatten();
    rows.filter_map(|procedure| {
        let question = first_question(&procedure["steps"])?;
        let words = |node: &Value| node.as_str().map(str::trim).unwrap_or("").to_string();
        let label = match words(&procedure["label"]) {
            label if label.is_empty() => words(&procedure["id"]),
            label => label,
        };
        let asks = match words(&question["prompt"]) {
            prompt if prompt.is_empty() => "a question".to_string(),
            prompt => format!("\u{201c}{prompt}\u{201d}"),
        };
        let message = format!("{label} asks {asks}, and no page of the players can answer it");
        let mut found = Diagnostic::error("/layout/player", NO_CONTROL, message);
        found.repair = Repair::Advice("Put Actions back on a page of the players.".into());
        Some(found)
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_question_that_the_rules_wait_for_needs_its_control() {
        let asked = |step: Value, player: Value| {
            let rules = json!({"procedures": [{"id": "ask", "label": "Ask",
                "steps": [{"op": "branch", "then": [step]}]}]});
            unanswered(&rules, &json!({ "player": player })).len()
        };
        let off = json!({"play": ["scene"], "off": ["actions"]});
        let ask = json!({"op": "choice", "prompt": "Keep it?"});
        assert_eq!(asked(ask.clone(), off.clone()), 1);
        for control in ANSWERS {
            assert_eq!(asked(ask.clone(), json!({"hero": [control]})), 0);
        }
        assert_eq!(asked(ask, json!({})), 0);
        for (step, count) in [
            (json!({"op": "choice", "participant": "gm"}), 0),
            (json!({"op": "wait", "optional": true}), 0),
            (json!({"op": "wait"}), 1),
            (json!({"op": "launch", "do": "count"}), 0),
            (json!({"op": "launch"}), 1),
            (json!({"op": "observe", "by": {"who": "gm"}}), 0),
            (
                json!({"op": "observe", "by": {"who": "gm"}, "agree": {"who": "others"}}),
                1,
            ),
            (json!({"op": "pay", "ways": [{}]}), 0),
            (json!({"op": "pay", "ways": [{}, {}]}), 1),
            (json!({"op": "adjust"}), 0),
        ] {
            assert_eq!(asked(step.clone(), off.clone()), count, "{step}");
        }
    }
}
