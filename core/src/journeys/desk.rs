//! A small table for trying a document out. It holds what a receipt returns
//! and submits the same commands a live table submits, so the opening hand,
//! the offers and every result are the ones players will get.
use super::expand;
use crate::questions;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(crate) mod bench;

/// What a tester presses to let the time of an open question run out. No clock
/// runs while a rule is tried out.
pub const TIME_UP: &str = "time-up";
/// How the answers a tester gives for the GM begin.
const GM: &str = "gm-";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// `pc`, `npc` or `enemy`.
    pub kind: String,
    /// The authored foe this stands for, if it is one.
    pub template: String,
    pub location: String,
    /// What the scenario writes on this character: its numbers and its damage.
    #[serde(default)]
    pub numbers: BTreeMap<String, i64>,
    #[serde(default)]
    pub damage: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    document: Value,
    people: Vec<Person>,
    seed: String,
    variant: String,
    state: Map<String, Value>,
    facts: BTreeMap<String, BTreeSet<String>>,
    /// The question a player still has to answer.
    open: Option<Value>,
    asked: Value,
    rolled: usize,
    /// What a saved test case decides ahead and wants to know. Empty in a try.
    #[serde(skip)]
    bench: bench::Bench,
}

/// What one command did, in words a player would see.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Told {
    pub waiting: String,
    pub success: Option<bool>,
    pub says: Vec<String>,
    pub rolls: Vec<Value>,
}

/// What a finished rule said aloud.
fn spoken(body: &Value) -> Vec<String> {
    (body["events"].as_array().into_iter().flatten())
        .filter(|row| row["id"] == "say")
        .filter_map(|row| row["payload"]["text"].as_str().map(str::to_string))
        .collect()
}

impl Desk {
    pub fn new(document: &Value, people: Vec<Person>, seed: &str) -> Result<Self, String> {
        Ok(Self {
            document: crate::input_sources::lower(expand(document)?)?,
            people,
            seed: seed.into(),
            ..Self::default()
        })
    }

    /// Play this variant, or the plain game. A table these rules cannot serve is
    /// refused here, before anything is dealt.
    pub fn set_up(mut self, variant: &str) -> Result<Self, String> {
        match crate::setup::refuses(&self.document, self.seats().len(), variant) {
            Some(why) => Err(why),
            None => {
                self.variant = variant.into();
                Ok(self)
            }
        }
    }

    /// The document with every pile as this table opens it: shuffled and dealt.
    /// A page that tries one written action starts from the hands players get.
    pub fn dealt(&self) -> Result<Value, String> {
        let mut document = self.document.clone();
        // The same rules, with who is in which team.
        let marked = self.session("")["document"].take();
        let seats: Vec<String> = self.seats().iter().map(|seat| seat.to_string()).collect();
        let view = self.view(seats.first().map_or("", String::as_str));
        let view = super::offer::seat(&view)?;
        let zones = view["zones"].as_object().cloned().unwrap_or_default();
        for zone in document["zones"].as_array_mut().into_iter().flatten() {
            let id = zone["id"].as_str().unwrap_or("").to_string();
            if !crate::piles::personal(zone) && !crate::piles::of_team(zone) {
                if let Some(cards) = zones.get(&id) {
                    zone["initial"] = cards.clone();
                }
                continue;
            }
            for seat in &seats {
                let key = crate::piles::stored_key(&marked, &zones, &id, seat);
                if let Some(cards) = zones.get(&key) {
                    zone["starts"][seat] = cards.clone();
                }
            }
        }
        Ok(document)
    }

    pub fn people(&self) -> &[Person] {
        &self.people
    }

    /// The seat that has a question open. When a rule put it to other seats, the
    /// first of them that has not answered.
    pub fn asking(&self) -> Option<&str> {
        let pause = &self.open.as_ref()?["pause"];
        let acting = self.asked["actor"].as_str();
        if questions::waits_for(pause, "").is_none() {
            return acting;
        }
        self.seats()
            .into_iter()
            .find(|seat| questions::waits_for(pause, seat) == Some(true))
    }

    /// Whether the open question still waits for this seat's answer.
    pub fn waits_for(&self, seat: &str) -> bool {
        let open = self.open.as_ref();
        open.is_some_and(|open| questions::waits_for(&open["pause"], seat) == Some(true))
    }

    fn place(&self, person: &Person) -> String {
        self.state
            .get("journey")
            .and_then(|journey| journey["at"][&person.id].as_str())
            .unwrap_or(if person.location.is_empty() {
                "table"
            } else {
                &person.location
            })
            .into()
    }

    fn journey(&self) -> Value {
        let mut journey = self.state.get("journey").cloned().unwrap_or(json!({}));
        journey["seed"] = json!(self.seed);
        if !self.variant.is_empty() {
            journey["variant"] = json!(self.variant);
        }
        journey["cast"] = Value::Object(
            self.people
                .iter()
                .map(|person| {
                    let row = json!({"kind": person.kind, "name": person.name, "alive": true,
                        "hidden": false, "template": person.template, "location": self.place(person),
                        "numbers": person.numbers, "damage": person.damage});
                    (person.id.clone(), row)
                })
                .collect(),
        );
        journey
    }

    fn seats(&self) -> Vec<&str> {
        let players = self.people.iter().filter(|person| person.kind == "pc");
        let mut seats: Vec<&str> = players.map(|person| person.id.as_str()).collect();
        let names: Vec<String> = seats.iter().map(|seat| seat.to_string()).collect();
        let order = crate::setup::seated(&self.document, &self.seed, &names);
        let first = seats
            .iter()
            .position(|seat| order.first().is_some_and(|first| first == seat));
        seats.rotate_left(first.unwrap_or(0));
        seats
    }

    /// Who sits here, in which team and role, and who plays whom.
    fn seating(&self) -> Value {
        let seats: Vec<String> = self.seats().iter().map(|seat| seat.to_string()).collect();
        let kept = self.state.get("seating").unwrap_or(&Value::Null);
        let mut seating = crate::seats::seating(kept, &seats);
        crate::teams::start(&self.document, &mut seating, &self.seed, &seats);
        seating
    }

    /// What each seat's dice are now. Nobody here has a sheet to bring them on.
    fn dice(&self) -> Value {
        let mut dice = self.state.get("dice").cloned().unwrap_or(json!({}));
        if let Some(sample) = crate::symbol_dice::sample(&self.document) {
            for seat in self.seats() {
                if dice[seat].is_null() {
                    dice[seat] = sample.clone();
                }
            }
        }
        dice
    }

    fn known(&self, actor: &str) -> Value {
        json!(self.facts.get(actor).cloned().unwrap_or_default())
    }

    fn list(&self, key: &str) -> Value {
        self.document.get(key).cloned().unwrap_or(json!([]))
    }

    fn by_id(&self, key: &str) -> Value {
        let rows = self.list(key);
        Value::Object(
            rows.as_array()
                .into_iter()
                .flatten()
                .filter_map(|row| Some((row["id"].as_str()?.to_string(), row.clone())))
                .collect(),
        )
    }

    fn story_facts(&self) -> Vec<String> {
        self.document["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| row["id"].as_str().map(str::to_string))
            .collect()
    }

    fn view(&self, actor: &str) -> Value {
        let people: Vec<Value> = self
            .people
            .iter()
            .map(|person| {
                json!({"id": person.id, "name": person.name, "kind": person.kind, "alive": true,
                    "hidden": false, "template": person.template, "location": self.place(person)})
            })
            .collect();
        let here = self.people.iter().find(|person| person.id == actor);
        let kept = |key: &str, empty: Value| self.state.get(key).cloned().unwrap_or(empty);
        let mut seating = crate::teams::seen(&self.document, &self.seating(), actor);
        seating["turn"] = self.turn();
        let mut marked = json!({"zones": self.list("zones")});
        crate::teams::mark_piles(&mut marked, &self.seating());
        // Before a character's first action they hold what the rules give them.
        let held = self.state.get("zones").and_then(Value::as_object).cloned();
        let mut piles = held.unwrap_or_else(|| crate::staged::shared_piles(&self.document));
        crate::piles::seed_personal(&marked, &mut piles, actor);
        let mut view = json!({
            "actor": actor, "kind": here.map_or("", |person| &person.kind), "present": here.is_some(),
            "alive": true, "ended": self.state.get("ended").is_some_and(|ended| !ended.is_null()),
            "location": here.map(|person| self.place(person)).unwrap_or_default(),
            "seats": people.iter().filter(|row| row["kind"] == "pc").collect::<Vec<_>>(),
            "scene_actors": people,
            "procedures": self.document["procedures"], "instruments": self.list("instruments"),
            "resources": self.by_id("resources"), "tracks": self.by_id("tracks"),
            "zones": piles, "zone_meta": marked["zones"],
            "cards": crate::piles::seed_cards(&crate::piles::live_doc(&self.document, &kept("cards", Value::Null))),
            "presents": self.document["presents"],
            "values": kept("values", json!({})), "conditions": kept("conditions", json!([])),
            "condition_meta": self.list("conditions"), "profile": {},
            "known_facts": self.known(actor), "scenario_facts": self.story_facts(),
            "done_procs": kept("done_procs", json!([])), "dice": self.dice(),
            "journeys": self.document["journeys"], "journey": self.journey(),
            "turns": self.document["turns"],
            "table": self.document["table"], "seating": seating,
        });
        crate::card_play::carry(&self.document, &mut view);
        if crate::boards::play::used(&self.document) {
            view["boards"] = self.document["boards"].clone();
            view["on_boards"] = crate::boards::unseen::seen(&self.document, &self.boards(), actor);
        }
        if crate::scoring::used(&self.document) {
            let mut session = self.session(actor);
            session["seating"] = view["seating"].clone();
            let read =
                crate::seat_view::score(session, &self.document, &view["seats"], Some(actor));
            view["score"] = read.unwrap_or_default();
        }
        view["sealed"] = crate::commitments::left(&kept("sealed", Value::Null));
        view["observed"] = kept("observed", Value::Null);
        view["signals"] = kept("signals", Value::Null);
        view["pushed"] = kept("pushed", Value::Null);
        for part in ["drawings", "physical"] {
            view[part] = kept(part, Value::Null);
        }
        for part in ["canvases", "props"] {
            view[part] = self.document[part].clone();
        }
        view["surfaces"] = self.document["surfaces"].clone();
        if let Some(open) = &self.open {
            let mut open = open.clone();
            if open["pause"]["pick"].is_object() {
                open["document"] = self.document.clone();
                open = crate::executor::fresh_question(open);
            }
            view["pending"] = json!({"decision": "try", "actor": self.asking(),
                "pause": open["pause"]});
        }
        view
    }

    fn boards(&self) -> Value {
        let seats: Vec<String> = self.seats().into_iter().map(str::to_string).collect();
        let kept = self.state.get("boards").unwrap_or(&Value::Null);
        crate::boards::play::deal(&self.document, kept, &seats)
    }

    /// Where this table stands in its round, with the order worked out.
    fn turn(&self) -> Value {
        if !crate::turns::used(&self.document) {
            return Value::Null;
        }
        let session = crate::executor::rank_turn(self.session(""));
        session.map_or(Value::Null, |session| session["seating"]["turn"].clone())
    }

    /// What waits for the GM: the question, and each answer by the name it has.
    pub fn gm_asked(&self) -> Option<(String, Vec<(String, Value)>)> {
        let pause = &self.open.as_ref()?["pause"];
        let allowed = pause["external"]["allowed"].as_array();
        let allowed = allowed.filter(|_| pause["participant"] == "gm")?;
        let named = |row: &Value| {
            let value = row.get("value").unwrap_or(row);
            let name = row.get("label").unwrap_or(value);
            let name = name
                .as_str()
                .map_or_else(|| name.to_string(), str::to_string);
            (name, value.clone())
        };
        let asked = pause["prompt"].as_str().unwrap_or("").to_string();
        Some((asked, allowed.iter().map(named).collect()))
    }

    /// Answer as the GM.
    pub fn rule(&mut self, value: &Value) -> Result<Told, String> {
        let open = self.open.clone().filter(|_| self.gm_asked().is_some());
        let mut session = open.ok_or("Nothing waits for the GM")?;
        let acting = self.asked["actor"].as_str().unwrap_or("").to_owned();
        session["document"] = self.document.clone();
        let mut command = json!({"schema": 1, "type": "answer", "actor": acting,
            "choice": {"value": value}, "facts": self.story_facts()});
        if self.asked["target"].is_string() {
            command["view"] = self.view(&acting);
        }
        self.apply(session, command, &acting)
    }

    /// The seat's own screen: its offers, balances, piles and journey.
    pub fn panel(&self, actor: &str) -> Result<Value, String> {
        let shown = crate::offers::offers(&self.view(actor).to_string())?;
        let mut shown: Value = serde_json::from_str(&shown).map_err(|err| err.to_string())?;
        if let Some(actions) = shown["actions"].as_array_mut() {
            actions.extend(self.gm_answers());
        }
        let timed = self.open.as_ref().map(|open| &open["pause"]["time"]);
        if timed.is_some_and(Value::is_object) {
            if let Some(actions) = shown["actions"].as_array_mut() {
                actions.push(json!({"id": TIME_UP, "label": "Let time run out", "blocked": ""}));
            }
        }
        Ok(shown)
    }

    /// What the GM can answer. No GM sits at this table, so the tester speaks for them.
    fn gm_answers(&self) -> Vec<Value> {
        let pause = self
            .open
            .as_ref()
            .map_or(&Value::Null, |open| &open["pause"]);
        if pause["participant"] != "gm" || !pause["external"].is_object() {
            return vec![];
        }
        let external = &pause["external"];
        let allowed = external["allowed"].as_array().into_iter().flatten();
        let rows: Vec<Value> = allowed
            .enumerate()
            .filter_map(|(at, row)| {
                let words = row["label"]
                    .as_str()
                    .or(row["id"].as_str())
                    .or(row.as_str())?;
                Some(json!({"id": format!("{GM}{at}"), "blocked": "",
                    "label": format!("The GM answers: {words}")}))
            })
            .collect();
        if !rows.is_empty() {
            return rows;
        }
        let domain = &external["domain"];
        let label = match (domain["min"].as_i64(), domain["max"].as_i64()) {
            (Some(min), Some(max)) => format!("The GM answers, from {min} to {max}"),
            _ => "The GM answers".into(),
        };
        vec![json!({"id": format!("{GM}write"), "label": label, "blocked": "", "write": 40})]
    }

    /// What the GM said, as the rules read it.
    fn gm_said(&self, action: &str, words: &str) -> Option<Value> {
        let answers = self.gm_answers();
        answers.iter().find(|row| row["id"] == action)?;
        let pause = &self.open.as_ref()?["pause"];
        let at = action.strip_prefix(GM)?.parse::<usize>();
        Some(match at {
            Ok(at) => match &pause["external"]["allowed"][at] {
                row if row["id"].is_string() => row["id"].clone(),
                row => row.clone(),
            },
            Err(_) => match words.trim().parse::<i64>() {
                Ok(number) => json!(number),
                Err(_) => json!(words.trim()),
            },
        })
    }

    fn session(&self, actor: &str) -> Value {
        let mut session = Value::Object(self.state.clone());
        session["document"] = self.document.clone();
        let seating = self.seating();
        crate::teams::mark_piles(&mut session["document"], &seating);
        session["seating"] = seating;
        session["dice"] = self.dice();
        session["journey"] = self.journey();
        session["seats"] = json!(self.seats());
        session["facts"] = self.known(actor);
        session["external_roller"] = json!(true);
        if crate::boards::play::used(&self.document) {
            session["boards"] = self.boards();
        }
        self.bench.watch(&mut session);
        session
    }

    fn apply(&mut self, session: Value, command: Value, actor: &str) -> Result<Told, String> {
        let read = |raw: String| -> Result<Value, String> {
            serde_json::from_str(&raw).map_err(|err| err.to_string())
        };
        let heard = crate::commitments::heard(&session);
        let mut body = read(crate::executor::apply_command(
            &session.to_string(),
            &command.to_string(),
        )?)?;
        let mut told = Told::default();
        let mut rolled = self.rolled;
        // The same bound the live host keeps.
        for _ in 0..100 {
            if body["status"] != "waiting_roll" {
                break;
            }
            let pause = body["waiting"].clone();
            let count = pause["count"].as_u64().unwrap_or(0);
            let mut face = |sides: usize| {
                rolled += 1;
                super::state::draw(&self.seed, "try", rolled, sides) as i64 + 1
            };
            let supply = &pause["supply"];
            let given = self.bench.given(&pause)?;
            let mut faces: Value = match supply.as_array().filter(|rows| !rows.is_empty()) {
                Some(_) => {
                    let sides = pause["tickets"].as_u64().unwrap_or(1) as usize;
                    let tickets: Vec<i64> = (0..count).map(|_| face(sides)).collect();
                    crate::executor::weighted_faces(supply, tickets)?
                }
                None => {
                    let sides = pause["sides"].as_u64().unwrap_or(0) as usize;
                    json!((0..count).map(|_| face(sides)).collect::<Vec<i64>>())
                }
            };
            self.bench.replace(given, &mut faces);
            told.rolls.push(faces.clone());
            body = read(crate::executor::resume(
                &body["session"].to_string(),
                &json!({"faces": faces}).to_string(),
                false,
            )?)?;
        }
        let body = read(crate::executor::complete_command(
            &body.to_string(),
            &command.to_string(),
        )?)?;
        self.bench.keep(&body);
        // Also where the rule goes on to ask something else.
        let name = |seat: &str| {
            let found = self.people.iter().find(|person| person.id == seat);
            found.map_or(seat, |person| &person.name).to_string()
        };
        told.says = crate::table_talk::lines(&body, heard, name);
        told.says
            .extend(crate::commitments::told(&body, heard, name));
        match body["status"].as_str().unwrap_or("") {
            // Called off, so the question is over and the table goes on.
            "cancelled" => {
                self.state_after(&body);
                self.open = None;
                self.asked = Value::Null;
                let why = body["reason"].as_str().unwrap_or("cancelled");
                return Err(why.into());
            }
            "completed" | "ticked" => {
                self.state_after(&body);
                self.open = None;
                self.asked = Value::Null;
                let learners: Vec<String> = if command["type"] == "end_turn" {
                    self.seats().iter().map(|seat| seat.to_string()).collect()
                } else {
                    vec![actor.to_string()]
                };
                for fact in body["receipt"]["grants"].as_array().into_iter().flatten() {
                    for seat in &learners {
                        self.facts
                            .entry(seat.clone())
                            .or_default()
                            .insert(fact.as_str().unwrap_or("").into());
                    }
                }
                told.success = body["outputs"]["success"].as_bool();
                told.says.extend(spoken(&body));
            }
            "waiting_choice" | "waiting_reaction" | "waiting_participant" => {
                self.state_after(&body);
                let mut held = body["session"].clone();
                if let Some(held) = held.as_object_mut() {
                    held.remove("document");
                }
                told.waiting = body["waiting"]["prompt"].as_str().unwrap_or("").into();
                self.open = Some(held);
                self.asked = json!({"actor": actor, "target": command["target"].as_str()
                    .or_else(|| self.asked["target"].as_str())});
            }
            other => {
                let reason = body["reason"].as_str().filter(|text| !text.is_empty());
                return Err(reason.unwrap_or(other).to_string());
            }
        }
        self.rolled = rolled;
        Ok(told)
    }

    /// What the table holds now. A receipt leaves out what only later actions read.
    fn state_after(&mut self, body: &Value) {
        let Some(state) = body["receipt"]["state"].as_object() else {
            return;
        };
        self.state = state.clone();
        for part in crate::table_talk::STAYS {
            if !body["session"][part].is_null() {
                self.state
                    .insert(part.into(), body["session"][part].clone());
            }
        }
    }

    /// Press one of the seat's offers. An answer to an open question is one too.
    pub fn press(
        &mut self,
        actor: &str,
        action: &str,
        target: Option<&str>,
    ) -> Result<Told, String> {
        self.answer(actor, action, target, "")
    }

    /// Press an offer that may ask for words, with what was written.
    pub fn answer(
        &mut self,
        actor: &str,
        action: &str,
        target: Option<&str>,
        words: &str,
    ) -> Result<Told, String> {
        let facts = self.story_facts();
        if let Some(open) = self.open.clone() {
            if action == TIME_UP && open["pause"]["time"].is_object() {
                let acting = self.asked["actor"].as_str().unwrap_or(actor).to_owned();
                let mut command = json!({"schema": 1, "type": "clock", "do": "out",
                    "now": crate::timers::ends(&open["pause"]["time"]), "facts": facts});
                command["view"] = self.view(&acting);
                let mut session = open;
                session["document"] = self.document.clone();
                return self.apply(session, command, &acting);
            }
            if let Some(said) = self.gm_said(action, words) {
                let acting = self.asked["actor"].as_str().unwrap_or(actor).to_owned();
                let command = json!({"schema": 1, "type": "answer", "actor": "gm",
                    "choice": {"value": said}, "facts": facts});
                let mut session = open;
                session["document"] = self.document.clone();
                return self.apply(session, command, &acting);
            }
            let options = open["pause"]["options"].as_array().cloned();
            let index = action
                .rsplit('-')
                .next()
                .and_then(|at| at.parse::<usize>().ok());
            let mut pressed = json!({"actor": actor, "text": words});
            if action.ends_with("-sketch") {
                pressed["picked"] = serde_json::from_str(words).unwrap_or(Value::Null);
            }
            let sealed = crate::commitments::pressed(&open["pause"], "try", action, &pressed);
            let choice = if let Some(choice) = sealed {
                choice
            } else if action.ends_with("-write") && open["pause"]["write"].is_i64() {
                json!({"text": words})
            } else if action.ends_with("-pick") && open["pause"]["pick"].is_object() {
                let picked: Value = serde_json::from_str(words).unwrap_or(Value::Null);
                json!({"picked": picked})
            } else if action.ends_with("-launch") && open["pause"]["launch"].is_object() {
                let push: Value = serde_json::from_str(words).unwrap_or(Value::Null);
                json!({"push": push})
            } else {
                index
                    .filter(|_| action.starts_with("answer-"))
                    .and_then(|at| Some(json!({"option": options?.get(at)?["id"]})))
                    .ok_or("Resolve the open choice before another action")?
            };
            match questions::waits_for(&open["pause"], actor) {
                Some(false) => return Err("Waiting for another player".into()),
                None if self.asked["actor"] != actor => {
                    return Err("Waiting for the acting player".into())
                }
                _ => {}
            }
            // What happens next still happens to whoever began the action.
            let acting = self.asked["actor"].as_str().unwrap_or(actor).to_owned();
            let mut session = open;
            session["document"] = self.document.clone();
            let mut command = json!({"schema": 1, "type": "answer", "actor": actor,
                "choice": choice, "facts": facts});
            command["choice"]["actor"] = json!(actor);
            if self.asked["target"].is_string() {
                command["view"] = self.view(&acting);
            }
            return self.apply(session, command, &acting);
        }
        if matches!(action, "end-turn" | "pass-turn") {
            let mut command = json!({"schema": 1, "type": "end_turn", "actor": actor, "facts": facts,
                "view": self.view(actor)});
            if action == "pass-turn" {
                command["pass"] = json!(true);
            }
            return self.apply(self.session(actor), command, actor);
        }
        let mut command = json!({"schema": 1, "type": "play", "procedure": action, "actor": actor,
            "view": self.view(actor), "inputs": {"actor": actor}, "facts": facts});
        if let Some(target) = target {
            command["target"] = json!(target);
        }
        self.apply(self.session(actor), command, actor)
    }
}
