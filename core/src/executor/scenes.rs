//! Playing an attempt nobody wrote a rule for: who is asked what, and when.
use super::*;
use crate::journeys::Journeys;
use crate::scenes::{self, Attempt, Put, Ruling, NO};

impl Runner {
    fn said(&self, name: &str) -> String {
        let locals = &self.top().map["locals"];
        locals[name].as_str().unwrap_or("").to_string()
    }

    fn ruling(&self, attempt: &Attempt) -> Ruling {
        Ruling {
            attempt: attempt.id.clone(),
            intent: self.said("intent"),
            test: self.said("test"),
            level: self.said("level"),
            stakes: self.said("stakes"),
            at: String::new(),
        }
    }

    fn settle_on(&mut self, name: &str, id: &str) {
        self.bind(name, json!(id), "text", "procedure", "temporary", "public");
    }

    /// The number a ruled difficulty asks the player to reach.
    fn bind_level(&mut self, attempt: &Attempt) {
        let level = self.said("level");
        if let Some(row) = attempt.levels.iter().find(|row| row.id == level) {
            let against = json!(row.against);
            self.bind(
                "against",
                against,
                "number",
                "procedure",
                "temporary",
                "public",
            );
        }
    }

    /// Nothing has been paid or rolled, so the attempt leaves nothing behind.
    pub(super) fn leave_off(&mut self, why: &str) -> Result<&'static str, String> {
        let done = self.op_cancel(&json!({"refund": ["cost"], "stop": true}))?;
        self.top_mut().map.insert("reason".into(), json!(why));
        Ok(done)
    }

    pub(super) fn op_ruling(
        &mut self,
        book: &Journeys,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["attempt"].as_str().unwrap_or("");
        let attempt = scenes::attempt(book, id).ok_or("That attempt is gone")?;
        let actor = json_str(&self.top().map["actor"]);
        let part = step["part"].as_str().unwrap_or("");
        match part {
            "again" => {
                let rows = scenes::rulings(book, &self.journey, &actor, id);
                let options: Vec<(String, String)> = (rows.iter().enumerate())
                    .map(|(at, row)| (at.to_string(), row.intent.clone()))
                    .collect();
                let step = json!({"prompt": "Which ruling do you go by?"});
                let picked = match options.as_slice() {
                    [] => return Err("No ruling stands here".into()),
                    [_] => 0,
                    _ => match self.ask(&step, &options)? {
                        Some(picked) => picked.parse().unwrap_or(0),
                        None => return Ok("wait"),
                    },
                };
                let row = rows.get(picked).ok_or("Unknown option")?;
                for (name, id) in [
                    ("intent", &row.intent),
                    ("test", &row.test),
                    ("level", &row.level),
                    ("stakes", &row.stakes),
                ] {
                    self.settle_on(name, id);
                }
                self.bind_level(attempt);
            }
            "agree" => return self.agree(book, attempt, &actor),
            "keep" => {
                let ruling = self.ruling(attempt);
                // The table hears what was ruled, and so does a GM that is a model.
                let terms = scenes::terms(attempt, &ruling);
                self.tell(&format!("\u{201c}{}\u{201d} {terms}", ruling.intent));
                scenes::keep(book, &mut self.journey, &actor, ruling);
            }
            _ => {
                if let Some(name) = step["roll"].as_str() {
                    let roll = self.capture(name.to_string())?;
                    let face = roll.pointer("/readings/sum").and_then(i64_of).unwrap_or(1);
                    let at = usize::try_from(face - 1).unwrap_or(0);
                    let id = match part {
                        "level" => attempt.levels.get(at).map(|row| row.id.clone()),
                        _ => attempt.stakes.get(at).map(|row| row.id.clone()),
                    };
                    self.settle_on(part, &id.ok_or("The dice chose nothing")?);
                } else {
                    let alone = crate::seats::order(&self.seating, &self.seats).len() < 2;
                    let intent = self.said("intent");
                    match scenes::question(attempt, part, &intent, alone) {
                        Put::Stands(id) => self.settle_on(part, &id),
                        Put::Ask(step) => {
                            let done = match step["ask"].is_object() {
                                true => self.op_ask(&step)?,
                                false => self.op_choice(&step)?,
                            };
                            if done != "next" {
                                return Ok(done);
                            }
                        }
                    }
                }
                if part == "test" && self.said("test") == NO {
                    let intent = self.said("intent");
                    self.tell(&format!("\u{201c}{intent}\u{201d} That cannot be tried."));
                    return self.leave_off("That was ruled out");
                }
                if part == "level" {
                    self.bind_level(attempt);
                }
            }
        }
        Ok("next")
    }

    /// Tell the player the terms. Only now is anything paid.
    fn agree(
        &mut self,
        book: &Journeys,
        attempt: &Attempt,
        actor: &str,
    ) -> Result<&'static str, String> {
        let ruling = self.ruling(attempt);
        let stakes = attempt.stakes.iter().find(|row| row.id == ruling.stakes);
        let costs = stakes.map_or(&[][..], |row| &row.cost);
        let can = self.can_pay(book, costs, actor);
        let price: Vec<String> = self
            .due(book, costs, actor)
            .iter()
            .map(|cost| {
                let name = crate::journeys::label(&self.doc, "resources", &cost.resource);
                format!("{} {name}", cost.amount)
            })
            .collect();
        let mut prompt = scenes::terms(attempt, &ruling);
        if !price.is_empty() {
            let short = if can { "" } else { ", which you do not have" };
            prompt.push_str(&format!(" It costs {}{short}.", price.join(" and ")));
        }
        if stakes.is_none() {
            prompt.push_str(" The dice decide the rest.");
        }
        prompt.push_str(" Do you go through with it?");
        let mut options = vec![("yes".to_string(), "Try it".to_string())];
        if !can {
            options.clear();
        }
        options.push((NO.into(), "Leave it".into()));
        match self.ask(&json!({"prompt": prompt}), &options)?.as_deref() {
            None => return Ok("wait"),
            Some("yes") => {}
            Some(_) => return self.leave_off("You left it"),
        }
        self.pay_costs(book, costs, actor)?;
        Ok("next")
    }
}
