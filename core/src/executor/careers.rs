//! Playing a career, what it teaches, and getting better by doing.
use super::*;
use crate::careers;
use crate::journeys::state::Table;
use crate::journeys::Journeys;

impl Runner {
    pub(super) fn op_career(
        &mut self,
        book: &Journeys,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let actor = json_str(&self.top().map["actor"]);
        let who = crate::body::called(&self.journey, &actor);
        let label = careers::career(book, id).map_or("", |row| &row.label);
        match step["part"].as_str().unwrap_or("") {
            "join" => {
                careers::join(&mut self.journey, &actor, id);
                self.tell(&format!("{who}: {label}"));
            }
            "term" => {
                let checked = step["checked"] == true;
                let well = !checked || self.top().map["locals"]["success"] == true;
                careers::serve(&mut self.journey, &actor, id, well);
            }
            "leave" => {
                careers::leave(&mut self.journey, &actor, false);
                self.tell(&format!("{who} leaves: {label}"));
            }
            "take" => careers::take(&mut self.journey, &actor, id),
            "learn" => careers::learned(&mut self.journey, &actor, id),
            other => return Err(format!("unknown career step {other}")),
        }
        Ok("next")
    }

    /// Mark an attempt by how hard it was for this character today.
    pub(super) fn mark_attempt(
        &mut self,
        book: &Journeys,
        actor: &str,
        id: &str,
        at: Option<i64>,
        facing: &str,
    ) {
        let Some(study) = careers::study(book, id) else {
            return;
        };
        // The check beside this knows what it asked for, unless the author says.
        let asked = self.capture("check".into()).ok();
        let asked = asked.and_then(|cap| cap.get("against").and_then(i64_of));
        let hard = at.or(asked).unwrap_or(0);
        let over = hard - Table::amount(self, &study.ability, actor);
        let from = format!("{}/{facing}", json_str(&self.top().map["id"]));
        let level = careers::mark(book, &mut self.journey, actor, id, over, &from);
        if let Some(level) = level {
            self.tell(&format!("{}: {level}", study.deed.label));
        }
    }

    pub(super) fn dismiss(&mut self, actor: &str) {
        let was = careers::path(&self.journey, actor).now;
        if !careers::leave(&mut self.journey, actor, true) {
            return;
        }
        let label = self.book.as_ref();
        let label = label.and_then(|book| Some(careers::career(book, &was)?.label.clone()));
        let who = crate::body::called(&self.journey, actor);
        self.tell(&format!("{who} is dismissed: {}", label.unwrap_or(was)));
    }
}
