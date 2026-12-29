//! What is in hand and in the pack, and the small changes a GM's desk makes.

use serde_json::{json, Value};

use super::light;
use super::pool::{name_cards, rule, Ask, Start};
use super::rolls::add_word;
use super::table::{refuse, Play, Table};
use super::value::*;

pub(super) fn card_id(card: &Value) -> String {
    raw_text(if card.is_object() { &card["id"] } else { card })
}

fn fits_a_hand(card: &Value) -> bool {
    rows(&card["abilities"]).iter().any(Value::is_object)
        || matches!(
            text(&card["kind"]).to_lowercase().as_str(),
            "weapon" | "tool"
        )
}

impl Table {
    fn pack_add(&mut self, who: &str, card: Value) {
        let mut pack = rows(&self.data(who)["inventory"]).to_vec();
        pack.push(card);
        self.data_mut(who)["inventory"] = json!(pack);
    }

    /// Put something in a pack, as an effect or a reward does.
    pub fn grant(&mut self, who: &str, item: &Value) {
        let known = item.as_str().and_then(|id| self.object(id)).map(|object| {
            let data = &object["data"];
            json!({
                "id": object["id"], "name": object["name"], "kind": data["kind"],
                "effect": data["effect"], "abilities": rows(&data["abilities"]),
            })
        });
        self.pack_add(who, known.unwrap_or_else(|| item.clone()));
        self.event("item_granted", json!({"entity": who, "item": item}));
    }

    pub fn transfer(&mut self, from: &str, to: &str, item: &str) -> Play<Value> {
        let (giver, taker) = (self.resolve(from)?, self.resolve(to)?);
        let Some(card) = self.carried(&giver, item).cloned() else {
            return refuse(if from == "pc" {
                format!("You do not have {}", quoted(item))
            } else {
                format!("{} does not have {}", quoted(from), quoted(item))
            });
        };
        let mut pack = rows(&self.data(&giver)["inventory"]).to_vec();
        if let Some(at) = pack.iter().position(|held| *held == card) {
            pack.remove(at);
        }
        self.data_mut(&giver)["inventory"] = json!(pack);
        self.pack_add(&taker, card);
        self.event(
            "item_transfer",
            json!({"from": giver, "to": taker, "item": item}),
        );
        let row = json!({"kind": "transfer", "from": from, "to": to, "item": item});
        let mut told = row.clone();
        told["rejected"] = json!(false);
        self.results.push(told);
        self.settle();
        Ok(row)
    }

    pub fn objective(&mut self, spec: &Value) -> Value {
        let name = raw_text(&spec["name"]);
        let mut told = fields(spec);
        told.shift_remove("type");
        told.insert(
            "status".into(),
            json!(spec["status"].as_str().unwrap_or("in_progress")),
        );
        let told = Value::Object(told);
        let aim = object_at(object_at(&mut self.campaign, "objectives"), &name);
        for (key, value) in fields(&told) {
            if key != "name" {
                aim[key] = value;
            }
        }
        self.event("objective", told.clone());
        self.results.push(super::table::tagged("objective", told));
        json!({"kind": "objective", "name": name})
    }

    pub fn condition(&mut self, spec: &Value) -> Play<Value> {
        let (add, remove) = (raw_text(&spec["add"]), raw_text(&spec["remove"]));
        if add.is_empty() && remove.is_empty() {
            return Ok(json!({"kind": "condition"}));
        }
        let who = self.resolve(&raw_text(&spec["target"]))?;
        if !add.is_empty() {
            add_word(self.data_mut(&who), "conditions", &add);
            self.event("condition", json!({"entity": who, "add": add}));
        } else {
            let mut held = ids(&self.data(&who)["conditions"]);
            if let Some(at) = held.iter().position(|word| *word == remove) {
                held.remove(at);
                self.data_mut(&who)["conditions"] = json!(held);
                self.event("condition", json!({"entity": who, "remove": remove}));
            }
        }
        Ok(json!({"kind": "condition"}))
    }

    // -- hands ------------------------------------------------------------------------

    pub(super) fn not_held<T>(&self, actor: &str, item: &str) -> Play<T> {
        refuse(if actor == "pc" {
            format!("You do not have {} in hand", quoted(item))
        } else {
            format!("{} does not have {} in hand", quoted(actor), quoted(item))
        })
    }

    /// Every card in the pack, by its id.
    pub(super) fn pack_ids(&self, who: &str) -> Vec<String> {
        rows(&self.data(who)["inventory"])
            .iter()
            .map(card_id)
            .filter(|id| !id.is_empty())
            .collect()
    }

    /// Let the game's own rules move the cards. Returns the hands they left.
    fn equip_on_pin(
        &mut self,
        who: &str,
        item: (&str, &str),
        old: &str,
        command: &Value,
    ) -> Play<Vec<String>> {
        let (called, id) = item;
        self.pin_pool()?;
        let hands = self.hands(who);
        let mut pack = self.pack_ids(who);
        pack.retain(|card| !has(&hands, card));
        let mut book = self.pool_book();
        book["cards"] = json!([]);
        name_cards(&mut book, pack.iter().chain(&hands));
        let mut steps = Vec::new();
        if !old.is_empty() {
            steps.push(json!({"op": "move", "card": old, "from": "hand", "to": "pack"}));
        }
        steps.push(json!({"op": "move", "card": id, "from": "pack", "to": "hand"}));
        steps.push(json!({"op": "adjust", "resource": "delay", "amount": {"lit": 1}}));
        rule(&mut book, "equip")["steps"] = json!(steps);
        let mut start = Start::with(&[("delay", 0)]);
        start.zones = Some(json!({
            format!("{who}/pack"): pack, format!("{who}/hand"): hands,
            format!("{who}/offered"): [], format!("{who}/closed"): [],
            format!("{who}/journal"): ids(&self.data(who)["journal_unlocked"]),
        }));
        self.seat(who, start);
        self.play_rule(who, "equip", &book, Ask::with(command))?;
        let hands = self.zone(who, "hand");
        if !has(&hands, id) {
            return refuse(format!("{} did not reach a hand", quoted(called)));
        }
        Ok(hands)
    }

    pub fn equip(&mut self, actor: &str, item: &str, spec: &Value) -> Play<Value> {
        let replace = &raw_text(&spec["replace"]);
        self.require_quiet(actor, "equip")?;
        let who = self.resolve(actor)?;
        self.require_alive(&who)?;
        self.no_blow_waiting(actor, &who)?;
        let Some(card) = self.carried(&who, item).cloned() else {
            return self.not_held(actor, item);
        };
        if !fits_a_hand(&card) {
            return refuse(format!(
                "{} is not something you can ready into a hand",
                quoted(item)
            ));
        }
        let id = card_id(&card);
        let mut hands = self.hands(&who);
        if has(&hands, &id) {
            return refuse(format!("{} is already in hand", quoted(item)));
        }
        let data = self.data(&who);
        let rules = &self.profile["rules"];
        let slots = self.hand_slots(&who);
        let wait = rules.get("ready_after_rounds").map_or(1, whole);
        let round = whole(&data["round_token"]);
        let mut replaced = Value::Null;
        if hands.len() as i64 >= slots {
            if replace.is_empty() {
                return refuse("both hands are full; name the item to swap out");
            }
            let old = self.carried(&who, replace).map(card_id).unwrap_or_default();
            if !has(&hands, &old) {
                return refuse(format!("{} is not in hand", quoted(replace)));
            }
            replaced = json!(old);
        }
        let old = raw_text(&replaced);
        if self.pooled() {
            hands = self.equip_on_pin(&who, (item, &id), &old, &spec["command_id"])?;
            drop_key(object_at(self.data_mut(&who), "hand_ready"), &old);
        } else {
            if !old.is_empty() {
                self.put_away(&who, &mut hands, &old);
            }
            hands.push(id.clone());
        }
        let data = self.data_mut(&who);
        data["hands"] = json!(hands);
        object_at(data, "hand_ready")[id.as_str()] = json!(round + wait);
        Ok(self.done(
            "equip",
            json!({
                "actor": who, "item": id, "replaced": replaced, "round": round,
                "ready_at": round + wait,
            }),
        ))
    }

    /// A thing picked up with a free hand is held at once.
    pub(super) fn grip(&mut self, who: &str, id: &str) -> bool {
        if !self.pooled() {
            return false;
        }
        let mut hands = self.hands(who);
        let free = self.hand_slots(who) - hands.len() as i64;
        let fits = self.carried(who, id).is_some_and(fits_a_hand);
        if free <= 0 || has(&hands, id) || !fits {
            return false;
        }
        hands.push(id.into());
        let round = whole(&self.data(who)["round_token"]);
        let data = self.data_mut(who);
        data["hands"] = json!(hands);
        object_at(data, "hand_ready")[id] = json!(round);
        let told = json!({"actor": who, "item": id, "replaced": null, "round": round,
                          "ready_at": round, "from_take": true});
        self.done("equip", told);
        true
    }

    /// The hands an actor can use.
    fn hand_slots(&self, who: &str) -> i64 {
        let locked: i64 = rows(&self.data(who)["ailments"])
            .iter()
            .map(|row| whole(&row["slots"]))
            .sum();
        let rules = &self.profile["rules"];
        rules.get("hand_slots").map_or(2, whole) - locked
    }

    fn put_away(&mut self, who: &str, hands: &mut Vec<String>, id: &str) {
        if let Some(at) = hands.iter().position(|held| held == id) {
            hands.remove(at);
        }
        let data = self.data_mut(who);
        data["hands"] = json!(hands);
        drop_key(object_at(data, "hand_ready"), id);
    }

    pub fn unequip(&mut self, actor: &str, item: &str) -> Play<Value> {
        let who = self.resolve(actor)?;
        self.require_alive(&who)?;
        self.no_blow_waiting(actor, &who)?;
        let id = self.carried(&who, item).map_or(item.into(), card_id);
        let mut hands = self.hands(&who);
        if !has(&hands, &id) {
            return refuse(format!("{} is not in hand", quoted(item)));
        }
        self.put_away(&who, &mut hands, &id);
        Ok(self.done("unequip", json!({"actor": who, "item": id})))
    }

    // -- lights ------------------------------------------------------------------------

    fn light_in_reach(&self, who: &str, item: &str) -> Play<String> {
        let found = self
            .object(item)
            .or_else(|| self.by_id(item))
            .filter(|entity| entity["kind"] == "object")
            .filter(|object| {
                let id = raw_text(&object["id"]);
                let data = &object["data"];
                self.carried(who, &id).is_some()
                    || has(&self.hands(who), &id)
                    || (data["at"] == self.campaign["current_location"]
                        && (!truthy(&data["tucked"])
                            || has(&ids(&self.scene(who)["revealed"]), &id)))
            });
        let Some(object) = found else {
            return refuse(format!("{} is not here to take", quoted(item)));
        };
        if whole(&object["data"]["light"]) <= 0 {
            return refuse(format!("{} gives no light", raw_text(&object["name"])));
        }
        Ok(raw_text(&object["id"]))
    }

    pub fn extinguish(&mut self, actor: &str, item: &str) -> Play<Value> {
        let who = self.resolve(actor)?;
        self.require_alive(&who)?;
        let id = self.light_in_reach(&who, item)?;
        let name = self.name(&id);
        if self.data(&id)["lit"] == json!(false) {
            return refuse(format!("{name} is already out"));
        }
        self.data_mut(&id)["lit"] = json!(false);
        let out = self.light_changed(&who, &id, "extinguish", &format!("You put out the {name}."));
        self.results.push(out.clone());
        Ok(out)
    }

    pub fn relight(&mut self, actor: &str, item: &str) -> Play<Value> {
        let who = self.resolve(actor)?;
        self.require_alive(&who)?;
        let id = self.light_in_reach(&who, item)?;
        let name = self.name(&id);
        if self.data(&id)["lit"] != json!(false) {
            return refuse(format!("{name} is already burning"));
        }
        let Some((means, called)) = self.kindling(&who, &id) else {
            return refuse("You have nothing to light it with");
        };
        self.data_mut(&id)["lit"] = json!(true);
        let note = format!("You light the {name} from the {called}.");
        let mut out = self.light_changed(&who, &id, "relight", &note);
        out["with"] = json!(means);
        self.results.push(out.clone());
        Ok(out)
    }

    /// Something carried that makes fire, or another flame in reach.
    fn kindling(&self, who: &str, target: &str) -> Option<(String, String)> {
        let pack = rows(&self.data(who)["inventory"]).iter().map(card_id);
        self.hands(who)
            .into_iter()
            .chain(pack)
            .filter(|id| id != target)
            .filter_map(|id| self.object(&id).or_else(|| self.by_id(&id)))
            .find(|entity| truthy(&entity["data"]["kindles"]))
            .map(|entity| (raw_text(&entity["id"]), raw_text(&entity["name"])))
            .or_else(|| {
                self.light_sources(who)
                    .iter()
                    .find(|row| row["id"] != target && truthy(&row["lit"]))
                    .map(|row| (raw_text(&row["id"]), raw_text(&row["name"])))
            })
    }

    fn light_changed(&mut self, who: &str, id: &str, kind: &str, note: &str) -> Value {
        let here = self.here();
        let reading = self.light.reading(
            &self.environment(&here),
            &self.light_sources(who),
            &light::weather_of(self.data(&here)),
        );
        let lit = self.data(id)["lit"] != json!(false);
        let told = json!({
            "actor": who, "item": id, "lit": lit, "light": reading["light"],
            "level": reading["level"],
        });
        self.event(kind, told.clone());
        self.settle();
        let mut out = super::table::tagged(kind, told);
        out["name"] = json!(self.name(id));
        out["note"] = json!(note);
        out
    }
}
