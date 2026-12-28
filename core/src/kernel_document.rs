//! A pool, spend and card book written as numbers (`kernels` in the ruleset
//! file) becomes the procedure document a table plays.

use serde_json::{json, Map, Value};

const HOST: &str = "pool_spend_roll";
const HAND: &str = "hand";
const SPENT: &str = "spent";

/// The procedures of a ruleset book that has numbers in place of procedures.
pub fn compile(book: &Value) -> Option<Value> {
    let spec = book.get("kernels").filter(|spec| spec["host"] == HOST)?;
    let struggle = &spec["card_struggle"];
    let mut procedures: Vec<Value> = named(&spec["actions"]).map(action).collect();
    for card in named(&struggle["cards"]) {
        procedures.extend(named(&card["plays"]).map(|play| card_play(card, play)));
    }
    if procedures.is_empty() {
        return None;
    }
    let mut document = json!({
        "version": 1,
        "revision": format!("kernel-{}", book["id"].as_str().unwrap_or("rules")),
        "procedures": procedures,
    });
    for kind in ["resources", "tracks"] {
        let rows: Vec<Value> = named(&spec[kind]).map(balance).collect();
        if !rows.is_empty() {
            document[kind] = json!(rows);
        }
    }
    if struggle.is_object() {
        document["zones"] = json!([
            {"id": HAND, "initial": list(&struggle["hand"]), "owner": "personal",
             "visibility": "owner", "opposed_icons": list(&struggle["icons"])},
            {"id": SPENT, "initial": [], "owner": "personal", "visibility": "owner"},
        ]);
        document["cards"] = named(&struggle["cards"])
            .map(|card| json!({"id": card["id"], "label": label(card), "icons": map(&card["icons"])}))
            .collect();
    }
    Some(document)
}

/// Deal everyone in the scenario their first hand. The players hold one, and
/// whoever they meet holds the opposition's.
pub fn deal(document: &mut Value, book: &Value, scenario: &Value) {
    let struggle = &book["kernels"]["card_struggle"];
    let hand = list(&struggle["hand"]);
    let opposed = Some(list(&struggle["opposition_hand"]))
        .filter(|cards| !cards.is_empty())
        .unwrap_or_else(|| hand.clone());
    let mut starts = Map::new();
    for (kind, cards) in [("npcs", &opposed), ("enemies", &opposed), ("party", &hand)] {
        for person in scenario[kind].as_array().into_iter().flatten() {
            let id = person["id"].as_str().or(person["name"].as_str());
            if let Some(id) = id.filter(|id| !id.is_empty()) {
                starts.insert(id.into(), json!(cards));
            }
        }
    }
    if starts.is_empty() {
        return;
    }
    let zones = document.get_mut("zones").and_then(Value::as_array_mut);
    for zone in zones.into_iter().flatten() {
        let opposed = zone["opposed_icons"]
            .as_array()
            .is_some_and(|icons| !icons.is_empty());
        if opposed && zone.get("starts").is_none() {
            zone["starts"] = Value::Object(starts.clone());
        }
    }
}

fn named(rows: &Value) -> impl Iterator<Item = &Value> {
    let rows = rows.as_array().into_iter().flatten();
    rows.filter(|row| row["id"].as_str().is_some_and(|id| !id.is_empty()))
}

fn list(value: &Value) -> Vec<Value> {
    value.as_array().cloned().unwrap_or_default()
}

fn map(value: &Value) -> Value {
    json!(value.as_object().cloned().unwrap_or_default())
}

fn label(row: &Value) -> &Value {
    match row["label"].as_str() {
        Some(label) if !label.is_empty() => &row["label"],
        _ => &row["id"],
    }
}

fn number(value: &Value, or: i64) -> i64 {
    value.as_i64().filter(|number| *number != 0).unwrap_or(or)
}

fn balance(row: &Value) -> Value {
    json!({
        "id": row["id"], "label": label(row), "min": 0, "max": number(&row["maximum"], 1),
        "initial": number(&row["initial"], 0), "owner": "personal", "other_write": true,
    })
}

fn effect(effect: &Value, other: bool) -> Vec<Value> {
    let (op, field) = match effect["kind"].as_str() {
        Some("adjust") => ("adjust", "resource"),
        Some("adjust_track") => ("advance", "track"),
        _ => return Vec::new(),
    };
    let mut step = json!({"op": op, "amount": {"lit": number(&effect["amount"], 0)}});
    step[field] = effect[field].clone();
    if other {
        step["target"] = json!("other");
    }
    vec![step]
}

fn procedure(row: &Value, steps: Vec<Value>, outputs: Value, other: bool) -> Value {
    let mut out = json!({
        "id": row["id"], "label": label(row), "actor": "self", "steps": steps,
        "inputs": [], "outputs": outputs, "player_action": true,
    });
    let price: Vec<Value> = (row["cost"].as_object().into_iter().flatten())
        .filter(|(_, amount)| number(amount, 0) > 0)
        .map(|(resource, amount)| json!({"resource": resource, "amount": amount}))
        .collect();
    if !price.is_empty() {
        out["cost"] = json!(price);
    }
    if other {
        out["target"] = json!("other_actor");
    }
    out
}

fn action(row: &Value) -> Value {
    let other = row["target"] == "actor";
    let roll = &row["roll"];
    let sum = json!({"read": "die", "reading": "sum"});
    let mut outputs = json!([]);
    let steps = if let Some(outcomes) = roll["outcomes"].as_array() {
        let mut steps = vec![json!({"op": "roll", "as": "die", "count": {"lit": 1},
            "sides": number(&roll["sides"], 6), "mode": "sum"})];
        steps.extend(outcomes.iter().map(|outcome| {
            json!({
                "op": "branch",
                "when": {"all": [
                    {"calc": "gte", "of": [sum, {"lit": number(&outcome["min"], 1)}]},
                    {"calc": "lte", "of": [sum, {"lit": number(&outcome["max"], 1)}]},
                ]},
                "then": effect(&outcome["effect"], other),
            })
        }));
        steps
    } else if roll.is_object() {
        outputs = json!([{"name": "success", "type": "boolean"}]);
        let mut steps = vec![
            json!({"op": "roll", "as": "die", "count": {"lit": 1},
                "sides": number(&roll["sides"], 20), "mode": "sum",
                "against": {"lit": number(&roll["threshold"], 1)}}),
            json!({"op": "set", "name": "success", "type": "boolean",
                "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}}),
        ];
        let (hit, miss) = (effect(&row["hit"], other), effect(&row["miss"], other));
        if !(hit.is_empty() && miss.is_empty()) {
            steps.push(
                json!({"op": "branch", "when": {"ref": "success"}, "then": hit, "else": miss}),
            );
        }
        steps
    } else {
        Some(effect(&row["hit"], other))
            .filter(|steps| !steps.is_empty())
            .unwrap_or_else(|| {
                vec![json!({"op": "set", "name": "done", "type": "number", "value": {"lit": 1}})]
            })
    };
    procedure(row, steps, outputs, other)
}

/// Playing a card spends it, then sets one of its icons against the same icon
/// in the hand of whoever it is played at.
fn card_play(card: &Value, play: &Value) -> Value {
    let id = card["id"].as_str().unwrap_or("");
    let icon = play["icon"].as_str().unwrap_or("");
    let own = json!({"ref": format!("card.{id}"), "reading": "icons", "at": {"lit": icon}});
    let theirs =
        json!({"ref": format!("aim.zone.{HAND}"), "reading": "icons", "at": {"lit": icon}});
    let mut steps = vec![
        json!({"op": "move", "card": id, "from": HAND, "to": SPENT}),
        json!({"op": "compare", "as": "margin", "left": own, "right": theirs}),
    ];
    let ends = [("win", "gt"), ("tie", "eq"), ("loss", "lt")];
    steps.extend(ends.iter().map(|(name, calc)| {
        json!({"op": "set", "name": name, "type": "boolean",
            "value": {"calc": calc, "of": [{"ref": "margin"}, {"lit": 0}]}})
    }));
    steps.extend(ends.iter().map(|(name, _)| {
        json!({"op": "branch", "when": {"ref": name}, "then": effect(&play[*name], true)})
    }));
    let outputs = json!([
        {"name": "margin", "type": "number"}, {"name": "win", "type": "boolean"},
        {"name": "tie", "type": "boolean"}, {"name": "loss", "type": "boolean"},
    ]);
    let mut out = procedure(play, steps, outputs, true);
    out["available"] = json!({"calc": "gte", "of": [own, {"lit": number(&play["icon_cost"], 1)}]});
    out
}
