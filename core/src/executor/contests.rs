//! Running a contest, and holding a score against the author's bands.
use super::*;
use crate::contests::{self, Scores};

impl Runner {
    /// Everyone in the collection throws. At a table the dice come one seat at a
    /// time, so what was thrown and who still has to throw is kept between them.
    pub(super) fn op_contest(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        let held = self.mem_get(&key, "contest").cloned();
        let (rows, mut scores, mut owed): (Vec<Value>, Vec<Scores>, Vec<usize>) = match held {
            Some(held) => serde_json::from_value(held).map_err(|_| "Invalid contest")?,
            None => {
                let rows = self.open_to(step)?;
                let owed = (0..rows.len()).collect();
                let scores = vec![vec![]; rows.len()];
                (rows, scores, owed)
            }
        };
        let keep = step["keep"].as_str().unwrap_or("all");
        let ties = step["ties"].as_str().unwrap_or("all");
        let lower_wins = step["lower_wins"] == true;
        loop {
            let Some(at) = owed.first().copied() else {
                let rounds = scores.iter().map(Vec::len).max().unwrap_or(0);
                if ties == "again" && rounds <= contests::MOST_ROUNDS {
                    owed = contests::tied(&scores, keep, lower_wins);
                }
                if owed.is_empty() {
                    break;
                }
                continue;
            };
            let Some(score) = self.throw_for(step, &rows[at])? else {
                self.mem_set(&key, "contest", json!([rows, scores, owed]));
                return Ok("wait");
            };
            scores[at].push(score);
            owed.remove(0);
        }
        self.mem_remove(&key, "contest");
        let mut reached = Vec::new();
        for (row, scores) in rows.iter().zip(&scores) {
            let need = self.about(row, |run| run.eval(&step["against"]))?;
            let need = int_or_zero(&need);
            let score = scores.first().copied().unwrap_or(0);
            reached.push(if lower_wins {
                score <= need
            } else {
                score >= need
            });
        }
        let places = contests::places(&scores, lower_wins);
        let kept = contests::kept(&scores, &reached, keep, ties, lower_wins);
        let kept = kept.into_iter().map(|at| {
            let mut row = rows[at].clone();
            row["amount"] = json!(scores[at][0]);
            row["place"] = json!(places[at]);
            row
        });
        let kept = kept.collect();
        self.keep_picked(step, kept);
        Ok("next")
    }

    /// One character's dice, and what they come to. `None` while the table has
    /// not thrown them yet.
    fn throw_for(&mut self, step: &Value, row: &Value) -> Result<Option<i64>, String> {
        let number = |run: &mut Self, field: &str, otherwise: i64| match &step[field] {
            Value::Null => Ok(otherwise),
            node => run
                .about(row, |run| run.eval(node))
                .map(|n| int_or_zero(&n)),
        };
        let count = number(self, "count", 1)?.max(0);
        let sides = number(self, "sides", 6)?;
        let success_at = number(self, "success_at", 0)?;
        let bonus = number(self, "bonus", 0)?;
        let seat = json_str(&row["value"]);
        let name = format!("{}.{seat}", json_str(&step["as"]));
        let faces = match count {
            0 => vec![],
            _ => match self.draw_faces(&name, count, sides)? {
                Some(faces) => faces,
                None => return Ok(None),
            },
        };
        let mode = step["mode"].as_str().unwrap_or("sum");
        let score = contests::score(mode, &faces, success_at);
        let score = score.and_then(|score| score.checked_add(bonus));
        let score = score.ok_or("Total overflow")?;
        if !faces.is_empty() {
            let frame = &self.top().map;
            let dice: Vec<Value> = (faces.iter())
                .map(|face| json!({"sides": sides, "face": face}))
                .collect();
            let mut shown = json!({
                "procedure": frame["id"], "label": frame["procedure"]["label"], "name": name,
                "owner": seat, "dice": dice, "total": score, "counts": mode == "successes",
                "visibility": step["visibility"].as_str().unwrap_or("public"),
            });
            if bonus != 0 {
                shown["bonus"] = json!(bonus);
            }
            self.rolled.push(shown);
        }
        Ok(Some(score))
    }

    /// Find the first band, from the top of the list, that this score fits.
    pub(super) fn op_grade(&mut self, step: &Value) -> Result<&'static str, String> {
        let value = int_or_zero(&self.eval(&step["value"])?);
        let mut found = Value::Null;
        for band in arr(step, "bands") {
            let from = match &band["from"] {
                Value::Null => i64::MIN,
                node => int_or_zero(&self.eval(node)?),
            };
            if value >= from && (band["when"].is_null() || self.truth_at(&band["when"])?) {
                found = band.clone();
                break;
            }
        }
        let name = json_str(&step["as"]);
        let label = found["label"].as_str().or(found["id"].as_str());
        let label = label.unwrap_or("").to_string();
        self.top_mut().map["locals"][contests::ledger(&name)] =
            json!({"id": found["id"], "value": value});
        self.bind(
            &name,
            json!(label),
            "text",
            "procedure",
            "temporary",
            "public",
        );
        self.line_top("grade", &label);
        Ok("next")
    }

    /// Whether a grade gave one of the results a rule names.
    pub(super) fn graded(&self, node: &Value) -> bool {
        let name = json_str(&node["graded"]);
        let found = &self.top().map["locals"][contests::ledger(&name)]["id"];
        match &node["is"] {
            Value::Array(rows) => rows.contains(found),
            one => !found.is_null() && one == found,
        }
    }
}
