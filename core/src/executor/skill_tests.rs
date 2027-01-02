//! Having a player push a piece along a board that the book describes.
use super::*;
use crate::skill_tests::{self as skill, Push};

impl Runner {
    fn board(&self, step: &Value) -> Result<Value, String> {
        arr(&self.doc, "surfaces")
            .into_iter()
            .find(|row| row["id"] == step["surface"])
            .cloned()
            .ok_or_else(|| "This book has no such board".into())
    }

    fn pieces_on(&self, board: &Value) -> Vec<Value> {
        let held = self.pushed.get(&json_str(&board["id"]));
        let held = held.and_then(|held| held["pieces"].as_array());
        held.cloned().unwrap_or_default()
    }

    /// Push a piece, count what lies there, or clear the board.
    pub(super) fn op_launch(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let board = self.board(step)?;
        let pieces = self.pieces_on(&board);
        let actor = json_str(&self.top().map["actor"]);
        match step["do"].as_str().unwrap_or("push") {
            "clear" => {
                self.pushed.remove(&json_str(&board["id"]));
            }
            "count" => {
                let whose = step["whose"].as_str().unwrap_or("own");
                self.push_scored(step, skill::total(&board, &pieces, whose, &actor));
            }
            _ => {
                let Some(points) = self.push(step, &key, &board, pieces, &actor)? else {
                    return Ok("wait");
                };
                self.push_scored(step, points);
            }
        }
        self.mem_set(&key, "phase", json!("done"));
        Ok("next")
    }

    fn push_scored(&mut self, step: &Value, points: i64) {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let name = name.to_string();
            self.bind(
                &name,
                json!(points),
                "number",
                "procedure",
                "temporary",
                "public",
            );
        }
    }

    /// Ask for a push and carry it out. Gives back what the piece scores, or
    /// nothing while the question is open.
    fn push(
        &mut self,
        step: &Value,
        key: &str,
        board: &Value,
        pieces: Vec<Value>,
        actor: &str,
    ) -> Result<Option<i64>, String> {
        let room = pieces.len() < skill::MOST_PIECES
            && skill::free_start(board, &pieces, skill::width(board) / 2).is_some();
        if !room {
            if step["none"] == "skip" {
                return Ok(Some(0));
            }
            return Err(skill::NO_ROOM.into());
        }
        if self.mem_get(key, "value").is_none() && !self.queue.is_empty() {
            let value = self.queue.remove(0);
            self.mem_set(key, "value", value);
        }
        let Some(given) = self.mem_get(key, "value").cloned() else {
            self.pause_choice(step, key);
            let mut open = skill::shown(board, &pieces, str::to_string);
            open["wobble"] = json!(step["wobble"].as_i64().unwrap_or(0));
            self.pause["launch"] = open;
            return Ok(None);
        };
        let push = Push::read(given.get("push").unwrap_or(&given))
            .ok_or("Say where it starts, what it is aimed at and how hard")?;
        skill::refused(board, &pieces, push)?;
        // The table draws how far it goes astray, whichever way the push was given.
        let most = step["wobble"]
            .as_i64()
            .unwrap_or(0)
            .clamp(0, skill::MOST_WOBBLE);
        let (mut aside, mut harder) = (0, 0);
        if most > 0 {
            aside = self.rng.index(2 * most + 1) - most;
            harder = self.rng.index(2 * most + 1) - most;
        }
        let went = skill::astray(board, push, aside, harder);
        let name = json_str(&board["id"]);
        let made = self
            .pushed
            .get(&name)
            .map_or(0, |held| int_or_zero(&held["made"]))
            + 1;
        let new = json!({"id": format!("{name}-{made}"), "by": actor});
        let (stay, gone) = skill::launch(board, &pieces, &new, went);
        let mine = stay.iter().find(|piece| piece["id"] == new["id"]);
        let points = mine.map_or(0, |piece| skill::points(board, piece));
        let zone = mine.and_then(|piece| {
            skill::zone(board, int_or_zero(&piece["x"]), int_or_zero(&piece["y"]))
        });
        let others: Vec<Value> = (pieces.iter())
            .filter(|piece| gone.contains(&piece["id"]))
            .map(|piece| piece["by"].clone())
            .collect();
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(
            json!({"id": "launched", "for": "table", "procedure": procedure, "payload": {
                "by": actor, "board": name, "push": push.to_value(), "went": went.to_value(),
                "off": mine.is_none(), "points": points, "gone": others,
                "zone": zone.map_or(Value::Null, |zone| zone["label"].clone())}}),
        );
        self.pushed
            .insert(name, json!({"pieces": stay, "made": made}));
        Ok(Some(points))
    }
}
