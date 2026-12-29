//! The state of the table as the GM's model is told it: what is authoritative,
//! by the ids that its actions may name.

use std::sync::LazyLock;

use serde_json::{json, Value};

use super::evidence::sample_lines;
use super::shown;
use crate::catalogue_play::captain::CAPTAIN;
use crate::catalogue_play::light::{self, Tables};
use crate::catalogue_play::table::{Play, Table};
use crate::catalogue_play::value::*;

/// The model is told of light by the common ladder, whatever the ruleset tunes.
static LADDER: LazyLock<Tables> = LazyLock::new(|| {
    Tables::of(&json!({"rules": {
        "env_severity": {"pitch": 3, "darkness": 2, "fog": 1, "dim": 0},
        "env_sanity": {"pitch": -3, "darkness": -2, "fog": -1, "dim": 0, "lit": 0},
    }}))
});

const ADDRESS: &str = "That name is for the sheet. Narrate them in the second person, as you. \
    Never use their name in the narration, and never call them pc.";

/// Pairs of a map, each as `line` writes it.
fn listed(map: &Value, line: impl Fn(&str, &Value) -> String) -> String {
    let rows = map.as_object().into_iter().flatten();
    let rows: Vec<String> = rows.map(|(key, value)| line(key, value)).collect();
    rows.join(", ")
}

fn shifts(map: &Value) -> String {
    listed(map, |key, by| format!("{key} {:+}", whole(by)))
}

fn health(entity: &Value) -> (String, String) {
    let data = &entity["data"];
    let most = data.get("max_hp").unwrap_or(&data["hp"]);
    (shown(&data["hp"]), shown(most))
}

fn carried_names(data: &Value) -> Vec<String> {
    rows(&data["inventory"])
        .iter()
        .filter(|card| truthy(&card["name"]))
        .map(|card| raw_text(&card["name"]))
        .collect()
}

/// How a person here is to be performed.
fn performed(person: &Value) -> Vec<String> {
    let data = &person["data"];
    let line = format!(
        "{} — {}",
        raw_text(&person["name"]),
        raw_text(&data["personality"])
    );
    let mut out = vec![line.trim_end_matches([' ', '—']).to_string()];
    if truthy(&data["motivations"]) {
        out.push(format!("  wants: {}", raw_text(&data["motivations"])));
    }
    if truthy(&data["relationships"]) {
        let ties = ids(&data["relationships"]).join("; ");
        out.push(format!("  relations: {ties}"));
    }
    if !truthy(&data["knowledge"]) {
        if let Some(sample) = sample_lines(data, false).first() {
            out.push(format!(
                "  voice sample (how they talk — do not reuse its words): {sample}"
            ));
        }
    }
    out.push(
        "  speech: answer what was said; HARD CEILING below is law; graph will strip inventions"
            .into(),
    );
    out
}

/// What one ability of a card asks for.
fn ability(card: &Value, ability: &Value) -> String {
    let cost = listed(&ability["cost"], |name, points| {
        format!("{name}x{}", shown(points))
    });
    let check = &ability["check"];
    let mut asks = String::new();
    if truthy(check) {
        let mut bits = vec![format!(
            "{} DC {}",
            shown(&check["ability"]),
            shown(&check["dc"])
        )];
        for key in ["tag", "partial"] {
            if truthy(&check[key]) {
                bits.push(format!("{key} {}", shown(&check[key])));
            }
        }
        asks = format!(" (check {})", bits.join(", "));
    }
    let name = |row: &Value| match row.get("name") {
        Some(name) => shown(name),
        None => "?".into(),
    };
    format!(
        "      • {}.{}: {}{asks}",
        name(card),
        name(ability),
        either(cost, "free")
    )
}

impl Table {
    /// Everything the model is told of the game, line by line. `script` holds the
    /// scenario's own words.
    pub(super) fn told_of(&mut self, script: &Value) -> Play<String> {
        self.relate_speech();
        let ruleset = raw_text(&self.campaign["ruleset"]);
        let mut out = vec![
            format!("# {} — {ruleset}", raw_text(&script["title"])),
            raw_text(&script["description"]),
        ];
        self.debate_told(&mut out)?;
        if ruleset == "coc7" {
            out.push(
                "Ruleset coc7: resolve a dramatic attempt with a percentile check. Report the \
                 engine's level. Do not use attribute dice."
                    .into(),
            );
        }
        let who = self.first_pc();
        let threat = who
            .as_ref()
            .is_some_and(|who| truthy(&self.scene(who)["threat"]));
        if let Some(who) = &who {
            self.player_told(who, threat, &mut out);
        }
        self.place_told(who.as_deref(), script, &mut out);
        let captain = who.as_ref().and_then(|who| self.captain_state(who));
        if let Some(who) = &who {
            let held = carried_names(self.data(who));
            if !held.is_empty() {
                out.push(format!(
                    "The player is carrying now (authoritative): {}. These are in their hands or \
                     pack, not where they were found. If any place or object text above still puts \
                     one of them there, that text is out of date — do not repeat it.",
                    held.join(", ")
                ));
            }
        }
        let gone = captain.as_deref().is_some_and(|state| state != "here");
        self.people_told(threat, gone, &mut out);
        self.cast_told(who.as_deref(), gone, script, &mut out);
        self.scene_told(who.as_deref(), captain.as_deref(), &mut out);
        if !threat && captain.as_deref() != Some("escaped") {
            out.push(
                "No threat is apparent yet. Do not invent a threat the state has not shown.".into(),
            );
        }
        self.record_told(&mut out);
        Ok(out.join("\n"))
    }

    fn debate_told(&self, out: &mut Vec<String>) -> Play<()> {
        let view = self.debate_view("")?;
        if !truthy(&view) {
            return Ok(());
        }
        let at = |key: &str| shown(&view[key]);
        out.push(format!(
            "Pulse {}: {} ticks, {}/{} Drift, {} cache facts remaining.",
            at("pulse"),
            at("ticks"),
            at("drift"),
            at("max_drift"),
            at("cache_remaining")
        ));
        if self.campaign["runtime"]["spec"]["host"].is_string() {
            let open = match &view["max_open_challenges"] {
                Value::Null => "no challenge limit".into(),
                most => format!("at most {} open challenges", shown(most)),
            };
            out.push(format!(
                "Lock requires {} party seals on a grounded Frame and {open}. The clock fails at \
                 {} ticks or less.",
                at("min_seals"),
                at("ticks_lte")
            ));
        }
        if truthy(&view["locked"]) {
            out.push("Frame locked.".into());
        } else if truthy(&view["failed"]) {
            out.push(raw_text(&view["fail_reason"]));
        }
        let listed = |key: &str| -> Vec<String> {
            rows(&view[key])
                .iter()
                .map(|row| format!("  - {}: {}", shown(&row["id"]), shown(&row["text"])))
                .collect()
        };
        out.push("Ledger (these are the citable ids):".into());
        out.extend(listed("ledger"));
        out.push(format!("Frame {}:", at("digest")));
        out.extend(listed("frame"));
        let seats: Vec<String> = self
            .of_kind("pc")
            .map(|pc| {
                let data = &pc["data"];
                format!(
                    "{} ({}, {} Attention)",
                    raw_text(&pc["id"]),
                    shown(&data["role"]),
                    shown(&data["attention"])
                )
            })
            .collect();
        out.push(format!("Seats: {}", seats.join(", ")));
        Ok(())
    }

    /// Who the player is, and the fight they are in.
    fn player_told(&self, who: &str, threat: bool, out: &mut Vec<String>) {
        let name = self.name(who);
        if !name.is_empty() {
            out.push(format!("The player character is {name}. {ADDRESS}"));
        }
        let data = self.data(who);
        if truthy(&data["background"]) {
            out.push(format!("Who they are: {}", shown(&data["background"])));
        }
        let coming = truthy(&data["pending_attack"]);
        if !threat && !coming {
            return;
        }
        out.push(match self.combat_round(who) {
            ..=1 => "Combat has just begun (round 1).".into(),
            2 => "Combat — round 2. The opening exchange is over; keep going from here.".into(),
            round => format!(
                "Combat — round {round}. This fight has been going for a while. Do not \
                 re-introduce the enemy or replay the first clash; continue from the wounds and \
                 pressure already on the table."
            ),
        });
        let foes: Vec<String> = self
            .foes_here()
            .into_iter()
            .map(|foe| {
                let (hp, most) = health(foe);
                let name = raw_text(&foe["name"]);
                if most == "None" || most == "0" {
                    name
                } else {
                    format!("{name} ({hp}/{most} hp)")
                }
            })
            .collect();
        if !foes.is_empty() {
            out.push(format!("Foes still up: {}.", foes.join("; ")));
        }
        if coming {
            out.push(
                "An enemy blow is pending — resolve or react before a new attack.".to_string(),
            );
            let counter = self.reaction_state(who);
            let barred = matches!(counter["code"].as_str(), Some("spent" | "failed"));
            if barred && truthy(&counter["reason"]) {
                out.push(format!(
                    "No counter action is left: {} The only move is to take the blow.",
                    raw_text(&counter["reason"])
                ));
            }
        }
    }

    /// The place, its light and the ways out of it.
    fn place_told(&mut self, who: Option<&str>, script: &Value, out: &mut Vec<String>) {
        let here = self.here();
        let place = &script["places"][here.as_str()];
        if !place.is_object() {
            return;
        }
        out.push(format!(
            "Current location: {} — {}",
            raw_text(&place["name"]),
            raw_text(&place["description"])
        ));
        if truthy(&place["modifies"]) {
            out.push(format!(
                "  environment shifts checks here: {}",
                shifts(&place["modifies"])
            ));
        }
        let status = either(self.environment(&here), raw_text(&place["environment"]));
        if !status.is_empty() {
            let sources = who.map(|who| self.light_sources(who)).unwrap_or_default();
            let added = light::added(&sources);
            let weather = self.weather(&here);
            let sky = if weather.is_empty() {
                String::new()
            } else {
                format!(" + {}", weather.join(", "))
            };
            out.push(format!(
                "  light: {status}{sky} (active light +{added} → {}; sanity {:+} per round)",
                LADDER.effective(&status, added, &weather),
                LADDER.sanity_toll(&status, added, &weather)
            ));
            if !sources.is_empty() {
                let names: Vec<String> = sources.iter().map(|row| raw_text(&row["name"])).collect();
                out.push(format!("  light comes from: {}", names.join(", ")));
            }
        }
        let exits = ids(&place["exits"]);
        if who.is_some_and(|who| self.foes_block_exit(who)) {
            out.push(
                "The way out is shut: a foe still stands here. Do not emit move, force_exit, or \
                 depart until they fall."
                    .into(),
            );
        } else if exits.is_empty() {
            out.push("Ways out: none. The engine will refuse a move from here.".into());
        } else {
            self.ways_told(who, &exits, script, out);
        }
        out.extend(self.described_to("pc"));
    }

    fn ways_told(
        &self,
        who: Option<&str>,
        exits: &[String],
        script: &Value,
        out: &mut Vec<String>,
    ) {
        let known = who.map_or(Vec::new(), |who| ids(&self.data(who)["known_places"]));
        let (mut named, mut unnamed) = (Vec::new(), Vec::new());
        for exit in exits {
            let lock = self.lock_info(exit, who.unwrap_or_default());
            let mut bits = Vec::new();
            if truthy(&lock["locked"]) {
                bits.push("locked".to_string());
                if truthy(&lock["hint"]) {
                    bits.push(raw_text(&lock["hint"]));
                }
                let force = &lock["force"];
                if force.is_object() {
                    let cost = listed(&force["cost"], |name, points| {
                        format!("{} {name}", whole(points))
                    });
                    let within = if truthy(&force["affordable"]) {
                        "affordable"
                    } else {
                        "not enough pool"
                    };
                    let cost = either(cost, "free");
                    bits.push(format!("force with force_exit ({cost}; {within})"));
                }
            }
            let lock = if bits.is_empty() {
                String::new()
            } else {
                format!(" [{}]", bits.join("; "))
            };
            let place = &script["places"][exit.as_str()];
            if has(&known, exit) && place.is_object() {
                named.push(format!("{} ({exit}){lock}", raw_text(&place["name"])));
            } else {
                unnamed.push(format!(
                    "{exit} (unnamed — do not speak a name for this way){lock}"
                ));
            }
        }
        if !named.is_empty() {
            out.push(format!("Ways out the player knows: {}", named.join("; ")));
        }
        if !unnamed.is_empty() {
            out.push(format!(
                "Ways out the player has not learned the name of (the engine still accepts the \
                 id): {}",
                unnamed.join("; ")
            ));
        }
    }

    /// Whether someone is in this place as the game stands now.
    fn stands_here(&self, person: &Value, captain_gone: bool) -> bool {
        let at = &person["data"]["location"];
        *at != "gone"
            && !(captain_gone && person["id"] == CAPTAIN)
            && (!truthy(at) || *at == self.here().as_str())
    }

    /// Everyone an action can name, with the hand and dice of those who have them.
    fn people_told(&self, threat: bool, captain_gone: bool, out: &mut Vec<String>) {
        let roster: Vec<&Value> = self
            .entities()
            .filter(|row| match row["kind"].as_str() {
                Some("pc") => true,
                Some("npc") => self.stands_here(row, captain_gone),
                Some("enemy") => threat,
                _ => false,
            })
            .collect();
        if !roster.is_empty() {
            out.push(
                "Characters (use these exact ids or names as actor/target in actions):".into(),
            );
        }
        for row in &roster {
            let kind = raw_text(&row["kind"]);
            let mut line = format!(
                "  - {} ({}) [{kind}]",
                raw_text(&row["id"]),
                raw_text(&row["name"])
            );
            if kind != "npc" {
                let (hp, most) = health(row);
                line += &format!(", {hp}/{most} hp, AC {}", shown(&row["data"]["ac"]));
            }
            out.push(line);
        }
        let dice: Vec<String> = self
            .of_kind("pc")
            .filter(|pc| truthy(&pc["data"]["dice"]))
            .map(|pc| raw_text(&pc["id"]))
            .collect();
        if !dice.is_empty() {
            out.push("Dicebound — hand and pool (use roll_round then use_ability):".into());
        }
        for who in dice {
            self.hand_told(&who, out);
        }
        for foe in roster.iter().filter(|row| row["kind"] == "enemy") {
            let resist = &foe["data"]["resist"];
            if truthy(resist) {
                let name = raw_text(&foe["name"]);
                out.push(format!("  {name} resists: {}", shifts(resist)));
            }
        }
    }

    fn hand_told(&self, who: &str, out: &mut Vec<String>) {
        let data = self.data(who);
        let pool = listed(&data["pool"], |name, points| {
            format!("{name} x{}", shown(points))
        });
        let sanity = data
            .get("sanity")
            .map_or(String::new(), |left| format!(", sanity {}", shown(left)));
        out.push(format!(
            "  - {} pool: {}{sanity}",
            self.name(who),
            either(pool, "(empty — roll_round first)")
        ));
        let carried = carried_names(data);
        if !carried.is_empty() {
            out.push(format!("      carrying: {}", carried.join(", ")));
        }
        if truthy(&data["proficiency"]) {
            let skill = listed(&data["proficiency"], |name, by| {
                format!("{name} +{}", shown(by))
            });
            out.push(format!("      proficiency: {skill}"));
        }
        for card in rows(&data["inventory"]) {
            let abilities = rows(&card["abilities"]).iter();
            out.extend(abilities.map(|row| ability(card, row)));
        }
        let round = whole(&data["round_token"]);
        let hands: Vec<String> = self
            .hands(who)
            .into_iter()
            .map(|item| {
                let ready = round >= whole(&data["hand_ready"][item.as_str()]);
                item + if ready {
                    ""
                } else {
                    " (readied, active next round)"
                }
            })
            .collect();
        let fight = if self.in_combat(who) {
            let round = self.combat_round(who);
            format!("; IN COMBAT — round {round} — only an active hand item may be played")
        } else {
            "; out of combat — pack items may be used".into()
        };
        let hands = either(hands.join(", "), "(empty)");
        out.push(format!("      hands: {hands}{fight}"));
        let seen = self
            .first_pc()
            .map(|who| ids(&self.scene(&who)["revealed"]))
            .unwrap_or_default();
        let quick: Vec<String> = self
            .objects_here()
            .filter(|row| truthy(&row["data"]["improvised"]) && has(&seen, &raw_text(&row["id"])))
            .map(|row| raw_text(&row["name"]))
            .collect();
        if !quick.is_empty() {
            out.push(format!(
                "      improvised within reach (same-round quick actions): {}",
                quick.join(", ")
            ));
        }
    }

    /// The people to perform, and what would change their minds.
    fn cast_told(
        &self,
        who: Option<&str>,
        captain_gone: bool,
        script: &Value,
        out: &mut Vec<String>,
    ) {
        let here = self.here();
        let cast: Vec<&Value> = rows(&script["npcs"])
            .iter()
            .filter(|person| match self.by_id(&raw_text(&person["id"])) {
                Some(live) => self.stands_here(live, captain_gone),
                None => {
                    let at = &person["data"]["location"];
                    !truthy(at) || *at == here.as_str()
                }
            })
            .collect();
        if cast.is_empty() {
            if truthy(&script["npcs"]) {
                out.push("No NPC is here.".into());
            }
            return;
        }
        out.push("NPCs here (perform them; do not turn them into choices):".into());
        for person in &cast {
            let lines = performed(person);
            let lines = lines.iter().flat_map(|line| line.split('\n'));
            out.extend(lines.map(|line| format!("  {line}")));
        }
        let here: Vec<String> = cast.iter().map(|row| raw_text(&row["id"])).collect();
        let links: Vec<&Value> = rows(&self.campaign["edges"])
            .iter()
            .filter(|edge| edge["relation"] == "reacts_to" && has(&here, &raw_text(&edge["src"])))
            .collect();
        if !links.is_empty() {
            out.push("Attitude links (play a shift only when it says MET):".into());
        }
        for edge in links {
            let (person, id) = (raw_text(&edge["src"]), raw_text(&edge["dst"]));
            let fact = rows(&self.campaign["facts"])
                .iter()
                .find(|fact| fact["id"] == id.as_str())
                .filter(|fact| who.is_some_and(|who| has(&ids(&fact["known_by"]), who)));
            out.push(match fact {
                Some(fact) => format!(
                    "  - {person} reacts to {id} [MET]: {}",
                    raw_text(&fact["text"])
                ),
                None => format!("  - {person} reacts to {id} [not yet]"),
            });
        }
    }

    /// What the player has made out here, and what they can read.
    fn scene_told(&self, who: Option<&str>, captain: Option<&str>, out: &mut Vec<String>) {
        out.extend(self.captain_told(who, captain));
        let scene = who.map_or(&Value::Null, |who| self.scene(who));
        let revealed = ids(&scene["revealed"]);
        let noticed: Vec<String> = self
            .of_kind("object")
            .filter(|row| has(&revealed, &raw_text(&row["id"])))
            .filter(|row| !truthy(&row["data"]["improvised"]))
            .map(|row| raw_text(&row["name"]))
            .collect();
        let places = ids(&scene["features"]);
        if !places.is_empty() {
            out.push(format!("Places the player can see: {}.", places.join(", ")));
        }
        out.push(if !noticed.is_empty() {
            format!(
                "Within reach: {}. Do not name any other object.",
                noticed.join(", ")
            )
        } else if scene["look"] == "fail" {
            "Their last look found nothing new. What is openly here is still visible; do not name \
             what the place is hiding."
                .into()
        } else {
            "Only the places listed above are visible. Do not name a hidden place or an \
             unrevealed object."
                .into()
        });
        let Some(who) = who else { return };
        let pages: Vec<String> = self
            .of_kind("object")
            .filter(|row| !Self::page(row).is_empty() && self.can_read(who, row))
            .map(|row| format!("{} ({})", raw_text(&row["id"]), raw_text(&row["name"])))
            .collect();
        if !pages.is_empty() {
            out.push(format!(
                "Pages they can read: {}. If their words read, examine, or study one of these, \
                 emit {{\"type\": \"read\", \"actor\": \"pc\", \"item\": \"<id>\"}}. Do not roll. \
                 The engine returns the page. Do not invent what it says, and do not name a page \
                 that is not in this list.",
                pages.join(", ")
            ));
        }
    }

    /// Aims, and what has happened of late.
    fn record_told(&self, out: &mut Vec<String>) {
        let aims = &self.campaign["objectives"];
        if truthy(aims) {
            out.push("Objectives:".into());
            for (name, aim) in aims.as_object().into_iter().flatten() {
                let set = |key: &str, unset: &str| match aim.get(key) {
                    Some(value) => shown(value),
                    None => unset.into(),
                };
                out.push(format!(
                    "  - {name}: {} — {}",
                    set("status", "open"),
                    set("description", "")
                ));
            }
        }
        let events = rows(&self.campaign["event_log"]);
        let gates: Vec<&Value> = events
            .iter()
            .rev()
            .filter(|row| row["type"] == "ability_used" && truthy(&row["payload"]["gate"]))
            .take(3)
            .collect();
        if !gates.is_empty() {
            out.push("Recent gate outcomes (why the DC shifted):".into());
        }
        for row in gates.into_iter().rev() {
            let used = &row["payload"];
            let gate = &used["gate"];
            let at = |key: &str| shown(&gate[key]);
            out.push(format!(
                "  - {}.{}: d20 {} +{} = {} vs DC {} -> {} (base {}, env {:+}, target {:+})",
                shown(&used["item"]),
                shown(&used["ability"]),
                at("d20"),
                at("proficiency"),
                at("total"),
                at("effective_dc"),
                at("outcome"),
                at("base_dc"),
                whole(&gate["env_mod"]),
                whole(&gate["target_mod"])
            ));
        }
        let latest = |list: &'static str| {
            let list = rows(&self.campaign[list]);
            &list[list.len().saturating_sub(6)..]
        };
        let rolls = latest("roll_log");
        if !rolls.is_empty() {
            out.push("Recent rolls:".into());
        }
        for roll in rolls {
            let mut line = format!(
                "  - {}: {} = {}",
                shown(&roll["purpose"]),
                shown(&roll["formula"]),
                shown(&roll["total"])
            );
            if truthy(&roll["outcome"]) {
                line += &format!(" ({})", shown(&roll["outcome"]));
            }
            out.push(line);
        }
        let events: Vec<String> = latest("event_log")
            .iter()
            .map(|event| raw_text(&event["type"]))
            .collect();
        if !events.is_empty() {
            out.push(format!("Recent events: {}", events.join(", ")));
        }
    }
}

/// The scenario's own words, which the model is given beside the state.
pub(in crate::catalogue_play) fn script(document: &Value) -> Value {
    let key = |row: &Value| either(raw_text(&row["id"]), raw_text(&row["name"]));
    let places: serde_json::Map<String, Value> = rows(&document["locations"])
        .iter()
        .map(|row| {
            let kept = crate::catalogue_play::start::location(row);
            let place = json!({
                "name": raw_text(&row["name"]), "description": kept["description"],
                "modifies": kept["modifies"], "environment": kept["environment"],
                "exits": kept["exits"],
            });
            (key(row), place)
        })
        .collect();
    let npcs: Vec<Value> = rows(&document["npcs"])
        .iter()
        .map(|row| {
            json!({"id": key(row), "name": raw_text(&row["name"]),
                   "data": crate::catalogue_play::start::npc(row)})
        })
        .collect();
    json!({
        "title": raw_text(&document["title"]), "description": raw_text(&document["description"]),
        "voice": text(&document["voice"]), "places": places, "npcs": npcs,
    })
}
