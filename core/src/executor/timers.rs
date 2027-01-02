//! Questions against the clock: when they open, close and run out.
use super::questions::arr_strings;
use super::*;
use crate::{commitments, questions, timers};

impl Runner {
    /// Give the question that was just put its clocks.
    pub(super) fn wind(&mut self, step: &Value) -> Result<(), String> {
        if !timers::timed(step) {
            return Ok(());
        }
        let seats = match questions::together(&self.pause) {
            true => arr_strings(self.pause.get("participants")),
            false => vec![json_str(&self.top().map["actor"])],
        };
        let mut limits = vec![];
        for seat in seats {
            let bank = step["time"]["bank"].as_str();
            let seconds = self.as_seat(&seat, |all| match bank {
                Some(bank) => all.amount(bank, &seat),
                None => Ok(int_or_zero(&all.eval_maybe(step["time"].get("limit"))?)),
            })?;
            limits.push((seat, seconds));
        }
        let mut time = timers::opened(step, &limits, self.now);
        if !commitments::keeps(step) {
            time["question"] = step["as"].clone();
        }
        self.pause["time"] = time;
        // Some seats had answered before the question was put.
        let mut pause = self.pause.take();
        self.stop_answered(&mut pause);
        self.pause = pause;
        Ok(())
    }

    /// Stop the clock of every seat that has answered, and end a race that is won.
    fn stop_answered(&self, pause: &mut Value) {
        let given = pause["answers"].as_object().cloned().unwrap_or_default();
        for seat in given.keys() {
            timers::stop(&mut pause["time"], seat, self.now, false);
        }
        timers::race_over(pause, self.now);
    }

    /// Refuse an answer that comes too late, and stop the clock of one that
    /// settles its seat's part.
    pub(super) fn in_time(&mut self, choice: &Value) -> Result<(), String> {
        if !self.pause["time"].is_object() {
            return Ok(());
        }
        let seat = match questions::together(&self.pause) {
            true => questions::named_seat(&Value::Null, choice).map(str::to_string),
            false => self.only_seat(),
        };
        let seat = seat.ok_or("Wrong seat")?;
        timers::check(&self.pause, &seat, self.now)?;
        if !questions::together(&self.pause) {
            self.time_taken(&seat, false);
        }
        Ok(())
    }

    /// Whoever a question to one seat waits for.
    fn only_seat(&self) -> Option<String> {
        let clocks = self.pause["time"]["clocks"].as_object()?;
        clocks.keys().next().cloned()
    }

    /// One seat has settled its question: note how long it took.
    fn time_taken(&mut self, seat: &str, late: bool) {
        let mut time = self.pause["time"].take();
        timers::stop(&mut time, seat, self.now, late);
        self.pause["time"] = time;
        if let Some(name) = self.pause["time"]["question"].as_str().map(str::to_string) {
            let row = timers::taken(&self.pause["time"])[seat].take();
            let mut keep = |part: &str, kind: &str| {
                let name = format!("{name}.{part}");
                self.bind(
                    &name,
                    row[part].clone(),
                    kind,
                    "procedure",
                    "temporary",
                    "public",
                );
            };
            keep("seconds", "number");
            keep("late", "boolean");
        }
    }

    /// Go on with a question to several seats, as far as the answers reach.
    pub(super) fn settle_together(&mut self, mut pause: Value) -> Result<Value, String> {
        if pause["time"].is_object() {
            self.stop_answered(&mut pause);
        }
        let value = if pause["sealed"].is_object() {
            commitments::complete(&pause)
        } else {
            let seats = arr_strings(pause.get("participants"));
            let all = seats.iter().all(|seat| !pause["answers"][seat].is_null());
            all.then(|| json!({"answers": pause["answers"]}))
        };
        let Some(value) = value else {
            self.pause = pause;
            let frame = self.top().clone_frame();
            return Ok(self.result(&frame));
        };
        self.pause = pause;
        let time = self.pause["time"].clone();
        self.spend_time(&time)?;
        let key = json_str(&self.pause["key"]);
        self.mem_set(&key, "value", value);
        self.pause = Value::Null;
        self.drive()
    }

    /// A question is over: keep how long each seat took, and take it from the
    /// balance that the time came from.
    pub(super) fn spend_time(&mut self, time: &Value) -> Result<(), String> {
        if !time.is_object() {
            return Ok(());
        }
        let taken = timers::taken(time);
        if let Some(question) = time["question"].as_str() {
            self.top_mut().map["locals"][timers::times_name(question)] = taken.clone();
        }
        let Some(bank) = time["bank"].as_str() else {
            return Ok(());
        };
        for (seat, row) in taken.as_object().into_iter().flatten() {
            let used = row["seconds"].as_i64().unwrap_or(0);
            if used > 0 {
                let step = json!({"op": "adjust", "resource": bank, "amount": {"lit": -used}});
                self.as_seat(seat, |all| all.op_adjust(&step))?;
            }
        }
        Ok(())
    }

    /// Do what the host or the GM says about the clocks.
    pub(super) fn clock(&mut self, command: &Value) -> Result<Value, String> {
        if !self.pause["time"].is_object() {
            return Err("No clock is running".into());
        }
        let does = command["do"].as_str().unwrap_or("");
        if does == "out" {
            return self.time_up();
        }
        let now = self.now;
        timers::change(&mut self.pause["time"], command, now)?;
        let event = timers::event(&self.pause, does, command["seat"].as_str());
        self.events.push(event);
        let frame = self.top().clone_frame();
        Ok(self.result(&frame))
    }

    /// Settle the question for every seat whose time has run out.
    fn time_up(&mut self) -> Result<Value, String> {
        let late = timers::run_out(&self.pause["time"], self.now);
        if late.is_empty() || self.pause["time"]["held"] == true {
            return Err("There is time left".into());
        }
        for seat in &late {
            let event = timers::event(&self.pause, "out", Some(seat));
            if !self.events.contains(&event) || event["payload"]["seat"].is_string() {
                self.events.push(event);
            }
        }
        let stands = self.pause["time"]["out"].clone();
        if !questions::together(&self.pause) {
            self.time_taken(&late[0], true);
            let time = self.pause["time"].clone();
            self.spend_time(&time)?;
            let key = json_str(&self.pause["key"]);
            let given = match self.pause["write"].is_i64() {
                true => json!({"text": stands}),
                false => json!({"option": stands}),
            };
            self.mem_set(&key, "value", given);
            self.pause = Value::Null;
            return self.drive();
        }
        let mut pause = self.pause.clone();
        for seat in &late {
            timers::stop(&mut pause["time"], seat, self.now, true);
            let given = match pause["sealed"].is_object() {
                true => commitments::time_up(&mut pause, seat, &stands),
                false if stands.is_null() => false,
                false => {
                    pause["answers"][seat] = stands.clone();
                    true
                }
            };
            if !given {
                timers::leave(&mut pause, seat);
            }
        }
        self.settle_together(pause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two seats are asked at 1000, and the first had its answer ready.
    fn asked(time: Value) -> Value {
        let document = json!({"version": 1, "binding_version": 2, "revision": "one",
            "values": [], "tracks": [], "resources": [],
            "procedures": [{"id": "vote", "label": "Vote", "actor": "self", "player_action": true,
                "automation_level": "automated", "inputs": [], "outputs": [],
                "steps": [{"op": "choice", "as": "vote", "prompt": "In?", "type": "text",
                    "options": [{"id": "in", "label": "In"}, {"id": "out", "label": "Out"}],
                    "ask": {"who": "everyone"}, "sealed": {}, "time": time}]}]});
        let session = json!({"document": document, "seats": ["ada", "bo"],
            "queue": [{"actor": "ada", "option": "in"}]});
        let command = json!({"schema": 1, "type": "play", "procedure": "vote", "actor": "ada",
            "inputs": {"actor": "ada"}, "facts": [], "now": 1000});
        let body = apply_command(&session.to_string(), &command.to_string()).unwrap();
        serde_json::from_str(&body).unwrap()
    }

    #[test]
    fn an_answer_that_was_ready_takes_no_time() {
        let body = asked(json!({"limit": {"lit": 10}}));
        let clocks = &body["session"]["pause"]["time"]["clocks"];
        assert_eq!(clocks["ada"]["used"], 0, "{clocks}");
        assert!(clocks["bo"]["used"].is_null(), "{clocks}");
        // It also wins a race, and then nobody else is waited for.
        let body = asked(json!({"limit": {"lit": 10}, "first": 1}));
        assert!(body["session"]["pause"].is_null(), "{body}");
    }
}
