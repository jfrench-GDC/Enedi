//! Turning a spinner.
use super::*;
use crate::{contests, spinners};

impl Runner {
    pub(super) fn op_spin(&mut self, step: &Value) -> Result<&'static str, String> {
        let parts: Vec<Value> = arr(step, "parts").into_iter().cloned().collect();
        let mut widths = Vec::new();
        for part in &parts {
            widths.push(match &part["width"] {
                Value::Null => 1,
                width => int_or_zero(&self.eval(width)?),
            });
        }
        let Some(whole) = spinners::whole(&widths) else {
            return Err("This spinner has no part that can come up".into());
        };
        let name = json_str(&step["as"]);
        // With one place left there is nothing to throw for.
        let place = match whole {
            1 => 1,
            _ => match self.draw_faces(&name, 1, whole)? {
                Some(faces) => faces.first().copied().unwrap_or(1),
                None => return Ok("wait"),
            },
        };
        let at = spinners::part_at(&widths, place).ok_or("Invalid spin")?;
        let part = &parts[at];
        let label = part["label"].as_str().or(part["id"].as_str());
        let label = label.unwrap_or("").to_string();
        let sight = step["visibility"].as_str().unwrap_or("public").to_string();
        let worth = match &part["worth"] {
            Value::Null => 0,
            worth => int_or_zero(&self.eval(worth)?),
        };
        self.top_mut().map["locals"][contests::ledger(&name)] =
            json!({"id": part["id"], "value": worth});
        match spinners::worth(step) {
            true => self.bind(
                &name,
                json!(worth),
                "number",
                "procedure",
                "temporary",
                &sight,
            ),
            false => self.bind(
                &name,
                json!(label),
                "text",
                "procedure",
                "temporary",
                &sight,
            ),
        }
        if sight == "public" {
            self.line_top("spin", &label);
        }
        Ok("next")
    }

    /// A bag with nothing in it. Gives whether the draw can go on.
    pub(super) fn bag_filled(&mut self, step: &Value, source: &str) -> Result<bool, String> {
        match step["empty"].as_str().unwrap_or("skip") {
            "refuse" => Err("There is nothing left to draw".into()),
            "refill" => {
                let from = json_str(&step["refill"]);
                let pile = self.zones.get_mut(&from).and_then(Value::as_array_mut);
                let pile = pile.map(std::mem::take).unwrap_or_default();
                if pile.is_empty() {
                    return Ok(false);
                }
                self.zones.insert(source.to_string(), json!(pile));
                self.line_top("refill", source);
                Ok(true)
            }
            _ => Ok(false),
        }
    }
}
