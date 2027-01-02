//! Playing cards to a trick.
use super::*;
use crate::{card_play, piles, seats};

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
            self.ensure_actor(winner);
            let taken = piles::stored_key(&self.doc, &self.zones, trick.taken(), winner);
            let cards = self.zones.insert(trick.table().into(), json!([]));
            for card in cards.iter().flat_map(|pile| pile.as_array()).flatten() {
                let card = json!(card_id(card));
                self.put_in(&taken, card.clone());
                self.record_zone(trick.table(), trick.taken(), &card);
            }
            won[winner] = json!(card_play::WON);
            self.line_top("trick", &format!("{winner} takes the trick"));
        }
        if let Some(name) = step["as"].as_str() {
            self.keep_answers(name, won);
        }
        Ok("next")
    }

    fn put_in(&mut self, key: &str, card: Value) {
        let pile = self.zones.entry(key.to_string()).or_insert(json!([]));
        if let Some(pile) = pile.as_array_mut() {
            pile.push(card);
        }
    }
}
