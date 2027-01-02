//! Writing down what somebody at the table saw, and settling a dispute about it.
use super::questions::arr_strings;
use super::*;
use crate::{commitments, table_talk};

/// Who answers the next question of an `observe` step.
pub(super) enum Asked {
    Gm,
    Seats(Vec<String>),
}

impl Runner {
    fn who_is_meant(&mut self, ask: &Value) -> Result<Asked, String> {
        match ask["who"].as_str() {
            None | Some("self") => Ok(Asked::Seats(vec![json_str(&self.top().map["actor"])])),
            Some(table_talk::GM) => Ok(Asked::Gm),
            Some(_) => self.asked_seats(ask).map(Asked::Seats),
        }
    }

    /// Put one question of the step, or give back what was answered to it.
    pub(super) fn talk(
        &mut self,
        key: &str,
        asked: &Asked,
        about: &Value,
        open: &Value,
    ) -> Result<Option<Value>, String> {
        let mut about = about.clone();
        if let Some(subject) = about["to"][0].as_str().map(str::to_string) {
            // By now whoever is asked next is known too.
            about["to"] = json!(self.had_a_say(key, &subject));
        }
        let about = &about;
        let prompt = table_talk::prompt(about, str::to_string);
        let waits = self.mem_get(key, "asking") == Some(&json!(true));
        if let Some(given) = self.mem_get(key, "value").filter(|_| waits).cloned() {
            self.mem_remove(key, "value");
            self.mem_remove(key, "asking");
            return Ok(Some(match asked {
                Asked::Gm => json!({ "gm": gm_said(open, &given) }),
                Asked::Seats(_) => Value::Object(table_talk::given(&given)),
            }));
        }
        let Asked::Seats(seats) = asked else {
            let external = match open["options"].as_array() {
                Some(rows) => json!({"allowed":
                    rows.iter().map(|row| row["label"].clone()).collect::<Vec<_>>()}),
                None => json!({"domain":
                    {"type": "integer", "min": open["from"], "max": open["to"]}}),
            };
            let kind = if open["options"].is_array() {
                "text"
            } else {
                "number"
            };
            let step = json!({"op": "choice", "participant": "gm", "prompt": prompt,
                "type": kind, "external": external});
            self.mem_set(key, "asking", json!(true));
            if self.queue.is_empty() {
                self.pause_choice(&step, key);
                self.pause["talk"] = about.clone();
                return Ok(None);
            }
            let value = self.queue.remove(0);
            self.mem_set(key, "value", value);
            return self.talk(key, asked, about, open);
        };
        let each: Obj = (seats.iter())
            .map(|seat| (seat.clone(), open.clone()))
            .collect();
        self.ask_each(key, seats, each, &prompt, about)
    }

    /// Put a question to several seats at once, each with its own answers to choose
    /// from, and give back what every one of them said once all have.
    pub(super) fn ask_each(
        &mut self,
        key: &str,
        seats: &[String],
        each: Obj,
        prompt: &str,
        about: &Value,
    ) -> Result<Option<Value>, String> {
        let waits = self.mem_get(key, "asking") == Some(&json!(true));
        if let Some(given) = self.mem_get(key, "value").filter(|_| waits).cloned() {
            self.mem_remove(key, "value");
            self.mem_remove(key, "asking");
            return Ok(Some(Value::Object(table_talk::given(&given))));
        }
        let mut pause = json!({
            "kind": "waiting_choice", "options": [], "answers": {}, "participant": null,
            "prompt": prompt, "procedure": self.top().map["id"].clone(),
            "participants": seats, "chosen": true, "key": key,
            "sealed": commitments::opened(&Value::Null, each), "talk": about,
        });
        while commitments::complete(&pause).is_none() && !self.queue.is_empty() {
            let choice = self.queue.remove(0);
            let seat = json_str(&choice["actor"]);
            pause = commitments::take(&pause, &seat, &choice)?;
        }
        self.mem_set(key, "asking", json!(true));
        if let Some(rows) = commitments::complete(&pause) {
            self.mem_set(key, "value", rows);
            return self.ask_each(key, seats, Obj::new(), prompt, about);
        }
        self.pause = self.offer(&json!({}), pause);
        self.top_mut().map.insert("waiting_key".into(), json!(key));
        Ok(None)
    }

    /// Have somebody write down a result, others agree, and a judge settle it.
    pub(super) fn op_observe(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let subject = match step["whose"] == "target" {
            true => self.asked_seats(&json!({"who": "target"}))?.pop(),
            false => Some(json_str(&self.top().map["actor"])),
        };
        let subject = subject.ok_or("There is nobody to ask")?;
        let name = table_talk::name(step).to_string();
        let before = self.observed.get(&name).map(|rows| rows[&subject].clone());
        let before = before.filter(Value::is_object);
        if step["corrects"].is_string() && before.is_none() {
            return Err(table_talk::NOTHING.into());
        }
        let was = match step["corrects"].is_string() {
            true => before.as_ref().map(|row| row["value"].clone()),
            false => None,
        };
        // Taking back the last correction asks for no result: the one before it counts.
        let again = match step["takes_back"] == true {
            true => Some(
                (before.as_ref().and_then(table_talk::earlier))
                    .map(|row| row["value"].clone())
                    .ok_or(table_talk::NOT_CORRECTED)?,
            ),
            false => None,
        };
        let mut range = [0, 0];
        for (end, side) in range.iter_mut().zip(["from", "to"]) {
            *end = int_or_zero(&self.eval_maybe(step["range"].get(side))?);
        }
        let open = table_talk::open(step, range);
        let mut about = json!({"words": step["prompt"], "unit": step["unit"]});
        if step["shown"] == "asked" {
            about["to"] = json!([subject]);
        }
        if let Some(again) = &again {
            about["was"] = was.clone().unwrap_or(Value::Null);
            about["again"] = again.clone();
        }
        loop {
            let at = json_str(self.mem_get(&key, "at").unwrap_or(&json!("say")));
            let mut notes = self.mem_get(&key, "notes").cloned().unwrap_or(json!({}));
            match at.as_str() {
                "say" if again.is_some() => {
                    notes["said"] = json!({});
                    notes["value"] = again.clone().unwrap_or(Value::Null);
                    let next = if step["reason"] == true {
                        "why"
                    } else {
                        "check"
                    };
                    self.go_on(&key, next, notes);
                }
                "say" => {
                    let asked = self.held_seats(&key, "say", &step["by"])?;
                    if matches!(&asked, Asked::Seats(seats) if seats.is_empty()) {
                        return Err("There is nobody to ask".into());
                    }
                    let mut about = about.clone();
                    about["was"] = was.clone().unwrap_or(Value::Null);
                    let Some(said) = self.talk(&key, &asked, &about, &open)? else {
                        return Ok("wait");
                    };
                    let values: Vec<&Value> =
                        said.as_object().into_iter().flat_map(Obj::values).collect();
                    let same = values.windows(2).all(|pair| pair[0] == pair[1]);
                    notes["said"] = said.clone();
                    notes["value"] = match same {
                        true => values.first().map_or(Value::Null, |value| (*value).clone()),
                        false => Value::Null,
                    };
                    self.go_on(
                        &key,
                        if step["reason"] == true {
                            "why"
                        } else {
                            "check"
                        },
                        notes,
                    );
                }
                // Whoever wrote it down says why, before the others judge it.
                "why" => {
                    let by = match again.is_some() {
                        true => &Value::Null,
                        false => &step["by"],
                    };
                    let writer = self.held_seats(&key, "say", by)?;
                    let about = merged_words(&about, "Why?");
                    let why = self.reason(&key, writer, &about)?;
                    let Some(why) = why else {
                        return Ok("wait");
                    };
                    notes["why"] = why;
                    self.go_on(&key, "check", notes);
                }
                "check" => {
                    let said = notes["said"].as_object().cloned().unwrap_or_default();
                    let asked = match step["agree"].is_null() {
                        true => Asked::Seats(vec![]),
                        false => self.held_seats(&key, "check", &step["agree"])?,
                    };
                    let asked = match asked {
                        Asked::Gm if said.contains_key(table_talk::GM) => Asked::Seats(vec![]),
                        Asked::Seats(seats) => Asked::Seats(
                            (seats.into_iter())
                                .filter(|seat| !said.contains_key(seat))
                                .collect(),
                        ),
                        gm => gm,
                    };
                    if matches!(&asked, Asked::Seats(seats) if seats.is_empty())
                        || notes["value"].is_null()
                    {
                        let ends = if notes["value"].is_null() {
                            "judge"
                        } else {
                            "done"
                        };
                        self.go_on(&key, ends, notes);
                        continue;
                    }
                    let about = reported(&about, &notes, "");
                    let verdict = table_talk::verdict();
                    let Some(given) = self.talk(&key, &asked, &about, &verdict)? else {
                        return Ok("wait");
                    };
                    let rows = given.as_object().cloned().unwrap_or_default();
                    for (list, agrees) in [("agreed", true), ("objected", false)] {
                        let seats = rows.iter().filter(|(_, said)| **said == agrees);
                        notes[list] = seats.map(|(seat, _)| json!(seat)).collect();
                    }
                    let all = rows.values().all(|said| *said == true);
                    self.go_on(&key, if all { "done" } else { "judge" }, notes);
                }
                "judge" => {
                    let who = step["judge"].as_str().unwrap_or("");
                    if who.is_empty() {
                        if let Some(was) = &was {
                            // Without agreement nothing is corrected.
                            notes["value"] = was.clone();
                            self.go_on(&key, "done", notes);
                            continue;
                        }
                        let tries = notes["tries"].as_i64().unwrap_or(0) + 1;
                        if tries >= table_talk::MOST_TRIES {
                            return Err("The table does not agree".into());
                        }
                        self.go_on(&key, "say", json!({ "tries": tries }));
                        continue;
                    }
                    let asked = self.held_seats(&key, "judge", &json!({ "who": who }))?;
                    let asked = match asked {
                        Asked::Seats(seats) if seats.is_empty() => Asked::Gm,
                        found => found,
                    };
                    let (ask, answers) = match &again {
                        Some(_) => ("", table_talk::verdict()),
                        None => ("What counts?", open.clone()),
                    };
                    let about = reported(&about, &notes, ask);
                    let Some(given) = self.talk(&key, &asked, &about, &answers)? else {
                        return Ok("wait");
                    };
                    let (judge, value) = (given.as_object().into_iter().flatten())
                        .next()
                        .ok_or("Unknown option")?;
                    notes["judge"] = json!(judge);
                    notes["value"] = match (&again, *value == true) {
                        (Some(again), true) => again.clone(),
                        (Some(_), false) => was.clone().unwrap_or(Value::Null),
                        (None, _) => value.clone(),
                    };
                    self.go_on(&key, "done", notes);
                }
                _ => {
                    let mut row = table_talk::record(
                        step,
                        &notes,
                        was.as_ref().and(before.as_ref()).unwrap_or(&Value::Null),
                    );
                    if step["shown"] == "asked" {
                        row["to"] = json!(self.had_a_say(&key, &subject));
                    }
                    self.settle_talk(step, &name, &subject, row, was);
                    self.mem_set(&key, "phase", json!("done"));
                    for part in ["at", "notes", "seats"] {
                        self.mem_remove(&key, part);
                    }
                    return Ok("next");
                }
            }
        }
    }

    /// Whoever this result is about, writes it down, can object or settles it.
    fn had_a_say(&self, key: &str, subject: &str) -> Vec<String> {
        let mut seats = vec![json_str(&self.top().map["actor"])];
        let held = self.mem_get(key, "seats").and_then(Value::as_object);
        let held = held.into_iter().flat_map(Obj::values);
        for seat in held
            .flat_map(|rows| arr_strings(Some(rows)))
            .chain([subject.to_string()])
        {
            if !seats.contains(&seat) {
                seats.push(seat);
            }
        }
        seats
    }

    pub(super) fn go_on(&mut self, key: &str, at: &str, notes: Value) {
        self.mem_set(key, "at", json!(at));
        self.mem_set(key, "notes", notes);
    }

    /// The seats a question goes to. They stay the same while it is open.
    pub(super) fn held_seats(&mut self, key: &str, at: &str, ask: &Value) -> Result<Asked, String> {
        let held = self.mem_get(key, "seats").map(|held| held[at].clone());
        if let Some(seats) = held.filter(Value::is_array) {
            return Ok(Asked::Seats(arr_strings(Some(&seats))));
        }
        let asked = self.who_is_meant(ask)?;
        if let Asked::Seats(seats) = &asked {
            let mut all = self.mem_get(key, "seats").cloned().unwrap_or(json!({}));
            all[at] = json!(seats);
            self.mem_set(key, "seats", all);
        }
        Ok(asked)
    }

    /// Ask for a few words. The GM's desk takes no words, so the GM gives none.
    fn reason(&mut self, key: &str, asked: Asked, about: &Value) -> Result<Option<Value>, String> {
        let Asked::Seats(seats) = asked else {
            return Ok(Some(Value::Null));
        };
        let first = Asked::Seats(seats.into_iter().take(1).collect());
        let open = json!({"write": table_talk::MOST_WORDS});
        let given = self.talk(key, &first, about, &open)?;
        Ok(given.map(|given| {
            let mut words = given.as_object().into_iter().flat_map(Obj::values);
            words.next().cloned().unwrap_or_default()
        }))
    }

    /// Keep the result with its sources, and let later steps read it.
    fn settle_talk(
        &mut self,
        step: &Value,
        name: &str,
        subject: &str,
        row: Value,
        was: Option<Value>,
    ) {
        let kind = step["type"].as_str().unwrap_or("number").to_string();
        let mut told = row.clone();
        if let Some(told) = told.as_object_mut() {
            told.remove("before");
            told.insert("was".into(), was.clone().unwrap_or(Value::Null));
        }
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(
            json!({"id": "observed", "for": "table", "procedure": procedure,
            "payload": told}),
        );
        if let Some(own) = step["as"].as_str().map(str::to_string) {
            let old = was.map(|was| (format!("{own}.was"), was));
            for (id, value) in [(own, row["value"].clone())].into_iter().chain(old) {
                self.bind(&id, value, &kind, "procedure", "temporary", "public");
                if row["to"].is_array() {
                    self.top_mut().map["locals_meta"][id.as_str()]["told"] =
                        json!({"from": row["to"][0], "to": row["to"]});
                }
            }
        }
        let rows = self.observed.entry(name.to_string()).or_insert(json!({}));
        rows[subject] = row;
    }
}

impl Runner {
    /// The seats that hear a message from whoever answers now.
    pub(super) fn told_seats(&mut self, step: &Value) -> Result<Vec<String>, String> {
        let from = json_str(&self.top().map["actor"]);
        let mut seats = self.asked_seats(&step["tell"])?;
        seats.retain(|seat| *seat != from);
        match seats.is_empty() {
            true => Err(table_talk::NOBODY.into()),
            false => Ok(seats),
        }
    }

    /// Refuse a message with words it may not use. The question stays open then.
    pub(super) fn may_say(&mut self, step: &Value, words: &str) -> Result<(), String> {
        let mut never = vec![];
        for word in step["tell"]["never"].as_array().into_iter().flatten() {
            never.push(match word {
                Value::String(word) => word.clone(),
                node => json_str(&self.eval_maybe(Some(node))?),
            });
        }
        table_talk::unsaid(words, &never, step["tell"]["most"].as_i64())
    }

    /// Hand a message to the seats it is for, and to nobody else.
    pub(super) fn send_message(
        &mut self,
        step: &Value,
        key: &str,
        words: &str,
    ) -> Result<(), String> {
        let to = self.told_seats(step)?;
        let from = self.top().map["actor"].clone();
        let row = json!({"from": from, "to": to, "words": words});
        let name = step["as"].as_str().unwrap_or("").to_string();
        self.top_mut().map["locals_meta"][name.as_str()]["told"] = json!({"from": from, "to": to});
        // The step's memory is part of what other seats are sent.
        self.mem_set(key, "value", json!(true));
        self.signals.push(row);
        let old = self.signals.len().saturating_sub(table_talk::KEPT);
        self.signals.drain(..old);
        if step["tell"]["seen"] != "nothing" {
            let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
            self.events.push(
                json!({"id": "signalled", "for": "table", "procedure": procedure,
                "payload": {"from": from, "to": to}}),
            );
        }
        Ok(())
    }
}

/// What the GM answered, as the value it stands for.
fn gm_said(open: &Value, given: &Value) -> Value {
    let said = given.get("value").or(given.get("option")).unwrap_or(given);
    let rows = open["options"].as_array().into_iter().flatten();
    let row = rows.into_iter().find(|row| {
        let words = said.as_str().unwrap_or("");
        row["id"] == *said
            || row["label"]
                .as_str()
                .is_some_and(|label| label.eq_ignore_ascii_case(words))
    });
    match row {
        Some(row) => row["value"].clone(),
        None => said.clone(),
    }
}

/// What a judge has to know: who wrote down what, and why.
fn reported(about: &Value, notes: &Value, ask: &str) -> Value {
    let mut about = about.clone();
    about["said"] = notes["said"].clone();
    about["why"] = notes["why"].clone();
    about["ask"] = json!(ask);
    about
}

/// The same question, asked for something else.
fn merged_words(about: &Value, ask: &str) -> Value {
    let mut about = about.clone();
    about["ask"] = json!(ask);
    about
}
