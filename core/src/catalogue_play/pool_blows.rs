//! Blows against a character with a pool of dice, and the dice spent to turn them.

use serde_json::{json, Value};

use super::fight::{choice_sides, die_word, said, span};
use super::pool::*;
use super::table::{new_id, refuse, Play, Refusal, Table};
use super::value::*;

/// How many dice, how many sides, and what is added.
pub(super) fn damage_draw(formula: &Value) -> (i64, i64, i64) {
    let words = text(formula).to_lowercase();
    if formula.is_number() || words.is_empty() || words.parse::<u32>().is_ok() {
        return (0, 0, whole(formula));
    }
    let read = || {
        let (count, rest) = words.split_once('d')?;
        let at = rest.find(['+', '-']).unwrap_or(rest.len());
        let (sides, bonus) = rest.split_at(at);
        Some((
            if count.is_empty() {
                1
            } else {
                count.parse().ok()?
            },
            sides.parse().ok()?,
            if bonus.is_empty() {
                0
            } else {
                bonus.parse().ok()?
            },
        ))
    };
    read().unwrap_or((1, 4, 0))
}

/// The step that throws damage and adds its bonus.
pub(super) fn damage_steps(count: i64, sides: i64) -> [Value; 2] {
    [
        json!({"op": "roll", "as": "damage", "count": {"lit": count.max(1)},
               "sides": sides.max(2), "mode": "sum"}),
        number_step(
            "hurt",
            json!({"calc": "add", "of": [
                {"read": "damage", "reading": "sum"}, {"ref": "value.bonus"},
            ]}),
        ),
    ]
}

fn same(left: &str, right: &str) -> Value {
    json!({"calc": "eq", "of": [
        {"ref": format!("value.{left}")}, {"ref": format!("value.{right}")},
    ]})
}

fn flag_step(name: &str, value: Value) -> Value {
    json!({"op": "set", "name": name, "type": "boolean", "value": value})
}

/// `lands` when a failed defence has already decided it.
fn land_steps(count: i64, sides: i64, bonus: i64, lands: bool) -> Value {
    let mut damage = if count > 0 {
        damage_steps(count, sides).to_vec()
    } else {
        vec![number_step("hurt", json!({"lit": bonus.max(0)}))]
    };
    damage.push(
        json!({"op": "branch", "when": {"ref": "critical"}, "then": [number_step(
            "hurt",
            json!({"calc": "mul", "of": [{"ref": "hurt"}, {"ref": "value.crit_multiplier"}]}),
        )]}),
    );
    let miss = flag_step("success", json!({"lit": false}));
    let (fumble, hurt) = if lands {
        (
            json!({"op": "branch", "when": {"lit": false, "type": "boolean"}, "then": [miss]}),
            json!({"op": "branch", "when": {"lit": true, "type": "boolean"}, "then": damage}),
        )
    } else {
        (
            json!({"op": "branch", "when": {"ref": "fumble"}, "then": [miss]}),
            json!({"op": "branch", "when": {"ref": "success"}, "then": damage,
                   "else": [number_step("hurt", json!({"lit": 0}))]}),
        )
    };
    json!([
        flag_step("fumble", same("natural", "fumble_natural")),
        flag_step("critical", same("natural", "crit_natural")),
        {"op": "compare", "as": "margin", "left": {"ref": "value.total"},
         "right": {"ref": "value.target"}},
        flag_step("cleared", json!({"calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]})),
        flag_step("success", json!({"any": [{"ref": "critical"}, {"ref": "cleared"}]})),
        fumble,
        hurt,
        {"op": "adjust", "resource": "hp", "amount": {
            "calc": "sub", "of": [{"lit": 0}, {"ref": "hurt"}],
        }},
        {"op": "commit"},
    ])
}

impl Table {
    // -- foes swing ---------------------------------------------------------------------------

    /// The foes here swing at the start of a round, one after another.
    pub(super) fn open_blows(&mut self, who: &str) -> Play<Value> {
        let hold = whole(&self.scene(who)["attack_from_round"]);
        let round = whole(&self.data(who)["round_token"]);
        if round < hold || truthy(&self.data(who)["pending_attack"]) {
            return Ok(json!({}));
        }
        if self.campaign["entities"][who]["kind"] == "pc" {
            self.see_foes(who);
        }
        let foes: Vec<String> = self
            .foes_near(who)
            .into_iter()
            .map(|foe| raw_text(&foe["id"]))
            .collect();
        let (mut skips, mut swing) = (Vec::new(), Vec::new());
        for foe in &foes {
            let Some(reason) = self.held_back(foe)? else {
                swing.push(foe.clone());
                continue;
            };
            let skip = json!({
                "attacker": foe, "attacker_name": self.name(foe), "reason": reason,
            });
            let mut told = json!({"actor": who});
            for (key, value) in fields(&skip) {
                told[key] = value;
            }
            self.event("enemy_skip", told);
            skips.push(skip);
        }
        for foe in &foes {
            self.tick_statuses(foe);
        }
        if swing.is_empty() {
            drop_key(self.data_mut(who), "pending_attack_queue");
            return Ok(json!({"enemy_skips": skips}));
        }
        let first = swing.remove(0);
        self.data_mut(who)["pending_attack_queue"] = json!(swing);
        let pending = self.stage_on_pin(who, &first)?;
        Ok(json!({
            "pending_attack": pending, "pending_attack_queue": swing, "enemy_skips": skips,
        }))
    }

    /// The foe's dice, thrown by the pin. Returns the face that counts and all of them.
    fn blow_faces(&mut self, who: &str, foe: &str, boss: bool) -> Play<(i64, Vec<i64>)> {
        let look = self.die_look(boss);
        let mode = match look.keep.as_str() {
            "highest" => "highest",
            _ if look.count > 1 => "highest",
            "lowest" => "lowest",
            _ => "sum",
        };
        let mut book = self.pool_book();
        let steps = &mut rule(&mut book, "stage_blow")["steps"];
        steps[0]["sides"] = json!(look.sides);
        steps[0]["count"] = json!({"lit": look.count});
        steps[0]["mode"] = json!(mode);
        steps[1]["value"] = json!({"read": "blow", "reading": mode});
        self.seat(who, Start::default());
        self.play_rule(who, "stage_blow", &book, Ask::default())?;
        let purpose = format!("{} attacks", self.name(foe));
        self.credit_roll(foe, Some(&purpose));
        let faces = self.last_faces();
        let natural = match mode {
            "highest" => faces.iter().max(),
            "lowest" => faces.iter().min(),
            _ => faces.first(),
        };
        Ok((natural.copied().unwrap_or(0), faces))
    }

    /// The last roll was somebody else's.
    fn credit_roll(&mut self, who: &str, purpose: Option<&str>) {
        if let Some(row) = self.last_roll() {
            row["actor"] = json!(who);
            if let Some(purpose) = purpose {
                row["purpose"] = json!(purpose);
            }
        }
    }

    /// Which row of a table holds this number, read by the pin.
    fn table_row(
        &mut self,
        who: &str,
        spans: &[Option<(i64, i64)>],
        total: i64,
    ) -> Play<Option<usize>> {
        if spans.is_empty() {
            return Ok(None);
        }
        let read = json!({"ref": "resource.attack_row"});
        let mut steps = vec![json!({"op": "adjust", "resource": "attack_row", "amount": {
            "calc": "sub", "of": [{"lit": 0}, read],
        }})];
        for (at, span) in spans.iter().enumerate() {
            let Some((low, high)) = span else { continue };
            steps.push(json!({
                "op": "branch",
                "when": {"all": [
                    {"calc": "gte", "of": [{"ref": "value.table_total"}, {"lit": low}]},
                    {"calc": "lte", "of": [{"ref": "value.table_total"}, {"lit": high}]},
                    {"calc": "eq", "of": [read, {"lit": 0}]},
                ]},
                "then": [{"op": "adjust", "resource": "attack_row", "amount": {"lit": at + 1}}],
            }));
        }
        steps.push(number_step("attack_row", read));
        steps.push(json!({"op": "commit"}));
        let mut book = self.pool_book();
        set_values(&mut book, &[("table_total", total)]);
        let row = rule(&mut book, "read_table");
        row["steps"] = json!(steps);
        row["outputs"] = json!([{"name": "attack_row", "type": "number"}]);
        self.seat(who, Start::with(&[("attack_row", 0)]));
        self.play_rule(who, "read_table", &book, Ask::default())?;
        let chosen = self.balance_of(who, "attack_row").unwrap_or(0);
        Ok((1..=spans.len() as i64)
            .contains(&chosen)
            .then(|| chosen as usize - 1))
    }

    /// Whether a blow would land, as the pin reads it.
    fn blow_previewed(&mut self, who: &str, total: i64, ac: i64, natural: i64) -> Play<bool> {
        let mut book = self.pool_book();
        set_values(
            &mut book,
            &[("total", total), ("natural", natural), ("target", ac)],
        );
        self.seat(who, Start::default());
        let played = self.play_rule(who, "preview_blow", &book, Ask::default())?;
        Ok(truthy(&played["hit"]))
    }

    /// One foe swings, and the blow waits on the table.
    pub(super) fn stage_on_pin(&mut self, who: &str, foe: &str) -> Play<Value> {
        self.pin_pool()?;
        let data = self.data(foe).clone();
        let tier = text(&data["tier"]).to_lowercase();
        let boss = tier == "boss";
        let (natural, faces) = self.blow_faces(who, foe, boss)?;
        let total: i64 = faces.iter().sum();
        let mut damage = data["damage"].clone();
        let (mut called, mut line, mut extra) = (String::new(), String::new(), json!({}));
        if boss {
            let table: Vec<&Value> = rows(&data["attack_table"])
                .iter()
                .filter(|row| row.is_object())
                .collect();
            let bands: Vec<_> = table.iter().map(|row| span(&row["band"])).collect();
            if let Some(at) = self.table_row(who, &bands, total)? {
                let row = table[at];
                if !row["damage"].is_null() {
                    damage = row["damage"].clone();
                }
                (called, line) = (text(&row["name"]), text(&row["line"]));
                if !row["sanity"].is_null() {
                    extra["sanity"] = json!(whole(&row["sanity"]));
                }
            }
        }
        let (mut attack_id, mut pick) = (Value::Null, Value::Null);
        if let Some((attack, how)) = self.attack_on_pin(who, foe, &data)? {
            let id = raw_text(&attack["id"]);
            if truthy(&attack["damage"]) {
                damage = attack["damage"].clone();
            }
            called = text(&json!(either(raw_text(&attack["name"]), id.as_str())));
            line = text(&attack["line"]);
            if !attack["sanity"].is_null() {
                extra["sanity"] = json!(whole(&attack["sanity"]));
            }
            (attack_id, pick) = (said(id), how);
        }
        let to_hit = whole(&data["to_hit"]);
        let ac = super::rolls::whole_or(&self.data(who)["ac"], 10);
        let swung = natural + to_hit;
        let lands = self.blow_previewed(who, swung, ac, swung)?;
        let pending = json!({
            "id": new_id("atk"), "attacker": foe, "attacker_name": self.name(foe), "target": who,
            "d20": natural, "dice": faces, "tier": said(tier), "die": die_word(boss),
            "die_label": self.die_look(boss).label, "to_hit": to_hit, "total": swung,
            "table_total": if boss { json!(total) } else { Value::Null },
            "ac": ac, "defence": 0, "effective_ac": ac, "would_hit": lands, "used": [],
            "damage": damage, "attack_id": attack_id, "attack_name": said(called),
            "attack_line": said(line),
            "attack_extra": if truthy(&extra) { extra } else { Value::Null },
            "attack_choice": pick, "reactions": rows(&self.data(who)["reactions"]),
        });
        self.keep_blow(who, foe, &pending);
        Ok(pending)
    }

    fn attack_on_pin(
        &mut self,
        who: &str,
        foe: &str,
        data: &Value,
    ) -> Play<Option<(Value, Value)>> {
        let attacks = rows(&data["attacks"]);
        let rule_of = &data["attack_choice"];
        let Some(sides) = choice_sides(&rule_of["die"]).filter(|_| !attacks.is_empty()) else {
            return Ok(match attacks {
                [only] if only.is_object() => Some((only.clone(), Value::Null)),
                _ => None,
            });
        };
        let mut book = self.pool_book();
        rule(&mut book, "choose_attack")["steps"][0]["sides"] = json!(sides);
        self.seat(who, Start::default());
        self.play_rule(who, "choose_attack", &book, Ask::default())?;
        let purpose = format!("{} chooses an attack", self.name(foe));
        self.credit_roll(foe, Some(&purpose));
        let face = self.last_faces().first().copied().unwrap_or(0);
        let named = |row: &Value| {
            let id = raw_text(&row["attack"]);
            attacks
                .iter()
                .find(|attack| attack.is_object() && raw_text(&attack["id"]) == id)
        };
        // A row whose attack is missing cannot be picked, and keeps its place.
        let table = rows(&rule_of["table"]);
        let spans: Vec<_> = table
            .iter()
            .map(|row| named(row).and_then(|_| span(&row["range"])))
            .collect();
        let Some(at) = self.table_row(who, &spans, face)? else {
            return Ok(None);
        };
        let Some(attack) = named(&table[at]).cloned() else {
            return Ok(None);
        };
        let id = raw_text(&attack["id"]);
        let name = either(raw_text(&attack["name"]), id.as_str());
        let (low, high) = spans[at].unwrap_or((face, face));
        let mut roll_id = Value::Null;
        if let Some(row) = self.last_roll() {
            row["outcome"] = json!(name);
            roll_id = row["id"].clone();
        }
        let how = json!({
            "die": format!("d{sides}"), "sides": sides, "face": face, "dice": [face], "row": at,
            "range": [low, high], "attack_id": id, "attack_name": name,
            "damage": attack["damage"], "roll_id": roll_id,
        });
        Ok(Some((attack, how)))
    }

    // -- turning one aside --------------------------------------------------------------------------

    fn label(&self, key: &str, usual: &str) -> String {
        either(text(&self.profile["rules"]["labels"][key]), usual)
    }

    fn reaction_failed(&self, name: &str) -> String {
        let name = either(name.trim().to_lowercase(), "react");
        self.label(
            "reaction_failed",
            "You failed to {action} — the blow lands.",
        )
        .replace("{action}", &name)
    }

    /// How many defences a round allows, where the rules set a number.
    pub(super) fn reaction_limit(&self) -> Option<i64> {
        match &self.profile["rules"]["reactions_per_round"] {
            Value::Null | Value::Bool(_) => None,
            limit => Some(whole(limit).max(1)),
        }
    }

    /// Whether a defence may be tried now, and why not.
    pub(super) fn reaction_state(&self, who: &str) -> Value {
        let data = self.data(who);
        let limit = self.reaction_limit();
        let used = whole(&data["reactions_used"]);
        let pending = &data["pending_attack"];
        let last = &data["reaction_last"];
        let spent = limit.is_some_and(|limit| used >= limit);
        let (code, reason) = if !truthy(pending) {
            let reason = if who == "pc" {
                "You have no incoming attack.".into()
            } else {
                format!("{} has no incoming attack.", quoted(who))
            };
            (Some("none_incoming"), Some(reason))
        } else if truthy(&pending["hit_lands"]) {
            let line = self.reaction_failed(&raw_text(&last["name"]));
            (
                Some("failed"),
                Some(either(raw_text(&pending["hit_text"]), line)),
            )
        } else if spent {
            let line = self.label("reaction_spent", "You have already reacted this round.");
            (Some("spent"), Some(line))
        } else {
            (None, None)
        };
        let options: Vec<Value> = rows(&pending["reactions"])
            .iter()
            .filter(|_| code.is_none())
            .filter(|row| {
                let id = raw_text(&row["id"]);
                !id.is_empty() && !has(&ids(&pending["used"]), &id)
            })
            .map(|row| {
                let cost = cost_of(&row["cost"]);
                json!({
                    "id": row["id"], "name": either(raw_text(&row["name"]), raw_text(&row["id"])),
                    "affordable": short_of(&data["pool"], &cost).is_empty(),
                })
            })
            .collect();
        json!({
            "allowed": code.is_none(), "reason": reason, "code": code, "used": used,
            "limit": limit, "remaining": limit.map(|limit| (limit - used).max(0)),
            "spent": spent, "last": if last.is_object() { last.clone() } else { Value::Null },
            "options": options,
        })
    }

    /// Spend dice to turn the waiting blow. The foe's die is not thrown again.
    pub(super) fn react_on_pin(
        &mut self,
        actor: &str,
        who: &str,
        wanted: &str,
        command: &Value,
    ) -> Play<Value> {
        let mut pending = self.data(who)["pending_attack"].clone();
        let state = self.reaction_state(who);
        if matches!(state["code"].as_str(), Some("spent" | "failed")) {
            let reason = raw_text(&state["reason"]);
            return Err(Refusal {
                told: reason.clone(),
                reason,
                missing: false,
            });
        }
        let reaction = rows(&pending["reactions"])
            .iter()
            .find(|row| raw_text(&row["id"]) == wanted)
            .cloned();
        let Some(reaction) = reaction else {
            return refuse(format!("no reaction {}", quoted(wanted)));
        };
        let mut used = ids(&pending["used"]);
        if has(&used, wanted) {
            return refuse(format!(
                "reaction {} already used this attack",
                quoted(wanted)
            ));
        }
        let cost = cost_of(&reaction["cost"]);
        let pool = json!(fields(&self.data(who)["pool"]));
        let short = short_of(&pool, &cost);
        if !short.is_empty() {
            return Self::cannot_afford(actor, "reaction", wanted, &short);
        }
        self.pin_pool()?;
        let mut check = json!(fields(&reaction["check"]));
        let mut ability = text(&check["ability"]);
        if ability.is_empty() {
            ability = match cost.as_slice() {
                [] => String::new(),
                [(only, _)] => only.clone(),
                _ => return refuse("this reaction has no authored check ability"),
            };
        }
        check["ability"] = json!(ability);
        let face = whole(&pending["d20"]);
        let to_hit = whole(&pending["to_hit"]);
        if check["dc"].is_null() {
            check["dc"] = json!(super::rolls::whole_or(&pending["total"], face + to_hit));
        }
        let defence = whole(&reaction["defence"]);
        let excess = if ability.is_empty() { defence } else { 0 };
        let foe = raw_text(&pending["attacker"]);
        let foe = self.by_id(&foe).is_some().then_some(foe);
        let gate = self.gate(who, foe.as_deref(), &check, &cost, excess, None);
        let (skill, dc) = (gate.proficiency + gate.excess, gate.difficulty());
        let mut book = self.pool_book();
        set_values(&mut book, &[("target", dc)]);
        self.throw_omen(&mut book, who, "react");
        need_balances(&mut book, cost.iter().map(|(name, _)| name));
        charge(rule(&mut book, "react"), &cost);
        let mut values = balances_in(&pool, &cost);
        values.push(("proficiency".into(), skill));
        self.seat(
            who,
            Start {
                values,
                ..Start::default()
            },
        );
        let played = self.play_rule(who, "react", &book, Ask::with(command))?;
        self.copy_to_sheet(who, Some(&pool));
        used.push(wanted.into());
        pending["used"] = json!(used);
        let tries = whole(&self.data(who)["reactions_used"]) + 1;
        self.data_mut(who)["reactions_used"] = json!(tries);
        let name = either(raw_text(&reaction["name"]), wanted);
        let (natural, total) = self.read_check(&played)?;
        let success = truthy(&played["hit"]);
        if success {
            let raised = whole(&pending["defence"]) + defence;
            let ac = pending.get("ac").map_or(10, whole) + raised;
            pending["defence"] = json!(raised);
            pending["effective_ac"] = json!(ac);
            pending["would_hit"] = json!(self.blow_previewed(who, face + to_hit, ac, face)?);
        }
        let slipped = success && !truthy(&pending["would_hit"]);
        let line = if slipped {
            format!("{name} holds. You slip the blow.")
        } else if success {
            let ac = whole(&pending["effective_ac"]);
            format!("{name} holds. Armour {ac}, and the blow still lands.")
        } else {
            let line = self.reaction_failed(&name);
            pending["hit_lands"] = json!(true);
            pending["would_hit"] = json!(true);
            pending["hit_text"] = json!(line);
            line
        };
        self.data_mut(who)["reaction_last"] = json!({
            "reaction": wanted, "name": name, "success": success, "attack": pending["id"],
            "text": line,
        });
        let look = &self.profile["rules"]["die_kinds"]["player"]["label"];
        let counter = json!({
            "reaction": wanted, "name": name, "d20": natural, "dice": [natural],
            "proficiency": skill, "excess": gate.excess, "omen": self.omen_read(who, &played),
            "ability": said(ability), "total": total, "dc": dc, "success": success,
            "applied": success, "defence": if success { defence } else { 0 },
            "slipped": slipped, "die": "player",
            "die_label": either(raw_text(look), "Action Die"), "cost": cost_shown(&cost),
            "note": line, "text": line, "blow_lands": !success,
        });
        pending["last_counter"] = counter.clone();
        self.data_mut(who)["pending_attack"] = pending.clone();
        self.event(
            "reaction",
            json!({
                "actor": who, "reaction": wanted, "cost": cost_shown(&cost), "success": success,
                "d20": natural, "total": total, "dc": dc, "defence": pending["defence"],
                "effective_ac": pending["effective_ac"], "would_hit": pending["would_hit"],
            }),
        );
        let mut out = json!({
            "kind": "react", "reaction": wanted, "counter": counter, "pending_attack": pending,
        });
        self.results.push(out.clone());
        self.settle();
        if !success && truthy(&self.profile["rules"]["failed_counter_resolves"]) {
            out["resolution"] = self.land_on_pin(who, &Value::Null)?;
            out["resolution"]["ok"] = json!(true);
            out["resolved"] = json!(true);
            out["pending_attack"] = Value::Null;
            out["auto_resolved"] = json!(true);
        }
        Ok(out)
    }

    /// Take the waiting blow. Its damage is thrown only now.
    pub(super) fn land_on_pin(&mut self, who: &str, command: &Value) -> Play<Value> {
        let pending = self.data(who)["pending_attack"].clone();
        self.pin_pool()?;
        let natural = whole(&pending["d20"]);
        let total = natural + whole(&pending["to_hit"]);
        let ac = pending
            .get("effective_ac")
            .or_else(|| pending.get("ac"))
            .map_or(10, whole);
        let lands = truthy(&pending["hit_lands"]);
        let (count, sides, bonus) = damage_draw(&pending["damage"]);
        let mut book = self.pool_book();
        set_values(
            &mut book,
            &[
                ("total", if lands { total.max(ac) } else { total }),
                ("bonus", bonus),
                ("natural", natural),
                ("target", ac),
            ],
        );
        rule(&mut book, "land_blow")["steps"] = land_steps(count, sides, bonus, lands);
        self.seat(who, Start::default());
        let played = self.play_rule(who, "land_blow", &book, Ask::with(command))?;
        let hit = lands || truthy(&played["hit"]);
        let (mut damage, mut dice) = (0, Vec::new());
        if hit {
            if count > 0 {
                let faces = self.last_faces();
                dice = faces[faces.len().saturating_sub(count as usize)..].to_vec();
                if !dice.is_empty() {
                    let foe = either(raw_text(&pending["attacker"]), who);
                    self.credit_roll(&foe, None);
                }
            }
            damage = whole(output(&played, "hurt"));
            let hp = whole(&self.data(who)["hp"]);
            let after = self.balance_of(who, "hp").unwrap_or(hp);
            let called = raw_text(&pending["attack_name"]);
            let attacker = raw_text(&pending["attacker_name"]);
            let source = json!(either(called.clone(), format!("{attacker}'s attack")));
            self.hp_written(who, who, after, &source)?;
            let shock = whole(&pending["attack_extra"]["sanity"]);
            if shock != 0 {
                self.change_sanity(who, shock, &either(called, "boss attack"))?;
            }
        }
        let mut result = pending;
        result["hit"] = json!(hit);
        result["damage"] = json!(damage);
        result["damage_dice"] = json!(dice);
        result["resolved"] = json!(true);
        self.blow_taken(who, result)
    }
}
