//! Giving others the chance to object, and proving a claim.
use super::*;
use crate::{claims, commitments, selection};

impl Runner {
    /// Wait until somebody objects or everyone has let it stand.
    pub(super) fn op_challenge(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let put = |all: &mut Self| {
            let seats = all.asked_seats(&step["ask"])?;
            let window = claims::opened(step, &seats);
            Ok(json!({"participants": claims::waiting(&window), "window": window}))
        };
        let Some(window) = self.joint(step, &key, put)? else {
            return Ok("wait");
        };
        let name = step["as"].as_str().unwrap_or("").to_string();
        let mut ledger = Obj::new();
        for seat in window["let"].as_array().into_iter().flatten() {
            ledger.insert(json_str(seat), json!(claims::LET));
        }
        let mut objected = vec![];
        if let Some(seat) = window["by"].as_str() {
            ledger.insert(seat.into(), json!(claims::OBJECTED));
            objected
                .push(json!({"seat": seat, "picks": [{"id": claims::OBJECTED, "value": true}]}));
        }
        self.keep_answers(&name, Value::Object(ledger));
        self.bind_answer(&name, json!(!objected.is_empty()));
        self.top_mut().map["locals"][commitments::rows_name(&name)] = json!(objected);
        Ok("next")
    }

    /// Hold a claim against what the acting player really has.
    pub(super) fn op_prove(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        let evidence: Vec<Value> = if let Some(question) = step["asked"].as_str() {
            let claimed = self.eval_maybe(step.get("is"))?;
            let set = self.sealed.get(question).cloned().unwrap_or(Value::Null);
            let own = set["rows"].as_array().into_iter().flatten();
            let own = own.filter(|row| row["seat"] == actor.as_str());
            own.flat_map(|row| row["picks"].as_array().into_iter().flatten())
                .filter(|pick| pick["value"] == claimed || pick["id"] == claimed)
                .take(1)
                .cloned()
                .collect()
        } else {
            let needs = self.number_or(step, "needs", 1)?.max(1) as usize;
            let name = json_str(&step["picked"]);
            let held = self.top().map["locals"][selection::ledger(&name)].clone();
            let found = selection::rows(&held, &Value::Null);
            match found.len() >= needs {
                true => found.into_iter().take(needs).cloned().collect(),
                false => vec![],
            }
        };
        let name = step["as"].as_str().unwrap_or("").to_string();
        self.bind_answer(&name, json!(!evidence.is_empty()));
        if !evidence.is_empty() && step["shows"] != "nothing" {
            // Only the words, for an id could be followed from pile to pile.
            let shown: Vec<Value> = evidence
                .iter()
                .map(|row| json!({"label": row["label"]}))
                .collect();
            self.tell_opened(&json!([{"seat": actor, "picks": shown}]));
        }
        Ok("next")
    }
}
