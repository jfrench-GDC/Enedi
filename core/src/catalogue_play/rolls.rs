//! Checks: what is rolled, what it costs, and what each family writes down
//! afterwards. The pinned program reads the dice.

use serde_json::{json, Map, Value};

use super::table::{missing, new_id, now, refuse, Play, Table};
use super::value::*;

/// Programs every table shares, with the numbers they use when a book sets none.
const SHEET_ATTACK: &str = include_str!("../../../engine/dmcore/checks/sheet_attack.json");
const STANDING_BLOW: &str = include_str!("../../../engine/dmcore/checks/standing_blow.json");
const STORYTELLER_POOL: &str = include_str!("../../../engine/dmcore/checks/storyteller_pool.json");

#[derive(Clone, Copy)]
pub(crate) enum Shared {
    SheetAttack,
    StandingBlow,
    Pool,
}

const RATED_IN: &[&str] = &[
    "investigative",
    "general",
    "skills",
    "abilities",
    "attributes",
    "actions",
    "pools",
    "ranks",
];

pub(crate) fn whole_or(value: &Value, unset: i64) -> i64 {
    if truthy(value) {
        whole(value)
    } else {
        unset
    }
}

/// Text or null, the way an optional word is passed on.
pub(crate) fn word_or(value: &Value, unset: &str) -> String {
    either(raw_text(value), unset)
}

impl Table {
    /// The checks this campaign was started with. A save from before they were
    /// pinned has none.
    pub fn check_spec(&self) -> &Value {
        let runtime = &self.campaign["runtime"];
        if runtime["kind"] == "checks" {
            &runtime["spec"]
        } else {
            &runtime["check"]["spec"]
        }
    }

    pub fn family(&self) -> String {
        raw_text(&self.check_spec()["family"])
    }

    // -- the roll log ---------------------------------------------------------------

    pub fn log_roll(&mut self, row: Value) -> usize {
        let mut row = row;
        row["campaign_id"] = self.campaign["id"].clone();
        row["ts"] = json!(now());
        self.push("roll_log", row);
        rows(&self.campaign["roll_log"]).len() - 1
    }

    /// What a logged roll came to. It is written once the roll has been read.
    pub fn log_outcome(&mut self, at: usize, outcome: &str) {
        self.campaign["roll_log"][at]["outcome"] = json!(outcome);
    }

    /// Roll a formula, and keep it in the log.
    pub fn roll(&mut self, formula: &str, who: &str, purpose: &str) -> Play<Rolled> {
        let thrown = match self.dice.throw(formula) {
            Ok(thrown) => thrown,
            Err(reason) => return refuse(reason),
        };
        let purpose = either(purpose.into(), "roll");
        let id = new_id("r");
        let at = self.log_roll(json!({
            "id": id, "actor": who, "formula": formula, "total": thrown.total(),
            "dice": thrown.dice, "modifier": thrown.modifier, "purpose": purpose,
            "outcome": null,
        }));
        self.results.push(json!({
            "kind": "roll", "formula": formula, "result": thrown.shown(), "actor": who,
            "purpose": purpose,
        }));
        self.settle();
        Ok(Rolled {
            id,
            at,
            total: thrown.total(),
            dice: thrown.dice,
        })
    }

    /// Dice thrown for their own sake.
    pub fn free_roll(&mut self, spec: &Value) -> Play<Value> {
        let formula = word_or(&spec["formula"], "1d20");
        let rolled = self.roll(
            &formula,
            &word_or(&spec["actor"], "gm"),
            &raw_text(&spec["purpose"]),
        )?;
        Ok(json!({"kind": "roll", "formula": formula, "total": rolled.total, "dice": rolled.dice}))
    }

    // -- programs -----------------------------------------------------------------------

    /// Run one program for `who`, drawing the dice it asks for.
    pub fn run_program(
        &mut self,
        spec: &Value,
        who: &str,
        inputs: Value,
        against: Option<&str>,
    ) -> Result<Value, String> {
        let mut request = json!({
            "program": spec["program"], "rules": spec["rules"], "sheet": self.data(who),
            "name": self.campaign["entities"][who]["name"], "inputs": inputs,
        });
        if let Some(other) = against {
            request["opposition"] = self.data(other).clone();
            request["opposition_name"] = self.campaign["entities"][other]["name"].clone();
        }
        let mut faces: Vec<i64> = Vec::new();
        for _ in 0..101 {
            let answer = crate::checks::evaluate(&request.to_string())?;
            let answer: Value = serde_json::from_str(&answer).map_err(|err| err.to_string())?;
            if answer["status"] != "waiting_roll" {
                return Ok(answer);
            }
            faces.extend(self.dice.draw(&answer["draws"]));
            request["faces"] = json!(faces);
        }
        Err("Check exceeded its draw budget".into())
    }

    /// Run a decision every table shares, with this table's own numbers.
    pub fn shared_program(
        &mut self,
        which: Shared,
        who: &str,
        inputs: Value,
        against: Option<&str>,
    ) -> Play<Value> {
        let text = match which {
            Shared::SheetAttack => SHEET_ATTACK,
            Shared::StandingBlow => STANDING_BLOW,
            Shared::Pool => STORYTELLER_POOL,
        };
        let action: Value = serde_json::from_str(text).unwrap_or(Value::Null);
        let rules: Map<String, Value> = fields(&action["defaults"])
            .into_iter()
            .map(|(name, unset)| {
                let own = self.profile["rules"].get(&name).cloned();
                (name, own.unwrap_or(unset))
            })
            .collect();
        let spec = json!({"program": action["program"], "rules": rules});
        self.run_program(&spec, who, inputs, against)
            .or_else(|reason| refuse(self.named_refusal(&reason, who)))
    }

    /// Whether a die already on the table hits this armour.
    pub fn blow_lands(&mut self, who: &str, natural: i64, to_hit: i64, ac: i64) -> Play<bool> {
        self.shared_program(
            Shared::StandingBlow,
            who,
            json!({"natural": natural, "to_hit": to_hit, "ac": ac}),
            None,
        )
        .map(|report| report["success"] == json!(true))
    }

    /// A program's own refusal with the actor's name in it, and no step name.
    fn named_refusal(&self, reason: &str, who: &str) -> String {
        let name = raw_text(&self.campaign["entities"][who]["name"]);
        match reason.split_once(": Actor ") {
            Some((step, rest))
                if !step.is_empty() && step.chars().all(|ch| ch.is_alphanumeric() || ch == '_') =>
            {
                format!("{name} {rest}")
            }
            _ => reason.into(),
        }
    }

    pub fn pins_action(&self, name: &str) -> bool {
        self.check_spec()["actions"][name]["program"].is_object()
    }

    /// Run an action the campaign pinned, such as its blow.
    pub fn pinned_action(
        &mut self,
        name: &str,
        who: &str,
        inputs: Value,
        against: Option<&str>,
    ) -> Play<Value> {
        if !self.pins_action(name) {
            return refuse("this pin does not run that action");
        }
        let spec = self.check_spec()["actions"][name].clone();
        self.run_program(&spec, who, inputs, against)
            .or_else(refuse)
    }

    // -- a check ------------------------------------------------------------------------

    /// A check a player asked for. It spends what the book charges for it.
    pub fn check(&mut self, spec: &Value) -> Play<Value> {
        self.may_check(spec, None)?;
        self.pay_for_check(spec)?;
        self.system_check(spec, None)
    }

    /// A check on its own, as the GM's desk asks for one.
    pub fn system_check(&mut self, spec: &Value, against: Option<&str>) -> Play<Value> {
        if !self.check_spec().is_object() {
            return missing("a save from before checks were pinned");
        }
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        self.holds_aspect(&who, spec)?;
        let versus = match against {
            Some(other) => Some(other.to_string()),
            None if truthy(&spec["versus"]) => Some(self.resolve(&raw_text(&spec["versus"]))?),
            None => None,
        };
        if versus.as_deref() == Some(who.as_str()) {
            return refuse("choose another actor");
        }
        let mut inputs = self.check_inputs(&who, spec)?;
        inputs["versus"] = json!(versus);
        let pinned = self.check_spec().clone();
        let report = self
            .run_program(&pinned, &who, inputs, versus.as_deref())
            .or_else(|reason| refuse(self.named_refusal(&reason, &who)))?;
        let mut out = match pinned["receipt"].as_str() {
            Some("percentile") => self.record_percentile(&who, spec, &report),
            Some("check") => self.record_ability(spec, &report),
            _ => {
                let report = self.after_check(&who, spec, report)?;
                self.record_check(&who, spec, &pinned, &report)
            }
        };
        out["ability"] = spec["ability"].clone();
        let recorded = self
            .results
            .last()
            .map_or(Value::Null, |row| row["result"].clone());
        for key in [
            "opposed",
            "winner",
            "degree",
            "opposition",
            "opposition_roll",
            "opposition_value",
        ] {
            if let Some(value) = recorded.get(key) {
                out[key] = value.clone();
            }
        }
        Ok(json!({"kind": "check", "result": out}))
    }

    fn holds_aspect(&self, who: &str, spec: &Value) -> Play<()> {
        let named = text(&spec["aspect"]);
        if named.is_empty() || has(&ids(&self.data(who)["aspects"]), &named) {
            return Ok(());
        }
        refuse("that aspect is not on this sheet")
    }

    /// Refuse an unfair check before anything is spent on it.
    fn may_check(&self, spec: &Value, versus: Option<&Value>) -> Play<()> {
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        self.holds_aspect(&who, spec)?;
        if let Some(versus) = versus.filter(|versus| truthy(versus)) {
            if self.resolve(&raw_text(versus))? == who {
                return refuse("choose another actor");
            }
        }
        Ok(())
    }

    fn pay_for_check(&mut self, spec: &Value) -> Play<()> {
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        let invokes = whole(&spec["invokes"]);
        let purpose = raw_text(&spec["purpose"]).to_lowercase();
        let words = |list: &Value| -> Vec<String> {
            ids(list).iter().map(|word| word.to_lowercase()).collect()
        };
        for cost in rows(&self.check_spec()["costs"].clone()) {
            let (field, mut amount) = (raw_text(&cost["field"]), whole(&cost["amount"]));
            if field.is_empty() || amount <= 0 {
                continue;
            }
            if truthy(&cost["if_invokes"]) && invokes > 0 {
                amount *= invokes;
            } else if !has(&words(&cost["if_purpose"]), &purpose)
                && !words(&cost["if_purpose_prefix"])
                    .iter()
                    .any(|start| purpose.starts_with(start))
            {
                continue;
            }
            let have = whole(&self.data(&who)[field.as_str()]);
            if have < amount {
                let label = field.replace('_', " ");
                return refuse(format!("need {amount} {label} (have {have})"));
            }
            self.data_mut(&who)[field.as_str()] = json!(have - amount);
        }
        Ok(())
    }

    /// Compare how well two characters did. The sheets stay as they are.
    pub fn opposed(&mut self, spec: &Value) -> Play<Value> {
        self.may_check(spec, Some(&spec["target"]))?;
        self.pay_for_check(spec)?;
        let mut out = self.opposed_check(spec)?;
        let recorded = self
            .results
            .last()
            .map_or(Value::Null, |row| row["result"].clone());
        for key in ["success", "level"] {
            if let Some(value) = recorded.get(key) {
                out["result"][key] = value.clone();
            }
        }
        out["kind"] = json!("opposed");
        Ok(out)
    }

    fn opposed_check(&mut self, spec: &Value) -> Play<Value> {
        if text(&spec["target"]).is_empty() {
            return refuse("no target");
        }
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        let other = self.resolve(&raw_text(&spec["target"]))?;
        if who == other {
            return refuse("choose another actor");
        }
        if !self.check_spec().is_object() {
            return missing("a save from before checks were pinned");
        }
        if !truthy(&self.check_spec()["opposed"]) {
            return refuse("this pin does not compare opposed degrees");
        }
        let plain = json!({
            "actor": who, "ability": spec["ability"], "bonus": spec["bonus"],
            "penalty": spec["penalty"], "purpose": spec["purpose"],
        });
        self.system_check(&plain, Some(&other))
    }

    /// A dodge or a blow back, against the attack it answers.
    pub fn defence(&mut self, spec: &Value) -> Play<Value> {
        if !self.pins_action("defence") {
            return if self.check_spec().is_object() {
                refuse("this save does not compare a dodge or fight-back")
            } else {
                missing("a save from before checks were pinned")
            };
        }
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        let mode = word_or(&spec["mode"], "dodge");
        let checked = self.pinned_action(
            "defence",
            &who,
            json!({"mode": mode, "ability": spec["ability"]}),
            None,
        )?;
        let mode = either(raw_text(&checked["detail"]["mode"]), mode);
        self.opposed_check(spec)?;
        let mut payload = self
            .results
            .last()
            .map_or(json!({}), |row| row["result"].clone());
        let won = match payload["winner"].as_str() {
            Some("a") => "attacker",
            Some("b") => "defender",
            _ => "tie",
        };
        payload["defence"] = json!(won);
        payload["mode"] = json!(mode);
        payload["success"] = json!(won == "defender");
        self.results
            .push(json!({"kind": "defence", "ability": spec["ability"], "result": payload}));
        self.settle();
        Ok(json!({"kind": "defence", "result": payload}))
    }

    // -- before the dice ---------------------------------------------------------------------

    fn check_inputs(&self, who: &str, spec: &Value) -> Play<Value> {
        let name = raw_text(&self.campaign["entities"][who]["name"]);
        let data = self.data(who);
        let kind = text(&spec["difficulty"]).to_lowercase();
        let mut inputs = json!({
            "standalone": true, "opacity": self.debate_state()["opacity"],
            "ability": spec["ability"], "difficulty": spec["difficulty"], "dc": spec["dc"],
            "bonus": whole(&spec["bonus"]), "penalty": whole(&spec["penalty"]),
            "spend": whole(&spec["spend"]), "invokes": whole(&spec["invokes"]),
            "pool": spec["pool"], "position": word_or(&spec["position"], "risky"),
            "effect": word_or(&spec["effect"], "standard"), "focus": truthy(&spec["focus"]),
            "purpose": spec["purpose"], "footing_changed": truthy(&spec["footing_changed"]),
            "target_rank": spec["target_rank"],
            "harm_level": 0, "hunger": 0, "power": 0, "kept": 0,
        });
        match self.family().as_str() {
            "fitd" => {
                let level = harm_level(&data["harm"]);
                inputs["harm_level"] = json!(level);
                self.may_push(who, &name, &kind, level, &text(&spec["purpose"]))?;
                if matches!(kind.as_str(), "harm" | "clock" | "trauma") {
                    inputs["difficulty"] = json!(kind);
                }
            }
            "gumshoe" => {
                let paid = whole(&spec["spend"]).max(0);
                let ability = raw_text(&spec["ability"]);
                if paid > 0
                    && !matches!(kind.as_str(), "contest" | "damage")
                    && self.rated(who, &ability).map_or(0, |found| found.2) < paid
                {
                    return refuse(format!("{name} cannot spend {paid} from {ability}"));
                }
            }
            "amber" => {
                inputs["power"] = json!(power_flag(data));
                if kind == "power" && inputs["power"] == json!(0) {
                    return refuse(format!("{name} has no declared power"));
                }
                if !blank(&data["stuff"]) {
                    inputs["stuff"] = json!(whole(&data["stuff"]));
                }
                if kind == "auction" {
                    let bid = ["dc", "pool", "target_rank"]
                        .iter()
                        .find(|key| !spec[**key].is_null())
                        .map_or(0, |key| whole(&spec[*key]));
                    if bid < 1 {
                        return refuse("an auction bid must be at least 1");
                    }
                    for key in ["dc", "target_rank", "pool"] {
                        inputs[key] = json!(bid);
                    }
                }
            }
            "storyteller" => {
                let own = [&data["hunger"], &data["Hunger"]]
                    .into_iter()
                    .find(|value| !blank(value))
                    .or_else(|| data["pools"].get("hunger"))
                    .unwrap_or(&self.check_spec()["rules"]["hunger"]);
                inputs["hunger"] = json!(whole(own).max(0));
            }
            "pool" if kind == "push" => {
                if whole(&data["rolled"]) < 1 {
                    return refuse(format!("{name} has no roll to push"));
                }
                if whole(&data["pushed"]) > 0 {
                    return refuse(format!("{name} has already pushed this roll"));
                }
                inputs["kept"] = json!(whole(&data["kept"]).max(0));
                let size = whole(&data["pool_size"]).max(0);
                if spec["pool"].is_null() && size > 0 {
                    inputs["pool"] = json!(size);
                }
                inputs["difficulty"] = json!("push");
            }
            _ => {}
        }
        Ok(inputs)
    }

    /// Stress, trauma and harm can stop a character before they roll.
    fn may_push(&self, who: &str, name: &str, kind: &str, harm: i64, purpose: &str) -> Play<()> {
        let track = Stress::of(self.data(who));
        let resists = matches!(kind, "resist" | "resistance" | "trauma");
        if (resists || matches!(kind, "push" | "assist")) && track.trauma >= track.max_trauma {
            return refuse(format!("{name} cannot take more trauma"));
        }
        if matches!(kind, "push" | "assist") {
            let cost = if kind == "push" { 2 } else { 1 };
            if track.stress + cost > track.max_stress && track.trauma + 1 > track.max_trauma {
                return refuse(format!("{name} cannot take more trauma"));
            }
        }
        if kind == "trauma" && track.stress < track.max_stress {
            return refuse(format!("{name} has not filled the stress track"));
        }
        let acts = !resists && !matches!(kind, "fortune" | "assist" | "harm" | "clock");
        if (acts || kind == "assist") && harm >= 4 {
            return refuse(format!("{name} is fatally harmed and cannot act"));
        }
        if acts && harm >= 3 && purpose.to_lowercase() != "help" {
            return refuse(format!("{name} needs help to act"));
        }
        Ok(())
    }

    // -- after the dice ------------------------------------------------------------------------

    fn after_check(&mut self, who: &str, spec: &Value, mut report: Value) -> Play<Value> {
        let kind = text(&spec["difficulty"]).to_lowercase();
        let kind = kind.as_str();
        let won = report["success"] == json!(true);
        match self.family().as_str() {
            "fitd" => self.stress_and_clock(who, spec, kind, &report),
            "gumshoe" => {
                let paid = whole(&spec["spend"]).max(0);
                if paid == 0 || matches!(kind, "contest" | "damage") {
                    return Ok(report);
                }
                let ability = raw_text(&spec["ability"]);
                let Some((section, label, have)) = self.rated(who, &ability) else {
                    return Ok(report);
                };
                if have < paid {
                    let name = raw_text(&self.campaign["entities"][who]["name"]);
                    return refuse(format!("{name} cannot spend {paid} from {ability}"));
                }
                self.data_mut(who)[section][label.as_str()] = json!(have - paid);
                if won && matches!(kind, "clue" | "investigate" | "look") {
                    self.grant_fact(who, "blotter-extra");
                }
            }
            "amber" => match kind {
                "power" if won => self.grant_fact(who, "declared-working"),
                "auction" if won => {
                    let attribute = word_or(&report["detail"]["attribute"], "Warfare");
                    let rank = whole(&report["detail"]["rank"]);
                    object_at(self.data_mut(who), "ranks")[attribute.as_str()] = json!(rank);
                    self.grant_fact(who, "auction-rank");
                }
                "stuff" => {
                    let left = self.data(who)["stuff"].clone();
                    if !blank(&left) {
                        self.data_mut(who)["stuff"] = json!(whole(&left));
                    }
                    self.grant_fact(who, "stuff-lean");
                }
                _ => {}
            },
            "pool" => self.keep_hits(who, kind, &mut report),
            _ => {}
        }
        Ok(report)
    }

    fn stress_and_clock(&mut self, who: &str, spec: &Value, kind: &str, report: &Value) {
        let detail = &report["detail"];
        let dc = &spec["dc"];
        let effect = word_or(&spec["effect"], "standard");
        match kind {
            "push" => self.write_stress(who, 2),
            "assist" => self.write_stress(who, 1),
            "resist" | "resistance" if truthy(&detail["critical"]) => {
                self.write_stress(who, -whole_or(&detail["clear"], 1));
            }
            "resist" | "resistance" => self.write_stress(who, whole(&detail["stress"])),
            "harm" => {
                let level = if blank(dc) { 1 } else { whole(dc).max(1) };
                let mut harm = match &self.data(who)["harm"] {
                    value if blank(value) => Vec::new(),
                    Value::Array(rows) => rows.clone(),
                    Value::Object(map) => map.values().cloned().collect(),
                    one => vec![one.clone()],
                };
                harm.push(harm_line(level));
                self.data_mut(who)["harm"] = json!(harm);
            }
            "trauma" => {
                let filled = Stress::of(self.data(who)).max_stress.max(0);
                self.write_stress(who, filled);
            }
            "clock" => {
                let ticks = if blank(dc) {
                    clock_ticks(&effect, false)
                } else {
                    whole(dc)
                };
                self.fill_clock(ticks);
                return;
            }
            _ => {}
        }
        let acted = !matches!(
            kind,
            "resist" | "resistance" | "fortune" | "assist" | "harm" | "trauma"
        );
        if acted && report["success"] == json!(true) {
            let ticks = whole_or(
                &detail["clock_ticks"],
                clock_ticks(&effect, report["level"] == "critical"),
            );
            self.fill_clock(ticks);
        }
    }

    fn write_stress(&mut self, who: &str, amount: i64) {
        let track = Stress::of(self.data(who));
        let (mut stress, mut trauma) = (track.stress.max(0), track.trauma.max(0));
        let mut taken_out = false;
        stress = (stress + amount).max(0);
        while amount >= 0 && stress >= track.max_stress.max(1) {
            stress = 0;
            trauma += 1;
            taken_out = true;
        }
        let data = self.data_mut(who);
        data["stress"] = json!(stress);
        data["trauma"] = json!(trauma);
        if taken_out {
            add_word(data, "conditions", "taken out");
        }
    }

    /// The place's own progress clock, or the campaign's when there is no place.
    fn fill_clock(&mut self, ticks: i64) {
        let here = self.here();
        let clock = if self.by_id(&here).is_some() {
            &mut self.data_mut(&here)["progress_clock"]
        } else {
            &mut object_at(&mut self.campaign, "procedure_state")["progress_clock"]
        };
        let size = whole_or(&clock["size"], 6).max(1);
        let filled = (whole(&clock["filled"]) + ticks.max(0)).min(size);
        *clock = json!({"filled": filled, "size": size, "full": filled >= size});
    }

    fn keep_hits(&mut self, who: &str, kind: &str, report: &mut Value) {
        let data = self.data_mut(who);
        let faces = rows(&report["detail"]["dice"]).to_vec();
        if kind != "push" {
            data["kept"] = json!(whole(&report["total"]));
            data["rolled"] = json!(1);
            data["pushed"] = json!(0);
            data["pool_size"] = json!(whole_or(&json!(faces.len()), whole(&data["pool_size"])));
            return;
        }
        let kept = whole(&data["kept"]).max(0);
        let sixes = faces.iter().filter(|face| whole(face) >= 6).count() as i64;
        let hits = whole_or(&report["detail"]["kept"], kept + sixes);
        data["kept"] = json!(hits);
        data["pushed"] = json!(1);
        data["attribute_damage"] = json!(whole(&data["attribute_damage"]) + 1);
        let need = whole_or(&report["detail"]["need"], 1).max(1);
        report["detail"]["kept"] = json!(hits);
        report["detail"]["retained"] = json!(kept);
        report["total"] = json!(hits);
        report["success"] = json!(hits >= need);
        report["level"] = json!(if hits >= need + 2 {
            "exceptional"
        } else if hits >= need {
            "success"
        } else {
            "fail"
        });
    }

    fn grant_fact(&mut self, who: &str, id: &str) {
        add_word(self.data_mut(who), "known_facts", id);
        if !rows(&self.campaign["facts"])
            .iter()
            .any(|fact| fact["id"] == id)
        {
            self.push(
                "facts",
                json!({"id": id, "kind": "character", "text": id, "known_by": [who]}),
            );
        }
    }

    /// Where a sheet rates `ability`: the section, its label, and the number.
    fn rated(&self, who: &str, ability: &str) -> Option<(&'static str, String, i64)> {
        let want = ability.trim().to_lowercase();
        RATED_IN.iter().find_map(|section| {
            self.data(who)[*section]
                .as_object()?
                .iter()
                .find(|(label, _)| label.trim().to_lowercase() == want)
                .map(|(label, value)| (*section, label.clone(), whole(value)))
        })
    }

    // -- what is written down --------------------------------------------------------------------

    fn record_percentile(&mut self, who: &str, spec: &Value, report: &Value) -> Value {
        let detail = &report["detail"];
        let (roll, dc) = (whole(&report["total"]), whole(&detail["dc"]));
        let ability = &spec["ability"];
        let mut faces = rows(&detail["tens"]).to_vec();
        faces.push(detail["units"].clone());
        let purpose = either(
            raw_text(&spec["purpose"]),
            format!("{} {}", raw_text(ability), raw_text(&report["difficulty"])),
        );
        self.log_roll(json!({
            "id": new_id("roll"), "actor": who, "formula": "d100", "total": roll,
            "dice": faces, "modifier": 0, "purpose": purpose,
            "outcome": if truthy(&detail["degree"]) { &detail["degree"] } else { &report["level"] },
        }));
        let out = json!({
            "success": report["success"], "level": report["level"], "roll": roll, "total": roll,
            "value": detail["value"], "difficulty": report["difficulty"], "dc": dc,
            "natural": roll, "modifier": 0, "margin": dc - roll,
            "tens": detail["tens"], "units": detail["units"],
        });
        let mut recorded = out.clone();
        recorded["ability"] = ability.clone();
        if truthy(&detail["opposed"]) {
            recorded["opposed"] = json!(true);
            for key in [
                "winner",
                "degree",
                "opposition",
                "opposition_roll",
                "opposition_value",
            ] {
                recorded[key] = detail[key].clone();
            }
        }
        self.results
            .push(json!({"kind": "check", "ability": ability, "result": recorded}));
        self.settle();
        out
    }

    fn record_ability(&mut self, spec: &Value, report: &Value) -> Value {
        let (modifier, dc) = (whole(&report["modifier"]), whole(&report["difficulty"]));
        let natural = whole(&report["natural"]);
        let formula = if modifier == 0 {
            "1d20".into()
        } else {
            format!("1d20{modifier:+}")
        };
        let who = word_or(&spec["actor"], "pc");
        let purpose = either(
            raw_text(&spec["purpose"]),
            format!("{} check vs DC {dc}", raw_text(&spec["ability"])),
        );
        self.log_roll(json!({
            "id": new_id("r"), "actor": who, "formula": formula, "total": report["total"],
            "dice": report["dice"], "modifier": modifier, "purpose": purpose,
            "outcome": report["level"],
        }));
        let faces: i64 = rows(&report["dice"]).iter().map(whole).sum();
        self.results.push(json!({
            "kind": "roll", "formula": formula, "actor": who, "purpose": purpose,
            "result": {
                "formula": formula, "dice": report["dice"], "modifier": modifier,
                "kept": report["dice"], "natural": faces, "total": faces + modifier,
            },
        }));
        let total = natural + modifier;
        let out = json!({
            "success": report["success"], "natural": natural, "modifier": modifier,
            "total": total, "dc": dc, "margin": total - dc,
        });
        self.results
            .push(json!({"kind": "check", "ability": spec["ability"], "dc": dc, "result": out}));
        self.settle();
        out
    }

    fn record_check(&mut self, who: &str, spec: &Value, pinned: &Value, report: &Value) -> Value {
        let ability = &spec["ability"];
        let family = &pinned["family"];
        let level = either(
            raw_text(&report["level"]),
            if report["success"] == json!(true) {
                "success"
            } else {
                "fail"
            },
        );
        let purpose = either(
            raw_text(&spec["purpose"]),
            format!("{} ({})", raw_text(ability), raw_text(family)),
        );
        self.log_roll(json!({
            "id": new_id("roll"), "actor": who, "formula": family,
            "total": whole(&report["total"]), "dice": report["dice"],
            "modifier": whole(&report["modifier"]), "purpose": purpose, "outcome": level,
        }));
        let difficulty = &report["difficulty"];
        let mut out = json!({
            "success": report["success"], "natural": report["natural"], "total": report["total"],
            "modifier": report["modifier"], "difficulty": difficulty, "level": level,
            "margin": report["margin"],
            "dc": if difficulty.is_number() { difficulty.clone() } else { Value::Null },
        });
        for (key, value) in fields(&report["detail"]) {
            out[key] = value;
        }
        let mut recorded = out.clone();
        recorded["ability"] = ability.clone();
        recorded["family"] = family.clone();
        self.results
            .push(json!({"kind": "check", "ability": ability, "result": recorded}));
        self.settle();
        out
    }

    // -- the book's other pinned actions -----------------------------------------------------------

    /// Stress, consequences, madness, a chase: a pinned program and what it writes.
    pub fn protocol(&mut self, kind: &str, spec: &Value) -> Play<Value> {
        let who = self.resolve(&word_or(&spec["actor"], "pc"))?;
        if !self.pins_action(kind) {
            return if self.check_spec().is_object() {
                refuse("this pin does not run that action")
            } else {
                missing("a save from before checks were pinned")
            };
        }
        let mut inputs = json!({
            "mode": null, "ability": null, "loss": null, "day_loss": null, "amount": null,
            "track": null, "shifts": null, "use_stress": null, "severity": null, "aspect": null,
            "before_roll": null, "target": null, "chase_left": null,
        });
        for (key, value) in fields(spec) {
            if !matches!(key.as_str(), "type" | "actor" | "command_id") {
                inputs[key] = value;
            }
        }
        if kind == "chase" {
            let data = self.data(&who);
            let here = either(raw_text(&data["location"]), self.here());
            let same_round = !data["chase_round"].is_null()
                && whole(&data["chase_round"]) == whole(&data["round_token"]);
            inputs["chase_left"] = if same_round {
                data.get("chase_left").unwrap_or(&data["mov"]).clone()
            } else {
                data["mov"].clone()
            };
            inputs["exits"] = json!(rows(&self.data(&here)["exits"]));
            inputs["here"] = json!(here);
            inputs["target"] = spec["target"].clone();
        }
        let report = self.pinned_action(kind, &who, inputs, None)?;
        self.write_protocol(kind, &who, spec, &report)?;
        let mut payload = json!({
            "success": report["success"], "level": report["level"],
            "natural": report["natural"], "total": report["total"],
        });
        for (key, value) in fields(&report["detail"]) {
            payload[key] = value;
        }
        self.results
            .push(json!({"kind": kind, "actor": who, "result": payload}));
        self.settle();
        Ok(json!({"kind": kind, "result": payload}))
    }

    fn write_protocol(&mut self, kind: &str, who: &str, spec: &Value, report: &Value) -> Play<()> {
        let action = self.check_spec()["actions"][kind].clone();
        let detail = &report["detail"];
        for effect in rows(&action["effects"]) {
            let when = raw_text(&effect["when"]);
            if !when.is_empty() && !truthy(&detail[&when]) && !truthy(&report[&when]) {
                continue;
            }
            let apply = raw_text(&effect["apply"]);
            if matches!(apply.as_str(), "stress" | "absorb") {
                let track = word_or(&detail["track"], "physical_stress");
                let allowed = ids(&action["rules"]["tracks"]);
                if !has(&allowed, &track)
                    && !(allowed.is_empty()
                        && matches!(track.as_str(), "physical_stress" | "mental_stress"))
                {
                    return refuse("that track is not a stress track");
                }
                self.data_mut(who)[track.as_str()] = json!(rows(&detail["open_boxes"]));
            }
            let round = whole(&self.data(who)["round_token"]);
            let data = self.data_mut(who);
            match apply.as_str() {
                "damage_bonus" => {
                    data["damage_bonus"] = detail["formula"].clone();
                    data["build"] = detail["build"].clone();
                }
                "condition" if truthy(&effect["name"]) => {
                    add_word(data, "conditions", &raw_text(&effect["name"]));
                }
                "skill_gain" => {
                    let ability = either(raw_text(&spec["ability"]), raw_text(&detail["ability"]));
                    let skills = object_at(data, "skills");
                    let want = ability.trim().to_lowercase();
                    let label = fields(skills)
                        .keys()
                        .find(|label| !want.is_empty() && label.trim().to_lowercase() == want)
                        .cloned()
                        .unwrap_or(ability);
                    let now = whole_or(&skills[label.as_str()], whole(&detail["skill"]));
                    skills[label.as_str()] = json!(now + whole(&detail["gain"]));
                }
                "chase" => {
                    let to = either(raw_text(&detail["target"]), raw_text(&spec["target"]));
                    data["location"] = json!(to);
                    data["chase_left"] = json!(whole(&detail["chase_left"]));
                    data["chase_round"] = json!(round);
                }
                "absorb" => {
                    let waiting = action["rules"].get("pending").cloned();
                    let held = object_at(data, "consequences");
                    for severity in ["mild", "moderate", "severe"] {
                        if truthy(&detail[severity]) && blank(&held[severity]) {
                            held[severity] = waiting.clone().unwrap_or(json!(true));
                        }
                    }
                    if truthy(&detail["taken_out"]) {
                        data["taken_out"] = json!(true);
                    }
                }
                "consequence" => {
                    object_at(data, "consequences")[raw_text(&detail["severity"]).as_str()] =
                        json!(raw_text(&detail["aspect"]));
                }
                "concede" => data["conceded"] = json!(true),
                "taken_out" => data["taken_out"] = json!(true),
                _ => {}
            }
        }
        Ok(())
    }
}

/// A roll in the log.
pub(crate) struct Rolled {
    pub id: String,
    pub at: usize,
    pub total: i64,
    pub dice: Vec<i64>,
}

/// Null, empty text or an empty list. A zero is a value.
pub(crate) fn blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(rows) => rows.is_empty(),
        _ => false,
    }
}

/// Add a word to a list once.
pub(crate) fn add_word(data: &mut Value, list: &str, word: &str) {
    let mut words = rows(&data[list]).to_vec();
    if !words.iter().any(|held| held == word) {
        words.push(json!(word));
    }
    data[list] = json!(words);
}

struct Stress {
    stress: i64,
    trauma: i64,
    max_stress: i64,
    max_trauma: i64,
}

impl Stress {
    fn of(data: &Value) -> Self {
        Self {
            stress: whole(&data["stress"]),
            trauma: whole(&data["trauma"]),
            max_stress: whole_or(&data["max_stress"], 9),
            max_trauma: whole_or(&data["max_trauma"], 4),
        }
    }
}

/// The worst harm on the sheet, whichever way the sheet wrote it.
fn harm_level(harm: &Value) -> i64 {
    let of = |row: &Value| match row {
        Value::Object(map) => map.get("level").map_or(0, whole),
        Value::String(text) if text.trim().parse::<i64>().is_err() => {
            let text = text.to_lowercase();
            if text.contains("fatal") {
                4
            } else if text.contains("need") {
                3
            } else if text.contains("die") {
                2
            } else {
                i64::from(!text.is_empty())
            }
        }
        other => whole(other),
    };
    match harm {
        Value::Array(rows) => rows.iter().map(of).max().unwrap_or(0),
        Value::Object(map) => map.values().map(of).max().unwrap_or(0),
        Value::Number(_) => whole(harm).max(0),
        other => of(other),
    }
}

fn harm_line(level: i64) -> Value {
    let (level, penalty, text) = match level {
        1 => (1, "lessen_effect", "Lessens effect."),
        2 => (2, "minus_die", "Takes a die."),
        3 => (3, "need_help", "Needs help to act."),
        _ => (4, "fatal", "Fatal."),
    };
    json!({"level": level, "penalty": penalty, "fatal": level == 4, "text": text})
}

fn clock_ticks(effect: &str, critical: bool) -> i64 {
    let ticks = match effect.to_lowercase().as_str() {
        "limited" => 1,
        "great" => 3,
        _ => 2,
    };
    ticks + i64::from(critical)
}

fn power_flag(data: &Value) -> i64 {
    let power = &data["power"];
    if !blank(power) {
        let set = match power {
            Value::String(text) => text.trim().parse::<i64>() != Ok(0),
            other => truthy(other),
        };
        return i64::from(set);
    }
    let ready = &data["power_ready"];
    i64::from(*ready == json!(true) || matches!(raw_text(ready).as_str(), "1" | "true"))
}
