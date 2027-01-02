//! Cards used part by part, pushed along a line, drawn in a chain, and compared with
//! every set that could still be laid.
use super::*;
use crate::{card_moves, card_parts, card_proofs, card_pulls, card_slots, piles, seats, selection};

impl Runner {
    fn key_in(&self, zone: &str, actor: &str) -> String {
        piles::stored_key(&self.doc, &self.zones, zone, actor)
    }

    fn can_play(&mut self, procedure: &str) -> bool {
        let Some(row) = self.procedures.get(procedure).cloned() else {
            return false;
        };
        let rule = &row["available"];
        rule.is_null() || self.truth_at(rule).unwrap_or(false)
    }

    /// Use the picked cards one by one: ask for a card and a part, play what that part
    /// does, and put the card away.
    pub(super) fn op_perform(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        let name = json_str(&step["cards"]["picked"]);
        let held = self.top().map["locals"][selection::ledger(&name)].clone();
        let picked: Vec<Value> = selection::rows(&held, &step["cards"])
            .into_iter()
            .cloned()
            .collect();
        // The part that was playing is over, so its card goes away.
        if let Some(now) = self.mem_get(&key, "now").cloned().filter(Value::is_array) {
            let at = now[0].as_u64().unwrap_or(0) as usize;
            let dest = now[1].as_str().unwrap_or(&to).to_string();
            self.mem_remove(&key, "now");
            if let Some(row) = picked.get(at) {
                self.put_away(row, &from, &dest, &actor)?;
            }
        }
        let used: Vec<(usize, String)> = self
            .mem_get(&key, "used")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| (row[0].as_u64().unwrap_or(0) as usize, json_str(&row[1])))
            .collect();
        let cards: Vec<String> = picked.iter().map(|row| json_str(&row["value"])).collect();
        let doc = self.live_doc();
        let ways = card_parts::ways(&doc, step, &cards, &used, |id| self.can_play(id));
        if ways.is_empty() {
            return self.rest_away(&picked, &used, &from, &to, &actor, &key);
        }
        if self.mem_get(&key, "value").is_none() {
            if self.queue.is_empty() {
                let mut options: Vec<Value> = ways.iter().map(|way| way.option.clone()).collect();
                if step["skip"] == true {
                    options.push(json!({"id": card_parts::STOP, "label": "Use no more cards"}));
                }
                let words = step["prompt"].as_str().filter(|words| !words.is_empty());
                let asked = json!({"op": "choice", "type": "entity", "options": options,
                    "prompt": words.unwrap_or("Which card, and which part of it?")});
                self.pause_choice(&asked, &key);
                return Ok("wait");
            }
            let value = self.queue.remove(0);
            self.mem_set(&key, "value", value);
        }
        let given = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
        let given = given.get("option").unwrap_or(&given);
        if *given == card_parts::STOP && step["skip"] == true {
            return self.rest_away(&picked, &used, &from, &to, &actor, &key);
        }
        let way = ways.into_iter().find(|way| way.option["id"] == *given);
        let way = way.ok_or("That part cannot be used now")?;
        self.mem_remove(&key, "value");
        let mut done: Vec<Value> = used.iter().map(|(at, part)| json!([at, part])).collect();
        done.push(json!([way.at, way.part]));
        self.mem_set(&key, "used", json!(done));
        self.mem_set(&key, "now", json!([way.at, way.to]));
        let steps = json!([{"op": "call", "procedure": way.does}]);
        let body = json!({"steps": steps, "ip": 0, "kind": "repeat-body", "iter": done.len()});
        if let Some(seq) = self.top_mut().map["seq"].as_array_mut() {
            seq.push(body);
        }
        Ok("push")
    }

    /// Put a used card where it goes, unless what it did has already moved it.
    fn put_away(&mut self, row: &Value, from: &str, to: &str, actor: &str) -> Result<(), String> {
        let source = self.key_in(from, actor);
        let mut held = self.cards_in(&source);
        if card_moves::elsewhere(row, &source, &self.zones) {
            return Ok(());
        }
        let Ok(cards) = card_moves::take(&mut held, &[row]) else {
            return Ok(());
        };
        self.zones.insert(source, json!(held));
        for card in cards {
            if self.pile_full(to, actor) {
                return Err("There is no room there for those cards".into());
            }
            let card = card_moves::plain(card);
            self.record_zone(from, to, &card);
            let dest = self.key_in(to, actor);
            self.put_in(&dest, card);
        }
        Ok(())
    }

    /// Cards that cannot be used, or that nobody wants to use, go away all the same.
    fn rest_away(
        &mut self,
        picked: &[Value],
        used: &[(usize, String)],
        from: &str,
        to: &str,
        actor: &str,
        key: &str,
    ) -> Result<&'static str, String> {
        for (at, row) in picked.iter().enumerate() {
            if !used.iter().any(|(old, _)| *old == at) {
                self.put_away(row, from, to, actor)?;
            }
        }
        self.mem_remove(key, "value");
        self.mem_set(key, "phase", json!("done"));
        Ok("next")
    }

    /// Put a card at a place of a line, or move the whole line on.
    pub(super) fn op_slide(&mut self, step: &Value) -> Result<&'static str, String> {
        let row = arr(&self.doc, "offers")
            .into_iter()
            .find(|row| row["id"] == step["of"])
            .cloned()
            .ok_or("There is no such line of cards")?;
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let (zone, size) = (json_str(&row["pile"]), int_or_zero(&row["size"]));
        let way = step["way"].as_str().unwrap_or("up");
        let line = self.key_in(&zone, &actor);
        let gone = if step["card"].is_null() {
            let by = self.whole(&step["by"], 1)?;
            let mut pile = self.cards_in(&line);
            let gone = card_slots::slide(&mut pile, size, way, by);
            self.zones.insert(line, json!(pile));
            gone
        } else {
            let card = self.named_card(step)?;
            let at = int_or_zero(&self.eval(&step["at"])?);
            let from = json_str(&step["from"]);
            let source = self.key_in(&from, &actor);
            let mut held = self.cards_in(&source);
            let place = held.iter().position(|row| card_id(row) == card);
            let card = held.remove(place.ok_or("That card is no longer there")?);
            self.zones.insert(source, json!(held));
            self.record_zone(&from, &zone, &card);
            let mut pile = self.cards_in(&line);
            let gone = card_slots::insert(&mut pile, size, way, card, at)?;
            self.zones.insert(line, json!(pile));
            gone
        };
        let out = row["out"].as_str().unwrap_or("").to_string();
        if !gone.is_empty() && out.is_empty() {
            return Err("There is no room left on this line".into());
        }
        let count = gone.len();
        for card in gone {
            if self.pile_full(&out, &actor) {
                return Err("There is no room there for those cards".into());
            }
            self.record_zone(&zone, &out, &card);
            let dest = self.key_in(&out, &actor);
            self.put_in(&dest, card);
        }
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let count = json!(count);
            self.bind(name, count, "number", "procedure", "temporary", "public");
        }
        let from = step["from"].as_str().unwrap_or("");
        let mut piles = vec![zone.as_str()];
        if !from.is_empty() && !step["card"].is_null() {
            piles.push(from);
        }
        if !out.is_empty() {
            piles.push(out.as_str());
        }
        self.settle_offers(&piles);
        Ok("next")
    }

    /// Draw cards until the marks on them say that is all.
    pub(super) fn op_pull(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        let count = self.whole(&step["count"], 1)?;
        let source = self.key_in(&from, &actor);
        let again = step["reshuffle_from"].as_str().unwrap_or("");
        let again = self.key_in(again, &actor);
        let doc = self.live_doc();
        let drawn = card_pulls::pull(&doc, step, count, || {
            if self.cards_in(&source).is_empty() {
                match step["empty"].as_str() {
                    Some("reshuffle") => self.shuffle_into(&again, &source),
                    Some("stop") => {}
                    _ => return Err("There are not enough cards left to draw".into()),
                }
            }
            let mut held = self.cards_in(&source);
            if held.is_empty() {
                let empty =
                    json!({"id": "empty_supply", "for": "table", "payload": {"zone": from}});
                self.events.push(empty);
                return Ok(None);
            }
            let card = held.remove(0);
            self.zones.insert(source.clone(), json!(held));
            Ok(Some(card_moves::plain(card)))
        })?;
        let dest = self.key_in(&to, &actor);
        for row in &drawn {
            if self.pile_full(&to, &actor) {
                return Err("There is no room there for those cards".into());
            }
            self.record_zone(&from, &to, &row.card);
            self.put_in(&dest, row.card.clone());
        }
        let rows = card_pulls::found(&doc, &self.cards_in(&dest), &drawn);
        if step["as"].as_str().is_some_and(|name| !name.is_empty()) {
            let kept = json!({"op": "pull", "as": step["as"], "from": format!("zone.{to}")});
            self.keep_picked(&kept, rows);
        }
        self.settle_offers(&[&from, &to]);
        Ok("next")
    }

    /// Say whether nobody can beat the cards this player laid, by what is in view.
    pub(super) fn op_prove(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        let order = seats::order(&self.seating, &self.seats);
        order.iter().for_each(|seat| self.ensure_actor(seat));
        let who = step["against"].as_str().unwrap_or("next");
        let found = seats::meant(who, &order, &actor, &self.aim, &self.seating["team"]);
        let other = found.into_iter().next().filter(|seat| *seat != actor);
        let other = other.ok_or("Nobody else is here to prove this to")?;
        let zone = json_str(&step["pile"]);
        let (mine, theirs) = (self.pile_ids(&zone, &actor), self.pile_ids(&zone, &other));
        let doc = self.live_doc();
        let unseen = card_proofs::unseen(&self.doc, &self.zones);
        let holds = card_proofs::holds(&doc, step, &mine, &theirs, &unseen)?;
        let name = json_str(&step["as"]);
        let holds = json!(holds);
        self.bind(&name, holds, "boolean", "procedure", "temporary", "public");
        Ok("next")
    }
}
