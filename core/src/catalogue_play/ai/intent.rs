//! What may come of a player's line. The model proposes; the player's own words
//! decide what is picked up, opened, read or left, and what the model forgot.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::boatman;
use crate::catalogue_play::speech::pattern;
use crate::catalogue_play::table::Table;
use crate::catalogue_play::value::*;
use crate::provider;

macro_rules! words {
    ($name:ident, $text:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| pattern($text));
    };
}

words!(
    PUTTING_OUT,
    r"(?i)\b(?:put out|blow out|snuff(?: out)?|extinguish|douse)\b"
);
words!(
    LIGHTING,
    r"(?i)\b(?:relight|re-light|rekindle|light (?:the|my|it|up)|strike a match)\b"
);
words!(
    SPEAKING,
    r"(?i)\b(?:ask|asks|asking|tell|talk|speak|say|question|beg|plead|persuade|convince|greet|thank|chat|inquire|enquire)\b"
);
words!(THEM, r"(?i)\b(?:him|her|them)\b");
words!(
    INSPECTING,
    r"(?i)\b(study|examine|open|search|check|peer|pry|lift|unseal|inspect|force)\b|\blook (?:at|in|into|inside|closer|over)\b"
);
words!(
    READING,
    r"(?i)\b(?:read|reads|reading|peruse|perusing|unfold|unfurl|study|examine|inspect|open|check)\b|\blook (?:at|over|through)\b"
);
words!(
    COPIED,
    r"(?i)<|>|Ways out|Objects here|Pages they can read|\bid from\b|\bfrom Ways\b"
);

/// Words of a place's name that tell no place from another.
const COMMON: &[&str] = &[
    "the", "a", "an", "to", "of", "in", "at", "on", "up", "down", "out", "into", "from", "and",
    "or", "by", "with", "for", "old", "new", "house", "place",
];
/// Actions that a round's dice pay for.
const SPENDING: &[&str] = &[
    "look",
    "study",
    "recall",
    "use_ability",
    "react",
    "strike",
    "improvise",
];

fn is(action: &Value, kinds: &[&str]) -> bool {
    kinds.contains(&action["type"].as_str().unwrap_or_default())
}

fn any(actions: &[Value], kinds: &[&str]) -> bool {
    actions.iter().any(|action| is(action, kinds))
}

/// Whether the model copied the prompt's example in place of a real id.
fn copied(value: &Value) -> bool {
    !value.is_null() && {
        let said = text(value);
        said.is_empty() || COPIED.is_match(&said)
    }
}

fn made_up(action: &Value) -> bool {
    match action["type"].as_str().unwrap_or_default() {
        "move" => copied(&action["location"]),
        "check" => copied(&action["ability"]),
        "take" | "read" | "examine" | "use_ability" | "equip" | "unequip" | "improvise" => {
            let named = ["item", "feature"]
                .iter()
                .map(|key| &action[*key])
                .find(|value| truthy(value));
            copied(named.unwrap_or(&action["target"]))
        }
        "transfer" | "damage" | "heal" | "attack" | "strike" => ["item", "from", "to", "target"]
            .iter()
            .any(|key| copied(&action[*key])),
        _ => false,
    }
}

/// What a line comes to, once the player's words have had their say.
pub(super) struct Meant {
    pub actions: Vec<Value>,
    /// The model did not ask for the look, or it had the move wrong. What it
    /// told of either was a guess.
    pub looked: bool,
    pub moved: bool,
}

impl Table {
    /// Whoever leads the party.
    pub(super) fn leader(&self) -> Option<String> {
        match self.find("pc") {
            Some(pc) => Some(raw_text(&pc["id"])),
            None => self.first_pc(),
        }
    }

    fn feature_name(&self, id: &str) -> String {
        rows(&self.data(&self.here())["features"])
            .iter()
            .find(|row| raw_text(&row["id"]) == id)
            .map(|row| raw_text(&row["name"]))
            .unwrap_or_default()
    }

    /// A place already in sight that the words name.
    fn seen_place(&self, said: &str, who: &str) -> Option<String> {
        let seen = ids(&self.scene(who)["features"]);
        let low = said.to_lowercase();
        rows(&self.data(&self.here())["features"])
            .iter()
            .filter(|row| has(&seen, &raw_text(&row["id"])))
            .find(|row| {
                let words = ids(&row["words"]);
                [raw_text(&row["id"]), raw_text(&row["name"])]
                    .iter()
                    .chain(&words)
                    .any(|word| names_word(&low, &word.to_lowercase()))
            })
            .map(|row| raw_text(&row["id"]))
    }

    /// Whether the words ask to study one place, and do not only mention it.
    fn inspects(&self, said: &str, feature: &str) -> bool {
        INSPECTING.is_match(said) && {
            let name = either(self.feature_name(feature), feature);
            provider::text_names_item(said, feature, &name)
        }
    }

    fn names_object(&self, said: &str, item: &Value) -> bool {
        let id = raw_text(item);
        let name = self
            .object(&id)
            .map_or(id.clone(), |object| raw_text(&object["name"]));
        provider::text_names_item(said, &id, &name)
    }

    /// Pages in reach that the words ask to read.
    pub(super) fn pages_named(&self, said: &str, who: &str) -> Vec<String> {
        if !READING.is_match(said) {
            return Vec::new();
        }
        self.of_kind("object")
            .filter(|row| !Self::page(row).is_empty() && self.can_read(who, row))
            .map(|row| (raw_text(&row["id"]), raw_text(&row["name"])))
            .filter(|(id, name)| provider::text_names_item(said, id, name))
            .map(|(id, _)| id)
            .collect()
    }

    /// The one found thing here that the player reaches for.
    fn reached_for(&self, said: &str) -> Option<String> {
        let who = self.leader()?;
        let found = ids(&self.scene(&who)["revealed"]);
        let mut named = self.objects_here().filter(|row| {
            let (id, holder) = (raw_text(&row["id"]), raw_text(&row["data"]["held_by"]));
            has(&found, &id)
                && !truthy(&row["data"]["improvised"])
                && (holder.is_empty() || holder == who)
                && provider::text_names_item(said, &id, &raw_text(&row["name"]))
        });
        let first = named.next()?;
        named.next().is_none().then(|| raw_text(&first["id"]))
    }

    /// A flame in reach that the words put out or light.
    fn flame_asked(&self, said: &str, who: &str) -> Option<Value> {
        let (verb, burning) = if PUTTING_OUT.is_match(said) {
            ("extinguish", true)
        } else if LIGHTING.is_match(said) {
            ("relight", false)
        } else {
            return None;
        };
        let mut sources = self.light_sources(who);
        for card in rows(&self.data(who)["inventory"]) {
            let id = raw_text(&card["id"]);
            let packed = self
                .object(&id)
                .filter(|object| whole(&object["data"]["light"]) > 0)
                .filter(|_| !sources.iter().any(|row| row["id"] == id.as_str()));
            if let Some(object) = packed {
                let lit = object["data"]["lit"] != json!(false);
                sources.push(json!({"id": id, "name": object["name"], "lit": lit}));
            }
        }
        let named = |row: &&Value| {
            provider::text_names_item(said, &raw_text(&row["id"]), &raw_text(&row["name"]))
        };
        let mut meant: Vec<&Value> = sources.iter().filter(named).collect();
        if meant.is_empty() {
            meant = sources.iter().filter(|row| truthy(&row["held"])).collect();
        }
        if meant.is_empty() {
            meant = sources.iter().collect();
        }
        let source = meant.into_iter().find(|row| {
            truthy(&row["lit"]) == burning && self.find(&raw_text(&row["id"])).is_some()
        })?;
        Some(json!({"type": verb, "actor": who, "item": source["id"]}))
    }

    /// Whether the player speaks to someone, which is no search of the place.
    fn spoken_to(&self, said: &str) -> bool {
        SPEAKING.is_match(said)
            && self.of_kind("npc").any(|person| {
                let (id, name) = (raw_text(&person["id"]), raw_text(&person["name"]));
                provider::text_names_item(said, &id, &name)
                    || boatman::names_him(person, said)
                    || (THEM.is_match(said)
                        && person["data"]["location"] == self.campaign["current_location"])
            })
    }

    /// The one way out of here that the words name.
    fn way_named(&self, said: &str) -> Option<String> {
        let parts = |said: &str| -> Vec<String> {
            said.to_lowercase()
                .split(|ch: char| !(ch.is_ascii_lowercase() || ch.is_ascii_digit()))
                .filter(|word| !word.is_empty())
                .map(str::to_string)
                .collect()
        };
        let said = parts(said);
        let line = said.join(" ");
        let here = self.here();
        let mut named: Vec<String> = Vec::new();
        for exit in ids(&self.data(&here)["exits"]) {
            let Some(place) = self.by_id(&exit).filter(|_| exit != here) else {
                continue;
            };
            let label = [
                exit.clone(),
                raw_text(&place["name"]),
                raw_text(&place["data"]["label"]),
            ];
            let words: Vec<String> = label
                .iter()
                .filter(|part| part.to_lowercase() != "unknown")
                .flat_map(|part| parts(part))
                .filter(|word| !COMMON.contains(&word.as_str()))
                .collect();
            let own: Vec<&String> = words.iter().filter(|word| word.len() > 2).collect();
            let meant = !own.is_empty()
                && (line.contains(&words.join(" ")) || own.iter().any(|word| said.contains(word)));
            if meant && !has(&named, &exit) {
                named.push(exit);
            }
        }
        (named.len() == 1).then(|| named.remove(0))
    }

    /// Whether a round has to be rolled before this one can spend from it.
    fn needs_round(&self, who: &str) -> bool {
        self.find(who).is_some_and(|row| {
            let data = &row["data"];
            Self::alive(row)
                && !truthy(&data["pending_attack"])
                && truthy(&data["dice"])
                && !truthy(&data["pool"])
        })
    }

    /// Taking, opening and reading land only when the player's own words ask.
    fn handled(&self, said: &str, actions: Vec<Value>) -> Vec<Value> {
        let (mut takes, mut kept): (Vec<Value>, Vec<Value>) = actions
            .into_iter()
            .partition(|action| is(action, &["take"]));
        kept.retain(|action| {
            let feature = raw_text(&action["feature"]);
            match action["type"].as_str() {
                Some("examine") => !feature.is_empty() && self.inspects(said, &feature),
                Some("read") => {
                    truthy(&action["item"])
                        && READING.is_match(said)
                        && self.names_object(said, &action["item"])
                }
                _ => true,
            }
        });
        if !provider::player_wants_to_take(said) {
            return kept;
        }
        if takes
            .iter()
            .any(|action| self.names_object(said, &action["item"]))
        {
            takes.retain(|action| self.names_object(said, &action["item"]));
        }
        kept.append(&mut takes);
        kept
    }

    /// What a line at the table does, from what the model proposed for it.
    pub(super) fn meant(&self, said: &str, who: &str, proposed: Vec<Value>) -> Meant {
        let mut actions = proposed;
        let mut looked = false;
        let place = self.seen_place(said, who);
        let studied = place.filter(|place| self.inspects(said, place));
        let glances =
            provider::player_wants_to_glance(said) && !provider::player_wants_to_search(said);
        if glances {
            actions.retain(|action| !is(action, &["look", "examine", "glance"]));
            actions.push(json!({"type": "glance", "actor": who}));
        } else if let Some(place) = &studied {
            actions.retain(|action| !is(action, &["look", "examine"]));
            actions.push(json!({"type": "examine", "actor": who, "feature": place}));
        } else if provider::player_wants_to_look(said)
            && !boatman::about_the_knife(said)
            && !any(&actions, &["look"])
            && ["dice", "pool"]
                .iter()
                .any(|key| truthy(&self.data(who)[*key]))
        {
            actions.push(json!({"type": "look", "actor": who}));
            looked = true;
        }
        actions = self.handled(said, actions);
        if self.spoken_to(said) {
            actions.retain(|action| !is(action, &["look"]));
            looked = false;
        }
        self.boatman_asked(said, who, &mut actions);
        let about_knife = |action: &Value| is(action, &["talk"]) && action["topic"] == "knife";
        if provider::player_wants_to_take(said)
            && !any(&actions, &["take"])
            && !actions.iter().any(about_knife)
        {
            if let Some(item) = self.reached_for(said) {
                actions.push(json!({"type": "take", "actor": who, "item": item}));
            }
        }
        if !any(&actions, &["extinguish", "relight"]) {
            actions.extend(self.flame_asked(said, who));
        }
        boatman::asked_to_part(said, &mut actions);
        actions.retain(|action| {
            let kind = raw_text(&action["type"]);
            (provider::known_action(&kind) || self.debates_with(&kind)) && !made_up(action)
        });
        // A line that only looks, reads or talks walks nobody out of the place.
        let going = |action: &Value| is(action, &["move", "force_exit"]);
        let stays = provider::player_stays_put(said) && actions.iter().any(going);
        if stays {
            actions.retain(|action| !going(action));
        }
        let left = !any(&actions, &["move"])
            && provider::player_wants_to_move(said)
            && self.way_named(said).is_some_and(|to| {
                actions.insert(0, json!({"type": "move", "actor": who, "location": to}));
                true
            });
        self.pages_asked(said, who, studied.is_some(), &mut actions);
        self.rounds_first(who, &mut actions);
        Meant {
            actions,
            looked,
            moved: left || stays,
        }
    }

    /// Reading a page is no search of the place, and rolls no round.
    fn pages_asked(&self, said: &str, who: &str, studied: bool, actions: &mut Vec<Value>) {
        let pages = self.pages_named(said, who);
        if pages.is_empty() {
            return;
        }
        actions.retain(|action| {
            !is(action, &["look", "glance", "read"]) && (studied || !is(action, &["examine"]))
        });
        if !any(actions, &["use_ability", "react", "strike", "improvise"]) {
            actions.retain(|action| !is(action, &["roll_round"]));
        }
        let open: Vec<String> = actions
            .iter()
            .filter(|action| is(action, &["use_ability"]))
            .map(|action| raw_text(&action["item"]))
            .collect();
        for page in pages.into_iter().filter(|page| !has(&open, page)) {
            actions.push(json!({"type": "read", "actor": who, "item": page}));
        }
    }

    /// A pool that was not rolled this round is rolled before it is spent.
    fn rounds_first(&self, who: &str, actions: &mut Vec<Value>) {
        if any(actions, &["roll_round"]) {
            return;
        }
        let spenders: BTreeSet<String> = actions
            .iter()
            .filter(|action| is(action, SPENDING))
            .map(|action| action.get("actor").map_or(who.to_string(), raw_text))
            .filter(|actor| self.needs_round(actor))
            .collect();
        let rolls = spenders.into_iter().map(|actor| {
            json!({"type": "roll_round", "actor": actor,
                   "purpose": "the round this action belongs to", "tick_clock": false})
        });
        actions.splice(0..0, rolls);
    }
}
