//! Steps that happen on a board: a move along a way the player chose, and a
//! crossing that opens or closes.
use super::*;
use std::collections::BTreeMap;

use crate::boards::play::{self, Limits, Table, Way};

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

    /// Every piece this step may move, with what it may use and where it can go.
    fn moves(&mut self, table: &Table, step: &Value) -> Result<Vec<Moves>, String> {
        let actor = json_str(&self.top().map["actor"]);
        let limits = self.limits(step)?;
        let mut have = BTreeMap::new();
        for id in self.resources.keys().cloned().collect::<Vec<_>>() {
            let least = as_i64(self.resources[&id].get("min")).unwrap_or(0);
            // A number the sheet lacks buys nothing.
            let held = self.amount(&id, &actor).unwrap_or(least);
            have.insert(id, held - least);
        }
        let have = |id: &str| have.get(id).copied().unwrap_or(0);
        let resources = Value::Object(self.resources.clone());
        let names = |id: &str| play::resource_name(&resources, id);
        let pieces = table.pieces(step["piece"].as_str().unwrap_or(""), &actor);
        let pieces = pieces.into_iter().map(|token| {
            let mover = table.mover(token, limits, &have);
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
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let mut table = self.table(step)?;
        let moves = self.moves(&table, step)?;
        if moves.is_empty() {
            return self.moved(step, &key, None);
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
                return self.moved(step, &key, None);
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
            return self.moved(step, &key, None);
        }
        let way = ways.iter().find(|way| given == way.id);
        let way = way.ok_or("Unknown option")?;
        table.go(piece, mover, &way.arrival.path)?;
        self.pay_way(&way.arrival.cost)?;
        self.keep_board(&table);
        let to = play::place_name(&table.board, &way.arrival.place);
        self.line_top("board", &format!("{piece} to {to}"));
        self.moved(step, &key, Some(way))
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

    /// Keep what later steps read of a move: whether it was made, where it went,
    /// and what it used.
    fn moved(
        &mut self,
        step: &Value,
        key: &str,
        way: Option<&Way>,
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let spent = way.and_then(|way| way.arrival.cost.get(play::MOVE));
            let crossed = way.map_or(0, |way| way.arrival.path.len());
            let place = way.map_or("", |way| way.arrival.place.as_str());
            let values = [
                json!(way.is_some()),
                json!(place),
                json!(spent.copied().unwrap_or(0)),
                json!(crossed),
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

/// The answer that leaves the piece where it is. No place has this name.
const STAY: &str = "stay";

struct Moves {
    piece: String,
    at: Value,
    place: String,
    mover: crate::boards::Mover,
    ways: Vec<Way>,
}
