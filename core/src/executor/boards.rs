//! Steps that happen on a board: a move along a way the player chose, and a
//! crossing that opens or closes.
use super::*;

mod aim;

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::boards::pick;
use crate::boards::play::{self, Limits, Table, Token, Way};
use crate::boards::unseen;
use crate::boards::{Mover, Position, Step, When};

impl Runner {
    fn table(&mut self, step: &Value) -> Result<Table, String> {
        let id = step["board"].as_str().unwrap_or("");
        let own = format!("{id}@{}", json_str(&self.top().map["actor"]));
        if !self.boards[id].is_object() && !self.boards[&own].is_object() {
            // A rule tried on its own has nobody at the table but whoever acts.
            let seats = match self.seats.is_empty() {
                true => vec![json_str(&self.top().map["actor"])],
                false => crate::seats::order(&self.seating, &self.seats),
            };
            self.boards = play::deal(&self.doc, &self.boards, &seats);
        }
        let actor = json_str(&self.top().map["actor"]);
        Table::new(&self.doc, &self.boards, id, &actor)
    }

    fn keep_board(&mut self, table: &Table) {
        let mut kept = table.kept.clone();
        unseen::remember(&table.board, &mut kept);
        self.boards[&table.key] = json!(kept);
    }

    /// The board as the acting player may know it, where that is less than all.
    /// What a question offers comes from this, and what happens does not.
    fn eyes(&self, step: &Value, table: &Table) -> Result<Option<Table>, String> {
        if !table.hides() {
            return Ok(None);
        }
        let actor = json_str(&self.top().map["actor"]);
        let seen = unseen::seen(&self.doc, &self.boards, &actor);
        let id = step["board"].as_str().unwrap_or("");
        Table::new(&self.doc, &seen, id, &actor).map(Some)
    }

    /// Who may read what this step leaves behind.
    fn read_by(&mut self, step: &Value) -> &'static str {
        match self.table(step) {
            Ok(table) if !table.hides() => "public",
            _ => unseen::OWNER,
        }
    }

    /// Note what happened, without the place where others may not know it.
    fn board_line(&mut self, table: &Table, all: &str, little: &str) {
        let text = if table.hides() { little } else { all };
        self.line_top("board", text);
    }

    pub(super) fn op_board(&mut self, step: &Value) -> Result<&'static str, String> {
        match step["do"].as_str() {
            Some("move") => self.op_go(step),
            Some("put" | "take" | "become" | "push" | "jump") => self.op_pick(step),
            Some("face" | "aim" | "sweep" | "drive") => self.op_aim(step),
            Some("show" | "conceal" | "expose") => self.op_pick(step),
            Some("seek") => self.op_seek(step),
            Some("lay" | "turn" | "shift" | "lift" | "reveal") => self.op_tile(step),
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

    fn board_limits(&mut self, step: &Value) -> Result<Limits, String> {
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
        let limits = self.board_limits(step)?;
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
        let eyes = self.eyes(step, &table)?;
        let view = eyes.as_ref().unwrap_or(&table);
        let moves = self.moves(view, step)?;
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
        view.check(piece, mover, &way.arrival.path)?;
        let to = play::place_name(&table.board, &way.arrival.place);
        self.board_line(
            &table,
            &format!("{piece} to {to}"),
            &format!("{piece} moves"),
        );
        let token = table
            .token(piece)
            .ok_or("That piece is not on this board")?;
        let walk = Walk {
            piece: piece.clone(),
            whose: token.owner.clone(),
            made: true,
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
        let piece = json!(walk.piece);
        self.top_mut().map.insert("board_piece".into(), piece);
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
            let mut mover = self.mover(&table, &token, limits);
            if walk.wanted.is_some() {
                mover.allowance = None;
            }
            let ends = (walk.taken == 0, walk.taken + 1 == walk.path.len());
            let Ok(taken) = table.take(&walk.piece, &mover, &next, ends) else {
                walk.off(&table, &token, When::Stops, &at, None);
                walk.stopped = true;
                continue;
            };
            match walk.faces.get(walk.taken + 1) {
                Some(side) => table.face(&walk.piece, *side),
                None if walk.wanted.is_none() => table.look_along(&walk.piece, &at, &taken.place),
                None => {}
            }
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
            if walk.wanted.is_none() {
                self.pay_way(&taken.cost)?;
            }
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
        let boards = self.doc["boards"].as_array().into_iter().flatten();
        let own = { boards }.any(|row| row["id"] == step["board"] && row["each"] == true);
        let actor = json_str(&self.top().map["actor"]);
        self.pause["board"] = match own {
            true => json!(format!("{}@{actor}", json_str(&step["board"]))),
            false => step["board"].clone(),
        };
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
            let read = self.read_by(step);
            for (part, kind) in play::gives(step) {
                let value = match *part {
                    ".place" => json!(at),
                    ".spent" => json!(walk.spent),
                    ".spaces" => json!(walk.taken),
                    ".hit" => json!(walk.wanted.is_some_and(|most| walk.taken < most)),
                    _ if walk.wanted.is_some_and(|most| most > 0) => json!(walk.taken > 0),
                    _ => json!(walk.made && (walk.taken > 0 || walk.path.is_empty())),
                };
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", read);
            }
            let whose = walk.over.as_ref().unwrap_or(&walk.whose);
            let whose = [whose.clone()].into_iter();
            self.keep_owners(name, whose.filter(|_| walk.made));
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }
}

impl Runner {
    /// The piece that this action last moved, or that set off the rule it is in.
    fn moved_piece(&self) -> Option<String> {
        self.last_on_board("board_piece")
    }

    fn last_on_board(&self, what: &str) -> Option<String> {
        let mut at = self.stack.len().checked_sub(1);
        while let Some(frame) = at.and_then(|at| self.stack.get(at)) {
            if let Some(piece) = frame.map.get(what).and_then(Value::as_str) {
                return Some(piece.to_string());
            }
            at = frame.parent;
        }
        None
    }

    /// This step or count, with the tile that this action last laid named where
    /// the author means it.
    fn with_tile(&self, node: &Value) -> Value {
        let mut node = node.clone();
        for key in ["from", "to", "where", "first", "second", "beside"] {
            if node[key]["tile"] == "last" {
                // No tile has an empty id, so without one nothing is meant.
                let last = self.last_on_board("board_tile").unwrap_or_default();
                node[key]["tile"] = json!(last);
            }
            if node[key]["area"] == "last" {
                node[key]["area"] = self.last_area();
            }
        }
        node
    }

    /// How many pieces a rule means, for a number in it.
    pub(super) fn count_pieces(&mut self, what: &Value) -> Result<i64, String> {
        self.table(what)?;
        let actor = json_str(&self.top().map["actor"]);
        let moved = self.moved_piece();
        let (doc, boards) = (self.doc.clone(), self.boards.clone());
        let what = self.with_tile(what);
        let looked = self.item.last().filter(|row| row["kind"] == "seat");
        let looked = looked.map(|row| json_str(&row["value"]));
        let (looked, moved) = (looked.as_deref(), moved.as_deref());
        let mut eval = |node: &Value| self.eval(node);
        let what = &what;
        pick::count(&doc, &boards, what, &actor, looked, moved, &mut eval)
    }

    /// Keep whose pieces a step was about, as answers that later steps can read.
    fn keep_owners(&mut self, name: &str, whose: impl Iterator<Item = String>) {
        let whose = whose.filter(|seat| !seat.is_empty());
        let rows: serde_json::Map<String, Value> =
            whose.map(|seat| (seat, json!(play::OWNERS))).collect();
        self.keep_answers(name, Value::Object(rows));
    }

    /// Put a piece on a place, take pieces away, or turn them into another kind.
    fn op_pick(&mut self, step: &Value) -> Result<&'static str, String> {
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
        let all = step["all"] == true;
        let eyes = self.eyes(step, &table)?;
        // All of them are meant without asking, also those that nobody sees.
        let view = eyes.as_ref().filter(|_| !all).unwrap_or(&table);
        let mut eval = |node: &Value| self.eval(node);
        let found = view.chosen(step, &actor, moved, &mut eval)?;
        let found: Vec<Token> = found.into_iter().cloned().collect();
        let puts = matches!(step["do"].as_str(), Some("put" | "push" | "jump"));
        let mut ends = BTreeMap::new();
        let mut going = Vec::new();
        for token in found {
            if puts {
                let to = view.ends(step, &token, &actor, moved, &mut eval)?;
                // A piece that is pushed against something is still pushed.
                if to.is_empty() && step["do"] != "push" {
                    continue;
                }
                ends.insert(token.id.clone(), to);
            }
            going.push(token);
        }
        let found = going;
        let wanted = match step["do"] == "push" {
            true => Some(int_or_zero(&eval(&step["spaces"])?).max(0) as usize),
            false => None,
        };
        if found.is_empty() {
            return self.picked(step, &key, &[]);
        }
        if step["all"] == true && !puts {
            return self.act_on(step, &key, &mut table, &found);
        }
        let stay = step["optional"] == true;
        let given = match self.mem_get(&key, "value") {
            None if self.queue.is_empty() => Value::Null,
            None => self.queue.remove(0),
            Some(given) => given.clone(),
        };
        let given = given.get("option").cloned().unwrap_or(given);
        if stay && given == STAY {
            return self.picked(step, &key, &[]);
        }
        let groups = table.groups(&found);
        let chosen = self.mem_get(&key, "piece").cloned();
        // Which piece goes without asking, unless the player may also say no and
        // is asked nothing else.
        let chosen = match groups.len() {
            1 if puts || !stay => Some(json!(groups[0].id)),
            _ => chosen,
        };
        let token = chosen.and_then(|id| found.iter().find(|token| id == token.id.as_str()));
        let Some(token) = token.cloned() else {
            if given.is_null() {
                let rows = groups.iter();
                let rows = rows.map(|row| {
                    json!({"id": row.id, "label": row.label,
                    "whose": row.owner, "to": row.at})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "Which piece?", stay));
            }
            let token = found.iter().find(|token| given == token.id.as_str());
            let token = token.ok_or("Unknown option")?.clone();
            if !puts {
                return self.act_on(step, &key, &mut table, &[token]);
            }
            self.mem_set(&key, "piece", given);
            self.mem_remove(&key, "value");
            return self.op_pick(step);
        };
        if !puts {
            return self.act_on(step, &key, &mut table, &[token]);
        }
        let ends = ends.remove(&token.id).unwrap_or_default();
        let end = match (ends.as_slice(), given.as_str()) {
            ([], _) => pick::End::default(),
            ([one], None) if !stay => one.clone(),
            (_, None) => {
                let rows = ends.iter().map(|end| {
                    let label = play::place_name(&table.board, &end.place);
                    json!({"id": end.place, "label": label, "to": end.place})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "Where to?", stay));
            }
            (_, Some(given)) => {
                let found = ends.iter().find(|end| end.place == given);
                found.ok_or("Unknown option")?.clone()
            }
        };
        if wanted.is_some() {
            self.line_top("board", &format!("{} is pushed", token.id));
            let walk = Walk {
                piece: token.id.clone(),
                whose: token.owner.clone(),
                made: true,
                path: end.path,
                wanted,
                ..Walk::default()
            };
            self.mem_set(&key, "walk", json!(walk));
            return self.walk_on(step, &key);
        }
        let place = end.place;
        if !place.is_empty() && !table.may_stand(&token.id, &place) {
            // Something that this player did not see is in the way.
            return self.picked(step, &key, &[]);
        }
        let over = end.over.and_then(|id| table.token(&id).cloned());
        table.put(&token.id, Some(&place));
        if let Some(over) = over.as_ref().filter(|_| step["capture"] == true) {
            table.put(&over.id, None);
        }
        self.keep_board(&table);
        let name = play::place_name(&table.board, &place);
        self.board_line(
            &table,
            &format!("{} on {name}", token.id),
            &format!("{} moves", token.id),
        );
        let mut walk = Walk {
            piece: token.id.clone(),
            whose: token.owner.clone(),
            made: true,
            over: over.map(|over| over.owner),
            at: place.clone(),
            stopped: true,
            ..Walk::default()
        };
        walk.off(&table, &token, When::Enters, &place, None);
        walk.off(&table, &token, When::Stops, &place, None);
        self.mem_set(&key, "walk", json!(walk));
        self.walk_on(step, &key)
    }

    /// Take pieces off the board, or turn them into another kind.
    fn act_on(
        &mut self,
        step: &Value,
        key: &str,
        table: &mut Table,
        tokens: &[Token],
    ) -> Result<&'static str, String> {
        let before = match &step["spaces"] {
            Value::Null => 0,
            node => int_or_zero(&self.eval(node)?).max(0) as usize,
        };
        for token in tokens {
            let does = match step["do"].as_str() {
                Some("become") => {
                    table.change(&token.id, step["into"].as_str().unwrap_or(""));
                    "changes"
                }
                Some("show") => {
                    table.show(&token.id, before, None);
                    "is shown"
                }
                Some("conceal") => {
                    table.conceal(&token.id, true);
                    "hides"
                }
                Some("expose") => {
                    table.conceal(&token.id, false);
                    "stops hiding"
                }
                _ => {
                    table.put(&token.id, None);
                    "goes"
                }
            };
            self.line_top("board", &format!("{} {does}", token.id));
        }
        self.keep_board(table);
        self.picked(step, key, tokens)
    }

    /// Look at one place for pieces that hide. The question and the answer are
    /// the same whether anything is there or ever was.
    fn op_seek(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let step = &self.with_tile(step);
        let mut table = self.table(step)?;
        let actor = json_str(&self.top().map["actor"]);
        let moved = self.moved_piece();
        let eyes = self.eyes(step, &table)?;
        let view = eyes.as_ref().unwrap_or(&table);
        let to = pick::settle(&step["to"], &mut |node| self.eval(node))?;
        let places = view.looks(&to, &actor, moved.as_deref());
        let stay = step["optional"] == true;
        let given = match places.is_empty() {
            true => Value::Null,
            false => self.answer_kept(&key),
        };
        let place = match places.as_slice() {
            [] => None,
            _ if stay && given == STAY => None,
            [one] if !stay => Some(one.clone()),
            _ if given.is_null() => {
                let rows = places.iter().map(|place| {
                    let label = play::place_name(&table.board, place);
                    json!({"id": place, "label": label, "to": place})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "Where to look?", stay));
            }
            _ => {
                let place = places.iter().find(|place| given == place.as_str());
                Some(place.ok_or("Unknown option")?.clone())
            }
        };
        let at = place.clone().unwrap_or_default();
        let found: Vec<Token> = match &place {
            Some(place) => table
                .found(step, place, &actor)
                .into_iter()
                .cloned()
                .collect(),
            None => vec![],
        };
        for token in &found {
            // A track says that it was there, and not where it is.
            if step["trail"] != true {
                table.show(&token.id, 0, Some(&actor));
            }
        }
        self.keep_board(&table);
        self.line_top("board", "someone looks");
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let read = self.read_by(step);
            self.bind(
                name,
                json!(!found.is_empty()),
                "boolean",
                "procedure",
                "temporary",
                read,
            );
            let name_at = format!("{name}.place");
            self.bind(
                &name_at,
                json!(at),
                "entity",
                "procedure",
                "temporary",
                read,
            );
            self.keep_owners(name, found.iter().map(|token| token.owner.clone()));
        }
        self.mem_set(&key, "phase", json!("done"));
        Ok("next")
    }

    fn picked(
        &mut self,
        step: &Value,
        key: &str,
        tokens: &[Token],
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let read = self.read_by(step);
            for (part, kind) in play::gives(step) {
                let value = match *part {
                    ".count" => json!(tokens.len()),
                    ".place" => json!(""),
                    _ => json!(!tokens.is_empty()),
                };
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", read);
            }
            self.keep_owners(name, tokens.iter().map(|token| token.owner.clone()));
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }
}

impl Runner {
    /// Take the answer to a question, if there is one.
    fn answer_kept(&mut self, key: &str) -> Value {
        let given = match self.mem_get(key, "value") {
            None if self.queue.is_empty() => return Value::Null,
            None => self.queue.remove(0),
            Some(given) => given.clone(),
        };
        given.get("option").cloned().unwrap_or(given)
    }

    /// Lay a tile, turn it, move it, take it away or turn it face up. The player
    /// says which, then where, then how it lies, and is asked only what is open.
    fn op_tile(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let step = &self.with_tile(step);
        let mut table = self.table(step)?;
        let actor = json_str(&self.top().map["actor"]);
        let moved = self.moved_piece();
        let moved = moved.as_deref();
        let does = step["do"].as_str().unwrap_or("").to_string();
        let stay = step["optional"] == true;
        let tiles = match does == "lay" {
            true => {
                let kind = match &step["tile"] {
                    Value::String(kind) => kind.clone(),
                    // The last card of this pile, whose id is the tile's.
                    node => match node["ref"]
                        .as_str()
                        .filter(|from| from.starts_with("zone."))
                    {
                        Some(pile) => {
                            let cards = self.collection(pile)?;
                            cards
                                .last()
                                .map_or(String::new(), |card| json_str(&card["id"]))
                        }
                        None => match self.eval(node)? {
                            Value::Array(rows) => rows.last().map_or(String::new(), card_id),
                            one => card_id(&one),
                        },
                    },
                };
                vec![table.fresh_tile(&kind, step["hidden"] == true)]
            }
            false => table.tiles(step, &actor, moved, &mut |node| self.eval(node))?,
        };
        let mut open = Vec::new();
        for tile in tiles {
            let ways = match does.as_str() {
                "lift" => vec![tile.clone()],
                _ => table.lies(step, &tile, &actor, moved, &mut |node| self.eval(node))?,
            };
            if !ways.is_empty() {
                open.push((tile, ways));
            }
        }
        if open.is_empty() {
            return self.tile_done(step, &key, &table, None);
        }
        let mut given = self.answer_kept(&key);
        if stay && given == STAY {
            return self.tile_done(step, &key, &table, None);
        }
        // Which tile.
        let chosen = self.mem_get(&key, "tile").cloned();
        let forced = open.len() == 1 && !(stay && does == "lift");
        let chosen = match chosen {
            Some(id) => open.iter().position(|(tile, _)| id == tile.id.as_str()),
            None if forced => Some(0),
            None => None,
        };
        let chosen = match chosen {
            Some(at) => at,
            None if given.is_null() => {
                let rows = open.iter().map(|(tile, _)| {
                    let at = play::place_name(&table.board, &cell_of(tile));
                    let name = match tile.revealed {
                        true => table.tile_name(&tile.tile),
                        false => "The tile".into(),
                    };
                    json!({"id": tile.id, "label": format!("{name} on {at}"), "to": cell_of(tile)})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "Which tile?", stay));
            }
            None => {
                let at = open.iter().position(|(tile, _)| given == tile.id.as_str());
                let at = at.ok_or("Unknown option")?;
                self.mem_set(&key, "tile", given);
                self.mem_remove(&key, "value");
                given = Value::Null;
                at
            }
        };
        let (tile, mut ways) = open.swap_remove(chosen);
        if does == "lift" {
            let owners = table.lift(&tile.id);
            self.keep_board(&table);
            return self.tile_done(step, &key, &table, Some((tile.id, owners)));
        }
        // Where.
        let mut cells: Vec<String> = Vec::new();
        for way in &ways {
            if !cells.contains(&cell_of(way)) {
                cells.push(cell_of(way));
            }
        }
        let cell = match self.mem_get(&key, "cell").cloned() {
            Some(cell) => cell,
            None if cells.len() == 1 && (!stay || ways.len() > 1) => json!(cells[0]),
            None if given.is_null() => {
                let rows = cells.iter().map(|cell| {
                    let label = play::place_name(&table.board, cell);
                    json!({"id": cell, "label": label, "to": cell})
                });
                let ask = match does.as_str() {
                    "lay" if tile.revealed => {
                        format!("Where does {} go?", table.tile_name(&tile.tile))
                    }
                    _ => "Where does the tile go?".into(),
                };
                return Ok(self.ask_way(step, &key, rows.collect(), &ask, stay));
            }
            None => {
                self.mem_set(&key, "cell", given.clone());
                self.mem_remove(&key, "value");
                std::mem::take(&mut given)
            }
        };
        ways.retain(|way| cell == cell_of(way).as_str());
        let turn = match ways.as_slice() {
            [] => return Err("Unknown option".into()),
            [one] => one.turn,
            _ if given.is_null() => {
                let rows = ways.iter().map(|way| {
                    let label = table.turn_name(&tile.tile, tile.turn, way.turn);
                    json!({"id": format!("turn-{}", way.turn), "label": label})
                });
                return Ok(self.ask_way(step, &key, rows.collect(), "How does it lie?", stay));
            }
            _ => {
                let way = ways
                    .iter()
                    .find(|way| given == format!("turn-{}", way.turn));
                way.ok_or("Unknown option")?.turn
            }
        };
        let way = ways.into_iter().find(|way| way.turn == turn);
        let way = way.ok_or("Unknown option")?;
        let id = table.set_tile(way);
        self.keep_board(&table);
        self.tile_done(step, &key, &table, Some((id, vec![])))
    }

    fn tile_done(
        &mut self,
        step: &Value,
        key: &str,
        table: &Table,
        done: Option<(String, Vec<String>)>,
    ) -> Result<&'static str, String> {
        if let Some((id, _)) = &done {
            let does = step["do"].as_str().unwrap_or("");
            self.line_top("board", &format!("{id} {does}"));
            self.top_mut().map.insert("board_tile".into(), json!(id));
        }
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let beside = done.as_ref().map_or(0, |(id, _)| table.touching(id));
            let read = self.read_by(step);
            for (part, kind) in play::gives(step) {
                let value = match *part {
                    ".touching" => json!(beside),
                    _ => json!(done.is_some()),
                };
                let name = format!("{name}{part}");
                self.bind(&name, value, kind, "procedure", "temporary", read);
            }
            let owners = done.map_or(vec![], |(_, owners)| owners);
            self.keep_owners(name, owners.into_iter());
        }
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }
}

fn cell_of(tile: &crate::boards::Laid) -> String {
    format!("{}/{},{}", tile.layout, tile.column, tile.row)
}

/// A move that is being made. It is kept while a rule that it set off runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Walk {
    /// Whether the player went at all, and did not stay.
    made: bool,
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
    /// How many places a push should send it. Nothing is paid for a push.
    wanted: Option<usize>,
    /// How it faces before the first step and after each, when that is laid down.
    faces: Vec<u8>,
    /// Whose piece was jumped over.
    over: Option<String>,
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
