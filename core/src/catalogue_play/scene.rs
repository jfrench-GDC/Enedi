//! Looking around a place, moving through it and handling what is there.

use serde_json::{json, Value};

use super::gate::{heard, won, Bands, EXCESS_CAP};
use super::journal::Moment;
use super::pool::{cost_of, cost_shown};
use super::pool_cards::poured;
use super::rolls::add_word;
use super::table::{refuse, Play, Table};
use super::value::*;

fn aliased(verb: &str) -> &str {
    match verb {
        "study" => "study_mark",
        "recall" => "recall_mark",
        "resolve" => "resolve_pending",
        verb => verb,
    }
}

fn pocketed_name(found: &[Value]) -> String {
    let names: Vec<String> = found.iter().map(|row| raw_text(&row["name"])).collect();
    let named = names.join(", ");
    let low = named.to_lowercase();
    let bare = found.len() == 1
        && !named.contains('\'')
        && !["a ", "an ", "the "]
            .iter()
            .any(|word| low.starts_with(word));
    if bare {
        format!("a {named}")
    } else {
        named
    }
}

/// An authored sound: a file, with how loud it plays when the author said so.
pub(crate) fn sound(map: &Value, key: &str) -> Option<Value> {
    sound_ref(&map[key])
}

pub(crate) fn sound_ref(raw: &Value) -> Option<Value> {
    if !raw.is_object() {
        let file = text(raw);
        return (!file.is_empty()).then(|| json!({"file": file}));
    }
    let file = either(raw_text(&raw["file"]), raw_text(&raw["name"]))
        .trim()
        .to_string();
    if file.is_empty() {
        return None;
    }
    let mut out = json!({"file": file});
    let gain = raw["gain"].as_f64().or_else(|| {
        raw["gain"]
            .as_str()
            .and_then(|gain| gain.trim().parse().ok())
    });
    if let Some(gain) = gain {
        out["gain"] = json!(gain.clamp(0.0, 1.0));
    }
    Some(out)
}

pub(super) fn line(feature: &Value, key: &str, fallback: String) -> String {
    either(text(&feature["prose"][key]), fallback)
}

impl Table {
    // -- fights hold some actions back -----------------------------------------

    /// The foes that keep an actor in a fight.
    pub fn fighting(&self, who: &str) -> Vec<Value> {
        let pending = &self.data(who)["pending_attack"];
        if truthy(pending) {
            return vec![json!({
                "id": raw_text(&pending["attacker"]),
                "name": either(raw_text(&pending["attacker_name"]), "a foe"),
            })];
        }
        if !truthy(&self.scene(who)["threat"]) {
            return Vec::new();
        }
        self.foes_here()
            .into_iter()
            .map(|foe| json!({"id": foe["id"], "name": foe["name"]}))
            .collect()
    }

    /// Which actions wait for quiet, by the rules and then by the scenario.
    pub(super) fn verb_phases(&self, who: &str) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for table in [
            &self.profile["rules"]["verb_phase"],
            &self.data(who)["verb_phase"],
        ] {
            for (name, phase) in table.as_object().into_iter().flatten() {
                let (name, phase) = (aliased(name.trim()), text(phase).to_lowercase());
                if name.is_empty() || !matches!(phase.as_str(), "combat" | "noncombat" | "either") {
                    continue;
                }
                match out.iter_mut().find(|(known, _)| known == name) {
                    Some(row) => row.1 = phase,
                    None => out.push((name.into(), phase)),
                }
            }
        }
        out
    }

    fn held_until_quiet(&self, who: &str, verb: &str) -> bool {
        let verb = aliased(verb);
        self.verb_phases(who)
            .iter()
            .any(|(name, phase)| name == verb && phase == "noncombat")
    }

    pub fn require_quiet(&self, who: &str, verb: &str) -> Play<()> {
        let Some(entity) = self.find(who).filter(|entity| entity["kind"] == "pc") else {
            return Ok(());
        };
        let id = raw_text(&entity["id"]);
        if !self.held_until_quiet(&id, verb) {
            return Ok(());
        }
        let foes = self.fighting(&id);
        if foes.is_empty() {
            return Ok(());
        }
        refuse(Self::held_by(&id, &foes).trim_end_matches('.').to_string())
    }

    /// What a fight says to someone it holds back.
    pub(super) fn held_by(id: &str, foes: &[Value]) -> String {
        let names: Vec<String> = foes
            .iter()
            .map(|foe| raw_text(&foe["name"]))
            .filter(|name| !name.is_empty())
            .map(|name| {
                if name.to_lowercase().starts_with("the ") {
                    name
                } else {
                    format!("the {name}")
                }
            })
            .collect();
        let mut held = match names.as_slice() {
            [] => "the fight is on".to_string(),
            [one] => format!("{one} is on you"),
            [most @ .., last] => format!("{} and {last} are on you", most.join(", ")),
        };
        if id != "pc" {
            held = held.replace(" on you", &format!(" on {}", quoted(id)));
        }
        format!("Not while {held}.")
    }

    /// A scene becomes a fight, and every player sees who is in it.
    pub fn raise_threat(&mut self, who: &str) {
        let round = self
            .first_pc()
            .map_or(0, |pc| whole(&self.data(&pc)["round_token"]));
        let scene = self.scene_mut(who);
        if !truthy(&scene["threat"]) {
            scene["combat_round"] = json!(1);
            // Appearing and striking are not the same moment.
            scene["attack_from_round"] = json!(round + 1);
        } else if whole(&scene["combat_round"]) == 0 {
            scene["combat_round"] = json!(1);
        }
        scene["threat"] = json!(true);
        for pc in self.ids_of("pc") {
            self.see_foes(&pc);
        }
    }

    /// A fight with nobody left standing is over.
    pub fn settle_threat(&mut self) {
        let Some(pc) = self.first_pc() else { return };
        if !truthy(&self.scene(&pc)["threat"]) || !self.foes_here().is_empty() {
            return;
        }
        let scene = self.scene_mut(&pc);
        scene["threat"] = json!(false);
        if let Some(scene) = scene.as_object_mut() {
            scene.shift_remove("combat_round");
        }
        self.reset_reactions(&pc);
        if self.pooled() {
            let here = self.here();
            let boss = self.of_kind("enemy").any(|foe| {
                foe["data"]["location"] == here.as_str()
                    && raw_text(&foe["data"]["tier"]).to_lowercase() == "boss"
            });
            self.award_faces(&pc, if boss { 2 } else { 1 }, "combat");
            self.finish_case(&pc);
        }
    }

    pub fn foes_block_exit(&mut self, who: &str) -> bool {
        if truthy(&self.data(who)["pending_attack"]) {
            return true;
        }
        self.settle_threat();
        truthy(&self.scene(who)["threat"]) && !self.foes_here().is_empty()
    }

    fn staged_foes(&self) -> Vec<&Value> {
        self.foes_here()
            .into_iter()
            .filter(|foe| truthy(&foe["data"]["encounter"]))
            .collect()
    }

    /// How the waiting encounter shows itself.
    pub fn appearance(&self) -> String {
        let mut said = Vec::new();
        let mut heard: Vec<String> = Vec::new();
        for foe in self.staged_foes() {
            let trigger = text(&foe["data"]["trigger"]);
            let trigger = trigger.trim_end_matches('.');
            let key = trigger.to_lowercase();
            if !trigger.is_empty() && !has(&heard, &key) {
                heard.push(key);
                said.push(format!("{}.", capitalised(trigger)));
            }
            said.push(format!("{} is here, in the fog.", raw_text(&foe["name"])));
            let note = text(&foe["data"]["journal"]);
            if !note.is_empty() {
                said.push(if sentence_end(&note) {
                    note
                } else {
                    note + "."
                });
            }
        }
        said.join(" ")
    }

    /// An encounter staged where the actor stands begins. Returns what they see.
    pub fn wake_here(&mut self, who: &str) -> String {
        let Some(who) = self.find(who).map(|entity| raw_text(&entity["id"])) else {
            return String::new();
        };
        if self.staged_foes().is_empty() {
            return String::new();
        }
        let woken = truthy(&self.scene(&who)["threat"]);
        self.scene_mut(&who);
        if woken {
            return String::new();
        }
        self.raise_threat(&who);
        if self.campaign["entities"][who.as_str()]["kind"] == "pc" {
            self.see_foes(&who);
        }
        self.settle();
        self.appearance()
    }

    // -- what a place shows ----------------------------------------------------

    /// Something still on this feature keeps it shut.
    fn blocker(&self, who: &str, feature: &Value) -> Option<&Value> {
        let wanted = text(&feature["blocked_by"]);
        if wanted.is_empty() {
            return None;
        }
        let object = self.by_id(&wanted).or_else(|| self.object(&wanted))?;
        let id = raw_text(&object["id"]);
        let data = &object["data"];
        if truthy(&data["held_by"])
            || self.carried(who, &id).is_some()
            || has(&self.hands(who), &id)
        {
            return None;
        }
        let feature = raw_text(&feature["id"]);
        let on = raw_text(&data["feature"]);
        let place = either(raw_text(&data["at"]), raw_text(&data["location"]));
        let here = self.here();
        let stays = (on == feature && (place.is_empty() || place == here || place == feature))
            || ((on.is_empty() || on == feature)
                && self
                    .objects_here()
                    .any(|object| object["id"] == id.as_str()));
        stays.then_some(object)
    }

    pub fn feature_text(&self, feature: &Value, who: &str) -> String {
        let clear = text(&feature["text_unblocked"]);
        if !clear.is_empty()
            && truthy(&feature["blocked_by"])
            && self.blocker(who, feature).is_none()
        {
            return clear;
        }
        either(raw_text(&feature["text"]), raw_text(&feature["name"]))
            .trim()
            .into()
    }

    /// What stands openly beside the actor, without a check.
    pub fn reveal_adjacent(&mut self, who: &str, place: &str) -> Value {
        let known = self.by_id(place).is_some();
        let present = self.features_at(place);
        let npcs: Vec<Value> = self
            .of_kind("npc")
            .filter(|npc| npc["data"]["location"] == place)
            .map(|npc| npc["name"].clone())
            .collect();
        let scene = self.scene_mut(who);
        if !known {
            return json!({"features": [], "objects": [], "npcs": []});
        }
        let mut seen: Vec<String> = ids(&scene["features"])
            .into_iter()
            .filter(|id| present.iter().any(|feature| feature["id"] == id.as_str()))
            .collect();
        for feature in &present {
            let id = raw_text(&feature["id"]);
            if !id.is_empty() && !truthy(&feature["hidden"]) && !has(&seen, &id) {
                seen.push(id);
            }
        }
        scene["features"] = json!(seen);
        let all = present
            .iter()
            .all(|feature| has(&seen, &raw_text(&feature["id"])));
        scene["sight"] = json!(if all {
            "all"
        } else if seen.is_empty() {
            "none"
        } else {
            "partial"
        });
        scene["npcs"] = json!(npcs);
        json!({"features": seen, "objects": [], "npcs": npcs})
    }

    fn in_the_open(&self, who: &str) -> Vec<Value> {
        let scene = self.scene(who);
        let revealed = ids(&scene["revealed"]);
        let seen = ids(&scene["features"]);
        self.objects_here()
            .filter(|object| {
                let data = &object["data"];
                let feature = raw_text(&data["feature"]);
                !truthy(&data["tucked"])
                    && !has(&revealed, &raw_text(&object["id"]))
                    && (feature.is_empty() || has(&seen, &feature))
            })
            .cloned()
            .collect()
    }

    pub fn needs_glance(&self, who: &str) -> bool {
        !truthy(&self.scene(who)["glanced"])
            && self
                .in_the_open(who)
                .iter()
                .any(|object| !truthy(&object["data"]["improvised"]))
    }

    pub fn glance(&mut self, who: &str) -> Play<Value> {
        self.require_quiet(who, "glance")?;
        let who = self.resolve(who)?;
        self.require_alive(&who)?;
        self.scene_mut(&who);
        let mut found = self.in_the_open(&who);
        let scene = self.scene_mut(&who);
        let mut revealed = ids(&scene["revealed"]);
        revealed.extend(found.iter().map(|object| raw_text(&object["id"])));
        scene["revealed"] = json!(revealed);
        scene["glanced"] = json!(true);
        if found.is_empty() {
            found = self
                .objects_here()
                .filter(|object| {
                    has(&revealed, &raw_text(&object["id"]))
                        && !truthy(&object["data"]["tucked"])
                        && !truthy(&object["data"]["improvised"])
                })
                .cloned()
                .collect();
        }
        let seen = ids(&self.scene(&who)["features"]);
        let place: Vec<String> = self
            .features_at(&self.here())
            .iter()
            .filter(|feature| has(&seen, &raw_text(&feature["id"])))
            .map(|feature| self.feature_text(feature, "pc"))
            .filter(|words| !words.is_empty())
            .map(|words| {
                if sentence_end(&words) {
                    words
                } else {
                    words + "."
                }
            })
            .collect();
        let names: Vec<String> = found.iter().map(|row| raw_text(&row["name"])).collect();
        let mut note = String::from("You look around.");
        if !place.is_empty() {
            note = format!("{note} {}", place.join(" "));
        }
        note.push(' ');
        note.push_str(&if names.is_empty() {
            "Nothing here is lying in the open.".to_string()
        } else {
            format!("Within reach: {}.", names.join(", "))
        });
        self.fact("character", &note, &[&who]);
        let found: Vec<&Value> = found.iter().map(|object| &object["id"]).collect();
        Ok(self.done(
            "glance",
            json!({"actor": who, "note": note, "found": found, "revealed": revealed}),
        ))
    }

    // -- one place, or one foe's weak points -------------------------------------

    fn weak_points(&self, foe: &str) -> Vec<Value> {
        rows(&self.data(foe)["weak_points"])
            .iter()
            .filter(|point| point.is_object())
            .cloned()
            .collect()
    }

    pub fn known_marks(&self, who: &str, foe: &str) -> Vec<String> {
        ids(&self.data(who)["known_weak_points"][foe])
            .iter()
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .collect()
    }

    pub(super) fn matched_point(&self, foe: &str, key: &str) -> Option<Value> {
        self.weak_points(foe).into_iter().find(|point| {
            let name = text(&point["name"]).to_lowercase();
            key == text(&point["id"]).to_lowercase()
                || key == name
                || ids(&point["words"])
                    .iter()
                    .any(|word| !word.trim().is_empty() && word.trim().to_lowercase() == key)
                || (!name.is_empty() && key.contains(&name))
        })
    }

    fn learn_marks(&mut self, who: &str, foe: &str, fresh: &[String]) {
        let mut have = self.known_marks(who, foe);
        have.extend(fresh.iter().cloned());
        object_at(self.data_mut(who), "known_weak_points")[foe] = json!(have);
    }

    fn examine_foe(&mut self, who: &str, key: &str) -> Option<Value> {
        if key.is_empty() {
            return None;
        }
        let foes: Vec<(String, String)> = self
            .foes_near(who)
            .into_iter()
            .map(|foe| (raw_text(&foe["id"]), raw_text(&foe["name"])))
            .filter(|(id, _)| !self.weak_points(id).is_empty())
            .collect();
        let mut target = None;
        for (id, name) in &foes {
            let low = name.to_lowercase();
            if key == id.to_lowercase() || low.contains(key) || key.contains(&low) {
                target = Some((id.clone(), name.clone(), None));
                break;
            }
            if let Some(point) = self.matched_point(id, key) {
                target = Some((id.clone(), name.clone(), Some(point)));
                break;
            }
        }
        const MARKS: &[&str] = &[
            "weak point",
            "weak points",
            "weak-point",
            "weak-points",
            "mark",
            "marks",
            "seal",
            "eye",
        ];
        if target.is_none() && MARKS.contains(&key) {
            if let [(id, name)] = foes.as_slice() {
                target = Some((id.clone(), name.clone(), None));
            }
        }
        let (foe, name, point) = target?;
        let label = |point: &Value| {
            either(raw_text(&point["name"]), raw_text(&point["id"]))
                .trim()
                .to_string()
        };
        let mark_id = |point: &Value| {
            either(raw_text(&point["id"]), raw_text(&point["name"]))
                .trim()
                .to_string()
        };
        let known = self.known_marks(who, &foe);
        if let Some(point) = point {
            let id = mark_id(&point);
            let mark = either(raw_text(&point["name"]), id.as_str());
            let hint = either(raw_text(&point["hint"]), raw_text(&point["name"]));
            let hint = hint.trim();
            let fresh = !has(&known, &id);
            let mut note = if fresh {
                format!("{name} — you mark the {mark}.")
            } else {
                format!("You study the {mark}.")
            };
            if !hint.is_empty() {
                note = format!("{note} {hint}");
            }
            if fresh {
                self.learn_marks(who, &foe, std::slice::from_ref(&id));
                self.fact("character", &note, &[who]);
                self.results.push(json!({
                    "kind": "intel", "actor": who, "foe": foe, "line": note, "weak_points": [id],
                }));
            }
            return Some(self.done(
                "examine",
                json!({"actor": who, "feature": id, "foe": foe, "note": note, "found": [],
                       "weak_points": [id], "opened": true}),
            ));
        }
        let points = self.weak_points(&foe);
        let fresh: Vec<&Value> = points
            .iter()
            .filter(|point| {
                let id = mark_id(point);
                !id.is_empty() && !has(&known, &id)
            })
            .collect();
        let fresh_ids: Vec<String> = fresh.iter().map(|point| mark_id(point)).collect();
        let names: Vec<String> = fresh.iter().map(|point| label(point)).collect();
        let hints: Vec<String> = fresh
            .iter()
            .map(|point| text(&point["hint"]))
            .filter(|hint| !hint.is_empty())
            .collect();
        let note = if fresh.is_empty() {
            let marked: Vec<String> = points
                .iter()
                .filter(|point| has(&known, &mark_id(point)))
                .map(|point| either(raw_text(&point["name"]), mark_id(point)))
                .collect();
            if known.is_empty() {
                format!("You study {name}, but no soft mark shows yet.")
            } else {
                format!("You already marked {name}: {}.", marked.join(", "))
            }
        } else {
            self.learn_marks(who, &foe, &fresh_ids);
            let mut intel = format!("{name} — you mark the {}.", names.join(", "));
            for point in &fresh {
                let hint = either(raw_text(&point["hint"]), raw_text(&point["name"]));
                if !hint.trim().is_empty() {
                    intel = format!("{intel} {}", hint.trim());
                }
            }
            self.fact("character", &intel, &[who]);
            self.results.push(json!({
                "kind": "intel", "actor": who, "foe": foe, "line": intel, "weak_points": fresh_ids,
            }));
            let mut note = format!(
                "You study {name}. Soft marks show through the armour: {}.",
                names.join(", ")
            );
            for hint in &hints {
                note = format!("{note} {hint}");
            }
            note
        };
        self.fact("character", &note, &[who]);
        Some(self.done(
            "examine",
            json!({"actor": who, "feature": foe, "foe": foe, "note": note, "found": [],
                   "weak_points": fresh_ids, "opened": true}),
        ))
    }

    pub fn examine(&mut self, who: &str, feature: &str) -> Play<Value> {
        self.require_quiet(who, "examine")?;
        let who = self.resolve(who)?;
        self.require_alive(&who)?;
        self.scene_mut(&who);
        let key = feature.trim().to_lowercase();
        if let Some(done) = self.examine_foe(&who, &key) {
            return Ok(done);
        }
        let here = self.here();
        let Some(feature) = self.features_at(&here).into_iter().find(|feature| {
            !key.is_empty()
                && (raw_text(&feature["id"]).to_lowercase() == key
                    || raw_text(&feature["name"]).to_lowercase() == key
                    || ids(&feature["words"])
                        .iter()
                        .any(|word| word.to_lowercase() == key))
        }) else {
            return refuse("there is no such place");
        };
        let id = raw_text(&feature["id"]);
        let scene = self.scene(&who);
        if !has(&ids(&scene["features"]), &id) {
            return refuse("you have not made that out");
        }
        let mut examined = ids(&scene["examined"]);
        let mut revealed = ids(&scene["revealed"]);
        let opened = has(&examined, &id);
        let name = either(raw_text(&feature["name"]), "it");
        if !opened {
            self.require_open(&who, &feature, &name)?;
        }
        let (check, cost) = (&feature["check"], cost_of(&feature["cost"]));
        let mut gate = Value::Null;
        if !opened {
            let named = either(id.clone(), name.as_str());
            self.pay(&who, &named, "examine", &cost)?;
            if truthy(check) && check.is_object() {
                gate = self.forced(&who, &feature, &name, &cost)?;
                if !won(&gate) {
                    return Ok(self.stayed_shut(&who, &feature, &name, &cost, gate));
                }
                self.award_faces(&who, 1, "examine");
            }
        }
        let mut found = Vec::new();
        if !opened {
            examined.push(id.clone());
            found = self
                .objects_here()
                .filter(|object| {
                    object["data"]["feature"] == feature["id"]
                        && truthy(&object["data"]["tucked"])
                        && !has(&revealed, &raw_text(&object["id"]))
                })
                .cloned()
                .collect();
            revealed.extend(found.iter().map(|object| raw_text(&object["id"])));
        }
        let scene = self.scene_mut(&who);
        scene["examined"] = json!(examined);
        scene["revealed"] = json!(revealed);
        let nothing = format!("Nothing else is at {}.", raw_text(&feature["name"]));
        let mut note = if !found.is_empty() {
            let open = line(
                &feature,
                "open",
                format!("You look closer at {}.", raw_text(&feature["name"])),
            );
            format!("{} Inside is {}.", open.trim_end(), pocketed_name(&found))
        } else if opened {
            nothing
        } else {
            line(&feature, "open", nothing)
        };
        self.place_teaches(&who, &id, &mut note);
        let beat = &feature["on_examine"];
        let mut sanity = 0;
        let mut woke = String::new();
        if truthy(beat) && !opened {
            let authored = text(&beat["note"]);
            if !authored.is_empty() {
                note = if found.is_empty() {
                    authored
                } else {
                    format!("{authored} {note}")
                };
            }
            sanity = whole(&beat["sanity"]);
            if sanity != 0 {
                self.change_sanity(&who, sanity, &format!("examine {id}"))?;
            }
            let encounter = text(&beat["wake_encounter"]);
            if !encounter.is_empty() {
                for foe in self.ids_of("enemy") {
                    if self.by_id(&foe).is_some_and(Self::alive)
                        && self.data(&foe)["encounter"] == encounter.as_str()
                    {
                        self.data_mut(&foe)["location"] = json!(here);
                    }
                }
                self.raise_threat(&who);
                // The threat is already up, so nothing more announces itself.
                woke = either(
                    self.wake_here(&who),
                    format!(
                        "Something from the {} is here.",
                        either(raw_text(&feature["name"]), "place")
                    ),
                );
                if !note.contains(&woke) {
                    note = format!("{} {woke}", note.trim_end()).trim().into();
                }
            }
        }
        self.fact("character", &note, &[&who]);
        let found: Vec<&Value> = found.iter().map(|object| &object["id"]).collect();
        let mut payload = json!({"actor": who, "feature": id, "note": note, "found": found,
                                 "revealed": revealed, "opened": true});
        if !opened && !cost.is_empty() {
            payload["cost"] = cost_shown(&cost);
        }
        if let Some(sound) = sound(&feature["sounds"], "open").filter(|_| !opened) {
            payload["sfx"] = sound;
        }
        if !gate.is_null() {
            payload["gate"] = gate;
        }
        if sanity != 0 {
            payload["sanity"] = json!(sanity);
        }
        if !woke.is_empty() {
            payload["wake"] = json!(woke);
            self.see_foes(&who);
        }
        self.unlock(&who, &Moment::new("examine", &id));
        Ok(self.done("examine", payload))
    }

    /// Throw for a place that does not open by itself.
    fn forced(
        &mut self,
        who: &str,
        feature: &Value,
        name: &str,
        cost: &[(String, i64)],
    ) -> Play<Value> {
        let (id, called) = (raw_text(&feature["id"]), raw_text(&feature["name"]));
        let purpose = format!("open {}", either(called, id.as_str()));
        let gate = self.checked(who, &feature["check"], cost, 0, &purpose)?;
        let word = rows(&feature["words"])
            .first()
            .map_or(String::new(), raw_text);
        let word = either(either(word, id), name);
        let sounds = &feature["sounds"];
        Ok(Bands {
            action: format!("Opening the {word}"),
            success: line(feature, "open", format!("You get the {name} open.")),
            partial: line(
                feature,
                "partial",
                format!("The {name} shifts, but it does not open."),
            ),
            fail: line(feature, "fail", format!("You cannot get the {name} open.")),
            sounds: ["open", "partial", "fail"].map(|key| sound(sounds, key)),
        }
        .on(gate))
    }

    fn stayed_shut(
        &mut self,
        who: &str,
        feature: &Value,
        name: &str,
        cost: &[(String, i64)],
        gate: Value,
    ) -> Value {
        let note = if gate["outcome"] == "partial" {
            let near = format!("The {name} shifts, but it does not open. You can try again.");
            line(feature, "partial", near)
        } else {
            line(feature, "fail", format!("You cannot get the {name} open."))
        };
        self.fact("character", &note, &[who]);
        let mut told = json!({
            "actor": who, "feature": feature["id"], "note": note, "found": [],
            "revealed": ids(&self.scene(who)["revealed"]), "opened": false,
        });
        if !cost.is_empty() {
            told["cost"] = cost_shown(cost);
        }
        if let Some(sound) = heard(&gate) {
            told["sfx"] = sound;
        }
        told["gate"] = gate;
        self.done("examine", told)
    }

    /// Spend a face to find what a place, or a foe in it, is hiding.
    pub fn look(&mut self, actor: &str) -> Play<Value> {
        self.require_quiet(actor, "look")?;
        let who = &self.resolve(actor)?;
        self.require_alive(who)?;
        self.scene_mut(who);
        if self.captain_state(who).as_deref() == Some("escaped") {
            return refuse("the boat has already left the dock");
        }
        let here = self.here();
        let place = self
            .by_id(&here)
            .map_or("here".into(), |place| raw_text(&place["name"]));
        let cost = [("Vision".to_string(), 1)];
        if whole(&self.data(who)["pool"]["Vision"]) < 1 {
            return Self::cannot_afford(actor, &place, "look", &["Vision".into()]);
        }
        self.pay(who, &place, "look", &cost)?;
        let check = json!({"ability": "Vision", "dc": 12, "tag": "perception", "partial": 3});
        let gate = self.checked(who, &check, &cost, 0, &format!("look around {place}"))?;
        let outcome = raw_text(&gate["outcome"]);
        // What lies in the open is seen now, whatever else is not.
        let mut revealed = ids(&self.scene(who)["revealed"]);
        revealed.extend(self.in_the_open(who).iter().map(|row| raw_text(&row["id"])));
        let mut seen = ids(&self.scene(who)["features"]);
        let features = self.features_at(&here);
        let mut places: Vec<&Value> = features
            .iter()
            .filter(|feature| !has(&seen, &raw_text(&feature["id"])))
            .collect();
        let hidden = places.len();
        let most = match outcome.as_str() {
            "success" | "crit" => usize::MAX,
            "partial" => 1,
            _ => 0,
        };
        places.truncate(most);
        seen.extend(places.iter().map(|feature| raw_text(&feature["id"])));
        let found: Vec<String> = self
            .objects_here()
            .filter(|object| {
                let feature = raw_text(&object["data"]["feature"]);
                !truthy(&object["data"]["tucked"])
                    && !has(&revealed, &raw_text(&object["id"]))
                    && !feature.is_empty()
                    && has(&seen, &feature)
            })
            .map(|object| raw_text(&object["id"]))
            .collect();
        revealed.extend(found.iter().cloned());
        let scene = self.scene_mut(who);
        scene["glanced"] = json!(true);
        scene["features"] = json!(seen);
        scene["revealed"] = json!(revealed);
        scene["look"] = json!(outcome);
        scene["sight"] = json!(if hidden == places.len() {
            "all"
        } else if seen.is_empty() {
            "none"
        } else {
            "partial"
        });
        let mut marks: Vec<Value> = Vec::new();
        for foe in self
            .foes_near(who)
            .iter()
            .map(|foe| raw_text(&foe["id"]))
            .collect::<Vec<_>>()
        {
            let left = most.saturating_sub(marks.len());
            marks.extend(self.find_marks(who, &foe, left));
        }
        let label = |point: &Value| {
            either(raw_text(&point["name"]), raw_text(&point["id"]))
                .trim()
                .to_string()
        };
        let nothing = "You look harder, but see nothing you had not already made out.";
        let note = if most == 0 {
            "You search the fog and it stays shut. What it hides stays hidden, but what is \
             plainly here is still here."
                .to_string()
        } else if places.is_empty() && marks.is_empty() {
            nothing.to_string()
        } else if outcome == "partial" {
            match places.first() {
                None => format!(
                    "You catch one soft mark on the thing before you: the {}. The rest of its \
                     armour stays sealed.",
                    either(raw_text(&marks[0]["name"]), "a weak point")
                ),
                Some(place) => format!(
                    "The fog thins in one place. You can just make out {}. The rest stays hidden.",
                    either(raw_text(&place["name"]), "something")
                ),
            }
        } else {
            let names: Vec<String> = features
                .iter()
                .filter(|feature| has(&seen, &raw_text(&feature["id"])))
                .map(|feature| raw_text(&feature["name"]))
                .collect();
            let mut said = Vec::new();
            if !names.is_empty() {
                said.push(format!(
                    "You can see {}. Only what is out in the open is within reach.",
                    names.join(", ")
                ));
            }
            if !marks.is_empty() {
                let marks: Vec<String> = marks.iter().map(label).collect();
                said.push(format!("On the beast you mark: {}.", marks.join(", ")));
            }
            either(said.join(" "), nothing)
        };
        self.fact("character", &note, &[who]);
        if won(&gate) {
            self.award_faces(who, 1, "look");
        }
        let gate = Bands {
            action: "Looking harder".into(),
            success: "You pierce the fog and make out what was hidden.".into(),
            partial: "The fog thins in one place; the rest stays hidden.".into(),
            fail: "You search the fog and it stays shut. What it hides stays hidden.".into(),
            ..Bands::default()
        }
        .on(gate);
        let marks: Vec<String> = marks
            .iter()
            .map(|point| either(raw_text(&point["id"]), raw_text(&point["name"])))
            .collect();
        let places: Vec<&Value> = places.iter().map(|feature| &feature["id"]).collect();
        let told = json!({
            "actor": who, "result": outcome, "note": note, "found": found,
            "revealed": revealed, "places": seen, "found_places": places, "weak_points": marks,
            "gate": gate, "face_points": whole(&self.data(who)["face_points"]),
        });
        Ok(self.done("look", told))
    }

    /// Learn up to `most` marks of a foe. Returns the new ones.
    fn find_marks(&mut self, who: &str, foe: &str, most: usize) -> Vec<Value> {
        let known = self.known_marks(who, foe);
        let id = |point: &Value| {
            either(raw_text(&point["id"]), raw_text(&point["name"]))
                .trim()
                .to_string()
        };
        let mut fresh = self.weak_points(foe);
        if fresh.is_empty() || most == 0 {
            return Vec::new();
        }
        object_at(self.data_mut(who), "known_weak_points");
        fresh.retain(|point| !id(point).is_empty() && !has(&known, &id(point)));
        fresh.truncate(most);
        if fresh.is_empty() {
            return fresh;
        }
        let found: Vec<String> = fresh.iter().map(id).collect();
        self.learn_marks(who, foe, &found);
        let names: Vec<String> = fresh
            .iter()
            .map(|point| either(raw_text(&point["name"]), raw_text(&point["id"])))
            .collect();
        let mut line = format!("{} — you mark the {}.", self.name(foe), names.join(", "));
        for point in &fresh {
            let hint = either(raw_text(&point["hint"]), raw_text(&point["name"]));
            if !hint.trim().is_empty() {
                line = format!("{line} {}", hint.trim());
            }
        }
        self.fact("character", &line, &[who]);
        self.results.push(json!({
            "kind": "intel", "actor": who, "foe": foe, "line": line, "weak_points": found,
        }));
        fresh
    }

    fn require_open(&mut self, who: &str, feature: &Value, name: &str) -> Play<()> {
        let blocked = |kind: &str, reason: &str, table: &Table| {
            json!({"kind": kind, "place": table.campaign["current_location"],
                   "feature": feature["id"], "reason": reason, "actor": who})
        };
        if let Some(blocker) = self.blocker(who, feature) {
            let reason = format!("you need to take the {} first", raw_text(&blocker["name"]));
            let payload = blocked("examine_blocked_by", &reason, self);
            self.event("blocked", payload);
            return refuse(reason);
        }
        let tool = text(&feature["requires_item"]);
        if !tool.is_empty() && self.carried(who, &tool).is_none() {
            let tool = self
                .by_id(&tool)
                .map_or(tool.clone(), |entity| raw_text(&entity["name"]));
            let reason = format!("you need {tool} to open the {name}");
            let payload = blocked("examine_requires_item", &reason, self);
            self.event("blocked", payload);
            return refuse(reason);
        }
        Ok(())
    }

    /// Move an actor's Sanity between nothing and their most.
    pub fn change_sanity(&mut self, who: &str, by: i64, reason: &str) -> Play<i64> {
        let data = self.data(who);
        let old = whole(&data["sanity"]);
        if by > 0 && has(&ids(&data["conditions"]), "dead") {
            return Ok(old);
        }
        let most = whole(&data["max_sanity"]);
        let mut new = (old + by).max(0);
        if most != 0 {
            new = new.min(most);
        }
        self.sanity_written(who, new, reason)?;
        Ok(new)
    }

    /// Put down a Sanity that is already worked out.
    pub(super) fn sanity_written(&mut self, who: &str, new: i64, reason: &str) -> Play<()> {
        let data = self.data(who);
        let old = whole(&data["sanity"]);
        let most = super::rolls::whole_or(&data["max_sanity"], i64::MAX);
        let new = new.max(0).min(most);
        if new == old {
            return Ok(());
        }
        self.data_mut(who)["sanity"] = json!(new);
        self.event(
            "sanity",
            json!({"entity": who, "from": old, "to": new, "reason": reason}),
        );
        if new < old {
            self.stat_fell(who, "sanity", new)?;
        }
        self.results.push(
            json!({"kind": "sanity", "actor": who, "from": old, "to": new, "reason": reason}),
        );
        if new < old {
            self.harmed(who, "sanity", new)?;
        }
        Ok(())
    }

    // -- pages -------------------------------------------------------------------

    pub fn page(object: &Value) -> String {
        either(
            text(&object["data"]["text"]),
            text(&object["data"]["found"]),
        )
    }

    pub fn unread(&self, who: &str, object: &Value) -> bool {
        let kind = text(&object["data"]["kind"]).to_lowercase();
        !Self::page(object).is_empty()
            && matches!(
                kind.as_str(),
                "document" | "clue" | "evidence" | "note" | "letter" | ""
            )
            && !self.knows_fact(who, &format!("clue-{}", raw_text(&object["id"])))
    }

    pub(super) fn can_read(&self, who: &str, object: &Value) -> bool {
        let id = raw_text(&object["id"]);
        let holder = raw_text(&object["data"]["held_by"]);
        self.carried(who, &id).is_some()
            || has(&self.hands(who), &id)
            || holder == who
            || holder == "pc"
            || (raw_text(&object["data"]["at"]) == self.here()
                && has(&ids(&self.scene(who)["revealed"]), &id))
    }

    pub fn read(&mut self, who: &str, item: &str) -> Play<Value> {
        self.require_quiet(who, "read")?;
        let who = self.resolve(who)?;
        self.require_alive(&who)?;
        let Some(object) = self
            .object(item)
            .filter(|object| !Self::page(object).is_empty())
            .cloned()
        else {
            return refuse("you have nothing like that to read");
        };
        if !self.can_read(&who, &object) {
            return refuse("you cannot read that yet");
        }
        let data = &object["data"];
        let id = raw_text(&object["id"]);
        let mut gate = Value::Null;
        if truthy(&data["check"]) && data["check"].is_object() {
            let purpose = format!("read {}", raw_text(&object["name"]));
            gate = self.checked(&who, &data["check"], &[], 0, &purpose)?;
            if !won(&gate) {
                let note = if gate["outcome"] == "partial" {
                    "The writing will not settle. You can try again."
                } else {
                    "You cannot make the writing out."
                };
                self.fact("character", note, &[&who]);
                let told = json!({"actor": who, "item": id, "name": object["name"], "note": note,
                                  "learned": [], "places": [], "gate": gate});
                return Ok(self.done("read", told));
            }
            self.award_faces(&who, 1, "read");
        }
        let page = Self::page(&object);
        let fact = format!("clue-{id}");
        let mut learned: Vec<String> = Vec::new();
        let at = rows(&self.campaign["facts"])
            .iter()
            .position(|row| row["id"] == fact.as_str());
        match at {
            None => {
                self.push(
                    "facts",
                    json!({"id": fact, "kind": "character", "text": page, "known_by": [who]}),
                );
                learned.push(fact);
            }
            Some(at) => {
                let known = &mut self.campaign["facts"][at]["known_by"];
                if !has(&ids(known), &who) {
                    if let Some(known) = known.as_array_mut() {
                        known.push(json!(who));
                    }
                    learned.push(fact);
                }
            }
        }
        let places = self.learn_places(&who, &ids(&data["discovers"]));
        if !learned.is_empty() {
            self.event("fact_learned", json!({"entity": who, "facts": learned}));
            self.touch(&who, &format!("evidence:{id}"), false);
        }
        let applied = self.apply_effect(&who, None, &data["effect"])?;
        learned.extend(ids(&applied["learned"]));
        self.facts_learned(&who, &learned);
        self.unlock(&who, &Moment::new("read", &id));
        let mut payload = json!({
            "actor": who, "item": id, "name": object["name"], "note": page, "text": page,
            "journal": text(&data["journal"]), "learned": learned, "places": places,
        });
        if !gate.is_null() {
            payload["gate"] = gate;
        }
        if let Some(sound) = sound(&data["sounds"], "read") {
            payload["sfx"] = sound;
        }
        Ok(self.done("read", payload))
    }

    // -- taking and talking --------------------------------------------------------

    pub fn take(&mut self, actor: &str, item: &str) -> Play<Value> {
        self.require_quiet(actor, "take")?;
        let who = self.resolve(actor)?;
        let not_here = || refuse(format!("{} is not here to take", quoted(item)));
        if self.carried(&who, item).is_some() {
            return not_here();
        }
        let Some(object) = self.object(item).cloned() else {
            return not_here();
        };
        let id = raw_text(&object["id"]);
        let name = raw_text(&object["name"]);
        let data = &object["data"];
        let holder = raw_text(&data["held_by"]);
        if !holder.is_empty() && holder != who && holder != "pc" {
            let owner = self
                .find(&holder)
                .map_or("someone".into(), |entity| raw_text(&entity["name"]));
            return refuse(format!("{name} is on {owner}'s belt"));
        }
        if data["at"] != self.campaign["current_location"] {
            return not_here();
        }
        if truthy(&data["improvised"]) {
            return refuse(format!(
                "{} is not something you can pocket; use it now",
                quoted(&name)
            ));
        }
        if (truthy(&data["tucked"]) || self.pooled())
            && !has(&ids(&self.scene(&who)["revealed"]), &id)
        {
            return not_here();
        }
        let card = json!({
            "id": id, "name": name, "kind": data["kind"], "effect": data["effect"],
            "abilities": rows(&data["abilities"]),
        });
        let pack = &mut self.data_mut(&who)["inventory"];
        if !pack.is_array() {
            *pack = json!([]);
        }
        if let Some(pack) = pack.as_array_mut() {
            pack.push(card);
        }
        let world = self.data_mut(&id);
        world["at"] = Value::Null;
        world["held_by"] = json!(who);
        self.relink_object(&id);
        self.note_item(&who, &id);
        let equipped = self.grip(&who, &id);
        let mut row = json!({"kind": "take", "actor": actor, "item": id, "name": name,
                             "rejected": false, "equipped": equipped});
        if let Some(sound) = sound(&data["sounds"], "take") {
            row["sfx"] = sound;
        }
        self.event(
            "take",
            json!({"actor": who, "item": id, "equipped": equipped}),
        );
        self.results.push(row);
        self.settle();
        Ok(
            json!({"kind": "take", "actor": actor, "item": id, "name": name,
                  "found": text(&data["found"])}),
        )
    }

    // -- ways out ------------------------------------------------------------------

    /// A place by id or name, however loosely it was written.
    pub fn place(&self, wanted: &str) -> Option<&Value> {
        let key = wanted.trim();
        if key.is_empty() {
            return None;
        }
        if let Some(place) = self.by_id(key).filter(|place| place["kind"] == "location") {
            return Some(place);
        }
        let low = key.to_lowercase();
        let places: Vec<&Value> = self.of_kind("location").collect();
        let id = |place: &Value| raw_text(&place["id"]);
        let name = |place: &Value| raw_text(&place["name"]);
        let words = place_words(key);
        places
            .iter()
            .find(|place| id(place).to_lowercase() == low || name(place).to_lowercase() == low)
            .or_else(|| {
                places.iter().find(|place| {
                    !words.is_empty()
                        && (place_words(&id(place)) == words || place_words(&name(place)) == words)
                })
            })
            .copied()
            .or_else(|| {
                let near: Vec<&&Value> = places
                    .iter()
                    .filter(|place| {
                        let own = place_words(&format!("{} {}", id(place), name(place)));
                        !words.is_empty()
                            && !own.is_empty()
                            && (words.iter().all(|word| own.contains(word))
                                || own.iter().all(|word| words.contains(word)))
                    })
                    .collect();
                // Two places that fit are not a choice this host makes.
                match near.as_slice() {
                    [one] => Some(**one),
                    _ => None,
                }
            })
    }

    fn lock(&self, place: &str, to: &str) -> Option<&Value> {
        Some(&self.data(place)["exit_locks"][to]).filter(|lock| lock.is_object() && truthy(lock))
    }

    fn branch_open(&self, branch: &Value, to: &str, who: &str) -> bool {
        let item = text(&branch["requires_item"]);
        let fact = text(&branch["requires_fact"]);
        let feature = text(&branch["requires_feature_open"]);
        let scene = self.scene(who);
        (item.is_empty() || self.carried(who, &item).is_some())
            && (fact.is_empty() || self.knows_fact(who, &fact))
            && (feature.is_empty() || has(&ids(&scene["examined"]), &feature))
            && (!truthy(&branch["requires_forced"]) || has(&ids(&scene["forced_exits"]), to))
    }

    fn unlocked(&self, lock: &Value, to: &str, who: &str) -> bool {
        let any = rows(&lock["any"]);
        if any.is_empty() {
            return self.branch_open(lock, to, who);
        }
        let mut branches = any.iter().filter(|branch| branch.is_object()).peekable();
        branches.peek().is_none() || branches.any(|branch| self.branch_open(branch, to, who))
    }

    pub(super) fn lock_refusal(&self, place: &str, to: &str, who: &str) -> Option<String> {
        let lock = self.lock(place, to)?;
        if self.unlocked(lock, to, who) {
            return None;
        }
        Some(
            either(raw_text(&lock["hint"]), "that way is barred")
                .trim()
                .into(),
        )
    }

    /// What the desk shows beside a way out that has a lock.
    pub fn lock_info(&self, to: &str, who: &str) -> Value {
        let Some(lock) = self.lock(&self.here(), to) else {
            return json!({});
        };
        let open = self.unlocked(lock, to, who);
        let mut info = json!({"locked": !open, "hint": text(&lock["hint"]), "open": open});
        let force = &lock["force"];
        if truthy(force) && force.is_object() {
            let cost = fields(&force["cost"]);
            let ability = either(
                raw_text(&force["check"]["ability"]),
                cost.keys().next().cloned().unwrap_or_default(),
            );
            let ability = ability.trim();
            let label = either(
                text(&force["label"]),
                if ability.is_empty() {
                    "Force the door".to_string()
                } else {
                    let points = cost
                        .get(ability)
                        .map_or(String::new(), |points| whole(points).to_string());
                    format!("Force ({ability} {points})")
                },
            );
            let pool = &self.data(who)["pool"];
            let affordable = cost
                .iter()
                .all(|(name, points)| whole(&pool[name.as_str()]) >= whole(points));
            info["force"] =
                json!({"cost": cost, "ability": ability, "label": label, "affordable": affordable});
        }
        info
    }

    pub fn travel(&mut self, actor: &str, wanted: &str) -> Play<Value> {
        let before = self.here();
        let known: Vec<String> = self
            .find(actor)
            .map(|entity| ids(&entity["data"]["known_places"]))
            .unwrap_or_default();
        let first = self
            .place(wanted)
            .is_some_and(|place| !has(&known, &raw_text(&place["id"])));
        let to = self.set_place(wanted)?;
        let place = self.by_id(&to).cloned().unwrap_or_default();
        let woke = self.wake_here(actor);
        let stayed = to == before;
        let words = if first && !stayed {
            text(&place["data"]["description"])
        } else {
            String::new()
        };
        Ok(json!({
            "kind": "move", "location": to, "name": place["name"], "description": words,
            "woke": if stayed { "" } else { &woke }, "stayed": stayed, "first_visit": first && !stayed,
        }))
    }

    /// Move the party through a way the place actually has.
    pub fn set_place(&mut self, wanted: &str) -> Play<String> {
        let Some(place) = self.place(wanted) else {
            return refuse(format!("there is no place called {}", quoted(wanted)));
        };
        let (to, to_name) = (raw_text(&place["id"]), raw_text(&place["name"]));
        let from = self.here();
        if to == from {
            return Ok(to);
        }
        let pc = self.first_pc();
        if let Some(pc) = &pc {
            if truthy(&self.data(pc)["pending_attack"]) {
                return refuse("a blow is still coming; resolve it before you move");
            }
            if self.foes_block_exit(pc) {
                let reason =
                    "a foe has seen you; you cannot leave while they still stand here".to_string();
                return self.blocked("foes_block_exit", &from, &to, reason);
            }
            let data = self.data(pc);
            let moved = &data["moved_round"];
            if self.pooled() && moved.is_i64() && whole(moved) == whole(&data["round_token"]) {
                return refuse("you already moved this round");
            }
        }
        if !from.is_empty() {
            let exits = ids(&self.data(&from)["exits"]);
            if !has(&exits, &to) {
                if exits.is_empty() {
                    return refuse("there is no way out of here");
                }
                let names: Vec<String> = exits
                    .iter()
                    .filter_map(|exit| self.by_id(exit))
                    .map(|exit| raw_text(&exit["name"]))
                    .collect();
                return refuse(format!(
                    "you cannot reach {to_name} from here; the ways out are {}",
                    names.join(", ")
                ));
            }
            if let Some(reason) = self.lock_refusal(&from, &to, pc.as_deref().unwrap_or_default()) {
                return self.blocked("locked_exit", &from, &to, reason);
            }
        }
        self.campaign["current_location"] = json!(to);
        let was = if from.is_empty() {
            Value::Null
        } else {
            json!(from)
        };
        self.event("move", json!({"from": was, "to": to}));
        let Some(pc) = pc else {
            return Ok(to);
        };
        self.clock_event("move", Some(&pc), json!({"from": from, "to": to}))?;
        self.learn_places(&pc, std::slice::from_ref(&to));
        let seen = self.reveal_adjacent(&pc, &to);
        let heal = self.light.entry_heal(
            &self.environment(&to),
            self.profile["rules"]["lit_entry_heal"].as_i64(),
            &self.weather(&to),
        );
        if heal > 0 {
            self.change_sanity(&pc, heal, "lit room")?;
            self.event(
                "lit_heal",
                json!({"actor": pc, "location": to, "amount": heal}),
            );
        }
        let mut arrive = json!({"actor": pc, "location": to});
        for (key, value) in fields(&seen) {
            arrive[key] = value;
        }
        self.event("arrive", arrive);
        self.arrived(&pc, &to);
        self.unlock(&pc, &Moment::new("enter", &to));
        self.see_foes(&pc);
        self.out_of_town(&pc, &to);
        if self.pooled() {
            // The walk takes a round, and the clocks of a place wait for the next throw.
            let round = self.begin_round(&pc);
            self.place_toll(&pc, round)?;
            self.data_mut(&pc)["moved_round"] = json!(round);
            self.settle();
        }
        Ok(to)
    }

    /// Spend faces to break a way open, and go through it.
    pub fn force_exit(&mut self, actor: &str, wanted: &str, spend: &Value) -> Play<Value> {
        let who = &self.resolve(actor)?;
        self.require_alive(who)?;
        self.no_blow_waiting(actor, who)?;
        if self.foes_block_exit(who) {
            return refuse(
                "a foe has seen you; you cannot force a way out while they still stand here",
            );
        }
        let Some(place) = self.place(wanted) else {
            return refuse(format!("there is no place called {}", quoted(wanted)));
        };
        let (to, name) = (raw_text(&place["id"]), raw_text(&place["name"]));
        let from = self.here();
        if self.by_id(&from).is_none() {
            return refuse("there is nowhere to force a door from");
        }
        if !has(&ids(&self.data(&from)["exits"]), &to) {
            return refuse(format!("there is no door from here to {name}"));
        }
        let lock = self.lock(&from, &to).cloned().unwrap_or_default();
        let force = &lock["force"];
        if !truthy(force) || !force.is_object() {
            return refuse("that door cannot be forced");
        }
        if self.unlocked(&lock, &to, who) {
            self.set_place(&to)?;
            let told = json!({"kind": "force_exit", "actor": who, "location": to, "name": name,
                              "result": "open", "already_open": true});
            self.results.push(told.clone());
            self.settle();
            return Ok(told);
        }
        let cost = cost_of(&force["cost"]);
        let poured = match poured(&cost, spend) {
            Ok(poured) => poured,
            Err(short) => return Self::cannot_afford(actor, &to, "force", &short),
        };
        self.pay(actor, &to, "force", &poured)?;
        let (check, prose) = (&force["check"], &force["prose"]);
        let mut gate = Value::Null;
        let mut result = "done".to_string();
        let mut note = String::new();
        let mut effect = &force["effect"];
        if truthy(check) && check.is_object() {
            let ability = raw_text(&check["ability"]);
            let points = |cost: &[(String, i64)]| {
                cost.iter()
                    .find(|(name, _)| *name == ability)
                    .map_or(0, |(_, points)| *points)
            };
            let more = (points(&poured) - points(&cost)).clamp(0, EXCESS_CAP);
            let mut shown = self.checked(who, check, &cost, more, &format!("force {name}"))?;
            shown["force"] = json!(points(&poured));
            result = raw_text(&shown["outcome"]);
            let (open, near, shut) = (
                either(raw_text(&prose["success"]), raw_text(&prose["open"])),
                raw_text(&prose["partial"]),
                raw_text(&prose["fail"]),
            );
            (note, effect) = match result.as_str() {
                "success" | "crit" => (open.trim().into(), effect),
                "partial" => (near.trim().into(), &force["partial_effect"]),
                _ => (shut.trim().into(), &force["fail_effect"]),
            };
            gate = Bands {
                action: format!("Forcing the way to {name}"),
                success: either(open, format!("You force the way into {name}.")),
                partial: either(
                    near,
                    format!("You crash through into {name} — it costs you."),
                ),
                fail: either(shut, format!("You bounce off the way into {name}.")),
                ..Bands::default()
            }
            .on(shown);
        }
        let effect = json!(fields(effect));
        let applied = self.apply_effect(who, Some(who), &effect)?;
        let opened = result != "fail";
        let mut told = json!({
            "kind": "force_exit", "actor": who, "location": to, "name": name, "result": result,
            "cost": cost_shown(&poured), "opened": opened, "effect": effect,
        });
        if opened {
            add_word(self.scene_mut(who), "forced_exits", &to);
            self.set_place(&to)?;
            told["description"] = json!(text(&self.data(&to)["description"]));
            told["woke"] = json!(self.wake_here(actor));
        }
        for (key, value) in fields(&applied) {
            told[key] = value;
        }
        if !note.is_empty() {
            told["note"] = json!(note);
            self.fact("character", &note, &[who]);
        }
        if !gate.is_null() {
            told["gate"] = gate;
        }
        self.event("force_exit", told.clone());
        self.results.push(told.clone());
        self.settle();
        Ok(told)
    }

    fn blocked<T>(&mut self, kind: &str, place: &str, to: &str, reason: String) -> Play<T> {
        let actor = self.first_pc().unwrap_or_else(|| "pc".into());
        self.event(
            "blocked",
            json!({"kind": kind, "place": place, "dest": to, "reason": reason, "actor": actor}),
        );
        refuse(reason)
    }

    // -- what a reply already named ---------------------------------------------------

    pub fn remember(&mut self, who: &str, seen: &[String]) {
        let scene = self.scene_mut(who);
        let mut noted = ids(&scene["noted"]);
        let before = noted.len();
        for id in seen {
            if !id.is_empty() && !has(&noted, id) {
                noted.push(id.clone());
            }
        }
        let grew = noted.len() > before;
        scene["noted"] = json!(noted);
        if grew {
            self.settle();
        }
    }

    /// Places and things a reply put a name to.
    pub fn note_mentions(&mut self, who: &str, said: &str) {
        let scene = self.scene(who);
        let seen = ids(&scene["features"]);
        let revealed = ids(&scene["revealed"]);
        let mut found: Vec<String> = self
            .features_at(&self.here())
            .iter()
            .filter(|feature| {
                let id = raw_text(&feature["id"]);
                has(&seen, &id)
                    && named_in(
                        said,
                        &id,
                        &raw_text(&feature["name"]),
                        &ids(&feature["words"]),
                    )
            })
            .map(|feature| raw_text(&feature["id"]))
            .collect();
        found.extend(
            self.objects_here()
                .map(|object| (raw_text(&object["id"]), raw_text(&object["name"])))
                .filter(|(id, name)| has(&revealed, id) && named_in(said, id, name, &[]))
                .map(|(id, _)| id),
        );
        self.remember(who, &found);
    }

    /// A way out that was named out loud is a place the player knows.
    pub fn places_mentioned(&mut self, who: &str, said: &str) {
        if said.trim().is_empty() || self.by_id(&self.here()).is_none() {
            return;
        }
        let found: Vec<String> = ids(&self.data(&self.here())["exits"])
            .iter()
            .filter_map(|exit| self.by_id(exit))
            .map(|exit| (raw_text(&exit["id"]), raw_text(&exit["name"])))
            .filter(|(id, name)| named_in(said, id, name, &[]))
            .map(|(id, _)| id)
            .collect();
        self.learn_places(who, &found);
    }
}

fn named_in(said: &str, id: &str, name: &str, words: &[String]) -> bool {
    let low = said.to_lowercase();
    let spaced = id.replace('-', " ").trim().to_lowercase();
    names_word(&low, &spaced)
        || name
            .to_lowercase()
            .split(|ch: char| !(ch.is_ascii_lowercase() || ch.is_ascii_digit()))
            .map(str::to_string)
            .chain(words.iter().map(|word| word.to_lowercase()))
            .any(|word| word.chars().count() >= 4 && names_word(&low, &word))
}
