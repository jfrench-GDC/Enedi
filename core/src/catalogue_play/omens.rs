//! What losing hit points or Sanity may do to a character with a pool of dice,
//! and the cards that lasting harm leaves on a sheet.

use serde_json::{json, Value};

use super::fight::within;
use super::pool::face;
use super::rolls::{add_word, whole_or};
use super::table::{new_id, refuse, tagged, Play, Table};
use super::value::*;

impl Table {
    pub(super) fn reset_reactions(&mut self, who: &str) {
        let data = self.data_mut(who);
        data["reactions_used"] = json!(0);
        drop_key(data, "reaction_last");
    }

    /// Points to change a die's face with.
    pub(super) fn award_faces(&mut self, who: &str, points: i64, reason: &str) {
        let total = whole(&self.data(who)["face_points"]) + points;
        self.data_mut(who)["face_points"] = json!(total);
        let told = json!({"actor": who, "amount": points, "total": total, "reason": reason});
        self.event("face_points_earned", told.clone());
        self.results.push(tagged("face_points", told));
    }

    /// Body or Sanity at nothing ends a player. Healing does not bring them back.
    fn dies(&mut self, who: &str, cause: &str) {
        if has(&ids(&self.data(who)["conditions"]), "dead") {
            return;
        }
        add_word(self.data_mut(who), "conditions", "down");
        add_word(self.data_mut(who), "conditions", "dead");
        if self.campaign["status"] == "active" {
            self.campaign["status"] = json!("lost");
        }
        let line = if cause == "hp" {
            "The last of your strength goes. You die."
        } else {
            "Your mind gives out. You die."
        };
        let told = json!({"kind": "death", "actor": who, "cause": cause, "line": line});
        self.event("death", told.clone());
        self.results.push(told);
    }

    /// A player with a pool of dice has lost hit points or Sanity.
    pub(super) fn harmed(&mut self, who: &str, stat: &str, left: i64) -> Play<()> {
        if !self.pooled() || self.campaign["entities"][who]["kind"] != "pc" {
            return Ok(());
        }
        let table = if stat == "hp" {
            "omen-physical"
        } else {
            "omen-sanity"
        };
        self.read_omen(who, table)?;
        if left <= 0 {
            self.dies(who, stat);
        }
        Ok(())
    }

    fn omen_table(&self, id: &str) -> Vec<Value> {
        fields(&self.profile["book"])
            .values()
            .flat_map(rows)
            .find(|entry| entry["id"] == id)
            .map(|entry| rows(&entry["rows"]).to_vec())
            .unwrap_or_default()
    }

    fn read_omen(&mut self, who: &str, table: &str) -> Play<()> {
        let found = self.omen_table(table);
        if found.is_empty() {
            return Ok(());
        }
        let mut natural = self.roll("1d20", who, table)?.dice[0];
        if self.keeps_lowest(who) {
            natural = natural.min(self.roll("1d20", who, table)?.dice[0]);
        }
        let Some(row) = found.iter().find(|row| within(&row["band"], natural)) else {
            return Ok(());
        };
        let does = raw_text(&row["does"]);
        let held = rows(&self.data(who)["ailments"])
            .iter()
            .any(|card| raw_text(&card["does"]) == does);
        // One of these at a time is enough.
        if held && matches!(does.as_str(), "d20-lowest" | "disable-hand") {
            return Ok(());
        }
        let detail = self.apply_omen(who, row, &does);
        let line = either(raw_text(&row["line"]), raw_text(&row["effect"]));
        let line = format!("{} {detail}", line.trim());
        let label = raw_text(&self.profile["rules"]["die_kinds"]["omen"]["label"]);
        let told = json!({
            "kind": "omen", "actor": who, "table": table, "d20": natural, "die": "red",
            "die_label": either(label, "Red Die"), "dice": [natural],
            "name": raw_text(&row["name"]), "does": does, "effect": raw_text(&row["effect"]),
            "line": line.trim(), "tier": raw_text(&row["tier"]),
        });
        self.event("omen", told.clone());
        self.results.push(told);
        Ok(())
    }

    /// Carry out one row. Returns what the table should be told of it.
    fn apply_omen(&mut self, who: &str, row: &Value, does: &str) -> String {
        if matches!(does, "" | "none") {
            return String::new();
        }
        if does == "spawn-enemy" {
            // The enemy is the omen, so no card stays to be spent away.
            return self.spawn_foe(who);
        }
        let mut card = json!({
            "id": new_id("omen"), "name": either(raw_text(&row["name"]), "Omen"), "does": does,
            "effect": raw_text(&row["effect"]), "cure": raw_text(&row["cure"]),
            "cost": fields(&row["cost"]), "to": raw_text(&row["to"]),
        });
        let tier = raw_text(&row["tier"]);
        if !tier.is_empty() {
            card["tier"] = json!(tier);
        }
        let mut detail = "";
        if does == "disable-hand" {
            if let Some(item) = self.hands(who).first() {
                card["item"] = json!(item);
                detail = "That hand cannot be used.";
            } else {
                card["slots"] = json!(1);
                detail = "One arm will not hold anything.";
            }
        } else if let Some(names) = does.strip_prefix("damage-face:") {
            let Some(undo) = self.crack_face(who, names) else {
                return "Nothing more in him will give.".into();
            };
            card["undo"] = undo;
        } else if does == "curse-blank" {
            let Some(undo) = self.curse_blank(who) else {
                return "The mark finds no purchase.".into();
            };
            card["undo"] = undo;
        }
        let mut held = rows(&self.data(who)["ailments"]).to_vec();
        held.push(card);
        self.data_mut(who)["ailments"] = json!(held);
        detail.into()
    }

    /// The first face that shows one of these goes blank.
    fn crack_face(&mut self, who: &str, names: &str) -> Option<Value> {
        let names: Vec<&str> = names.split(',').map(str::trim).collect();
        let shows = |raw: &Value| {
            fields(&face(raw))
                .keys()
                .any(|name| names.contains(&name.as_str()))
        };
        let (die, at) = rows(&self.data(who)["dice"])
            .iter()
            .enumerate()
            .find_map(|(die, row)| Some((die, rows(&row["faces"]).iter().position(shows)?)))?;
        let die = &mut self.data_mut(who)["dice"][die];
        let was = std::mem::replace(&mut die["faces"][at], json!({}));
        let undo = json!({"die": die["id"], "index": at, "face": was});
        self.count_faces(who);
        Some(undo)
    }

    /// The first clean blank face hurts from now on.
    fn curse_blank(&mut self, who: &str) -> Option<Value> {
        let data = self.data(who);
        let mut hurt = rows(&data["hurt_faces"]).to_vec();
        let taken = |die: &str, at: usize| {
            hurt.iter()
                .any(|row| raw_text(&row["die"]) == die && row["index"] == at)
        };
        let undo = rows(&data["dice"]).iter().find_map(|die| {
            let id = raw_text(&die["id"]);
            let at = rows(&die["faces"])
                .iter()
                .enumerate()
                .position(|(at, raw)| !taken(&id, at) && !truthy(&face(raw)))?;
            Some(json!({"die": id, "index": at}))
        })?;
        hurt.push(undo.clone());
        self.data_mut(who)["hurt_faces"] = json!(hurt);
        Some(undo)
    }

    fn spawn_foe(&mut self, who: &str) -> String {
        let here = self.here();
        let quiet = self.foes_here().is_empty();
        let Some(first) = self.of_kind("enemy").next().cloned() else {
            return "The fog stirs, and nothing steps out.".into();
        };
        let (id, name) = (raw_text(&first["id"]), raw_text(&first["name"]));
        let data = &first["data"];
        let most = whole_or(&data["max_hp"], whole_or(&data["hp"], 1));
        if quiet {
            let mut held = ids(&data["conditions"]);
            held.retain(|word| word != "down");
            let data = self.data_mut(&id);
            data["location"] = json!(here);
            data["hp"] = json!(most);
            data["conditions"] = json!(held);
        } else {
            let mut own = json!({
                "hp": most, "max_hp": most, "ac": data.get("ac").unwrap_or(&json!(10)),
                "to_hit": data.get("to_hit").unwrap_or(&json!(0)), "damage": data["damage"],
                "resist": fields(&data["resist"]), "location": here,
                "encounter": data["encounter"],
            });
            for key in ["template", "journal", "tier", "art"] {
                if truthy(&data[key]) {
                    own[key] = data[key].clone();
                }
            }
            let id = new_id(&id);
            self.campaign["entities"][id.as_str()] =
                json!({"id": id, "kind": "enemy", "name": name, "data": own});
        }
        self.raise_threat(who);
        self.see_foes(who);
        if quiet {
            format!("{name} is here, in the fog.")
        } else {
            format!("Another {name} steps out of the fog.")
        }
    }

    /// Pay what an omen asks, and take it out of play.
    pub(super) fn cure(&mut self, who: &str, id: &str) -> Play<Value> {
        let held = rows(&self.data(who)["ailments"]).to_vec();
        let Some(card) = held.iter().find(|card| card["id"] == id).cloned() else {
            return refuse("that omen is not in play");
        };
        let mut cost: Vec<(String, i64)> = Vec::new();
        for (name, amount) in fields(&card["cost"]) {
            let name = self.attribute(&name);
            match cost.iter_mut().find(|(known, _)| *known == name) {
                Some((_, so_far)) => *so_far += whole(&amount),
                None => cost.push((name, whole(&amount))),
            }
        }
        cost.retain(|(name, amount)| !name.is_empty() && *amount > 0);
        if cost.is_empty() {
            return refuse("nothing you can spend will clear that");
        }
        let mut pool = json!(fields(&self.data(who)["pool"]));
        let short: Vec<String> = cost
            .iter()
            .filter(|(name, need)| whole(&pool[name]) < *need)
            .map(|(name, _)| name.clone())
            .collect();
        let name = raw_text(&card["name"]);
        if !short.is_empty() {
            return Self::cannot_afford(who, &either(name, "omen"), "cure", &short);
        }
        for (name, amount) in &cost {
            let left = whole(&pool[name]) - amount;
            if left > 0 {
                pool[name] = json!(left);
            } else {
                drop_key(&mut pool, name);
            }
        }
        self.data_mut(who)["pool"] = pool;
        self.undo_omen(who, &card);
        let rest: Vec<Value> = held.into_iter().filter(|card| card["id"] != id).collect();
        self.data_mut(who)["ailments"] = json!(rest);
        let told = json!({
            "actor": who, "id": id, "name": name, "cost": super::pool::cost_shown(&cost),
        });
        self.event("cure", tagged("cure", told.clone()));
        let out = tagged("cure", told);
        self.results.push(out.clone());
        self.settle();
        Ok(out)
    }

    fn undo_omen(&mut self, who: &str, card: &Value) {
        let undo = &card["undo"];
        let (die, at) = (raw_text(&undo["die"]), undo["index"].as_u64());
        let Some(at) = at else { return };
        if raw_text(&card["does"]) == "curse-blank" {
            let mut hurt = rows(&self.data(who)["hurt_faces"]).to_vec();
            hurt.retain(|row| !(raw_text(&row["die"]) == die && row["index"] == at));
            self.data_mut(who)["hurt_faces"] = json!(hurt);
            return;
        }
        for row in self.data_mut(who)["dice"]
            .as_array_mut()
            .into_iter()
            .flatten()
        {
            if raw_text(&row["id"]) == die && rows(&row["faces"]).len() as u64 > at {
                row["faces"][at as usize] = json!(fields(&undo["face"]));
            }
        }
        self.count_faces(who);
    }

    // -- what holds a foe back -----------------------------------------------------------

    /// Why a foe cannot swing this round. A confused one may shake it off first.
    pub(super) fn held_back(&mut self, foe: &str) -> Play<Option<String>> {
        for card in rows(&self.data(foe)["statuses"]).to_vec() {
            let kind = raw_text(&card["kind"]).to_lowercase();
            if kind == "confused" {
                // A keener mind clears sooner.
                let need = (7 - whole_or(&self.data(foe)["mind"], 3).max(1)).max(2);
                let purpose = format!("{} shakes confusion", self.name(foe));
                let face = self.roll("1d6", foe, &purpose)?.total;
                if face < need {
                    return Ok(Some("Confused".into()));
                }
                let mut held = rows(&self.data(foe)["statuses"]).to_vec();
                held.retain(|other| other["id"] != card["id"]);
                self.data_mut(foe)["statuses"] = json!(held);
                self.event(
                    "status",
                    json!({"entity": foe, "remove": "Confused", "reason": "recovered",
                           "roll": face, "need": need}),
                );
            } else if truthy(&card["blocks_attack"]) || kind == "knocked_down" {
                if card.get("rounds").is_some_and(|left| whole(left) <= 0) {
                    continue;
                }
                return Ok(Some(either(
                    raw_text(&card["name"]),
                    either(kind, "status"),
                )));
            }
        }
        Ok(None)
    }

    /// A round passes for whatever holds a foe.
    pub(super) fn tick_statuses(&mut self, foe: &str) {
        let mut kept = Vec::new();
        for mut card in rows(&self.data(foe)["statuses"]).to_vec() {
            if card.get("rounds").is_some() {
                let left = whole(&card["rounds"]) - 1;
                if left <= 0 {
                    let name = either(raw_text(&card["name"]), raw_text(&card["kind"]));
                    self.event(
                        "status",
                        json!({"entity": foe, "remove": name, "reason": "expired"}),
                    );
                    continue;
                }
                card["rounds"] = json!(left);
            }
            kept.push(card);
        }
        self.data_mut(foe)["statuses"] = json!(kept);
    }
}
