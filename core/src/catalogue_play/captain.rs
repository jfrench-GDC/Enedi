//! The boatman of the shipped dock scene and the bargain keeper. Python knew
//! both by name, so this holds the same names and words their saves carry.
//! What they say and what it costs is authored in the scenario.

use serde_json::{json, Value};

use super::gate::{won, Bands};
use super::journal::Moment;
use super::pool::{cost_of, cost_shown};
use super::pool_cards::MOST_DICE;
use super::rolls::{add_word, whole_or};
use super::scene::sound;
use super::table::*;
use super::value::*;

pub(super) const CAPTAIN: &str = "the-captain";
const KEEPER: &str = "the-curio-shop-keeper";
/// What the keeper wants.
const SCRAP: &str = "red-seal-scrap";
pub(super) const KNIFE: &str = "knife";
const DOCK: &str = "the-dock";
const BOAT: &str = "boat";
const FLED: &str = "abomata-fallen";

/// What each of the townsfolk lets slip the first, second and third time.
const SLIPS: &[(&str, [&str; 3])] = &[
    (
        "the-inn-keeper",
        ["craddock-warning", "craddock-decline", "craddock-hostile"],
    ),
    (
        "the-warehouse-night-watchman",
        ["hale-seal", "hale-decline", "hale-hostile"],
    ),
    (
        "the-abbey-minister",
        ["ainsley-pact", "ainsley-decline", "ainsley-hostile"],
    ),
];

/// One of the two ways to get the knife.
struct Route {
    ability: String,
    dc: i64,
    cost: Vec<(String, i64)>,
    tag: String,
    authored: bool,
}

struct Routes {
    /// The topic whose answer brings the knife up, or nothing.
    mention: String,
    ask: Route,
    force: Route,
    needs_refusal: bool,
}

/// How one topic went.
#[derive(Default)]
struct Reply {
    text: String,
    gate: Value,
    granted: Value,
    sound: Option<Value>,
    knife: Value,
}

impl Reply {
    fn said(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }
}

impl Table {
    pub(super) fn captain_state(&self, who: &str) -> Option<String> {
        let state = raw_text(&self.scene(who)["captain"]);
        if !state.is_empty() {
            return Some(state);
        }
        let at = raw_text(&self.by_id(CAPTAIN)?["data"]["location"]);
        (at.is_empty() || at == self.here()).then(|| "here".into())
    }

    fn captain_here(&self) -> bool {
        self.by_id(CAPTAIN).is_some_and(|captain| {
            let at = raw_text(&captain["data"]["location"]);
            at.is_empty() || at == self.here()
        })
    }

    /// Whether a feature of this place left with the boat.
    pub(super) fn sailed(&self, place: &str, feature: &Value) -> bool {
        place == DOCK
            && feature["id"] == BOAT
            && self.first_pc().is_some_and(|who| {
                matches!(
                    self.captain_state(&who).as_deref(),
                    Some("left" | "escaped")
                )
            })
    }

    /// He is gone from this place. `overboard` leaves the boat behind.
    fn captain_leaves(&mut self, who: &str, status: &str) {
        self.scene_mut(who)["captain"] = json!(status);
        if self.by_id(CAPTAIN).is_some() {
            let name = self.name(CAPTAIN);
            let mut here = ids(&self.scene(who)["npcs"]);
            if !here.is_empty() {
                here.retain(|other| *other != name);
                self.scene_mut(who)["npcs"] = json!(here);
            }
            let data = self.data_mut(CAPTAIN);
            data["location"] = json!("gone");
            if status == "overboard" {
                data["hp"] = json!(0);
                add_word(data, "conditions", "down");
                add_word(data, "conditions", "dead");
            }
        }
        if status != "overboard" {
            let scene = self.scene_mut(who);
            let mut seen = ids(&scene["features"]);
            seen.retain(|id| id != BOAT);
            scene["features"] = json!(seen);
        }
    }

    /// The boat goes without the actor, and what waited in the fog comes on.
    fn left_behind(&mut self, who: &str) {
        self.captain_leaves(who, "left");
        self.raise_threat(who);
        self.bring_foes("");
    }

    /// The place's own clock may send him off. Returns whether he was here to go.
    pub(super) fn casts_off(&mut self, who: &str) -> bool {
        if self.captain_state(who).as_deref() != Some("here") {
            return false;
        }
        self.captain_leaves(who, "left");
        self.event(
            "remain",
            json!({"actor": who, "captain": "left", "clock": true}),
        );
        true
    }

    // -- talk ---------------------------------------------------------------------------------

    pub fn talk(&mut self, actor: &str, topic: &str, ability: &str) -> Play<Value> {
        self.require_quiet(actor, "talk")?;
        let who = &self.resolve(actor)?;
        self.require_alive(who)?;
        self.scene_mut(who);
        let topic = topic.trim().to_lowercase();
        let here = self.here();
        let there = |npc: &&Value| npc["data"]["location"] == here.as_str();
        if self.captain_here() {
            let mut told = self.talk_to_captain(who, &topic, ability)?;
            let before = self.results.iter().rev().nth(1);
            if let Some(toll) = before.filter(|row| row["kind"] == "sanity") {
                told["sanity_from"] = toll["from"].clone();
                told["sanity_to"] = toll["to"].clone();
            }
            return Ok(told);
        }
        if self
            .of_kind("npc")
            .filter(there)
            .any(|npc| npc["id"] == KEEPER)
        {
            return self.talk_to_keeper(who, &either(topic, "ask"));
        }
        let Some(npc) = self
            .of_kind("npc")
            .filter(there)
            .find(|npc| npc["id"] != CAPTAIN)
        else {
            return refuse("no one here will speak with you");
        };
        let (npc, name) = (raw_text(&npc["id"]), raw_text(&npc["name"]));
        let topic = either(topic, "ask");
        if !matches!(topic.as_str(), "ask" | "talk" | "speak" | "press") {
            return refuse(format!("no such conversation: {}", quoted(&topic)));
        }
        let stage = self.spoke_with(who, &npc);
        let slip = SLIPS
            .iter()
            .find(|(id, _)| *id == npc)
            .and_then(|(_, slips)| slips.get(usize::try_from(stage - 1).ok()?));
        let mut learned: Vec<String> = slip.iter().map(|fact| (**fact).to_string()).collect();
        learned.retain(|fact| self.impart(who, fact));
        self.facts_learned(who, &learned);
        self.unlock(
            who,
            &Moment {
                stage,
                ..Moment::new("talk", &npc)
            },
        );
        // The reply itself is performed at the table.
        Ok(self.done(
            "talk",
            json!({"actor": who, "topic": topic, "text": "", "who": name, "npc": npc,
                   "stage": stage, "learned": learned, "perform": true}),
        ))
    }

    fn spoke_with(&mut self, who: &str, npc: &str) -> i64 {
        let talks = object_at(self.data_mut(who), "journal_talk");
        let stage = whole(&talks[npc]) + 1;
        talks[npc] = json!(stage);
        stage
    }

    fn talk_to_keeper(&mut self, who: &str, topic: &str) -> Play<Value> {
        if !matches!(topic, "ask" | "bargain" | "quilp") {
            return refuse(format!("no such conversation: {}", quoted(topic)));
        }
        let count = self.shape().dice;
        let unlocked = whole_or(&self.data(who)["dice_unlocked"], count);
        if self.carried(who, SCRAP).is_some() && unlocked < MOST_DICE.max(count + 1) {
            return self.keep_bargain(&json!({"actor": who}));
        }
        if self.impart(who, "quilp-bargain") {
            self.facts_learned(who, &["quilp-bargain".into()]);
        }
        let stage = self.spoke_with(who, KEEPER);
        self.unlock(
            who,
            &Moment {
                stage,
                ..Moment::new("talk", KEEPER)
            },
        );
        let told = json!({
            "actor": who, "topic": topic, "text": "", "who": self.name(KEEPER), "quilp": true,
            "perform": true, "face_points": whole(&self.data(who)["face_points"]),
            "dice_unlocked": unlocked,
        });
        Ok(self.done("talk", told))
    }

    fn talk_to_captain(&mut self, who: &str, topic: &str, ability: &str) -> Play<Value> {
        match self.captain_state(who).as_deref() {
            Some("escaped") => return refuse("the captain has already taken you off the dock"),
            Some("left") => return refuse("the captain has already cast off"),
            _ => {}
        }
        let own = self.data(CAPTAIN);
        let (lines, sounds) = (own["lines"].clone(), own["sounds"].clone());
        let reply = match topic {
            // What he says to a question is performed at the table.
            "ask" => Reply {
                sound: sound(&sounds, "ask"),
                ..Reply::default()
            },
            "stay" => {
                self.left_behind(who);
                Reply {
                    sound: sound(&sounds, "stay"),
                    ..Reply::said(either(
                        raw_text(&lines["stay"]),
                        "You tell him to go. He does not argue. The boat pulls away, and the \
                         dock is quiet until it is not.",
                    ))
                }
            }
            "wait" => self.ask_to_wait(who, &lines)?,
            "knife" => self.ask_for_knife(who, &lines, &sounds, ability)?,
            "plea" => self.plead(who, &lines, &sounds)?,
            _ => return refuse(format!("no such conversation: {}", quoted(topic))),
        };
        if matches!(topic, "wait" | "knife") && won(&reply.gate) {
            self.award_faces(who, 1, "talk");
        }
        let mention = self.knife_routes().mention;
        let mut revealed = false;
        if !mention.is_empty() && topic == mention {
            let scene = self.scene_mut(who);
            revealed = !truthy(&scene["knife_mentioned"]);
            scene["knife_mentioned"] = json!(true);
        }
        if !reply.text.is_empty() {
            self.fact("character", &reply.text, &[who]);
        }
        let stage = self.spoke_with(who, CAPTAIN);
        if self.impart(who, "skiffman-uneasy") {
            self.facts_learned(who, &["skiffman-uneasy".into()]);
        }
        self.unlock(
            who,
            &Moment {
                stage,
                ..Moment::new("talk", CAPTAIN)
            },
        );
        let scene = self.scene(who);
        let mut told = json!({
            "actor": who, "topic": topic, "text": reply.text, "who": self.name(CAPTAIN),
            "captain": scene["captain"], "threat": truthy(&scene["threat"]),
            "perform": topic == "ask",
        });
        if !reply.gate.is_null() {
            told["gate"] = reply.gate;
        }
        if truthy(&reply.granted) {
            told["granted"] = reply.granted["id"].clone();
            told["item"] = reply.granted["name"].clone();
        }
        if truthy(&reply.knife) {
            for (key, value) in fields(&reply.knife) {
                told[key] = value;
            }
        } else if !mention.is_empty() {
            told["knife_mentioned"] = json!(truthy(&scene["knife_mentioned"]));
        }
        if revealed {
            told["knife_revealed"] = json!(true);
            // The authored line that brings the knife up.
            told["knife_mention"] = json!(raw_text(&lines[topic]));
        }
        if let Some(sound) = reply.sound {
            told["sfx"] = sound;
        }
        Ok(self.done("talk", told))
    }

    fn plead(&mut self, who: &str, lines: &Value, sounds: &Value) -> Play<Reply> {
        let dc = whole_or(&lines["plea_dc"], 12);
        let check = json!({"ability": "Resolve", "dc": dc, "tag": "persuade"});
        let gate = self.checked(who, &check, &[], 0, "ask the captain to take you back")?;
        let (win, lose) = (
            raw_text(&lines["plea_success"]),
            raw_text(&lines["plea_fail"]),
        );
        let (win_sound, lose_sound) = (sound(sounds, "plea_success"), sound(sounds, "plea_fail"));
        let shown = Bands {
            action: "Pleading to leave".into(),
            success: either(
                win.clone(),
                "He nods once and casts off. The dock shrinks into the mist.",
            ),
            fail: either(
                lose.clone(),
                "He shakes his head and pushes off without you.",
            ),
            sounds: [win_sound.clone(), None, lose_sound.clone()],
            ..Bands::default()
        }
        .on(gate);
        if !won(&shown) {
            self.left_behind(who);
            return Ok(Reply {
                gate: shown,
                sound: lose_sound,
                ..Reply::said(either(
                    lose,
                    "He shakes his head and pushes off without you. The fog closes over the \
                     gap, and something in it moves.",
                ))
            });
        }
        let text = either(
            win,
            "He nods once and casts off. The dock shrinks into the mist. You do not see what \
             was waiting in it.",
        );
        self.captain_leaves(who, "escaped");
        self.award_faces(who, 1, "talk");
        // He takes the actor off the slipway, and the case ends with it.
        self.won(who, &text, "plea");
        Ok(Reply {
            gate: shown,
            sound: win_sound,
            ..Reply::said(text)
        })
    }

    fn won(&mut self, who: &str, line: &str, route: &str) {
        if self.campaign["status"] != "active" {
            return;
        }
        self.campaign["status"] = json!("won");
        let told = json!({"kind": "victory", "actor": who, "line": line, "route": route});
        self.event("victory", told.clone());
        self.results.push(told);
    }

    fn ask_to_wait(&mut self, who: &str, lines: &Value) -> Play<Reply> {
        if truthy(&self.scene(who)["captain_waited"]) {
            return Ok(Reply::said(either(
                raw_text(&lines["wait_again"]),
                "He has already agreed to wait a while. \"Not longer than that.\"",
            )));
        }
        let cost = [("Insight".to_string(), 1)];
        if whole(&self.data(who)["pool"]["Insight"]) < 1 {
            return Self::cannot_afford(who, "the skiffman", "wait", &["Insight".into()]);
        }
        self.pay(who, "the skiffman", "wait", &cost)?;
        let dc = whole_or(&lines["wait_dc"], 12);
        let check = json!({"ability": "Insight", "dc": dc, "tag": "persuade", "partial": 3});
        let gate = self.checked(who, &check, &cost, 0, "ask the skiffman to wait")?;
        let win = either(
            raw_text(&lines["wait_success"]),
            "He keeps a hand on the tiller. \"A while longer. Not the night.\"",
        );
        let lose = either(
            raw_text(&lines["wait_fail"]),
            "He will not meet your eye. \"I will not stay past what I said.\"",
        );
        let gate = Bands {
            action: "Asking him to wait".into(),
            success: win.clone(),
            partial: lose.clone(),
            fail: lose.clone(),
            ..Bands::default()
        }
        .on(gate);
        let agreed = won(&gate);
        if agreed {
            let scene = self.scene_mut(who);
            scene["captain_waited"] = json!(true);
            scene["captain_delay"] = json!(3);
        }
        Ok(Reply {
            gate,
            ..Reply::said(if agreed { win } else { lose })
        })
    }

    // -- the knife ----------------------------------------------------------------------------

    fn knife_routes(&self) -> Routes {
        let own = self.data(CAPTAIN);
        let dc = whole_or(&own["lines"]["knife_dc"], 12);
        let route = |raw: &Value, usual: &str, tag: String| {
            let ability = self.attribute(&either(raw_text(&raw["ability"]), usual));
            let cost = if raw["cost"].is_object() {
                cost_of(&raw["cost"])
                    .into_iter()
                    .map(|(name, points)| (self.attribute(&name), points))
                    .collect()
            } else {
                vec![(ability.clone(), whole(&raw["cost"]))]
            };
            Route {
                dc: whole_or(&raw["dc"], dc),
                cost: cost.into_iter().filter(|(_, points)| *points > 0).collect(),
                tag,
                authored: truthy(raw) && raw.is_object(),
                ability,
            }
        };
        let (ask, force) = (&own["knife"]["ask"], &own["knife"]["force"]);
        let usual = if truthy(force) { "force" } else { "steal" };
        Routes {
            mention: text(&own["knife"]["revealed_by"]).to_lowercase(),
            ask: route(ask, "Insight", "persuade".into()),
            force: route(force, "Finesse", either(raw_text(&force["tag"]), usual)),
            needs_refusal: truthy(&force["needs_refusal"]),
        }
    }

    /// `ask`, `force`, or nothing for the word the player used.
    fn knife_route(&self, word: &str, routes: &Routes) -> &'static str {
        let word = word.trim();
        match word.to_lowercase().as_str() {
            "" => return "",
            "ask" | "insight" | "resolve" | "persuade" | "convince" => return "ask",
            "force" | "take" | "snatch" => return "force",
            _ => {}
        }
        let stat = self.attribute(word);
        if stat == routes.ask.ability {
            "ask"
        } else if stat == routes.force.ability {
            "force"
        } else {
            ""
        }
    }

    fn ask_for_knife(
        &mut self,
        who: &str,
        lines: &Value,
        sounds: &Value,
        ability: &str,
    ) -> Play<Reply> {
        let Some(knife) = self.object(KNIFE).cloned() else {
            return refuse("there is no knife to ask for");
        };
        if self.carried(who, KNIFE).is_some() {
            return Ok(Reply::said("The knife is already yours.".into()));
        }
        let holder = raw_text(&knife["data"]["held_by"]);
        if (holder.is_empty() || holder == who || holder == "pc")
            && knife["data"]["at"] != self.campaign["current_location"]
        {
            return refuse("the knife is not his to give");
        }
        let routes = self.knife_routes();
        let scene = self.scene(who);
        if !routes.mention.is_empty() && !truthy(&scene["knife_mentioned"]) {
            return refuse(format!("{} hasn't mentioned a knife", self.name(CAPTAIN)));
        }
        let mut refused = truthy(&scene["knife_refused"]);
        let mut way = self.knife_route(ability, &routes);
        if way == "force" && routes.needs_refusal && !refused {
            way = "";
        }
        let info = |refused: bool, spent: &[(String, i64)]| {
            json!({
                "knife_route": way, "knife_mentioned": true, "knife_refused": refused,
                "knife_force_open": refused || !routes.needs_refusal,
                "knife_spent": cost_shown(spent),
            })
        };
        if way.is_empty() {
            return Ok(Reply {
                sound: sound(sounds, "knife_hold"),
                knife: info(refused, &[]),
                ..Reply::said(either(
                    raw_text(&lines["knife_hold"]),
                    "His hand stays on the blade. He has not offered it.",
                ))
            });
        }
        let asking = way == "ask";
        let route = if asking { &routes.ask } else { &routes.force };
        self.pay(who, "the skiffman", "knife", &route.cost)?;
        let check = json!({"ability": route.ability, "dc": route.dc, "tag": route.tag,
                           "partial": 3});
        let purpose = if asking {
            "convince him to give you the knife"
        } else {
            "take the knife off his belt"
        };
        let gate = self.checked(who, &check, &route.cost, 0, purpose)?;
        let line = |key: &str| raw_text(&lines[key]);
        let kept = "His hand stays on the blade. This is the only thing he trusts in the fog.";
        let (win, lose_key, win_key, action, near) = if asking {
            (
                either(
                    line("knife_resolve"),
                    "He puts the knife in your hand and stays at the tiller.",
                ),
                "knife_fail",
                "knife_resolve",
                "Asking for the knife",
                "He hesitates. The knife stays on his belt.",
            )
        } else {
            let plain =
                sound(sounds, "knife_force").is_none() && sound(sounds, "knife_finesse").is_some();
            (
                either(
                    either(line("knife_force"), line("knife_finesse")),
                    "You take the knife. He goes over the side, and it costs you.",
                ),
                if line("knife_force_fail").is_empty() {
                    "knife_fail"
                } else {
                    "knife_force_fail"
                },
                if plain {
                    "knife_finesse"
                } else {
                    "knife_force"
                },
                if route.authored {
                    "Forcing the knife from him"
                } else {
                    "Taking the knife"
                },
                "Your hand misses. The knife stays on his belt.",
            )
        };
        let lose = either(line(lose_key), kept);
        let lost = sound(sounds, lose_key).or_else(|| sound(sounds, "knife_fail"));
        let gate = Bands {
            action: action.into(),
            success: win.clone(),
            partial: near.into(),
            fail: lose.clone(),
            sounds: [
                sound(sounds, win_key),
                sound(sounds, "knife_hold"),
                lost.clone(),
            ],
        }
        .on(gate);
        if !won(&gate) {
            if asking {
                // Only his refusal may open the other way.
                self.scene_mut(who)["knife_refused"] = json!(true);
                refused = true;
            }
            return Ok(Reply {
                gate,
                sound: lost,
                knife: info(refused, &route.cost),
                ..Reply::said(lose)
            });
        }
        let granted = self.hand_over(who, &knife);
        if !asking {
            self.captain_leaves(who, "overboard");
            self.change_sanity(who, -1, "the skiffman goes overboard")?;
        }
        Ok(Reply {
            gate,
            granted,
            sound: sound(sounds, win_key),
            knife: info(refused, &route.cost),
            text: win,
        })
    }

    fn hand_over(&mut self, who: &str, object: &Value) -> Value {
        let id = raw_text(&object["id"]);
        let data = &object["data"];
        let card = json!({
            "id": id, "name": object["name"], "kind": data["kind"], "effect": data["effect"],
            "abilities": rows(&data["abilities"]),
        });
        let mut pack = rows(&self.data(who)["inventory"]).to_vec();
        pack.push(card.clone());
        self.data_mut(who)["inventory"] = json!(pack);
        let held = self.data_mut(&id);
        held["at"] = Value::Null;
        held["held_by"] = json!(who);
        self.relink_object(&id);
        self.note_item(who, &id);
        self.event("take", json!({"actor": who, "item": id, "from": CAPTAIN}));
        card
    }

    /// What the player may try for the knife right now.
    pub fn knife_state(&self, who: &str) -> Value {
        let known = self.by_id(CAPTAIN).is_some();
        let knife = self.object(KNIFE).filter(|_| known);
        let has_it = self.carried(who, KNIFE).is_some();
        let state = self.captain_state(who);
        let here = state.as_deref() == Some("here");
        let belt =
            knife.is_some_and(|knife| knife["data"]["held_by"] == CAPTAIN) && here && !has_it;
        let routes = self.knife_routes();
        let scene = self.scene(who);
        let refused = truthy(&scene["knife_refused"]);
        let mentioned = truthy(&scene["knife_mentioned"]) || routes.mention.is_empty();
        let open = refused || !routes.needs_refusal;
        let reason = if knife.is_none() || has_it {
            None
        } else if !here {
            Some("The Skiffman is gone.".to_string())
        } else if !mentioned {
            Some(format!("{} hasn't mentioned a knife.", self.name(CAPTAIN)))
        } else {
            None
        };
        let mut barred = reason.clone();
        if barred.is_none() && belt && !(mentioned && open) {
            barred = Some("He has not refused you yet.".into());
        }
        if barred.is_none() && !belt && knife.is_some() && has_it {
            barred = Some("The knife is already yours.".into());
        }
        let shown = |route: &Route| json!({"ability": route.ability, "dc": route.dc, "cost": cost_shown(&route.cost)});
        let mut force = shown(&routes.force);
        force["needs_refusal"] = json!(routes.needs_refusal);
        json!({
            "present": knife.is_some(), "on_belt": belt, "force_reason": barred,
            "mentioned": mentioned, "needs_mention": !routes.mention.is_empty(),
            "mention_topic": routes.mention, "closed": knife.is_some() && !has_it && !here,
            "reason": reason, "ask": belt && mentioned, "force": belt && mentioned && open,
            "refused": refused, "ask_route": shown(&routes.ask), "force_route": force,
        })
    }

    /// What the screen says of the dock and of the knife.
    pub(super) fn dock_view(&self, who: &str) -> Value {
        let knife = self.knife_state(who);
        let state = self.captain_state(who);
        let scene = self.scene(who);
        let seen = ids(&scene["marks_seen"]);
        let mark = "barrel".to_string();
        let at_dock = self.here() == DOCK;
        json!({
            "captain": state, "ask_knife": knife["ask"], "force_knife": knife["force"],
            "knife": knife,
            "ask_wait": at_dock && state.as_deref() == Some("here")
                && !truthy(&scene["captain_waited"]),
            "study_mark": at_dock && has(&ids(&scene["features"]), &mark) && !has(&seen, &mark)
                && !self.needs_glance(who),
            "recall_mark": has(&seen, &mark) && !has(&ids(&scene["marks_recalled"]), &mark),
        })
    }

    /// What the actor may do right now, and what holds the rest back.
    pub(super) fn phase(&self, who: &str) -> Value {
        let foes = self.fighting(who);
        let mut verbs = serde_json::Map::new();
        for (name, phase) in self.verb_phases(who) {
            let allowed = foes.is_empty() || phase != "noncombat";
            verbs.insert(name, json!({"phase": phase, "allowed": allowed}));
        }
        verbs.sort_keys();
        let named = |allowed: bool| -> Vec<String> {
            verbs
                .iter()
                .filter(|(_, verb)| verb["allowed"] == allowed)
                .map(|(name, _)| name.clone())
                .collect()
        };
        let (allowed, blocked) = (named(true), named(false));
        let knife = self.knife_state(who);
        let route = |open: &Value, reason: &Value| {
            let open = truthy(open);
            json!({"allowed": open, "reason": if open { Value::Null } else { reason.clone() }})
        };
        json!({
            "knife": {
                "present": knife["present"], "mentioned": knife["mentioned"],
                "ask": route(&knife["ask"], &knife["reason"]),
                "force": route(&knife["force"], &knife["force_reason"]),
            },
            "reaction": self.reaction_state(who),
            "phase": if foes.is_empty() { "exploration" } else { "combat" },
            "in_combat": !foes.is_empty(), "round": self.combat_round(who),
            "pending_attack": truthy(&self.data(who)["pending_attack"]),
            "reason": (!foes.is_empty()).then(|| Self::held_by(who, &foes)),
            "foes": foes, "verbs": verbs, "allowed": allowed, "blocked": blocked,
        })
    }

    /// Which round of the fight this is, or 0 without one.
    pub(super) fn combat_round(&self, who: &str) -> i64 {
        if self.in_combat(who) {
            whole(&self.scene(who)["combat_round"]).max(1)
        } else {
            0
        }
    }

    // -- the ways away ------------------------------------------------------------------------

    /// Whether the last fight is won and the town has to be fled.
    pub(super) fn fleeing(&self, who: &str) -> bool {
        self.knows_fact(who, FLED)
    }

    pub fn depart(&mut self, actor: &str) -> Play<Value> {
        let who = &self.resolve(actor)?;
        self.scene_mut(who);
        let fleeing = self.fleeing(who);
        if !fleeing && self.foes_block_exit(who) {
            return refuse("a foe has seen you; you cannot leave while they still stand here");
        }
        let state = self.captain_state(who);
        if !fleeing {
            if state.as_deref() != Some("here") {
                return refuse("the captain is no longer at the tiller");
            }
            self.captain_leaves(who, "escaped");
            self.event("depart", json!({"actor": who}));
            let told = json!({"kind": "depart", "actor": who, "captain": "escaped"});
            self.results.push(told.clone());
            self.settle();
            return Ok(told);
        }
        match state.as_deref() {
            Some("overboard") => {}
            Some("left") => return refuse("the skiff is gone — he cast off with it"),
            Some("here") => {
                return refuse(
                    "he will not wait for the town to finish dying; the forest door is the way out",
                )
            }
            _ => return refuse("there is no skiff left at the slipway"),
        }
        self.scene_mut(who)["captain"] = json!("escaped");
        self.event("depart", json!({"actor": who, "skiff": "abandoned"}));
        let told = json!({"kind": "depart", "actor": who, "captain": "overboard",
                          "escaped": "boat"});
        self.results.push(told.clone());
        self.escaped(who, "boat");
        self.settle();
        Ok(told)
    }

    /// Leaving the town once the last fight is won closes the case.
    fn escaped(&mut self, who: &str, route: &str) {
        if self.campaign["status"] != "active" || !self.fleeing(who) {
            return;
        }
        self.finish_aim("Escape Minster");
        let line = if route == "boat" {
            "You take the empty skiff — the one he left when the red water took him — and pull \
             clear of the slipway. Behind you Minster-on-Sea burns its own name. Jamerson's \
             case is closed — you got out."
        } else {
            "You force the forest door and the trees take you. Behind the wall the town howls. \
             Jamerson's case is closed — you got out."
        };
        self.won(who, line, route);
    }

    pub fn remain(&mut self, actor: &str) -> Play<Value> {
        let who = &self.resolve(actor)?;
        self.scene_mut(who);
        if self.captain_state(who).as_deref() == Some("escaped") {
            return refuse("the boat has already left");
        }
        self.left_behind(who);
        self.event("remain", json!({"actor": who}));
        let told = json!({"kind": "remain", "actor": who, "captain": "left", "threat": true});
        self.results.push(told.clone());
        self.settle();
        Ok(told)
    }

    /// The rite under the stone, and the forest beyond the wall.
    pub(super) fn arrived(&mut self, who: &str, place: &str) {
        if place == "the-old-ones-chamber" && self.impart(who, "summoning-begun") {
            self.facts_learned(who, &["summoning-begun".into()]);
            self.learn_places(who, &["the-town-square".into()]);
            for foe in self.ids_of("enemy") {
                if self.data(&foe)["encounter"] == "bell-horror" {
                    self.data_mut(&foe)["location"] = json!("the-town-square");
                }
            }
            let line = "The rite finishes under the stone. Above, the square will wake the \
                        thing that hung in the bell.";
            self.fact("character", line, &[who]);
            self.results
                .push(json!({"kind": "summoning", "actor": who, "line": line}));
        }
    }

    pub(super) fn out_of_town(&mut self, who: &str, place: &str) {
        if place == "the-forest" {
            self.escaped(who, "forest");
        }
    }

    /// Two of the town's places teach a fact once they are looked into.
    pub(super) fn place_teaches(&mut self, who: &str, feature: &str, note: &mut String) {
        let fact = match feature {
            "dock-grate" => "jamerson-found",
            "desk" | "hideout-corner" => "lodging-found",
            _ => return,
        };
        if !self.impart(who, fact) {
            return;
        }
        if feature == "dock-grate" {
            *note = format!(
                "{} Inspector Jamerson leans on the grate — the case that brought you ends here \
                 unless the bell is stopped.",
                note.trim_end()
            );
        }
        self.facts_learned(who, &[fact.into()]);
    }
}
