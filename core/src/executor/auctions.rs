//! Holding an auction and counting a vote.
use super::*;
use crate::{auctions, ballots, commitments};

impl Runner {
    pub(super) fn number_or(&mut self, step: &Value, key: &str, or: i64) -> Result<i64, String> {
        match &step[key] {
            Value::Null => Ok(or),
            node => Ok(int_or_zero(&self.eval(node)?)),
        }
    }

    /// The most this seat can bid.
    fn bid_limit(&mut self, step: &Value, seat: &str) -> Result<i64, String> {
        let has = match step["resource"].as_str() {
            Some(resource) => {
                let meta = self.balance(resource);
                let least = as_i64(meta.and_then(|row| row.get("min"))).unwrap_or(0);
                self.amount(resource, seat)?.saturating_sub(least)
            }
            None => i64::MAX,
        };
        let most = self.as_seat(seat, |all| all.number_or(step, "most", i64::MAX))?;
        Ok(has.min(most).max(0))
    }

    /// Ask for bids, settle them, and keep who won for the steps that follow.
    pub(super) fn op_auction(&mut self, step: &Value) -> Result<&'static str, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_phase(&key) == "done" {
            return Ok("next");
        }
        let secret = auctions::style(step) == "sealed";
        let put = |all: &mut Self| {
            let seats = all.asked_seats(&step["ask"])?;
            let mut most = Obj::new();
            for seat in &seats {
                most.insert(seat.clone(), json!(all.bid_limit(step, seat)?));
            }
            if secret {
                let mut open = Obj::new();
                for (seat, most) in most {
                    open.insert(seat, json!({"from": 0, "to": most}));
                }
                let rules = json!({"sealed": {"change": step["change"] == true}});
                return Ok(json!({"participants": seats,
                    "sealed": commitments::opened(&rules, open)}));
            }
            let terms = auctions::Terms {
                from: all.number_or(step, "from", 1)?,
                raise: all.number_or(step, "raise", 1)?,
                reserve: all.number_or(step, "reserve", 1)?,
            };
            let auction = auctions::opened(step, &seats, most, terms);
            Ok(
                json!({"participants": auctions::bidder(&auction).into_iter().collect::<Vec<_>>(),
                "auction": auction}),
            )
        };
        // A secret reserve is worked out before the bids change anything.
        let reserve = self.number_or(step, "reserve", 1)?;
        let Some(rows) = self.joint(step, &key, put)? else {
            return Ok("wait");
        };
        let bids: Vec<(String, i64)> = rows
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                let bid = row["picks"][0]["value"].as_i64().unwrap_or(0);
                (json_str(&row["seat"]), bid)
            })
            .collect();
        if secret {
            self.tell_opened(&rows);
        }
        let sale = auctions::settle(step, &bids, reserve);
        if let Some(resource) = step["resource"].as_str() {
            for (seat, pays) in &sale.pays {
                self.pay_to(resource, seat, -pays)?;
            }
        }
        let name = step["as"].as_str().unwrap_or("").to_string();
        let won = |seat: &String| sale.winner.as_ref() == Some(seat);
        let ledger: Obj = bids
            .iter()
            .map(|(seat, _)| {
                let end = if won(seat) {
                    auctions::WON
                } else {
                    auctions::LOST
                };
                (seat.clone(), json!(end))
            })
            .collect();
        self.keep_answers(&name, Value::Object(ledger));
        let winner: Vec<Value> = sale
            .winner
            .iter()
            .map(
                |seat| json!({"seat": seat, "picks": [{"id": auctions::WON, "value": sale.price}]}),
            )
            .collect();
        self.top_mut().map["locals"][commitments::rows_name(&name)] = json!(winner);
        self.bind_answer(&name, json!(sale.price));
        self.bind_answer(&format!("{name}.sold"), json!(sale.winner.is_some()));
        Ok("next")
    }

    /// Count what several seats answered.
    pub(super) fn op_tally(&mut self, step: &Value) -> Result<&'static str, String> {
        let question = step["asked"].as_str().unwrap_or("").to_string();
        let asked = commitments::asked_by(&self.doc["procedures"], &question).cloned();
        let options: Vec<Value> = asked
            .as_ref()
            .and_then(|asked| asked["options"].as_array().cloned())
            .unwrap_or_default();
        // Counting opens nobody's answer, so what the table keeps stays kept.
        let kept = self.sealed.get(&question).cloned();
        let (rows, _) = self.answers_to(&question)?;
        if let Some(kept) = kept {
            self.sealed.insert(question.clone(), kept);
        }
        let mut cast = vec![];
        let mut seen: Vec<Value> = vec![];
        for row in rows.as_array().into_iter().flatten() {
            let seat = json_str(&row["seat"]);
            let weight = self.as_seat(&seat, |all| all.number_or(step, "weight", 1))?;
            for pick in row["picks"].as_array().into_iter().flatten() {
                cast.push((seat.clone(), pick["id"].clone(), weight));
                seen.push(pick.clone());
            }
        }
        let quorum = self.number_or(step, "at_least", 0)?;
        let listed: Vec<Value> = options
            .iter()
            .filter(|row| row["each"].is_null())
            .map(|row| row["id"].clone())
            .collect();
        let chair = json_str(&self.top().map["actor"]);
        let count = ballots::count(step, &listed, &cast, quorum, &chair);
        let row_of = |id: &Value| {
            let given = seen.iter().find(|row| row["id"] == *id);
            given
                .or_else(|| options.iter().find(|row| row["id"] == *id))
                .cloned()
        };
        let heard: Vec<(String, i64)> = count
            .totals
            .iter()
            .map(|(id, total)| {
                let label = row_of(id).and_then(|row| row["label"].as_str().map(str::to_string));
                (label.unwrap_or_else(|| json_str(id)), *total)
            })
            .collect();
        let procedure = self.top().map.get("id").cloned().unwrap_or(Value::Null);
        self.events.push(ballots::event(procedure, &heard));
        let kind = asked.as_ref().map_or("text", commitments::kind).to_string();
        let value = match count.winner.as_ref().and_then(row_of) {
            Some(row) if !row["value"].is_null() => self.eval_maybe(Some(&row["value"]))?,
            Some(row) => row["id"].clone(),
            None => match kind.as_str() {
                "boolean" => json!(false),
                "number" => json!(0),
                _ => json!(""),
            },
        };
        let name = step["as"].as_str().unwrap_or("").to_string();
        self.bind_answer(&name, value);
        let parts = [
            json!(count.winner.is_some()),
            json!(count.tied),
            json!(count.quorum),
            json!(count.votes),
        ];
        for ((part, _), value) in ballots::PARTS.iter().zip(parts) {
            self.bind_answer(&format!("{name}.{part}"), value);
        }
        Ok("next")
    }
}
