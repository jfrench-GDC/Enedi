//! Running an event that others can answer before it counts.
use super::*;
use crate::{payments, responses, seats};

/// Where a frame keeps the event it waits on, and every answer stacked on it.
const HELD: &str = "responding";

impl Runner {
    fn waiting(&mut self) -> &mut Value {
        self.top_mut().map.entry(HELD).or_insert(Value::Null)
    }

    /// The frame that waits on the event being answered here, looking outwards.
    fn event_frame(&self) -> Option<usize> {
        let mut at = self.top().parent;
        while let Some(index) = at {
            let frame = self.stack.get(index)?;
            if frame.map.get(HELD).is_some_and(|held| !held.is_null()) {
                return Some(index);
            }
            at = frame.parent;
        }
        None
    }

    /// The event a rule means: one this action settled, or the one being answered.
    fn event(&self, name: &str) -> Result<Value, String> {
        if !name.is_empty() {
            return Ok(self.top().map["locals"][responses::ledger(name)].clone());
        }
        let at = self.event_frame().ok_or("Nothing is being answered here")?;
        let held = &self.stack[at].map[HELD];
        let now = as_i64(held.get("now")).unwrap_or(0) as usize;
        Ok(held["stack"][now].clone())
    }

    pub(super) fn of_event(&self, node: &Value) -> Result<Value, String> {
        let event = self.event(node["event"].as_str().unwrap_or(""))?;
        let what = node["what"].as_str().unwrap_or("amount");
        Ok(responses::read(&event, what, &self.acting_seat()))
    }

    /// Whether the character acting here only answers somebody else's event.
    pub(super) fn answers_another(&self) -> bool {
        self.event_frame().is_some() && self.stack[0].map["actor"] != self.top().map["actor"]
    }

    /// Change whoever an event is about, or whoever brought it about.
    pub(super) fn for_event(&mut self, op: &str, step: &Value) -> Result<&'static str, String> {
        let target = &step["target"];
        let event = self.event(target["event"].as_str().unwrap_or(""))?;
        let who = if target["who"] == "by" {
            "by"
        } else {
            "target"
        };
        let Some(seat) = event[who].as_str().filter(|seat| !seat.is_empty()) else {
            return Ok("next");
        };
        let mut one = step.clone();
        one["target"] = json!(if seat == self.acting_seat() {
            "self"
        } else {
            "other"
        });
        let aim = std::mem::replace(&mut self.aim, seat.to_string());
        let done = self.perform(op, &one);
        self.aim = aim;
        done
    }

    /// The character a step names, if it names one.
    fn whom(&self, node: &Value) -> Value {
        match node {
            Value::Object(_) if node["picked"].is_string() => {
                let name = crate::selection::ledger(&json_str(&node["picked"]));
                let held = &self.top().map["locals"][name];
                let first = crate::selection::rows(held, node).into_iter().next();
                first.map_or(Value::Null, |row| row["value"].clone())
            }
            Value::Object(_) => {
                let event = self.event(node["event"].as_str().unwrap_or(""));
                let who = if node["who"] == "by" { "by" } else { "target" };
                event.map_or(Value::Null, |event| event[who].clone())
            }
            node if node == "self" => json!(self.acting_seat()),
            node if node == "other" && !self.aim.is_empty() => json!(self.aim),
            _ => Value::Null,
        }
    }

    pub(super) fn op_respond(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        match self.mem_phase(&key).as_str() {
            "done" => return Ok("next"),
            // An answer has just happened. What it answered is open again.
            "called" => {
                let aim = self.waiting()["aim"].clone();
                self.aim = json_str(&aim);
                self.drop_answer();
                self.mem_set(&key, "phase", json!("open"));
            }
            _ => {}
        }
        if self.waiting().is_null() {
            let amount = self.whole(&step["amount"], 0)?;
            let event = json!({
                "event": step["event"], "amount": amount, "was": amount,
                "target": self.whom(&step["target"]), "by": self.acting_seat(),
                "countered": false, "passed": [], "used": [],
            });
            *self.waiting() = json!({"stack": [event], "now": 0});
        }
        loop {
            let top = self.last_event();
            if top["countered"] == true {
                if top["procedure"].is_null() {
                    return self.settle_event(step, &key);
                }
                self.line_top("countered", &json_str(&top["procedure"]));
                self.drop_answer();
                continue;
            }
            let turns = self.turns_to_answer(step, &top)?;
            let must = turns.iter().find_map(|(seat, rows)| {
                let forced = rows.iter().find(|row| row["responds"]["must"] == true)?;
                Some((seat.clone(), forced.clone()))
            });
            if let Some((seat, row)) = must {
                self.answer_with(&seat, &row)?;
                continue;
            }
            let Some((seat, rows)) = turns.into_iter().next() else {
                if top["procedure"].is_null() {
                    return self.settle_event(step, &key);
                }
                return self.let_it_happen(&key, top);
            };
            let Some(given) = self.given(&key) else {
                return self.ask_for_answer(step, &key, &top, &seat, &rows);
            };
            if given == responses::PASS {
                self.change_last(|event| {
                    if let Some(passed) = event["passed"].as_array_mut() {
                        passed.push(json!(seat));
                    }
                });
                continue;
            }
            let row = rows.iter().find(|row| row["id"] == given);
            let row = row.ok_or("Unknown option")?.clone();
            self.answer_with(&seat, &row)?;
        }
    }

    fn last_event(&mut self) -> Value {
        let stack = self.waiting()["stack"].as_array();
        stack
            .and_then(|rows| rows.last())
            .cloned()
            .unwrap_or_default()
    }

    fn change_last(&mut self, change: impl FnOnce(&mut Value)) {
        let stack = self.waiting()["stack"].as_array_mut();
        if let Some(event) = stack.and_then(|rows| rows.last_mut()) {
            change(event);
        }
    }

    /// Take the last answer off. Everybody may answer again what it had answered.
    fn drop_answer(&mut self) {
        if let Some(stack) = self.waiting()["stack"].as_array_mut() {
            stack.pop();
        }
        self.change_last(|event| event["passed"] = json!([]));
    }

    /// The answer a player gave to the question put last, taken once.
    fn given(&mut self, key: &str) -> Option<String> {
        let slot = self.top_mut().map["mem"][key].as_object_mut();
        let value = match slot.and_then(|slot| slot.remove("value")) {
            Some(value) => value,
            None if self.queue.is_empty() => return None,
            None => self.queue.remove(0),
        };
        // An action that has had an answer cannot be refused any more.
        self.mem_set(key, "answered", json!(true));
        Some(json_str(value.get("option").unwrap_or(&value)))
    }

    /// The seats still to answer the last event, each with what it could play.
    fn turns_to_answer(
        &mut self,
        step: &Value,
        event: &Value,
    ) -> Result<Vec<(String, Vec<Value>)>, String> {
        let order = seats::order(&self.seating, &self.seats);
        let who = step["who"].as_str().unwrap_or("everyone");
        // An answer can be answered by anyone who could have answered the event.
        let mut open = seats::meant(who, &order, &self.acting_seat(), &self.aim);
        if !seats::several(who) {
            open.truncate(1);
        }
        let hit = open
            .iter()
            .position(|seat| event["target"] == seat.as_str());
        if let Some(at) = hit.filter(|_| step["target_first"] == true) {
            let seat = open.remove(at);
            open.insert(0, seat);
        }
        let deep = self.waiting()["stack"].as_array().map_or(0, Vec::len);
        let procs: Vec<Value> = self.procedures.values().cloned().collect();
        let procs: Vec<Value> = (procs.into_iter())
            .filter(|row| deep < responses::DEEPEST && responses::answers(row, event))
            .collect();
        let passed = |seat: &str| arr(event, "passed").into_iter().any(|one| one == seat);
        let mut turns = Vec::new();
        self.waiting()["now"] = json!(deep - 1);
        for seat in open.into_iter().filter(|seat| !passed(seat)) {
            self.ensure_actor(&seat);
            let mut rows = Vec::new();
            for row in &procs {
                // Once for each event, so that answering always comes to an end.
                let used = json!([seat, row["id"]]);
                if !arr(event, "used").contains(&&used) && self.could_answer(&seat, row)? {
                    rows.push(row.clone());
                }
            }
            if !rows.is_empty() || step["hide"] == true {
                turns.push((seat, rows));
            }
        }
        if step["hide"] == true {
            // Going by who holds what would tell everyone.
            return Ok(turns);
        }
        Ok(responses::in_turn(turns))
    }

    /// Whether this seat may play an answer now, and can pay for it.
    fn could_answer(&mut self, seat: &str, row: &Value) -> Result<bool, String> {
        let mut map = self.top().clone_frame().map;
        for name in ["mem", "captures", "locals", "locals_meta", "inputs"] {
            map.insert(name.into(), json!({}));
        }
        map.insert(HELD.into(), Value::Null);
        map.insert("actor".into(), json!(seat));
        map.insert("procedure".into(), row.clone());
        map.insert("id".into(), row["id"].clone());
        let parent = Some(self.stack.len() - 1);
        self.stack.push(Frame { map, parent });
        let can = self.pays_and_may(seat, row);
        self.stack.pop();
        can
    }

    fn pays_and_may(&mut self, seat: &str, row: &Value) -> Result<bool, String> {
        if !row["available"].is_null() && !self.truth_at(&row["available"])? {
            return Ok(false);
        }
        let mut due = Vec::new();
        for cost in arr(row, "cost") {
            if cost["when"].is_null() || self.truth_at(&cost["when"])? {
                due.push(cost.clone());
            }
        }
        let price = payments::price(&json!(due), |node| Ok(int_or_zero(&self.eval(node)?)))?;
        self.affords(seat, &price)
    }

    fn ask_for_answer(
        &mut self,
        step: &Value,
        key: &str,
        event: &Value,
        seat: &str,
        rows: &[Value],
    ) -> Result<&'static str, String> {
        let mut options: Vec<Value> = (rows.iter())
            .map(|row| json!({"id": row["id"], "label": row["label"]}))
            .collect();
        options.push(json!({"id": responses::PASS, "label": "Pass"}));
        let prompt = match event["procedure"].as_str() {
            Some(id) => {
                let label = self.procedures.get(id).map(|row| row["label"].clone());
                let label = label.unwrap_or_else(|| json!(id));
                format!("Answer {}?", json_str(&label))
            }
            None => match step["prompt"].as_str().filter(|words| !words.is_empty()) {
                Some(words) => words.to_string(),
                None => "Do you answer this?".into(),
            },
        };
        let mut asked = step.clone();
        asked["options"] = json!(options);
        asked["prompt"] = json!(prompt);
        let own = self.top().map["actor"].clone();
        self.top_mut().map.insert("actor".into(), json!(seat));
        self.pause_choice(&asked, key);
        self.top_mut().map.insert("actor".into(), own);
        self.pause["asked"] = json!(seat);
        // The same step asks many times over, and each time is a question of its own.
        let asked = as_i64(self.waiting().get("asked")).unwrap_or(0) + 1;
        self.waiting()["asked"] = json!(asked);
        let question = format!("{}-{asked}", json_str(&self.pause["decision_id"]));
        self.pause["decision_id"] = json!(question);
        Ok("wait")
    }

    /// Play an answer. It is paid for now, and happens once nobody answers it.
    fn answer_with(&mut self, seat: &str, row: &Value) -> Result<(), String> {
        let id = json_str(&row["id"]);
        let parent = Some(self.stack.len() - 1);
        let child = self.open(&id, &json!({}), seat, parent)?;
        if child.map["status"] == "refused" {
            return Err(json_str(&child.map["reason"]));
        }
        let mut frame = child.map;
        frame.remove("procedure");
        let mut by = String::new();
        self.change_last(|event| {
            by = json_str(&event["by"]);
            if let Some(used) = event["used"].as_array_mut() {
                used.push(json!([seat, id]));
            }
            event["passed"] = json!([]);
        });
        let answer = json!({
            "event": responses::ANY, "procedure": id, "amount": 0, "was": 0,
            "target": by, "by": seat, "countered": false, "passed": [], "used": [],
            "frame": frame,
        });
        if let Some(stack) = self.waiting()["stack"].as_array_mut() {
            stack.push(answer);
        }
        self.line_top("respond", &id);
        Ok(())
    }

    /// Run the last answer. It looks at the event it answered.
    fn let_it_happen(&mut self, key: &str, answer: Value) -> Result<&'static str, String> {
        let id = json_str(&answer["procedure"]);
        let row = self.procedures.get(&id).cloned();
        let mut map = answer["frame"].as_object().cloned().unwrap_or_default();
        map.insert("procedure".into(), row.ok_or("missing reference")?);
        let deep = self.waiting()["stack"].as_array().map_or(0, Vec::len);
        let aim = self.aim.clone();
        self.aim = json_str(&answer["target"]);
        let held = self.waiting();
        held["now"] = json!(deep.saturating_sub(2));
        held["aim"] = json!(aim);
        self.mem_set(key, "phase", json!("called"));
        let parent = Some(self.stack.len() - 1);
        self.stack.push(Frame { map, parent });
        Ok("call")
    }

    fn settle_event(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        let mut event = self.last_event();
        if let Some(event) = event.as_object_mut() {
            for aside in ["passed", "used", "frame"] {
                event.remove(aside);
            }
        }
        if event["countered"] == true {
            event["amount"] = json!(0);
        }
        *self.waiting() = Value::Null;
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let name = name.to_string();
            let amount = event["amount"].clone();
            self.top_mut().map["locals"][responses::ledger(&name)] = event;
            self.bind(&name, amount, "number", "procedure", "temporary", "public");
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }

    /// Change the event this procedure answers, before it counts.
    pub(super) fn op_affect(&mut self, step: &Value) -> Result<&'static str, String> {
        let amount = self.whole(&step["amount"], 0)?;
        let to = self.whom(&match step["to"] == "by" {
            true => json!({"event": "", "who": "by"}),
            false => step["to"].clone(),
        });
        let at = self.event_frame().ok_or("Nothing is being answered here")?;
        let held = &mut self.stack[at].map[HELD];
        let now = as_i64(held.get("now")).unwrap_or(0) as usize;
        let event = &mut held["stack"][now];
        let left = as_i64(event.get("amount")).unwrap_or(0);
        let does = json_str(&step["do"]);
        match does.as_str() {
            "prevent" => event["amount"] = json!((left - amount.max(0)).max(0)),
            "make" => event["amount"] = json!(amount),
            "counter" => event["countered"] = json!(true),
            _ if to.is_null() => {}
            _ => event["target"] = to,
        }
        self.line_top("affect", &does);
        Ok("next")
    }
}
