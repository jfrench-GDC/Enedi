//! What one player's screen shows of the campaign.
//!
//! The desk adds what is not in the campaign: the transcript, the seats, the
//! sounds of a place, and the ruleset's own description.

use serde_json::{json, Map, Value};

use super::light;
use super::table::Table;
use super::value::*;

/// Sheet fields shown as they are saved, or null.
const AS_SAVED: &[&str] = &[
    "sanity",
    "max_sanity",
    "luck",
    "age",
    "magic_points",
    "max_magic_points",
    "mov",
    "build",
    "damage_bonus",
    "stuff",
    "fate_points",
    "refresh",
    "attention",
    "refresh_attention",
    "stress",
    "max_stress",
    "trauma",
    "harm",
    "fp",
    "physical_stress",
    "mental_stress",
    "to_hit",
    "damage",
    "surges",
    "max_surges",
    "class",
    "species",
    "bab",
    "saves",
    "thief_skills",
    "locations",
    "willpower",
    "blood",
    "humanity",
    "pending_attack",
    "ac",
];

const WORDS: &[&str] = &[
    "sex",
    "residence",
    "birthplace",
    "spending_level",
    "cash",
    "assets",
    "heritage",
    "weapon_group",
    "background",
    "look",
    "role",
    "sheet_source",
];

const LISTS: &[&str] = &[
    "ailments",
    "occupation_skills",
    "weapons",
    "gear",
    "conditions",
    "dice",
    "reactions",
    "aspects",
    "stunts",
    "traits",
    "stance",
    "loot",
];

const TABLES: &[&str] = &[
    "characteristics",
    "skills",
    "modifiers",
    "backstory",
    "stats",
    "proficiency",
    "actions",
    "attributes",
    "fields",
    "effort",
    "ranks",
    "pools",
    "investigative",
    "general",
    "consequences",
];

/// Detail from character creation that a sheet shows beside its numbers.
const DETAILS: &[&str] = &[
    "scores",
    "concept",
    "features",
    "proficiencies",
    "feats",
    "spells",
    "defences",
    "surges",
    "max_surges",
    "surge_value",
    "bloodied",
    "playbook",
    "alias",
    "vice",
    "vice_purveyor",
    "special_abilities",
    "max_trauma",
    "clan",
    "sire",
    "chronicle",
    "generation",
    "blood_per_turn",
    "nature",
    "demeanor",
    "disciplines",
    "backgrounds",
    "virtues",
    "humanity_bonus",
    "willpower_bonus",
    "freebies_left",
    "health_marked",
    "merits",
    "flaws",
    "talents",
    "mutations",
    "advantages",
    "disadvantages",
    "quirks",
    "secondary",
    "skill_points",
    "thrust",
    "swing",
    "points",
    "points_left",
    "points_spent",
    "life_form",
    "type",
    "starting_ability",
    "starting_loot",
    "stat_points",
    "effort_points",
    "effort_bonus",
    "basic_loot",
    "hearts",
    "defense",
    "alignment",
    "languages",
    "speed",
    "initiative",
    "focus",
    "archetype",
    "key_attribute",
    "key_skill",
    "friend",
    "rival",
    "drives",
    "description",
    "method",
    "race",
    "deity",
    "point_buy",
    "skill_ranks",
    "domains",
    "background_choice",
    "asi_choice",
    "class_skills",
    "extra_skills",
    "expertise",
    "proficiency_bonus",
    "traits_text",
    "ideals",
    "bonds",
    "flaws_text",
    "human_bonus",
    "trained",
    "at_will",
    "encounter",
    "daily",
    "weapon",
    "armour",
    "shield",
    "weapon_damage",
    "weapon_ability",
    "weapon_proficiency",
    "skill_dice",
    "special_dice",
    "mastered",
    "trade",
    "belief",
    "parentage",
    "items",
    "rolled",
    "hp_roll",
    "thac0",
    "hunger",
    "power",
    "hit_dice",
    "fields",
    "tracks",
];

fn list(value: &Value) -> Value {
    json!(rows(value))
}

fn map(value: &Value) -> Value {
    Value::Object(fields(value))
}

/// A number that may be missing, with what it means then.
fn number(value: &Value, unset: i64) -> i64 {
    if truthy(value) {
        whole(value)
    } else {
        unset
    }
}

fn costs(value: &Value) -> Map<String, Value> {
    fields(value)
        .into_iter()
        .map(|(name, points)| (name, json!(whole(&points))))
        .collect()
}

/// What the pool is short of, such as `Reach x1`.
fn gaps(pool: &Value, cost: &Map<String, Value>) -> Vec<String> {
    cost.iter()
        .filter_map(|(name, points)| {
            let short = whole(points) - whole(&pool[name.as_str()]);
            (short > 0).then(|| format!("{name} x{short}"))
        })
        .collect()
}

/// An effect in a few words, for a card.
pub(crate) fn effect_words(effect: &Value) -> String {
    fields(effect)
        .iter()
        .map(|(key, value)| {
            let said = raw_or_zero(value);
            match key.as_str() {
                "damage" => format!("{said} damage"),
                "heal" => format!("heals {said}"),
                "sanity" => format!("sanity {:+}", whole(value)),
                "grant" => {
                    let items = if value.is_array() {
                        ids(value).join(", ")
                    } else {
                        said
                    };
                    format!("gained {items}")
                }
                "journal" => "journal updated".into(),
                "condition" => format!("condition: {said}"),
                _ if value.is_array() => {
                    let words: Vec<_> = ids(value).iter().map(|id| format!("'{id}'")).collect();
                    format!("{key}: [{}]", words.join(", "))
                }
                _ => format!("{key}: {said}"),
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn raw_or_zero(value: &Value) -> String {
    match value {
        Value::Number(number) => number.to_string(),
        _ => raw_text(value),
    }
}

pub(crate) fn portrait(value: &Value) -> String {
    let name = text(value);
    if name.starts_with("http://") || name.starts_with("https://") {
        return name;
    }
    crate::media::portrait_safe_name(&name)
        .map_or(String::new(), |name| format!("/portrait/{name}"))
}

impl Table {
    /// The screen of `who`. A GM's screen names every way out.
    pub fn screen(&mut self, who: &str, gm: bool) -> Value {
        self.settle_threat();
        let here = self.here();
        let scene = self.scene(who).clone();
        let revealed = ids(&scene["revealed"]);
        let seen = ids(&scene["features"]);
        let held: Vec<String> = rows(&self.data(who)["inventory"])
            .iter()
            .map(|card| raw_text(if card.is_string() { card } else { &card["id"] }))
            .filter(|id| !id.is_empty())
            .collect();
        let known_places = ids(&self.data(who)["known_places"]);
        let places = self.places(who, &seen, &revealed, &held);
        let (ground, improvised) = self.lying_here(who, &revealed, &held);

        let facts: Vec<Value> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| crate::knowledge::visible_fact(fact, who))
            .map(|fact| json!({"kind": fact["kind"], "text": fact["text"], "id": fact["id"]}))
            .collect();
        let learned: Vec<String> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| crate::knowledge::learned(fact, who))
            .map(|fact| raw_text(&fact["id"]))
            .collect();
        let mut present: Vec<Value> = self
            .of_kind("npc")
            .filter(|npc| npc["data"]["location"] == here.as_str())
            .map(|npc| {
                json!({"id": npc["id"], "name": npc["name"],
                       "portrait": portrait(&npc["data"]["portrait"])})
            })
            .collect();
        present.sort_by_key(|npc| raw_text(&npc["name"]));
        let mut shown = revealed.clone();
        shown.sort();
        let sight = either(
            raw_text(&scene["sight"]),
            if revealed.is_empty() { "none" } else { "all" },
        );
        json!({
            "location": self.place_card(who, gm, &known_places),
            "present": present,
            "pc": self.sheet(who),
            "scene": {
                "threat": truthy(&scene["threat"]),
                "needs_glance": self.needs_glance(who),
                "exit_locked": self.foes_block_exit(who),
                "revealed": shown,
                "sight": sight,
            },
            "tracked": self.tracked(&scene, &places, &ground, &improvised, &known_places),
            "places": places,
            "ground": ground,
            "improvised": improvised,
            "hand": self.pack(who),
            "enemies": if truthy(&scene["threat"]) { self.foe_rows(who) } else { Vec::new() },
            "objectives": self.aims(&learned, !revealed.is_empty() || !seen.is_empty()),
            "facts": facts,
            "journal": self.journal(who),
            "journal_codex": self.codex(who),
        })
    }

    fn place_card(&self, who: &str, gm: bool, known: &[String]) -> Value {
        let here = self.here();
        let Some(place) = self.by_id(&here) else {
            return Value::Null;
        };
        let data = &place["data"];
        let status = self.environment(&here);
        let weather = self.weather(&here);
        let sources = self.light_sources(who);
        let added = light::added(&sources);
        let exits: Vec<Value> = ids(&data["exits"])
            .iter()
            .filter_map(|to| self.by_id(to))
            .map(|to| {
                let id = raw_text(&to["id"]);
                let named = gm || has(known, &id);
                let mut row = json!({
                    "id": id, "known": named,
                    "name": if named { to["name"].clone() } else { json!("Unknown") },
                });
                for (key, value) in fields(&self.lock_info(&id, who)) {
                    row[key] = value;
                }
                row
            })
            .collect();
        json!({
            "id": here, "name": place["name"],
            "description": raw_text(&data["description"]),
            "target": data["target"],
            "modifies": map(&data["modifies"]),
            "environment": status,
            "effective_environment": self.light.effective(&status, added, &weather),
            "weather": weather,
            "light": added,
            "light_reading": self.light.reading(&status, &sources, &weather),
            "exits": exits,
        })
    }

    fn ability_rows(&self, who: &str, abilities: &Value) -> Vec<Value> {
        let pool = &self.data(who)["pool"];
        rows(abilities)
            .iter()
            .filter(|row| row.is_object())
            .map(|row| {
                let cost = costs(&row["cost"]);
                let short = gaps(pool, &cost);
                let check = &row["check"];
                let effects = ["effect", "partial_effect", "fail_effect"].map(|key| &row[key]);
                json!({
                    "name": if truthy(&row["name"]) { &row["name"] } else { &row["id"] },
                    "check": if truthy(check) {
                        json!({"ability": check["ability"], "dc": check["dc"],
                               "tag": check["tag"], "partial": check["partial"]})
                    } else {
                        Value::Null
                    },
                    "cost": cost,
                    "affordable": short.is_empty(),
                    "gaps": short,
                    "needs_target": effects.iter().any(|effect| effect.get("damage").is_some()),
                    "effect_blurb": effect_words(effects[0]),
                    "partial_blurb": effect_words(effects[1]),
                    "fail_blurb": effect_words(effects[2]),
                })
            })
            .collect()
    }

    /// Whether something at hand can light `item`: a carried lighter, or a flame.
    fn can_light(&self, who: &str, item: &str) -> bool {
        let pack = rows(&self.data(who)["inventory"])
            .iter()
            .map(|card| raw_text(if card.is_object() { &card["id"] } else { card }));
        self.hands(who).into_iter().chain(pack).any(|id| {
            id != item
                && self
                    .object(&id)
                    .or_else(|| self.by_id(&id))
                    .is_some_and(|found| truthy(&found["data"]["kindles"]))
        }) || self
            .light_sources(who)
            .iter()
            .any(|source| source["id"] != item && truthy(&source["lit"]))
    }

    fn light_fields(&self, who: &str, item: &str, object: Option<&Value>) -> Value {
        let data = object.map_or(&Value::Null, |object| &object["data"]);
        let out = data["lit"] == json!(false);
        let id = object.map_or_else(|| item.to_string(), |object| raw_text(&object["id"]));
        json!({"light": whole(&data["light"]), "lit": !out,
               "can_light": out && self.can_light(who, &id)})
    }

    fn pack(&self, who: &str) -> Vec<Value> {
        rows(&self.data(who)["inventory"])
            .iter()
            .filter_map(|card| {
                let world;
                let card = if let Some(id) = card.as_str() {
                    let object = self.object(id)?;
                    world = json!({
                        "id": object["id"], "name": object["name"],
                        "kind": object["data"]["kind"], "abilities": object["data"]["abilities"],
                    });
                    &world
                } else {
                    card
                };
                card.is_object().then_some(())?;
                let id = raw_text(&card["id"]);
                let object = self.object(&id);
                let mut row = json!({
                    "id": card["id"], "name": card["name"], "kind": card["kind"],
                    "readable": object.is_some_and(|object| !Self::page(object).is_empty()),
                    "unread": object.is_some_and(|object| self.unread(who, object)),
                    "abilities": self.ability_rows(who, &card["abilities"]),
                });
                for (key, value) in fields(&self.light_fields(who, &id, object)) {
                    row[key] = value;
                }
                Some(row)
            })
            .collect()
    }

    fn hand_rows(&self, who: &str) -> Vec<Value> {
        let data = self.data(who);
        let round = whole(&data["round_token"]);
        self.hands(who)
            .iter()
            .map(|id| {
                let object = self.object(id);
                let ready = whole(&data["hand_ready"][id.as_str()]);
                let mut row = json!({
                    "id": id,
                    "name": object.map_or_else(|| json!(id), |object| object["name"].clone()),
                    "ready": round >= ready, "ready_in": (ready - round).max(0),
                });
                for (key, value) in fields(&self.light_fields(who, id, object)) {
                    row[key] = value;
                }
                row
            })
            .collect()
    }

    /// The scenery a player has noticed, and whether it is worth a closer look.
    fn places(
        &self,
        who: &str,
        seen: &[String],
        revealed: &[String],
        held: &[String],
    ) -> Vec<Value> {
        let here = self.here();
        let examined = ids(&self.scene(who)["examined"]);
        let mut out = Vec::new();
        for feature in self.features_at(&here) {
            let id = raw_text(&feature["id"]);
            if !has(seen, &id) {
                continue;
            }
            let (mut tucked, mut open) = (false, false);
            for object in self.of_kind("object") {
                let data = &object["data"];
                let object = raw_text(&object["id"]);
                if data["feature"] != id.as_str() || has(held, &object) {
                    continue;
                }
                if truthy(&data["tucked"]) {
                    tucked |= !has(revealed, &object);
                } else {
                    open |= data["at"] == here.as_str();
                }
            }
            if open && !tucked {
                continue;
            }
            let name = if truthy(&feature["name"]) {
                feature["name"].clone()
            } else {
                json!(id)
            };
            let mut row = json!({
                "id": id, "name": name, "text": self.feature_text(&feature, who),
                "closer": tucked && !has(&examined, &id),
            });
            if tucked && !has(&examined, &id) {
                for (key, value) in self.opening_cost(who, &feature) {
                    row[key] = value;
                }
            }
            out.push(row);
        }
        out
    }

    /// What a closer look asks for: a tool, points, or a check.
    fn opening_cost(&self, who: &str, feature: &Value) -> Map<String, Value> {
        let mut out = Map::new();
        let cost = costs(&feature["cost"]);
        let tool = text(&feature["requires_item"]);
        let check = &feature["check"];
        if cost.is_empty() && tool.is_empty() && !check.is_object() {
            return out;
        }
        let mut affordable = true;
        let mut hint = Vec::new();
        if !cost.is_empty() {
            affordable = gaps(&self.data(who)["pool"], &cost).is_empty();
        }
        if !tool.is_empty() {
            let name = self
                .by_id(&tool)
                .map_or_else(|| tool.clone(), |object| raw_text(&object["name"]));
            affordable &= self.carried(who, &tool).is_some() || has(&self.hands(who), &tool);
            if !name.is_empty() {
                hint.push(name.clone());
            }
            out.insert("requires_item".into(), json!(tool));
            out.insert("requires_name".into(), json!(name));
        }
        let ability = text(&check["ability"]);
        if !ability.is_empty() {
            out.insert("ability".into(), json!(ability));
        }
        hint.extend(cost.iter().map(|(name, points)| format!("{name} {points}")));
        if !cost.is_empty() {
            out.insert("cost".into(), json!(cost));
        }
        out.insert("affordable".into(), json!(affordable));
        if !hint.is_empty() {
            out.insert("hint".into(), json!(hint.join(" · ")));
        }
        out
    }

    /// What lies out: things to take, and things to grab for one use.
    fn lying_here(
        &self,
        who: &str,
        revealed: &[String],
        held: &[String],
    ) -> (Vec<Value>, Vec<Value>) {
        let (mut ground, mut improvised) = (Vec::new(), Vec::new());
        for object in self.objects_here() {
            let id = raw_text(&object["id"]);
            let data = &object["data"];
            if !has(revealed, &id) {
                continue;
            }
            let found = raw_text(&data["found"]);
            if truthy(&data["improvised"]) {
                let uses = data.get("uses").map_or(1, whole);
                if uses > 0 {
                    improvised.push(json!({
                        "id": id, "name": object["name"], "found": found, "uses": uses,
                        "abilities": self.ability_rows(who, &data["abilities"]),
                    }));
                }
            } else if !has(held, &id) {
                ground.push(json!({
                    "id": id, "name": object["name"], "kind": data["kind"], "found": found,
                    "light": whole(&data["light"]), "lit": data["lit"] != json!(false),
                }));
            }
        }
        (ground, improvised)
    }

    /// Labels for what a reply has already named. Not a menu of actions.
    fn tracked(
        &self,
        scene: &Value,
        places: &[Value],
        ground: &[Value],
        improvised: &[Value],
        known: &[String],
    ) -> Vec<Value> {
        let noted = ids(&scene["noted"]);
        let named = |rows: &[Value], kind: &str| -> Vec<Value> {
            rows.iter()
                .filter(|row| has(&noted, &raw_text(&row["id"])))
                .map(|row| json!({"id": row["id"], "name": row["name"], "kind": kind}))
                .collect()
        };
        let mut out = named(places, "place");
        out.extend(named(ground, "item"));
        out.extend(named(improvised, "item"));
        let ways = ids(&self.data(&self.here())["exits"]);
        out.extend(
            ways.iter()
                .filter(|to| has(known, to))
                .filter_map(|to| self.by_id(to))
                .map(|to| json!({"id": to["id"], "name": to["name"], "kind": "way"})),
        );
        out
    }

    fn foe_rows(&self, who: &str) -> Vec<Value> {
        self.foes_here()
            .into_iter()
            .map(|foe| {
                let data = &foe["data"];
                let mut row = json!({
                    "id": foe["id"], "name": foe["name"], "hp": data["hp"],
                    "max_hp": data.get("max_hp").unwrap_or(&data["hp"]), "ac": data["ac"],
                    "to_hit": data.get("to_hit").cloned().unwrap_or(json!(0)),
                    "damage": data["damage"], "resist": map(&data["resist"]),
                    "vuln": map(&data["vuln"]), "conditions": list(&data["conditions"]),
                    "tier": if truthy(&data["tier"]) { data["tier"].clone() } else { Value::Null },
                    "template": raw_text(&data["template"]), "art": raw_text(&data["art"]),
                    "text": raw_text(&data["journal"]),
                });
                let named = |key: &str, first: &str| -> Vec<Value> {
                    rows(&data[key])
                        .iter()
                        .filter(|attack| attack.is_object())
                        .map(|attack| {
                            json!({first: attack[first], "name": attack["name"],
                                   "damage": attack["damage"]})
                        })
                        .collect()
                };
                if !rows(&data["attack_table"]).is_empty() {
                    row["attack_table"] = json!(named("attack_table", "band"));
                }
                if !rows(&data["attacks"]).is_empty() {
                    row["attacks"] = json!(named("attacks", "id"));
                    if data["attack_choice"].is_object() {
                        row["attack_choice"] = data["attack_choice"].clone();
                    }
                }
                let marks = self.known_marks(who, &raw_text(&foe["id"]));
                if !marks.is_empty() && data["weak_points"].is_array() {
                    row["weak_points"] = rows(&data["weak_points"])
                        .iter()
                        .filter(|point| point.is_object())
                        .filter(|point| {
                            let key = if truthy(&point["id"]) { "id" } else { "name" };
                            has(&marks, &text(&point[key]))
                        })
                        .map(|point| {
                            json!({"id": point["id"], "name": point["name"], "hint": point["hint"]})
                        })
                        .collect();
                }
                row
            })
            .collect()
    }

    fn sheet(&self, who: &str) -> Value {
        let data = self.data(who);
        let rules = &self.profile["rules"];
        let mut out = Map::new();
        let mut put = |key: &str, value: Value| {
            out.insert(key.into(), value);
        };
        put("id", json!(who));
        put("name", self.campaign["entities"][who]["name"].clone());
        put("hp", data["hp"].clone());
        put("max_hp", data.get("max_hp").unwrap_or(&data["hp"]).clone());
        for key in AS_SAVED {
            put(key, data[*key].clone());
        }
        for key in WORDS {
            put(key, json!(raw_text(&data[*key])));
        }
        for key in LISTS {
            put(key, list(&data[*key]));
        }
        for key in TABLES {
            put(key, map(&data[*key]));
        }
        put("sheet", self.profile["sheet"].clone());
        put("level", json!(number(&data["level"], 1)));
        put("face_points", json!(whole(&data["face_points"])));
        put("dice_unlocked", json!(number(&data["dice_unlocked"], 2)));
        for key in ["vitals_chosen", "dice_chosen"] {
            put(key, json!(truthy(&data[key])));
        }
        put(
            "sheet_chosen",
            json!(data.get("sheet_chosen").is_none_or(truthy)),
        );
        let dice = self.profile["sheet"] == "dice";
        if dice {
            put("stats", super::pool::points(&data["dice"]));
        }
        let budget = dice.then(|| self.vitals_budget(who));
        put("vitals_budget", json!(budget));
        put(
            "vitals_per_level",
            rules.get("vitals_per_level").cloned().unwrap_or(json!(5)),
        );
        let work = either(raw_text(&data["occupation"]), raw_text(&data["background"]));
        put("occupation", json!(work));
        put(
            "abilities",
            map(if truthy(&data["modifiers"]) {
                &data["modifiers"]
            } else {
                &data["abilities"]
            }),
        );
        put(
            "powers",
            if data["powers"].is_array() || !truthy(&data["powers"]) {
                list(&data["powers"])
            } else {
                json!([raw_text(&data["powers"])])
            },
        );
        put("dead", json!(has(&ids(&data["conditions"]), "dead")));
        put("portrait", json!(portrait(&data["portrait"])));
        put("hands", json!(self.hand_rows(who)));
        put("round", json!(whole(&data["round_token"])));
        let details: Map<String, Value> = DETAILS
            .iter()
            .filter(|key| match &data[**key] {
                Value::Null => false,
                Value::String(text) => !text.is_empty(),
                Value::Array(rows) => !rows.is_empty(),
                Value::Object(map) => !map.is_empty(),
                _ => true,
            })
            .map(|key| (key.to_string(), data[*key].clone()))
            .collect();
        put("details", Value::Object(details));
        Value::Object(out)
    }
}
