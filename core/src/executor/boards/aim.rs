//! Steps that turn a piece, aim at one, sweep an area or drive a piece along.
use super::*;
use crate::boards::aim::{self, Anchor, Area};
use crate::boards::pick::settle;

/// Where a frame keeps the area that it swept last.
const AREA: &str = "board_area";

impl Runner {
    pub(super) fn last_area(&self) -> Value {
        let mut at = self.stack.len().checked_sub(1);
        while let Some(frame) = at.and_then(|at| self.stack.get(at)) {
            if let Some(places) = frame.map.get(AREA) {
                return places.clone();
            }
            at = frame.parent;
        }
        json!([])
    }

    pub(super) fn op_aim(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        match self.mem_phase(&key).as_str() {
            "done" => return Ok("next"),
            "called" => return self.walk_on(step, &key),
            _ => {}
        }
        let mut table = self.table(step)?;
        let actor = json_str(&self.top().map["actor"]);
        let moved = self.moved_piece();
        let moved = moved.as_deref();
        let step = &self.with_tile(step);
        let eyes = self.eyes(step, &table)?;
        let view = eyes.as_ref().unwrap_or(&table);
        if step["do"] == "sweep" {
            return self.op_sweep(step, &key, (&table, view), &actor, moved);
        }
        let stay = step["optional"] == true;
        let mut eval = |node: &Value| self.eval(node);
        let from = settle(&step["from"], &mut eval)?;
        let from: Vec<Anchor> = view.anchors(&from, &actor, moved);
        let found = view.chosen(step, &actor, moved, &mut eval)?;
        let mut found: Vec<Token> = found.into_iter().cloned().collect();
        let mut turns = BTreeMap::new();
        if step["do"] == "face" {
            for token in &found {
                turns.insert(token.id.clone(), table.turns(step, token, &mut eval)?);
            }
            found.retain(|token| !turns[&token.id].is_empty());
        }
        if step["do"] == "drive" {
            found.retain(|token| table.facing(token).is_some());
        }
        if found.is_empty() {
            return self.aimed(step, &key, None, (0, 0));
        }
        let mut given = self.answer_kept(&key);
        if stay && given == STAY {
            return self.aimed(step, &key, None, (0, 0));
        }
        let groups = view.groups(&found);
        // One question is enough when it can also say no.
        let asks_more = step["do"] == "face" && step["spaces"].is_null();
        let chosen = match self.mem_get(&key, "piece").cloned() {
            None if groups.len() == 1 && (!stay || asks_more) => Some(json!(groups[0].id)),
            None if given.is_null() => {
                let rows = groups.iter().map(|row| {
                    let token = table.token(&row.id);
                    let label = match token.filter(|_| step["do"] == "aim") {
                        // What it costs to aim there is seen before choosing.
                        Some(token) => match view.aimed(token, &from) {
                            (_, 0) => row.label.clone(),
                            (_, cover) => format!("{} · cover {cover}", row.label),
                        },
                        None => row.label.clone(),
                    };
                    json!({"id": row.id, "label": label, "whose": row.owner, "to": row.at})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "Which piece?", stay));
            }
            None => {
                let piece = std::mem::take(&mut given);
                self.mem_remove(&key, "value");
                self.mem_set(&key, "piece", piece.clone());
                Some(piece)
            }
            piece => piece,
        };
        let token = found
            .iter()
            .find(|token| chosen.as_ref().is_some_and(|id| *id == token.id.as_str()));
        let token = token.ok_or("Unknown option")?.clone();
        match step["do"].as_str() {
            Some("aim") => {
                let found = view.aimed(&token, &from);
                self.line_top("board", &format!("{} is aimed at", token.id));
                self.aimed(step, &key, Some(&token), found)
            }
            Some("drive") => {
                let parts = aim::parts(step);
                let (path, faces) = table.driven(&token, &parts);
                let steps = parts
                    .iter()
                    .filter(|part| matches!(&***part, "ahead" | "back"));
                if let Some(side) = faces.first() {
                    table.face(&token.id, *side);
                    self.keep_board(&table);
                }
                self.line_top("board", &format!("{} drives", token.id));
                let walk = Walk {
                    piece: token.id.clone(),
                    whose: token.owner.clone(),
                    made: true,
                    path,
                    wanted: Some(steps.count()),
                    faces,
                    ..Walk::default()
                };
                self.mem_set(&key, "walk", json!(walk));
                self.walk_on(step, &key)
            }
            _ => {
                let sides = turns.remove(&token.id).unwrap_or_default();
                let place = match &token.at {
                    Some(Position::Place(place)) => place.clone(),
                    _ => String::new(),
                };
                let id = |side: &u8| format!("side-{side}");
                let side = match sides.as_slice() {
                    [one] => *one,
                    _ if given.is_null() => {
                        let rows = sides.iter().map(
                            |side| json!({"id": id(side), "label": table.side_name(&place, *side)}),
                        );
                        let ask = "Which way does it face?";
                        return Ok(self.ask_way(step, &key, rows.collect(), ask, stay));
                    }
                    _ => {
                        let side = sides.iter().find(|side| given == id(side));
                        *side.ok_or("Unknown option")?
                    }
                };
                table.face(&token.id, side);
                self.keep_board(&table);
                self.line_top("board", &format!("{} turns", token.id));
                self.aimed(step, &key, Some(&token), (0, 0))
            }
        }
    }

    /// Cover an area, and keep which pieces are in it and whose they are.
    fn op_sweep(
        &mut self,
        step: &Value,
        key: &str,
        (table, view): (&Table, &Table),
        actor: &str,
        moved: Option<&str>,
    ) -> Result<&'static str, String> {
        let areas = view.areas(step, actor, moved, &mut |node| self.eval(node))?;
        let stay = step["optional"] == true;
        let given = match areas.is_empty() {
            true => Value::Null,
            false => self.answer_kept(key),
        };
        let none = Area {
            place: String::new(),
            from: None,
            places: vec![],
        };
        let area = match areas.as_slice() {
            [] => &none,
            _ if stay && given == STAY => &none,
            [one] if !stay => one,
            _ if given.is_null() => {
                let rows = areas.iter().map(|area| {
                    let mut name = play::place_name(&table.board, &area.place);
                    if let Some(from) = &area.from {
                        let from = play::place_name(&table.board, from);
                        name = format!("{name} from {from}");
                    }
                    let label = aim::label(&name, view.hit(step, area, actor).len());
                    json!({"id": area.id(), "label": label, "to": area.place})
                });
                return Ok(self.ask_way(step, key, rows.collect(), "Where to?", stay));
            }
            _ => {
                let area = areas.iter().find(|area| given == area.id());
                area.ok_or("Unknown option")?
            }
        };
        let hit = table.hit(step, area, actor);
        if !area.place.is_empty() {
            let name = play::place_name(&table.board, &area.place);
            let all = format!("{} hit at {name}", hit.len());
            self.board_line(table, &all, "an area is hit");
        }
        self.top_mut().map.insert(AREA.into(), json!(area.places));
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let read = self.read_by(step);
            for (part, kind) in play::gives(step) {
                let value = match *part {
                    ".count" => json!(hit.len()),
                    ".place" => json!(area.place),
                    _ => json!(!hit.is_empty()),
                };
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", read);
            }
            let owners: Vec<String> = hit.iter().map(|token| token.owner.clone()).collect();
            self.keep_owners(name, owners.into_iter());
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }

    /// Keep what later steps read of a piece that was turned or aimed at.
    fn aimed(
        &mut self,
        step: &Value,
        key: &str,
        token: Option<&Token>,
        (far, cover): (i64, i64),
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let at = token.and_then(|token| match &token.at {
                Some(Position::Place(place)) => Some(place.clone()),
                _ => None,
            });
            let read = self.read_by(step);
            for (part, kind) in play::gives(step) {
                let value = match *part {
                    ".place" => json!(at.clone().unwrap_or_default()),
                    ".spaces" => json!(far),
                    ".cover" => json!(cover),
                    ".hit" => json!(false),
                    _ => json!(token.is_some()),
                };
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", read);
            }
            self.keep_owners(name, token.iter().map(|token| token.owner.clone()));
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }
}
