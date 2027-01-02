//! Playing cards to a trick.
use super::*;
use crate::{card_layouts, card_moves, card_play, piles, seats, selection};

impl Runner {
    pub(super) fn pile_ids(&self, zone: &str, actor: &str) -> Vec<String> {
        let key = piles::stored_key(&self.doc, &self.zones, zone, actor);
        let pile = self.zones.get(&key).and_then(Value::as_array);
        pile.into_iter().flatten().map(card_id).collect()
    }

    /// The cards this character may play to a trick now.
    pub(super) fn trick_cards(&self, trick: &str, actor: &str) -> Vec<String> {
        let doc = self.live_doc();
        card_play::Trick::find(&doc, &self.zones, trick)
            .filter(|trick| !trick.played(actor))
            .map(|trick| trick.open(&self.pile_ids(trick.hand(), actor)))
            .unwrap_or_default()
    }

    /// Play a card to a trick. Once everyone who can has played, the winner takes
    /// it, and `as` keeps who that was for the steps that follow.
    pub(super) fn op_trick(&mut self, step: &Value) -> Result<&'static str, String> {
        let card = self.named_card(step)?;
        let id = json_str(&step["trick"]);
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let doc = self.live_doc();
        let trick =
            card_play::Trick::find(&doc, &self.zones, &id).ok_or("There is no such trick")?;
        let held = self.pile_ids(trick.hand(), &actor);
        if let Some(reason) = trick.refuses(&actor, &held, &card) {
            return Err(reason);
        }
        let hand = piles::stored_key(&self.doc, &self.zones, trick.hand(), &actor);
        take_card(&mut self.zones, &json!(card), Some(&hand));
        let played = json!({"id": card, "by": actor});
        self.put_in(trick.table(), played.clone());
        self.record_zone(trick.hand(), trick.table(), &played);

        let trick =
            card_play::Trick::find(&doc, &self.zones, &id).ok_or("There is no such trick")?;
        let mut to_play = seats::order(&self.seating, &self.seats).into_iter();
        let waits = to_play.any(|seat| {
            self.ensure_actor(&seat);
            !trick.played(&seat) && !self.pile_ids(trick.hand(), &seat).is_empty()
        });
        let mut won = json!({});
        if let Some(winner) = trick.winner().filter(|_| !waits) {
            self.take_all(trick.table(), trick.taken(), winner);
            won[winner] = json!(card_play::WON);
            self.line_top("trick", &format!("{winner} takes the trick"));
        }
        if let Some(name) = step["as"].as_str() {
            self.keep_answers(name, won);
        }
        Ok("next")
    }

    fn acting_hand(&mut self, row: &Value) -> (String, String, Vec<String>) {
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let hand = json_str(&row["hand"]);
        let held = self.pile_ids(&hand, &actor);
        (actor, hand, held)
    }

    /// The cards a step plays: what was picked earlier, each of them still held.
    fn picked_cards(&self, step: &Value, held: &[String]) -> Result<Vec<String>, String> {
        let name = json_str(&step["cards"]["picked"]);
        let picked = &self.top().map["locals"][selection::ledger(&name)];
        let picked = selection::rows(picked, &step["cards"]).into_iter();
        let cards: Vec<String> = picked.map(|row| json_str(&row["value"])).collect();
        let mut left = held.to_vec();
        for card in &cards {
            let at = left.iter().position(|held| held == card);
            left.remove(at.ok_or("That card is not in your hand")?);
        }
        if cards.is_empty() {
            return Err("Choose the cards to play".into());
        }
        Ok(cards)
    }

    fn listed(&self, list: &str, step: &Value) -> Result<Value, String> {
        let row = arr(&self.doc, list)
            .into_iter()
            .find(|row| row["id"] == step["of"]);
        row.cloned()
            .ok_or_else(|| "There is no such way to play cards".into())
    }

    /// Take the picked copies themselves out of a hand, not others of the same card.
    fn leave_hand(&mut self, hand: &str, actor: &str, step: &Value) -> Result<(), String> {
        let key = piles::stored_key(&self.doc, &self.zones, hand, actor);
        let name = json_str(&step["cards"]["picked"]);
        let picked = self.top().map["locals"][selection::ledger(&name)].clone();
        self.lies_in(&key, &selection::rows(&picked, &step["cards"]))?;
        let held = self.zones.get_mut(&key).and_then(Value::as_array_mut);
        let held = held.ok_or("That card is not in your hand")?;
        card_moves::take(held, &selection::rows(&picked, &step["cards"]))?;
        Ok(())
    }

    /// Play cards that beat the last play, or pass. Once everyone else who holds
    /// cards has passed, whoever played last takes them all and `as` keeps who.
    pub(super) fn op_climb(&mut self, step: &Value) -> Result<&'static str, String> {
        let row = self.listed("climbs", step)?;
        let table = json_str(&row["table"]);
        let (actor, hand, held) = self.acting_hand(&row);
        let doc = self.live_doc();
        let mut pile = self.zones.get(&table).cloned().unwrap_or(json!([]));
        let top = card_layouts::top(&doc, &pile);
        let mut passed = top
            .as_ref()
            .map(|top| top.passed.clone())
            .unwrap_or_default();
        let by = if step["pass"] == true {
            let top = top.ok_or("There is nothing to pass on yet")?;
            if top.by == actor {
                return Err("The last play is your own".into());
            }
            if !passed.contains(&actor) {
                passed.push(actor);
            }
            top.by
        } else {
            let cards = self.picked_cards(step, &held)?;
            if row["out"] == true && passed.contains(&actor) {
                return Err("You have passed, so you wait until the table is clear".into());
            }
            let group = card_layouts::play(&doc, &row, top.as_ref(), &cards)?;
            self.leave_hand(&hand, &actor, step)?;
            let number = card_layouts::next_group(&pile);
            let laid = card_layouts::placed(&group, |_| actor.clone(), number);
            for card in &laid {
                self.record_zone(&hand, &table, card);
            }
            pile.as_array_mut()
                .into_iter()
                .for_each(|pile| pile.extend(laid.clone()));
            if row["out"] != true {
                passed.clear();
            }
            actor
        };
        card_layouts::keep_passed(&mut pile, &passed);
        self.zones.insert(table.clone(), pile);

        let order = seats::order(&self.seating, &self.seats);
        let waits = order.into_iter().any(|seat| {
            self.ensure_actor(&seat);
            seat != by && !passed.contains(&seat) && !self.pile_ids(&hand, &seat).is_empty()
        });
        let mut won = json!({});
        if !waits {
            self.take_all(&table, &json_str(&row["taken"]), &by);
            won[by.as_str()] = json!(card_play::WON);
            self.line_top("climb", &format!("{by} takes the cards"));
        }
        if let Some(name) = step["as"].as_str() {
            self.keep_answers(name, won);
        }
        Ok("next")
    }

    /// Lay cards down as a group of their own, or add them to one on the table.
    pub(super) fn op_lay(&mut self, step: &Value) -> Result<&'static str, String> {
        let row = self.listed("layouts", step)?;
        let table = json_str(&row["table"]);
        let (actor, hand, held) = self.acting_hand(&row);
        let cards = self.picked_cards(step, &held)?;
        let doc = self.live_doc();
        let mut pile = self.zones.get(&table).cloned().unwrap_or(json!([]));
        let (number, group) = if step["onto"].is_null() {
            let found = card_layouts::shapes(&doc, &row["groups"], &cards);
            let group = found.into_iter().next();
            let group = group.ok_or("Those cards cannot be laid down together")?;
            (card_layouts::next_group(&pile), group)
        } else {
            let onto = self.named_card(&json!({"card": step["onto"]}))?;
            card_layouts::added(&doc, &row, &pile, &onto, &actor, &cards)?
        };
        self.leave_hand(&hand, &actor, step)?;
        let was = pile.clone();
        let layer = |id: &str| {
            let mut held = was.as_array().into_iter().flatten();
            let held = held.find(|card| card["group"] == number && card_id(card) == id);
            held.and_then(card_play::played_by)
                .unwrap_or(&actor)
                .to_string()
        };
        let laid = card_layouts::placed(&group, layer, number);
        for card in &cards {
            self.record_zone(&hand, &table, &json!(card));
        }
        if let Some(pile) = pile.as_array_mut() {
            let at = pile.iter().position(|card| card["group"] == number);
            pile.retain(|card| card["group"] != number);
            let at = at.unwrap_or(pile.len());
            pile.splice(at..at, laid);
        }
        self.zones.insert(table, pile);
        Ok("next")
    }

    /// The seats whose piles a step means, nearest first.
    fn seats_meant(&mut self, seat: &Value, actor: &str) -> Vec<String> {
        let order = seats::order(&self.seating, &self.seats);
        if let Some(name) = seat["picked"].as_str() {
            let held = &self.top().map["locals"][selection::ledger(name)];
            let picked = selection::rows(held, seat).into_iter();
            return picked.map(|row| json_str(&row["value"])).collect();
        }
        if seat["asked"].is_string() {
            return self.answered(seat);
        }
        match seat.as_str() {
            Some(who) => {
                let mut found = seats::meant(who, &order, actor, &self.aim, &self.seating["team"]);
                if !seats::several(who) {
                    found.truncate(1);
                }
                found
            }
            None => vec![actor.to_string()],
        }
    }

    /// Put several cards in another pile, where the step says.
    pub(super) fn op_send(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        let beside = match step["beside"].is_null() {
            true => String::new(),
            false => self.named_card(&json!({"card": step["beside"]}))?,
        };
        let first = match step["cards"].get("first") {
            Some(count) => Some(usize::try_from(int_or_zero(&self.eval(count)?)).unwrap_or(0)),
            None => None,
        };
        let seats = self.seats_meant(&step["seat"], &actor);
        if seats.len() > 1 && first.is_none() {
            return Err("Those cards can go to one player only".into());
        }
        for seat in seats {
            self.ensure_actor(&seat);
            let source = piles::stored_key(&self.doc, &self.zones, &from, &actor);
            let dest = piles::stored_key(&self.doc, &self.zones, &to, &seat);
            let held = self.zones.get(&source).and_then(Value::as_array);
            let mut held = held.cloned().unwrap_or_default();
            let mut cards = if let Some(name) = step["cards"]["picked"].as_str() {
                let picked = &self.top().map["locals"][selection::ledger(name)];
                self.lies_in(&source, &selection::rows(picked, &step["cards"]))?;
                card_moves::take(&mut held, &selection::rows(picked, &step["cards"]))?
            } else {
                let count = first.unwrap_or(held.len()).min(held.len());
                held.drain(..count).collect()
            };
            if first.is_some_and(|count| cards.len() < count) {
                self.events
                    .push(json!({"id": "empty_supply", "for": "table", "payload": {"zone": from}}));
            }
            if step["turned"] == true {
                cards.reverse();
            }
            self.zones.insert(source, json!(held));
            let cards: Vec<Value> = cards.into_iter().map(card_moves::plain).collect();
            let count = cards.len();
            // Whoever deals to another player learns no more than that a card went.
            // A card that goes from one hidden pile to another is nobody else's business.
            let open = |zone: &str| {
                let zone = piles::zone_meta(&self.doc, zone);
                zone.is_none_or(|zone| !matches!(zone["visibility"].as_str(), Some("gm" | "owner")))
            };
            let unseen = !open(&from) && !open(&to);
            for card in cards {
                if self.pile_full(&to, &seat) {
                    return Err("There is no room there for those cards".into());
                }
                match unseen {
                    true => self.record_unseen(&from, &to, &card),
                    false => self.record_zone(&from, &to, &card),
                }
                self.put_in(&dest, card);
            }
            let at = step["at"].as_str().unwrap_or("last");
            let pile = self.zones.get_mut(&dest).and_then(Value::as_array_mut);
            if let Some(pile) = pile {
                let cards = pile.split_off(pile.len() - count);
                card_moves::put(pile, cards, at, &beside)?;
            }
        }
        Ok("next")
    }

    /// Refuse cards that were picked from another pile and still lie there.
    fn lies_in(&self, pile: &str, rows: &[&Value]) -> Result<(), String> {
        let astray = |row: &&Value| card_moves::elsewhere(row, pile, &self.zones);
        match rows.iter().any(astray) {
            true => Err("That card lies in another pile".into()),
            false => Ok(()),
        }
    }

    /// Note that a card moved, without which card it was.
    fn record_unseen(&mut self, from: &str, to: &str, card: &Value) {
        self.record_zone(from, to, card);
        if let Some(row) = self.mutations.last_mut() {
            row["before"] = json!("");
            row["card"] = Value::Null;
        }
    }

    /// Everything on the table goes to this player.
    fn take_all(&mut self, table: &str, taken: &str, seat: &str) {
        self.ensure_actor(seat);
        let to = piles::stored_key(&self.doc, &self.zones, taken, seat);
        let cards = self.zones.insert(table.into(), json!([]));
        for card in cards.iter().flat_map(|pile| pile.as_array()).flatten() {
            let card = json!(card_id(card));
            self.put_in(&to, card.clone());
            self.record_zone(table, taken, &card);
        }
    }

    fn put_in(&mut self, key: &str, card: Value) {
        let pile = self.zones.entry(key.to_string()).or_insert(json!([]));
        if let Some(pile) = pile.as_array_mut() {
            pile.push(card);
        }
    }
}
