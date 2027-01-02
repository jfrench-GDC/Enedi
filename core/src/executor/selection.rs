//! Running the steps that pick from a collection, and reading what they picked.
use super::*;
use crate::selection::{self, Limits, Weighed};

impl Runner {
    pub(super) fn acting_seat(&self) -> String {
        self.top().map["actor"]
            .as_str()
            .unwrap_or("table")
            .to_string()
    }

    /// Work something out about one thing of a collection.
    pub(super) fn about<T>(
        &mut self,
        row: &Value,
        work: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.item.push(row.clone());
        let done = work(self);
        self.item.pop();
        done
    }

    /// What a rule reads from the thing it is looking at.
    pub(super) fn of_item(&mut self, field: &str) -> Result<Value, String> {
        let row = self.item.last().cloned().ok_or("missing reference item")?;
        let id = json_str(&row["value"]);
        let (sort, name) = field.split_once('.').unwrap_or((field, ""));
        Ok(match sort {
            "self" => row["value"].clone(),
            "resource" => json!(self.amount(name, &id)?),
            "track" => json!(self.track(name, &id).1),
            "icon" if row["lay"].is_object() => {
                json!(crate::card_ties::marks(&self.live_doc(), &row["lay"], name))
            }
            "derived" => self.derived(name, &id)?,
            "condition" => json!(self.in_condition(name, &id)),
            "icon" => {
                let (live, zones) = (self.live_doc(), json!(self.zones));
                let card = format!("card.{id}");
                crate::piles::read_ref(&live, &zones, "", &card, "icons", Some(&json!(name)))?
            }
            "symbol" => {
                let shown = json!({"faces": [row["shows"]]});
                reading(&shown, "symbols", Some(&json!(name)))
            }
            _ => row[field].clone(),
        })
    }

    /// A number worked out over the things that were picked.
    pub(super) fn over_picked(&mut self, node: &Value) -> Result<Value, String> {
        let name = json_str(&node["picked"]);
        let held = self.top().map["locals"][selection::ledger(&name)].clone();
        let rows = selection::rows(&held, node);
        let does = node["do"].as_str().unwrap_or("count");
        if does == "count" {
            return Ok(json!(rows.len()));
        }
        let mut found = Vec::new();
        for row in rows {
            let value = self.about(row, |run| match &node["of"] {
                Value::Null => run.of_item("amount"),
                of => run.eval(of),
            })?;
            found.push(int_or_zero(&value));
        }
        Ok(json!(match does {
            "highest" => found.into_iter().max().unwrap_or(0),
            "lowest" => found.into_iter().min().unwrap_or(0),
            _ => found
                .into_iter()
                .try_fold(0i64, i64::checked_add)
                .ok_or("Total overflow")?,
        }))
    }

    /// Everything one collection holds now.
    pub(super) fn collection(&mut self, source: &str) -> Result<Vec<Value>, String> {
        let actor = self.acting_seat();
        let seat = |id: &String| json!({"id": id, "value": id, "label": id, "kind": "seat"});
        if source == "foes" {
            let book = self.book.as_deref();
            let foes =
                book.map(|book| crate::journeys::state::foes_beside(book, &self.journey, &actor));
            return Ok(foes.unwrap_or_default().iter().map(seat).collect());
        }
        if source == "self" {
            self.ensure_actor(&actor);
            return Ok(vec![seat(&actor)]);
        }
        if let Some(answer) = source.strip_prefix("asked.") {
            let (question, gave) = answer.split_once('.').unwrap_or((answer, ""));
            let mut node = json!({"asked": question});
            if !gave.is_empty() {
                node["gave"] = json!(gave);
            }
            return Ok(self.answered(&node).iter().map(seat).collect());
        }
        if selection::PEOPLE.contains(&source) {
            let order = crate::seats::order(&self.seating, &self.seats);
            let found =
                crate::seats::meant(source, &order, &actor, &self.aim, &self.seating["team"]);
            found.iter().for_each(|seat| self.ensure_actor(seat));
            return Ok(found.iter().map(seat).collect());
        }
        let (sort, name) = source.split_once('.').unwrap_or(("", ""));
        match sort {
            "zone" => {
                self.ensure_actor(&actor);
                if crate::card_ties::in_play(&self.doc, name) {
                    return Ok(self.tied_cards(sort, name, &actor));
                }
                let live = self.live_doc();
                let key = crate::piles::stored_key(&self.doc, &self.zones, name, &actor);
                let pile = self.zones.get(&key).and_then(Value::as_array);
                let pile = pile.map_or(&[][..], Vec::as_slice);
                let free = crate::card_offers::open(&self.doc, name, pile);
                let cards = pile.iter().enumerate().zip(free);
                Ok(cards
                    .filter(|((_, card), free)| *free && !crate::card_columns::down(card))
                    .map(|((at, card), _)| {
                        let id = card_id(card);
                        let label = crate::journeys::label(&live, "cards", &id);
                        let place = crate::card_offers::place(card, at);
                        let mut row = json!({"id": id, "value": id, "label": label,
                            "kind": "card", "place": place});
                        if !card["slot"].is_null() {
                            row["lay"] = card.clone();
                        }
                        row
                    })
                    .collect())
            }
            "under" | "theirs" => Ok(self.tied_cards(sort, name, &actor)),
            "roll" => self.thrown_dice(name),
            "regions" => Ok(crate::boards::play::regions(&self.doc, name)),
            "list" => {
                let held = &self.top().map["locals"][selection::ledger(name)];
                Ok(selection::rows(held, &Value::Null)
                    .into_iter()
                    .map(|row| {
                        let mut row = row.clone();
                        if let Some(row) = row.as_object_mut() {
                            row.remove("slot");
                        }
                        row
                    })
                    .collect())
            }
            _ => Err(format!("missing reference {source}")),
        }
    }

    /// Each die of a roll, with what it shows and how many sides it has.
    fn thrown_dice(&mut self, name: &str) -> Result<Vec<Value>, String> {
        let cap = self.capture(name.to_string())?;
        let step = selection::made_by(&self.top().map["procedure"]["steps"], name).cloned();
        let step = step.unwrap_or(Value::Null);
        let sides = match step["instrument"].as_str() {
            Some(id) => arr(&self.doc, "instruments")
                .into_iter()
                .find(|row| row["id"] == id)
                .map_or(0, |die| arr(die, "faces").len() as i64),
            None => match &step["sides"] {
                Value::Null => 10,
                node => int_or_zero(&self.eval(node)?),
            },
        };
        let faces = cap["faces"].as_array().cloned().unwrap_or_default();
        Ok(faces
            .iter()
            .enumerate()
            .map(|(at, face)| {
                let shown = numeric_faces(std::slice::from_ref(face));
                let value = shown.first().copied().unwrap_or(0);
                let said = match face.as_object().and_then(|face| face.get("label")) {
                    Some(label) => json_str(label),
                    None => value.to_string(),
                };
                let id = format!("{name}-{}", at + 1);
                json!({"id": id, "value": id, "label": format!("{said} on a d{sides}"),
                    "kind": "die", "face": value, "sides": sides, "shows": face})
            })
            .collect())
    }

    /// The things a step can pick from now.
    pub(super) fn open_to(&mut self, step: &Value) -> Result<Vec<Value>, String> {
        let mut rows = Vec::new();
        for source in selection::sources(&step["from"]) {
            rows.extend(self.collection(source)?);
        }
        let mut rows = selection::distinct(rows);
        for source in selection::sources(&step["without"]) {
            let left_out = self.collection(source)?;
            rows.retain(|row| !left_out.iter().any(|out| out["id"] == row["id"]));
        }
        if let Some(rule) = step.get("where").filter(|rule| !rule.is_null()) {
            let mut fit = Vec::new();
            for row in rows {
                if self.about(&row, |run| run.truth_at(rule))? {
                    fit.push(row);
                }
            }
            rows = fit;
        }
        if rows.len() > selection::MOST {
            return Err("There is too much here to choose from".into());
        }
        Ok(rows)
    }

    pub(super) fn op_gather(&mut self, step: &Value) -> Result<&'static str, String> {
        let mut rows = Vec::new();
        for row in self.open_to(step)? {
            let by = self.about(&row, |run| run.eval(&step["by"]))?;
            let same = self.about(&row, |run| run.eval(&step["same"]))?;
            let by = int_or_zero(&by);
            rows.push(Weighed { row, by, same });
        }
        if !step["same"].is_null() {
            let size = match &step["size"] {
                Value::Null => 2,
                node => int_or_zero(&self.eval(node)?),
            };
            rows = selection::grouped(rows, size);
        }
        let take = match &step["take"] {
            Value::Null => None,
            node => Some(int_or_zero(&self.eval(node)?)),
        };
        let ties = step["ties"].as_str().unwrap_or("first");
        let rng = &mut self.rng;
        let chance = |count: usize| rng.index(count as i64) as usize;
        let found = selection::taken(rows, step["order"] == "lowest", take, ties, chance);
        self.keep_picked(step, found);
        Ok("next")
    }

    /// Keep what was picked: as a list that steps repeat over, and in full.
    pub(super) fn keep_picked(&mut self, step: &Value, mut rows: Vec<Value>) {
        let name = json_str(&step["as"]);
        let list: Vec<Value> = rows.iter().map(|row| row["value"].clone()).collect();
        let by = self.acting_seat();
        let mut piles = Vec::new();
        for source in selection::sources(&step["from"]) {
            if let Some(zone) = source.strip_prefix("zone.") {
                let key = crate::piles::stored_key(&self.doc, &self.zones, zone, &by);
                let held = self.zones.get(&key).and_then(Value::as_array);
                piles.push((key, held.cloned().unwrap_or_default()));
            }
        }
        crate::card_moves::remember(&mut rows, &piles);
        self.bind(
            &name,
            json!(list),
            "collection",
            "procedure",
            "temporary",
            "public",
        );
        self.top_mut().map["locals"][selection::ledger(&name)] =
            json!({"rows": rows, "step": step, "by": by});
    }

    pub(super) fn whole(&mut self, node: &Value, otherwise: i64) -> Result<i64, String> {
        match node {
            Value::Null => Ok(otherwise),
            node => Ok(int_or_zero(&self.eval(node)?)),
        }
    }

    /// The numbers this question holds an answer to, for so many things.
    fn limits(&mut self, step: &Value, things: usize) -> Result<Option<Limits>, String> {
        let how = step["how"].as_str().unwrap_or("some").to_string();
        let least = if how == "assign" { 0 } else { 1 };
        let total = self.whole(&step["total"], 0)?;
        let mut slots = Vec::new();
        for slot in arr(step, "slots") {
            let mut slot = slot.clone();
            if slot["least"].is_null() {
                slot["least"] = json!(0);
            }
            slots.push(slot);
        }
        let limits = Limits {
            least: self.whole(&step["least"], least)?.max(0),
            most: self.whole(&step["most"], things as i64)?,
            total,
            each_least: self.whole(&step["each_least"], 1)?.max(1),
            each_most: self.whole(&step["each_most"], total)?,
            spare: step["spare"] == true,
            ordered: step["ordered"] == true,
            slots,
            how,
        };
        Ok(limits.fitted(things))
    }

    /// Ask a player to pick. Another seat picks when the author says so, from
    /// what is open to them.
    pub(super) fn op_select(&mut self, step: &Value) -> Result<&'static str, String> {
        self.by_whom(step, Self::pick, Self::nothing)
    }

    /// Run a step that puts a question as whoever its `ask` names, from what that
    /// seat has. `none` runs when there is no such seat.
    pub(super) fn by_whom(
        &mut self,
        step: &Value,
        work: fn(&mut Self, &Value, &str) -> Result<&'static str, String>,
        none: fn(&mut Self, &Value, &str) -> Result<&'static str, String>,
    ) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let Some(ask) = step.get("ask").filter(|ask| !ask.is_null()) else {
            return work(self, step, &key);
        };
        if self.mem_get(&key, "asked").is_none() {
            let seat = self.asked_seats(ask)?.into_iter().next();
            self.mem_set(&key, "asked", json!(seat.unwrap_or_default()));
        }
        let seat = self
            .mem_get(&key, "asked")
            .map(json_str)
            .unwrap_or_default();
        if seat.is_empty() {
            return none(self, step, &key);
        }
        let own = self.top().map["actor"].clone();
        self.top_mut().map.insert("actor".into(), json!(seat));
        let done = work(self, step, &key);
        self.top_mut().map.insert("actor".into(), own);
        if done == Ok("wait") {
            self.pause["asked"] = json!(seat);
        }
        done
    }

    fn pick(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        let rows = self.open_to(step)?;
        let limits = self.limits(step, rows.len())?;
        if self.mem_get(key, "value").is_none() && !self.queue.is_empty() {
            let value = self.queue.remove(0);
            self.mem_set(key, "value", value);
        }
        let given = self.mem_get(key, "value").cloned();
        let Some(limits) = limits else {
            return self.nothing(step, key);
        };
        let Some(given) = given else {
            let mut asked = step.clone();
            asked["options"] = (rows.iter()).map(selection::option).collect();
            self.pause_choice(&asked, key);
            self.pause["pick"] = limits.to_value();
            return Ok("wait");
        };
        let picked = given.get("picked").unwrap_or(&given);
        let rows = selection::check(&limits, &rows, picked)?;
        self.keep_picked(step, rows);
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }

    /// What the author says happens when there is too little to pick from. An
    /// action that has not asked anything yet is refused. One that has cannot be
    /// taken back by a refusal, so it is called off and pays back.
    fn nothing(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        if step["none"] == "skip" {
            self.keep_picked(step, vec![]);
            self.mem_set(key, "phase", json!("done"));
            return Ok("next");
        }
        if self.has_answered() {
            return self.call_off();
        }
        Err("There is nothing to choose".into())
    }

    /// Whether this action has already put a question and had an answer.
    pub(super) fn has_answered(&self) -> bool {
        let answered = |frame: &Frame| {
            let slots = frame.map["mem"].as_object().into_iter().flatten();
            slots
                .into_iter()
                .any(|(_, slot)| !slot["value"].is_null() || slot["answered"] == true)
        };
        self.stack.iter().any(answered)
    }

    pub(super) fn call_off(&mut self) -> Result<&'static str, String> {
        if self.ahead.is_some() {
            // Ending for want of something to choose is no way to finish.
            return Err(crate::whole::NO_WAY.into());
        }
        self.op_cancel(&json!({"refund": ["cost", "staged"]}))
    }

    /// Look again at what was picked, before it counts.
    pub(super) fn op_recheck(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let name = json_str(&step["of"]);
        let held = self.top().map["locals"][selection::ledger(&name)].clone();
        let was = &held["step"];
        if self.mem_get(&key, "again").is_some() {
            return self.op_select(was);
        }
        // It goes by what is open to whoever picked.
        let own = self.top().map["actor"].clone();
        self.top_mut()
            .map
            .insert("actor".into(), held["by"].clone());
        let rows = self.open_to(was);
        self.top_mut().map.insert("actor".into(), own);
        let rows = rows?;
        let held: Vec<Value> = arr(&held, "rows").into_iter().cloned().collect();
        let still = selection::still_there(&held, rows);
        if still.len() < held.len() {
            match step["gone"].as_str().unwrap_or("drop") {
                "stop" => return self.call_off(),
                "again" if was["op"] == "select" => {
                    self.mem_set(&key, "again", json!(true));
                    return self.op_select(was);
                }
                _ => self.keep_picked(&was.clone(), still),
            }
        }
        self.mem_set(&key, "phase", json!("done"));
        Ok("next")
    }

    /// Run a step once for each character it was told to change. Another seat is
    /// changed only where the author lets others change it.
    pub(super) fn for_each_picked(
        &mut self,
        op: &str,
        step: &Value,
    ) -> Result<&'static str, String> {
        let actor = self.acting_seat();
        let name = json_str(&step["target"]["picked"]);
        let held = self.top().map["locals"][selection::ledger(&name)].clone();
        for row in selection::rows(&held, &step["target"]) {
            let seat = json_str(&row["value"]);
            let mut one = step.clone();
            one["target"] = json!(if seat == actor { "self" } else { "other" });
            let aim = std::mem::replace(&mut self.aim, seat);
            let done = self.about(row, |run| run.perform(op, &one));
            self.aim = aim;
            done?;
        }
        Ok("next")
    }

    /// Put an open question in front of its player with what is there now.
    fn ask_again(&mut self) -> Result<(), String> {
        let seq = self.top().map["seq"].as_array();
        let Some(at) = seq.and_then(|seq| seq.last()) else {
            return Ok(());
        };
        let step = at["steps"][as_i64(at.get("ip")).unwrap_or(0) as usize].clone();
        let step = match step["op"] == "recheck" {
            true => {
                let name = selection::ledger(&json_str(&step["of"]));
                self.top().map["locals"][name]["step"].clone()
            }
            false => step,
        };
        let own = self.top().map["actor"].clone();
        let chooser = self.pause["recipient"].clone();
        self.top_mut().map.insert("actor".into(), chooser);
        let rows = self.open_to(&step);
        let limits = rows.as_ref().map(Vec::len).unwrap_or(0);
        let limits = self.limits(&step, limits);
        self.top_mut().map.insert("actor".into(), own);
        let (rows, limits) = (rows?, limits?);
        // With too little left any answer goes on to what the author wrote for that.
        let (rows, limits) = match limits {
            Some(limits) => (rows, limits.to_value()),
            None => (vec![], json!({"how": "some", "least": 0, "most": 0})),
        };
        self.pause["options"] = (rows.iter()).map(selection::option).collect();
        self.pause["handles"] = rows.iter().map(|row| row["id"].clone()).collect();
        self.pause["pick"] = limits;
        // With nothing left that can be finished, all of it stays open.
        let _ = self.narrow();
        Ok(())
    }
}

/// A saved game with an open question about a collection, as it stands now. What
/// could be picked when it was asked may be gone.
pub(crate) fn fresh_question(mut session: Value) -> Value {
    if !session["pause"]["pick"].is_object() {
        return session;
    }
    if let Ok(mut runner) = Runner::from_session(session.clone()) {
        if !runner.stack.is_empty() && runner.ask_again().is_ok() {
            session["pause"] = runner.pause.take();
        }
    }
    session
}
