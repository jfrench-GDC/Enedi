//! The executor's side of [`crate::journeys`]: the state only a journey keeps,
//! and what follows from a turn ending, a clock filling or a card arriving.
use super::{
    card_id, clamp, fact_ids, fact_known, i64_of, int_or_zero, json_str, take_card, truthy, Frame,
    Obj, Runner,
};
use crate::journeys::chains::LONGEST_SETTLE;
use crate::journeys::state::{self, Guard, State, Table};
use crate::journeys::{Cost, Effect, Journeys, Who};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::rc::Rc;

pub(crate) const FOE_WAITS: &str = "A foe has not acted yet";
const LONGEST_CHAIN: usize = 32;
/// The source of a balance spent to raise a roll. A refund never returns it.
const BOOST: &str = "boost";

impl Table for Runner {
    fn amount(&self, resource: &str, actor: &str) -> i64 {
        self.values
            .get(&self.slot(resource, actor))
            .or_else(|| self.balance(resource)?.get("initial"))
            .and_then(i64_of)
            .unwrap_or(0)
    }
    fn clock(&self, track: &str, actor: &str) -> i64 {
        self.track(track, actor).1
    }
    fn knows(&self, fact: &str) -> bool {
        fact_known(&self.facts, &json!(fact))
    }
    fn afflicted(&self, status: &str, actor: &str) -> bool {
        self.conditions.iter().any(|row| {
            row.get("id").and_then(Value::as_str) == Some(status)
                && row.get("owner").and_then(Value::as_str) == Some(actor)
        })
    }
    fn pile(&self, zone: &str, actor: &str) -> Vec<String> {
        let key = crate::piles::stored_key(&self.doc, &self.zones, zone, actor);
        self.zones
            .get(&key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(card_id)
            .collect()
    }
    fn state(&self) -> &State {
        &self.journey
    }
}

/// Lands once for the table when nobody in particular caused it.
fn shared_effect(runner: &Runner, effect: &Effect) -> bool {
    let personal = |rows: &Obj, id: &str, otherwise: &str| {
        rows.get(id)
            .and_then(|row| row.get("owner"))
            .and_then(Value::as_str)
            .unwrap_or(otherwise)
            == "personal"
    };
    match effect {
        Effect::Change { resource, who, .. } => {
            *who == Who::Party || !personal(&runner.resources, resource, "personal")
        }
        Effect::Clock { track, .. } => !personal(&runner.tracks, track, "shared"),
        Effect::Status { who, .. }
        | Effect::Injure { who, .. }
        | Effect::Bond { who, .. }
        | Effect::Die { who }
        | Effect::Dismiss { who }
        | Effect::Teach { who, .. }
        | Effect::Break { who, .. }
        | Effect::Gain { who, .. }
        | Effect::Lose { who, .. }
        | Effect::Token { who, .. } => *who == Who::Party,
        Effect::Mark { .. } | Effect::Conflict { .. } => false,
        Effect::Project { project, .. } => (runner.book.as_ref())
            .and_then(|book| crate::projects::project(book, project))
            .is_some_and(|row| row.common),
        Effect::Learn { .. }
        | Effect::Climate { .. }
        | Effect::Aim { .. }
        | Effect::Calm { .. }
        | Effect::Bring { .. }
        | Effect::Send { .. }
        | Effect::Away { .. }
        | Effect::End { .. } => true,
        Effect::Draw { to, .. } => {
            !crate::piles::zone_meta(&runner.doc, to).is_some_and(crate::piles::personal)
        }
        Effect::Go { .. } | Effect::Grant { .. } | Effect::Find { .. } | Effect::Table { .. } => {
            false
        }
    }
}

impl Runner {
    /// Seat the journey state a session carries, opening it the first time.
    pub(super) fn restore_journey(&mut self, data: &Value) {
        let Some(book) = self.book.clone() else {
            return;
        };
        self.journey = data
            .get("journey")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for zone in self
            .doc
            .get("zones")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = zone.get("id").and_then(Value::as_str).unwrap_or("");
            if !crate::piles::personal(zone) && !self.zones.contains_key(id) {
                self.zones
                    .insert(id.into(), zone.get("initial").cloned().unwrap_or(json!([])));
            }
        }
        // Shared balances and clocks start where the author set them.
        for (rows, tracked) in [(self.resources.clone(), false), (self.tracks.clone(), true)] {
            for (id, meta) in &rows {
                let key = if tracked {
                    let slot = crate::offers::track_slot(meta, id, "");
                    if slot.len() == 3 {
                        continue;
                    }
                    super::py_key(&slot)
                } else if matches!(
                    meta.get("owner").and_then(Value::as_str),
                    None | Some("personal")
                ) {
                    continue;
                } else if meta["owner"] == "location" && book.travel.is_some() {
                    for place in &book.places {
                        let start = place.holds.get(id).map(|held| json!(held));
                        let start = start.or_else(|| meta.get("initial").cloned());
                        self.values
                            .entry(super::py_key(&[
                                json!(format!("place:{}", place.id)),
                                json!(id),
                            ]))
                            .or_insert(start.unwrap_or(json!(0)));
                    }
                    continue;
                } else {
                    self.slot(id, "")
                };
                let initial = meta.get("initial").cloned().unwrap_or(json!(0));
                self.values.entry(key).or_insert(initial);
            }
        }
        state::open(
            &book,
            &self.doc,
            &mut state::Opening {
                state: &mut self.journey,
                zones: &mut self.zones,
                values: &mut self.values,
            },
        );
        // Each command starts where the last one left the shuffle, so a pile
        // is not put back in the same order every time. A live table's own dice
        // are saved with its session and go on from there.
        if let Some(state) = self.journey.get("rng").filter(|_| !self.rng.fair) {
            self.rng = super::Rng::from_value(&json!({"state": state}));
        }
    }

    pub(super) fn journey_value(&self) -> Value {
        let mut out = self.journey.clone();
        out.insert("rng".into(), self.rng.to_value()["state"].clone());
        Value::Object(out)
    }

    pub(super) fn acting(&self) -> String {
        self.stack
            .last()
            .and_then(|frame| frame.map.get("actor"))
            .and_then(Value::as_str)
            .unwrap_or("table")
            .to_string()
    }

    fn local(&self, name: &str) -> Value {
        self.stack
            .iter()
            .rev()
            .find_map(|frame| frame.map.get("locals")?.get(name))
            .cloned()
            .unwrap_or(Value::Null)
    }

    /// The chosen target, the person being spoken to, or the foe that is acting.
    pub(super) fn facing(&self) -> String {
        if !self.aim.is_empty() {
            return self.aim.clone();
        }
        if let Some(foe) = self.local("foe").as_str() {
            return foe.to_string();
        }
        self.stack
            .first()
            .and_then(|frame| frame.map.get("procedure")?.pointer("/journey/with"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    fn keep(&mut self, name: &str, value: Value, kind: &str) {
        self.bind(name, value, kind, "procedure", "temporary", "public");
    }

    /// The `journey` guard, read exactly as an offer reads it.
    pub(super) fn journey_guard(&self, node: &Value) -> Result<bool, String> {
        let Some(book) = self.book.clone() else {
            return Err("This table has no journeys".into());
        };
        let guard: Guard =
            serde_json::from_value(node.clone()).map_err(|err| format!("journey: {err}"))?;
        Ok(state::refusal(
            &book,
            self,
            &self.doc,
            &self.acting(),
            &self.facing(),
            &guard,
        )
        .is_none())
    }

    pub(super) fn journey_bonus(&self) -> Vec<(String, i64, String)> {
        let Some(book) = &self.book else {
            return Vec::new();
        };
        let rules: Vec<String> = self
            .stack
            .iter()
            .filter_map(|frame| frame.map.get("id")?.as_str().map(str::to_string))
            .collect();
        let mut out = state::bonuses(book, self, &self.acting(), &rules);
        if let Some(boost) = i64_of(&self.local("boost")).filter(|n| *n != 0) {
            out.push(("Spent".into(), boost, "boost".into()));
        }
        if let Some(bound) = i64_of(&self.local("bound")).filter(|n| *n != 0) {
            out.push(("Bond".into(), bound, "bond".into()));
        }
        out
    }

    pub(super) fn pile_full(&self, zone: &str, actor: &str) -> bool {
        self.book
            .as_ref()
            .is_some_and(|book| state::pile_full(book, self, actor, zone))
    }

    pub(super) fn reshuffles(&self, zone: &str) -> Option<String> {
        self.book
            .as_ref()?
            .cards
            .as_ref()?
            .reshuffle
            .get(zone)
            .cloned()
    }

    /// Ask the acting seat for one of `options`. `None` means the table waits.
    pub(super) fn ask(
        &mut self,
        step: &Value,
        options: &[(String, String)],
    ) -> Result<Option<String>, String> {
        let key = self.key_of(self.stack.len() - 1);
        if self.mem_get(&key, "value").is_none() {
            if self.queue.is_empty() {
                let rows: Vec<Value> = options
                    .iter()
                    .map(|(id, label)| json!({"id": id, "label": label}))
                    .collect();
                let prompt = step.get("prompt").cloned().unwrap_or(json!(""));
                self.pause_choice(&json!({"options": rows, "prompt": prompt}), &key);
                return Ok(None);
            }
            let next = self.queue.remove(0);
            self.mem_set(&key, "value", next);
        }
        let given = self.mem_get(&key, "value").cloned().unwrap_or(Value::Null);
        self.mem_remove(&key, "value");
        let picked = given
            .get("option")
            .or_else(|| given.get("value"))
            .map(json_str)
            .unwrap_or_else(|| json_str(&given));
        if !options.iter().any(|(id, _)| *id == picked) {
            return Err("Unknown option".into());
        }
        Ok(Some(picked))
    }

    fn card_label(&self, card: &str) -> String {
        crate::piles::card_meta(&self.live_doc(), card)
            .and_then(|row| row.get("label"))
            .and_then(Value::as_str)
            .filter(|label| !label.is_empty())
            .unwrap_or(card)
            .to_string()
    }

    pub(super) fn op_journey(&mut self, step: &Value) -> Result<&'static str, String> {
        let book = self
            .book
            .clone()
            .ok_or_else(|| "This table has no journeys".to_string())?;
        let actor = self.acting();
        let text = |key: &str| {
            step.get(key)
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        match text("do").as_str() {
            "apply" => {
                let list: Vec<Effect> = serde_json::from_value(step["effects"].clone())
                    .map_err(|err| format!("journey: {err}"))?;
                let roll = self.rolled(step)?;
                self.apply_effects(&book, &list, &actor, roll, 0)?;
            }
            // What a GM changes by hand. One who was down and has health again is up.
            "hand" => {
                let list: Vec<Effect> = serde_json::from_value(step["effects"].clone())
                    .map_err(|err| format!("journey: {err}"))?;
                self.apply_effects(&book, &list, &actor, None, 0)?;
                if step["rises"] == true {
                    let who = json!(self.facing());
                    if let Some(down) = self.journey.get_mut("down").and_then(Value::as_array_mut) {
                        down.retain(|one| *one != who);
                    }
                }
            }
            "row" => {
                let total = self.rolled(step)?.unwrap_or(0);
                let table = book.table(&text("table")).ok_or("That table is gone")?;
                let row = table
                    .rows
                    .iter()
                    .find(|row| (row.from..=row.to).contains(&total))
                    .ok_or("The table has no row for that roll")?
                    .clone();
                self.tell(&row.label);
                self.apply_effects(&book, &row.gives, &actor, None, 0)?;
            }
            "say" => self.tell(&text("text")),
            "ruling" => return self.op_ruling(&book, step),
            "tell" => return self.op_tell(&book, step),
            "body" => return self.op_body(&book, step),
            "bond" => return self.op_bond(&book, step),
            "power" => return self.op_power(&book, step),
            "conflict" => return self.op_conflict(&book, step),
            "project" => return self.op_project(&book, step),
            "craft" => return self.op_craft(&book, step),
            "career" => return self.op_career(&book, step),
            "count" => {
                let slot = state::nested(&mut self.journey, "done", &actor);
                if !slot.is_object() {
                    *slot = json!({});
                }
                let count = slot[text("deed")].as_i64().unwrap_or(0) + 1;
                slot[text("deed")] = json!(count);
            }
            "refund" => self.give_back(step)?,
            "boost" => {
                let resource = text("resource");
                let floor = self
                    .resources
                    .get(&resource)
                    .and_then(|row| row.get("min"))
                    .and_then(i64_of)
                    .unwrap_or(0);
                let most = step["max"]
                    .as_i64()
                    .unwrap_or(0)
                    .min(Table::amount(self, &resource, &actor) - floor)
                    .max(0);
                let mut spent = 0;
                if most > 0 {
                    let options: Vec<(String, String)> = (0..=most)
                        .map(|n| {
                            let label = if n == 0 {
                                "Spend nothing".to_string()
                            } else {
                                format!("Spend {n}")
                            };
                            (n.to_string(), label)
                        })
                        .collect();
                    let Some(picked) = self.ask(step, &options)? else {
                        return Ok("wait");
                    };
                    spent = picked.parse().unwrap_or(0);
                }
                if spent > 0 {
                    self.adjust_top(&resource, &actor, -spent, "cost", false, Some(BOOST))?;
                    self.spent += spent;
                }
                let adds = step["adds"].as_i64().unwrap_or(1);
                self.keep("boost", json!(spent.saturating_mul(adds)), "number");
            }
            "equip" => return self.equip(&book, step, &actor),
            "stow" => {
                let item = text("item");
                let copies = self.copies(&actor, &item, state::worn);
                let Some(copy) = self.which(step, &book, &copies)? else {
                    return Ok("wait");
                };
                self.edit_copy(&copy, |row| row["worn"] = json!(false));
            }
            "give" => {
                let item = text("item");
                let copies = self.copies(&actor, &item, |row| !state::worn(row));
                let Some(copy) = self.which(step, &book, &copies)? else {
                    return Ok("wait");
                };
                let to = self.facing();
                self.edit_copy(&copy, |row| row["owner"] = json!(to));
            }
            "charge" => {
                let item = text("item");
                let slotted = book.item(&item).is_some_and(|row| !row.slot.is_empty());
                let copies = self.copies(&actor, &item, |row| {
                    state::charges(row) > 0 && (!slotted || state::worn(row))
                });
                let Some(copy) = self.which(step, &book, &copies)? else {
                    return Ok("wait");
                };
                self.edit_copy(&copy, |row| row["charges"] = json!(state::charges(row) - 1));
            }
            "part" => return self.pick_part(&book, step, &actor),
            "harm" => {
                let mut amount = step["amount"].as_i64().unwrap_or(0);
                let mut dice = self.rolled(step)?.unwrap_or(0);
                let mut highest = step["highest"].as_i64().unwrap_or(0);
                if let Some(name) = step["own"].as_str() {
                    let capture = self.capture(name.to_string())?;
                    let faces = capture.pointer("/readings/sum").and_then(i64_of);
                    dice = dice.saturating_add(faces.unwrap_or(0));
                    amount = amount.saturating_add(int_or_zero(&self.local("own-plus")));
                    highest = highest.saturating_add(
                        int_or_zero(&self.local("own-dice"))
                            .saturating_mul(int_or_zero(&self.local("own-sides"))),
                    );
                }
                if let Some(name) = step["from"].as_str() {
                    amount = amount.saturating_add(int_or_zero(&self.local(name)));
                }
                let mut times = step["times"]
                    .as_str()
                    .map_or(1, |name| int_or_zero(&self.local(name)).max(1));
                if truthy(step["twice"].as_str().map(|name| self.local(name)).as_ref()) {
                    times = times.saturating_mul(2);
                }
                if times > 1 {
                    match step["sharper"].as_str() {
                        Some("dice") => dice = dice.saturating_mul(times),
                        Some("most") => dice = highest,
                        _ => {
                            dice = dice.saturating_mul(times);
                            amount = amount.saturating_mul(times);
                        }
                    }
                }
                let mut amount = amount.saturating_add(dice);
                let resource = text("resource");
                let aimed = text("to") == "target";
                let who = if aimed { self.facing() } else { actor.clone() };
                let mut follows = Vec::new();
                if aimed {
                    let part = json_str(&self.local("part"));
                    let struck = state::foe_of(&book, &self.journey, &who)
                        .and_then(|foe| foe.parts.iter().find(|row| row.id == part));
                    if let Some(part) = struck {
                        amount = amount.saturating_add(part.harm);
                        follows = part.gives.clone();
                    }
                } else {
                    amount = amount.saturating_sub(int_or_zero(&self.local("lessens")));
                }
                self.ensure_actor(&who);
                if let Some(less) = step["less"].as_str() {
                    amount = amount.saturating_sub(Table::amount(self, less, &who).max(0));
                }
                let amount = amount.max(0);
                self.adjust_top(&resource, &who, -amount, "staged", false, None)?;
                self.keep("harm", json!(amount), "number");
                self.apply_effects(&book, &follows, &actor, None, 0)?;
                self.land_blow(&book, &who, &resource, amount);
                self.fall(&book, &who, &resource, &actor)?;
                self.harm_breaks(&book, &who, amount)?;
            }
            "dice" => {
                let who = if text("by") == "foe" {
                    self.facing()
                } else {
                    actor.clone()
                };
                let (count, sides, plus) =
                    state::damage_of(&self.journey, &who).unwrap_or((0, 6, 0));
                self.keep("own-dice", json!(count), "number");
                self.keep("own-sides", json!(sides), "number");
                self.keep("own-plus", json!(plus), "number");
            }
            "foe" => self.foe_acts(&book, &actor, step["answer"] == true)?,
            "defend" => return self.defend(&book, step, &actor),
            "shield" => {
                let picked = json_str(&self.local("guard"));
                let held = book
                    .fight
                    .iter()
                    .flat_map(|fight| &fight.defences)
                    .find(|row| row.deed.id == picked && !picked.is_empty());
                let works = held.is_some_and(|row| {
                    row.deed.check.is_none() || truthy(Some(&self.local("success")))
                });
                let avoids = works && held.is_some_and(|row| row.avoids);
                let lessens = if works {
                    held.map_or(0, |row| row.lessens)
                } else {
                    0
                };
                self.keep("held", json!(works), "boolean");
                self.keep("avoided", json!(avoids), "boolean");
                self.keep("lessens", json!(lessens), "number");
            }
            "buy" => return self.buy(&book, step, &actor),
            "commit" => return self.commit_cards(&book, step, &actor),
            "pass" => return self.pass_card(&book, step, &actor),
            other => return Err(format!("unknown journey step {other}")),
        }
        Ok("next")
    }

    pub(super) fn rolled(&mut self, step: &Value) -> Result<Option<i64>, String> {
        let Some(name) = step.get("roll").and_then(Value::as_str) else {
            return Ok(None);
        };
        let capture = self.capture(name.to_string())?;
        Ok(capture.pointer("/readings/sum").and_then(i64_of))
    }

    /// Words the author wrote, shown to the table once this resolves.
    pub(super) fn tell(&mut self, words: &str) {
        if !words.trim().is_empty() {
            self.events
                .push(json!({"id": "say", "for": "narrative", "payload": {"text": words}}));
        }
    }

    fn who(&self, who: Who, actor: &str) -> Vec<String> {
        match who {
            Who::Actor => vec![actor.to_string()],
            Who::Target => {
                let target = self.facing();
                if target.is_empty() {
                    Vec::new()
                } else {
                    vec![target]
                }
            }
            Who::Party => {
                let seated = state::party(&self.journey);
                if seated.is_empty() {
                    vec![actor.to_string()]
                } else {
                    seated
                }
            }
        }
    }

    pub(super) fn apply_effects(
        &mut self,
        book: &Rc<Journeys>,
        list: &[Effect],
        actor: &str,
        roll: Option<i64>,
        depth: usize,
    ) -> Result<(), String> {
        if depth > LONGEST_CHAIN {
            return Err("These effects never finish".into());
        }
        for effect in list {
            match effect {
                Effect::Change {
                    resource, by, who, ..
                } => {
                    let amount = by
                        .checked_mul(roll.unwrap_or(1))
                        .ok_or("Balance overflow")?;
                    let shared = shared_effect(self, effect) && *who != Who::Party;
                    let whom = if shared {
                        vec![actor.to_string()]
                    } else {
                        self.who(*who, actor)
                    };
                    for one in whom {
                        if self.past_healing(book, &one, resource) {
                            continue;
                        }
                        self.ensure_actor(&one);
                        self.adjust_top(resource, &one, amount, "staged", false, None)?;
                        self.fall(book, &one, resource, actor)?;
                    }
                }
                Effect::Clock { track, by } => self.turn_clock(track, *by, actor)?,
                Effect::Learn { fact } => {
                    let source = self.top().map["id"].clone();
                    self.events.push(json!({"id": "learn", "for": "scenario",
                                            "payload": {"fact": fact}, "source": source}));
                    let mut known = self.facts.clone();
                    known.push(json!(fact));
                    self.facts = fact_ids(known);
                }
                Effect::Injure { injury, spot, who } => {
                    for one in self.who(*who, actor) {
                        self.injure(book, &one, injury, spot);
                        self.harm_breaks(book, &one, 1)?;
                    }
                }
                Effect::Bond {
                    bond,
                    by,
                    about,
                    ends,
                    who,
                } => {
                    let pair = (actor, self.facing());
                    let by = (!ends).then_some(*by);
                    self.bond_moves(book, bond, (pair.0, &pair.1), about, *who, by);
                }
                Effect::Mark { study, at } => {
                    let facing = self.facing();
                    self.mark_attempt(book, actor, study, *at, &facing);
                }
                Effect::Teach { power, remove, who } => {
                    for one in self.who(*who, actor) {
                        crate::powers::teach(&mut self.journey, &one, power, !*remove);
                    }
                }
                Effect::Break { power, upon, who } => {
                    for one in self.who(*who, actor) {
                        self.break_powers(book, |row| {
                            (power.is_empty() || row.power == *power)
                                && one == if *upon { &row.on[..] } else { &row.by[..] }
                        })?;
                    }
                }
                Effect::Conflict {
                    conflict,
                    begin,
                    wins,
                    loses,
                } => self.conflict_by_rule(book, actor, conflict, *begin, (*wins, *loses))?,
                Effect::Project {
                    project,
                    by,
                    halt,
                    resume,
                } => self.project_by_rule(book, actor, project, (*by, *halt, *resume))?,
                Effect::Away { ends } => self.away_by_rule(book, *ends)?,
                Effect::Dismiss { who } => {
                    for one in self.who(*who, actor) {
                        self.dismiss(&one);
                    }
                }
                Effect::Die { who } => {
                    for one in self.who(*who, actor) {
                        self.die(book, &one);
                    }
                }
                Effect::Status {
                    status,
                    turns,
                    remove,
                    who,
                } => {
                    for one in self.who(*who, actor) {
                        self.conditions.retain(|row| {
                            !(row.get("id").and_then(Value::as_str) == Some(status)
                                && row.get("owner").and_then(Value::as_str) == Some(one.as_str()))
                        });
                        if !remove {
                            let duration = match turns {
                                Some(turns) => json!({"turns": turns}),
                                None => json!({"until": "removed"}),
                            };
                            let source = self.top().map["id"].clone();
                            self.conditions.push(json!({"id": status, "owner": one,
                                "duration": duration, "source": source, "type": "condition"}));
                        }
                    }
                }
                Effect::Go { place } => {
                    let Some(dest) = book.place(place) else {
                        return Err("That place is gone".into());
                    };
                    *state::nested(&mut self.journey, "at", actor) = json!(place);
                    if let Some(row) = self
                        .journey
                        .get_mut("cast")
                        .and_then(|cast| cast.get_mut(actor))
                        .filter(|row| row.is_object())
                    {
                        row["location"] = json!(place);
                    }
                    let enter = dest.enter.clone();
                    self.apply_effects(book, &enter, actor, None, depth + 1)?;
                }
                Effect::Climate { climate, place } if place.is_empty() => {
                    self.journey.remove("weather");
                    self.journey.insert("climate".into(), json!(climate));
                }
                Effect::Climate { climate, place } => {
                    *state::nested(&mut self.journey, "weather", place) = json!(climate);
                }
                Effect::Gain { item, who } => {
                    let made = book.item(item).ok_or("That item is gone")?;
                    for one in self.who(*who, actor) {
                        state::add_copy(&mut self.journey, made, &one, false);
                    }
                }
                Effect::Lose { item, who } => {
                    for one in self.who(*who, actor) {
                        self.drop_copy(&one, item);
                    }
                }
                Effect::Grant { ability, remove } => {
                    let slot = state::nested(&mut self.journey, "abilities", actor);
                    if !slot.is_array() {
                        *slot = json!([]);
                    }
                    if let Some(rows) = slot.as_array_mut() {
                        if *remove {
                            rows.retain(|row| row.as_str() != Some(ability));
                        } else if !rows.iter().any(|row| row.as_str() == Some(ability)) {
                            rows.push(json!(ability));
                        }
                    }
                }
                Effect::Token { token, by, who } => {
                    for one in self.who(*who, actor) {
                        self.move_tokens(&one, token, *by);
                    }
                }
                Effect::Draw { from, to, count } => {
                    // A draw reads its frame's actor, who may not be the one this happens to.
                    let step = json!({"op": "draw", "from": from, "to": to, "count": count});
                    self.as_actor(actor, |runner| runner.op_draw(&step).map(|_| ()))?;
                }
                Effect::Aim { aim, status } => {
                    let source = self.top().map["id"].clone();
                    self.events.push(json!({"id": "aim", "for": "scenario",
                        "payload": {"aim": aim, "status": status}, "source": source}));
                }
                Effect::Find { feature } => {
                    let source = self.top().map["id"].clone();
                    self.events.push(json!({"id": "find", "for": "scenario",
                        "payload": {"feature": feature}, "source": source}));
                }
                Effect::Bring { fight, place } => {
                    let source = self.top().map["id"].clone();
                    self.events.push(json!({"id": "bring", "for": "scenario",
                        "payload": {"fight": fight, "place": place}, "source": source}));
                }
                Effect::Send { person, place } => {
                    let source = self.top().map["id"].clone();
                    self.events.push(json!({"id": "send", "for": "scenario",
                        "payload": {"person": person, "place": place}, "source": source}));
                }
                Effect::Calm { foe } => self.calm(foe),
                Effect::End { outcome } => self.finish(outcome),
                // Lowered to a roll and a `row` step wherever a player acts.
                Effect::Table { .. } => return Err("Nobody can roll on that table here".into()),
            }
        }
        Ok(())
    }

    pub(super) fn turn_clock(&mut self, track: &str, by: i64, actor: &str) -> Result<(), String> {
        let meta = self
            .tracks
            .get(track)
            .cloned()
            .ok_or("That clock is gone")?;
        let slot = crate::offers::track_slot(&meta, track, actor);
        let (_, before) = self.track(track, actor);
        let after = clamp(
            before.checked_add(by).ok_or("Track overflow")?,
            meta.get("min").and_then(i64_of).unwrap_or(0),
            meta.get("max").and_then(i64_of),
        );
        self.values.insert(super::py_key(&slot), json!(after));
        self.record("journey", "staged", false, json!(slot), before, after);
        self.check_events();
        Ok(())
    }

    fn move_tokens(&mut self, actor: &str, token: &str, by: i64) {
        let left = state::tokens(&self.journey, actor, token)
            .saturating_add(by)
            .max(0);
        let slot = state::nested(&mut self.journey, "tokens", actor);
        if !slot.is_object() {
            *slot = json!({});
        }
        if let Some(rows) = slot.as_object_mut() {
            if left == 0 {
                rows.remove(token);
            } else {
                rows.insert(token.into(), json!(left));
            }
        }
    }

    /// Every resource this step's cost took, given back once.
    fn give_back(&mut self, step: &Value) -> Result<(), String> {
        let wanted: Vec<&str> = step["resources"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        for index in 0..self.mutations.len() {
            let row = &self.mutations[index];
            let resource = row.pointer("/key/1").and_then(Value::as_str).unwrap_or("");
            if row["group"] != "cost"
                || row["source"] == BOOST
                || row["refunded"] == true
                || !wanted.contains(&resource)
            {
                continue;
            }
            let paid = int_or_zero(&row["before"]) - int_or_zero(&row["after"]);
            let key = super::py_key(row["key"].as_array().map(Vec::as_slice).unwrap_or(&[]));
            let now = self.values.get(&key).and_then(i64_of).unwrap_or(0);
            self.values
                .insert(key, json!(now.checked_add(paid).ok_or("Balance overflow")?));
            self.spent -= paid;
            self.mutations[index]["refunded"] = json!(true);
        }
        Ok(())
    }

    /// The foe named, or the one this is done to, stops fighting.
    fn calm(&mut self, foe: &str) {
        let who: Vec<String> = if foe.is_empty() {
            vec![self.facing()]
        } else {
            let cast = self.journey.get("cast").and_then(Value::as_object);
            cast.into_iter()
                .flatten()
                .filter(|(id, row)| *id == foe || row["template"] == foe)
                .map(|(id, _)| id.clone())
                .collect()
        };
        for one in who.iter().filter(|one| !one.is_empty()) {
            state::push_unique(&mut self.journey, "calm", one);
        }
    }

    /// The first ending stays.
    pub(super) fn finish(&mut self, outcome: &str) {
        if self.ended.is_null() {
            self.ended = json!(outcome);
            self.events
                .push(json!({"id": outcome, "for": "scenario", "payload": {}}));
        }
    }

    /// A foe whose health has run out stays down and is no longer a target.
    pub(super) fn fall(
        &mut self,
        book: &Rc<Journeys>,
        who: &str,
        resource: &str,
        actor: &str,
    ) -> Result<(), String> {
        let held = self.resources.get(resource);
        let floor = held
            .and_then(|row| row.get("out_at").or_else(|| row.get("min")))
            .and_then(i64_of)
            .unwrap_or(0);
        if self.life_moves(book, who, resource, floor) {
            return self.harm_breaks(book, who, 0);
        }
        let Some(foe) = state::foe_of(book, &self.journey, who).cloned() else {
            let lost = book.fight.as_ref().and_then(|fight| fight.defeat.as_ref());
            let party = state::party(&self.journey);
            if let Some(lost) = lost.filter(|lost| lost.resource == resource) {
                let spent = |one: &String| Table::amount(self, resource, one) <= floor;
                if party.iter().any(|one| one == who) && party.iter().all(spent) {
                    self.finish("lost");
                    self.tell(&lost.says);
                }
            }
            return Ok(());
        };
        if foe.health != resource
            || state::is_down(&self.journey, who)
            || Table::amount(self, resource, who) > floor
        {
            return Ok(());
        }
        state::push_unique(&mut self.journey, "down", who);
        self.events
            .push(json!({"id": "down", "for": "world", "payload": {"actor": who}}));
        self.apply_effects(book, &foe.falls, actor, None, 1)
    }

    fn copies(&self, actor: &str, item: &str, keep: impl Fn(&Value) -> bool) -> Vec<Value> {
        state::copies(&self.journey, actor)
            .filter(|row| row["item"] == item && keep(row))
            .cloned()
            .collect()
    }

    /// The copy a step acts on. Copies that differ are the player's to choose.
    fn which(
        &mut self,
        step: &Value,
        book: &Journeys,
        copies: &[Value],
    ) -> Result<Option<Value>, String> {
        let first = copies.first().ok_or("You do not have that")?;
        let same = copies
            .iter()
            .all(|row| state::charges(row) == state::charges(first));
        if same {
            return Ok(Some(first["id"].clone()));
        }
        let name = book
            .item(first["item"].as_str().unwrap_or(""))
            .map(|item| item.label.clone())
            .unwrap_or_default();
        let options: Vec<(String, String)> = copies
            .iter()
            .map(|row| {
                (
                    json_str(&row["id"]),
                    format!("{name}, {} left", state::charges(row)),
                )
            })
            .collect();
        Ok(self.ask(step, &options)?.map(Value::from))
    }

    fn edit_copy(&mut self, copy: &Value, change: impl Fn(&mut Value)) {
        if let Some(row) = self
            .journey
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
            .find(|row| &row["id"] == copy)
        {
            change(row);
        }
    }

    /// Stowed copies leave before worn ones.
    fn drop_copy(&mut self, actor: &str, item: &str) {
        let held = self.copies(actor, item, |_| true);
        let Some(copy) = held
            .iter()
            .find(|row| !state::worn(row))
            .or_else(|| held.first())
            .map(|row| row["id"].clone())
        else {
            return;
        };
        if let Some(rows) = self.journey.get_mut("items").and_then(Value::as_array_mut) {
            rows.retain(|row| row["id"] != copy);
        }
    }

    fn equip(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let item = step["item"].as_str().unwrap_or("");
        let made = book.item(item).ok_or("That item is gone")?;
        if let Some(reason) = state::no_room(book, &self.journey, actor, item) {
            return Err(reason);
        }
        let copies = self.copies(actor, item, |row| !state::worn(row));
        let Some(copy) = self.which(step, book, &copies)? else {
            return Ok("wait");
        };
        let holds = book
            .slots
            .iter()
            .find(|slot| slot.id == made.slot)
            .map_or(0, |slot| slot.holds);
        while state::slot_used(book, &self.journey, actor, &made.slot) + made.size > holds {
            let out = state::copies(&self.journey, actor)
                .find(|row| {
                    state::worn(row)
                        && book
                            .item(row["item"].as_str().unwrap_or(""))
                            .is_some_and(|other| other.slot == made.slot)
                })
                .map(|row| row["id"].clone())
                .ok_or("This never fits its slot")?;
            self.edit_copy(&out, |row| row["worn"] = json!(false));
        }
        self.edit_copy(&copy, |row| row["worn"] = json!(true));
        Ok("next")
    }

    fn pick_part(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let target = self.facing();
        let mut options = vec![("anywhere".to_string(), "Anywhere".to_string())];
        if let Some(foe) = state::foe_of(book, &self.journey, &target) {
            for part in &foe.parts {
                let open = part
                    .needs
                    .iter()
                    .all(|need| state::met(book, self, actor, &target, need));
                if open {
                    options.push((part.id.clone(), part.label.clone()));
                }
            }
        }
        let picked = if options.len() == 1 {
            "anywhere".into()
        } else {
            match self.ask(step, &options)? {
                Some(picked) => picked,
                None => return Ok("wait"),
            }
        };
        self.keep("part", json!(picked), "text");
        Ok("next")
    }

    /// The next foe moves, or the one just struck answers.
    fn foe_acts(&mut self, book: &Rc<Journeys>, actor: &str, back: bool) -> Result<(), String> {
        let foe = if back {
            self.facing()
        } else {
            state::ready_foe(book, &self.journey, actor).ok_or("No foe is ready to act")?
        };
        let still = state::foe_of(book, &self.journey, &foe)
            .is_some_and(|row| !row.moves.is_empty() && !state::is_out(&self.journey, &foe));
        if back && !still {
            self.keep("foe", json!(""), "text");
            self.keep("move", json!(""), "text");
            return Ok(());
        }
        let template = state::foe_of(book, &self.journey, &foe)
            .cloned()
            .ok_or("No foe is ready to act")?;
        let mut deck = state::nested(&mut self.journey, "decks", &foe).clone();
        let pile = |deck: &Value, key: &str| {
            deck.get(key)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default()
        };
        let mut next = pile(&deck, "next");
        let mut spent = pile(&deck, "spent");
        if next.is_empty() {
            next = std::mem::take(&mut spent);
            for index in (1..next.len()).rev() {
                let swap = self.rng.index(index as i64 + 1) as usize;
                next.swap(index, swap);
            }
        }
        if next.is_empty() {
            return Err("This foe has no moves".into());
        }
        let drawn = next.remove(0);
        spent.push(drawn.clone());
        deck = json!({"next": next, "spent": spent});
        *state::nested(&mut self.journey, "decks", &foe) = deck;
        let round = state::round(&self.journey);
        *state::nested(&mut self.journey, "acted", &foe) = json!(round);
        let drawn = json_str(&drawn);
        let label = template
            .moves
            .iter()
            .find(|row| row.id == drawn)
            .map(|row| row.label.clone())
            .unwrap_or_default();
        self.events.push(json!({"id": "foe_move", "for": "world",
                                "payload": {"actor": foe, "move": drawn, "text": label}}));
        self.keep("foe", json!(foe), "text");
        self.keep("move", json!(format!("{}/{drawn}", template.id)), "text");
        self.keep("guard", json!(""), "text");
        Ok(())
    }

    fn defend(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let allowed: Vec<&str> = step["answers"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let foe = self.facing();
        let mut options = vec![("none".to_string(), "Take it".to_string())];
        let defences: Vec<_> = book
            .fight
            .iter()
            .flat_map(|fight| &fight.defences)
            .filter(|row| allowed.contains(&row.deed.id.as_str()))
            .filter(|row| {
                row.deed
                    .needs
                    .iter()
                    .all(|need| state::met(book, self, actor, &foe, need))
                    && (row.deed.limit == 0
                        || state::times(&self.journey, actor, &row.deed.id) < row.deed.limit)
                    && self.can_pay(book, &row.deed.cost, actor)
            })
            .collect();
        options.extend(
            defences
                .iter()
                .map(|row| (row.deed.id.clone(), row.deed.label.clone())),
        );
        if defences.is_empty() {
            return Ok("next");
        }
        if step["must"] == true {
            options.remove(0);
        }
        // A blow that has to be answered in the only way there is asks nothing.
        let picked = match options.as_slice() {
            [(only, _)] => only.clone(),
            _ => match self.ask(step, &options)? {
                Some(picked) => picked,
                None => return Ok("wait"),
            },
        };
        let Some(chosen) = defences.into_iter().find(|row| row.deed.id == picked) else {
            return Ok("next");
        };
        self.pay_costs(book, &chosen.deed.cost, actor)?;
        if chosen.deed.limit > 0 {
            self.op_journey(&json!({"do": "count", "deed": chosen.deed.id}))?;
        }
        self.keep("guard", json!(chosen.deed.id), "text");
        Ok("next")
    }

    /// The costs whose own condition holds.
    pub(super) fn due<'a>(&self, book: &Journeys, costs: &'a [Cost], actor: &str) -> Vec<&'a Cost> {
        let facing = self.facing();
        let holds = |need: &_| state::met(book, self, actor, &facing, need);
        let due = |cost: &&Cost| cost.when.as_ref().is_none_or(holds);
        costs.iter().filter(due).collect()
    }

    pub(super) fn pay_costs(
        &mut self,
        book: &Journeys,
        costs: &[Cost],
        actor: &str,
    ) -> Result<(), String> {
        for cost in self.due(book, costs, actor) {
            self.adjust_top(&cost.resource, actor, -cost.amount, "cost", false, None)?;
            self.spent += cost.amount;
        }
        Ok(())
    }

    pub(super) fn can_pay(&self, book: &Journeys, costs: &[Cost], actor: &str) -> bool {
        let mut totals: std::collections::BTreeMap<&str, i64> = Default::default();
        for cost in self.due(book, costs, actor) {
            *totals.entry(&cost.resource).or_default() += cost.amount;
        }
        totals.into_iter().all(|(resource, need)| {
            let floor = self
                .resources
                .get(resource)
                .and_then(|row| row.get("min"))
                .and_then(i64_of)
                .unwrap_or(0);
            crate::resolution::can_afford(Table::amount(self, resource, actor), need, floor)
        })
    }

    /// Move one card between two seats' piles, or refuse before anything moves.
    fn carry(
        &mut self,
        card: &str,
        (from, giver): (&str, &str),
        (to, taker): (&str, &str),
    ) -> Result<(), String> {
        if self.pile_full(to, taker) {
            return Err(format!(
                "{} is full",
                crate::journeys::label(&self.doc, "zones", to)
            ));
        }
        let source = crate::piles::stored_key(&self.doc, &self.zones, from, giver);
        let dest = crate::piles::stored_key(&self.doc, &self.zones, to, taker);
        let moved = take_card(&mut self.zones, &json!(card), Some(&source))
            .ok_or("That card is not there")?;
        self.zones
            .entry(dest)
            .or_insert_with(|| json!([]))
            .as_array_mut()
            .ok_or("That pile is not a list of cards")?
            .push(moved.clone());
        self.record_zone(from, to, &moved);
        if let Some(last) = self.entered.last_mut() {
            last.2 = taker.to_string();
        }
        Ok(())
    }

    fn buy(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let id = step["market"].as_str().unwrap_or("");
        let market = book
            .cards
            .iter()
            .flat_map(|cards| &cards.markets)
            .find(|row| row.deed.id == id)
            .ok_or("That market is gone")?;
        let floor = self
            .resources
            .get(&market.pays)
            .and_then(|row| row.get("min"))
            .and_then(i64_of)
            .unwrap_or(0);
        let options: Vec<(String, String)> = state::affordable(book, self, actor, id, floor)
            .into_iter()
            .map(|card| {
                let price = market.prices[&card];
                let paid = crate::journeys::label(&self.live_doc(), "resources", &market.pays);
                let label = format!("{} for {price} {paid}", self.card_label(&card));
                (card, label)
            })
            .collect();
        if options.is_empty() {
            return Err("There is nothing here you can pay for".into());
        }
        let Some(card) = self.ask(step, &options)? else {
            return Ok("wait");
        };
        self.carry(&card, (&market.from, actor), (&market.to, actor))?;
        let price = market.prices[&card];
        self.adjust_top(&market.pays, actor, -price, "cost", false, None)?;
        self.spent += price;
        if !market.refill.is_empty() {
            let next = Table::pile(self, &market.refill, actor).into_iter().next();
            if let Some(next) = next {
                self.carry(&next, (&market.refill, actor), (&market.from, actor))?;
            }
        }
        Ok("next")
    }

    fn commit_cards(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let id = step["commit"].as_str().unwrap_or("");
        let commit = book
            .cards
            .iter()
            .flat_map(|cards| &cards.commits)
            .find(|row| row.deed.id == id)
            .ok_or("That test is gone")?;
        let key = self.key_of(self.stack.len() - 1);
        loop {
            let sofar = self
                .mem_get(&key, "sent")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut options = vec![("done".to_string(), "Done".to_string())];
            for card in Table::pile(self, &commit.from, actor) {
                if !options.iter().any(|(id, _)| *id == card) {
                    let worth = self.icons(&card, &commit.icon)?;
                    options.push((
                        card.clone(),
                        format!("{}, {worth} {}", self.card_label(&card), commit.icon),
                    ));
                }
            }
            if options.len() == 1 || sofar.len() as i64 >= commit.most {
                break;
            }
            let Some(card) = self.ask(step, &options)? else {
                return Ok("wait");
            };
            if card == "done" {
                break;
            }
            self.carry(&card, (&commit.from, actor), (&commit.to, actor))?;
            let mut sent = sofar;
            sent.push(json!(card));
            self.mem_set(&key, "sent", json!(sent));
        }
        let sent = self
            .mem_get(&key, "sent")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        self.mem_remove(&key, "sent");
        let mut strength = 0i64;
        for card in &sent {
            strength = strength.saturating_add(self.icons(&json_str(card), &commit.icon)?);
        }
        for (_, by, _) in self.condition_bonus() {
            strength = strength.saturating_add(by);
        }
        let mut need = commit.against;
        if !commit.opposes.is_empty() {
            need = need.saturating_add(crate::piles::opposing_icons(
                &self.live_doc(),
                &self.zones,
                &self.aim,
                &commit.opposes,
                &commit.icon,
            )?);
        }
        let won = strength > need || (commit.tie_wins && strength == need);
        self.keep("strength", json!(strength), "number");
        self.keep("success", json!(won), "boolean");
        self.line_top("commit", &format!("strength {strength}"));
        Ok("next")
    }

    fn icons(&self, card: &str, icon: &str) -> Result<i64, String> {
        let count = crate::piles::read_ref(
            &self.live_doc(),
            &json!({}),
            "",
            &format!("card.{card}"),
            "icons",
            Some(&json!(icon)),
        )?;
        Ok(int_or_zero(&count))
    }

    fn pass_card(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
        actor: &str,
    ) -> Result<&'static str, String> {
        let id = step["pass"].as_str().unwrap_or("");
        let pass = book
            .cards
            .iter()
            .flat_map(|cards| &cards.passes)
            .find(|row| row.deed.id == id)
            .ok_or("That action is gone")?;
        let to = self.facing();
        if self.pile_full(&pass.to, &to) {
            return Err("They cannot hold another card".into());
        }
        let mut options: Vec<(String, String)> = Vec::new();
        for card in Table::pile(self, &pass.from, actor) {
            if !options.iter().any(|(id, _)| *id == card) {
                let label = self.card_label(&card);
                options.push((card, label));
            }
        }
        if options.is_empty() {
            return Err("You have no card to give".into());
        }
        let Some(card) = self.ask(step, &options)? else {
            return Ok("wait");
        };
        self.carry(&card, (&pass.from, actor), (&pass.to, &to))?;
        Ok("next")
    }

    /// Cards that arrived and clocks that filled, until nothing more follows.
    pub(super) fn settle_journey(&mut self) -> Result<(), String> {
        let Some(book) = self.book.clone() else {
            self.entered.clear();
            return Ok(());
        };
        if self.settling {
            return Ok(());
        }
        self.settling = true;
        let done = self.settle_loop(&book);
        self.settling = false;
        done
    }

    fn settle_loop(&mut self, book: &Rc<Journeys>) -> Result<(), String> {
        for _ in 0..LONGEST_SETTLE {
            let arrived = std::mem::take(&mut self.entered);
            let mut moved = false;
            for (zone, card, actor) in arrived {
                for trigger in book.cards.iter().flat_map(|cards| &cards.triggers) {
                    if trigger.enters == zone && (trigger.card.is_empty() || trigger.card == card) {
                        moved = true;
                        self.apply_effects(book, &trigger.gives, &actor, None, 1)?;
                    }
                }
            }
            for alarm in &book.alarms {
                let own = self
                    .tracks
                    .get(&alarm.track)
                    .is_some_and(|row| row.get("owner") == Some(&json!("personal")));
                let watched = if own {
                    state::party(&self.journey)
                } else {
                    vec![String::new()]
                };
                for actor in watched {
                    let mark = format!("{}/{actor}", alarm.id);
                    let full = Table::clock(self, &alarm.track, &actor) >= alarm.at;
                    if !full || state::listed(&self.journey, "rung", &mark) {
                        continue;
                    }
                    moved = true;
                    if alarm.resets {
                        let least = self
                            .tracks
                            .get(&alarm.track)
                            .and_then(|row| row.get("min"))
                            .and_then(i64_of)
                            .unwrap_or(0);
                        let now = Table::clock(self, &alarm.track, &actor);
                        self.turn_clock(&alarm.track, least - now, &actor)?;
                    } else {
                        state::push_unique(&mut self.journey, "rung", &mark);
                    }
                    self.tell(&alarm.says);
                    if own {
                        self.as_actor(&actor, |runner| {
                            runner.apply_effects(book, &alarm.gives, &actor, None, 1)
                        })?;
                    } else {
                        self.happens(book, &alarm.gives)?;
                    }
                }
            }
            if !moved && self.entered.is_empty() {
                return Ok(());
            }
        }
        Err("These effects never finish".into())
    }

    /// Effects nobody chose: once for the table, or once for each character.
    fn happens(&mut self, book: &Rc<Journeys>, list: &[Effect]) -> Result<(), String> {
        let party = state::party(&self.journey);
        self.happens_to(book, list, &party)
    }

    /// The same for some of them. What is shared still happens once.
    pub(super) fn happens_to(
        &mut self,
        book: &Rc<Journeys>,
        list: &[Effect],
        party: &[String],
    ) -> Result<(), String> {
        for effect in list {
            self.happens_one(book, effect, party)?;
        }
        Ok(())
    }

    /// One automatic effect: once for the table, once for each running conflict,
    /// or once for each character.
    fn happens_one(
        &mut self,
        book: &Rc<Journeys>,
        effect: &Effect,
        party: &[String],
    ) -> Result<(), String> {
        let one = std::slice::from_ref(effect);
        if let Effect::Conflict { conflict, .. } = effect {
            let mut seen = BTreeSet::new();
            for actor in party {
                if let Some(row) = crate::conflicts::of(&self.journey, actor)
                    .filter(|row| row.conflict == *conflict)
                {
                    if !seen.insert(row.n) {
                        continue;
                    }
                }
                self.as_actor(actor, |runner| {
                    runner.apply_effects(book, one, actor, None, 1)
                })?;
                if let Some(row) = crate::conflicts::of(&self.journey, actor)
                    .filter(|row| row.conflict == *conflict)
                {
                    seen.insert(row.n);
                }
            }
            return Ok(());
        }
        if shared_effect(self, effect) {
            let actor = party.first().cloned().unwrap_or_else(|| "table".into());
            self.as_actor(&actor, |runner| {
                runner.apply_effects(book, one, &actor, None, 1)
            })?;
        } else {
            for actor in party {
                self.as_actor(actor, |runner| {
                    runner.apply_effects(book, one, actor, None, 1)
                })?;
            }
        }
        Ok(())
    }

    pub(super) fn as_actor(
        &mut self,
        actor: &str,
        run: impl FnOnce(&mut Self) -> Result<(), String>,
    ) -> Result<(), String> {
        let id = self
            .stack
            .last()
            .and_then(|frame| frame.map.get("id"))
            .cloned()
            .unwrap_or(json!("end-turn"));
        let map = json!({
            "id": id, "actor": actor, "inputs": {}, "locals": {}, "locals_meta": {},
            "captures": {}, "outputs": {}, "mem": {}, "seq": [], "status": "running"
        });
        self.stack.push(Frame {
            map: map.as_object().cloned().unwrap_or_default(),
            parent: None,
        });
        let done = run(self);
        self.stack.pop();
        done
    }

    /// The turn ends for the table: weather, statuses and tokens act, then
    /// anything on a schedule, then clocks those filled.
    pub(super) fn journey_turn(&mut self) -> Result<(), String> {
        let Some(book) = self.book.clone() else {
            return Ok(());
        };
        let party = state::party(&self.journey);
        if state::foe_waits(&book, &self.journey) {
            return Err(FOE_WAITS.into());
        }
        let mut everyone: Vec<String> = self
            .journey
            .get("cast")
            .and_then(Value::as_object)
            .map(|rows| rows.keys().cloned().collect())
            .unwrap_or_default();
        everyone.sort();
        let mut climate_conflicts = BTreeSet::new();
        for actor in everyone {
            let seated = party.contains(&actor);
            if !seated
                && (state::foe_of(&book, &self.journey, &actor).is_none()
                    || state::is_out(&self.journey, &actor))
            {
                continue;
            }
            if crate::body::life(&self.journey, &actor) == crate::body::Life::Dead {
                continue;
            }
            let mut due: Vec<Effect> = Vec::new();
            let climate = if seated {
                state::climate_of(&book, &self.journey, &actor)
            } else {
                String::new()
            };
            let weather = book
                .climates
                .iter()
                .find(|row| row.id == climate)
                .map(|row| row.each_turn.clone())
                .unwrap_or_default();
            for row in &book.statuses {
                if Table::afflicted(self, &row.id, &actor) {
                    due.extend(row.each_turn.iter().cloned());
                }
            }
            for (_, row) in crate::body::hurting(&book, &self.journey, &actor) {
                due.extend(row.each_turn.iter().cloned());
            }
            for row in &book.tokens {
                let held = state::tokens(&self.journey, &actor, &row.id);
                for _ in 0..held {
                    due.extend(row.each_turn.iter().cloned());
                }
            }
            self.as_actor(&actor, |runner| {
                for effect in &weather {
                    if let Effect::Conflict { conflict, .. } = effect {
                        if let Some(row) = crate::conflicts::of(&runner.journey, &actor)
                            .filter(|row| row.conflict == *conflict)
                        {
                            if !climate_conflicts.insert((climate.clone(), row.n)) {
                                continue;
                            }
                        }
                    }
                    runner.apply_effects(&book, std::slice::from_ref(effect), &actor, None, 1)?;
                    if let Effect::Conflict { conflict, .. } = effect {
                        if let Some(row) = crate::conflicts::of(&runner.journey, &actor)
                            .filter(|row| row.conflict == *conflict)
                        {
                            climate_conflicts.insert((climate.clone(), row.n));
                        }
                    }
                }
                runner.apply_effects(&book, &due, &actor, None, 1)?;
                for row in &book.tokens {
                    if row.fades > 0 && state::tokens(&runner.journey, &actor, &row.id) > 0 {
                        runner.move_tokens(&actor, &row.id, -row.fades);
                    }
                }
                if seated {
                    runner.life_ebbs(&book, &actor);
                }
                Ok(())
            })?;
        }
        self.bonds_ebb(&book);
        self.powers_turn(&book)?;
        self.conflicts_turn(&book)?;
        let round = state::round(&self.journey) + 1;
        self.journey.insert("round".into(), json!(round));
        for beat in &book.beats {
            let mark = format!("beat {}", beat.id);
            let due = if beat.once {
                round >= beat.turns && !state::listed(&self.journey, "rung", &mark)
            } else {
                beat.turns > 0 && round % beat.turns == 0
            };
            if !due {
                continue;
            }
            let ready = |runner: &Runner, actor: &str| {
                beat.needs
                    .iter()
                    .all(|need| state::met(&book, runner, actor, "", need))
            };
            if !party.iter().any(|actor| ready(self, actor)) {
                continue;
            }
            if beat.once {
                state::push_unique(&mut self.journey, "rung", &mark);
            }
            self.tell(&beat.says);
            for effect in &beat.gives {
                let ready_now: Vec<String> = party
                    .iter()
                    .filter(|actor| ready(self, actor))
                    .cloned()
                    .collect();
                if ready_now.is_empty() {
                    continue;
                }
                self.happens_one(&book, effect, &ready_now)?;
            }
        }
        self.as_actor("table", |runner| runner.settle_journey())
    }
}
