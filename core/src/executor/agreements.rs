//! Making a trade, and calling in what was promised.
use std::collections::BTreeMap;

use super::*;
use crate::{agreements, commitments, questions};

type Stocks = BTreeMap<(String, String), agreements::Stock>;

impl Runner {
    /// What each of these seats has of each good, and how much more it can hold.
    fn stock(&mut self, seats: &[String], goods: &[Value]) -> Result<Stocks, String> {
        let mut found = Stocks::new();
        for seat in seats {
            for good in goods {
                let id = json_str(&good["id"]);
                let now = self.amount(&id, seat)?;
                let meta = self.balance(&id).cloned().unwrap_or(Value::Null);
                let least = as_i64(meta.get("min")).unwrap_or(0);
                let most = meta["max"].as_i64().unwrap_or(i64::MAX);
                let own = agreements::Stock {
                    has: now.saturating_sub(least).max(0),
                    room: most.saturating_sub(now).max(0),
                };
                found.insert((seat.clone(), id), own);
            }
        }
        Ok(found)
    }

    fn tell_trade(&mut self, payload: Value) {
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(
            json!({"id": "bargained", "for": "table", "procedure": procedure,
            "payload": payload}),
        );
    }

    /// Say what a party just did. Only the parties of a private trade know its terms.
    pub(super) fn tell_bargain(&mut self, said: &Value) {
        self.tell_trade(said.clone());
    }

    /// Let some players agree on who gives whom what, and then move all of it.
    pub(super) fn op_trade(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let put = |all: &mut Self| {
            let mut parties = vec![json_str(&all.top().map["actor"])];
            for seat in all.asked_seats(&step["ask"])? {
                if !parties.contains(&seat) {
                    parties.push(seat);
                }
            }
            if parties.len() > agreements::MOST_PARTIES {
                return Err(agreements::TOO_MANY.into());
            }
            let mut goods = vec![];
            for id in step["goods"].as_array().into_iter().flatten() {
                let id = json_str(id);
                let meta = all.balance(&id).cloned().unwrap_or(Value::Null);
                let label = meta["label"].as_str().unwrap_or(&id);
                let most = meta["max"].as_i64().unwrap_or(agreements::UNCAPPED);
                goods.push(json!({"id": id, "label": label, "most": most}));
            }
            let stock = all.stock(&parties, &goods)?;
            let due = all.number_or(step, "due", 1)?;
            let trade = agreements::opened(step, &parties, goods, &stock, due);
            let front: Vec<&str> = agreements::speaker(&trade).into_iter().collect();
            Ok(json!({"participants": front, "trade": trade}))
        };
        let Some(trade) = self.joint(step, &key, put)? else {
            return Ok("wait");
        };
        let name = step["as"].as_str().unwrap_or("").to_string();
        let parties: Vec<String> = trade["parties"]
            .as_array()
            .into_iter()
            .flatten()
            .map(json_str)
            .collect();
        let goods = trade["goods"].as_array().cloned().unwrap_or_default();
        let mut signed = trade["over"] == agreements::SIGNED;
        if signed {
            // Something may have changed what they have while they talked.
            let stock = self.stock(&parties, &goods)?;
            match agreements::settle(&trade, &stock) {
                Some(changes) => {
                    // What is given goes first, so nobody is ever seen to have both.
                    let (gives, gets): (Vec<_>, Vec<_>) =
                        changes.into_iter().partition(|(_, _, n)| *n < 0);
                    for (seat, good, amount) in gives.into_iter().chain(gets) {
                        self.pay_to(&good, &seat, amount)?;
                    }
                    let terms = match trade["private"] == true {
                        true => json!([]),
                        false => trade["terms"].clone(),
                    };
                    self.tell_trade(json!({"does": "signed", "terms": terms}));
                    self.promises.extend(agreements::promises(&name, &trade));
                }
                None => {
                    signed = false;
                    self.tell_trade(json!({"does": "void"}));
                }
            }
        }
        let mut ledger = Obj::new();
        for seat in &parties {
            let end = match signed {
                true => agreements::SIGNED,
                false if trade["no"] == *seat => agreements::REFUSED,
                false => continue,
            };
            ledger.insert(seat.clone(), json!(end));
        }
        let ended: Vec<Value> = ledger
            .iter()
            .map(|(seat, end)| json!({"seat": seat, "picks": [{"id": end, "value": signed}]}))
            .collect();
        self.keep_answers(&name, Value::Object(ledger));
        self.top_mut().map["locals"][commitments::rows_name(&name)] = json!(ended);
        self.bind_answer(&name, json!(signed));
        Ok("next")
    }

    /// Call in what was promised in a trade, and act on each promise that is broken
    /// as whoever broke it.
    pub(super) fn op_collect(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let from = json_str(&step["asked"]);
        let name = step["as"].as_str().unwrap_or("").to_string();
        let run = format!("{from}#{}.{key}", self.stack.len());
        if self.mem_get(&key, "iter").is_none() {
            let (mut due, mut left) = (vec![], vec![]);
            for mut row in std::mem::take(&mut self.promises) {
                let wait = row["wait"].as_i64().unwrap_or(0);
                if row["trade"] != from {
                    left.push(row);
                } else if wait > 0 {
                    row["wait"] = json!(wait - 1);
                    left.push(row);
                } else {
                    due.push(row);
                }
            }
            self.promises = left;
            self.sealed.insert(run.clone(), json!({ "run": due }));
            let own = self.top().map["actor"].clone();
            self.mem_set(&key, "own", own);
            self.mem_set(&key, "iter", json!(0));
        }
        let own = self.mem_get(&key, "own").cloned().unwrap_or(Value::Null);
        loop {
            let at = self
                .mem_get(&key, "iter")
                .and_then(Value::as_u64)
                .unwrap_or(0) as usize;
            let row = self
                .sealed
                .get(&run)
                .and_then(|set| set["run"].get(at).cloned());
            let Some(row) = row else {
                self.act_as_self(&own);
                self.sealed.remove(&run);
                self.mem_set(&key, "phase", json!("done"));
                return Ok("next");
            };
            self.mem_set(&key, "iter", json!(at + 1));
            let (giver, taker) = (json_str(&row["from"]), json_str(&row["to"]));
            let (good, amount) = (json_str(&row["good"]), row["n"].as_i64().unwrap_or(0));
            let terms = match row["private"] == true {
                true => json!([]),
                false => json!([row]),
            };
            self.act_as(&own, &giver);
            self.bind_answer(&name, json!(amount));
            let holds = match &step["when"] {
                Value::Null => row["over"] != true,
                rule => {
                    let frame = self.top().clone_frame();
                    row["over"] != true && self.truth(&frame, rule)?
                }
            };
            let held = row["held"] == true;
            if !holds {
                if held {
                    self.deliver(&row, None)?;
                }
                if row["over"] != true {
                    self.tell_trade(json!({"does": "over", "terms": terms}));
                }
                continue;
            }
            let goods = [json!({ "id": good })];
            let stock = self.stock(std::slice::from_ref(&giver), &goods)?;
            let has = stock.values().next().map_or(0, |own| own.has);
            if held || has >= amount {
                self.deliver(&row, Some(&taker))?;
                self.tell_trade(json!({"does": "kept", "terms": terms}));
                continue;
            }
            self.tell_trade(json!({"does": "broken", "terms": terms}));
            if step["keep"] == true {
                self.promises.push(row);
            }
            let sides = json!({giver.as_str(): agreements::OWES, taker.as_str(): agreements::OWED});
            self.top_mut().map["locals"][questions::ledger(&name)] = sides;
            let body = json!({"steps": step["steps"], "ip": 0, "kind": "repeat-body",
                "iter": at + 1});
            if let Some(seq) = self.top_mut().map["seq"].as_array_mut() {
                seq.push(body);
            }
            return Ok("push");
        }
    }

    /// Hand over what was promised or put down. What the taker has no room for stays
    /// with the giver, and a deposit that neither has room for stays put down.
    fn deliver(&mut self, row: &Value, taker: Option<&str>) -> Result<(), String> {
        let (good, giver) = (json_str(&row["good"]), json_str(&row["from"]));
        let goods = [json!({ "id": good })];
        let held = row["held"] == true;
        let mut left = row["n"].as_i64().unwrap_or(0);
        for seat in taker.into_iter().chain(held.then_some(&*giver)) {
            let stock = self.stock(&[seat.to_string()], &goods)?;
            let fits = stock.values().next().map_or(0, |own| own.room).min(left);
            if fits <= 0 {
                continue;
            }
            if !held {
                self.pay_to(&good, &giver, -fits)?;
            }
            self.pay_to(&good, seat, fits)?;
            left -= fits;
        }
        if held && left > 0 {
            let mut rest = row.clone();
            rest["n"] = json!(left);
            // What goes back to the giver is theirs, whatever holds later.
            rest["over"] = json!(taker.is_none());
            self.promises.push(rest);
        }
        Ok(())
    }

    /// Go on as another seat, and remember whose action it is.
    pub(super) fn act_as(&mut self, own: &Value, seat: &str) {
        let frame = self.top_mut();
        frame.map.entry("began").or_insert(own.clone());
        frame.map.insert("actor".into(), json!(seat));
        self.ensure_actor(seat);
    }

    pub(super) fn act_as_self(&mut self, own: &Value) {
        let frame = self.top_mut();
        if frame.map.get("began") == Some(own) {
            frame.map.remove("began");
        }
        frame.map.insert("actor".into(), own.clone());
    }
}
