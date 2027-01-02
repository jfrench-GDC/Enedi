//! Putting a sealed question, and opening and acting on what the seats picked.
use std::collections::BTreeMap;

use super::*;
use crate::commitments;

/// What [`Runner::open_answers`] says when a character has no answer to give.
pub(super) const NO_ANSWER: &str = "No answer is open here";

impl Runner {
    /// Work something out as another seat.
    pub(super) fn as_seat<T>(&mut self, seat: &str, run: impl FnOnce(&mut Self) -> T) -> T {
        self.ensure_actor(seat);
        let own = self.top().map["actor"].clone();
        self.top_mut().map.insert("actor".into(), json!(seat));
        let done = run(self);
        self.top_mut().map.insert("actor".into(), own);
        done
    }

    /// What the seat in front may pick from, as things stand now. `None` is a seat
    /// that has nothing to choose, which sits this question out.
    fn own_answers(&mut self, step: &Value) -> Result<Option<Value>, String> {
        let amount = &step["sealed"]["amount"];
        if amount.is_object() {
            let mut ends = [0, 0];
            for (end, key) in ends.iter_mut().zip(["from", "to"]) {
                *end = int_or_zero(&self.eval_maybe(amount.get(key))?);
            }
            let [from, to] = ends;
            return Ok((from <= to).then(|| json!({"from": from, "to": to})));
        }
        if let Some(most) = step["write"].as_i64() {
            return Ok(Some(json!({ "write": most })));
        }
        let open = match self.open_answers(step) {
            Ok(open) => open["options"].clone(),
            Err(why) if why == NO_ANSWER => json!([]),
            Err(why) => return Err(why),
        };
        let rows = open.as_array().filter(|rows| !rows.is_empty()).cloned();
        let none = &step["ask"]["none"];
        let stands = || {
            let rows = step["options"].as_array()?;
            let row = rows
                .iter()
                .find(|row| !none.is_null() && row["id"] == *none)?;
            Some(vec![row.clone()])
        };
        let Some(rows) = rows.or_else(stands) else {
            return Ok(None);
        };
        let mut options = vec![];
        for row in rows {
            let id = match row["id"].is_null() {
                true => row.clone(),
                false => row["id"].clone(),
            };
            let value = match &row["value"] {
                Value::Null => id.clone(),
                value => self.eval_maybe(Some(value))?,
            };
            let label = match row["label"].as_str().filter(|label| !label.is_empty()) {
                Some(label) => label.to_string(),
                None => json_str(&id),
            };
            options.push(json!({"id": id, "label": label, "value": value}));
        }
        Ok(Some(json!({ "options": options })))
    }

    /// Put a question to several seats at once, and wait until they are done.
    /// Gives back what they answered, or nothing while the table still waits.
    pub(super) fn joint(
        &mut self,
        step: &Value,
        key: &str,
        put: impl FnOnce(&mut Self) -> Result<Value, String>,
    ) -> Result<Option<Value>, String> {
        if self.mem_get(key, "value").is_none() {
            let mut pause = json!({
                "kind": "waiting_choice", "options": [], "answers": {}, "participant": null,
                "participants": [], "chosen": true, "key": key,
                "prompt": step["prompt"].as_str().unwrap_or(""),
                "procedure": self.top().map["id"].clone(),
            });
            if let (Some(pause), Some(more)) = (pause.as_object_mut(), put(self)?.as_object()) {
                pause.extend(more.clone());
            }
            // Answers given ahead of time are taken as if they had been pressed.
            while commitments::complete(&pause).is_none() && !self.queue.is_empty() {
                let choice = self.queue.remove(0);
                let seat = json_str(&choice["actor"]);
                pause = commitments::take(&pause, &seat, &choice)?;
            }
            match commitments::complete(&pause) {
                Some(rows) => self.mem_set(key, "value", rows),
                None => {
                    self.pause = self.offer(&json!({}), pause);
                    self.top_mut().map.insert("waiting_key".into(), json!(key));
                    return Ok(None);
                }
            }
        }
        let rows = self.mem_get(key, "value").cloned().unwrap_or(Value::Null);
        // The step's memory is part of what other seats are sent.
        self.mem_set(key, "value", json!(true));
        self.mem_set(key, "phase", json!("done"));
        Ok(Some(rows))
    }

    /// A sealed question, with what each of these seats may pick from.
    pub(super) fn sealed_for(&mut self, step: &Value, seats: Vec<String>) -> Result<Value, String> {
        let mut open = Obj::new();
        let mut asked = vec![];
        for seat in seats {
            if let Some(own) = self.as_seat(&seat, |all| all.own_answers(step))? {
                open.insert(seat.clone(), own);
                asked.push(seat);
            }
        }
        Ok(json!({"participants": asked, "sealed": commitments::opened(step, open)}))
    }

    /// Put a sealed question to its seats, and go on when all have locked in.
    pub(super) fn op_sealed(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let put = |all: &mut Self| {
            let seats = all.asked_seats(&step["ask"])?;
            all.sealed_for(step, seats)
        };
        let Some(rows) = self.joint(step, &key, put)? else {
            return Ok("wait");
        };
        let question = step["as"].as_str().unwrap_or("").to_string();
        if commitments::keeps(step) {
            self.sealed.insert(question, json!({ "rows": rows }));
        } else {
            self.open_rows(&question, &rows, commitments::picks(step).0 > 1);
        }
        Ok("next")
    }

    /// Take a seat's press on an open sealed question.
    pub(super) fn resume_sealed(&mut self, choice: &Value) -> Result<Value, String> {
        let seat = crate::questions::named_seat(&Value::Null, choice).ok_or("Wrong seat")?;
        let pause = commitments::take(&self.pause, seat, choice)?;
        if pause["said"]["does"].is_string() {
            self.tell_bargain(&pause["said"]);
        } else if !pause["said"].is_null() {
            self.tell_opened(&pause["said"]);
        }
        let Some(rows) = commitments::complete(&pause) else {
            self.pause = pause;
            let frame = self.top().clone_frame();
            return Ok(self.result(&frame));
        };
        let key = json_str(&pause["key"]);
        self.mem_set(&key, "value", rows);
        self.pause = Value::Null;
        self.drive()
    }

    /// Let later steps read these answers, and tell the table what they were.
    fn open_rows(&mut self, question: &str, rows: &Value, several: bool) {
        let given = commitments::ledger(rows, several);
        self.keep_answers(question, given.clone());
        self.bind(question, given, "text", "procedure", "temporary", "public");
        self.top_mut().map["locals"][commitments::rows_name(question)] = rows.clone();
        self.tell_opened(rows);
    }

    pub(super) fn tell_opened(&mut self, rows: &Value) {
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(
            json!({"id": "revealed", "for": "table", "procedure": procedure,
            "payload": {"rows": rows}}),
        );
    }

    /// Open answers that an earlier action kept sealed.
    pub(super) fn op_unseal(&mut self, step: &Value) -> Result<&'static str, String> {
        let question = step["asked"].as_str().unwrap_or("").to_string();
        let own = step["whose"] == "self";
        let next = step["next"] == true;
        let actor = json_str(&self.top().map["actor"]);
        let Some(set) = self.sealed.get_mut(&question) else {
            return Err(commitments::NOTHING.into());
        };
        let rows = commitments::open_next(set, own.then_some(actor.as_str()), next);
        if set["rows"].as_array().is_none_or(Vec::is_empty) {
            self.sealed.remove(&question);
        }
        let Some(first) = rows.get(0) else {
            return Err(commitments::NOTHING_OWN.into());
        };
        if let Some(name) = step["as"].as_str() {
            let value = first["picks"][0]["value"].clone();
            self.bind_answer(name, value);
        }
        let asked = commitments::asked_by(&self.doc["procedures"], &question);
        let several = asked.is_some_and(|step| commitments::picks(step).0 > 1);
        self.open_rows(&question, &rows, several && !next);
        Ok("next")
    }

    pub(super) fn bind_answer(&mut self, name: &str, value: Value) {
        let kind = match &value {
            Value::Number(_) => "number",
            Value::Bool(_) => "boolean",
            _ => "text",
        };
        self.bind(name, value, kind, "procedure", "temporary", "public");
    }

    /// The answers a step goes through: the ones this action has opened, or a set
    /// the table still keeps sealed.
    pub(super) fn answers_to(&mut self, question: &str) -> Result<(Value, bool), String> {
        let name = commitments::rows_name(question);
        let open = &self.top().map["locals"][name.as_str()];
        if open.is_array() {
            return Ok((open.clone(), false));
        }
        if let Some(mut set) = self.sealed.remove(question) {
            return Ok((set["rows"].take(), true));
        }
        // A question that was not sealed keeps only the id of each answer.
        let ledger = self.top().map["locals"][crate::questions::ledger(question)].clone();
        let Some(given) = ledger.as_object() else {
            return Err(commitments::NOTHING.into());
        };
        let step = commitments::asked_by(&self.doc["procedures"], question);
        let options = step.map_or(Value::Null, |step| step["options"].clone());
        let mut seats = vec![];
        for seat in crate::seats::order(&self.seating, &self.seats) {
            let Some(id) = given.get(&seat) else {
                continue;
            };
            let rows = options.as_array().into_iter().flatten();
            let row = rows.into_iter().find(|row| row["id"] == *id);
            let value = match row.map(|row| &row["value"]) {
                None | Some(Value::Null) => id.clone(),
                Some(value) => self.as_seat(&seat, |all| all.eval_maybe(Some(value)))?,
            };
            seats.push(json!({"seat": seat, "picks": [{"id": id, "value": value}]}));
        }
        Ok((json!(seats), false))
    }

    /// Run some steps once for each answer, as the seat that gave it.
    pub(super) fn op_each_answer(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let question = step["asked"].as_str().unwrap_or("").to_string();
        // What is still to come stays with the sealed sets, where no seat sees it.
        let run = format!("{question}#{}.{key}", self.stack.len());
        let at = match self.mem_get(&key, "iter").and_then(Value::as_u64) {
            Some(at) => at as usize,
            None => {
                let (rows, kept) = self.answers_to(&question)?;
                let mut numbers = BTreeMap::new();
                if let Some(by) = step["order"].get("by") {
                    for row in rows.as_array().into_iter().flatten() {
                        let seat = json_str(&row["seat"]);
                        let number = self.as_seat(&seat, |all| all.eval(by))?;
                        numbers.insert(seat, int_or_zero(&number));
                    }
                }
                let line = commitments::line_up(
                    &rows,
                    step["order"] == "answer",
                    &numbers,
                    step["low_first"] == true,
                    step["rounds"] == true,
                );
                self.sealed
                    .insert(run.clone(), json!({"run": line, "kept": kept}));
                let own = self.top().map["actor"].clone();
                self.mem_set(&key, "own", own);
                0
            }
        };
        let (row, kept) = match self.sealed.get(&run) {
            Some(set) => (set["run"].get(at).cloned(), set["kept"] == true),
            None => (None, false),
        };
        let own = self.mem_get(&key, "own").cloned().unwrap_or(Value::Null);
        let Some(row) = row else {
            self.act_as_self(&own);
            self.sealed.remove(&run);
            self.mem_set(&key, "phase", json!("done"));
            return Ok("next");
        };
        self.act_as(&own, row["seat"].as_str().unwrap_or(""));
        if kept {
            self.tell_opened(&json!([{"seat": row["seat"], "picks": [row["pick"]]}]));
        }
        if let Some(name) = step["as"].as_str() {
            self.bind_answer(name, row["pick"]["value"].clone());
            for part in ["place", "tied"] {
                self.bind_answer(&format!("{name}.{part}"), row[part].clone());
            }
        }
        self.mem_set(&key, "iter", json!(at + 1));
        let body = json!({"steps": step["steps"], "ip": 0, "kind": "repeat-body", "iter": at + 1});
        if let Some(seq) = self.top_mut().map["seq"].as_array_mut() {
            seq.push(body);
        }
        Ok("push")
    }
}
