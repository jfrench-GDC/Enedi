//! The round, and what the dice in it are spent on: a fist, a mark, a face.

use serde_json::{json, Value};

use super::gate::{partial_band, CRITICAL};
use super::journal::Moment;
use super::pool::*;
use super::rolls::whole_or;
use super::table::{refuse, tagged, Play, Refusal, Table};
use super::value::*;

fn reset(resource: &str) -> Value {
    json!({"op": "adjust", "resource": resource, "amount": {
        "calc": "sub", "of": [{"lit": 0}, {"ref": format!("resource.{resource}")}],
    }})
}

/// `3/2`, `0.5` or `2` as a whole number over another.
fn ratio(value: &Value) -> Option<(i64, i64)> {
    let words = match value {
        Value::Number(number) => number.to_string(),
        value => text(value),
    };
    let (over, under) = if let Some((over, under)) = words.split_once('/') {
        (over.trim().parse().ok()?, under.trim().parse().ok()?)
    } else {
        let (whole, part) = words.split_once('.').unwrap_or((&words, ""));
        let under = 10_i64.checked_pow(part.len() as u32)?;
        (format!("{whole}{part}").parse().ok()?, under)
    };
    let (mut a, mut b): (i64, i64) = (i64::abs(over), under);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    (under != 0 && a != 0)
        .then(|| (over / a, under / a))
        .or((under != 0).then_some((0, 1)))
}

/// What a mark is called, by its id first.
pub(super) fn mark_id(mark: &Value) -> String {
    either(raw_text(&mark["id"]), raw_text(&mark["name"]))
}

impl Table {
    pub(super) fn cannot_afford<T>(
        actor: &str,
        item: &str,
        ability: &str,
        short: &[String],
    ) -> Play<T> {
        let who = if actor == "pc" {
            "You".into()
        } else {
            quoted(actor)
        };
        let faces = either(short.join(" or "), "the right face");
        Err(Refusal {
            reason: format!(
                "{who} cannot afford {} on {}: missing {}",
                quoted(ability),
                quoted(item),
                short.join(", ")
            ),
            told: if ability == "look" {
                format!(
                    "None of your dice show {faces} this round, so you can't look harder yet. \
                     Roll the next round to try again."
                )
            } else {
                format!(
                    "Your dice this round don't cover the {faces} that needs. \
                     Roll the next round to try again."
                )
            },
            missing: false,
        })
    }

    /// Who acts, once nothing stops them.
    pub(super) fn ready_to_act(&mut self, actor: &str, verb: &str) -> Play<String> {
        self.require_quiet(actor, verb)?;
        let who = self.resolve(actor)?;
        self.require_alive(&who)?;
        self.no_blow_waiting(actor, &who)?;
        Ok(who)
    }

    // -- the round --------------------------------------------------------------------------

    pub(super) fn roll_round(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        let who = &self.ready_to_act(&actor, "roll_round")?;
        self.pin_pool()?;
        let started = self.results.len();
        let dice = self.seated_dice(who);
        self.seat(
            who,
            Start {
                pool: Some(json!({})),
                ..Start::default()
            },
        );
        self.play_plain(who, "open_pool", Ask::with(&spec["command_id"]))?;
        let shown: Vec<Value> = dice
            .iter()
            .zip(self.last_faces())
            .filter(|(die, _)| !rows(&die["faces"]).is_empty())
            .map(|(die, value)| {
                let faces = rows(&die["faces"]);
                let at = (value - 1).rem_euclid(faces.len() as i64) as usize;
                json!({"die": die["id"], "value": value, "face": faces[at]})
            })
            .collect();
        self.copy_to_sheet(who, None);
        let pool = self.written_pool(who);
        self.data_mut(who)["pool"] = pool.clone();
        self.reset_reactions(who);
        self.data_mut(who)["pool_at_roll"] = pool.clone();
        let hurt = self.hurt_by(who, &shown)?;
        if hurt > 0 {
            let before = whole(&self.data(who)["hp"]);
            self.seat(who, Start::with(&[("shown_hurt", hurt), ("hp", before)]));
            self.play_plain(who, "hurt_shown", Ask::default())?;
            let after = self.balance_of(who, "hp").unwrap_or(before);
            self.hp_written(who, who, after, &json!("the hurt face"))?;
        }
        self.event(
            "roll_round",
            json!({"actor": who, "shown": shown, "pool": pool}),
        );
        let mut told = json!({"kind": "roll_round", "actor": actor, "shown": shown, "pool": pool});
        let at = self.results.len();
        self.results.push(told.clone());
        let fighting = truthy(&self.scene(who)["threat"]);
        let round = whole(&self.scene(who)["combat_round"]);
        let ticks = spec["tick_clock"] != json!(false);
        let clock = self.count_pool_round(who, ticks)?;
        if !clock.is_empty() {
            told["clock"] = json!(clock);
        }
        let still = truthy(&self.scene(who)["threat"]);
        self.scene_mut(who);
        if fighting && still {
            let round = round.max(1) + 1;
            self.scene_mut(who)["combat_round"] = json!(round);
            told["combat_round"] = json!(round);
            let place = json!({"place": self.here()});
            self.clock_event("combat_round", Some(who), place)?;
        }
        // An omen or a hurt face may have ended them, and then nobody strikes.
        let standing = self.require_alive(who).is_ok();
        if standing && truthy(&self.scene(who)["threat"]) {
            for (key, value) in fields(&self.open_blows(who)?) {
                if truthy(&value) {
                    told[&key] = value;
                }
            }
        }
        self.results[at] = told.clone();
        self.settle();
        told["clock"] = json!(clock);
        let toll = self.results[started..]
            .iter()
            .rfind(|row| row["kind"] == "sanity");
        if let Some(toll) = toll {
            told["sanity_from"] = toll["from"].clone();
            told["sanity_to"] = toll["to"].clone();
        }
        Ok(told)
    }

    /// How many of the faces that came up are ones an omen darkened.
    fn hurt_by(&mut self, who: &str, shown: &[Value]) -> Play<i64> {
        let hurt: Vec<Value> = rows(&self.data(who)["hurt_faces"])
            .iter()
            .filter(|row| row.is_object())
            .cloned()
            .collect();
        if shown.is_empty() || hurt.is_empty() {
            return Ok(0);
        }
        let mut names: Vec<String> = Vec::new();
        let mut code = |name: &Value| {
            let name = raw_text(name);
            let at = names.iter().position(|known| *known == name);
            at.unwrap_or_else(|| {
                names.push(name);
                names.len() - 1
            }) as i64
                + 1
        };
        let mut book = self.pool_book();
        need_balances(&mut book, ["shown_hurt".to_string()].iter());
        let mut steps = vec![reset("shown_hurt")];
        for (at, face) in shown.iter().enumerate() {
            for (row, mark) in hurt.iter().enumerate() {
                let id = |kind: &str| format!("{kind}_{at}_{row}");
                let index = mark.get("index").map_or(-1, whole);
                set_values(
                    &mut book,
                    &[
                        (&id("shown_die"), code(&face["die"])),
                        (&id("shown_face"), whole(&face["value"]) - 1),
                        (&id("hurt_die"), code(&mark["die"])),
                        (&id("hurt_face"), index),
                    ],
                );
                let same = |a: &str, b: &str| {
                    json!({"calc": "eq", "of": [
                        {"ref": format!("value.{}", id(a))}, {"ref": format!("value.{}", id(b))},
                    ]})
                };
                steps.push(json!({
                    "op": "branch",
                    "when": {"all": [
                        same("shown_die", "hurt_die"), same("shown_face", "hurt_face"),
                    ]},
                    "then": [{"op": "adjust", "resource": "shown_hurt", "amount": {"lit": 1}}],
                }));
            }
        }
        steps.push(number_step(
            "shown_hurt",
            json!({"ref": "resource.shown_hurt"}),
        ));
        steps.push(json!({"op": "commit"}));
        rule(&mut book, "match_hurt")["steps"] = json!(steps);
        self.seat(who, Start::with(&[("shown_hurt", 0)]));
        self.play_rule(who, "match_hurt", &book, Ask::default())?;
        Ok(self.balance_of(who, "shown_hurt").unwrap_or(0))
    }

    /// A round passes: the place takes its toll, then the clocks move.
    pub(super) fn count_pool_round(&mut self, who: &str, ticks: bool) -> Play<String> {
        let round = self.begin_round(who);
        self.pool_toll(who, round)?;
        if !ticks {
            return Ok(String::new());
        }
        self.seat(who, Start::default());
        self.play_plain(who, "count_round", Ask::seated())?;
        let counted = self.balance_of("track", "counted_round").unwrap_or(0);
        self.scene_mut(who)["clock_round"] = json!(counted);
        self.tick_clocks(who)
    }

    fn pool_toll(&mut self, who: &str, round: i64) -> Play<()> {
        if self.data(who).get("env_round").map(whole) == Some(round) {
            return Ok(());
        }
        let here = self.here();
        let (status, weather) = (self.environment(&here), self.weather(&here));
        let light = super::light::added(&self.light_sources(who));
        let mut seeds = self.light.seeds(&status, &weather);
        seeds.push(("source_light", light));
        self.data_mut(who)["env_round"] = json!(round);
        let mut book = self.pool_book();
        set_values(&mut book, &seeds);
        let before = whole(&self.data(who)["sanity"]);
        self.seat(who, Start::with(&[("sanity", before), ("light_level", 0)]));
        self.play_rule(who, "charge_sanity", &book, Ask::default())?;
        let after = self.balance_of(who, "sanity").unwrap_or(before);
        let reason = if status.is_empty() {
            "environment".into()
        } else {
            format!("{status} (light {light})")
        };
        self.sanity_written(who, after, &reason)
    }

    /// Note on the pin what a clock's beat is about to do.
    pub(super) fn mark_beat(&mut self, who: &str, op: &str) -> Play<()> {
        let flag = match op {
            "cast_off" => "captain_left",
            "close_in" | "draw" | "wake" => "threat_up",
            "climate" => "climate_shift",
            "status" => "status_on",
            "emit_event" => "event_on",
            "unlock_ability" => "unlock_on",
            "break_item" => "break_on",
            "effect" => "effect_on",
            _ => return Ok(()),
        };
        if self.pool_pin().is_none() {
            return Ok(());
        }
        let mut book = self.pool_book();
        let beat = rule(&mut book, "fire_clock");
        beat["steps"] =
            json!([{"op": "adjust", "resource": flag, "set": {"lit": 1}}, {"op": "commit"}]);
        beat["outputs"] = json!([]);
        self.seat(who, Start::default());
        self.play_rule(who, "fire_clock", &book, Ask::seated())?;
        Ok(())
    }

    // -- a face ----------------------------------------------------------------------------------

    pub(super) fn spend_face(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        self.require_quiet(&actor, "spend_face")?;
        let who = &self.resolve(&actor)?;
        if whole(&self.data(who)["face_points"]) < 1 {
            return refuse("you have no face-points to spend");
        }
        let attribute = self.attribute(&raw_text(&spec["attribute"]));
        let dice = self.aligned_dice(who);
        let count = whole_or(&self.profile["rules"]["die_count"], dice.len() as i64);
        let unlocked = whole_or(&self.data(who)["dice_unlocked"], count);
        let wanted = match &spec["die"] {
            Value::Null => "0".to_string(),
            Value::Number(at) => at.to_string(),
            die => text(die).to_lowercase(),
        };
        let at = match wanted.parse::<usize>() {
            Ok(at) => Some(at).filter(|at| *at < dice.len()),
            Err(_) => dice
                .iter()
                .position(|die| raw_text(&die["id"]).to_lowercase() == wanted),
        };
        let Some(at) = at else {
            return refuse("no such die");
        };
        if at as i64 >= unlocked {
            return refuse("that die is still locked");
        }
        let index = whole(&spec["face"]);
        if !(0..rows(&dice[at]["faces"]).len() as i64).contains(&index) {
            return refuse("no such face");
        }
        self.pin_pool()?;
        let mut book = self.pool_book();
        let step = &mut rule(&mut book, "change_face")["steps"][0];
        step["die"] = dice[at]["id"].clone();
        step["index"] = json!(index);
        step["attribute"] = json!(attribute);
        self.seat(who, Start::default());
        self.play_rule(who, "change_face", &book, Ask::with(&spec["command_id"]))?;
        self.copy_to_sheet(who, None);
        let proficiency = self.count_faces(who);
        let data = self.data_mut(who);
        let now = face(&data["dice"][at]["faces"][index as usize]);
        let mut hurt = rows(&data["hurt_faces"]).to_vec();
        hurt.retain(|row| !(row["die"] == dice[at]["id"] && row["index"] == index));
        data["hurt_faces"] = json!(hurt);
        let told = json!({
            "actor": who, "die": dice[at]["id"], "die_index": at, "face": index,
            "attribute": attribute, "face_now": now, "face_points": data["face_points"],
            "proficiency": proficiency,
        });
        self.event("face_point_spent", tagged("spend_face", told.clone()));
        let out = tagged("spend_face", told);
        self.results.push(out.clone());
        self.settle();
        Ok(out)
    }

    // -- aiming ------------------------------------------------------------------------------------

    /// Who is aimed at, and the weak point when one was named.
    pub(super) fn aim(&self, who: &str, target: &str) -> Play<(String, Option<Value>)> {
        let key = target.trim().to_lowercase();
        if key.is_empty() {
            return refuse("no target");
        }
        for foe in self.foes_near(who) {
            let id = raw_text(&foe["id"]);
            if let Some(mark) = self.matched_point(&id, &key) {
                if !has(&self.known_marks(who, &id), mark_id(&mark).trim()) {
                    return refuse("you have not made that mark out — look harder, or examine it");
                }
                return Ok((id, Some(mark)));
            }
        }
        let foe = self.resolve(target.trim())?;
        let entity = &self.campaign["entities"][foe.as_str()];
        if entity["kind"] == "enemy" {
            if !self.shares_place(who, &foe) {
                return refuse(format!("{} is not here", self.name(&foe)));
            }
            if !Self::alive(entity) {
                return refuse(format!("{} is already down", quoted(&self.name(&foe))));
            }
        }
        Ok((foe, None))
    }

    /// Whether a blow at the body, not at a mark, only glances off.
    pub(super) fn glances(&self, foe: &str) -> bool {
        let data = self.data(foe);
        !rows(&data["weak_points"]).is_empty()
            && matches!(
                text(&data["body_shot"]).to_lowercase().as_str(),
                "glance" | "glancing" | "half"
            )
    }

    /// What a hit comes to once the body or the mark has had its say.
    pub(super) fn scaled(
        &mut self,
        who: &str,
        raw: i64,
        foe: &str,
        mark: Option<&Value>,
    ) -> Play<(i64, bool)> {
        if raw <= 0 || self.campaign["entities"][foe]["kind"] != "enemy" {
            return Ok((raw, false));
        }
        let glances = mark.is_none() && self.glances(foe);
        let (over, under) = mark
            .and_then(|mark| ratio(&mark["damage_mult"]))
            .unwrap_or((1, 1));
        let mut book = self.pool_book();
        set_values(
            &mut book,
            &[
                ("raw_damage", raw),
                ("glance", i64::from(glances)),
                ("mark_aimed", i64::from(mark.is_some())),
                (
                    "mark_bonus",
                    mark.map_or(0, |mark| whole(&mark["damage_bonus"])),
                ),
                ("mark_mult", over),
                ("mark_mult_over", under),
                // A table saved before the exact ratio still reads the percentage.
                (
                    "mark_mult_pct",
                    (over as f64 * 100.0 / under as f64).round_ties_even() as i64,
                ),
            ],
        );
        self.seat(who, Start::with(&[("scaled_damage", 0)]));
        let played = self.play_rule(who, "scale_damage", &book, Ask::default())?;
        let scaled = output(&played, "scaled_damage").as_i64();
        let scaled = scaled
            .or_else(|| self.balance_of(who, "scaled_damage"))
            .unwrap_or(raw);
        Ok((scaled, glances && scaled != raw))
    }

    /// Let the pin take a wound off somebody else, and keep the actor's own balance.
    pub(super) fn wound(&mut self, who: &str, foe: &str, damage: i64, source: &Value) -> Play<()> {
        let own = whole(&self.data(who)["hp"]);
        let theirs = whole(&self.data(foe)["hp"]);
        let mut book = self.pool_book();
        set_values(&mut book, &[("bonus", damage.max(0))]);
        self.seat(who, Start::with(&[("hp", theirs)]));
        self.play_rule(who, "deal_damage", &book, Ask::default())?;
        let after = self.balance_of(who, "hp").unwrap_or(theirs);
        self.campaign["procedure_state"]["values"][super::procedures::slot(who, "hp")] = json!(own);
        self.hp_written(foe, foe, after, source)
    }

    /// What the author has a struck mark do.
    pub(super) fn mark_struck(
        &mut self,
        who: &str,
        foe: &str,
        mark: Option<&Value>,
    ) -> Play<Value> {
        match mark.map(|mark| &mark["on_hit"]) {
            Some(effect) if effect.is_object() && truthy(effect) => {
                self.apply_effect(who, Some(foe), effect)
            }
            _ => Ok(json!({})),
        }
    }

    // -- a fist ------------------------------------------------------------------------------------

    pub(super) fn strike(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        let who = &self.ready_to_act(&actor, "strike")?;
        let (foe, mark) = self.aim(who, &raw_text(&spec["target"]))?;
        let mark = mark.as_ref();
        let rules = self.profile["rules"].clone();
        let number = |key: &str, unset: i64| rules.get(key).map_or(unset, whole);
        let names = ids(&rules["fist_attributes"]);
        let cost = number("fist_cost", 1);
        let pool = json!(fields(&self.data(who)["pool"]));
        let wanted = text(&spec["attribute"]).to_lowercase();
        let named = names.iter().find(|name| name.to_lowercase() == wanted);
        let attribute = named
            .or_else(|| names.iter().find(|name| whole(&pool[*name]) >= cost))
            .cloned()
            .unwrap_or_default();
        if attribute.is_empty() || whole(&pool[&attribute]) < cost {
            let short: Vec<String> = names.iter().map(|name| format!("{name} x{cost}")).collect();
            return Self::cannot_afford(&actor, "fists", "strike", &[short.join(" or ")]);
        }
        self.pin_pool()?;
        let mut ac = whole(&self.data(&foe)["ac"]);
        if let Some(mark) = mark {
            ac = (ac + whole(&mark["ac_mod"])).max(1);
        }
        let raw = number("fist_damage", 1).max(1);
        let (scaled, glancing) = self.scaled(who, raw, &foe, mark)?;
        let mut book = self.pool_book();
        let id = format!("strike_{}", attribute.to_lowercase());
        let step = &mut rule(&mut book, &id)["steps"][0];
        for (key, value) in [
            ("ac", (ac - number("fist_to_hit", 0)).max(1)),
            ("damage", scaled.max(0)),
            ("cost", cost.max(1)),
            ("auto_hit", whole_or(&rules["crit_natural"], 20)),
            ("auto_miss", whole_or(&rules["fumble_natural"], 1)),
        ] {
            step[key] = json!(value);
        }
        self.seat(
            who,
            Start {
                pool: Some(pool.clone()),
                ..Start::default()
            },
        );
        let wounds =
            |table: &Self| whole(&table.campaign["procedure_state"]["wounds"][foe.as_str()]);
        let before = wounds(self);
        let ask = Ask {
            foe: &foe,
            ..Ask::with(&spec["command_id"])
        };
        let played = self.play_rule(who, &id, &book, ask)?;
        self.copy_to_sheet(who, Some(&pool));
        let dealt = (wounds(self) - before).max(0);
        let hit = truthy(&played["hit"]) || dealt > 0;
        let natural = self.last_faces().first().copied().unwrap_or(0);
        let mut struck = json!({});
        let damage = if hit { dealt } else { 0 };
        if hit {
            if damage > 0 {
                let source = json!(format!("{}'s fist", self.name(who)));
                self.wound(who, &foe, damage, &source)?;
            }
            struck = self.mark_struck(who, &foe, mark)?;
        }
        if Self::alive(&self.campaign["entities"][foe.as_str()]) {
            self.raise_threat(who);
        }
        let clock = self.count_pool_round(who, true)?;
        let mut told = json!({
            "actor": who, "target": foe, "attribute": attribute, "cost": {&attribute: cost},
            "d20": natural, "ac": ac, "hit": hit, "critical": false, "damage": damage,
        });
        if let Some(mark) = mark {
            told["weak_point"] = json!(mark_id(mark));
        }
        if glancing {
            told["glancing"] = json!(true);
        }
        if truthy(&struck) {
            told["mark_effect"] = struck;
        }
        if !clock.is_empty() {
            told["clock"] = json!(clock);
        }
        Ok(self.done("strike", told))
    }

    // -- a mark on a thing ------------------------------------------------------------------------------

    fn feature_here(&self, wanted: &str) -> Play<Value> {
        let key = wanted.trim().to_lowercase();
        let found = self.features_at(&self.here()).into_iter().find(|row| {
            raw_text(&row["id"]).to_lowercase() == key
                || raw_text(&row["name"]).to_lowercase() == key
                || ids(&row["words"])
                    .iter()
                    .any(|word| word.to_lowercase() == key)
        });
        found.map_or_else(|| refuse("there is no such place"), Ok)
    }

    fn mark_told(&mut self, kind: &str, who: &str, note: &str, told: Value) -> Value {
        self.fact("character", note, &[who]);
        self.done(kind, told)
    }

    pub(super) fn study(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        self.require_quiet(&actor, "study_mark")?;
        let who = &self.resolve(&actor)?;
        self.require_alive(who)?;
        self.scene_mut(who);
        let wanted = text(&spec["feature"]);
        if wanted.is_empty() {
            return refuse("name the mark to study");
        }
        let feature = self.feature_here(&wanted)?;
        let id = raw_text(&feature["id"]);
        if !has(&ids(&self.scene(who)["features"]), &id) {
            return refuse("you have not made that out");
        }
        let mark = &feature["mark"];
        if !truthy(mark) || !mark.is_object() {
            return refuse("there is no mark to study");
        }
        let mut known = ids(&self.scene(who)["marks_seen"]);
        let seen = either(
            text(&mark["prose"]["seen"]),
            "The mark is cut into the wax. The lid stays sealed.",
        );
        if has(&known, &id) {
            let told = json!({"actor": who, "feature": id, "note": seen, "revealed": true,
                              "already": true});
            return Ok(self.mark_told("study", who, &seen, told));
        }
        let cost = cost_of(&mark["cost"]);
        if cost.is_empty() {
            return refuse("this mark has no authored study cost");
        }
        let pool = json!(fields(&self.data(who)["pool"]));
        let short = short_of(&pool, &cost);
        if !short.is_empty() {
            return Self::cannot_afford(who, &either(id, "the mark"), "study", &short);
        }
        let check = &mark["check"];
        if !truthy(check) || !check.is_object() {
            return refuse("this mark has no authored study check");
        }
        self.pin_pool()?;
        let gate = self.gate(who, None, check, &cost, 0, None);
        let (dc, band) = (gate.difficulty(), partial_band(check));
        let mut book = self.pool_book();
        let floor = if band != 0 { dc - band } else { dc + 1 };
        set_values(&mut book, &[("target", dc), ("partial_floor", floor)]);
        self.throw_omen(&mut book, who, "study_mark");
        need_balances(&mut book, cost.iter().map(|(name, _)| name));
        charge(rule(&mut book, "study_mark"), &cost);
        let mut values = balances_in(&pool, &cost);
        values.push(("proficiency".into(), gate.proficiency));
        values.push(("sigil".into(), 0));
        self.seat(
            who,
            Start {
                values,
                mark: &id,
                ..Start::default()
            },
        );
        let ask = Ask::with(&spec["command_id"]);
        let played = self.play_rule(who, "study_mark", &book, ask)?;
        self.copy_to_sheet(who, Some(&pool));
        let (natural, total) = self.read_check(&played)?;
        let revealed = truthy(&played["hit"]);
        let outcome = if revealed && (truthy(output(&played, "critical")) || total >= CRITICAL) {
            "crit"
        } else if revealed {
            "success"
        } else if truthy(output(&played, "partial")) {
            "partial"
        } else {
            "fail"
        };
        let note = if revealed {
            known.push(id.clone());
            self.scene_mut(who)["marks_seen"] = json!(known);
            seen
        } else {
            either(
                text(&mark["prose"]["miss"]),
                "Whatever is scored there will not resolve.",
            )
        };
        let mut shown = gate.shown(natural);
        shown["omen"] = json!(self.omen_read(who, &played));
        shown["total"] = json!(total);
        shown["outcome"] = json!(outcome);
        let told = json!({
            "actor": who, "feature": id, "note": note, "revealed": revealed,
            "cost": cost_shown(&cost), "gate": shown, "result": outcome,
        });
        Ok(self.mark_told("study", who, &note, told))
    }

    /// What the omens on the actor took off the throw.
    pub(super) fn omen_read(&self, who: &str, played: &Value) -> i64 {
        match output(played, "omen") {
            Value::Null => self.balance_of(who, "omen").unwrap_or(0),
            omen => whole(omen),
        }
    }

    pub(super) fn recall(&mut self, spec: &Value) -> Play<Value> {
        let actor = raw_text(&spec["actor"]);
        self.require_quiet(&actor, "recall_mark")?;
        let who = &self.resolve(&actor)?;
        self.require_alive(who)?;
        self.scene_mut(who);
        let wanted = text(&spec["feature"]);
        if wanted.is_empty() {
            return refuse("name the mark to recall");
        }
        let feature = self.feature_here(&wanted)?;
        let id = raw_text(&feature["id"]);
        if !has(&ids(&self.scene(who)["marks_seen"]), &id) {
            return refuse("you have not made the mark out");
        }
        let mut recalled = ids(&self.scene(who)["marks_recalled"]);
        if has(&recalled, &id) {
            let note = "You already wrote down where you had seen that mark.";
            let told = json!({"actor": who, "feature": id, "note": note, "already": true});
            return Ok(self.mark_told("recall", who, note, told));
        }
        let mut cost = cost_of(&feature["mark"]["recall"]["cost"]);
        if cost.is_empty() {
            cost = cost_of(&self.profile["rules"]["recall_cost"]);
        }
        if cost.is_empty() {
            return refuse("this mark has no authored recall cost");
        }
        let pool = json!(fields(&self.data(who)["pool"]));
        let short = short_of(&pool, &cost);
        if !short.is_empty() {
            return Self::cannot_afford(who, &either(id, "the mark"), "recall", &short);
        }
        self.pin_pool()?;
        let mut book = self.pool_book();
        need_balances(&mut book, cost.iter().map(|(name, _)| name));
        let mut values = balances_in(&pool, &cost);
        values.extend([("sigil".to_string(), 1), ("recalled".to_string(), 0)]);
        let already = ids(&self.data(who)["journal_unlocked"]);
        // Every passage that waits for a recalled mark, and which mark it waits for.
        let mut marks: Vec<String> = Vec::new();
        let mut waiting: Vec<(String, usize)> = Vec::new();
        for (passage, mark) in self.passages_after(who, "recall", "feature") {
            let at = marks.iter().position(|known| *known == mark);
            let at = at.unwrap_or_else(|| {
                marks.push(mark);
                marks.len() - 1
            });
            if !has(&already, &passage) {
                waiting.push((passage, at + 1));
            }
        }
        let closed: Vec<String> = waiting.iter().map(|(passage, _)| passage.clone()).collect();
        name_cards(&mut book, closed.iter().chain(&already));
        let here = marks
            .iter()
            .position(|mark| *mark == id)
            .map_or(0, |at| at + 1);
        set_values(&mut book, &[("recall_feature", here as i64)]);
        let row = rule(&mut book, "recall_mark");
        charge(row, &cost);
        for (passage, at) in &waiting {
            append(
                &mut row["steps"],
                json!({
                    "op": "branch",
                    "when": {"calc": "eq", "of": [{"ref": "value.recall_feature"}, {"lit": at}]},
                    "then": [{"op": "move", "card": passage, "from": "closed", "to": "journal"}],
                }),
            );
        }
        self.seat(
            who,
            Start {
                values,
                zones: Some(self.journal_zones(who, &already, &closed)),
                mark: &id,
                ..Start::default()
            },
        );
        let ask = Ask::with(&spec["command_id"]);
        self.play_rule(who, "recall_mark", &book, ask)?;
        self.copy_to_sheet(who, Some(&pool));
        let opened = self.open_moved(who, &already);
        let note = opened
            .iter()
            .filter_map(|passage| self.journal_entry(who, passage))
            .map(|entry| text(&entry["text"]))
            .find(|words| !words.is_empty())
            .unwrap_or_else(|| {
                "I have seen that mark before — in the margins of cases that never made \
                 the papers."
                    .into()
            });
        recalled.push(id.clone());
        self.scene_mut(who)["marks_recalled"] = json!(recalled);
        let told = json!({
            "actor": who, "feature": id, "note": note, "unlocked": opened,
            "cost": cost_shown(&cost),
        });
        Ok(self.mark_told("recall", who, &note, told))
    }

    // -- passages the rules move ----------------------------------------------------------------------------

    fn journal_zones(&self, who: &str, open: &[String], closed: &[String]) -> Value {
        json!({
            format!("{who}/pack"): self.pack_ids(who), format!("{who}/hand"): self.hands(who),
            format!("{who}/offered"): [], format!("{who}/journal"): open,
            format!("{who}/closed"): closed,
        })
    }

    /// What one of the actor's zones holds now.
    pub(super) fn zone(&self, who: &str, name: &str) -> Vec<String> {
        let zones = &self.campaign["procedure_state"]["zones"];
        let own = ids(&zones[format!("{who}/{name}")]);
        if own.is_empty() {
            ids(&zones[name])
        } else {
            own
        }
    }

    fn open_moved(&mut self, who: &str, already: &[String]) -> Vec<String> {
        let mut moved = self.zone(who, "journal");
        moved.retain(|passage| !has(already, passage));
        self.open_passages(who, moved)
    }

    /// A fallen foe opens the passages that waited for it.
    pub(super) fn open_defeat(&mut self, who: &str, foe: &Value) -> Play<()> {
        let encounter = raw_text(&foe["data"]["encounter"]);
        let names = [encounter, Self::foe_key(foe), raw_text(&foe["id"])];
        let already = ids(&self.data(who)["journal_unlocked"]);
        let closed: Vec<String> = self
            .passages_after(who, "defeat", "enemy")
            .into_iter()
            .filter(|(passage, enemy)| has(&names, enemy) && !has(&already, passage))
            .map(|(passage, _)| passage)
            .collect();
        if closed.is_empty() {
            return Ok(());
        }
        let mut book = self.pool_book();
        name_cards(&mut book, closed.iter().chain(&already));
        let mut steps: Vec<Value> = closed
            .iter()
            .rev()
            .map(|card| json!({"op": "move", "card": card, "from": "closed", "to": "journal"}))
            .collect();
        steps.push(json!({"op": "commit"}));
        rule(&mut book, "unlock_defeat")["steps"] = json!(steps);
        self.seat(
            who,
            Start {
                zones: Some(self.journal_zones(who, &already, &closed)),
                ..Start::default()
            },
        );
        self.play_rule(who, "unlock_defeat", &book, Ask::default())?;
        self.open_moved(who, &already);
        Ok(())
    }

    /// Open what a fall opens, by the pin where this game has one.
    pub(super) fn fall_opens(&mut self, who: &str, foe: &Value, pinned: bool) -> Play<()> {
        if pinned {
            return self.open_defeat(who, foe);
        }
        let encounter = raw_text(&foe["data"]["encounter"]);
        let id = raw_text(&foe["id"]);
        let what = either(encounter.clone(), either(Self::foe_key(foe), id.as_str()));
        let group = either(encounter, id);
        self.unlock(
            who,
            &Moment {
                encounter: &group,
                ..Moment::new("defeat", &what)
            },
        );
        Ok(())
    }
}
