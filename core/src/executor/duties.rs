//! Doing a list of obligations until one cannot be done.
use super::*;
use crate::{commitments, duties, selection};

impl Runner {
    pub(super) fn op_obey(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let name = step["as"].as_str().unwrap_or("").to_string();
        // The list stays with the sealed sets, since a hand may be part of it.
        let run = format!("{name}#{}.{key}", self.stack.len());
        let at = match self.mem_get(&key, "iter").and_then(Value::as_u64) {
            Some(at) => at as usize,
            None => {
                let mut lists = vec![];
                for source in selection::sources(&step["from"]) {
                    lists.push(selection::distinct(self.collection(source)?));
                }
                let line = duties::lined_up(lists);
                if line.len() > duties::MOST {
                    return Err("There is too much here to do".into());
                }
                self.sealed.insert(run.clone(), json!({ "run": line }));
                self.mem_set(&key, "iter", json!(0));
                0
            }
        };
        let mut line = self.sealed[&run]["run"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        if at >= line.len() {
            return self.obeyed(&key, &run, &name, 0, &[]);
        }
        let open = duties::siblings(&line, at);
        if step["order"] == "chosen" && open > 1 {
            let put = |all: &mut Self| {
                let rows = line[at..at + open].iter().map(|row| &row["row"]);
                let options: Vec<Value> = rows
                    .map(|row| json!({"id": row["id"], "label": row["label"], "value": row["id"]}))
                    .collect();
                let actor = json_str(&all.top().map["actor"]);
                let mut open = Obj::new();
                open.insert(actor.clone(), json!({ "options": options }));
                Ok(json!({"participants": [actor],
                    "sealed": commitments::opened(&json!({}), open)}))
            };
            let asks = json!({"prompt": step["prompt"].as_str().unwrap_or(duties::ASKS)});
            let Some(given) = self.joint(&asks, &format!("{key}.{at}"), put)? else {
                return Ok("wait");
            };
            let pick = &given[0]["picks"][0]["id"];
            if let Some(next) = line
                .iter()
                .skip(at)
                .position(|row| row["row"]["id"] == *pick)
            {
                let row = line.remove(at + next);
                line.insert(at, row);
                self.sealed[&run]["run"] = json!(line);
            }
        }
        let row = line[at]["row"].clone();
        self.bind(
            &name,
            row["value"].clone(),
            "entity",
            "procedure",
            "temporary",
            "public",
        );
        self.bind_answer(&format!("{name}.list"), line[at]["list"].clone());
        let can = match &step["able"] {
            Value::Null => true,
            rule => self.about(&row, |run| run.truth_at(rule))?,
        };
        if !can {
            let fails = step["fails"].as_array().cloned().unwrap_or_default();
            return self.obeyed(&key, &run, &name, line.len() - at, &fails);
        }
        self.mem_set(&key, "iter", json!(at + 1));
        self.push_steps(
            json!({"steps": step["steps"], "ip": 0, "kind": "repeat-body", "iter": at + 1}),
        );
        Ok("push")
    }

    fn push_steps(&mut self, body: Value) {
        if let Some(seq) = self.top_mut().map["seq"].as_array_mut() {
            seq.push(body);
        }
    }

    /// End the list, with this many left undone.
    fn obeyed(
        &mut self,
        key: &str,
        run: &str,
        name: &str,
        left: usize,
        fails: &[Value],
    ) -> Result<&'static str, String> {
        self.sealed.remove(run);
        self.mem_set(key, "phase", json!("done"));
        self.bind_answer(&format!("{name}.kept"), json!(left == 0));
        self.bind_answer(&format!("{name}.left"), json!(left));
        if fails.is_empty() {
            return Ok("next");
        }
        self.push_steps(json!({"steps": fails, "ip": 0, "kind": "repeat-body", "iter": 0}));
        Ok("push")
    }
}
