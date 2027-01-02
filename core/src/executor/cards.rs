//! Playing cards to a trick.
use super::ties::OWNER;
use super::*;
use crate::{
    card_columns, card_layouts, card_lists, card_moves, card_offers, card_play, card_ties, piles,
    seats, selection,
};

impl Runner {
    pub(super) fn pile_ids(&self, zone: &str, actor: &str) -> Vec<String> {
        let key = piles::stored_key(&self.doc, &self.zones, zone, actor);
        let pile = self.zones.get(&key).and_then(Value::as_array);
        pile.into_iter().flatten().map(card_id).collect()
    }

    /// The cards of a pile that whoever acts can tell apart.
    pub(super) fn open_ids(&self, zone: &str, actor: &str) -> Vec<String> {
        let key = piles::stored_key(&self.doc, &self.zones, zone, actor);
        let pile = self.zones.get(&key).and_then(Value::as_array);
        let pile = pile.map_or(&[][..], Vec::as_slice);
        let free = card_offers::open(&self.doc, zone, pile);
        let open =
            (pile.iter().zip(free)).filter(|(card, free)| *free && !card_columns::down(card));
        open.map(|(card, _)| card_id(card)).collect()
    }

    /// The cards that can move, or the piles that an earlier card can move to.
    pub(super) fn column_answers(&mut self, table: &str, actor: &str) -> Vec<Value> {
        let doc = self.live_doc();
        let card = match table.strip_prefix("onto.") {
            Some(name) => self
                .eval(&json!({"ref": name}))
                .ok()
                .map(|card| card_id(&card)),
            None => None,
        };
        let columns = card_columns::Columns::new(&doc, &self.zones, actor);
        if table == "lift.any" {
            let cards = columns.open().into_iter();
            return cards
                .map(|id| json!({"id": id, "label": crate::journeys::label(&doc, "cards", &id)}))
                .collect();
        }
        let found = card.and_then(|card| columns.moves(&card));
        let piles = found.map(|found| found.onto).unwrap_or_default();
        piles
            .into_iter()
            .map(|id| {
                let name = doc["presents"]["studio_piles"][&id].as_str();
                json!({"id": id, "label": name.unwrap_or(&id)})
            })
            .collect()
    }

    /// Move a card with every card on it to another pile. Then turn up the card that
    /// was under it, and clear away a whole run, as the book says.
    pub(super) fn op_shift(&mut self, step: &Value) -> Result<&'static str, String> {
        let card = self.named_card(step)?;
        let to = json_str(&self.eval(&step["to"])?);
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let doc = self.live_doc();
        let columns = card_columns::Columns::new(&doc, &self.zones, &actor);
        let found = columns.moves(&card).ok_or("That card cannot be moved")?;
        if !found.onto.contains(&to) {
            return Err("That card cannot go there".into());
        }
        self.shift(&found.from, found.stays, &to, &actor);
        self.uncover(&doc, &found.from, &actor);
        let columns = card_columns::Columns::new(&doc, &self.zones, &actor);
        if let Some(stays) = columns.whole(&to) {
            let done = columns.row_of(&to).map(|row| json_str(&row["to"]));
            self.shift(&to, stays, &done.unwrap_or_default(), &actor);
            self.uncover(&doc, &to, &actor);
        }
        Ok("next")
    }

    fn shift(&mut self, from: &str, stays: usize, to: &str, actor: &str) {
        let key = |zone| piles::stored_key(&self.doc, &self.zones, zone, actor);
        let (source, dest) = (key(from), key(to));
        let pile = self.zones.get_mut(&source).and_then(Value::as_array_mut);
        for card in pile.map(|pile| pile.split_off(stays)).unwrap_or_default() {
            self.record_zone(from, to, &card);
            self.put_in(&dest, card);
        }
    }

    /// Turn up the top card of a column whose row says so.
    fn uncover(&mut self, doc: &Value, zone: &str, actor: &str) {
        let columns = card_columns::Columns::new(doc, &self.zones, actor);
        if columns
            .row_of(zone)
            .is_none_or(|row| row["uncover"] != true)
        {
            return;
        }
        let key = piles::stored_key(&self.doc, &self.zones, zone, actor);
        let pile = self.zones.get_mut(&key).and_then(Value::as_array_mut);
        if let Some(top) = pile.and_then(|pile| pile.last_mut()) {
            if !card_columns::down(top) {
                return;
            }
            if let Some(row) = top.as_object_mut() {
                row.remove("down");
                if row.len() == 1 && row.contains_key("id") {
                    *top = row["id"].clone();
                }
            }
        }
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
        let seats = match step["seat"] == OWNER {
            true => vec![OWNER.to_string()],
            false => self.seats_meant(&step["seat"], &actor),
        };
        if seats.len() > 1 && first.is_none() {
            return Err("Those cards can go to one player only".into());
        }
        for seat in seats {
            let mut cards = if let Some(name) = step["cards"]["picked"].as_str() {
                let picked = self.top().map["locals"][selection::ledger(name)].clone();
                let rows = selection::rows(&picked, &step["cards"]);
                self.take_picked(&from, &actor, &rows, step["copy"] == true)?
            } else {
                let source = piles::stored_key(&self.doc, &self.zones, &from, &actor);
                if let Some(count) = first {
                    self.restock(step, &source, count, &actor);
                }
                let held = self.zones.get(&source).and_then(Value::as_array);
                let mut held = held.cloned().unwrap_or_default();
                let same = step["cards"]["matching"].as_str().map(|name| {
                    let picked = &self.top().map["locals"][selection::ledger(name)];
                    card_offers::matching(&mut held, &selection::rows(picked, &step["cards"]))
                });
                let count = first.unwrap_or(held.len()).min(held.len());
                let cards = same.unwrap_or_else(|| held.drain(..count).collect());
                // A supply that never runs out keeps what was taken from it.
                if step["copy"] != true {
                    self.zones.insert(source, json!(held));
                }
                cards
                    .into_iter()
                    .map(|card| (card, actor.clone()))
                    .collect()
            };
            if first.is_some_and(|count| cards.len() < count) {
                self.events
                    .push(json!({"id": "empty_supply", "for": "table", "payload": {"zone": from}}));
            }
            if step["turned"] == true {
                cards.reverse();
            }
            // Whoever deals to another player learns no more than that a card went.
            // A card that goes from one hidden pile to another is nobody else's business.
            let open = |zone: &str| {
                let zone = piles::zone_meta(&self.doc, zone);
                zone.is_none_or(|zone| !matches!(zone["visibility"].as_str(), Some("gm" | "owner")))
            };
            let unseen = step["down"] == true || (!open(&from) && !open(&to));
            let mut came: Vec<(String, usize)> = vec![];
            for (card, whose) in cards {
                let mut card = card_moves::plain(card);
                if step["copy"] == true {
                    card = match card_ties::in_play(&self.doc, &to) {
                        true => json!({"id": card_id(&card), "copy": true}),
                        false => json!(card_id(&card)),
                    };
                }
                let place = (from.as_str(), whose.as_str());
                for card in card_ties::arrive(&self.doc, &self.zones, card, place, &to) {
                    let seat = match seat == OWNER {
                        true => card_ties::owner(&card).unwrap_or(&whose).to_string(),
                        false => seat.clone(),
                    };
                    self.ensure_actor(&seat);
                    if self.pile_full(&to, &seat) {
                        return Err("There is no room there for those cards".into());
                    }
                    let mut card = card;
                    if step["down"] == true {
                        if !card.is_object() {
                            card = json!({"id": card_id(&card)});
                        }
                        card["down"] = json!(true);
                    }
                    match unseen {
                        true => self.record_unseen(&from, &to, &card),
                        false => self.record_zone(&from, &to, &card),
                    }
                    let dest = piles::stored_key(&self.doc, &self.zones, &to, &seat);
                    let own = piles::zone_meta(&self.doc, &to).is_some_and(piles::personal);
                    let card = match own && !card_ties::in_play(&self.doc, &to) {
                        true => card_ties::home(card, &seat),
                        false => card,
                    };
                    self.put_in(&dest, card);
                    match came.iter_mut().find(|(key, _)| *key == dest) {
                        Some((_, count)) => *count += 1,
                        None => came.push((dest, 1)),
                    }
                }
            }
            let at = step["at"].as_str().unwrap_or("last");
            for (dest, count) in came {
                if let Some(pile) = self.zones.get_mut(&dest).and_then(Value::as_array_mut) {
                    let cards = pile.split_off(pile.len() - count);
                    card_moves::put(pile, cards, at, &beside)?;
                }
            }
        }
        self.settle_offers(&[&from, &to]);
        Ok("next")
    }

    /// When a deck holds too few cards, put another pile under what is left of it.
    fn restock(&mut self, step: &Value, source: &str, count: usize, actor: &str) {
        let held = self.zones.get(source).and_then(Value::as_array);
        let Some(more) = step["reshuffle_from"].as_str() else {
            return;
        };
        if held.map_or(0, Vec::len) >= count {
            return;
        }
        let more = piles::stored_key(&self.doc, &self.zones, more, actor);
        if step["in_order"] != true {
            self.shuffle_into(&more, source);
            return;
        }
        let cards = self.zones.insert(more, json!([]));
        for card in cards.iter().flat_map(|pile| pile.as_array()).flatten() {
            self.put_in(source, card.clone());
        }
    }

    /// Lay new cards in the empty places of an offer.
    pub(super) fn op_refill(&mut self, step: &Value) -> Result<&'static str, String> {
        let row = self.listed("offers", step)?;
        self.fill_offer(&row);
        Ok("next")
    }

    fn fill_offer(&mut self, row: &Value) {
        let (pile, from) = (json_str(&row["pile"]), json_str(&row["from"]));
        let cards = |run: &Self, zone: &str| -> Vec<Value> {
            let held = run.zones.get(zone).and_then(Value::as_array);
            held.cloned().unwrap_or_default()
        };
        let (mut held, mut supply) = (cards(self, &pile), cards(self, &from));
        let came = card_offers::fill(row, &mut held, &mut supply);
        self.zones.insert(pile.clone(), json!(held));
        self.zones.insert(from.clone(), json!(supply));
        for card in came {
            match card_columns::down(&card) {
                true => self.record_unseen(&from, &pile, &card),
                false => self.record_zone(&from, &pile, &card),
            }
        }
    }

    /// Bring the offers in order that cards were taken from or put in.
    pub(super) fn settle_offers(&mut self, piles: &[&str]) {
        let found = card_offers::touched(&self.doc, &self.zones, piles);
        let found: Vec<Value> = found.into_iter().cloned().collect();
        for row in found {
            let held = self.zones.get_mut(row["pile"].as_str().unwrap_or(""));
            if let Some(held) = held.and_then(Value::as_array_mut) {
                card_offers::uncover(&row, held);
            }
            if row["auto"] == true {
                self.fill_offer(&row);
            }
        }
    }

    /// Check the list of cards a player built. It is refused with every reason, or a
    /// copy of it is kept as it is now.
    pub(super) fn op_register(&mut self, step: &Value) -> Result<&'static str, String> {
        let row = self.listed("lists", step)?;
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let list = card_lists::built(&self.doc, &self.zones, &row, &actor);
        let found = card_lists::issues(&self.live_doc(), &row, &list);
        if !found.is_empty() {
            let said: Vec<String> = found.into_iter().map(|issue| issue.text).collect();
            return Err(said.join(". "));
        }
        if let Some(keep) = row["keep"].as_str() {
            let key = piles::stored_key(&self.doc, &self.zones, keep, &actor);
            self.zones.insert(key, json!(card_lists::kept(&list)));
        }
        Ok("next")
    }

    /// Refuse cards that were picked from another pile and still lie there.
    pub(super) fn lies_in(&self, pile: &str, rows: &[&Value]) -> Result<(), String> {
        let astray = |row: &&Value| card_moves::elsewhere(row, pile, &self.zones);
        match rows.iter().any(astray) {
            true => Err("That card lies in another pile".into()),
            false => Ok(()),
        }
    }

    /// Note that a card moved, without which card it was.
    pub(super) fn record_unseen(&mut self, from: &str, to: &str, card: &Value) {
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

    pub(super) fn put_in(&mut self, key: &str, card: Value) {
        let pile = self.zones.entry(key.to_string()).or_insert(json!([]));
        if let Some(pile) = pile.as_array_mut() {
            pile.push(card);
        }
    }
}
