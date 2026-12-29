//! A character whose dice are the sheet: which faces they start with, and how
//! body and mind share the points of a level.

use serde_json::{json, Value};

use super::pool::face;
use super::rolls::whole_or;
use super::table::{refuse, Play, Table};
use super::value::*;

/// A whole number the way a form sends one.
fn asked(value: &Value) -> Option<i64> {
    match value {
        Value::String(text) => text.trim().parse().ok(),
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64)),
        Value::Bool(yes) => Some(i64::from(*yes)),
        _ => None,
    }
}

fn tuned(rules: &Value, key: &str, unset: i64) -> i64 {
    match &rules[key] {
        Value::Null => unset,
        value => whole(value),
    }
}

/// The names a face may show.
pub(super) fn known_faces(rules: &Value) -> Vec<String> {
    let mut named = ids(&rules["attributes"]);
    named.retain(|name| !name.trim().is_empty());
    if named.is_empty() {
        ["Brawn", "Finesse", "Vision", "Insight"]
            .map(String::from)
            .to_vec()
    } else {
        named
    }
}

/// Why these dice cannot be a new character's, or nothing.
pub(super) fn dice_issues(rules: &Value, dice: &Value) -> Vec<String> {
    let count = tuned(rules, "die_count", 4).max(1);
    let sides = tuned(rules, "die_sides", 4).max(1);
    let cap = tuned(rules, "face_cap", 1).max(1);
    let budget = tuned(rules, "point_budget", 10).max(0);
    let known = known_faces(rules);
    let dice = rows(dice);
    let right_count = dice.len() as i64 == count;
    let mut issues = Vec::new();
    if !right_count {
        issues.push(if count == 1 {
            "a level-1 character has exactly one die".into()
        } else {
            format!("a level-1 character has exactly {count} dice")
        });
    }
    let mut total = 0;
    for (at, die) in dice.iter().enumerate() {
        let at = at + 1;
        if !die.is_object() {
            issues.push(format!("die {at} is not a mapping"));
            continue;
        }
        let faces = rows(&die["faces"]);
        if faces.len() as i64 != sides {
            issues.push(format!("die {at} must have {sides} faces"));
        }
        for (side, raw) in faces.iter().enumerate() {
            let side = side + 1;
            let points = fields(&face(raw));
            let sum: i64 = points.values().map(whole).sum();
            total += sum;
            if sum > cap {
                issues.push(format!(
                    "die {at} face {side} has {sum} points, over the cap of {cap}"
                ));
            }
            for (name, points) in &points {
                if !known.contains(name) {
                    let name = quoted(name);
                    issues.push(format!(
                        "die {at} face {side} uses unknown attribute {name}"
                    ));
                }
                if whole(points) < 0 {
                    issues.push(format!("die {at} face {side} gives negative points"));
                }
            }
        }
    }
    if right_count && total != budget {
        issues.push(format!("face points must total {budget}, not {total}"));
    }
    issues
}

impl Table {
    fn tuned(&self, key: &str, unset: i64) -> i64 {
        tuned(&self.profile["rules"], key, unset)
    }

    /// What a level gives body and mind to share.
    pub(super) fn vitals_budget(&self, who: &str) -> i64 {
        let level = whole_or(&self.data(who)["level"], 1);
        self.tuned("starting_vitals", 25) + self.tuned("vitals_per_level", 5) * (level - 1).max(0)
    }

    pub(super) fn vitals_issues(&self, who: &str, hp: &Value, sanity: &Value) -> Vec<String> {
        let (Some(hp), Some(sanity)) = (asked(hp), asked(sanity)) else {
            return vec!["HP and Sanity must be whole numbers".into()];
        };
        let budget = self.vitals_budget(who);
        let level = whole_or(&self.data(who)["level"], 1);
        let least = [
            ("HP", hp, self.tuned("min_hp", 1)),
            ("Sanity", sanity, self.tuned("min_sanity", 1)),
        ];
        let mut issues: Vec<String> = least
            .iter()
            .filter(|(_, points, least)| points < least)
            .map(|(name, _, least)| format!("{name} must be at least {least}"))
            .collect();
        if hp + sanity != budget {
            issues.push(format!("HP + Sanity must equal {budget} at level {level}"));
        }
        issues
    }

    pub(super) fn dice_issues(&self, dice: &Value) -> Vec<String> {
        dice_issues(&self.profile["rules"], dice)
    }

    pub fn set_vitals(&mut self, actor: &str, hp: &Value, sanity: &Value) -> Play<Value> {
        let who = &self.resolve(actor)?;
        let issues = self.vitals_issues(who, hp, sanity);
        if !issues.is_empty() {
            return refuse(issues.join("; "));
        }
        let (hp, sanity) = (asked(hp).unwrap_or(0), asked(sanity).unwrap_or(0));
        let level = whole_or(&self.data(who)["level"], 1);
        let data = self.data_mut(who);
        for (key, value) in [
            ("hp", hp),
            ("max_hp", hp),
            ("sanity", sanity),
            ("max_sanity", sanity),
        ] {
            data[key] = json!(value);
        }
        data["vitals_chosen"] = json!(true);
        let told = json!({"hp": hp, "sanity": sanity, "level": level});
        let mut event = json!({"actor": who});
        let mut row = json!({"kind": "vitals_chosen", "actor": actor});
        for (key, value) in fields(&told) {
            event[&key] = value.clone();
            row[&key] = value;
        }
        self.event("vitals_chosen", event);
        self.results.push(row);
        self.settle();
        let mut told = told;
        told["kind"] = json!("vitals_chosen");
        Ok(told)
    }

    /// Share the points of a new level between body and mind.
    pub fn level_up(&mut self, actor: &str, hp: i64, sanity: i64) -> Play<Value> {
        let who = &self.resolve(actor)?;
        let step = self.tuned("vitals_per_level", 5);
        if hp < 0 || sanity < 0 || hp + sanity != step {
            return refuse(format!(
                "a level grants {step} points to split between HP and Sanity"
            ));
        }
        let data = self.data_mut(who);
        let level = whole_or(&data["level"], 1) + 1;
        data["level"] = json!(level);
        for (now, most, more) in [("hp", "max_hp", hp), ("sanity", "max_sanity", sanity)] {
            let top = whole(data.get(most).unwrap_or(&data[now])) + more;
            data[most] = json!(top);
            data[now] = json!(top.min(whole(&data[now]) + more));
        }
        let told = json!({"kind": "level_up", "level": level, "max_hp": data["max_hp"],
                          "max_sanity": data["max_sanity"]});
        self.event(
            "level_up",
            json!({"actor": who, "level": level, "hp_points": hp, "sanity_points": sanity}),
        );
        self.results
            .push(json!({"kind": "level_up", "actor": actor, "level": level,
                                 "hp_points": hp, "sanity_points": sanity}));
        self.settle();
        Ok(told)
    }

    /// Whether the dice are forged or kept, they are now the character's own.
    fn dice_settled(&mut self, who: &str) -> Value {
        let count = self.shape().dice;
        let data = self.data_mut(who);
        data["dice_chosen"] = json!(true);
        if data.get("face_points").is_none() {
            data["face_points"] = json!(0);
        }
        data["dice_unlocked"] = json!(whole_or(&data["dice_unlocked"], count).max(count));
        self.count_faces(who)
    }

    pub fn set_dice(&mut self, actor: &str, dice: &Value) -> Play<Value> {
        let issues = self.dice_issues(dice);
        if !issues.is_empty() {
            return refuse(issues.join("; "));
        }
        let who = &self.resolve(actor)?;
        let built: Vec<Value> = rows(dice).iter().map(own_die).collect();
        let data = self.data_mut(who);
        data["dice"] = json!(built);
        data["pool"] = json!({});
        let shown = self.dice_settled(who);
        self.event(
            "dice_forged",
            json!({"actor": who, "dice": built, "proficiency": shown}),
        );
        self.results
            .push(json!({"kind": "dice_forged", "actor": actor}));
        self.settle();
        Ok(json!({"kind": "dice_forged", "dice": built, "proficiency": shown}))
    }

    /// Keep the dice the scenario gave.
    pub fn accept_dice(&mut self, actor: &str) -> Play<Value> {
        let who = &self.resolve(actor)?;
        if rows(&self.data(who)["dice"]).is_empty() {
            return refuse(if actor == "pc" {
                "You have no dice to keep".into()
            } else {
                format!("{} has no dice to keep", quoted(actor))
            });
        }
        self.aligned_dice(who);
        let shown = self.dice_settled(who);
        self.event("dice_kept", json!({"actor": who}));
        self.results
            .push(json!({"kind": "dice_kept", "actor": actor}));
        self.settle();
        Ok(json!({"kind": "dice_kept", "proficiency": shown}))
    }
}

/// One die as a sheet keeps it.
pub(super) fn own_die(raw: &Value) -> Value {
    let faces: Vec<Value> = rows(&raw["faces"]).iter().map(face).collect();
    json!({"id": either(raw_text(&raw["id"]), "die"), "faces": faces})
}
