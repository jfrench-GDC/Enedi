//! A round of stakes, and paying what is in a pot by what each put in.
use std::collections::BTreeMap;

use super::*;
use crate::{commitments, payments, pots, seats};

impl Runner {
    /// Give a seat what somebody else has less of, or the other way round. Effects that
    /// make changes larger or smaller do not reach it, as the two sides have to agree.
    pub(super) fn pay_to(&mut self, resource: &str, seat: &str, amount: i64) -> Result<(), String> {
        let change = json!({"op": "adjust", "resource": resource, "amount": {"lit": amount}});
        self.exact = true;
        let paid = self.as_seat(seat, |all| all.perform("adjust", &change));
        self.exact = false;
        paid.map(|_| ())
    }

    fn pot_name(&self, id: &str) -> String {
        let mut pots = arr(&self.doc, "pots").into_iter();
        let named = pots.find(|row| row["id"] == id);
        let label = named.and_then(|row| row["label"].as_str());
        label.unwrap_or(id).to_string()
    }

    /// What is in a pot of one resource. What belongs to nobody was left over when
    /// the pot was last paid.
    fn pot_of(&self, id: &str, resource: &str) -> pots::Pot {
        let mut pot = pots::Pot::default();
        for row in self.shares_of(id) {
            if row.resource != resource {
                continue;
            }
            match row.who.is_empty() {
                true => pot.extra += row.amount,
                false => *pot.paid.entry(row.who).or_default() += row.amount,
            }
        }
        if !self.paid_out(id) {
            let order = seats::order(&self.seating, &self.seats);
            let gone = |seat: &&String| self.values.contains_key(&py_key(&pots::out_of(id, seat)));
            pot.out = order.iter().filter(gone).cloned().collect();
            // Whoever left the game cannot win what they put in before.
            let left = pot.paid.keys().filter(|seat| !order.contains(seat));
            pot.out.extend(left.cloned());
        }
        pot
    }

    /// Go round until everyone has matched the highest stake or dropped out.
    pub(super) fn op_stake(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let (id, resource) = (json_str(&step["pot"]), json_str(&step["resource"]));
        if self.locked(&id) {
            return Err(format!("{} is locked", self.pot_name(&id)));
        }
        let put = |all: &mut Self| {
            let raise = all.number_or(step, "raise", 1)?;
            let least = as_i64(all.balance(&resource).and_then(|row| row.get("min"))).unwrap_or(0);
            let mut line = vec![];
            for name in all.asked_seats(&step["ask"])? {
                let has = all.amount(&resource, &name)?.saturating_sub(least);
                let first = all.as_seat(&name, |all| all.number_or(step, "first", 0))?;
                // What a seat may put in can rest on its own numbers, as what it has does.
                let most = all.as_seat(&name, |all| all.number_or(step, "most", i64::MAX))?;
                line.push(pots::Seat {
                    name,
                    has,
                    first,
                    most,
                });
            }
            let round = pots::opened(step, &all.pot_of(&id, &resource), &line, raise);
            let front: Vec<&str> = pots::speaker(&round).into_iter().collect();
            Ok(json!({"participants": front, "stakes": round}))
        };
        let Some(round) = self.joint(step, &key, put)? else {
            return Ok("wait");
        };
        let held = self.pot_of(&id, &resource);
        if self.paid_out(&id) {
            self.all_back_in(&id);
        }
        for (seat, amount) in round["put"].as_object().into_iter().flatten() {
            if let Some(amount) = amount.as_i64().filter(|amount| *amount > 0) {
                self.pay_to(&resource, seat, -amount)?;
                let now = held.paid.get(seat).copied().unwrap_or(0) + amount;
                self.put(payments::share(&id, seat, &resource), now);
            }
        }
        let out = round["out"].as_array().cloned().unwrap_or_default();
        let mut ledger = Obj::new();
        for seat in round["line"].as_array().into_iter().flatten() {
            let gone = out.contains(seat);
            ledger.insert(
                json_str(seat),
                json!(if gone { pots::OUT } else { pots::IN }),
            );
            if gone {
                self.put(pots::out_of(&id, &json_str(seat)), 1);
            }
        }
        let left = ledger.values().filter(|end| **end == pots::IN).count();
        let name = step["as"].as_str().unwrap_or("").to_string();
        let size = self.pot_of(&id, &resource).size();
        self.keep_answers(&name, Value::Object(ledger));
        self.bind_answer(&name, json!(size));
        self.bind_answer(&format!("{name}.{}", pots::LEFT), json!(left));
        Ok("next")
    }

    /// Whether nothing in a pot is anybody's stake. Nobody is kept out of such a pot. One
    /// that holds several things is a new one only once all of them were paid.
    fn paid_out(&self, id: &str) -> bool {
        self.shares_of(id).iter().all(|row| row.who.is_empty())
    }

    fn all_back_in(&mut self, id: &str) {
        for seat in seats::order(&self.seating, &self.seats) {
            self.values.remove(&py_key(&pots::out_of(id, &seat)));
        }
    }

    /// Pay each part of a pot to the best of those who can win it.
    pub(super) fn op_share_out(&mut self, step: &Value) -> Result<&'static str, String> {
        let (id, resource) = (json_str(&step["pot"]), json_str(&step["resource"]));
        let pot = self.pot_of(&id, &resource);
        if pot.size() == 0 {
            return Err(format!("There is nothing in {}", self.pot_name(&id)));
        }
        let order = seats::order(&self.seating, &self.seats);
        let actor = json_str(&self.top().map["actor"]);
        // What cannot be shared evenly goes first to whoever sits after the one
        // who acts.
        let mut line = seats::meant("others", &order, &actor, &self.aim, &self.seating["team"]);
        line.push(actor);
        let (parts, back) = pots::parts(&pot, &line);
        let mut scores = BTreeMap::new();
        for seat in parts.iter().flat_map(|part| &part.seats) {
            if !scores.contains_key(seat) {
                let score = self.as_seat(seat, |all| all.eval(&step["by"]))?;
                scores.insert(seat.clone(), int_or_zero(&score));
            }
        }
        let keep = step["keep"] == true;
        let (gets, _) = pots::shares(&parts, &scores, step["low"] == true, keep);
        let most = self.balance(&resource).and_then(|row| row["max"].as_i64());
        let mut told = json!({"won": [], "back": []});
        let (mut won, mut left) = (vec![], pot.size());
        let back = back.into_iter().map(|(seat, n)| ("back", seat, n));
        for (key, seat, amount) in back.chain(gets.into_iter().map(|(seat, n)| ("won", seat, n))) {
            // What a player has no room for stays in the pot.
            let room = match most {
                Some(most) => most.saturating_sub(self.amount(&resource, &seat)?),
                None => amount,
            };
            let takes = amount.min(room.max(0));
            if takes > 0 {
                self.pay_to(&resource, &seat, takes)?;
                left -= takes;
                if let Some(rows) = told[key].as_array_mut() {
                    rows.push(json!({"seat": seat, "amount": takes}));
                }
            }
            if key == "won" {
                won.push((seat, takes));
            }
        }
        for seat in pot.paid.keys() {
            self.put(payments::share(&id, seat, &resource), 0);
        }
        self.put(payments::share(&id, "", &resource), left);
        if self.paid_out(&id) {
            self.all_back_in(&id);
            self.put(payments::lock(&id), 0);
        }
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(
            json!({"id": "shared_out", "for": "table", "procedure": procedure, "payload": told}),
        );
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let ledger = won.iter().map(|(seat, _)| (seat.clone(), json!(pots::WON)));
            let ledger: Obj = ledger.collect();
            self.keep_answers(name, Value::Object(ledger));
            let rows: Vec<Value> = won
                .iter()
                .map(|(seat, n)| json!({"seat": seat, "picks": [{"id": pots::WON, "value": n}]}))
                .collect();
            self.top_mut().map["locals"][commitments::rows_name(name)] = json!(rows);
            self.bind_answer(name, json!(won.iter().map(|(_, n)| n).sum::<i64>()));
        }
        Ok("next")
    }
}
