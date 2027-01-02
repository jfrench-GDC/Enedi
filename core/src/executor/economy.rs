//! Running the steps that make things, use them up and share out too little.
use super::*;
use crate::economy::{self, Ask, Stock};
use crate::selection::{self, Weighed};
use std::collections::BTreeMap;

impl Runner {
    fn is_personal(&self, resource: &str) -> bool {
        let owner = self.balance(resource).and_then(|row| row["owner"].as_str());
        owner.unwrap_or("personal") == "personal"
    }

    /// What this character could still spend of something, and hold of it.
    fn stock_of(&mut self, resource: &str, who: &str) -> Result<Stock, String> {
        let now = self.amount(resource, who)?;
        let meta = self.balance(resource).unwrap_or(&Value::Null);
        let least = as_i64(meta.get("min")).unwrap_or(0);
        Ok(Stock {
            left: now.saturating_sub(least),
            room: meta.get("max").and_then(i64_of).map(|most| most - now),
        })
    }

    /// Change a balance for one character. Another seat's own is changed only
    /// where the author lets others change it.
    fn change_for(&mut self, who: &str, resource: &str, change: i64) -> Result<(), String> {
        if !self.is_personal(resource) {
            return self.adjust_top(resource, who, change, "staged", false, None);
        }
        let mine = who == self.acting_seat();
        let one = json!({"resource": resource, "amount": change,
            "target": if mine { "self" } else { "other" }});
        let aim = std::mem::replace(&mut self.aim, who.to_string());
        let done = self.op_adjust(&one);
        self.aim = aim;
        done.map(|_| ())
    }

    /// Everyone this step goes through, in the author's order.
    fn in_line(&mut self, step: &Value) -> Result<Vec<Value>, String> {
        let mut rows = vec![];
        for row in self.open_to(step)? {
            let by = self.about(&row, |run| run.eval(&step["by"]))?;
            rows.push(Weighed {
                by: int_or_zero(&by),
                same: Value::Null,
                row,
            });
        }
        let (all, ties) = (rows.len() as i64, step["ties"].as_str().unwrap_or("first"));
        let rng = &mut self.rng;
        let chance = |count: usize| rng.index(count as i64) as usize;
        let lowest = step["order"] == "lowest";
        Ok(selection::taken(rows, lowest, Some(all), ties, chance))
    }

    /// How often one of them wants this, and what it changes each time.
    fn ask_of(
        &mut self,
        step: &Value,
        who: &str,
        names: &mut BTreeMap<String, (String, String)>,
        stock: &mut BTreeMap<String, Stock>,
    ) -> Result<Ask, String> {
        let mut ask = Ask {
            times: self.whole(&step["times"], 1)?.max(0),
            ..Ask::default()
        };
        for (field, takes) in [("takes", true), ("gives", false)] {
            for row in arr(step, field) {
                let name = json_str(&row["resource"]);
                let amount = self.whole(&row["amount"], 1)?.max(0);
                let slot = self.slot(&name, who);
                if !stock.contains_key(&slot) {
                    stock.insert(slot.clone(), self.stock_of(&name, who)?);
                }
                let (takes, gives) = if takes { (amount, 0) } else { (0, amount) };
                economy::add(&mut ask.changes, &slot, takes, gives);
                names.insert(slot, (name, who.to_string()));
            }
        }
        Ok(ask)
    }

    pub(super) fn op_provide(&mut self, step: &Value) -> Result<&'static str, String> {
        let rows = self.in_line(step)?;
        let (mut names, mut stock) = (BTreeMap::new(), BTreeMap::new());
        let mut asks = vec![];
        for row in &rows {
            let who = json_str(&row["value"]);
            let ask = self.about(row, |run| run.ask_of(step, &who, &mut names, &mut stock))?;
            asks.push(ask);
        }
        if !step["total"].is_null() {
            let total = self.whole(&step["total"], 0)?;
            let counts: Vec<i64> = asks.iter().map(|ask| ask.times).collect();
            let shares = economy::split(total, &counts, step["rest"].as_str().unwrap_or("keep"));
            for (ask, share) in asks.iter_mut().zip(shares) {
                ask.times = share;
            }
        }
        let how = step["how"].as_str().unwrap_or("first");
        let served = economy::serve(&asks, stock, how, step["full"] == "stop")?;
        let mut got = vec![0i64; asks.len()];
        for (at, times) in served {
            got[at] += times;
            let who = json_str(&rows[at]["value"]);
            for (slot, (takes, gives)) in &asks[at].changes {
                let change = gives.saturating_sub(*takes).saturating_mul(times);
                if change != 0 {
                    self.change_for(&who, &names[slot].0, change)?;
                }
            }
        }
        let counted = |count: &dyn Fn(usize) -> i64| -> Vec<Value> {
            let rows = rows.iter().enumerate().filter(|(at, _)| count(*at) > 0);
            let rows = rows.map(|(at, row)| {
                let mut row = row.clone();
                row["amount"] = json!(count(at));
                row
            });
            rows.collect()
        };
        let short = counted(&|at| asks[at].times - got[at]);
        if !short.is_empty() && crate::disclosure::in_the_open(&self.doc, step) {
            let who: Vec<String> = short.iter().map(|row| json_str(&row["value"])).collect();
            let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
            self.events.push(economy::event(step, procedure, &who));
        }
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            self.keep_picked(step, counted(&|at| got[at]));
            let mut kept = step.clone();
            kept["as"] = json!(economy::short(name));
            self.keep_picked(&kept, short);
        }
        Ok("next")
    }
}
