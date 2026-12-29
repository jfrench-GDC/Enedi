//! Playing a card with a pool of dice: what is in hand, what lies within reach,
//! and the one bargain a book may offer.

use serde_json::{json, Value};

use super::gate::{partial_band, CRITICAL, EXCESS_CAP};
use super::gear::card_id;
use super::pool::*;
use super::pool_blows::{damage_draw, damage_steps};
use super::pool_moves::mark_id;
use super::rolls::whole_or;
use super::table::{refuse, Play, Table};
use super::value::*;

/// Dice a character may hold at most, unless the book deals more.
pub(super) const MOST_DICE: i64 = 3;

/// A card in play.
struct Card<'a> {
    kind: &'a str,
    actor: &'a str,
    who: &'a str,
    /// How the player named it.
    item: &'a str,
    card: &'a Value,
    ability: &'a str,
}

fn ability_named<'a>(card: &'a Value, wanted: &str) -> Option<&'a Value> {
    let wanted = wanted.to_lowercase();
    rows(&card["abilities"]).iter().find(|row| {
        if row.is_object() {
            raw_text(&row["name"]).to_lowercase() == wanted
                || raw_text(&row["id"]).to_lowercase() == wanted
        } else {
            raw_text(row).to_lowercase() == wanted
        }
    })
}

/// What is paid: the price, or more of the same when the player pours it in.
pub(super) fn poured(
    price: &[(String, i64)],
    spend: &Value,
) -> Result<Vec<(String, i64)>, Vec<String>> {
    if !truthy(spend) {
        return Ok(price.to_vec());
    }
    let given = |name: &str, need: i64| spend.get(name).map_or(need, whole);
    let mut short: Vec<String> = price
        .iter()
        .filter(|(name, need)| given(name, *need) < *need)
        .map(|(name, _)| name.clone())
        .collect();
    if short.is_empty() {
        short = fields(spend)
            .keys()
            .filter(|name| !price.iter().any(|(known, _)| known == *name))
            .cloned()
            .collect();
    }
    if short.is_empty() {
        Ok(price
            .iter()
            .map(|(name, need)| (name.clone(), given(name, *need)))
            .collect())
    } else {
        Err(short)
    }
}

/// Damage with the points poured into a critical success added to it.
fn forced(damage: &Value, force: i64) -> Value {
    let words = text(damage);
    if damage.is_number() || words.parse::<i64>().is_ok() {
        return json!(whole(damage) + force);
    }
    super::dice::with_bonus(&words, force).map_or_else(|| damage.clone(), |words| json!(words))
}

impl Table {
    fn play_card(&mut self, play: &Card, spec: &Value) -> Play<Value> {
        let Card {
            kind,
            actor,
            who,
            item,
            card,
            ability,
        } = *play;
        let Some(row) = ability_named(card, ability) else {
            let holder = if actor == "pc" {
                "you".into()
            } else {
                quoted(actor)
            };
            return refuse(format!(
                "{} (held by {holder}) has no ability {}",
                quoted(item),
                quoted(ability)
            ));
        };
        let price = cost_of(&row["cost"]);
        let cost = match poured(&price, &spec["spend"]) {
            Ok(cost) => cost,
            Err(short) => return Self::cannot_afford("", "", "", &short),
        };
        let pool = json!(fields(&self.data(who)["pool"]));
        let short = short_of(&pool, &cost);
        if !short.is_empty() {
            return Self::cannot_afford(actor, item, ability, &short);
        }
        let wounds = ["effect", "partial_effect", "fail_effect"]
            .iter()
            .any(|key| row[*key].get("damage").is_some());
        let mut target = raw_text(&spec["target"]);
        if wounds && target.is_empty() {
            if let [only] = self.foes_near(who).as_slice() {
                target = raw_text(&only["id"]);
            }
        }
        let mut mark = None;
        if wounds && !target.is_empty() {
            (target, mark) = self.aim(who, &target)?;
        }
        let mark = mark.as_ref();
        self.pin_pool()?;
        let mut book = self.pool_book();
        need_balances(&mut book, cost.iter().map(|(name, _)| name));
        let mut values = balances_in(&pool, &cost);
        let check = Some(&row["check"]).filter(|check| check.is_object());
        let mut gate = None;
        let mut force = 0;
        if let Some(check) = check {
            let ability = raw_text(&check["ability"]);
            let paid = |cost: &[(String, i64)]| {
                cost.iter()
                    .find(|(name, _)| *name == ability)
                    .map_or(0, |(_, amount)| *amount)
            };
            force = paid(&cost);
            let excess = (force - paid(&price)).clamp(0, EXCESS_CAP);
            let foe = self.by_id(&target).is_some().then_some(target.as_str());
            let built = self.gate(who, foe, check, &price, excess, mark);
            let (dc, band) = (built.difficulty(), partial_band(check));
            let floor = if band != 0 { dc - band } else { dc + 1 };
            set_values(&mut book, &[("target", dc), ("partial_floor", floor)]);
            self.throw_omen(&mut book, who, "play_card");
            values.push(("proficiency".into(), built.proficiency + built.excess));
            gate = Some(built);
        }
        let id = if gate.is_some() {
            "play_card"
        } else {
            "play_card_plain"
        };
        charge(rule(&mut book, id), &cost);
        self.seat(
            who,
            Start {
                values,
                ..Start::default()
            },
        );
        let played = self.play_rule(who, id, &book, Ask::with(&spec["command_id"]))?;
        self.copy_to_sheet(who, Some(&pool));
        let mut result = "done";
        let mut shown = Value::Null;
        let mut effect = json!(fields(&row["effect"]));
        if let Some(gate) = gate {
            let (natural, total) = self.read_check(&played)?;
            let hit = truthy(&played["hit"]);
            result = if hit && (truthy(output(&played, "critical")) || total >= CRITICAL) {
                "crit"
            } else if hit {
                "success"
            } else if truthy(output(&played, "partial")) {
                "partial"
            } else {
                "fail"
            };
            match result {
                "partial" => effect = json!(fields(&row["partial_effect"])),
                "fail" => effect = json!(fields(&row["fail_effect"])),
                "crit" if force != 0 && effect.get("damage").is_some() => {
                    effect["damage"] = forced(&effect["damage"], force);
                }
                _ => {}
            }
            shown = gate.shown(natural);
            shown["force"] = json!(force);
            if let Some(mark) = mark {
                shown["weak_point"] = json!(mark_id(mark));
            }
        }
        let applied = self.card_effect(who, &target, &effect, mark)?;
        let mut called = String::new();
        if !target.is_empty() {
            called = target.clone();
            if let Some(entity) = self.find(&target) {
                called = raw_text(&entity["name"]);
                if entity["kind"] == "enemy"
                    && Self::alive(entity)
                    && self.campaign["entities"][who]["kind"] == "pc"
                {
                    self.raise_threat(who);
                }
            }
        }
        if let Some(mark) = mark {
            let name = text(&json!(either(
                raw_text(&mark["name"]),
                raw_text(&mark["id"])
            )));
            called = match (called.is_empty(), name.is_empty()) {
                (_, true) => called,
                (true, _) => name,
                _ => format!("{called}'s {name}"),
            };
        }
        let aimed = super::fight::said(target);
        let mut told = json!({
            "actor": who, "item": item, "ability": ability, "cost": cost_shown(&cost),
            "result": result, "effect": effect, "target": aimed, "target_name": called,
        });
        if let Some(mark) = mark {
            told["weak_point"] = json!(mark_id(mark));
        }
        if !shown.is_null() {
            told["gate"] = shown;
        }
        self.event("ability_used", told.clone());
        told["kind"] = json!(kind);
        told["actor"] = json!(actor);
        for (key, value) in fields(&applied) {
            told[key] = value;
        }
        self.results.push(told.clone());
        let id = card_id(card);
        let thing = self
            .by_id(&id)
            .or_else(|| self.object(&either(id.clone(), item)))
            .map(|thing| raw_text(&thing["id"]));
        if let Some(thing) = thing {
            let about = json!({"item": thing, "ability": ability, "owner": thing});
            self.clock_event("item_use", Some(who), about)?;
        }
        self.settle();
        Ok(told)
    }

    /// What the card does. Damage is thrown, scaled and taken by the pin.
    fn card_effect(
        &mut self,
        who: &str,
        target: &str,
        effect: &Value,
        mark: Option<&Value>,
    ) -> Play<Value> {
        let mut rest = effect.clone();
        drop_key(&mut rest, "damage");
        let aimed = (!target.is_empty()).then_some(target);
        let mut applied = self.apply_effect(who, aimed, &rest)?;
        let damage = &effect["damage"];
        let foe = self.find(target).map(|entity| raw_text(&entity["id"]));
        let (false, Some(foe)) = (damage.is_null(), foe) else {
            return Ok(applied);
        };
        let (count, sides, mut raw) = damage_draw(damage);
        if count > 0 {
            let mut book = self.pool_book();
            set_values(&mut book, &[("bonus", raw)]);
            let row = rule(&mut book, "deal_damage");
            let mut steps = damage_steps(count, sides).to_vec();
            steps.push(json!({"op": "commit"}));
            row["steps"] = json!(steps);
            row["outputs"] = json!([{"name": "hurt", "type": "number"}]);
            self.seat(who, Start::default());
            let played = self.play_rule(who, "deal_damage", &book, Ask::default())?;
            raw = whole(output(&played, "hurt"));
            let faces = self.last_faces();
            if !faces.is_empty() {
                let thrown = &faces[faces.len().saturating_sub(count as usize)..];
                applied["damage_dice"] = json!(thrown);
            }
        }
        let (scaled, glancing) = self.scaled(who, raw, &foe, mark)?;
        if glancing {
            applied["glancing"] = json!(true);
        }
        let old = whole(&self.data(&foe)["hp"]);
        let source = json!(format!("{}'s damage", self.name(who)));
        self.wound(who, &foe, scaled, &source)?;
        let left = whole(&self.data(&foe)["hp"]);
        applied["damage"] = json!(old - left);
        applied["new_hp"] = json!(left);
        if self.campaign["entities"][foe.as_str()]["kind"] == "enemy" && old > left {
            let struck = self.mark_struck(who, &foe, mark)?;
            if truthy(&struck) {
                applied["mark_effect"] = struck;
            }
        }
        Ok(applied)
    }

    // -- where a card may be played from ------------------------------------------------------

    /// Whether blows are in play, so that only what is in hand can be used.
    pub(super) fn in_combat(&self, who: &str) -> bool {
        truthy(&self.data(who)["pending_attack"]) || truthy(&self.scene(who)["threat"])
    }

    /// Use a card that is held.
    pub(super) fn use_ability(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        let item = raw_text(&spec["item"]);
        let who = &self.ready_to_act(&actor, "use_ability")?;
        let Some(card) = self.carried(who, &item).cloned() else {
            return self.not_held(&actor, &item);
        };
        let id = card_id(&card);
        let data = self.data(who);
        if self.in_combat(who) {
            if !has(&self.hands(who), &id) {
                let whose = if actor == "pc" {
                    "You are".into()
                } else {
                    format!("{} is", quoted(&actor))
                };
                let item = quoted(&item);
                return refuse(format!(
                    "{whose} in combat; {item} is in the pack, not in hand"
                ));
            }
            if whole(&data["round_token"]) < whole(&data["hand_ready"][&id]) {
                return refuse(format!(
                    "{} was just readied; it becomes active next round",
                    quoted(&item)
                ));
            }
        }
        if rows(&data["ailments"])
            .iter()
            .any(|omen| truthy(&omen["item"]) && raw_text(&omen["item"]) == id)
        {
            return refuse("that hand will not answer");
        }
        if let Some(thing) = self.by_id(&id).or_else(|| self.object(&id)) {
            if truthy(&thing["data"]["broken"]) {
                return refuse(format!("{} is broken", raw_text(&thing["name"])));
            }
        }
        let play = Card {
            kind: "use_ability",
            actor: &actor,
            who,
            item: &item,
            card: &card,
            ability: &raw_text(&spec["ability"]),
        };
        self.play_card(&play, spec)
    }

    /// Snatch up something that lies here and use it at once.
    pub(super) fn improvise(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        let who = &self.ready_to_act(&actor, "improvise")?;
        let wanted = raw_text(&spec["item"]);
        let not_here = format!("{} is not here to take", quoted(&wanted));
        let here = self.here();
        let Some(thing) = self
            .object(&wanted)
            .filter(|thing| thing["data"]["at"] == here.as_str())
            .cloned()
        else {
            return refuse(not_here);
        };
        let (id, data) = (raw_text(&thing["id"]), &thing["data"]);
        let name = quoted(&raw_text(&thing["name"]));
        if !truthy(&data["improvised"]) {
            return refuse(format!("{name} is not something you can snatch up and use"));
        }
        if !has(&ids(&self.scene(who)["revealed"]), &id) {
            return refuse(not_here);
        }
        let abilities: Vec<&Value> = rows(&data["abilities"])
            .iter()
            .filter(|row| row.is_object())
            .collect();
        let Some(first) = abilities.first() else {
            return refuse(format!("{name} has no use here"));
        };
        let usual = either(raw_text(&first["name"]), raw_text(&first["id"]));
        let ability = either(raw_text(&spec["ability"]), usual);
        let card = json!({"id": id, "name": thing["name"], "abilities": abilities});
        let play = Card {
            kind: "improvise",
            actor: &actor,
            who,
            item: &id,
            card: &card,
            ability: &ability,
        };
        let mut told = self.play_card(&play, spec)?;
        let usual = whole_or(&self.profile["rules"]["improvised_uses"], 1);
        let uses = data.get("uses").map_or(usual, |uses| whole_or(uses, 1)) - 1;
        let data = self.data_mut(&id);
        data["uses"] = json!(uses.max(0));
        if uses <= 0 {
            data["at"] = Value::Null;
            data["broken"] = json!(true);
        }
        self.event(
            "improvised",
            json!({"actor": who, "item": id, "ability": ability, "uses_left": uses.max(0)}),
        );
        told["improvised"] = json!(true);
        told["broken"] = json!(uses <= 0);
        if let Some(last) = self.results.last_mut() {
            *last = told.clone();
        }
        self.settle();
        Ok(told)
    }

    // -- the bargain ------------------------------------------------------------------------------

    fn bargain(&self) -> Value {
        let pinned = self.pool_pin().map_or(&Value::Null, |pin| &pin["bargain"]);
        if truthy(pinned) && pinned.is_object() {
            return pinned.clone();
        }
        let rules = &self.profile["rules"];
        let mut held = json!({});
        for key in ["npc", "item", "die", "seed", "facts", "objective", "text"] {
            let own = &rules[format!("bargain_{key}")];
            held[key] = if own.is_null() {
                rules["bargain"][key].clone()
            } else {
                own.clone()
            };
        }
        held
    }

    /// Give up what a keeper wants, for another die.
    pub(super) fn keep_bargain(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        self.require_quiet(&actor, "quilp_bargain")?;
        let who = &self.resolve(&actor)?;
        let bargain = self.bargain();
        let (keeper, item) = (text(&bargain["npc"]), text(&bargain["item"]));
        if keeper.is_empty() || item.is_empty() {
            return refuse("this book has no authored bargain");
        }
        let there = self.by_id(&keeper).is_some_and(|npc| {
            npc["kind"] == "npc" && npc["data"]["location"] == self.campaign["current_location"]
        });
        if !there {
            return refuse("the bargain keeper is not here");
        }
        let count = self.shape().dice;
        let most = MOST_DICE.max(count + 1);
        let unlocked = whole_or(&self.data(who)["dice_unlocked"], count);
        if unlocked >= most {
            return refuse("the bargain is already kept");
        }
        if self.carried(who, &item).is_none() {
            return refuse("you have nothing to offer for that bargain");
        }
        self.pin_pool()?;
        let mut pack = self.pack_ids(who);
        if !has(&pack, &item) {
            pack.push(item.clone());
        }
        let mut book = self.pool_book();
        book["cards"] = json!([]);
        name_cards(&mut book, pack.iter());
        let steps = &mut rule(&mut book, "keep_bargain")["steps"];
        steps[0]["card"] = json!(item);
        steps[1]["amount"] = json!({"lit": whole(&bargain["seed"]).max(0)});
        steps[2]["amount"] = json!({"lit": (most - unlocked).max(1)});
        let mut start = Start::with(&[("dice_unlocked", unlocked)]);
        start.zones = Some(json!({
            format!("{who}/pack"): pack, format!("{who}/hand"): self.hands(who),
            format!("{who}/offered"): [],
        }));
        self.seat(who, start);
        self.play_rule(who, "keep_bargain", &book, Ask::with(&spec["command_id"]))?;
        if !has(&self.zone(who, "offered"), &item) {
            return refuse("the bargain did not take the offered scrap");
        }
        let mut held = rows(&self.data(who)["inventory"]).to_vec();
        held.retain(|card| card_id(card) != item);
        self.data_mut(who)["inventory"] = json!(held);
        if let Some(thing) = self.object(&item).map(|thing| raw_text(&thing["id"])) {
            let data = self.data_mut(&thing);
            data["at"] = Value::Null;
            data["held_by"] = json!(keeper);
        }
        let mut learned = ids(&bargain["facts"]);
        learned.retain(|fact| self.impart(who, fact));
        self.facts_learned(who, &learned);
        let aim = text(&bargain["objective"]);
        if self.campaign["objectives"].get(&aim).is_some() {
            self.objective(&json!({"name": aim, "status": "complete"}));
        }
        self.copy_to_sheet(who, None);
        let die = text(&bargain["die"]);
        let settled = rows(&self.data(who)["dice"])
            .iter()
            .any(|row| raw_text(&row["id"]) == die);
        if !die.is_empty() && !settled {
            return refuse("the bargain did not settle the authored die");
        }
        self.count_faces(who);
        let words = either(
            text(&bargain["text"]),
            "The bargain is kept. Another die settles into your palm.",
        );
        self.fact("character", &words, &[who]);
        let data = self.data(who);
        let told = json!({
            "kind": "quilp_bargain", "actor": who, "text": words, "who": self.name(&keeper),
            "granted_die": die, "face_points": data["face_points"],
            "dice_unlocked": data["dice_unlocked"],
        });
        Ok(self.done("quilp_bargain", told))
    }
}
