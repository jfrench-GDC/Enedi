//! Blows, and what they do. An enemy's answer waits on the table until the
//! player takes it.

use serde_json::{json, Value};

use super::rolls::{add_word, whole_or, Shared};
use super::table::{missing, refuse, Play, Table};
use super::value::*;

struct Blow {
    natural: i64,
    to_hit: i64,
    ac: i64,
    hit: bool,
    critical: bool,
    fumble: bool,
    damage: i64,
    formula: Value,
}

impl Blow {
    fn shown(&self) -> Value {
        json!({
            "natural": self.natural, "to_hit": self.to_hit, "total": self.natural + self.to_hit,
            "ac": self.ac, "hit": self.hit, "critical": self.critical, "fumble": self.fumble,
            "damage": self.damage, "damage_formula": self.formula,
        })
    }
}

/// Where a sheet may rate the attribute and the ability behind a blow.
const RATINGS: &[&str] = &[
    "skills",
    "characteristics",
    "actions",
    "attributes",
    "stats",
    "effort",
    "modifiers",
    "pools",
    "ranks",
    "investigative",
    "general",
    "abilities",
];

fn rating(data: &Value, name: &str) -> i64 {
    let key = name.trim().to_lowercase();
    if key.is_empty() {
        return 0;
    }
    let plain = |value: &Value| match value {
        Value::Null => None,
        Value::String(text) => text.trim().parse::<i64>().ok(),
        Value::Number(_) | Value::Bool(_) => Some(whole(value)),
        _ => None,
    };
    for table in RATINGS {
        for (label, value) in data[*table].as_object().into_iter().flatten() {
            if label.trim().to_lowercase() == key {
                if let Some(value) = plain(value) {
                    return value;
                }
            }
        }
    }
    // "Fighting (Brawl)" answers to either half. The best one counts.
    let mut best = None;
    for table in ["skills", "abilities"] {
        for (label, value) in data[table].as_object().into_iter().flatten() {
            let label = label.trim().to_lowercase();
            let Some((head, inside)) = label
                .strip_suffix(')')
                .and_then(|label| label.split_once('('))
            else {
                continue;
            };
            let (head, inside) = (head.trim(), inside.trim());
            if key == head || key == inside || key == format!("{head} {inside}") {
                best = best.max(plain(value));
            }
        }
    }
    best.unwrap_or(0)
}

/// `[1, 5]`, `6` or `1-5`.
pub(super) fn span(value: &Value) -> Option<(i64, i64)> {
    match value {
        Value::Number(_) => Some((whole(value), whole(value))),
        Value::Array(ends) if (1..=2).contains(&ends.len()) => {
            Some((ends[0].as_i64()?, ends[ends.len() - 1].as_i64()?))
        }
        Value::String(text) => {
            let (low, high) = text.split_once(['–', '-']).unwrap_or((text, text));
            Some((low.trim().parse().ok()?, high.trim().parse().ok()?))
        }
        _ => None,
    }
}

pub(super) fn within(range: &Value, face: i64) -> bool {
    span(range).is_some_and(|(low, high)| (low..=high).contains(&face))
}

/// The dice an author may pick an attack with.
pub(super) fn choice_sides(value: &Value) -> Option<i64> {
    let sides = match value {
        Value::Number(_) => whole(value),
        Value::String(text) => {
            let text = text.trim().to_lowercase();
            let text = text.strip_prefix('1').unwrap_or(&text);
            text.strip_prefix('d')?.parse().ok()?
        }
        _ => return None,
    };
    [4, 6, 8, 10, 12, 20, 100].contains(&sides).then_some(sides)
}

/// How a named die looks and is read, with the ruleset's changes.
pub(super) struct Look {
    pub label: String,
    pub sides: i64,
    pub count: i64,
    pub keep: String,
}

impl Table {
    // -- hit points -------------------------------------------------------------------

    /// Take hit points off. Returns what is left.
    pub fn damage(&mut self, wanted: &str, amount: i64, source: &Value) -> Play<i64> {
        let who = self.resolve(wanted)?;
        let old = whole(&self.data(&who)["hp"]);
        if amount <= 0 {
            return Ok(old);
        }
        let hp = (old - amount).max(0);
        self.lose_hp(&who, wanted, hp, amount, source, false)?;
        self.settle();
        Ok(hp)
    }

    /// Put down hit points that a game's own rules have already worked out.
    pub(super) fn hp_written(
        &mut self,
        who: &str,
        wanted: &str,
        hp: i64,
        source: &Value,
    ) -> Play<()> {
        let old = whole(&self.data(who)["hp"]);
        let hp = hp.max(0);
        if hp == old {
            return Ok(());
        }
        self.lose_hp(who, wanted, hp, (old - hp).max(0), source, true)
    }

    fn lose_hp(
        &mut self,
        who: &str,
        wanted: &str,
        hp: i64,
        amount: i64,
        source: &Value,
        pinned: bool,
    ) -> Play<()> {
        let old = whole(&self.data(who)["hp"]);
        self.data_mut(who)["hp"] = json!(hp);
        let foe = self.campaign["entities"][who]["kind"] == "enemy";
        if old > 0 && hp == 0 {
            add_word(self.data_mut(who), "conditions", "down");
            self.settle_threat();
            if foe {
                self.foe_fell(who, pinned)?;
            }
        }
        self.event(
            "damage",
            json!({"target": who, "amount": amount, "from": old, "to": hp, "source": source}),
        );
        self.results.push(json!({
            "kind": "damage", "target": wanted, "amount": amount, "new_hp": hp, "source": source,
        }));
        if hp < old {
            self.stat_fell(who, "hp", hp)?;
            if foe {
                let counts = object_at(self.data_mut(who), "clock_counters");
                let taken = whole(&counts["attacks_taken"]) + 1;
                counts["attacks_taken"] = json!(taken);
                for kind in ["attack", "attack_count"] {
                    let about = json!({"role": "taken", "entity": who, "n": taken});
                    self.clock_event(kind, None, about)?;
                }
            }
            self.harmed(who, "hp", hp)?;
        }
        Ok(())
    }

    fn foe_fell(&mut self, foe: &str, pinned: bool) -> Play<()> {
        let Some(pc) = self.first_pc() else {
            return Ok(());
        };
        let entity = self.campaign["entities"][foe].clone();
        let key = Self::foe_key(&entity);
        let data = &entity["data"];
        self.note_foe(&pc, &key);
        let most = whole_or(&data["max_hp"], whole(&data["hp"]));
        if most > 0 && whole(&self.data(&pc)["enemy_intel"][key.as_str()]["max_hp"]) != most {
            object_at(object_at(self.data_mut(&pc), "enemy_intel"), &key)["max_hp"] = json!(most);
            self.touch(&pc, &format!("enemy:{key}"), true);
        }
        self.fall_opens(&pc, &entity, pinned)?;
        if self.pooled() && Self::last_foe(&entity) {
            self.finish_case(&pc);
        }
        Ok(())
    }

    /// Give hit points back, up to the most the sheet allows.
    pub fn heal(&mut self, wanted: &str, amount: i64, source: &Value) -> Play<i64> {
        let who = self.resolve(wanted)?;
        let data = self.data(&who);
        let hp = whole(&data["hp"]);
        if amount <= 0 || has(&ids(&data["conditions"]), "dead") {
            return Ok(hp);
        }
        let most = data
            .get("max_hp")
            .map_or(if hp == 0 { amount } else { hp }, whole);
        let new = most.min(hp + amount);
        self.data_mut(&who)["hp"] = json!(new);
        self.event(
            "heal",
            json!({"target": who, "amount": amount, "to": new, "source": source}),
        );
        self.results
            .push(json!({"kind": "heal", "target": wanted, "amount": amount, "new_hp": new}));
        self.settle();
        Ok(new)
    }

    // -- a blow --------------------------------------------------------------------------

    pub fn no_blow_waiting(&self, actor: &str, who: &str) -> Play<()> {
        if !truthy(&self.data(who)["pending_attack"]) {
            return Ok(());
        }
        refuse(if actor == "pc" {
            "You have an incoming attack to resolve first".into()
        } else {
            format!("{} has an incoming attack to resolve first", quoted(actor))
        })
    }

    pub fn attack(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        let who = self.resolve(&actor)?;
        self.require_alive(&who)?;
        self.no_blow_waiting(&actor, &who)?;
        let foe = self.resolve(&raw_text(&spec["target"]))?;
        let target = &self.campaign["entities"][foe.as_str()];
        let hostile =
            target["kind"] == "enemy" && self.campaign["entities"][who.as_str()]["kind"] == "pc";
        if hostile && !self.shares_place(&who, &foe) {
            return refuse(format!("{} is not here", self.name(&foe)));
        }
        if !Self::alive(target) {
            return refuse(format!("{} is already down", quoted(&self.name(&foe))));
        }
        if !self.check_spec().is_object() {
            return missing("a save from before checks were pinned");
        }
        if self.campaign["entities"][foe.as_str()]["kind"] == "pc" && self.book_plays("attack") {
            // The game's own attack is played seat against seat.
            return self.book_action(&json!({"actor": who, "action": "attack", "target": foe}));
        }
        let at = self.results.len();
        let blow = if self.family() == "storyteller" {
            let blow = self.pool_blow(&who, &foe)?;
            if hostile && Self::alive(&self.campaign["entities"][foe.as_str()]) {
                self.raise_threat(&who);
                if blow.hit {
                    self.pool_blow(&foe, &who)?;
                }
            }
            blow
        } else {
            self.sheet_blow(&who, &foe, spec, hostile)?
        };
        let last = self.results.len().max(at + 1) - 1;
        let line = self.next_round(&who)?;
        if !line.is_empty() {
            // The pool family's round ends after its answer, so its line goes on the last row.
            let row = if self.family() == "storyteller" {
                self.results.len() - 1
            } else {
                last
            };
            self.results[row]["clock"] = json!(line);
        }
        self.settle();
        Ok(json!({"kind": "attack", "result": blow.shown()}))
    }

    pub(super) fn shares_place(&self, who: &str, other: &str) -> bool {
        let here = either(raw_text(&self.data(who)["location"]), self.here());
        !here.is_empty() && here == raw_text(&self.data(other)["location"])
    }

    fn sheet_blow(&mut self, who: &str, foe: &str, spec: &Value, hostile: bool) -> Play<Blow> {
        let name = self.name(foe);
        let inputs = json!({"target": foe, "purpose": spec["purpose"]});
        let report = if self.pins_action("attack") {
            self.pinned_action("attack", who, inputs, Some(foe))?
        } else {
            self.shared_program(Shared::SheetAttack, who, inputs, Some(foe))?
        };
        let detail = &report["detail"];
        let natural = whole(&report["natural"]);
        let to_hit = whole(detail.get("to_hit").unwrap_or(&report["modifier"]));
        let ac = whole(detail.get("ac").unwrap_or(&report["difficulty"]));
        let (hit, critical) = (truthy(&detail["hit"]), truthy(&detail["critical"]));
        let formula = if truthy(&spec["damage"]) {
            spec["damage"].clone()
        } else {
            self.data(who)["damage"].clone()
        };
        let sign = if to_hit == 0 {
            String::new()
        } else {
            format!("{to_hit:+}")
        };
        self.log_roll(json!({
            "id": super::table::new_id("r"), "actor": who, "formula": format!("1d20{sign}"),
            "total": report["total"],
            "dice": if truthy(&report["dice"]) { report["dice"].clone() } else { json!([natural]) },
            "modifier": to_hit,
            "purpose": either(raw_text(&spec["purpose"]), format!("attack {name}")),
            "outcome": if hit { "hit" } else { "miss" },
        }));
        let mut damage = 0;
        if hit && truthy(&formula) {
            let purpose = format!("damage for {who}->{name}");
            damage = self.roll(&raw_text(&formula), who, &purpose)?.total;
            if critical {
                damage *= whole_or(&detail["crit_multiplier"], 2);
            }
        }
        if damage != 0 {
            self.damage(foe, damage, &json!(format!("{who}'s attack")))?;
        }
        if hostile && Self::alive(&self.campaign["entities"][foe]) {
            self.raise_threat(who);
            // Where a pool is rolled each round, foes answer when it is next rolled.
            if hit && !self.pooled() {
                self.stage_blow(who, foe)?;
            }
        }
        let blow = Blow {
            natural,
            to_hit,
            ac,
            hit,
            critical,
            fumble: truthy(&detail["fumble"]),
            damage,
            formula,
        };
        self.results.push(
            json!({"kind": "attack", "attacker": who, "target": foe, "result": blow.shown()}),
        );
        Ok(blow)
    }

    // -- a blow with a pool of dice ---------------------------------------------------------

    fn pool_blow(&mut self, who: &str, foe: &str) -> Play<Blow> {
        let rules = self.profile["rules"].clone();
        let named = |key: &str, usual: &str| either(raw_text(&rules[key]), usual);
        let data = self.data(who);
        let size = match &data["pool"] {
            Value::Number(_) => whole(&data["pool"]).max(0),
            Value::String(text) if text.trim().parse::<u32>().is_ok() => whole(&data["pool"]),
            _ => {
                let rated = rating(data, &named("attack_attribute", "Strength")).max(0)
                    + rating(data, &named("attack_ability", "Brawl")).max(0);
                if rated > 0 {
                    rated
                } else {
                    // "3d10" is three dice.
                    match raw_text(&data["damage"]).split_once('d') {
                        Some((count, rest)) if !rest.trim().is_empty() => {
                            count.trim().parse().unwrap_or(0)
                        }
                        _ => 0,
                    }
                }
            }
        };
        let other = self.data(foe);
        let soak = if other["soak"].is_i64() {
            whole(&other["soak"]).max(0)
        } else {
            rating(other, &named("soak", "Stamina")).max(0)
        };
        let faces = self.pool_faces(who, size, false)?;
        let soaked = if soak > 0 {
            self.pool_faces(foe, soak, true)?
        } else {
            Vec::new()
        };
        let again = Some(whole(&rules["again"]))
            .filter(|again| *again != 0)
            .map(|again| again.clamp(2, 10));
        let ones = rules.get("ones_cancel").map_or(again.is_none(), truthy);
        let botch = rules.get("botch").map_or(ones && again.is_none(), truthy);
        let read = |faces: &[i64], marginal: i64| {
            crate::catalogues::storyteller_roll(
                faces,
                whole_or(&rules["difficulty"], 6),
                again,
                Some(ones),
                Some(botch),
                marginal,
                whole_or(&rules["complete_at"], 3),
                whole_or(&rules["exceptional_at"], 5),
                0,
            )
            .0
        };
        let (struck, held) = (
            read(&faces, whole_or(&rules["marginal_at"], 1)),
            read(&soaked, 1),
        );
        let damage = (struck.total - held.total).max(0);
        if damage > 0 {
            let source = json!(format!("{}'s attack", self.name(who)));
            let data = self.data_mut(foe);
            data["health_marked"] = json!(whole(&data["health_marked"]) + damage);
            self.damage(foe, damage, &source)?;
        }
        let blow = Blow {
            natural: struck.total,
            to_hit: 0,
            ac: held.total,
            hit: damage > 0,
            critical: struck.level == "exceptional",
            fumble: struck.level == "botch",
            damage,
            formula: json!("d10 pool"),
        };
        self.results.push(json!({
            "kind": "attack", "attacker": who, "target": foe, "result": blow.shown(),
            "storyteller": {
                "dice": faces, "successes": struck.total, "soak": held.total,
                "soak_dice": soaked, "level": struck.level,
            },
        }));
        Ok(blow)
    }

    fn pool_faces(&mut self, who: &str, size: i64, soak: bool) -> Play<Vec<i64>> {
        let report =
            self.shared_program(Shared::Pool, who, json!({"pool": size, "soak": soak}), None)?;
        Ok(rows(&report["dice"]).iter().map(whole).collect())
    }

    // -- the answer ---------------------------------------------------------------------------

    pub(super) fn die_look(&self, boss: bool) -> Look {
        let own = &self.profile["rules"]["die_kinds"][if boss { "boss" } else { "enemy" }];
        let usual = if boss { "Boss Die" } else { "Enemy Die" };
        Look {
            label: either(own.get("label").map(raw_text).unwrap_or_default(), usual),
            sides: whole_or(&own["sides"], 20).max(2),
            count: if boss {
                2
            } else {
                whole_or(&own["count"], 1).max(1)
            },
            keep: if boss {
                "highest".into()
            } else {
                either(raw_text(&own["keep"]), "all").to_lowercase()
            },
        }
    }

    /// A foe swings back. The die is rolled now, where the table can see it. The
    /// damage waits until the blow is taken.
    fn stage_blow(&mut self, who: &str, foe: &str) -> Play<Option<Value>> {
        let enemy = &self.campaign["entities"][foe];
        if truthy(&self.data(who)["pending_attack"])
            || enemy["kind"] != "enemy"
            || !Self::alive(enemy)
            || !Self::alive(&self.campaign["entities"][who])
            || !self.shares_place(who, foe)
        {
            return Ok(None);
        }
        if self.pooled() {
            return self.stage_on_pin(who, foe).map(Some);
        }
        let name = self.name(foe);
        let data = self.data(foe).clone();
        let to_hit = whole(&data["to_hit"]);
        let tier = text(&data["tier"]).to_lowercase();
        let boss = tier == "boss";
        let look = self.die_look(boss);
        let purpose = format!("{name} attacks {}", self.name(who));
        let rolled = self.roll(&format!("{}d{}", look.count, look.sides), foe, &purpose)?;
        let faces = rolled.dice;
        let natural = match look.keep.as_str() {
            "lowest" => faces.iter().min(),
            "highest" => faces.iter().max(),
            _ if look.count > 1 => faces.iter().max(),
            _ => faces.first(),
        };
        let natural = natural.copied().unwrap_or(0);
        let ac = whole_or(&self.data(who)["ac"], 10);
        let total: i64 = faces.iter().sum();
        let mut damage = data["damage"].clone();
        let (mut called, mut line, mut extra) = (String::new(), String::new(), json!({}));
        if boss {
            let row = rows(&data["attack_table"])
                .iter()
                .find(|row| within(&row["band"], total));
            if let Some(row) = row {
                if !row["damage"].is_null() {
                    damage = row["damage"].clone();
                }
                (called, line) = (text(&row["name"]), text(&row["line"]));
                if !row["sanity"].is_null() {
                    extra["sanity"] = json!(whole(&row["sanity"]));
                }
            }
        }
        let mut attack_id = Value::Null;
        let mut pick = Value::Null;
        if let Some((attack, how)) = self.choose_attack(foe, &data)? {
            let id = raw_text(&attack["id"]);
            if truthy(&attack["damage"]) {
                damage = attack["damage"].clone();
            }
            called = text(&json!(either(raw_text(&attack["name"]), id.clone())));
            line = text(&attack["line"]);
            extra = json!({});
            if !attack["sanity"].is_null() {
                extra["sanity"] = json!(whole(&attack["sanity"]));
            }
            attack_id = said(id);
            pick = how;
        }
        let lands = self.blow_lands(foe, natural, to_hit, ac)?;
        let pending = json!({
            "id": super::table::new_id("atk"), "attacker": foe, "attacker_name": name,
            "target": who, "d20": natural, "dice": faces, "tier": said(tier),
            "die": die_word(boss), "die_label": look.label,
            "to_hit": to_hit, "total": natural + to_hit,
            "table_total": if boss { json!(total) } else { Value::Null },
            "ac": ac, "defence": 0, "effective_ac": ac, "would_hit": lands, "used": [],
            "damage": damage, "attack_id": attack_id, "attack_name": said(called),
            "attack_line": said(line),
            "attack_extra": if truthy(&extra) { extra } else { Value::Null },
            "attack_choice": pick, "reactions": rows(&self.data(who)["reactions"]),
        });
        self.log_outcome(rolled.at, "pending");
        self.keep_blow(who, foe, &pending);
        self.settle();
        Ok(Some(pending))
    }

    /// Put a staged blow on the table.
    pub(super) fn keep_blow(&mut self, who: &str, foe: &str, pending: &Value) {
        self.raise_threat(who);
        self.data_mut(who)["pending_attack"] = pending.clone();
        if self.campaign["entities"][who]["kind"] == "pc" {
            self.note_foe_attack(who, foe);
        }
        let mut payload = json!({"actor": who});
        for (key, value) in fields(pending) {
            payload[key] = value;
        }
        self.event("attack_pending", payload);
    }

    /// Which of its attacks a foe uses, and how that was picked.
    fn choose_attack(&mut self, foe: &str, data: &Value) -> Play<Option<(Value, Value)>> {
        let attacks = rows(&data["attacks"]);
        let rule = &data["attack_choice"];
        let Some(sides) = choice_sides(&rule["die"]).filter(|_| !attacks.is_empty()) else {
            return Ok(match attacks {
                [only] if only.is_object() => Some((only.clone(), Value::Null)),
                _ => None,
            });
        };
        let purpose = format!("{} chooses an attack", self.name(foe));
        let rolled = self.roll(&format!("1d{sides}"), foe, &purpose)?;
        let face = rolled.dice.first().copied().unwrap_or(rolled.total);
        let found = rows(&rule["table"])
            .iter()
            .enumerate()
            .filter(|(_, row)| within(&row["range"], face))
            .find_map(|(at, row)| {
                let id = raw_text(&row["attack"]);
                attacks
                    .iter()
                    .find(|attack| attack.is_object() && raw_text(&attack["id"]) == id)
                    .map(|attack| (at, row, attack))
            });
        let Some((at, row, attack)) = found else {
            self.log_outcome(rolled.at, "no attack");
            return Ok(None);
        };
        let id = raw_text(&attack["id"]);
        let name = either(raw_text(&attack["name"]), id.clone());
        self.log_outcome(rolled.at, &name);
        let (low, high) = span(&row["range"]).unwrap_or((face, face));
        Ok(Some((
            attack.clone(),
            json!({
                "die": format!("d{sides}"), "sides": sides, "face": face, "dice": [face],
                "row": at, "range": [low, high], "attack_id": id, "attack_name": name,
                "damage": attack["damage"], "roll_id": rolled.id,
            }),
        )))
    }

    /// The player has now seen what this foe hits with.
    fn note_foe_attack(&mut self, who: &str, foe: &str) {
        let entity = &self.campaign["entities"][foe];
        let key = Self::foe_key(entity);
        let damage = text(&entity["data"]["damage"]);
        if key.is_empty() {
            return;
        }
        self.note_foe(who, &key);
        let known = &self.data(who)["enemy_intel"][key.as_str()]["attacks"];
        if damage.is_empty() || has(&ids(known), &damage) {
            return;
        }
        let intel = object_at(object_at(self.data_mut(who), "enemy_intel"), &key);
        add_word(intel, "attacks", &damage);
        self.touch(who, &format!("enemy:{key}"), true);
    }

    fn blow_waiting(&self, actor: &str, who: &str) -> Play<Value> {
        let pending = &self.data(who)["pending_attack"];
        if truthy(pending) {
            return Ok(pending.clone());
        }
        refuse(if actor == "pc" {
            "You have no incoming attack".into()
        } else {
            format!("{} has no incoming attack", quoted(actor))
        })
    }

    /// A defence paid for with rolled dice. Only a game with a pool of them has any.
    pub fn react(&mut self, actor: &str, reaction: &str, command: &Value) -> Play<Value> {
        self.require_quiet(actor, "react")?;
        let who = self.resolve(actor)?;
        let blow = self.blow_waiting(actor, &who)?;
        if self.pooled() {
            return self.react_on_pin(actor, &who, reaction, command);
        }
        if !rows(&blow["reactions"])
            .iter()
            .any(|row| row["id"] == reaction)
        {
            return refuse(format!("no reaction {}", quoted(reaction)));
        }
        missing("a reaction to a blow")
    }

    /// Take the blow that is waiting. The damage is rolled only now.
    pub fn resolve_blow(&mut self, actor: &str, command: &Value) -> Play<Value> {
        self.require_quiet(actor, "resolve_pending")?;
        let who = self.resolve(actor)?;
        let pending = self.blow_waiting(actor, &who)?;
        if self.pooled() {
            return self.land_on_pin(&who, command);
        }
        let rules = &self.profile["rules"];
        let (crit, multiplier) = (
            whole(rules.get("crit_natural").unwrap_or(&json!(20))),
            whole(rules.get("crit_multiplier").unwrap_or(&json!(2))),
        );
        let (natural, to_hit) = (whole(&pending["d20"]), whole(&pending["to_hit"]));
        let ac = [&pending["effective_ac"], &pending["ac"]]
            .into_iter()
            .find(|ac| !ac.is_null())
            .map_or(10, whole);
        let hit = truthy(&pending["hit_lands"]) || self.blow_lands(&who, natural, to_hit, ac)?;
        let attacker = raw_text(&pending["attacker_name"]);
        let (mut damage, mut dice) = (0, Vec::new());
        if hit {
            if truthy(&pending["damage"]) {
                let purpose = format!("damage: {attacker} -> {}", self.name(&who));
                let formula = raw_text(&pending["damage"]);
                let rolled = self.roll(&formula, &raw_text(&pending["attacker"]), &purpose)?;
                damage = rolled.total * if natural == crit { multiplier } else { 1 };
                dice = rolled.dice;
            }
            let called = raw_text(&pending["attack_name"]);
            if damage != 0 {
                let source = either(called.clone(), format!("{attacker}'s attack"));
                self.damage(&who, damage, &json!(source))?;
            }
            let shock = whole(&pending["attack_extra"]["sanity"]);
            if shock != 0 {
                self.change_sanity(&who, shock, &either(called, "boss attack"))?;
            }
        }
        let mut result = pending;
        result["hit"] = json!(hit);
        result["damage"] = json!(damage);
        result["damage_dice"] = json!(dice);
        result["resolved"] = json!(true);
        self.blow_taken(&who, result)
    }

    /// The waiting blow is over. The next foe in line swings.
    pub(super) fn blow_taken(&mut self, who: &str, result: Value) -> Play<Value> {
        drop_key(self.data_mut(who), "pending_attack");
        let mut told = json!({"actor": who});
        for (key, value) in fields(&result) {
            told[key] = value;
        }
        self.event("enemy_attack", told);
        let mut out = super::table::tagged("enemy_attack", result);
        self.results.push(out.clone());
        if let Some(next) = self.next_blow(who)? {
            out["next_pending"] = next;
        }
        self.settle();
        Ok(out)
    }

    /// The next foe in line swings.
    pub(super) fn next_blow(&mut self, who: &str) -> Play<Option<Value>> {
        let mut queue = ids(&self.data(who)["pending_attack_queue"]);
        queue.retain(|id| !id.is_empty());
        if self.pooled() && !Self::alive(&self.campaign["entities"][who]) {
            // No foe swings at someone who has fallen.
            queue.clear();
        }
        while !queue.is_empty() {
            let foe = queue.remove(0);
            self.data_mut(who)["pending_attack_queue"] = json!(queue);
            if let Some(pending) = self.stage_blow(who, &foe)? {
                return Ok(Some(pending));
            }
        }
        drop_key(self.data_mut(who), "pending_attack_queue");
        Ok(None)
    }
}

pub(super) fn die_word(boss: bool) -> &'static str {
    if boss {
        "boss"
    } else {
        "enemy"
    }
}

/// Text, or null when there is none.
pub(super) fn said(text: String) -> Value {
    if text.is_empty() {
        Value::Null
    } else {
        json!(text)
    }
}
