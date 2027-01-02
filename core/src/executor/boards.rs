//! Steps that happen on a board: a move along a way the player chose, and a
//! crossing that opens or closes.
use super::*;
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::boards::play::{self, Limits, Table, Token, Way};
use crate::boards::{Mover, Position, Step, When};

impl Runner {
    fn table(&mut self, step: &Value) -> Result<Table, String> {
        let id = step["board"].as_str().unwrap_or("");
        if !self.boards[id].is_object() {
            // A rule tried on its own has nobody at the table but whoever acts.
            let seats = match self.seats.is_empty() {
                true => vec![json_str(&self.top().map["actor"])],
                false => crate::seats::order(&self.seating, &self.seats),
            };
            self.boards = play::deal(&self.doc, &self.boards, &seats);
        }
        Table::new(&self.doc, &self.boards, id)
    }

    fn keep_board(&mut self, table: &Table) {
        self.boards[&table.board.id] = json!(table.kept);
    }

    pub(super) fn op_board(&mut self, step: &Value) -> Result<&'static str, String> {
        match step["do"].as_str() {
            Some("move") => self.op_go(step),
            Some("crossing") => {
                let mut table = self.table(step)?;
                let id = step["crossing"].as_str().unwrap_or("");
                let open = table.open(id, step["open"].as_str().unwrap_or(""))?;
                self.keep_board(&table);
                let now = if open { "opens" } else { "closes" };
                self.line_top("board", &format!("{id} {now}"));
                if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
                    let open = json!(open);
                    self.bind(name, open, "boolean", "procedure", "temporary", "public");
                }
                Ok("next")
            }
            _ => Err("Choose what happens on the board".into()),
        }
    }

    fn limits(&mut self, step: &Value) -> Result<Limits, String> {
        let mut limit = |key: &str| -> Result<Option<i64>, String> {
            match &step[key] {
                Value::Null => Ok(None),
                node => Ok(Some(int_or_zero(&self.eval(node)?))),
            }
        };
        Ok(Limits {
            points: limit("points")?,
            steps: limit("spaces")?,
            exact: step["exact"] == true,
        })
    }

    /// What a piece may use, with all that its character can pay.
    fn mover(&mut self, table: &Table, token: &Token, limits: Limits) -> Mover {
        let actor = json_str(&self.top().map["actor"]);
        let mut have = BTreeMap::new();
        for id in self.resources.keys().cloned().collect::<Vec<_>>() {
            let least = as_i64(self.resources[&id].get("min")).unwrap_or(0);
            // A number the sheet lacks buys nothing.
            let held = self.amount(&id, &actor).unwrap_or(least);
            have.insert(id, held - least);
        }
        let have = |id: &str| have.get(id).copied().unwrap_or(0);
        table.mover(token, limits, &have)
    }

    /// Every piece this step may move, with what it may use and where it can go.
    fn moves(&mut self, table: &Table, step: &Value) -> Result<Vec<Moves>, String> {
        let actor = json_str(&self.top().map["actor"]);
        let limits = self.limits(step)?;
        let resources = Value::Object(self.resources.clone());
        let names = |id: &str| play::resource_name(&resources, id);
        let pieces = table.pieces(step["piece"].as_str().unwrap_or(""), &actor);
        let pieces = pieces.into_iter().map(|token| {
            let mover = self.mover(table, token, limits);
            let ways = table.ways(token, &mover, &names)?;
            Ok(Moves {
                piece: token.id.clone(),
                place: table.place_of(token),
                at: json!(token.at),
                mover,
                ways,
            })
        });
        let found: Result<Vec<Moves>, String> = pieces.collect();
        Ok(found?
            .into_iter()
            .filter(|row| !row.ways.is_empty())
            .collect())
    }

    /// Let the player choose where a piece goes, pay for the way, and arrive.
    fn op_go(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        match self.mem_phase(&key).as_str() {
            "done" => return Ok("next"),
            // A rule that the move set off has ended, so the piece goes on.
            "called" => return self.walk_on(step, &key),
            _ => {}
        }
        let table = self.table(step)?;
        let moves = self.moves(&table, step)?;
        if moves.is_empty() {
            return self.walked(step, &key, &Walk::default(), "");
        }
        let given = match self.mem_get(&key, "value") {
            None if self.queue.is_empty() => Value::Null,
            None => self.queue.remove(0),
            Some(given) => given.clone(),
        };
        let given = given.get("option").cloned().unwrap_or(given);
        // With several pieces the player first says which one.
        let chosen = self.mem_get(&key, "piece").cloned();
        let chosen = match moves.len() {
            1 => Some(0),
            _ => chosen.and_then(|id| moves.iter().position(|row| row.piece == id)),
        };
        let stay = step["optional"] == true;
        let Some(chosen) = chosen else {
            let rows = moves.iter().map(|row| {
                let label = format!("The one on {}", row.place);
                json!({"id": row.piece, "label": label, "to": row.at})
            });
            if given.is_null() {
                return Ok(self.ask_way(step, &key, rows.collect(), "Which one moves?", stay));
            }
            if stay && given == STAY {
                return self.walked(step, &key, &Walk::default(), "");
            }
            if !moves.iter().any(|row| given == row.piece) {
                return Err("Unknown option".into());
            }
            self.mem_set(&key, "piece", given);
            self.mem_remove(&key, "value");
            return self.op_go(step);
        };
        let Moves {
            piece, mover, ways, ..
        } = &moves[chosen];
        if given.is_null() {
            let rows = ways.iter().map(|way| {
                json!({"id": way.id, "label": way.label, "to": way.arrival.place,
                    "cost": way.arrival.cost, "piece": piece})
            });
            return Ok(self.ask_way(step, &key, rows.collect(), "Where to?", stay));
        }
        if stay && given == STAY {
            return self.walked(step, &key, &Walk::default(), "");
        }
        let way = ways.iter().find(|way| given == way.id);
        let way = way.ok_or("Unknown option")?;
        table.check(piece, mover, &way.arrival.path)?;
        let to = play::place_name(&table.board, &way.arrival.place);
        self.line_top("board", &format!("{piece} to {to}"));
        let token = table
            .token(piece)
            .ok_or("That piece is not on this board")?;
        let walk = Walk {
            piece: piece.clone(),
            whose: token.owner.clone(),
            points: mover
                .allowance
                .as_ref()
                .and_then(|have| have.get(play::MOVE).copied()),
            path: way.arrival.path.clone(),
            ..Walk::default()
        };
        self.mem_set(&key, "walk", json!(walk));
        self.walk_on(step, &key)
    }

    /// Take the steps of a way one by one, paying for each. A rule that a step
    /// sets off runs before the next step. Where such a rule moved the piece, or
    /// left it no way on, the move ends.
    fn walk_on(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        let kept = self.mem_get(key, "walk").cloned().unwrap_or_default();
        let mut walk = Walk::deserialize(kept).map_err(|err| err.to_string())?;
        self.mem_set(key, "phase", json!("walking"));
        loop {
            if !walk.due.is_empty() {
                let procedure = walk.due.remove(0);
                self.mem_set(key, "walk", json!(walk));
                if self.set_off(&procedure, &walk.whose, key)? {
                    return Ok("call");
                }
                continue;
            }
            let mut table = self.table(step)?;
            let Some(token) = table.token(&walk.piece).cloned() else {
                return self.walked(step, key, &walk, "");
            };
            let at = match &token.at {
                Some(Position::Place(place)) => place.clone(),
                _ => String::new(),
            };
            let moved = !walk.at.is_empty() && walk.at != at;
            if walk.stopped || moved {
                return self.walked(step, key, &walk, &at);
            }
            let Some(next) = walk.path.get(walk.taken).cloned() else {
                walk.off(&table, &token, When::Stops, &at, None);
                walk.stopped = true;
                continue;
            };
            if !walk.left {
                walk.off(&table, &token, When::Leaves, &at, None);
                walk.left = true;
                walk.at = at;
                continue;
            }
            let limits = Limits {
                points: walk.points.map(|have| have - walk.spent),
                ..Limits::default()
            };
            let mover = self.mover(&table, &token, limits);
            let ends = (walk.taken == 0, walk.taken + 1 == walk.path.len());
            let Ok(taken) = table.take(&walk.piece, &mover, &next, ends) else {
                walk.off(&table, &token, When::Stops, &at, None);
                walk.stopped = true;
                continue;
            };
            walk.off(
                &table,
                &token,
                When::Crosses,
                &taken.place,
                next.by.as_deref(),
            );
            walk.off(&table, &token, When::Enters, &taken.place, None);
            walk.spent += taken.cost.get(play::MOVE).copied().unwrap_or(0);
            walk.at = taken.place;
            walk.taken += 1;
            walk.left = false;
            self.pay_way(&taken.cost)?;
            self.keep_board(&table);
        }
    }

    /// Run a rule for the character whose piece set it off. False when the rule
    /// does not apply to them now.
    fn set_off(&mut self, procedure: &str, whose: &str, key: &str) -> Result<bool, String> {
        if self.stack.len() >= DEEPEST {
            self.line_top("halt", "bounded repetition");
            return Ok(false);
        }
        let actor = match whose {
            "" => json_str(&self.top().map["actor"]),
            whose => whose.to_string(),
        };
        self.ensure_actor(&actor);
        let parent = Some(self.stack.len() - 1);
        let child = self.open(procedure, &json!({}), &actor, parent)?;
        if child.map.get("status").and_then(Value::as_str) == Some("refused") {
            return Ok(false);
        }
        self.mem_set(key, "phase", json!("called"));
        self.top_mut().map.insert("waiting_call".into(), json!(key));
        self.stack.push(child);
        Ok(true)
    }

    /// The price of a way, beyond the movement that this move alone had.
    fn pay_way(&mut self, cost: &crate::boards::Price) -> Result<(), String> {
        let actor = json_str(&self.top().map["actor"]);
        let frame = self.top().clone_frame();
        for (kind, amount) in cost {
            if *amount > 0 && kind != play::MOVE {
                self.adjust(&frame, kind, &actor, -amount, "cost", true, None)?;
                self.spent += amount;
            }
        }
        Ok(())
    }

    fn ask_way(
        &mut self,
        step: &Value,
        key: &str,
        mut options: Vec<Value>,
        ask: &str,
        stay: bool,
    ) -> &'static str {
        if stay {
            options.push(json!({"id": STAY, "label": "Stay here"}));
        }
        let mut asked = step.clone();
        asked["options"] = options.into();
        if step["prompt"].as_str().is_none_or(str::is_empty) {
            asked["prompt"] = json!(ask);
        }
        self.pause_choice(&asked, key);
        self.pause["board"] = step["board"].clone();
        "wait"
    }

    /// Keep what later steps read of a move: whether it was made, where the piece
    /// is now, and what it used.
    fn walked(
        &mut self,
        step: &Value,
        key: &str,
        walk: &Walk,
        at: &str,
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let values = [
                json!(walk.taken > 0),
                json!(at),
                json!(walk.spent),
                json!(walk.taken),
            ];
            for ((part, kind), value) in play::GIVES.into_iter().zip(values) {
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", "public");
            }
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }
}

/// A move that is being made. It is kept while a rule that it set off runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Walk {
    piece: String,
    whose: String,
    path: Vec<Step>,
    /// Steps of the path that were taken.
    taken: usize,
    /// The movement this move may use, and what it has used.
    points: Option<i64>,
    spent: i64,
    /// Where the last step led. Elsewhere, something else moved the piece.
    at: String,
    /// The rules for leaving this place have run.
    left: bool,
    /// The move is over, apart from the rules it still has to run.
    stopped: bool,
    due: Vec<String>,
}

impl Walk {
    fn off(&mut self, table: &Table, token: &Token, when: When, place: &str, by: Option<&str>) {
        let found = table.sets_off(token, when, place, by).into_iter();
        self.due.extend(found.map(str::to_string));
    }
}

/// Rules within rules, before one that sets itself off is stopped.
const DEEPEST: usize = 8;

/// The answer that leaves the piece where it is. No place has this name.
const STAY: &str = "stay";

struct Moves {
    piece: String,
    at: Value,
    place: String,
    mover: Mover,
    ways: Vec<Way>,
}
