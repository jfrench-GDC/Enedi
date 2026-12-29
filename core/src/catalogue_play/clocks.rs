//! Authored clocks. They wait for something to happen, count it, and then do
//! what the author wrote. `crate::clocks` decides what is due.

use serde_json::{json, Map, Value};

use super::rolls::{add_word, whole_or};
use super::table::{new_id, refuse, Play, Table};
use super::value::*;

/// These are heard by every clock, not only the ones on what they happened to.
const HEARD_BY_ALL: &[&str] = &[
    "move",
    "event",
    "manual",
    "status_tick",
    "world_round",
    "combat_round",
];

fn decide(question: Value) -> Play<Value> {
    crate::clocks::decide(&question.to_string())
        .and_then(|answer| serde_json::from_str(&answer).map_err(|err| err.to_string()))
        .or_else(refuse)
}

/// A place's older list of beats, as one clock.
fn from_beats(raw: &Value) -> Vec<Value> {
    let list = rows(raw);
    let Some(first) = list.first() else {
        return Vec::new();
    };
    if !first["beats"].is_null() || matches!(first["shape"].as_str(), Some("schedule" | "progress"))
    {
        return list.iter().filter(|row| row.is_object()).cloned().collect();
    }
    let beats: Vec<Value> = list
        .iter()
        .filter(|row| row.is_object())
        .map(|row| {
            let after = row.get("after_round").unwrap_or(&row["after"]);
            let op = either(either(raw_text(&row["do"]), raw_text(&row["op"])), "note");
            let mut beat = json!({
                "after": whole(after), "op": either(op.trim().into(), "note"),
                "text": text(&row["text"]),
            });
            for key in ["encounter", "climate", "item", "event"] {
                if truthy(&row[key]) {
                    beat[key] = json!(text(&row[key]));
                }
            }
            let sound = either(raw_text(&row["stinger"]), raw_text(&row["sfx"]));
            if !sound.is_empty() {
                beat["stinger"] = json!(sound.trim());
            }
            for key in ["chance", "chance_on", "rounds", "ability"] {
                if !row[key].is_null() {
                    beat[key] = row[key].clone();
                }
            }
            for key in ["chance_die", "miss_text", "status"] {
                if truthy(&row[key]) {
                    beat[key] = row[key].clone();
                }
            }
            if row["effect"].is_object() {
                beat["effect"] = row["effect"].clone();
            }
            beat
        })
        .collect();
    if beats.is_empty() {
        return Vec::new();
    }
    vec![json!({
        "id": "place-schedule", "type": "place", "shape": "schedule", "label": "Place clock",
        "when": {"kind": "place_round"}, "visibility": "gm", "beats": beats,
    })]
}

pub(crate) fn clocks_of(data: &Value) -> Vec<Value> {
    if rows(&data["clocks"]).is_empty() {
        return from_beats(&data["clock"]);
    }
    rows(&data["clocks"])
        .iter()
        .filter(|row| row.is_object())
        .cloned()
        .collect()
}

fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Whether what happened is what a clock waits for.
fn matches(when: &Value, now: &Value) -> bool {
    let Some(cond) = when.as_object() else {
        return true;
    };
    for (key, all) in [("all", true), ("any", false)] {
        if let Some(list) = cond.get(key) {
            let mut list = rows(list).iter().filter(|row| !row.is_null());
            return if all {
                list.all(|row| matches(row, now))
            } else {
                list.any(|row| matches(row, now))
            };
        }
    }
    let kind = text(&when["kind"]).to_lowercase();
    let happened = raw_text(&now["kind"]);
    if kind.is_empty() {
        return true;
    }
    // A named field only narrows when the author gave one.
    let same = |key: &str, at: &str| {
        let want = raw_text(&when[key]);
        want.is_empty() || want == raw_text(&now[at])
    };
    let same_word = |key: &str| {
        let want = text(&when[key]).to_lowercase();
        want.is_empty() || want == text(&now[key]).to_lowercase()
    };
    if kind == "event" {
        let want = text(&when["event"]);
        return happened == "event" && (want.is_empty() || want == text(&now["event"]));
    }
    if kind != happened {
        return kind == "threat" && truthy(&now["threat"]);
    }
    match kind.as_str() {
        "status_tick" => same_word("status"),
        "item_use" => same_word("ability"),
        "attack" => same_word("role"),
        "move" => {
            same("to", "to")
                && same("from", "from")
                && same("arrive", "to")
                && same("leave", "from")
        }
        "attack_count" => {
            let (need, have) = (whole(&when["n"]), whole(&now["n"]));
            match text(&when["compare"]).to_lowercase().as_str() {
                "gt" | ">" => have > need,
                "eq" | "==" | "equals" => have == need,
                _ => have >= need,
            }
        }
        "stat_below" | "stat_above" | "stat_equals" => {
            let stat = text(&when["stat"]).to_lowercase();
            if !stat.is_empty() && stat != text(&now["stat"]).to_lowercase() {
                return false;
            }
            match (number(&when["value"]), number(&now["value"])) {
                (Some(line), Some(at)) => match kind.as_str() {
                    "stat_below" => at < line,
                    "stat_above" => at > line,
                    _ => at == line,
                },
                _ => true,
            }
        }
        _ => true,
    }
}

impl Table {
    /// A number on a sheet went down.
    pub fn stat_fell(&mut self, who: &str, stat: &str, to: i64) -> Play<()> {
        let player = self.campaign["entities"][who]["kind"] == "pc";
        self.clock_event(
            "stat_below",
            player.then_some(who),
            json!({"stat": stat, "value": to, "who": "self", "entity": who}),
        )
    }

    /// Move every clock that waits for this.
    pub fn clock_event(&mut self, kind: &str, actor: Option<&str>, about: Value) -> Play<()> {
        let mut now = about;
        now["kind"] = json!(kind);
        if let Some(actor) = actor {
            now["actor"] = json!(actor);
            now["threat"] = json!(truthy(&self.scene(actor)["threat"]));
        }
        let named: Vec<String> = ["entity", "item", "place", "owner"]
            .iter()
            .map(|key| raw_text(&now[*key]))
            .filter(|id| !id.is_empty())
            .chain(["world".to_string()])
            .collect();
        let everyone = kind != "place_round" && (HEARD_BY_ALL.contains(&kind) || named.len() == 1);
        let mut owners: Vec<String> = if everyone {
            self.entities()
                .map(|entity| raw_text(&entity["id"]))
                .collect()
        } else {
            named
        };
        owners.sort();
        owners.dedup();
        for owner in owners {
            if self.by_id(&owner).is_none() {
                continue;
            }
            for clock in clocks_of(self.data(&owner)) {
                let id = raw_text(&clock["id"]);
                if id.is_empty() || !self.clock_hears(&clock, &now) {
                    continue;
                }
                let ends = [&clock["clear_when"], &clock["until"]]
                    .into_iter()
                    .find(|when| truthy(when));
                if ends.is_some_and(|when| matches(when, &now)) {
                    self.clock_state(&owner, &id)["cleared"] = json!(true);
                    continue;
                }
                let held = self.clock_state(&owner, &id);
                if truthy(&held["cleared"]) {
                    continue;
                }
                if matches!(kind, "stat_below" | "stat_above" | "stat_equals") {
                    // Crossing the line counts once.
                    let latch = format!("latch:{kind}:{}", raw_text(&now["stat"]));
                    if truthy(&held[latch.as_str()]) && !truthy(&clock["rearm"]) {
                        continue;
                    }
                    held[latch.as_str()] = json!(true);
                }
                let who = actor.unwrap_or(&owner).to_string();
                self.move_clock(&who, &owner, &clock, &now)?;
            }
        }
        Ok(())
    }

    fn clock_hears(&self, clock: &Value, now: &Value) -> bool {
        let usual =
            &self.profile["world"]["clock_types"][text(&clock["type"]).as_str()]["default_when"];
        let fallback = json!({"kind": "place_round"});
        let when = if clock["when"].is_object() && truthy(&clock["when"]) {
            &clock["when"]
        } else if truthy(&usual["kind"]) {
            usual
        } else {
            &fallback
        };
        matches(when, now)
            && (clock["unless"].is_null() || !matches(&clock["unless"], now))
            && (clock["while"].is_null() || matches(&clock["while"], now))
    }

    /// How far this clock has got. It is kept on whatever carries the clock.
    pub fn clock_state(&mut self, owner: &str, clock: &str) -> &mut Value {
        object_at(object_at(self.data_mut(owner), "clock_runtime"), clock)
    }

    pub fn move_clock(&mut self, who: &str, owner: &str, clock: &Value, now: &Value) -> Play<()> {
        self.scene_mut(who);
        let id = either(raw_text(&clock["id"]), "clock");
        let held = self.clock_state(owner, &id).clone();
        if text(&clock["shape"]).to_lowercase() == "progress" {
            let by = whole_or(&now["amount"], 1);
            let moved =
                decide(json!({"type": "progress", "clock": clock, "runtime": held, "amount": by}))?;
            let state = self.clock_state(owner, &id);
            state["current"] = moved["current"].clone();
            state["maximum"] = moved["maximum"].clone();
            for due in rows(&moved["milestones"]) {
                let beat = clock["on"][whole(&due["index"]) as usize].clone();
                self.fire(who, owner, clock, &beat, now, false)?;
                self.beat_fired(owner, &id, &raw_text(&due["key"]));
            }
            if truthy(&moved["filled"]) {
                let beat = &clock["on_fill"];
                let missed = self.fire(who, owner, clock, beat, now, true)?;
                if missed && truthy(&beat["chance_refund"]) {
                    let state = self.clock_state(owner, &id);
                    state["current"] = json!((whole(&state["current"]) - by).max(0));
                }
            }
            return Ok(());
        }
        let delay = whole(&self.scene(who)["captain_delay"]);
        let due =
            decide(json!({"type": "schedule", "clock": clock, "runtime": held, "delay": delay}))?;
        self.clock_state(owner, &id)["token"] = due["token"].clone();
        let mut fired = Vec::new();
        for row in rows(&due["due"]) {
            let beat = clock["beats"][whole(&row["index"]) as usize].clone();
            let missed = self.fire(who, owner, clock, &beat, now, false)?;
            if !(missed && truthy(&beat["chance_refund"])) {
                fired.push(raw_text(&row["key"]));
            }
        }
        let state = self.clock_state(owner, &id);
        if !state["fired"].is_array() {
            state["fired"] = json!([]);
        }
        for key in fired {
            self.beat_fired(owner, &id, &key);
        }
        if self.campaign["entities"][owner]["kind"] == "location" {
            // The scene keeps a copy, where older readers look for it.
            let state = self.clock_state(owner, &id).clone();
            let round = json!(whole(&state["token"]));
            let scene = self.scene_mut(who);
            scene["clock_round"] = round.clone();
            scene["clock_fired"] = state["fired"].clone();
            self.data_mut(who)["clock_round"] = round;
        }
        Ok(())
    }

    fn beat_fired(&mut self, owner: &str, clock: &str, key: &str) {
        add_word(self.clock_state(owner, clock), "fired", key);
    }

    /// Roll a beat's chance, then do what it says. Returns whether it missed.
    fn fire(
        &mut self,
        who: &str,
        owner: &str,
        clock: &Value,
        beat: &Value,
        now: &Value,
        fill: bool,
    ) -> Play<bool> {
        if !beat.is_object() || !truthy(beat) {
            return Ok(false);
        }
        let mut chance = decide(json!({"type": "chance", "beat": beat}))?;
        if let Some(formula) = chance["draw"].as_str() {
            let face = match self.dice.throw(formula) {
                Ok(thrown) => thrown.dice.first().copied().unwrap_or(0),
                Err(reason) => return refuse(reason),
            };
            chance = decide(json!({"type": "chance", "beat": beat, "face": face}))?;
        }
        let sound = either(raw_text(&beat["stinger"]), raw_text(&beat["sfx"]));
        let sound = (!sound.trim().is_empty()).then(|| sound.trim().to_string());
        let missed = !truthy(&chance["ok"]);
        let mut row = json!({
            "kind": "clock", "owner": owner, "clock_id": clock["id"],
            "chance_roll": chance["roll"], "chance_detail": chance["detail"],
            "sfx": sound, "fill": fill,
        });
        let line = if missed {
            row["chance_miss"] = json!(true);
            let line = text(&beat["miss_text"]);
            if !line.is_empty() {
                self.fact("character", &line, &[who]);
            }
            line
        } else {
            let op = either(raw_text(&beat["op"]), raw_text(&beat["do"]));
            let op = either(op.trim().into(), "note");
            row["op"] = json!(op);
            if matches!(now["kind"].as_str(), Some("place_round" | "world_round")) {
                self.mark_beat(who, &op)?;
            }
            row["event_id"] = json!(format!("clock:{owner}:{}:{op}", raw_text(&clock["id"])));
            either(
                self.do_beat(who, owner, &op, beat)?,
                raw_text(&beat["text"]),
            )
        };
        for key in ["clock", "line", "note"] {
            row[key] = json!(line);
        }
        self.results.push(row);
        Ok(missed)
    }

    /// One authored beat. Returns the line the player hears.
    fn do_beat(&mut self, who: &str, owner: &str, op: &str, beat: &Value) -> Play<String> {
        let authored = text(&beat["text"]);
        let owner_kind = raw_text(&self.campaign["entities"][owner]["kind"]);
        match op {
            "cast_off" => {
                if !self.casts_off(who) {
                    return Ok(authored);
                }
                Ok(either(
                    authored,
                    "The skiffman casts off without you. The fog closes over the gap he left.",
                ))
            }
            "close_in" if self.captain_state(who).as_deref() == Some("escaped") => Ok(authored),
            "draw" | "close_in" => {
                self.raise_threat(who);
                let named = if op == "draw" {
                    text(&beat["encounter"])
                } else {
                    String::new()
                };
                self.bring_foes(&named);
                let mut told = json!({"actor": who, "threat": true, "clock": true});
                let usual = if op == "draw" {
                    told["draw"] = json!(true);
                    "Something steps into the place with you."
                } else {
                    "Something in the fog comes up the slipway."
                };
                self.event("remain", told);
                Ok(either(either(self.appearance(), authored), usual))
            }
            "wake" => {
                let said = either(self.wake_here(who), authored);
                if !said.is_empty() {
                    let threat = truthy(&self.scene(who)["threat"]);
                    self.event(
                        "remain",
                        json!({"actor": who, "threat": threat, "clock": true, "wake": true}),
                    );
                }
                Ok(said)
            }
            "climate" => {
                let climate = text(&beat["climate"]).to_lowercase();
                let place = if owner_kind == "location" {
                    owner.to_string()
                } else {
                    self.here()
                };
                if climate.is_empty() || self.by_id(&place).is_none() {
                    return Ok(authored);
                }
                if truthy(&self.profile["world"]["climates"][climate.as_str()]["weather"]) {
                    let mut weather = self.weather(&place);
                    if !has(&weather, &climate) {
                        weather.push(climate.clone());
                        self.data_mut(&place)["weather"] = json!(weather);
                    }
                } else {
                    let data = self.data_mut(&place);
                    data["environment"] = json!(climate);
                    drop_key(data, "weather");
                }
                self.event(
                    "climate",
                    json!({"place": place, "climate": climate, "clock": true}),
                );
                Ok(either(authored, format!("The air shifts — {climate}.")))
            }
            "status" => {
                let status = &beat["status"];
                if !truthy(status) {
                    return Ok(authored);
                }
                if self.campaign["entities"][who]["kind"] == "enemy" {
                    self.add_status(who, status, &beat["rounds"]);
                } else {
                    let mut card = json!({"name": raw_text(status), "does": ""});
                    if let Some(rounds) = number(&beat["rounds"]) {
                        card["rounds"] = json!(rounds as i64);
                    }
                    let mut held = rows(&self.data(who)["ailments"]).to_vec();
                    held.push(card);
                    self.data_mut(who)["ailments"] = json!(held);
                }
                Ok(either(
                    authored,
                    format!("{} takes hold.", raw_text(status)),
                ))
            }
            "break_item" => {
                let item = text(&beat["item"]);
                if item.is_empty() || self.by_id(&item).is_none() {
                    return Ok(authored);
                }
                self.data_mut(&item)["broken"] = json!(true);
                for pc in self.ids_of("pc") {
                    let mut hands = self.hands(&pc);
                    if has(&hands, &item) {
                        hands.retain(|held| *held != item);
                        self.data_mut(&pc)["hands"] = json!(hands);
                    }
                }
                self.event("break_item", json!({"item": item, "clock": true}));
                Ok(either(authored, format!("{} breaks.", self.name(&item))))
            }
            "emit_event" => {
                let event = text(&beat["event"]);
                if !event.is_empty() {
                    self.clock_event("event", Some(who), json!({"event": event}))?;
                }
                Ok(authored)
            }
            "effect" => {
                self.apply_effect(who, Some(who), &beat["effect"])?;
                Ok(either(authored, raw_text(&beat["effect"]["line"])))
            }
            "note" if !authored.is_empty() => {
                self.fact("character", &authored, &[who]);
                self.event("remain", json!({"actor": who, "clock": true, "note": true}));
                Ok(authored)
            }
            _ => Ok(authored),
        }
    }

    /// Foes held back for this place step into it.
    pub(super) fn bring_foes(&mut self, encounter: &str) {
        let here = self.here();
        let encounter = either(encounter.into(), raw_text(&self.data(&here)["draws"]));
        if encounter.is_empty() {
            return;
        }
        for foe in self.ids_of("enemy") {
            if self.data(&foe)["encounter"] == encounter.as_str() {
                self.data_mut(&foe)["location"] = json!(here);
            }
        }
        if let Some(pc) = self.first_pc() {
            self.see_foes(&pc);
        }
    }

    pub fn add_status(&mut self, foe: &str, status: &Value, rounds: &Value) -> Value {
        let (name, rounds) = if status.is_object() {
            let name = ["name", "id", "kind"]
                .iter()
                .map(|key| raw_text(&status[*key]))
                .find(|name| !name.is_empty())
                .unwrap_or_default();
            let own = &status["rounds"];
            (name, if rounds.is_null() { own } else { rounds })
        } else {
            (raw_text(status), rounds)
        };
        let key = name.trim().to_lowercase().replace([' ', '-'], "_");
        let mut card = json!({"id": new_id("st")});
        match key.as_str() {
            "knocked_down" | "knockeddown" => {
                card["name"] = json!("Knocked Down");
                card["kind"] = json!("knocked_down");
                card["blocks_attack"] = json!(true);
                card["rounds"] = json!(if rounds.is_null() { 1 } else { whole(rounds) });
            }
            "confused" => {
                card["name"] = json!("Confused");
                card["kind"] = json!("confused");
            }
            _ => {
                card["name"] = json!(either(name.trim().into(), "Status"));
                card["kind"] = json!(either(key, "status"));
                card["blocks_attack"] = json!(true);
                if !rounds.is_null() {
                    card["rounds"] = json!(whole(rounds));
                }
            }
        }
        let mut held = rows(&self.data(foe)["statuses"]).to_vec();
        held.push(card.clone());
        self.data_mut(foe)["statuses"] = json!(held);
        self.event("status", json!({"entity": foe, "add": card}));
        card
    }

    // -- rounds -----------------------------------------------------------------------

    /// A new round begins. The place takes its toll, then its clocks move.
    /// Returns the line of the last one that spoke.
    pub fn next_round(&mut self, who: &str) -> Play<String> {
        let round = self.begin_round(who);
        self.place_toll(who, round)?;
        self.tick_clocks(who)
    }

    pub(super) fn begin_round(&mut self, who: &str) -> i64 {
        let data = self.data_mut(who);
        let round = whole(&data["round_token"]) + 1;
        data["round_token"] = json!(round);
        drop_key(data, "chase_left");
        drop_key(data, "chase_round");
        round
    }

    /// The place's clocks move, and the world's.
    pub(super) fn tick_clocks(&mut self, who: &str) -> Play<String> {
        let here = self.here();
        let Some(place) = self.by_id(&here) else {
            return Ok(String::new());
        };
        let data = &place["data"];
        if truthy(&data["clock"]) && !truthy(&data["clocks"]) {
            let clocks = from_beats(&data["clock"]);
            self.data_mut(&here)["clocks"] = json!(clocks);
        }
        if self.by_id("world").is_none() {
            self.campaign["entities"]["world"] = json!({
                "id": "world", "kind": "world", "name": "World", "data": {"clocks": []},
            });
        }
        let before = self.results.len();
        for kind in ["place_round", "world_round"] {
            self.clock_event(kind, Some(who), json!({"place": here}))?;
        }
        Ok(self.results[before..]
            .iter()
            .filter(|row| row["kind"] == "clock")
            .map(|row| raw_text(&row["line"]))
            .rfind(|line| !line.is_empty())
            .unwrap_or_default())
    }

    /// What the dark or the weather costs, once a round.
    pub(super) fn place_toll(&mut self, who: &str, round: i64) -> Play<()> {
        let here = self.here();
        let status = self.environment(&here);
        let light = super::light::added(&self.light_sources(who));
        let toll = self.light.sanity_toll(&status, light, &self.weather(&here));
        self.data_mut(who)["env_round"] = json!(round);
        if toll != 0 {
            let reason = if status.is_empty() {
                "environment".into()
            } else {
                format!("{status} (light {light})")
            };
            self.change_sanity(who, toll, &reason)?;
        }
        Ok(())
    }

    // -- authored effects ------------------------------------------------------------------

    /// What an authored `effect` does to the actor, or to `target`.
    pub fn apply_effect(&mut self, who: &str, target: Option<&str>, effect: &Value) -> Play<Value> {
        let mut out = Map::new();
        let name = self.name(who);
        for (key, value) in fields(effect) {
            match key.as_str() {
                "status_rounds" => {}
                "damage" => {
                    let Some(target) = target else { continue };
                    let (amount, dice) = self.amount(&value, who, &format!("{name}'s damage"))?;
                    let old = whole(&self.data(target)["hp"]);
                    let hp = self.damage(target, amount, &json!(format!("{name}'s damage")))?;
                    out.insert("damage".into(), json!(old - hp));
                    out.insert("new_hp".into(), json!(hp));
                    if !dice.is_empty() {
                        out.insert("damage_dice".into(), json!(dice));
                    }
                }
                "heal" => {
                    let hp = self.heal(&name, whole(&value), &json!("ability"))?;
                    out.insert(key, json!(hp));
                }
                "sanity" => {
                    let now = self.change_sanity(who, whole(&value), "ability")?;
                    out.insert(key, json!(now));
                }
                "grant" => {
                    let items = listed(&value);
                    for item in &items {
                        self.grant(who, item);
                    }
                    out.insert("granted".into(), json!(items));
                }
                "journal" => {
                    let words = raw_text(if value.is_object() {
                        &value["text"]
                    } else {
                        &value
                    });
                    self.fact("character", &words, &[who]);
                    out.insert(key, json!(words));
                }
                "learn" => {
                    let mut learned = Vec::new();
                    for fact in listed(&value).iter().map(raw_text) {
                        if self.impart(who, &fact) {
                            learned.push(fact);
                        }
                    }
                    if !learned.is_empty() {
                        self.facts_learned(who, &learned);
                        out.insert("learned".into(), json!(learned));
                    }
                }
                "condition" => {
                    let words = raw_text(&value);
                    add_word(self.data_mut(who), "conditions", &words);
                    self.event("condition", json!({"entity": who, "add": words}));
                    out.insert(key, value);
                }
                "status" => {
                    let card =
                        self.add_status(target.unwrap_or(who), &value, &effect["status_rounds"]);
                    out.insert(key, card);
                }
                _ => {
                    out.insert(format!("effect:{key}"), value);
                }
            }
        }
        Ok(Value::Object(out))
    }

    /// A flat number, or dice.
    fn amount(&mut self, value: &Value, who: &str, purpose: &str) -> Play<(i64, Vec<i64>)> {
        let words = text(value);
        if value.is_number() || words.is_empty() || words.parse::<i64>().is_ok() {
            return Ok((whole(value), Vec::new()));
        }
        if super::dice::is_formula(&words) {
            let rolled = self.roll(&words, who, purpose)?;
            return Ok((rolled.total, rolled.dice));
        }
        Ok((words.parse::<f64>().map_or(0, |n| n as i64), Vec::new()))
    }

    /// Someone learns a scenario fact. Returns whether it was new to them.
    pub fn impart(&mut self, who: &str, fact: &str) -> bool {
        let Some(at) = rows(&self.campaign["facts"])
            .iter()
            .position(|row| row["id"] == fact)
        else {
            return false;
        };
        let row = &mut self.campaign["facts"][at];
        if has(&ids(&row["known_by"]), who) {
            return false;
        }
        add_word(row, "known_by", who);
        self.event("fact_learned", json!({"entity": who, "facts": [fact]}));
        true
    }
}

fn listed(value: &Value) -> Vec<Value> {
    value
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![value.clone()])
}
