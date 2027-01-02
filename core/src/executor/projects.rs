//! Working on something that takes more than one sitting, and time away.
use super::*;
use crate::body;
use crate::journeys::state;
use crate::journeys::Journeys;
use crate::projects::{self, Away, Begun, Project};

/// The party's own project, among those of its members.
const COMMON: &str = "party";

impl Runner {
    /// Steps nearer or further, with everything that happens on the way.
    fn project_steps(
        &mut self,
        book: &Rc<Journeys>,
        row: &Project,
        actor: &str,
        mut now: Begun,
        by: i64,
    ) -> Result<(), String> {
        if now.finished {
            return Ok(());
        }
        now.steps = now.steps.saturating_add(by).clamp(0, row.length);
        if now.steps == row.length {
            now.helpers.clear();
        }
        let who = match now.owner.as_str() {
            "" => state::party(&self.journey),
            one => vec![one.to_string()],
        };
        projects::keep(&mut self.journey, now);
        loop {
            let Some(live) = projects::of(&self.journey, row, actor) else {
                return Ok(());
            };
            if live.finished {
                return Ok(());
            }
            let Some(stage) = row
                .stages
                .iter()
                .filter(|stage| stage.at > live.furthest && stage.at <= live.steps)
                .min_by_key(|stage| stage.at)
            else {
                break;
            };
            let mut claimed = live;
            claimed.furthest = claimed.furthest.max(stage.at);
            projects::keep(&mut self.journey, claimed);
            self.tell(&format!("{}: {}", row.label, stage.label));
            self.happens_to(book, &stage.gives, &who)?;
        }
        let Some(mut live) = projects::of(&self.journey, row, actor) else {
            return Ok(());
        };
        live.furthest = live.furthest.max(live.steps);
        if live.steps == row.length && !live.finished {
            live.finished = true;
            live.helpers.clear();
            projects::keep(&mut self.journey, live);
            self.tell(&format!("Finished: {}", row.label));
            self.happens_to(book, &row.finished, &who)?;
        } else {
            projects::keep(&mut self.journey, live);
        }
        Ok(())
    }

    pub(super) fn project_by_rule(
        &mut self,
        book: &Rc<Journeys>,
        actor: &str,
        id: &str,
        (by, halt, resume): (i64, bool, bool),
    ) -> Result<(), String> {
        let Some(row) = projects::project(book, id) else {
            return Ok(());
        };
        let Some(mut now) = projects::of(&self.journey, row, actor).filter(|one| !one.finished)
        else {
            return Ok(());
        };
        if halt {
            now.halted = true;
            now.helpers.clear();
            self.tell(&format!("Interrupted: {}", row.label));
        } else if resume {
            now.halted = false;
        }
        self.project_steps(book, row, actor, now, by)
    }

    pub(super) fn away_by_rule(&mut self, book: &Rc<Journeys>, ends: bool) -> Result<(), String> {
        let Some(row) = &book.time_away else {
            return Ok(());
        };
        let now = projects::away(&self.journey);
        match (now.is_some(), ends) {
            (false, false) => {
                let part = Away {
                    part: 1,
                    ..Away::default()
                };
                projects::set_away(&mut self.journey, Some(&part));
                self.tell(&format!("{} 1", row.label));
                Ok(())
            }
            (true, true) => {
                projects::release(&mut self.journey);
                projects::set_away(&mut self.journey, None);
                let party = state::party(&self.journey);
                self.happens_to(book, &row.back, &party)
            }
            _ => Ok(()),
        }
    }

    /// Nobody has anything left to do in this part, so the next one comes.
    fn next_part(&mut self, book: &Rc<Journeys>) -> Result<(), String> {
        let Some(row) = &book.time_away else {
            return Ok(());
        };
        let over = projects::part_over(book, &self.journey);
        let Some(now) = projects::away(&self.journey).filter(|_| over) else {
            return Ok(());
        };
        projects::release(&mut self.journey);
        let party = state::party(&self.journey);
        self.happens_to(book, &row.each_part, &party)?;
        if projects::away(&self.journey).is_none() {
            return Ok(());
        }
        if row.parts > 0 && now.part >= row.parts {
            return self.away_by_rule(book, true);
        }
        let next = Away {
            part: now.part + 1,
            ..Away::default()
        };
        projects::set_away(&mut self.journey, Some(&next));
        self.tell(&format!("{} {}", row.label, next.part));
        Ok(())
    }

    pub(super) fn op_project(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let actor = json_str(&self.top().map["actor"]);
        let who = body::called(&self.journey, &actor);
        let part = step["part"].as_str().unwrap_or("");
        match part {
            "away" => self.away_by_rule(book, false)?,
            "back" => self.away_by_rule(book, true)?,
            "spend" => projects::spend(book, &mut self.journey, &actor, false),
            "rest" => projects::spend(book, &mut self.journey, &actor, true),
            "over" => self.next_part(book)?,
            _ => {
                let row = projects::project(book, id).ok_or("That project is gone")?;
                match part {
                    "plan" => {
                        projects::begin(&mut self.journey, row, &actor);
                        self.tell(&format!("{who} begins: {}", row.label));
                    }
                    "resume" => {
                        self.project_by_rule(book, &actor, id, (0, false, true))?;
                        self.tell(&format!("{who} goes on with: {}", row.label));
                    }
                    "whose" => {
                        let all = projects::to_help(&self.journey, row, &actor).into_iter();
                        let named = |one: String| match one.is_empty() {
                            true => (COMMON.to_string(), row.label.clone()),
                            false => (one.clone(), body::called(&self.journey, &one)),
                        };
                        let options: Vec<(String, String)> = all.map(named).collect();
                        if !self.choose_one("whose", "Whom do you help?", &options)? {
                            return Ok("wait");
                        }
                    }
                    "assist" => {
                        let whose = self.heard("whose");
                        let now = projects::of(&self.journey, row, &whose);
                        if let Some(mut now) = now {
                            now.helpers.push(actor.clone());
                            projects::keep(&mut self.journey, now);
                            self.tell(&format!("{who} helps with: {}", row.label));
                        }
                    }
                    "work" => {
                        let Some(mut now) = projects::of(&self.journey, row, &actor) else {
                            return Ok("next");
                        };
                        let checked = row.work.check.is_some();
                        let well = !checked || self.top().map["locals"]["success"] == true;
                        let hands = now.helpers.len() as i64;
                        now.helpers.clear();
                        let by = match well {
                            true => row.adds + row.helped * hands,
                            false => -row.slips,
                        };
                        self.project_steps(book, row, &actor, now, by)?;
                    }
                    other => return Err(format!("unknown project step {other}")),
                }
            }
        }
        Ok("next")
    }
}
