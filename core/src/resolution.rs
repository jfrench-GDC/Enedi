//! Check, cost, and modifier arithmetic shared by rehearsal and live play.
//!
//! Rehearsal walks an authoring case. The campaign executor walks a procedure
//! document. Both ask here for the margin, whether that margin succeeds, whether
//! a payment fits a balance, and how a modifier changes a total.

use crate::model::{PaidRoll, Rel};
use serde_json::Value;

pub(crate) fn pool_width(dice: &[Value]) -> Result<usize, String> {
    if dice.is_empty() {
        return Err("no such die".into());
    }
    let width = dice
        .first()
        .and_then(|die| die.get("faces"))
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let same = dice
        .iter()
        .all(|die| die.get("faces").and_then(Value::as_array).map(Vec::len) == Some(width));
    if width < 2 || !same {
        return Err("dice must share a face count".into());
    }
    // Validate every authored face before requesting randomness. A bad
    // face must not fail only when the player happens to roll it.
    for die in dice {
        for face in die["faces"].as_array().ok_or("Missing die faces")? {
            for (attribute, points) in face.as_object().ok_or("Invalid pool face")? {
                if attribute.trim().is_empty() || !points.as_i64().is_some_and(|n| n >= 0) {
                    return Err("A pool face needs named, non-negative whole points".into());
                }
            }
        }
    }
    Ok(width)
}

pub(crate) fn face_room(face: &Value, cap: i64) -> Result<(), String> {
    let mut remaining = cap;
    if let Some(pips) = face.as_object() {
        for value in pips.values() {
            let points = value
                .as_i64()
                .filter(|v| *v >= 0)
                .ok_or("Invalid face points")?;
            remaining = remaining.checked_sub(points).ok_or("Face point overflow")?;
        }
    }
    if remaining < 1 {
        return Err(format!("a face may hold at most {cap} points"));
    }
    Ok(())
}

/// A symbol already on this face does not grant another showing.
pub(crate) fn raise_face(face: &mut Value, symbol: &str, cap: i64) -> Result<bool, String> {
    face_room(face, cap)?;
    let current = face[symbol].as_i64().unwrap_or(0);
    if !face.is_object() {
        *face = serde_json::json!({});
    }
    face[symbol] = Value::from(current.checked_add(1).ok_or("Face point overflow")?);
    Ok(current == 0)
}

/// Apply a paid edit to a private copy. The caller only publishes a completed edit.
pub(crate) fn edit_face(binding: &Value, inputs: &Value) -> Result<Value, String> {
    let rules = &binding["spec"];
    let mut state = binding["state"].clone();
    let cost = rules["cost"]
        .as_i64()
        .filter(|v| *v > 0)
        .ok_or("Invalid edit cost")?;
    let balance = state["balance"].as_i64().ok_or("Missing balance")?;
    if balance < cost {
        return Err("you have no face-points to spend".into());
    }
    let symbol = inputs["attribute"]
        .as_str()
        .filter(|v| !v.is_empty())
        .ok_or("unknown attribute")?;
    if !rules["symbols"]
        .as_array()
        .is_some_and(|keys| keys.contains(&inputs["attribute"]))
    {
        return Err(format!("unknown attribute '{symbol}'"));
    }
    let cap = rules["cap"].as_i64().ok_or("Missing face limit")?;
    let unlocked = state["unlocked"].as_u64().ok_or("Invalid die count")?;
    let dice = state["dice"].as_array_mut().ok_or("Missing dice")?;
    if dice.len() as u64 > unlocked {
        return Err("that die is still locked".into());
    }
    pool_width(dice)?;
    let selector = &inputs["die"];
    let name = selector.as_str().unwrap_or("").trim();
    let index = selector
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .or_else(|| name.parse::<usize>().ok())
        .or_else(|| {
            dice.iter().position(|d| {
                d["id"]
                    .as_str()
                    .is_some_and(|id| !name.is_empty() && id.eq_ignore_ascii_case(name))
            })
        })
        .ok_or("no such die")?;
    let die = dice.get_mut(index).ok_or("no such die")?;
    let id = die["id"].clone();
    let slot = inputs["face"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("no such face")?;
    let face = die["faces"].get_mut(slot).ok_or("no such face")?;
    raise_face(face, symbol, cap)?;
    let mut counts = std::collections::BTreeMap::<String, usize>::new();
    for die in dice {
        for face in die["faces"].as_array().ok_or("Missing die faces")? {
            for (key, value) in face.as_object().ok_or("Invalid pool face")? {
                if value.as_i64().is_some_and(|v| v > 0) {
                    *counts.entry(key.clone()).or_default() += 1;
                }
            }
        }
    }
    state["marks"]
        .as_array_mut()
        .ok_or("Invalid face marks")?
        .retain(|m| m["die"] != id || m["index"] != inputs["face"]);
    state["balance"] = Value::from(balance - cost);
    state["counts"] = serde_json::json!(counts);
    Ok(serde_json::json!({"state":state, "index":index}))
}

impl PaidRoll {
    // Compatibility for the first procedure pins only. An authored check
    // without exceptional faces uses the comparison on every face.
    pub(crate) fn legacy_strike() -> Self {
        Self {
            cost: 1,
            sides: 20,
            auto_hit: Some(20),
            auto_miss: Some(1),
        }
    }

    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.cost == 0 {
            return Err("cost must be positive");
        }
        if !(2..=1000).contains(&self.sides) {
            return Err("sides must be between 2 and 1000");
        }
        if [self.auto_hit, self.auto_miss]
            .into_iter()
            .flatten()
            .any(|f| !(1..=self.sides).contains(&f))
        {
            return Err("automatic faces must be on the selected die");
        }
        if self.auto_hit.is_some() && self.auto_hit == self.auto_miss {
            return Err("choose different automatic hit and miss faces");
        }
        Ok(())
    }

    pub(crate) fn from_step(step: &Value) -> Result<Option<Self>, String> {
        if !["cost", "sides", "auto_hit", "auto_miss"]
            .iter()
            .any(|k| step.get(k).is_some())
        {
            return Ok(None);
        }
        let number = |key: &str| {
            step.get(key)
                .and_then(Value::as_u64)
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| format!("{key}: expected an unsigned integer"))
        };
        let optional = |key: &str| step.get(key).map(|_| number(key)).transpose();
        let rule = Self {
            cost: number("cost")?,
            sides: number("sides")?,
            auto_hit: optional("auto_hit")?,
            auto_miss: optional("auto_miss")?,
        };
        rule.validate()?;
        Ok(Some(rule))
    }

    pub(crate) fn hits(&self, face: i64, threshold: i64) -> Result<bool, String> {
        if !(1..=i64::from(self.sides)).contains(&face) {
            return Err("roll face count".into());
        }
        let shown = Some(face as u32);
        Ok(shown != self.auto_miss && (shown == self.auto_hit || face >= threshold))
    }

    pub(crate) fn balance_after(&self, attribute: &str, have: i64) -> Result<i64, String> {
        let cost = i64::from(self.cost);
        if have < cost {
            return Err(crate::offers::unaffordable_pool(
                attribute,
                cost,
                have.max(0),
            ));
        }
        Ok(have - cost)
    }
}

/// Decode the same pinned step for projection and execution.
pub(crate) fn strike_terms(step: &Value) -> Result<(&str, PaidRoll, i64, i64), String> {
    let attribute = step
        .get("attribute")
        .and_then(Value::as_str)
        .filter(|key| crate::migration::atom(key))
        .ok_or("Invalid pool attribute")?;
    let positive = |key: &str| {
        step.get(key)
            .and_then(Value::as_i64)
            .filter(|n| (1..=i64::from(u32::MAX)).contains(n))
            .ok_or_else(|| format!("{key}: expected a positive integer"))
    };
    Ok((
        attribute,
        PaidRoll::from_step(step)?.unwrap_or_else(PaidRoll::legacy_strike),
        positive("damage")?,
        positive("ac")?,
    ))
}

/// Only the acting seat's projected data belongs here. Both the offer
/// and command must reject an unpayable reaction before any random draw.
pub(crate) fn reaction_width(
    step: &Value,
    blows: Option<&Value>,
    pool: Option<&Value>,
    dice: Option<&Value>,
) -> Result<i64, String> {
    let key = |field: &str| {
        step.get(field)
            .and_then(Value::as_str)
            .filter(|id| crate::migration::atom(id))
            .ok_or_else(|| format!("Invalid {field}"))
    };
    let blow = key("blow")?;
    if !blows
        .and_then(|rows| rows.get(blow))
        .is_some_and(Value::is_object)
    {
        return Err(crate::offers::NO_INCOMING_ATTACK.into());
    }
    let attribute = key("attribute")?;
    let positive = |field: &str| {
        step.get(field)
            .and_then(Value::as_i64)
            .filter(|n| (1..=i64::from(u32::MAX)).contains(n))
            .ok_or_else(|| format!("Invalid {field}"))
    };
    let cost = positive("cost")?;
    positive("defence")?;
    let have = pool
        .and_then(|row| row.get(attribute))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if have < cost {
        return Err(crate::offers::unaffordable_pool(
            attribute,
            cost,
            have.max(0),
        ));
    }
    let dice = dice.and_then(Value::as_array).ok_or("no such die")?;
    let width = |die: &Value| {
        die.get("faces")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0)
    };
    let sides = if step.get("die").is_some() {
        let id = key("die")?;
        let mut matches = dice
            .iter()
            .filter(|die| die.get("id").and_then(Value::as_str) == Some(id));
        let selected = matches.next().ok_or("no such die")?;
        if matches.next().is_some() {
            return Err("Duplicate die".into());
        }
        width(selected)
    } else {
        let first = width(dice.first().ok_or("no such die")?);
        if dice.iter().any(|die| width(die) != first) {
            return Err("dice must share a face count".into());
        }
        first
    };
    if !(2..=1000).contains(&sides) {
        return Err("Invalid action dice".into());
    }
    Ok(sides as i64)
}

pub(crate) fn defended(
    face: i64,
    bonus: i64,
    against: i64,
    previous: i64,
    amount: i64,
) -> Result<(i64, bool), String> {
    let defence = previous.checked_add(amount).ok_or("Defence overflow")?;
    let attack = i128::from(face) + i128::from(bonus);
    let threshold = i128::from(against) + i128::from(defence);
    Ok((defence, attack >= threshold))
}

/// Best matching set whose face (height) meets `min_height`.
///
/// Width is how many dice share that face (at least 2). Height is the face.
/// When several sets qualify, the widest wins, then the tallest. No set returns
/// `None`.
pub fn matching_set(faces: &[i64], min_height: i64) -> Option<(i64, i64)> {
    let mut counts = std::collections::BTreeMap::<i64, i64>::new();
    for &face in faces {
        *counts.entry(face).or_insert(0) += 1;
    }
    let mut found: Vec<(i64, i64)> = counts
        .into_iter()
        .filter(|(_, width)| *width >= 2)
        .filter(|(height, _)| *height >= min_height)
        .map(|(height, width)| (width, height))
        .collect();
    found.sort_by(|left, right| right.0.cmp(&left.0).then(right.1.cmp(&left.1)));
    found.into_iter().next()
}

/// `total - against`, or an error when the subtraction overflows.
pub fn margin(total: i64, against: i64) -> Result<i64, String> {
    total
        .checked_sub(against)
        .ok_or_else(|| "Margin overflow".to_string())
}

/// A check succeeds when its margin is zero or positive.
pub fn succeeds(margin: i64) -> bool {
    margin >= 0
}

/// `left` compared with `right` under the authoring relation.
pub fn holds(op: Rel, left: i64, right: i64) -> bool {
    match op {
        Rel::Eq => left == right,
        Rel::Gt => left > right,
        Rel::Lt => left < right,
        Rel::Gte => left >= right,
        Rel::Lte => left <= right,
    }
}

/// `left + right`, or `None` when the addition overflows.
pub fn checked_add(left: i64, right: i64) -> Option<i64> {
    left.checked_add(right)
}

/// A payment fits when `have - need` does not pass below `low`.
pub fn can_afford(have: i64, need: i64, low: i64) -> bool {
    have.checked_sub(need).is_some_and(|left| left >= low)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_succeeds_at_the_target_and_fails_one_below() {
        assert_eq!(margin(15, 15).unwrap(), 0);
        assert!(succeeds(margin(15, 15).unwrap()));
        assert_eq!(margin(14, 15).unwrap(), -1);
        assert!(!succeeds(margin(14, 15).unwrap()));
        assert!(margin(i64::MIN, 1).is_err());
    }

    #[test]
    fn a_payment_and_a_modifier_use_the_same_bounds_as_a_check() {
        assert!(holds(Rel::Gte, 3, 1));
        assert!(!holds(Rel::Gte, 0, 1));
        assert_eq!(checked_add(10, 1), Some(11));
        assert_eq!(checked_add(i64::MAX, 1), None);
        assert!(can_afford(3, 1, 0));
        assert!(!can_afford(3, 4, 0));
        assert!(!can_afford(i64::MIN, 1, i64::MIN));
    }

    #[test]
    fn a_matching_set_picks_width_then_height_at_the_difficulty() {
        assert_eq!(matching_set(&[7, 7, 7, 2, 9], 5), Some((3, 7)));
        assert_eq!(matching_set(&[2, 2, 2, 9], 5), None);
        assert_eq!(matching_set(&[2, 2, 2, 7, 7], 5), Some((2, 7)));
        assert_eq!(matching_set(&[6, 3, 7, 1], 0), None);
        assert_eq!(matching_set(&[2, 9, 2, 6], 0), Some((2, 2)));
    }
}
