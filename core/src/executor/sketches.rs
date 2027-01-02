//! Drawing on what the table keeps, and pointing at what was drawn.
use super::*;
use crate::{sketches, table_talk};

impl Runner {
    fn drawing(&self, canvas: &str) -> Value {
        self.drawings.get(canvas).cloned().unwrap_or(json!({}))
    }

    /// Add marks, take one away, put one back, point at one or count them.
    pub(super) fn op_sketch(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let canvas = (arr(&self.doc, "canvases").into_iter())
            .find(|row| row["id"] == step["canvas"])
            .cloned()
            .ok_or("This book has no such drawing")?;
        let actor = json_str(&self.top().map["actor"]);
        let does = step["do"].as_str().unwrap_or("draw");
        let goes_on = match does {
            "draw" => self.draw(step, &key, &canvas)?,
            "count" => {
                let held = self.drawing(&json_str(&canvas["id"]));
                let found = sketches::meant(&held, step, &actor).len();
                self.keep_sketched(step, "", json!(found), "number", &Value::Null);
                true
            }
            _ => self.point_at(step, &key, &canvas, &actor)?,
        };
        if !goes_on {
            return Ok("wait");
        }
        self.mem_set(&key, "phase", json!("done"));
        self.mem_remove(&key, "seats");
        Ok("next")
    }

    fn draw(&mut self, step: &Value, key: &str, canvas: &Value) -> Result<bool, String> {
        let id = json_str(&canvas["id"]);
        let held = self.drawing(&id);
        let seats = match self.mem_get(key, "seats").cloned() {
            Some(seats) => questions::arr_strings(Some(&seats)),
            None => {
                let seats = match step["by"]["who"].as_str() {
                    None => vec![json_str(&self.top().map["actor"])],
                    Some(_) => self.asked_seats(&step["by"])?,
                };
                self.mem_set(key, "seats", json!(seats));
                seats
            }
        };
        if seats.is_empty() {
            return Err(table_talk::NOBODY.into());
        }
        if arr(&held, "marks").len() + seats.len() > sketches::MOST_MARKS {
            return Err(sketches::FULL.into());
        }
        let each: Obj = (seats.iter())
            .map(|seat| (seat.clone(), sketches::open(canvas, &held, step, seat)))
            .collect();
        let prompt = match step["prompt"].as_str().unwrap_or("").trim() {
            "" => format!(
                "Draw on {}",
                canvas["label"].as_str().unwrap_or("the drawing")
            ),
            words => words.to_string(),
        };
        let Some(given) = self.ask_each(key, &seats, each, &prompt, &Value::Null)? else {
            return Ok(false);
        };
        let layer = sketches::layer(canvas, step).cloned();
        let mut made = held["made"].as_i64().unwrap_or(0);
        let mut all: Vec<Value> = arr(&held, "marks").into_iter().cloned().collect();
        let mut total = 0;
        for seat in &seats {
            let mates = crate::seats::meant(
                "team",
                &crate::seats::order(&self.seating, &self.seats),
                seat,
                "",
                &self.seating["team"],
            );
            let to = sketches::meant_for(layer.as_ref(), seat, &mates);
            let mut new = vec![];
            for mark in given[seat.as_str()].as_array().into_iter().flatten() {
                made += 1;
                let mut mark = mark.clone();
                mark["id"] = json!(format!("{id}-{made}"));
                mark["by"] = json!(seat);
                for (part, value) in [("layer", &step["layer"]), ("to", &to)] {
                    if !value.is_null() {
                        mark[part] = value.clone();
                    }
                }
                new.push(mark);
            }
            total += new.len();
            self.sketched("draw", seat, canvas, &new, &to);
            all.extend(new);
        }
        if all.len() > sketches::MOST_MARKS {
            return Err(sketches::FULL.into());
        }
        self.drawings
            .insert(id, json!({"marks": all, "made": made}));
        self.keep_sketched(step, "", json!(total), "number", &Value::Null);
        Ok(true)
    }

    /// Have the acting character name one mark, and do with it what the step says.
    fn point_at(
        &mut self,
        step: &Value,
        key: &str,
        canvas: &Value,
        actor: &str,
    ) -> Result<bool, String> {
        let id = json_str(&canvas["id"]);
        let does = step["do"].as_str().unwrap_or("");
        let held = self.drawing(&id);
        let found: Vec<Value> = (sketches::meant(&held, step, actor).into_iter())
            .cloned()
            .collect();
        if found.is_empty() {
            if step["none"] != "skip" {
                return Err(sketches::NO_MARK.into());
            }
            if does == "choose" {
                self.point_kept(step, &Value::Null);
            }
            return Ok(true);
        }
        let options: Vec<Value> = (found.iter())
            .map(|mark| {
                let label = format!("{} ({})", sketches::says(mark), sketches::place(mark));
                json!({"id": mark["id"], "label": label, "value": mark["id"]})
            })
            .collect();
        let each = json!({ actor: {"options": options} });
        let prompt = match step["prompt"].as_str().unwrap_or("").trim() {
            "" => "Choose a mark",
            words => words,
        };
        let each = each.as_object().cloned().unwrap_or_default();
        let Some(given) = self.ask_each(key, &[actor.to_string()], each, prompt, &Value::Null)?
        else {
            return Ok(false);
        };
        let mark = (found.iter())
            .find(|mark| mark["id"] == given[actor])
            .ok_or(sketches::NO_MARK)?;
        if does == "choose" {
            self.point_kept(step, mark);
        } else {
            let mut held = held.clone();
            for row in held["marks"].as_array_mut().into_iter().flatten() {
                if row["id"] == mark["id"] {
                    match does {
                        "remove" => row["gone"] = json!({ "by": actor }),
                        _ => {
                            row.as_object_mut().map(|row| row.remove("gone"));
                        }
                    }
                }
            }
            self.drawings.insert(id, held);
        }
        self.sketched(does, actor, canvas, std::slice::from_ref(mark), &mark["to"]);
        Ok(true)
    }

    /// What later steps can read about the mark that was pointed at.
    fn point_kept(&mut self, step: &Value, mark: &Value) {
        let (said, by) = match mark.is_null() {
            true => (String::new(), String::new()),
            false => (sketches::says(mark), json_str(&mark["by"])),
        };
        let at = |side: usize| json!(mark["points"][0][side].as_i64().unwrap_or(0));
        for (part, value, kind) in [
            ("", json!(said), "text"),
            (".by", json!(by), "text"),
            (".across", at(0), "number"),
            (".up", at(1), "number"),
        ] {
            self.keep_sketched(step, part, value, kind, &mark["to"]);
        }
    }

    fn keep_sketched(&mut self, step: &Value, part: &str, value: Value, kind: &str, to: &Value) {
        let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) else {
            return;
        };
        let name = format!("{name}{part}");
        self.bind(&name, value, kind, "procedure", "temporary", "public");
        if to.is_array() {
            self.top_mut().map["locals_meta"][name.as_str()]["told"] =
                json!({"from": to[0], "to": to});
        }
    }

    fn sketched(&mut self, does: &str, by: &str, canvas: &Value, marks: &[Value], to: &Value) {
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        let mut said = json!({"does": does, "by": by, "canvas": canvas["id"],
            "label": canvas["label"], "marks": marks});
        if to.is_array() {
            said["to"] = to.clone();
        }
        self.events.push(
            json!({"id": "sketched", "for": "table", "procedure": procedure, "payload": said}),
        );
    }
}
