//! Playing what characters hold over one another.
use super::*;
use crate::bonds::{self, Seen, With};
use crate::journeys::state;
use crate::journeys::{Journeys, Who};

const YES: &str = "yes";
const NO: &str = "no";

impl Runner {
    /// Say what became of a bond, where the whole table may know it.
    fn tell_bond(&mut self, book: &Journeys, id: &str, by: &str, to: &str) {
        let Some(row) = bonds::bond(book, id).filter(|row| row.seen == Seen::Everyone) else {
            return;
        };
        let now = bonds::strength(book, &self.journey, id, by, to);
        let end = match bonds::is_over(&self.journey, id, by, to) {
            true => "over".to_string(),
            false => now.to_string(),
        };
        let name = |who: &str| bonds::called(book, &self.journey, who);
        let line = format!("{}, {} with {}: {end}", row.label, name(by), name(to));
        self.tell(&line);
    }

    /// A rule changes a bond, or ends it.
    pub(super) fn bond_moves(
        &mut self,
        book: &Journeys,
        id: &str,
        (actor, facing): (&str, &str),
        about: &str,
        who: Who,
        by: Option<i64>,
    ) {
        let other = if about.is_empty() { facing } else { about };
        let pairs: Vec<(String, String)> = match who {
            Who::Actor => vec![(actor.into(), other.into())],
            Who::Target if about.is_empty() => vec![(facing.into(), actor.into())],
            Who::Target => vec![(facing.into(), about.into())],
            Who::Party => state::party(&self.journey)
                .into_iter()
                .map(|one| (one, other.to_string()))
                .collect(),
        };
        for (one, other) in pairs {
            let (was, over) = (
                bonds::strength(book, &self.journey, id, &one, &other),
                bonds::is_over(&self.journey, id, &one, &other),
            );
            match by {
                Some(by) => bonds::change(book, &mut self.journey, id, (&one, &other), by),
                None => {
                    bonds::end(book, &mut self.journey, id, &one, &other);
                }
            }
            if was != bonds::strength(book, &self.journey, id, &one, &other)
                || over != bonds::is_over(&self.journey, id, &one, &other)
            {
                self.tell_bond(book, id, &one, &other);
            }
        }
    }

    /// A turn ended, and bonds that last so long are nearer their end.
    pub(super) fn bonds_ebb(&mut self, book: &Journeys) {
        for tie in bonds::ebb(&mut self.journey) {
            self.tell_bond(book, &tie.bond, &tie.by, &tie.to);
        }
    }

    pub(super) fn op_bond(
        &mut self,
        book: &Journeys,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let actor = json_str(&self.top().map["actor"]);
        let gone = "That is no longer held";
        let wait = |done: bool| Ok(if done { "next" } else { "wait" });
        match step["part"].as_str().unwrap_or("") {
            part @ ("with" | "whom") => {
                let ids = match part {
                    "with" => bonds::unbound(book, &self.journey, &actor, id),
                    _ => bonds::claimed(book, &self.journey, &actor, id),
                };
                if ids.is_empty() {
                    return Err(gone.into());
                }
                let options = bonds::options(book, &self.journey, &ids);
                let asks = step["prompt"].as_str().unwrap_or("With whom?");
                if !self.choose_one("whom", asks, &options)? {
                    return Ok("wait");
                }
                // What follows is done to whoever was chosen.
                self.aim = self.heard("whom");
                Ok("next")
            }
            "words" => {
                let done = self
                    .op_choice(&json!({"op": "choice", "as": "words", "type": "text",
                    "prompt": step["prompt"], "write": bonds::WORDS}))?;
                let row = bonds::bond(book, id).ok_or(gone)?;
                let readers = bonds::readers(row, &actor, &self.heard("whom"));
                if let (Some(readers), "next") = (readers, done) {
                    self.top_mut().map["locals_meta"]["words"][bonds::BETWEEN] = json!(readers);
                }
                Ok(done)
            }
            "agree" => {
                let row = bonds::bond(book, id).ok_or(gone)?;
                let who = bonds::called(book, &self.journey, &actor);
                let prompt = |words| format!("{}, with {who}.{words} Do you agree?", row.label);
                let options = [(YES, "I agree"), (NO, "I do not")];
                let options = options.map(|(id, label)| (id.to_string(), label.to_string()));
                let done = self.put_to(row, "agree", &prompt, &options)?;
                if done == "next" {
                    let agreed = self.heard("agree") == YES;
                    self.note("success", json!(agreed), "boolean");
                }
                Ok(done)
            }
            "make" => {
                let (to, words) = (self.heard("whom"), self.heard("words"));
                self.bond_moves(book, id, (&actor, &to), "", Who::Actor, Some(1));
                if !words.trim().is_empty() {
                    bonds::write(&mut self.journey, id, &actor, &to, words.trim());
                }
                Ok("next")
            }
            "spend" => {
                let claim = bonds::claim(book, id).ok_or(gone)?;
                let to = self.heard("whom");
                let held = bonds::strength(book, &self.journey, &claim.bond, &actor, &to);
                if held < claim.spends.max(1) {
                    return Err(gone.into());
                }
                if claim.adds {
                    self.note("bound", json!(held), "number");
                }
                if claim.spends > 0 {
                    let pair = (actor.as_str(), to.as_str());
                    self.bond_moves(book, &claim.bond, pair, "", Who::Actor, Some(-claim.spends));
                }
                Ok("next")
            }
            "reply" => {
                let claim = bonds::claim(book, id).ok_or(gone)?;
                let row = bonds::bond(book, &claim.bond).ok_or(gone)?;
                let who = bonds::called(book, &self.journey, &actor);
                let prompt = |words| format!("{who}: {}.{words}", claim.deed.label);
                let options: Vec<(String, String)> = (claim.answers.iter())
                    .map(|row| (row.id.clone(), row.label.clone()))
                    .collect();
                wait(self.put_to(row, "reply", &prompt, &options)? == "next")
            }
            "settle" => {
                let claim = bonds::claim(book, id).ok_or(gone)?;
                let to = self.heard("whom");
                let broken = bonds::is_over(&self.journey, &claim.bond, &actor, &to);
                self.note("holds", json!(!(claim.falls && broken)), "boolean");
                Ok("next")
            }
            "end" => {
                let claim = bonds::claim(book, id).ok_or(gone)?;
                let to = self.heard("whom");
                self.bond_moves(book, &claim.bond, (&actor, &to), "", Who::Actor, None);
                Ok("next")
            }
            "due" => {
                let due = book.dues.iter().find(|row| row.deed.id == id).ok_or(gone)?;
                let total = self.rolled(step)?.unwrap_or(0);
                let rows = bonds::ranges(book, &self.journey, &due.bond);
                let whose = rows.iter().find(|row| (row.1..=row.2).contains(&total));
                if let Some((who, ..)) = whose {
                    self.aim = who.clone();
                    let name = bonds::called(book, &self.journey, who);
                    self.tell(&format!("{}: {name}", due.deed.label));
                } else {
                    self.tell(&format!("{}: nobody", due.deed.label));
                }
                self.note("success", json!(whose.is_some()), "boolean");
                Ok("next")
            }
            other => Err(format!("unknown bond step {other}")),
        }
    }

    /// Ask whoever the bond is about. The GM answers for the story's people. What
    /// was written goes with the question, for those alone who may read it.
    pub(super) fn put_to(
        &mut self,
        row: &bonds::Bond,
        name: &str,
        prompt: &dyn Fn(String) -> String,
        options: &[(String, String)],
    ) -> Result<&'static str, String> {
        let gm = row.with != With::Players;
        let actor = json_str(&self.top().map["actor"]);
        let readers = bonds::readers(row, &actor, &self.aim);
        let told = gm || readers.as_ref().is_none_or(|ids| ids.contains(&self.aim));
        let words = match self.heard("words").trim() {
            words if told && !words.is_empty() => format!(" \u{201c}{words}\u{201d}"),
            _ => String::new(),
        };
        let rows: Vec<Value> = (options.iter())
            .map(|(id, label)| match gm {
                true => json!({"id": id, "label": label, "value": id}),
                false => json!({"id": id, "label": label}),
            })
            .collect();
        let mut step = json!({"op": "choice", "as": name, "type": "text", "prompt": prompt(words)});
        if gm {
            step["participant"] = json!("gm");
            step["visibility"] = json!("public");
            step["external"] = json!({"allowed": rows});
            return self.op_choice(&step);
        }
        step["options"] = json!(rows);
        step["ask"] = json!({"who": "target"});
        let done = self.op_ask(&step)?;
        if let (Some(readers), "wait") = (readers, done) {
            self.pause[bonds::BETWEEN] = json!(readers);
            self.pause["without_words"] = json!(prompt(String::new()));
        }
        Ok(done)
    }
}
