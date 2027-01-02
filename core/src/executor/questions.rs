//! Putting a question to the seats a rule chose, and acting on what they said.
use super::*;
use crate::{questions, seats};

impl Runner {
    /// The seats an `ask` means, in the order they sit from whoever acts.
    pub(super) fn asked_seats(&mut self, ask: &Value) -> Result<Vec<String>, String> {
        let who = ask["who"].as_str().unwrap_or("");
        let order = seats::order(&self.seating, &self.seats);
        let actor = json_str(&self.top().map["actor"]);
        let mut found = Vec::new();
        for seat in seats::meant(who, &order, &actor, &self.aim, &self.seating["team"]) {
            self.ensure_actor(&seat);
            let fits = match ask.get("when") {
                // The rule is about the seat that would answer, not whoever asks.
                Some(rule) => {
                    let mut frame = self.top().clone_frame();
                    frame.map.insert("actor".into(), json!(seat));
                    self.truth(&frame, rule)?
                }
                None => true,
            };
            if fits {
                found.push(seat);
                if !seats::several(who) {
                    break;
                }
            }
        }
        Ok(found)
    }

    /// Ask the seats a rule chose. What they may pick from is worked out as theirs,
    /// and the action goes on as its own character once they have answered.
    pub(super) fn op_ask(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let ask = &step["ask"];
        let several = seats::several(ask["who"].as_str().unwrap_or(""));
        if self.mem_get(&key, "asked").is_none() {
            let seats = self.asked_seats(ask)?;
            if seats.is_empty() && !several {
                if ask["none"].is_null() {
                    return Err("There is nobody to ask".into());
                }
                self.mem_set(&key, "value", json!({"option": ask["none"]}));
            }
            self.mem_set(&key, "asked", json!(seats));
        }
        let seats: Vec<String> = arr_strings(self.mem_get(&key, "asked"));
        let question = step["as"].as_str().unwrap_or("").to_string();
        let mut plain = step.clone();
        if let Some(plain) = plain.as_object_mut() {
            plain.remove("ask");
        }
        if several {
            if seats.is_empty() {
                self.keep_answers(&question, json!({}));
                self.mem_set(&key, "phase", json!("done"));
                return Ok("next");
            }
            plain["participants"] = json!(seats);
            plain["chosen"] = json!(true);
            let done = self.op_choice(&plain)?;
            if done == "next" {
                let given = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
                self.keep_answers(&question, given["answers"].clone());
            }
            return Ok(done);
        }
        let Some(seat) = seats.first() else {
            self.keep_answers(&question, json!({}));
            // The author chose this answer for an empty table, so what whoever acts
            // could pick does not matter.
            let options = plain["options"].as_array_mut();
            for option in options.into_iter().flatten() {
                if let Some(option) = option.as_object_mut() {
                    option.remove("when");
                }
            }
            return self.op_choice(&plain);
        };
        let own = self.top().map["actor"].clone();
        self.top_mut().map.insert("actor".into(), json!(seat));
        let done = self.op_choice(&plain);
        self.top_mut().map.insert("actor".into(), own);
        let done = done?;
        if done == "wait" {
            self.pause["asked"] = json!(seat);
        } else {
            let given = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
            let given = given.get("option").cloned().unwrap_or(given);
            self.keep_answers(&question, json!({ seat.as_str(): given }));
        }
        Ok(done)
    }

    pub(super) fn keep_answers(&mut self, question: &str, answers: Value) {
        self.top_mut().map["locals"][questions::ledger(question)] = answers;
    }

    /// The seats that gave an answer this step or sum reads.
    pub(super) fn answered(&self, node: &Value) -> Vec<String> {
        let question = questions::read(node).unwrap_or("");
        let ledger = &self.top().map["locals"][questions::ledger(question)];
        questions::gave(ledger, &node["gave"])
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    /// Run a step once for each seat that gave the answer it names. Another seat
    /// is changed only where the author lets others change it.
    pub(super) fn for_each_answer(
        &mut self,
        op: &str,
        step: &Value,
    ) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        for seat in self.answered(&step["target"]) {
            let mut one = step.clone();
            one["target"] = json!(if seat == actor { "self" } else { "other" });
            let aim = std::mem::replace(&mut self.aim, seat);
            let done = self.perform(op, &one);
            self.aim = aim;
            done?;
        }
        Ok("next")
    }
}

pub(super) fn arr_strings(rows: Option<&Value>) -> Vec<String> {
    rows.and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect()
}
