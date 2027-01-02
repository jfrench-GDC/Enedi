//! Putting a power together from its parts, and using or keeping it.
use std::collections::BTreeMap;

use super::*;
use crate::bonds::{Bond, With};
use crate::crafts::{self, Craft};
use crate::journeys::state;
use crate::journeys::Journeys;

const NEW: &str = "new";
const YES: &str = "yes";
const NO: &str = "no";

impl Runner {
    /// The options picked so far, by their parts.
    fn picks(&self, row: &Craft) -> BTreeMap<String, String> {
        let parts = row.parts.iter();
        parts
            .map(|part| (part.id.clone(), self.heard(&format!("part-{}", part.id))))
            .filter(|(_, pick)| !pick.is_empty())
            .collect()
    }

    pub(super) fn op_craft(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let row = crafts::craft(book, id).ok_or("That is gone")?;
        let actor = json_str(&self.top().map["actor"]);
        let wait = |done: bool| Ok(if done { "next" } else { "wait" });
        match step["part"].as_str().unwrap_or("") {
            "start" => {
                let kept = crafts::designs(&self.journey, &actor).into_iter();
                let kept: Vec<_> = kept
                    .filter(|one| one.craft == id)
                    .filter(|one| crafts::whole(book, self, &actor, row, &one.picks))
                    .collect();
                let mut options = vec![(NEW.to_string(), "Something new".to_string())];
                options.extend(
                    kept.iter()
                        .map(|one| (one.id.to_string(), one.name.clone())),
                );
                if !self.choose_one("design", &row.deed.label, &options)? {
                    return Ok("wait");
                }
                let design = self.heard("design");
                if let Some(one) = kept.iter().find(|one| one.id.to_string() == design) {
                    for (part, pick) in &one.picks {
                        self.note(&format!("part-{part}"), json!(pick), "text");
                    }
                }
                Ok("next")
            }
            "pick" => {
                let at = step["at"].as_str().unwrap_or("");
                let part = row.parts.iter().find(|part| part.id == at);
                let part = part.ok_or("That part is gone")?;
                let picks = self.picks(row);
                if picks.contains_key(at) {
                    return Ok("next");
                }
                let open = crafts::open(book, self, &actor, row, part, &picks).into_iter();
                let options: Vec<(String, String)> = open
                    .map(|one| (one.id.clone(), one.label.clone()))
                    .collect();
                if options.is_empty() {
                    return self.leave_off("Nothing you have goes with that");
                }
                wait(self.choose_one(&format!("part-{at}"), &part.label, &options)?)
            }
            "whom" => {
                let asks = format!("{}: on whom?", row.deed.label);
                wait(self.aim_at(book, &actor, row.onto, &asks)?)
            }
            "approve" => {
                let picks = self.picks(row);
                let all = crafts::picked(row, &picks);
                if !all.iter().any(|one| one.asks) {
                    return Ok("next");
                }
                let who = crate::body::called(&self.journey, &actor);
                let names: Vec<&str> = all.iter().map(|one| one.label.as_str()).collect();
                let prompt = format!("{who}, {}: {}.", row.deed.label, names.join(", "));
                let options = [(YES, "Allow it"), (NO, "Not this time")];
                let options = options.map(|(id, label)| (id.to_string(), label.to_string()));
                let gm = Bond {
                    with: With::People,
                    ..Bond::default()
                };
                if self.put_to(&gm, "allowed", &|_| prompt.clone(), &options)? != "next" {
                    return Ok("wait");
                }
                if self.heard("allowed") != YES {
                    self.tell(&format!("That is not allowed: {}", names.join(", ")));
                    return self.leave_off("That was not allowed");
                }
                Ok("next")
            }
            "terms" => self.craft_terms(book, row, &actor),
            "name" => self.op_choice(&json!({"op": "choice", "as": "name", "type": "text",
                "prompt": "What do you call it?", "write": crafts::NAME})),
            "keep" => {
                let (name, picks) = (self.heard("name"), self.picks(row));
                crafts::keep(&mut self.journey, &actor, id, name.trim(), picks);
                Ok("next")
            }
            "work" => {
                let picks = self.picks(row);
                let does = crafts::does(&crafts::picked(row, &picks));
                self.apply_effects(book, &does, &actor, None, 0)?;
                Ok("next")
            }
            other => Err(format!("unknown craft step {other}")),
        }
    }

    /// Say what it comes to. Only after a yes is anything paid.
    fn craft_terms(
        &mut self,
        book: &Rc<Journeys>,
        row: &Craft,
        actor: &str,
    ) -> Result<&'static str, String> {
        let picks = self.picks(row);
        let all = crafts::picked(row, &picks);
        let costs = crafts::costs(row, self, actor, &all);
        let kept = !["", NEW].contains(&self.heard("design").as_str());
        let harder: i64 = all.iter().map(|one| one.harder).sum();
        let harder = if kept { harder - row.easier } else { harder };
        let adds = all.iter().filter(|one| !one.adds.is_empty());
        let adds: i64 = adds
            .map(|one| state::Table::amount(self, &one.adds, actor))
            .sum();
        let can = self.can_pay(book, &costs, actor);
        let names: Vec<&str> = all.iter().map(|one| one.label.as_str()).collect();
        let mut prompt = format!("{}.", names.join(", "));
        let price: Vec<String> = (self.due(book, &costs, actor).iter())
            .map(|cost| {
                let name = crate::journeys::label(&self.doc, "resources", &cost.resource);
                format!("{} {name}", cost.amount)
            })
            .collect();
        if !price.is_empty() {
            let short = if can { "" } else { ", which you do not have" };
            prompt.push_str(&format!(" It costs {}{short}.", price.join(" and ")));
        }
        if let Some(check) = &row.deed.check {
            let help = if adds == 0 {
                String::new()
            } else {
                format!(", with {adds:+}")
            };
            let against = check.against + harder;
            prompt.push_str(&format!(" It has to reach {against}{help}."));
        }
        prompt.push_str(" Do you go through with it?");
        let mut options = vec![(YES.to_string(), "Do it".to_string())];
        if !can {
            options.clear();
        }
        options.push((NO.into(), "Leave it".into()));
        match self.ask(&json!({"prompt": prompt}), &options)?.as_deref() {
            None => return Ok("wait"),
            Some(YES) => {}
            Some(_) => return self.leave_off("You left it"),
        }
        self.pay_costs(book, &costs, actor)?;
        self.note("harder", json!(harder), "number");
        self.note("adds", json!(adds), "number");
        Ok("next")
    }
}
