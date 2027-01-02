//! What each step of a rule looked at and did, for someone testing the rule.
//!
//! Only a session that carries `watch` is watched, and the notes stay in that
//! session. A result, a receipt and a save are the same with and without it.
//! While a step waits for an answer its place is held by a row with `waits` and
//! no `op`, which its note replaces.
use super::{arr, json_str, py_key, Runner};
use serde_json::{json, Map, Value};

/// Lists of steps. Each of those steps gets a note of its own.
const NESTED: &[&str] = &["steps", "then", "else", "body"];

/// The values a step names, before it runs: the field, the name and the value.
fn named<'a>(node: &'a Value, path: &str, out: &mut Vec<(String, String, &'a Value)>) {
    match node {
        Value::Array(rows) => {
            for (at, row) in rows.iter().enumerate() {
                named(row, &format!("{path}{at}."), out);
            }
        }
        Value::Object(map) => {
            for key in ["ref", "read", "fact"] {
                if let Some(name) = map.get(key).and_then(Value::as_str) {
                    out.push((path.trim_end_matches('.').into(), name.into(), node));
                    return;
                }
            }
            for (key, value) in map {
                if !NESTED.contains(&key.as_str()) {
                    named(value, &format!("{path}{key}."), out);
                }
            }
        }
        _ => {}
    }
}

impl Runner {
    /// Drop the places of steps that will not go on, such as after a cancelled play.
    pub(super) fn forget_waits(&mut self) {
        let depth = self.stack.len() as u64;
        if let Some(notes) = &mut self.watch {
            notes.retain(|note| note["waits"][0].as_u64().is_none_or(|at| at <= depth));
        }
    }

    /// Where a step that waited began, taken out of the notes.
    fn resumed(&mut self, waits: &Value) -> Option<Value> {
        let notes = self.watch.as_mut()?;
        let at = notes.iter().rposition(|note| note["waits"] == *waits)?;
        Some(notes.remove(at)["begun"].take())
    }

    fn refunded(&self) -> Vec<bool> {
        let rows = self.mutations.iter();
        rows.map(|row| row["refunded"] == true).collect()
    }

    /// What a step gave back. A refund marks the old change and adds none, so this
    /// says what each balance went from and to.
    fn given_back(&self, before: &[bool], values: &Map<String, Value>) -> Vec<Value> {
        let mut keys: Vec<&Value> = Vec::new();
        for (at, row) in self.mutations.iter().enumerate() {
            let new = row["refunded"] == true && before.get(at) == Some(&false);
            if new && !keys.contains(&&row["key"]) {
                keys.push(&row["key"]);
            }
        }
        keys.into_iter()
            .filter_map(|key| {
                let place = py_key(key.as_array()?);
                let (old, now) = (values.get(&place)?, self.values.get(&place)?);
                (old != now).then(|| json!({"key": key, "before": old, "after": now}))
            })
            .collect()
    }

    /// Run one step, and note it if this session is being watched.
    pub(super) fn watched(&mut self, op: &str, step: &Value) -> Result<&'static str, String> {
        self.forget_waits();
        let key = self.key_of(self.stack.len() - 1);
        // A step that ran another rule comes back here to take its results.
        let back = self.watch.is_some() && self.mem_get(&key, "phase") == Some(&json!("called"));
        if self.watch.is_none() || back {
            return self.perform(op, step);
        }
        let mut found = Vec::new();
        named(step, "", &mut found);
        let mut reads = Vec::new();
        for (field, name, node) in found {
            // What cannot be read yet is refused by the step itself, if it matters.
            if let Ok(value) = self.eval(node) {
                let mut row = json!({"field": field, "name": name, "value": value});
                if let Some(reading) = node.get("reading") {
                    row["reading"] = reading.clone();
                }
                reads.push(row);
            }
        }
        let met = match op {
            "branch" => self.truth_at(&step["when"]).ok(),
            _ => None,
        };
        let frame = &self.top().map;
        let mut note = json!({
            "procedure": frame.get("id").cloned().unwrap_or(Value::Null),
            "actor": frame.get("actor").cloned().unwrap_or(Value::Null),
            "key": key,
            "op": op, "reads": reads,
        });
        if let Some(met) = met {
            note["met"] = json!(met);
        }
        let depth = self.stack.len();
        let waits = json!([depth, note["key"]]);
        // A step that waited goes on from where it first began.
        let held = self.resumed(&waits);
        let begun = held.unwrap_or_else(|| json!([self.mutations.len(), self.tape.len()]));
        let start = |at: usize| begun[at].as_u64().map_or(0, |count| count as usize);
        let (changed, thrown) = (start(0), start(1));
        let taken = self.refunded();
        let values = self.values.clone();
        let done = self.perform(op, step)?;
        // A step that waits runs again with the answer, and is noted then.
        if done == "wait" {
            if let Some(notes) = &mut self.watch {
                notes.push(json!({"waits": waits, "begun": begun}));
            }
            return Ok(done);
        }
        let faces: Vec<Value> = (self.tape.iter().skip(thrown))
            .flat_map(|draw| arr(draw, "faces"))
            .cloned()
            .collect();
        let own = ["as", "name"].iter().find_map(|key| step[*key].as_str());
        if let Some(name) = own.filter(|_| self.stack.len() == depth) {
            let frame = &self.top().map;
            let made = match op {
                "roll" | "reroll" => &frame["captures"][name],
                _ => &frame["locals"][name],
            };
            if !made.is_null() {
                note["made"] = made.clone();
            }
        }
        if !faces.is_empty() {
            note["faces"] = json!(faces);
        }
        let mut changes: Vec<Value> = (self.mutations.iter().skip(changed)).cloned().collect();
        changes.extend(self.given_back(&taken, &values));
        note["changes"] = json!(changes);
        let mut shallow: Map<String, Value> = step.as_object().cloned().unwrap_or_default();
        shallow.retain(|key, _| !NESTED.contains(&key.as_str()));
        note["step"] = Value::Object(shallow);
        note["label"] = json!(own.map_or_else(|| op.to_string(), |name| json_str(&json!(name))));
        if let Some(notes) = &mut self.watch {
            notes.push(note);
        }
        Ok(done)
    }
}
