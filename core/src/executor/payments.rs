//! Running the steps that pay, and the pots that hold what was set aside.
use super::*;
use crate::payments::{self, Share};
use std::collections::BTreeMap;

impl Runner {
    fn price_of(&mut self, costs: &Value) -> Result<BTreeMap<String, i64>, String> {
        payments::price(costs, |node| Ok(int_or_zero(&self.eval(node)?)))
    }

    /// Whether this character can pay all of it at once.
    pub(super) fn affords(
        &mut self,
        who: &str,
        price: &BTreeMap<String, i64>,
    ) -> Result<bool, String> {
        for (name, need) in price {
            let least = as_i64(self.balance(name).and_then(|row| row.get("min"))).unwrap_or(0);
            let have = self.amount(name, who)?;
            if *need > 0 && !crate::resolution::can_afford(have, *need, least) {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(super) fn op_pay(&mut self, step: &Value) -> Result<&'static str, String> {
        self.by_whom(step, Self::pay, Self::unpaid)
    }

    fn pay(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        let who = self.acting_seat();
        let mut open = Vec::new();
        for way in arr(step, "ways") {
            if !way["when"].is_null() && !self.truth_at(&way["when"])? {
                continue;
            }
            let price = self.price_of(&way["costs"])?;
            if self.affords(&who, &price)? {
                open.push((way.clone(), price));
            }
        }
        if open.is_empty() {
            return self.unpaid(step, key);
        }
        if self.mem_get(key, "value").is_none() {
            let may = step["may"] == true;
            if open.len() == 1 && !may {
                self.mem_set(key, "value", json!({"option": open[0].0["id"]}));
            } else if !self.queue.is_empty() {
                let value = self.queue.remove(0);
                self.mem_set(key, "value", value);
            } else {
                let named = Value::Object(self.resources.clone());
                let mut options: Vec<Value> = (open.iter())
                    .map(|(way, price)| {
                        json!({"id": way["id"], "label": payments::said(way, price, &named)})
                    })
                    .collect();
                if may {
                    options.push(json!({"id": payments::UNPAID, "label": "Do not pay"}));
                }
                let mut asked = step.clone();
                asked["options"] = json!(options);
                asked["type"] = json!("entity");
                self.pause_choice(&asked, key);
                return Ok("wait");
            }
        }
        let given = self.mem_get(key, "value").cloned().unwrap_or(Value::Null);
        let given = given.get("option").unwrap_or(&given);
        if *given == payments::UNPAID && step["may"] == true {
            return self.paid(step, key, payments::UNPAID, "Not paid");
        }
        let found = open.into_iter().find(|(way, _)| way["id"] == *given);
        let (way, price) = found.ok_or("You cannot pay that way now")?;
        for (name, need) in price.iter().filter(|(_, need)| **need > 0) {
            self.adjust_top(name, &who, -need, "cost", false, None)?;
            self.spent += need;
        }
        let id = json_str(&way["id"]);
        let label = way["label"].as_str().unwrap_or(&id).to_string();
        self.paid(step, key, &id, &label)
    }

    /// Remember which way was paid, as a result later rules can read.
    fn paid(
        &mut self,
        step: &Value,
        key: &str,
        id: &str,
        label: &str,
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            self.top_mut().map["locals"][crate::contests::ledger(name)] = json!({"id": id});
            let name = name.to_string();
            self.bind(
                &name,
                json!(label),
                "text",
                "procedure",
                "temporary",
                "public",
            );
        }
        self.mem_set(key, "phase", json!("done"));
        self.line_top("pay", label);
        Ok("next")
    }

    fn unpaid(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        if step["none"] == "skip" {
            return self.paid(step, key, payments::UNPAID, "Not paid");
        }
        if self.has_answered() {
            return self.call_off();
        }
        Err("Nobody here can pay for this".into())
    }

    pub(super) fn shares_of(&self, pot: &str) -> Vec<Share> {
        payments::shares(&self.values, pot)
    }

    pub(super) fn locked(&self, pot: &str) -> bool {
        let key = py_key(&payments::lock(pot));
        self.values.get(&key).and_then(i64_of).unwrap_or(0) > 0
    }

    /// Change what a pot holds, so that calling the action off puts it back.
    pub(super) fn put(&mut self, slot: Vec<Value>, now: i64) {
        let key = py_key(&slot);
        let before = self.values.get(&key).and_then(i64_of).unwrap_or(0);
        self.values.insert(key, json!(now));
        self.record("pot", "staged", false, json!(slot), before, now);
    }

    fn return_shares(&mut self, pot: &str, rows: &[Share]) -> Result<(), String> {
        // What was left over from before is nobody's, and stays where it is.
        for row in rows.iter().filter(|row| !row.who.is_empty()) {
            let held = self.shares_of(pot);
            let held = payments::total(&held, Some(&row.resource), Some(&row.who));
            let slot = payments::share(pot, &row.who, &row.resource);
            self.put(slot, held - row.amount);
            self.adjust_top(&row.resource, &row.who, row.amount, "staged", false, None)?;
        }
        Ok(())
    }

    pub(super) fn op_pot(&mut self, step: &Value) -> Result<&'static str, String> {
        let pot = json_str(&step["pot"]);
        let named = arr(&self.doc, "pots")
            .into_iter()
            .find(|row| row["id"] == pot.as_str());
        let label = named
            .and_then(|row| row["label"].as_str())
            .unwrap_or(&pot)
            .to_string();
        let does = json_str(&step["do"]);
        let held = self.shares_of(&pot);
        if matches!(does.as_str(), "add" | "take_back" | "lock") && self.locked(&pot) {
            return Err(format!("{label} is locked"));
        }
        match does.as_str() {
            "add" => {
                let name = json_str(&step["resource"]);
                let amount = match &step["amount"] {
                    Value::Null => 1,
                    node => int_or_zero(&self.eval(node)?),
                };
                let who = match step["target"] == "other" {
                    true => self.aim.clone(),
                    false => self.acting_seat(),
                };
                let price = BTreeMap::from([(name.clone(), amount)]);
                if amount < 1 || !self.affords(&who, &price)? {
                    return Err(format!("There is not enough to put into {label}"));
                }
                let mut one = json!({"resource": name, "amount": -amount});
                one["target"] = step["target"].clone();
                self.op_adjust(&one)?;
                let now = payments::total(&held, Some(&name), Some(&who)) + amount;
                self.put(payments::share(&pot, &who, &name), now);
            }
            "take_back" => {
                let who = self.acting_seat();
                let mine: Vec<Share> = held.into_iter().filter(|row| row.who == who).collect();
                if mine.is_empty() {
                    return Err(format!("You have nothing in {label}"));
                }
                self.return_shares(&pot, &mine)?;
            }
            "return" => {
                self.return_shares(&pot, &held)?;
                self.put(payments::lock(&pot), 0);
            }
            "lock" => self.put(payments::lock(&pot), 1),
            _ => self.settle(step, &pot, &label)?,
        }
        self.line_top("pot", &format!("{does} {label}"));
        Ok("next")
    }

    /// Spend what a pot holds, or hand it to one character. It is empty after.
    fn settle(&mut self, step: &Value, pot: &str, label: &str) -> Result<(), String> {
        let held = self.shares_of(pot);
        if held.is_empty() {
            return Err(format!("There is nothing in {label}"));
        }
        let price = self.price_of(&step["costs"])?;
        for (name, need) in &price {
            if payments::total(&held, Some(name), None) < *need {
                return Err(format!("There is not enough in {label}"));
            }
        }
        if step["extra"] == "return" {
            self.return_shares(pot, &payments::extra(&held, &price))?;
        }
        let mut out: BTreeMap<String, i64> = BTreeMap::new();
        for row in self.shares_of(pot) {
            self.put(payments::share(pot, &row.who, &row.resource), 0);
            *out.entry(row.resource).or_default() += row.amount;
        }
        for (name, amount) in out {
            match step["target"].is_null() {
                true => self.spent += amount,
                false => {
                    let one = json!({"resource": name, "amount": amount, "target": step["target"]});
                    self.op_adjust(&one)?;
                }
            }
        }
        self.put(payments::lock(pot), 0);
        Ok(())
    }

    /// What a rule reads from a pot: how much it holds, or whether it is locked.
    pub(super) fn of_pot(&self, node: &Value) -> Value {
        let pot = json_str(&node["pot"]);
        if node["locked"] == true {
            return json!(self.locked(&pot));
        }
        let own = (node["of"] == "own").then(|| self.acting_seat());
        let held = self.shares_of(&pot);
        json!(payments::total(
            &held,
            node["resource"].as_str(),
            own.as_deref()
        ))
    }
}
