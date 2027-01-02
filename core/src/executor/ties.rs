//! Cards in play: picking them wherever they lie, and putting one under another.
use super::*;
use crate::{card_moves, card_ties, piles, seats, selection};

/// Stands for the player each card belongs to.
pub(super) const OWNER: &str = "owner";

impl Runner {
    /// The cards of a pile in play, those under them, or those of the other players.
    pub(super) fn tied_cards(&mut self, sort: &str, zone: &str, actor: &str) -> Vec<Value> {
        let whose: Vec<String> = match sort {
            "theirs" => {
                let order = seats::order(&self.seating, &self.seats);
                order.into_iter().filter(|seat| seat != actor).collect()
            }
            _ => vec![actor.to_string()],
        };
        whose.iter().for_each(|seat| self.ensure_actor(seat));
        let live = self.live_doc();
        let open = |seat: &str| {
            let zone = piles::zone_meta(&self.doc, zone);
            sort != "theirs" || zone.is_some_and(|zone| piles::visible(zone, seat, false))
        };
        let name = |card: &Value| crate::journeys::label(&live, "cards", &card_id(card));
        let mut out = vec![];
        for seat in whose.iter().filter(|_| open(actor)) {
            let key = piles::stored_key(&self.doc, &self.zones, zone, seat);
            let pile = self.zones.get(&key).and_then(Value::as_array);
            let pile = pile.map_or(&[][..], Vec::as_slice);
            let mut add = |card: &Value, label: String, place: Option<usize>| {
                let id = card_id(card);
                out.push(
                    json!({"id": id, "value": id, "label": label, "kind": "card",
                    "seat": seat, "theirs": sort == "theirs", "lay": card, "below": place.is_none(), "place": place}),
                );
            };
            if sort == "under" {
                // Nobody is told what lies under a card that is face down.
                let hidden = |host: &Value| crate::card_columns::down(host);
                let layers = card_ties::layers(pile).into_iter();
                for (host, card) in layers.filter(|(host, _)| !hidden(host)) {
                    add(card, format!("{} under {}", name(card), name(host)), None);
                }
                continue;
            }
            for (at, card) in pile.iter().enumerate() {
                if !crate::card_columns::down(card) {
                    add(card, name(card), Some(at + 1));
                }
            }
        }
        out
    }

    /// Take picked cards from where each of them lies, in the order they were picked,
    /// with the player whose pile each came from.
    pub(super) fn take_picked(
        &mut self,
        zone: &str,
        actor: &str,
        rows: &[&Value],
        copy: bool,
    ) -> Result<Vec<(Value, String)>, String> {
        let whose = |row: &Value| row["seat"].as_str().unwrap_or(actor).to_string();
        let mut found: Vec<Option<(Value, String)>> = vec![None; rows.len()];
        let mut seats: Vec<String> = rows.iter().map(|row| whose(row)).collect();
        seats.sort();
        seats.dedup();
        for seat in seats {
            let key = piles::stored_key(&self.doc, &self.zones, zone, &seat);
            let held = self.zones.get(&key).and_then(Value::as_array);
            let mut held = held.cloned().unwrap_or_default();
            let own = |below: bool| {
                let rows = rows.iter().enumerate();
                rows.filter(move |(_, row)| (row["below"] == true) == below)
                    .filter(|(_, row)| whose(row) == seat)
                    .map(|(at, row)| (at, *row))
                    .collect::<Vec<(usize, &Value)>>()
            };
            // Cards under others first, while those still lie where they did.
            for (at, row) in own(true) {
                let card = card_ties::lift(&mut held, row).ok_or("That card is no longer there")?;
                found[at] = Some((card, seat.clone()));
            }
            let top = own(false);
            let picked: Vec<&Value> = top.iter().map(|(_, row)| *row).collect();
            self.lies_in(&key, &picked)?;
            let cards = card_moves::take(&mut held, &picked)?;
            for ((at, _), card) in top.iter().zip(cards) {
                found[*at] = Some((card, seat.clone()));
            }
            if !copy {
                self.zones.insert(key, json!(held));
            }
        }
        Ok(found.into_iter().flatten().collect())
    }

    /// Put cards under another one in play, or over it.
    pub(super) fn op_attach(&mut self, step: &Value) -> Result<&'static str, String> {
        let actor = json_str(&self.top().map["actor"]);
        self.ensure_actor(&actor);
        let (from, to) = (json_str(&step["from"]), json_str(&step["to"]));
        let how = json_str(&step["how"]);
        let side = step["side"].as_str().filter(|side| !side.is_empty());
        let picked = |run: &Self, node: &Value| -> Vec<Value> {
            let name = json_str(&node["picked"]);
            let held = &run.top().map["locals"][selection::ledger(&name)];
            selection::rows(held, node).into_iter().cloned().collect()
        };
        let onto = picked(self, &step["onto"]);
        let [onto] = onto.as_slice() else {
            return Err("Choose one card to put them with".into());
        };
        let rows = picked(self, &step["cards"]);
        let whose = onto["seat"].as_str().unwrap_or(&actor).to_string();
        self.ensure_actor(&whose);
        let key = piles::stored_key(&self.doc, &self.zones, &to, &whose);
        for row in &rows {
            let (card, seat) = self.take_picked(&from, &actor, &[row], false)?.remove(0);
            let card = card_moves::plain(card);
            let place = (from.as_str(), seat.as_str());
            let card = card_ties::arrive(&self.doc, &self.zones, card, place, &to).remove(0);
            self.record_zone(&from, &to, &card);
            let live = self.live_doc();
            let pile = self.zones.get_mut(&key).and_then(Value::as_array_mut);
            let host = pile
                .into_iter()
                .flatten()
                .find(|card| card_id(card) == onto["value"] && card_ties::same(onto, card));
            let host = host.ok_or("The card to put them with is no longer there")?;
            *host = card_ties::attach(&live, host, card, &how, side)?;
        }
        self.settle_offers(&[&from, &to]);
        Ok("next")
    }
}
