//! Playing a draft: one sealed question a round, and the packs in between.
use super::*;
use crate::{card_drafts, card_moves, card_ties, commitments, piles, seats};

impl Runner {
    fn own_pile(&mut self, zone: &str, seat: &str) -> String {
        self.ensure_actor(seat);
        piles::stored_key(&self.doc, &self.zones, zone, seat)
    }

    pub(super) fn cards_in(&self, key: &str) -> Vec<Value> {
        let held = self.zones.get(key).and_then(Value::as_array);
        held.cloned().unwrap_or_default()
    }

    /// Every player picks from a pack, and the packs go round until the draft is over.
    pub(super) fn op_draft(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let order = seats::order(&self.seating, &self.seats);
        let rounds = step["rounds"].as_i64().unwrap_or(i64::MAX);
        loop {
            let round = self.mem_get(&key, "iter").and_then(Value::as_i64);
            let round = round.unwrap_or(1);
            let given = self.mem_get(&key, "value").cloned();
            if let Some(rows) = given.filter(Value::is_array) {
                // The step's memory is part of what other seats are sent.
                self.mem_set(&key, "value", Value::Null);
                self.mem_set(&key, "iter", json!(round + 1));
                self.keep_drafted(step, &rows)?;
                if round < rounds {
                    self.pass_packs(step, &order);
                }
                continue;
            }
            let open = match round <= rounds {
                true => self.open_packs(step, &order),
                false => Obj::new(),
            };
            if open.is_empty() {
                break;
            }
            let question = card_drafts::question(step, round);
            let asked: Vec<&String> = order
                .iter()
                .filter(|seat| open.contains_key(*seat))
                .collect();
            let prompt = step["prompt"].as_str().filter(|words| !words.is_empty());
            let mut pause = json!({
                "kind": "waiting_choice", "options": [], "answers": {}, "participant": null,
                "prompt": prompt.unwrap_or("Pick a card"),
                "procedure": self.top().map["id"].clone(),
                "participants": asked, "chosen": true, "key": key,
                "sealed": commitments::opened(&question, open),
            });
            // Answers given ahead of time are taken as if they had been pressed.
            while commitments::complete(&pause).is_none() && !self.queue.is_empty() {
                let choice = self.queue.remove(0);
                let seat = json_str(&choice["actor"]);
                pause = commitments::take(&pause, &seat, &choice)?;
            }
            match commitments::complete(&pause) {
                Some(rows) => self.mem_set(&key, "value", rows),
                None => {
                    self.pause = self.offer(&json!({}), pause);
                    self.top_mut().map.insert("waiting_key".into(), json!(key));
                    return Ok("wait");
                }
            }
        }
        if let Some(left) = step["left"].as_str() {
            let from = json_str(&step["from"]);
            for seat in &order {
                let pack = self.own_pile(&from, seat);
                let to = self.own_pile(left, seat);
                let cards = self.cards_in(&pack);
                self.zones.insert(pack, json!([]));
                for card in cards {
                    self.record_unseen(&from, left, &card);
                    self.put_in(&to, card_moves::plain(card));
                }
            }
        }
        self.mem_set(&key, "phase", json!("done"));
        Ok("next")
    }

    /// What each player may pick from now. One with an empty pack sits this round out.
    fn open_packs(&mut self, step: &Value, order: &[String]) -> Obj {
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        let live = self.live_doc();
        let mut open = Obj::new();
        for seat in order {
            let (pack, kept) = (self.own_pile(&from, seat), self.own_pile(&to, seat));
            let mut cards = self.cards_in(&pack);
            if cards.is_empty() {
                continue;
            }
            if step["again"] == true {
                cards.extend(self.cards_in(&kept));
                self.zones.insert(pack, json!(cards));
                self.zones.insert(kept, json!([]));
            }
            let name = |id: &str| crate::journeys::label(&live, "cards", id);
            let options = card_drafts::answers(&cards, name);
            open.insert(seat.clone(), json!({ "options": options }));
        }
        open
    }

    fn keep_drafted(&mut self, step: &Value, rows: &Value) -> Result<(), String> {
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        for row in rows.as_array().into_iter().flatten() {
            let seat = json_str(&row["seat"]);
            let (pack, dest) = (self.own_pile(&from, &seat), self.own_pile(&to, &seat));
            let mut cards = self.cards_in(&pack);
            let picks: Vec<&Value> = arr(row, "picks").into_iter().collect();
            let taken = card_moves::take(&mut cards, &picks)?;
            self.zones.insert(pack, json!(cards));
            for card in taken {
                if self.pile_full(&to, &seat) {
                    return Err("There is no room there for those cards".into());
                }
                let card = card_moves::plain(card);
                self.record_unseen(&from, &to, &card);
                let card = match card_ties::in_play(&self.doc, &to) {
                    true => card,
                    false => card_ties::home(card, &seat),
                };
                self.put_in(&dest, card);
            }
        }
        Ok(())
    }

    fn pass_packs(&mut self, step: &Value, order: &[String]) {
        let from = json_str(&step["from"]);
        let keys: Vec<String> = order
            .iter()
            .map(|seat| self.own_pile(&from, seat))
            .collect();
        let packs = keys.iter().map(|key| json!(self.cards_in(key))).collect();
        let packs = card_drafts::passed(packs, step["pass"].as_str().unwrap_or("next"));
        for (key, pack) in keys.into_iter().zip(packs) {
            self.zones.insert(key, pack);
        }
    }
}
