//! The written procedures of a dice pool game, with an author's own numbers.
//!
//! The host holds them as its own rulebook writes them. The dice, the
//! attributes, what each verb costs and what the dark does are the author's.

use serde_json::{json, Value};

use super::light::Tables;
use super::pool;
use super::value::*;

/// `held` as this `profile` would write it.
pub(super) fn document(held: &Value, profile: &Value) -> Value {
    let rules = &profile["rules"];
    let number = |key: &str, usual: i64| match whole(&rules[key]) {
        0 => usual,
        own => own,
    };
    let names = |value: &Value| -> Vec<String> {
        rows(value)
            .iter()
            .map(raw_text)
            .filter(|name| !name.trim().is_empty())
            .collect()
    };
    let attributes = if truthy(&rules["attributes"]) {
        names(&rules["attributes"])
    } else {
        names(&profile["attributes"])
    };
    let mut out = held.clone();
    let dice = dice(
        profile,
        number("face_cap", 1).max(1),
        number("die_sides", 4).max(2),
    );
    let first = dice[0]["id"].clone();
    out["dice"] = json!(dice);

    if let Some(resources) = out["resources"].as_array_mut() {
        // The attributes of the held rules come last, named for themselves.
        resources.retain(|row| row["id"] != row["label"]);
        resources.extend(attributes.iter().map(|name| {
            json!({"id": name, "label": name, "min": 0, "max": 99,
                "initial": 0, "owner": "personal"})
        }));
    }

    let mut fists = names(&rules["fist_attributes"]);
    fists.retain(|name| attributes.is_empty() || attributes.contains(name));
    if fists.is_empty() {
        fists = attributes.iter().take(2).cloned().collect();
    }
    let strikes = fists.iter().map(|name| {
        json!({"id": format!("strike_{}", name.to_lowercase()),
            "label": format!("Strike with {name}"), "actor": "self",
            "steps": [{"op": "strike", "attribute": name,
                "damage": number("fist_damage", 1).max(1), "ac": 10,
                "cost": number("fist_cost", 1).max(1), "sides": 20,
                "auto_hit": number("crit_natural", 20),
                "auto_miss": number("fumble_natural", 1)}],
            "inputs": [], "outputs": [], "player_action": true})
    });
    let rungs = Tables::of(profile).rungs();
    let price = price(&rules["recall_cost"], &attributes);
    if let Some(list) = out["procedures"].as_array_mut() {
        list.retain(|row| !text(&row["id"]).starts_with("strike_"));
        let after = list.iter().position(|row| row["id"] == "change_face");
        let after = after.map_or(list.len(), |at| at + 1);
        list.splice(after..after, strikes);
        for row in list {
            match text(&row["id"]).as_str() {
                "change_face" => {
                    row["steps"][0]["die"] = first.clone();
                    row["steps"][0]["attribute"] =
                        json!(attributes.first().map_or("face", String::as_str));
                }
                "study_mark" | "recall_mark" | "react" | "play_card" | "play_card_plain" => {
                    match &price {
                        Some(price) => row["cost"] = json!([price]),
                        None => drop_key(row, "cost"),
                    }
                }
                "charge_sanity" => tolls(&mut row["steps"], &rungs),
                _ => {}
            }
        }
    }

    if let Some(values) = out["values"].as_array_mut() {
        let after = values.iter().position(|row| row["id"] == "light_total");
        let after = after.map_or(values.len(), |at| at + 1);
        values
            .retain(|row| !text(&row["id"]).starts_with("sanity_") || row["id"] == "sanity_delta");
        values.splice(
            after..after,
            rungs.iter().map(|rung| {
                json!({"id": rung.id(), "label": format!("{} toll", capitalised(&rung.name.to_lowercase())),
                    "type": "number", "initial": rung.toll})
            }),
        );
        for (key, usual) in [
            ("crit_natural", 20),
            ("fumble_natural", 1),
            ("crit_multiplier", 2),
        ] {
            if let Some(row) = values.iter_mut().find(|row| row["id"] == key) {
                row["initial"] = json!(number(key, usual));
            }
        }
    }
    out
}

/// The bargain this game's rules offer, if they name who keeps it and for what.
pub(super) fn bargain(rules: &Value) -> Option<Value> {
    let nested = &rules["bargain"];
    let said = |key: &str| {
        let own = &rules[format!("bargain_{key}")];
        json!(text(if truthy(own) { own } else { &nested[key] }))
    };
    let facts = match &rules["bargain_facts"] {
        own @ Value::Array(_) => own,
        _ => &nested["facts"],
    };
    let facts: Vec<String> = rows(facts)
        .iter()
        .map(raw_text)
        .filter(|fact| !fact.trim().is_empty())
        .collect();
    let seed = match &rules["bargain_seed"] {
        Value::Null => &nested["seed"],
        own => own,
    };
    let held = json!({"npc": said("npc"), "item": said("item"), "die": said("die"),
        "seed": whole(seed), "facts": facts, "objective": said("objective"), "text": said("text")});
    (truthy(&held["npc"]) && truthy(&held["item"])).then_some(held)
}

/// The dice a new character starts with, and the one a bargain adds.
fn dice(profile: &Value, cap: i64, sides: i64) -> Vec<Value> {
    let blank = || json!(vec![json!({}); sides as usize]);
    let mut out: Vec<Value> = rows(&profile["starter_party"][0]["dice"])
        .iter()
        .filter(|row| truthy(&row["id"]))
        .map(|row| {
            let mut faces: Vec<Value> = rows(&row["faces"]).iter().map(pool::face).collect();
            faces.resize(sides as usize, json!({}));
            json!({"id": raw_text(&row["id"]), "cap": cap, "faces": faces})
        })
        .collect();
    if out.is_empty() {
        out.push(json!({"id": "iron", "cap": cap, "faces": blank()}));
    }
    let bargain = text(&profile["rules"]["bargain_die"]);
    if !bargain.is_empty() && !out.iter().any(|row| row["id"] == bargain.as_str()) {
        out.push(json!({"id": bargain, "cap": cap, "faces": blank()}));
    }
    out
}

/// What a verb costs until the card or the mark in play says otherwise.
fn price(recall: &Value, attributes: &[String]) -> Option<Value> {
    if let Some((name, amount)) = recall.as_object().and_then(|map| map.iter().next()) {
        if attributes.is_empty() || attributes.contains(name) {
            return Some(json!({"resource": name, "amount": whole(amount).max(1)}));
        }
    }
    let first = attributes.first()?;
    Some(json!({"resource": first, "amount": 1}))
}

/// Read the toll off this world's own ladder of light.
fn tolls(steps: &mut Value, rungs: &[super::light::Rung]) {
    let set = |id: String| {
        json!({"op": "set", "name": "toll", "type": "number",
            "value": {"ref": format!("value.{id}")}})
    };
    let Some(list) = steps.as_array_mut() else {
        return;
    };
    let Some(start) = list.iter().position(|step| step["name"] == "toll") else {
        return;
    };
    let ladder = list[start + 1..]
        .iter()
        .take_while(|step| step["op"] == "branch" && step["when"]["calc"] == "lte")
        .count();
    let own = std::iter::once(set(rungs[1.min(rungs.len() - 1)].id())).chain(
        rungs.iter().skip(1).map(|rung| {
            json!({"op": "branch", "when": {"calc": "lte", "of": [
                {"ref": "reading"}, {"lit": rung.light}]}, "then": [set(rung.id())]})
        }),
    );
    list.splice(start..=start + ladder, own);
}
