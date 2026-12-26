//! Scenario knowledge, objectives, and who may hear a fact.
//!
//! A player or spectator sees a world fact only after that seat has learned it.
//! A GM secret stays off those views, including after a grant. A learned secret
//! can still open an objective. A refused grant leaves the document unchanged.

use serde_json::{json, Value};

/// Facts, aims, and places one seat may read.
pub fn project(document: &Value, seat: &str, who: &str) -> Value {
    let gm = seat == "gm";
    let facts = visible_facts(document, gm, who);
    let known = learned_ids(document, gm, who);
    json!({
        "seat": seat,
        "who": who,
        "facts": facts,
        "learned": known,
        "objectives": visible_objectives(document, gm, &known),
        "places": visible_places(document, gm, who),
    })
}

/// Give one person a fact. A player cannot grant a secret or a fact they have not learned.
/// An AI seat cannot grant a fact. A refused grant leaves the document unchanged.
pub fn grant(
    document: &Value,
    fact_id: &str,
    who: &str,
    by_seat: &str,
    by_who: &str,
) -> Result<Value, String> {
    if by_seat == "ai" {
        return Err("An AI seat cannot grant a fact.".into());
    }
    let mut next = document.clone();
    let people = person_ids(&next);
    if !people.iter().any(|id| id == who) {
        return Err(format!("{who} is not a person in this scenario."));
    }
    let facts = next
        .get_mut("facts")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "This scenario has no facts.".to_string())?;
    let Some(fact) = facts
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(fact_id))
    else {
        return Err(format!("{fact_id} is not a fact in this scenario."));
    };
    let secret = fact_secret(fact);
    if by_seat != "gm" {
        if secret {
            return Err("A player cannot grant a GM secret.".into());
        }
        if !knows(fact, by_who) {
            return Err("A player can grant only a fact that seat already knows.".into());
        }
    }
    let known = fact
        .as_object_mut()
        .ok_or_else(|| "That fact is not an object.".to_string())?
        .entry("known_by")
        .or_insert_with(|| json!([]));
    let list = known
        .as_array_mut()
        .ok_or_else(|| "known_by must be a list of people.".to_string())?;
    if !list.iter().any(|row| row.as_str() == Some(who)) {
        list.push(json!(who));
    }
    Ok(next)
}

fn visible_facts(document: &Value, gm: bool, who: &str) -> Vec<Value> {
    document
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|fact| gm || (!fact_secret(fact) && knows(fact, who)))
        .cloned()
        .collect()
}

fn learned_ids(document: &Value, gm: bool, who: &str) -> Vec<String> {
    document
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|fact| gm || knows(fact, who))
        .filter_map(|fact| fact.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn visible_objectives(document: &Value, gm: bool, known: &[String]) -> Vec<Value> {
    let rows = document
        .get("objectives")
        .or_else(|| document.get("aims"))
        .and_then(Value::as_array);
    rows.into_iter()
        .flatten()
        .filter(|aim| {
            if gm {
                return true;
            }
            let when = aim.get("when").and_then(Value::as_str).unwrap_or("start");
            if when == "noticed" {
                return false;
            }
            let required = aim
                .get("requires_fact")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            required.is_empty() || known.iter().any(|id| id == required)
        })
        .cloned()
        .collect()
}

fn visible_places(document: &Value, gm: bool, who: &str) -> Vec<Value> {
    let known = known_places(document, who);
    document
        .get("locations")
        .or_else(|| document.get("places"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|place| {
            if gm {
                return true;
            }
            let id = place.get("id").and_then(Value::as_str).unwrap_or("");
            known.iter().any(|seen| seen == id)
        })
        .cloned()
        .collect()
}

fn known_places(document: &Value, who: &str) -> Vec<String> {
    let party = document
        .get("party")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(who));
    party
        .and_then(|row| row.get("known_places"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}

fn person_ids(document: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    for key in ["party", "npcs", "people"] {
        if let Some(rows) = document.get(key).and_then(Value::as_array) {
            for row in rows {
                if let Some(id) = row.get("id").and_then(Value::as_str) {
                    ids.push(id.to_string());
                }
            }
        }
    }
    ids
}

/// A player or spectator sees a world fact only after that person has learned it.
/// A GM secret stays hidden. Missing `known_by` means nobody has learned it.
pub fn visible_fact(fact: &Value, who: &str) -> bool {
    !fact_secret(fact) && knows(fact, who)
}

/// A learned secret stays off the player view and can still open an objective.
pub fn learned(fact: &Value, who: &str) -> bool {
    knows(fact, who)
}

fn fact_secret(fact: &Value) -> bool {
    fact.get("kind").and_then(Value::as_str) == Some("gm_secret")
        || fact.get("gm_only").and_then(Value::as_bool) == Some(true)
}

fn knows(fact: &Value, who: &str) -> bool {
    match fact.get("known_by") {
        Some(Value::Array(rows)) => rows.iter().any(|row| row.as_str() == Some(who)),
        Some(Value::String(text)) => text.split(',').any(|part| part.trim() == who),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn town() -> Value {
        json!({
            "party": [{"id": "ada", "known_places": ["square"]}],
            "npcs": [{"id": "bram"}],
            "locations": [
                {"id": "square", "name": "Square"},
                {"id": "cellar", "name": "Cellar"}
            ],
            "facts": [
                {"id": "bell", "text": "The bell is hung.", "kind": "world", "known_by": ["ada"]},
                {"id": "cache", "text": "The cache is under the dock.", "kind": "world", "known_by": []},
                {"id": "thief", "text": "Bram took the key.", "kind": "gm_secret", "known_by": []}
            ],
            "objectives": [
                {"name": "Find the bell", "when": "start"},
                {"name": "Open the cellar", "when": "noticed"},
                {"name": "Name the thief", "when": "start", "requires_fact": "thief"}
            ]
        })
    }

    #[test]
    fn a_player_sees_learned_facts_and_the_gm_sees_the_secret() {
        let doc = town();
        let player = project(&doc, "player", "ada");
        let ids: Vec<&str> = player["facts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["bell"]);
        assert_eq!(player["objectives"].as_array().unwrap().len(), 1);
        assert_eq!(player["learned"], json!(["bell"]));
        assert_eq!(player["places"].as_array().unwrap().len(), 1);
        let gm = project(&doc, "gm", "gm");
        assert_eq!(gm["facts"].as_array().unwrap().len(), 3);
        assert_eq!(gm["objectives"].as_array().unwrap().len(), 3);
        let spectator = project(&doc, "spectator", "");
        assert!(spectator["facts"].as_array().unwrap().is_empty());
        assert_eq!(doc["facts"][2]["known_by"], json!([]));
    }

    #[test]
    fn an_unauthorised_grant_leaves_knowledge_unchanged() {
        let doc = town();
        let refused = grant(&doc, "thief", "ada", "player", "ada").unwrap_err();
        assert!(refused.contains("GM secret"), "{refused}");
        let unknown = grant(&doc, "cache", "ada", "player", "ada").unwrap_err();
        assert!(unknown.contains("already knows"), "{unknown}");
        assert_eq!(doc["facts"][1]["known_by"], json!([]));
        let learned = grant(&doc, "bell", "bram", "player", "ada").unwrap();
        assert_eq!(learned["facts"][0]["known_by"], json!(["ada", "bram"]));
        let ai = grant(&doc, "bell", "bram", "ai", "gm").unwrap_err();
        assert!(ai.contains("AI seat"), "{ai}");
        assert_eq!(doc["facts"][0]["known_by"], json!(["ada"]));
        let gm = grant(&doc, "thief", "ada", "gm", "gm").unwrap();
        assert_eq!(gm["facts"][2]["known_by"], json!(["ada"]));
        let after = project(&gm, "player", "ada");
        let names: Vec<&str> = after["objectives"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["name"].as_str())
            .collect();
        assert!(names.contains(&"Name the thief"));
        let ids: Vec<&str> = after["facts"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|row| row["id"].as_str())
            .collect();
        assert_eq!(ids, vec!["bell"]);
        assert!(!ids.contains(&"thief"));
    }

    #[test]
    fn live_visibility_hides_an_unlearned_fact_and_a_learned_secret() {
        let open = json!({"id": "bell", "kind": "world", "known_by": ["ada"]});
        let secret = json!({"id": "thief", "kind": "gm_secret", "known_by": ["ada"]});
        let unknown = json!({"id": "cache", "kind": "world"});
        assert!(visible_fact(&open, "ada"));
        assert!(!visible_fact(&open, "bram"));
        assert!(!visible_fact(&secret, "ada"));
        assert!(learned(&secret, "ada"));
        assert!(!visible_fact(&unknown, "ada"));
    }
}
