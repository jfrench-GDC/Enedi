//! What each step of a rule looked at and did, for someone testing the rule.
//!
//! Only a session that carries `watch` is watched, and the notes stay in that
//! session. A result, a receipt and a save are the same with and without it.
use super::{arr, json_str, Runner};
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
    /// Run one step, and note it if this session is being watched.
    pub(super) fn watched(&mut self, op: &str, step: &Value) -> Result<&'static str, String> {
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
        let before = self.mutations.clone();
        // A wait keeps the tape where this step began, so later draws still count.
        let thrown = self.held_tape(&key).unwrap_or(self.tape.len());
        let done = self.perform(op, step)?;
        // A step that waits runs again with the answer, and is noted then.
        if done == "wait" {
            self.hold_tape(&key, thrown);
            return Ok(done);
        }
        self.drop_tape(&key);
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
        // A refund or a commit rewrites a row already on the list.
        note["changes"] = json!(self
            .mutations
            .iter()
            .enumerate()
            .filter(|(index, row)| before.get(*index) != Some(row))
            .map(|(_, row)| row.clone())
            .collect::<Vec<_>>());
        let mut shallow: Map<String, Value> = step.as_object().cloned().unwrap_or_default();
        shallow.retain(|key, _| !NESTED.contains(&key.as_str()));
        note["step"] = Value::Object(shallow);
        note["label"] = json!(own.map_or_else(|| op.to_string(), |name| json_str(&json!(name))));
        if let Some(notes) = &mut self.watch {
            notes.push(note);
        }
        Ok(done)
    }

    fn held_tape(&self, key: &str) -> Option<usize> {
        self.watch.as_ref()?.iter().find_map(|row| {
            (row.get("op").is_none() && row.get("key").and_then(Value::as_str) == Some(key))
                .then(|| {
                    row.get("watch_tape")
                        .and_then(Value::as_u64)
                        .map(|n| n as usize)
                })
                .flatten()
        })
    }

    fn hold_tape(&mut self, key: &str, thrown: usize) {
        if self.held_tape(key).is_some() {
            return;
        }
        if let Some(notes) = &mut self.watch {
            notes.push(json!({"key": key, "watch_tape": thrown}));
        }
    }

    fn drop_tape(&mut self, key: &str) {
        if let Some(notes) = &mut self.watch {
            notes.retain(|row| {
                !(row.get("op").is_none() && row.get("key").and_then(Value::as_str) == Some(key))
            });
        }
    }
}
