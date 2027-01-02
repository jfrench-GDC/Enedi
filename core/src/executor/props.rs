//! Asking people about the things that stand on their table.
use super::table_talk::Asked;
use super::*;
use crate::{props, table_talk};

impl Runner {
    /// Set a thing up, put it aside, get it back, lose it, or go on only if it stands.
    pub(super) fn op_physical(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let prop = props::find(&self.doc, &step["thing"])
            .cloned()
            .ok_or("This book has no such thing")?;
        let id = json_str(&prop["id"]);
        let held = self.physical.get(&id).cloned().unwrap_or(Value::Null);
        let does = step["do"].as_str().unwrap_or("");
        props::refused(&prop, &held, does)?;
        let actor = json_str(&self.top().map["actor"]);
        let (stands, by, left) = match does {
            "need" => (true, None, Value::Null),
            "fall" => (false, Some(actor), Value::Null),
            _ => {
                let Some((yes, by, left)) = self.vouch(step, &key, &prop, &held, does)? else {
                    return Ok("wait");
                };
                (yes, Some(by), left)
            }
        };
        if let Some(by) = by {
            let state = match (does, stands) {
                ("stop", true) => Some(props::STOPPED),
                ("set_up" | "resume", true) => Some(props::READY),
                ("resume" | "fall", false) => Some(props::LOST),
                _ => None,
            };
            if let Some(state) = state {
                let row = props::record(&held, state, &by, &left);
                self.physical.insert(id.clone(), row);
            }
            let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
            self.events.push(
                json!({"id": "stood", "for": "table", "procedure": procedure, "payload": {
                    "thing": id, "label": prop["label"].as_str().unwrap_or(&id),
                    "state": state, "by": by}}),
            );
        }
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let name = name.to_string();
            self.bind(
                &name,
                json!(stands),
                "boolean",
                "procedure",
                "temporary",
                "public",
            );
        }
        self.mem_set(&key, "phase", json!("done"));
        for part in ["at", "notes", "seats"] {
            self.mem_remove(&key, part);
        }
        Ok("next")
    }

    /// Ask whoever looks after the thing, and then those who have to agree. Gives back
    /// whether it is so, who said it, and how the thing was left.
    fn vouch(
        &mut self,
        step: &Value,
        key: &str,
        prop: &Value,
        held: &Value,
        does: &str,
    ) -> Result<Option<(bool, String, Value)>, String> {
        let asks = props::asks(prop, held, does, step["prompt"].as_str().unwrap_or(""));
        let yes_no = table_talk::open(&json!({"type": "boolean"}), [0, 0]);
        for _ in 0..=2 * table_talk::MOST_TRIES {
            let notes = self.mem_get(key, "notes").cloned().unwrap_or(json!({}));
            if notes["said"].is_null() {
                let asked = self.held_seats(key, "say", &step["by"])?;
                if matches!(&asked, Asked::Seats(seats) if seats.is_empty()) {
                    return Err(table_talk::NOBODY.into());
                }
                let open = match does {
                    "stop" => json!({"write": props::MOST_WORDS}),
                    _ => yes_no.clone(),
                };
                let about = json!({ "words": asks });
                let Some(said) = self.talk(key, &asked, &about, &open)? else {
                    return Ok(None);
                };
                let tries = notes["tries"].as_i64().unwrap_or(0);
                self.go_on(key, "check", json!({"said": said, "tries": tries}));
                continue;
            }
            let said = notes["said"].as_object().cloned().unwrap_or_default();
            let by = said.keys().next().cloned().unwrap_or_default();
            let left: Vec<&str> = said.values().filter_map(Value::as_str).collect();
            let left = match does {
                "stop" => json!(left.join(" ")),
                _ => Value::Null,
            };
            if does != "stop" && said.values().any(|yes| *yes != true) {
                return Ok(Some((false, by, left)));
            }
            let asked = match step["agree"].is_null() {
                true => Asked::Seats(vec![]),
                false => self.held_seats(key, "check", &step["agree"])?,
            };
            let asked = match asked {
                Asked::Seats(seats) => Asked::Seats(
                    (seats.into_iter())
                        .filter(|seat| !said.contains_key(seat))
                        .collect(),
                ),
                gm => gm,
            };
            if matches!(&asked, Asked::Seats(seats) if seats.is_empty()) {
                return Ok(Some((true, by, left)));
            }
            let words = match does {
                "stop" => "Is this how it stands?",
                _ => asks.as_str(),
            };
            let about = json!({"words": words, "why": left});
            let Some(given) = self.talk(key, &asked, &about, &table_talk::verdict())? else {
                return Ok(None);
            };
            let all = given
                .as_object()
                .is_some_and(|rows| rows.values().all(|yes| *yes == true));
            if all || does != "stop" {
                return Ok(Some((all, by, left)));
            }
            // They describe it once more until everybody finds it in the words.
            let tries = notes["tries"].as_i64().unwrap_or(0) + 1;
            if tries >= table_talk::MOST_TRIES {
                break;
            }
            self.go_on(key, "say", json!({ "tries": tries }));
        }
        Err("The table does not agree".into())
    }
}
