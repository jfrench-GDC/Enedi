//! Running the steps that buy and sell.
use super::*;
use crate::journeys::state;
use crate::markets::{self, Deal, Held, Trader};

/// One question in place of a count that is asked for.
struct Buyer<'a> {
    run: &'a mut Runner,
    who: String,
}

impl Trader for Buyer<'_> {
    fn held(&mut self, resource: &str) -> Result<Held, String> {
        let now = self.run.amount(resource, &self.who)?;
        let meta = self.run.balance(resource).unwrap_or(&Value::Null);
        Ok(Held {
            now,
            least: as_i64(meta.get("min")).unwrap_or(0),
            most: meta.get("max").and_then(i64_of),
        })
    }

    fn copies(&mut self, item: &str) -> i64 {
        let held = state::copies(&self.run.journey, &self.who);
        held.filter(|row| row["item"] == item).count() as i64
    }

    fn number(&mut self, node: &Value) -> Result<i64, String> {
        Ok(int_or_zero(&self.run.eval(node)?))
    }

    fn holds(&mut self, node: &Value) -> Result<bool, String> {
        self.run.truth_at(node)
    }
}

impl Runner {
    fn buyer(&mut self) -> Buyer<'_> {
        let who = self.acting_seat();
        Buyer { run: self, who }
    }

    /// The price of the next one, for a rule that reads it.
    pub(super) fn of_market(&mut self, node: &Value) -> Result<Value, String> {
        let (market, good) = (json_str(&node["market"]), json_str(&node["good"]));
        let book = json!({"markets": self.doc["markets"]});
        markets::price(&book, &market, &good, &mut self.buyer()).map(|price| json!(price))
    }

    pub(super) fn op_market(&mut self, step: &Value) -> Result<&'static str, String> {
        self.by_whom(step, Self::trade, Self::untraded)
    }

    /// Let a player choose what to buy, and how many, and pay for it.
    fn trade(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        let market = markets::market(&self.doc, &json_str(&step["market"])).cloned();
        let market = market.ok_or("That market is gone")?;
        let selling = step["do"] == "sell";
        let limit = match step["choose"] == true {
            true => markets::PICKED,
            false => markets::MOST,
        };
        let want = self.whole(&step["amount"], 1)?.clamp(0, limit);
        let least = if step["choose"] == true { 1 } else { want };
        let mut open = vec![];
        for good in markets::goods(&market, step) {
            let most = markets::most(&market, good, want, selling, &mut self.buyer())?;
            if most >= least.max(1) {
                open.push((good.clone(), most));
            }
        }
        if open.is_empty() {
            return self.untraded(step, key);
        }
        let given = match self.mem_get(key, "value").cloned() {
            None if self.queue.is_empty() => Value::Null,
            None => self.queue.remove(0),
            Some(given) => given,
        };
        let mut given = given.get("option").cloned().unwrap_or(given);
        let may = step["may"] == true;
        if may && given == markets::NOTHING {
            return self.traded(step, key, markets::NOTHING, 0, 0);
        }
        // The author named one thing, so there is nothing to choose between.
        let only = arr(step, "goods").len() == 1 && !may;
        let chosen = match self.mem_get(key, "good").cloned() {
            None if only => open[0].0["id"].clone(),
            None if given.is_null() => {
                let mut options = vec![];
                for (good, _) in &open {
                    let deal = self.price_for(&market, good, least.max(1), selling)?;
                    let label = self.trade_words(good, least.max(1), &deal);
                    options.push(json!({"id": good["id"], "label": label}));
                }
                let asked = if selling { "Sell what?" } else { "Buy what?" };
                return Ok(self.ask_trade(step, key, options, asked, may));
            }
            None => std::mem::take(&mut given),
            Some(chosen) => chosen,
        };
        let found = open.into_iter().find(|(good, _)| good["id"] == chosen);
        let (good, most) = found.ok_or("That is not on offer now")?;
        let mut count = want;
        if step["choose"] == true {
            self.mem_set(key, "good", chosen);
            self.mem_remove(key, "value");
            count = match most {
                1 => 1,
                _ if given.is_null() && !self.queue.is_empty() => {
                    let given = self.queue.remove(0);
                    count_of(given.get("option").unwrap_or(&given))
                }
                _ if given.is_null() => {
                    let mut options = vec![];
                    for count in 1..=most {
                        let deal = self.price_for(&market, &good, count, selling)?;
                        let label = self.trade_words(&Value::Null, count, &deal);
                        options.push(json!({"id": count.to_string(), "label": label}));
                    }
                    return Ok(self.ask_trade(step, key, options, "How many?", may));
                }
                _ => count_of(&given),
            };
            if !(1..=most).contains(&count) {
                return Err("That many cannot be traded now".into());
            }
        }
        let deal = self.price_for(&market, &good, count, selling)?;
        self.hand_over(&good, count, selling, &deal)?;
        let paid = deal.price.get(&json_str(&market["pays"])).copied();
        let id = json_str(&good["id"]);
        self.traded(step, key, &id, count, paid.unwrap_or(0))
    }

    fn price_for(
        &mut self,
        market: &Value,
        good: &Value,
        count: i64,
        selling: bool,
    ) -> Result<Deal, String> {
        let deal = markets::deal(market, good, count, selling, &mut self.buyer())?;
        deal.ok_or_else(|| "That is not on offer now".into())
    }

    /// How a good reads on its button: what it is, how many, and the price.
    fn trade_words(&self, good: &Value, count: i64, deal: &Deal) -> String {
        let named = Value::Object(self.resources.clone());
        let way = match good["label"].as_str() {
            Some(label) if count > 1 => json!({"label": format!("{count} {label}")}),
            Some(label) => json!({ "label": label }),
            None => json!({"label": count.to_string()}),
        };
        crate::payments::said(&way, &deal.price, &named)
    }

    fn ask_trade(
        &mut self,
        step: &Value,
        key: &str,
        mut options: Vec<Value>,
        ask: &str,
        may: bool,
    ) -> &'static str {
        if may {
            options.push(json!({"id": markets::NOTHING, "label": "Nothing"}));
        }
        let mut asked = step.clone();
        asked["options"] = json!(options);
        asked["type"] = json!("entity");
        if step["prompt"].as_str().is_none_or(str::is_empty) || ask == "How many?" {
            asked["prompt"] = json!(ask);
        }
        self.pause_choice(&asked, key);
        "wait"
    }

    /// The price leaves first, and then the goods, the stock and the price move.
    fn hand_over(
        &mut self,
        good: &Value,
        count: i64,
        selling: bool,
        deal: &Deal,
    ) -> Result<(), String> {
        let who = self.acting_seat();
        let way = if selling { -1 } else { 1 };
        let pay = |run: &mut Self| -> Result<(), String> {
            for (id, amount) in &deal.price {
                let group = if selling { "staged" } else { "cost" };
                run.adjust_top(id, &who, -way * amount, group, false, None)?;
                if !selling {
                    run.spent += amount;
                }
            }
            Ok(())
        };
        if !selling {
            pay(self)?;
        }
        for (kind, id, each) in markets::gives(good) {
            let much = each.saturating_mul(count);
            if kind == "item" {
                (0..much).try_for_each(|_| self.hand_item(id, &who, selling))?;
            } else {
                self.adjust_top(id, &who, way * much, "staged", false, None)?;
            }
        }
        if selling {
            pay(self)?;
        }
        for (field, change) in [("stock", -way * deal.stock), ("by", deal.moved)] {
            if let Some(id) = good[field].as_str().filter(|_| change != 0) {
                self.adjust_top(id, &who, change, "staged", false, None)?;
            }
        }
        Ok(())
    }

    /// Give somebody an item or take one, so that calling the action off puts it
    /// back where it was.
    fn hand_item(&mut self, item: &str, who: &str, away: bool) -> Result<(), String> {
        let book = self.book.clone().ok_or("That item is gone")?;
        let held = |run: &Self| -> Vec<Value> {
            let rows = run.journey.get("items").and_then(Value::as_array);
            rows.cloned().unwrap_or_default()
        };
        let before = held(self);
        if away {
            self.drop_copy(who, item);
        } else {
            let made = book.item(item).ok_or("That item is gone")?;
            state::add_copy(&mut self.journey, made, who, false);
        }
        let now = held(self);
        let (more, fewer) = if away {
            (&before, &now)
        } else {
            (&now, &before)
        };
        let copy = more.iter().find(|row| !fewer.contains(row)).cloned();
        let id = json_str(&self.top().map["id"]);
        self.mutations.push(json!({
            "source": format!("{id}:item"), "group": "staged", "committed": false,
            "copy": copy, "gone": away, "refunded": false
        }));
        Ok(())
    }

    /// Undo one copy of an item that changed hands in an action now called off.
    pub(super) fn return_item(&mut self, mutation: &Value) {
        let Some(rows) = self.journey.get_mut("items").and_then(Value::as_array_mut) else {
            return;
        };
        match mutation["gone"] == true {
            true => rows.push(mutation["copy"].clone()),
            false => rows.retain(|row| row["id"] != mutation["copy"]["id"]),
        }
    }

    /// Remember what was traded, as a result that later rules can read.
    fn traded(
        &mut self,
        step: &Value,
        key: &str,
        good: &str,
        count: i64,
        paid: i64,
    ) -> Result<&'static str, String> {
        if let Some(name) = step["as"].as_str().filter(|name| !name.is_empty()) {
            let name = name.to_string();
            self.top_mut().map["locals"][crate::contests::ledger(&name)] = json!({"id": good});
            for (part, value) in [("", count), (".paid", paid)] {
                self.bind(
                    &format!("{name}{part}"),
                    json!(value),
                    "number",
                    "procedure",
                    "temporary",
                    "public",
                );
            }
        }
        self.mem_set(key, "phase", json!("done"));
        self.line_top("market", &format!("{count} {good}"));
        Ok("next")
    }

    fn untraded(&mut self, step: &Value, key: &str) -> Result<&'static str, String> {
        if step["none"] == "skip" || step["may"] == true {
            return self.traded(step, key, markets::NOTHING, 0, 0);
        }
        if self.has_answered() {
            return self.call_off();
        }
        Err(nothing_here(step).into())
    }
}

fn count_of(given: &Value) -> i64 {
    let text = given.as_str().and_then(|text| text.parse().ok());
    text.or(given.as_i64()).unwrap_or(0)
}

/// Why nothing can be traded at all.
pub(crate) fn nothing_here(step: &Value) -> &'static str {
    match step["do"] == "sell" {
        true => "You have nothing to sell here",
        false => "There is nothing here you can buy",
    }
}
