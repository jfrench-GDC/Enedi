//! One d20 check against a difficulty that the place, the target and the points
//! poured in have moved.

use serde_json::{json, Map, Value};

use super::pool::short_of;
use super::table::{Play, Table};
use super::value::*;

/// Points past what an ability asks for add this much at most.
pub(super) const EXCESS_CAP: i64 = 3;
/// A total this high is a critical success, and so is this face.
pub(super) const CRITICAL: i64 = 20;

#[derive(Default)]
pub(super) struct Gate {
    base: i64,
    ability: String,
    tag: String,
    place: i64,
    target: i64,
    choice: i64,
    poured: i64,
    partial: i64,
    omen: i64,
    pub proficiency: i64,
    pub excess: i64,
}

/// The band under the difficulty that still gets something.
pub(super) fn partial_band(check: &Value) -> i64 {
    match &check["partial"] {
        Value::Bool(true) => 3,
        value => whole(value),
    }
}

impl Gate {
    pub fn difficulty(&self) -> i64 {
        (self.base + self.place + self.target - self.choice - self.poured).max(1)
    }

    /// Why the check came out as it did.
    pub fn shown(&self, natural: i64) -> Value {
        let word = |text: &str| {
            if text.is_empty() {
                Value::Null
            } else {
                json!(text)
            }
        };
        let dc = self.difficulty();
        let total = natural + self.proficiency + self.excess - self.omen;
        let outcome = if natural == CRITICAL || total >= CRITICAL {
            "crit"
        } else if total >= dc {
            "success"
        } else if self.partial != 0 && total >= dc - self.partial {
            "partial"
        } else {
            "fail"
        };
        json!({
            "tag": word(&self.tag), "ability": word(&self.ability), "base_dc": self.base,
            "env_mod": self.place, "target_mod": self.target, "choice": self.choice,
            "spent_mod": -self.poured, "effective_dc": dc, "d20": natural,
            "proficiency": self.proficiency, "excess": self.excess, "omen": self.omen,
            "partial": self.partial, "total": total, "crit_at": CRITICAL, "outcome": outcome,
        })
    }
}

/// The words and sounds a check is shown with.
#[derive(Default)]
pub(super) struct Bands {
    pub action: String,
    pub success: String,
    pub partial: String,
    pub fail: String,
    /// For a success, a near miss and a failure.
    pub sounds: [Option<Value>; 3],
}

impl Bands {
    pub fn on(self, mut gate: Value) -> Value {
        if !self.action.trim().is_empty() {
            gate["action"] = json!(self.action.trim());
        }
        let near = whole(&gate["partial"]) > 0;
        let partial = either(self.partial, "A near miss — not quite enough this time.");
        let (mut bands, mut sounds) = (Map::new(), Map::new());
        let words = [self.success, partial, self.fail];
        for ((band, words), sound) in ["success", "partial", "fail"]
            .into_iter()
            .zip(words)
            .zip(self.sounds)
        {
            if band == "partial" && !near {
                continue;
            }
            if !words.is_empty() {
                bands.insert(band.into(), json!(words.trim()));
            }
            if let Some(sound) = sound {
                sounds.insert(band.into(), sound);
            }
        }
        if !bands.is_empty() {
            gate["bands"] = Value::Object(bands);
        }
        if !sounds.is_empty() {
            gate["band_sfx"] = Value::Object(sounds);
        }
        gate
    }
}

pub(super) fn won(gate: &Value) -> bool {
    matches!(gate["outcome"].as_str(), Some("success" | "crit"))
}

/// The sound for how a check came out.
pub(super) fn heard(gate: &Value) -> Option<Value> {
    let band = match gate["outcome"].as_str() {
        Some("success" | "crit") => "success",
        Some("partial") => "partial",
        _ => "fail",
    };
    Some(gate["band_sfx"][band].clone()).filter(|sound| !sound.is_null())
}

fn add(table: &mut Map<String, Value>, key: &str, by: i64) {
    let now = table.get(key).map_or(0, whole);
    table.insert(key.into(), json!(now + by));
}

impl Table {
    /// Throw the actor's die against a check of the scene, and show how it came out.
    pub(super) fn checked(
        &mut self,
        who: &str,
        check: &Value,
        cost: &[(String, i64)],
        excess: i64,
        purpose: &str,
    ) -> Play<Value> {
        let mut gate = self.gate(who, None, check, cost, excess, None);
        let first = self.roll("1d20", who, purpose)?;
        let mut kept = (first.dice.first().copied().unwrap_or(0), first.at);
        if self.keeps_lowest(who) {
            let second = self.roll("1d20", who, purpose)?;
            let natural = second.dice.first().copied().unwrap_or(0);
            if natural < kept.0 {
                kept = (natural, second.at);
            }
        }
        gate.omen = self.omen_penalty(who);
        let shown = gate.shown(kept.0);
        self.log_outcome(kept.1, &raw_text(&shown["outcome"]));
        Ok(shown)
    }

    /// Take a cost out of the actor's rolled faces.
    pub(super) fn pay(
        &mut self,
        who: &str,
        item: &str,
        ability: &str,
        cost: &[(String, i64)],
    ) -> Play<()> {
        if cost.is_empty() {
            return Ok(());
        }
        let mut pool = json!(fields(&self.data(who)["pool"]));
        let short = short_of(&pool, cost);
        if !short.is_empty() {
            return Self::cannot_afford(who, item, ability, &short);
        }
        for (name, points) in cost {
            let left = whole(&pool[name.as_str()]) - points;
            pool[name.as_str()] = json!(left);
            if left <= 0 {
                drop_key(&mut pool, name);
            }
        }
        self.data_mut(who)["pool"] = pool;
        Ok(())
    }

    /// Build a check. `mark` is the weak point it aims at.
    pub(super) fn gate(
        &mut self,
        who: &str,
        target: Option<&str>,
        check: &Value,
        cost: &[(String, i64)],
        excess: i64,
        mark: Option<&Value>,
    ) -> Gate {
        let (ability, tag) = (raw_text(&check["ability"]), raw_text(&check["tag"]));
        let mut choice = whole(&check["choice"]);
        let here = self.here();
        let mut place = fields(&self.data(&here)["modifies"]);
        if self.by_id(&here).is_some() {
            let light = super::light::added(&self.light_sources(who));
            let shift =
                self.light
                    .vision_shift(&self.environment(&here), light, &self.weather(&here));
            if shift != 0 {
                add(&mut place, "Vision", shift);
                add(&mut place, "perception", shift);
            }
        }
        let mut against = target.map_or_else(Map::new, |foe| fields(&self.data(foe)["resist"]));
        if let Some(mark) = mark {
            for (kind, shift) in fields(&mark["vuln"]) {
                add(&mut against, &kind, -whole(&shift).abs());
            }
            choice += (-whole(&mark["ac_mod"])).max(0);
        }
        let shown = self.count_faces(who);
        let name = self.attribute(&ability);
        let either_name = |find: &dyn Fn(&str) -> i64| match (find(&name), ability.is_empty()) {
            (_, true) => 0,
            (0, _) => find(&ability),
            (found, _) => found,
        };
        let proficiency = either_name(&|key| whole(&shown[key]));
        let spent = either_name(&|key| {
            cost.iter()
                .find(|(name, _)| name == key)
                .map_or(0, |(_, amount)| *amount)
        });
        let ability = either(name.clone(), ability.clone());
        // The kind of action comes first, then the attribute behind it.
        let shift = |table: &Map<String, Value>| {
            [&tag, &ability]
                .into_iter()
                .filter(|key| !key.is_empty())
                .find_map(|key| table.get(key.as_str()))
                .map_or(0, whole)
        };
        Gate {
            base: check.get("dc").map_or(10, whole),
            place: shift(&place),
            target: shift(&against),
            choice,
            poured: whole(&check["per_point"]) * spent,
            partial: partial_band(check),
            omen: 0,
            proficiency,
            excess,
            ability,
            tag,
        }
    }
}
