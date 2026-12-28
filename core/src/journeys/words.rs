//! Plain sentences for requirements, used by offers and by the Studio.
use super::{Need, Who};
use serde_json::Value;

/// The author's name for an id in one of the document's lists.
pub(crate) fn label(doc: &Value, list: &str, id: &str) -> String {
    let at = |rows: Option<&Value>| {
        rows.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|row| row.get("label").or_else(|| row.get("name")))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    // A pile is named on its own page, next to the pile.
    if list == "zones" {
        if let Some(name) = doc["presents"]["studio_piles"][id].as_str() {
            return name.into();
        }
    }
    at(doc.pointer(&format!("/journeys/{list}")))
        .or_else(|| at(doc.get(list)))
        .unwrap_or_else(|| id.to_string())
}

/// What an unmet requirement asks for.
pub fn describe(doc: &Value, need: &Need) -> String {
    let whose = |who: &Who| match who {
        Who::Target => "The target needs",
        _ => "Needs",
    };
    match need {
        Need::Resource {
            resource,
            at_least,
            who,
            not,
        } => {
            let name = label(doc, "resources", resource);
            if *not {
                format!("Needs less than {at_least} {name}")
            } else {
                format!("{} {at_least} {name}", whose(who))
            }
        }
        Need::Clock {
            track,
            at_least,
            not,
        } => {
            let name = label(doc, "tracks", track);
            if *not {
                format!("{name} must be below {at_least}")
            } else {
                format!("{name} must reach {at_least}")
            }
        }
        // A fact this character has not learned is not named to them.
        Need::Fact { not, .. } => if *not {
            "You already know what this would tell you"
        } else {
            "You have not learned enough yet"
        }
        .into(),
        Need::Status { status, who, not } => {
            let name = label(doc, "conditions", status);
            if *not {
                format!("Not while {name}")
            } else {
                format!("{} {name}", whose(who))
            }
        }
        Need::Climate { climate, not } => {
            let name = label(doc, "climates", climate);
            if *not {
                format!("Not in {name}")
            } else {
                format!("Only in {name}")
            }
        }
        Need::Place { place, not } => {
            let name = label(doc, "places", place);
            if *not {
                format!("Not in {name}")
            } else {
                format!("Only in {name}")
            }
        }
        Need::Item { item, worn, not } => {
            let name = label(doc, "items", item);
            match (not, worn) {
                (true, _) => format!("Not while you have {name}"),
                (_, true) => format!("Equip {name} first"),
                _ => format!("Needs {name}"),
            }
        }
        Need::Tag { tag, worn, not } => match (not, worn) {
            (true, _) => format!("Not while you have something {tag}"),
            (_, true) => format!("Equip something {tag} first"),
            _ => format!("Needs something {tag}"),
        },
        Need::Reward { reward, not } => {
            let name = label(doc, "rewards", reward);
            if *not {
                format!("Not after {name}")
            } else {
                format!("Needs {name}")
            }
        }
        Need::Token {
            token,
            at_least,
            not,
        } => {
            let name = label(doc, "tokens", token);
            if *not {
                format!("Needs fewer than {at_least} {name}")
            } else {
                format!("Needs {at_least} {name}")
            }
        }
    }
}
