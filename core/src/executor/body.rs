//! Playing injuries, death and whoever comes after.
use super::*;
use crate::body::{self, Life};
use crate::journeys::state::{self, Table};
use crate::journeys::Journeys;

impl Runner {
    /// A blow took this much from somebody seated. It lands somewhere.
    pub(super) fn land_blow(&mut self, book: &Journeys, who: &str, resource: &str, amount: i64) {
        let health = book.body.as_ref().is_some_and(|row| row.health == resource);
        let seated = state::party(&self.journey).iter().any(|one| one == who);
        let chances = body::chances(book);
        if !health || !seated || amount < 1 || chances < 1 {
            return;
        }
        let drawn = match chances {
            1 => 0,
            _ => self.rng.index(chances),
        };
        let Some(spot) = body::struck(book, drawn) else {
            return;
        };
        match body::leaves(spot, amount) {
            Some(injury) => self.injure(book, who, injury, &spot.id),
            None => self.tell(&format!(
                "{} is hit: {}",
                body::called(&self.journey, who),
                spot.label
            )),
        }
    }

    pub(super) fn injure(&mut self, book: &Journeys, who: &str, injury: &str, spot: &str) {
        if body::life(&self.journey, who) == Life::Dead {
            return;
        }
        body::wound(&mut self.journey, who, injury, spot);
        if let Some(row) = body::wounds(&self.journey, who).last() {
            let who = body::called(&self.journey, who);
            self.tell(&format!("{who} is hurt: {}", body::name(book, row)));
        }
    }

    /// Whether this number is the health of somebody dead, which nothing moves.
    pub(super) fn past_healing(&self, book: &Journeys, who: &str, resource: &str) -> bool {
        book.body.as_ref().is_some_and(|row| row.health == resource)
            && body::life(&self.journey, who) == Life::Dead
    }

    /// Somebody's health moved. Out of it they are dying or dead, and with some
    /// again they are well. Returns whether these rules decide it at all.
    pub(super) fn life_moves(
        &mut self,
        book: &Journeys,
        who: &str,
        resource: &str,
        floor: i64,
    ) -> bool {
        let Some(row) = book.body.as_ref().filter(|row| row.health == resource) else {
            return false;
        };
        if !state::party(&self.journey).iter().any(|one| one == who) {
            return false;
        }
        let out = Table::amount(self, resource, who) <= floor;
        match (body::life(&self.journey, who), out) {
            (Life::Well, true) if row.turns > 0 => {
                body::set_life(&mut self.journey, who, Life::Dying(row.turns));
                let name = body::called(&self.journey, who);
                self.tell(&format!("{name} is dying"));
            }
            (Life::Well, true) => self.die(book, who),
            (Life::Dying(_) | Life::Helped, false) => {
                body::set_life(&mut self.journey, who, Life::Well);
            }
            _ => {}
        }
        true
    }

    pub(super) fn die(&mut self, book: &Journeys, who: &str) {
        let Some(row) = book.body.as_ref() else {
            return;
        };
        if body::life(&self.journey, who) == Life::Dead {
            return;
        }
        body::set_life(&mut self.journey, who, Life::Dead);
        let name = body::called(&self.journey, who);
        self.tell(&format!("{name} is dead"));
        self.tell(&row.says);
        // The party is lost once nobody is left, and nobody can follow.
        let lost = book.fight.as_ref().and_then(|fight| fight.defeat.as_ref());
        let Some(lost) = lost.filter(|lost| lost.resource == row.health) else {
            return;
        };
        let party = state::party(&self.journey);
        let gone = |one: &String| {
            body::life(&self.journey, one) == Life::Dead && body::heirs(book, self, one).is_empty()
        };
        if party.iter().all(gone) {
            self.finish("lost");
            self.tell(&lost.says);
        }
    }

    /// A turn ended, and the dying have one fewer.
    pub(super) fn life_ebbs(&mut self, book: &Journeys, who: &str) {
        match body::life(&self.journey, who) {
            Life::Dying(turns) if turns > 1 => {
                body::set_life(&mut self.journey, who, Life::Dying(turns - 1));
            }
            Life::Dying(_) => self.die(book, who),
            _ => {}
        }
    }

    pub(super) fn op_body(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
    ) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        let names = |runner: &Self, rows: Vec<String>| -> Vec<(String, String)> {
            let name = |one: &String| body::called(&runner.journey, one);
            rows.iter().map(|one| (one.clone(), name(one))).collect()
        };
        let wait = |done: bool| Ok(if done { "next" } else { "wait" });
        match step["part"].as_str().unwrap_or("") {
            "injury" => {
                let injury = step["injury"].as_str().unwrap_or("");
                let rows = body::tended(book, &self.journey, &actor, injury);
                let options: Vec<(String, String)> = rows
                    .iter()
                    .map(|(one, wound)| {
                        let whose = body::called(&self.journey, one);
                        let label = format!("{whose}: {}", body::name(book, wound));
                        (format!("{}/{one}", wound.id), label)
                    })
                    .collect();
                wait(self.choose_one("whom", "Which injury do you tend?", &options)?)
            }
            "mend" => {
                let whom = self.heard("whom");
                let (id, one) = whom.split_once('/').ok_or("That injury is gone")?;
                let id = id.parse().map_err(|_| "That injury is gone")?;
                body::mend(book, &mut self.journey, one, id);
                Ok("next")
            }
            part @ ("dying" | "dead") => {
                let rows = body::fallen(book, &self.journey, &actor, part == "dead");
                let options = names(self, rows);
                let asks = match part {
                    "dead" => "Whom do you bring back?",
                    _ => "Whom do you help?",
                };
                wait(self.choose_one("whom", asks, &options)?)
            }
            "help" => {
                let whom = self.heard("whom");
                body::set_life(&mut self.journey, &whom, Life::Helped);
                let name = body::called(&self.journey, &whom);
                self.tell(&format!("{name} is no longer dying"));
                Ok("next")
            }
            "revive" => {
                let whom = self.heard("whom");
                let row = book.body.as_ref().ok_or("Nobody can be brought back")?;
                body::set_life(&mut self.journey, &whom, Life::Well);
                self.set_number(&row.health, &whom, row.rises)?;
                let name = body::called(&self.journey, &whom);
                self.tell(&format!("{name} lives again"));
                Ok("next")
            }
            "heir" => {
                let rows = body::heirs(book, self, &actor).into_iter();
                let options: Vec<(String, String)> = rows
                    .map(|row| (row.id.clone(), row.label.clone()))
                    .collect();
                if options.is_empty() {
                    return Err("Nobody can follow".into());
                }
                wait(self.choose_one("heir", "Who follows?", &options)?)
            }
            "name" => self.op_choice(&json!({"op": "choice", "as": "name", "type": "text",
                "prompt": "What are they called?", "write": body::NAME})),
            "follow" => {
                self.hand_down(book, &actor)?;
                Ok("next")
            }
            other => Err(format!("unknown body step {other}")),
        }
    }

    fn set_number(&mut self, resource: &str, who: &str, to: i64) -> Result<(), String> {
        self.ensure_actor(who);
        let by = to - Table::amount(self, resource, who);
        self.adjust_top(resource, who, by, "staged", false, None)
    }

    /// Everything that was the dead character's own goes, but for what the
    /// author hands on. The injuries, conditions and abilities were theirs.
    fn hand_down(&mut self, book: &Rc<Journeys>, actor: &str) -> Result<(), String> {
        let (heir, name) = (self.heard("heir"), self.heard("name"));
        let keeps = book.body.as_ref().map_or(&[][..], |row| &row.keeps[..]);
        let kept = |id: &str| keeps.iter().any(|one| one == id);
        let was = body::called(&self.journey, actor);
        body::succeed(&mut self.journey, actor, &heir, &name);
        crate::bonds::succeed(book, &mut self.journey, actor, &kept);
        body::set_life(&mut self.journey, actor, Life::Well);
        let personal =
            |row: &Value, otherwise: &str| row["owner"].as_str().unwrap_or(otherwise) == "personal";
        let start = |row: &Value| row.get("initial").and_then(i64_of).unwrap_or(0);
        let numbers = self.resources.clone();
        for (id, row) in numbers.iter().filter(|(_, row)| personal(row, "personal")) {
            if !kept(id) {
                self.set_number(id, actor, start(row))?;
            }
        }
        let clocks = self.tracks.clone();
        for (id, row) in clocks.iter().filter(|(_, row)| personal(row, "shared")) {
            if !kept(id) {
                let by = start(row) - Table::clock(self, id, actor);
                self.turn_clock(id, by, actor)?;
            }
        }
        self.conditions
            .retain(|row| row.get("owner").and_then(Value::as_str) != Some(actor));
        for key in ["wounds", "abilities", "done", "careers", "marks"] {
            *state::nested(&mut self.journey, key, actor) = Value::Null;
        }
        crate::projects::forget(&mut self.journey, actor);
        crate::powers::forget(&mut self.journey, actor);
        if let Some(held) = state::nested(&mut self.journey, "tokens", actor).as_object_mut() {
            held.retain(|id, _| kept(id));
        }
        if let Some(rows) = self.journey.get_mut("items").and_then(Value::as_array_mut) {
            rows.retain(|row| row["owner"] != actor || row["item"].as_str().is_some_and(kept));
        }
        self.tell(&format!("{name} follows {was}"));
        // Giving it up is not what the successor did.
        self.conflict_without(book, actor, &[])
    }
}
