//! One d20 check against a difficulty that the place, the target and the points
//! poured in have moved.

use serde_json::{json, Map, Value};

use super::table::Table;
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
        let total = natural + self.proficiency + self.excess;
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
            "proficiency": self.proficiency, "excess": self.excess, "omen": 0,
            "partial": self.partial, "total": total, "crit_at": CRITICAL, "outcome": outcome,
        })
    }
}

fn add(table: &mut Map<String, Value>, key: &str, by: i64) {
    let now = table.get(key).map_or(0, whole);
    table.insert(key.into(), json!(now + by));
}

impl Table {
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
            proficiency,
            excess,
            ability,
            tag,
        }
    }
}
