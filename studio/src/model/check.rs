//! Scenario Check, knowledge projection, and grants.

use super::{Scenario, Studio};

pub(crate) fn scenario_knowledge(scene: &Scenario) -> serde_json::Value {
    serde_json::json!({
        "party": scene.sheets.iter().map(|sheet| serde_json::json!({"id": sheet.id})).collect::<Vec<_>>(),
        "npcs": scene.people.iter().map(|person| serde_json::json!({"id": person.id})).collect::<Vec<_>>(),
        "locations": scene.places.iter().map(|place| serde_json::json!({"id": place.id, "name": place.name})).collect::<Vec<_>>(),
        "facts": scene.facts.iter().map(|fact| serde_json::json!({
            "id": fact.id,
            "text": fact.text,
            "kind": if fact.gm_only { "gm_secret" } else { "world" },
            "known_by": fact.known_by.split(',').map(str::trim).filter(|part| !part.is_empty()).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "objectives": scene.aims.iter().map(|aim| serde_json::json!({
            "name": aim.name,
            "when": aim.when,
            "requires_fact": aim.requires_fact,
        })).collect::<Vec<_>>(),
    })
}

impl Studio {
    pub fn check_report(&self) -> String {
        let Some(scene) = self.open_scenario() else {
            return "Pick a scenario to check.".into();
        };
        let mut problems = Vec::new();
        if scene.places.iter().all(|p| p.id != scene.starting) {
            problems.push(format!(
                "the starting place {} is not on the board",
                scene.starting
            ));
        }
        for place in &scene.places {
            if place.name.trim().is_empty() {
                problems.push(format!("{} has no name", place.id));
            }
            for exit in &place.exits {
                if scene.places.iter().all(|other| &other.id != exit) {
                    problems.push(format!(
                        "{} lists a door to {exit}, which is not a place",
                        place.name
                    ));
                }
            }
        }
        for person in &scene.people {
            if person.name.trim().is_empty() {
                problems.push(format!("{} has no name", person.id));
            }
        }
        for item in &scene.items {
            if item.name.trim().is_empty() {
                problems.push(format!("{} has no name", item.id));
            }
        }
        let knowledge = scenario_knowledge(scene);
        let who = scene
            .sheets
            .first()
            .map(|sheet| sheet.id.as_str())
            .unwrap_or("");
        let player = enedi_core::knowledge::project(&knowledge, "player", who);
        let gm = enedi_core::knowledge::project(&knowledge, "gm", "gm");
        let spectator = enedi_core::knowledge::project(&knowledge, "spectator", "");
        if player["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|fact| fact.get("kind").and_then(|value| value.as_str()) == Some("gm_secret"))
        {
            problems.push("a GM secret is on the player view".into());
        }
        if spectator["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|fact| fact.get("kind").and_then(|value| value.as_str()) == Some("gm_secret"))
        {
            problems.push("a GM secret is on the spectator view".into());
        }
        if problems.is_empty() {
            let start = scene
                .places
                .iter()
                .find(|p| p.id == scene.starting)
                .map(|p| p.name.as_str())
                .unwrap_or(scene.starting.as_str());
            let hidden = gm["facts"].as_array().map(Vec::len).unwrap_or(0)
                - player["facts"].as_array().map(Vec::len).unwrap_or(0);
            format!(
                "{}: {} places. Starting place is {start}. Names and doors line up. The player view hides {hidden} facts the GM can read.",
                scene.title,
                scene.places.len()
            )
        } else {
            format!("{}: {}.", scene.title, problems.join("; "))
        }
    }

    /// Give one person a fact. A refused grant leaves the open scenario unchanged.
    pub fn grant_fact(
        &mut self,
        fact_id: &str,
        who: &str,
        by_seat: &str,
        by_who: &str,
    ) -> Result<(), String> {
        let Some(scene) = self.open_scenario() else {
            return Err("Pick a scenario before granting a fact.".into());
        };
        let knowledge = scenario_knowledge(scene);
        let next = enedi_core::knowledge::grant(&knowledge, fact_id, who, by_seat, by_who)?;
        let known = next["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row.get("id").and_then(|value| value.as_str()) == Some(fact_id))
            .and_then(|row| row.get("known_by"))
            .and_then(|value| value.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        let Some(scene) = self.open_scenario_mut() else {
            return Err("Pick a scenario before granting a fact.".into());
        };
        let Some(fact) = scene.facts.iter_mut().find(|fact| fact.id == fact_id) else {
            return Err(format!("{fact_id} is not a fact in this scenario."));
        };
        fact.known_by = known;
        self.dirty = true;
        Ok(())
    }
}
