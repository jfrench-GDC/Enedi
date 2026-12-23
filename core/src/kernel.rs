//! Atomic resolution of validated resource, track and card actions.
//! Participants have already been filtered by the host's scene and seat view.
use serde_json::{json, Value};
type Result<T> = std::result::Result<T, String>;

fn rows(v: &Value) -> impl Iterator<Item = &Value> {
    v.as_array().into_iter().flatten()
}
fn amount(v: &Value) -> Result<i64> {
    v.as_i64().ok_or_else(|| "Invalid amount".into())
}
fn key(v: &Value) -> Result<&str> {
    v.as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| "Missing identifier".into())
}
fn definition<'a>(values: &'a Value, id: &str) -> Result<&'a Value> {
    rows(values)
        .find(|x| x["id"] == id)
        .ok_or_else(|| "Unknown definition".into())
}
fn validate(spec: &Value, state: &Value, id: &str) -> Result<()> {
    for (section, field) in [("resources", "balances"), ("tracks", "tracks")] {
        if let Some(limits) = spec.get(section) {
            let values = state[field][id]
                .as_object()
                .ok_or("Target is not available")?;
            if values.len() != rows(limits).count() {
                return Err("Target is not available".into());
            }
            for row in rows(limits) {
                let n = amount(&state[field][id][key(&row["id"])?])?;
                if !(0..=amount(&row["maximum"])?).contains(&n) {
                    return Err("Target is not available".into());
                }
            }
        }
    }
    if let Some(cards) = spec.get("card_struggle") {
        let mut seen = std::collections::BTreeSet::new();
        for card in state["hands"][id]
            .as_array()
            .ok_or("Target is not available")?
        {
            let name = key(card)?;
            if !seen.insert(name) {
                return Err("Invalid hand".into());
            }
            definition(&cards["cards"], name)?;
        }
    }
    Ok(())
}
/// Sparse pools omit exhausted symbols. Persistent sheets keep zero balances.
pub(crate) fn pay(balances: &mut Value, costs: &Value, sparse: bool) -> Result<Vec<String>> {
    let costs = costs.as_object().ok_or("Missing costs")?;
    let mut missing = Vec::new();
    let mut debits = Vec::new();
    for (id, cost) in costs {
        let pay = amount(cost)?;
        let before = match balances.get(id) {
            Some(n) => amount(n)?,
            None if sparse => 0,
            None => return Err("Missing balance".into()),
        };
        if id.trim().is_empty() || pay < 0 || before < 0 {
            return Err("Invalid payment".into());
        }
        if before < pay {
            missing.push(format!("{id} x{}", pay - before));
        } else {
            debits.push((id, before - pay));
        }
    }
    if missing.is_empty() && !debits.is_empty() {
        let pool = balances.as_object_mut().ok_or("Invalid balances")?;
        for (id, remaining) in debits {
            if sparse && remaining == 0 {
                pool.remove(id);
            } else {
                pool.insert(id.clone(), json!(remaining));
            }
        }
    }
    Ok(missing)
}

/// A named option must be affordable. Without a recognised preference use
/// the first affordable option in the authored order, as on historical pins.
pub(crate) fn select_payment(spec: &Value, pool: &Value, preference: &Value) -> Result<Value> {
    let binding = &spec["payment"];
    let rules = &spec["rules"];
    let options = rules[key(&binding["options"])?]
        .as_array()
        .filter(|values| !values.is_empty())
        .ok_or("Missing payment options")?;
    let price = amount(&rules[key(&binding["amount"])?])?;
    if price < 0 || !pool.is_object() {
        return Err("Invalid payment".into());
    }
    let mut labels = std::collections::BTreeSet::new();
    let mut choices = Vec::new();
    for option in options {
        let name = key(option)?;
        if name.trim() != name || !labels.insert(name.to_lowercase()) {
            return Err("Invalid payment option".into());
        }
        choices.push(name);
    }
    let requested = preference
        .as_str()
        .ok_or("Expected a payment option")?
        .trim()
        .to_lowercase();
    let selected = choices.iter().find(|name| name.to_lowercase() == requested);
    for name in &choices {
        if selected.is_some_and(|s| s != name) {
            continue;
        }
        let mut after = pool.clone();
        if pay(&mut after, &json!({(*name):price}), true)?.is_empty() {
            return Ok(json!({"resource":name, "amount":price, "pool":after}));
        }
    }
    let missing = choices
        .into_iter()
        .map(|name| format!("{name} x{price}"))
        .collect::<Vec<_>>();
    Ok(json!({"missing":missing}))
}

fn actions(spec: &Value) -> impl Iterator<Item = (&Value, Option<&Value>)> {
    let cards = &spec["card_struggle"]["cards"];
    rows(&spec["actions"])
        .map(|a| (a, None))
        .chain(rows(cards).flat_map(|card| rows(&card["plays"]).map(move |a| (a, Some(card)))))
}

// Both callers own a disposable copy. Discard it on any refusal.
fn charge(
    action: &Value,
    card: Option<&Value>,
    balances: &mut Value,
    hand: &mut Value,
) -> Result<()> {
    if let Some(card) = card {
        let hand = hand.as_array_mut().ok_or("Missing hand")?;
        let pos = hand
            .iter()
            .position(|id| *id == card["id"])
            .ok_or("Card is not in hand")?;
        hand.remove(pos);
    }
    if !pay(balances, &action["cost"], false)?.is_empty() {
        return Err("Not enough resources".into());
    }
    if let Some(card) = card {
        let icon = key(&action["icon"])?;
        if card["icons"].get(icon).map(amount).unwrap_or(Ok(0))? < amount(&action["icon_cost"])? {
            return Err("Not enough icons on card".into());
        }
    }
    Ok(())
}

/// Only the actor's holdings and availability of a legal target enter the offer.
pub fn offers(request: &str) -> Result<String> {
    let input: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let mut reasons = serde_json::Map::new();
    for (action, card) in actions(&input["spec"]) {
        let name = key(&action["id"])?;
        let reason = match charge(
            action,
            card,
            &mut input["balances"].clone(),
            &mut input["hand"].clone(),
        ) {
            Err(message) => message,
            Ok(())
                if (card.is_some() || action["target"] != "self")
                    && input["has_target"] != true =>
            {
                "No available target".to_string()
            }
            Ok(()) => String::new(),
        };
        reasons.insert(name.to_owned(), Value::String(reason));
    }
    Ok(Value::Object(reasons).to_string())
}

/// Return a stable permutation of configured moves. Unrelated actions keep
/// their original positions and the host retains the private payloads.
pub fn move_order(request: &str) -> Result<String> {
    let input: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let mut ranks = std::collections::BTreeMap::new();
    for (rank, row) in input["moves"]
        .as_array()
        .ok_or("Missing move order")?
        .iter()
        .enumerate()
    {
        if ranks.insert(key(&row["id"])?, rank).is_some() {
            return Err("Duplicate move".into());
        }
    }
    let batch = input["actions"].as_array().ok_or("Missing action batch")?;
    let mut indices: Vec<_> = (0..batch.len()).collect();
    let mut selected: Vec<_> = batch
        .iter()
        .enumerate()
        .filter_map(|(index, action)| ranks.get(action.as_str()?).map(|&rank| (rank, index)))
        .collect();
    let slots: Vec<_> = selected.iter().map(|&(_, index)| index).collect();
    selected.sort_unstable();
    for (slot, (_, index)) in slots.into_iter().zip(selected) {
        indices[slot] = index;
    }
    Ok(json!(indices).to_string())
}

/// Price a configured action from the acting sheet. The caller only installs
/// the returned changes after the rest of the move has succeeded.
pub(crate) fn move_payment(spec: &Value, sheet: &Value, action: &Value) -> Result<Value> {
    let id = key(action)?;
    let field = key(&spec["field"])?;
    let currency = key(&spec["currency"])?;
    let role_field = key(&spec["role_field"])?;
    let fallback = key(&spec["default_role"])?;
    let roles = spec["roles"].as_array().ok_or("Missing roles")?;
    if !roles.contains(&spec["default_role"]) || field == role_field {
        return Err("Invalid payment binding".into());
    }
    let supplied = sheet[role_field]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let role = if roles.iter().any(|r| r == &supplied) {
        supplied.as_str()
    } else {
        fallback
    };
    let mut reset = json!({});
    for (action, binding) in spec["used_fields"]
        .as_object()
        .ok_or("Missing discount markers")?
    {
        let marker = key(binding)?;
        if marker == field
            || marker == role_field
            || reset.get(marker).is_some()
            || !rows(&spec["moves"]).any(|row| row["id"] == *action)
            || sheet.get(marker).is_some_and(|value| !value.is_boolean())
        {
            return Err("Invalid discount marker".into());
        }
        reset[marker] = json!(false);
    }
    let mut matches = rows(&spec["moves"]).filter(|row| row["id"] == id);
    let row = matches.next().ok_or("Unknown move")?;
    if matches.next().is_some() || row["cost"].as_object().is_none_or(|c| c.len() != 1) {
        return Err("Invalid move definition".into());
    }
    let price = amount(&row["cost"][currency])?;
    let discount = row["discounts"]
        .get(role)
        .map(amount)
        .transpose()?
        .unwrap_or(0);
    if !(0..=price).contains(&discount) {
        return Err("Invalid discount".into());
    }
    let mut changes = json!({});
    let mut cost = price;
    if discount > 0 {
        let marker = key(&spec["used_fields"][id])?;
        if sheet[marker] != true {
            cost -= discount;
            changes[marker] = json!(true);
        }
    }
    let balance = sheet.get(field).map(amount).transpose()?.unwrap_or(0);
    let mut pool = json!({(field):balance});
    if !pay(&mut pool, &json!({(field):cost}), false)?.is_empty() {
        return Err(format!("needs {cost} {currency} (has {balance})"));
    }
    if cost > 0 {
        changes[field] = pool[field].clone();
    }
    Ok(json!({"cost":cost, "balance":pool[field], "role":role, "changes":changes, "reset":reset}))
}

pub(crate) fn apply(request: &Value) -> Result<Value> {
    let spec = &request["spec"];
    let name = key(&request["action"])?;
    let actor = key(&request["actor"])?;
    let target = key(&request["target"])?;
    let cards = &spec["card_struggle"]["cards"];
    let (action, card) = actions(spec)
        .find(|(a, _)| a["id"] == name)
        .ok_or("Unknown action")?;
    let personal = card.is_none() && action["target"] == "self";
    if personal && actor != target {
        return Err("This action targets yourself".into());
    }
    if !personal && actor == target {
        return Err("Choose another actor".into());
    }
    let mut after = request["state"].clone();
    validate(spec, &after, actor)?;
    validate(spec, &after, target)?;
    let mut hand = after["hands"][actor].clone();
    charge(action, card, &mut after["balances"][actor], &mut hand)?;
    if card.is_some() {
        after["hands"][actor] = hand;
    }
    let mut out = json!({"action":name,"target":target,"roll":null});
    let effect = if let Some(card) = card {
        let icon = key(&action["icon"])?;
        let icons = |c: &Value| c["icons"].get(icon).map(amount).unwrap_or(Ok(0));
        let strength = icons(card)?;
        let mut opposition = 0i64;
        for id in rows(&after["hands"][target]) {
            opposition = opposition
                .checked_add(icons(definition(cards, key(id)?)?)?)
                .ok_or("Icon overflow")?;
        }
        let (branch, label) = match strength.cmp(&opposition) {
            std::cmp::Ordering::Greater => ("win", "Win"),
            std::cmp::Ordering::Equal => ("tie", "Tie"),
            std::cmp::Ordering::Less => ("loss", "Loss"),
        };
        out["struggle"] = json!({"card":card["id"],"icon":icon,"icon_cost":action["icon_cost"],"strength":strength,"opposition":opposition});
        out["outcome"] = json!({"id":branch,"label":label});
        &action[branch]
    } else if let Some(roll) = action.get("roll") {
        let sides = amount(&roll["sides"])?;
        if !(2..=1000).contains(&sides) {
            return Err("Invalid action dice".into());
        }
        let Some(draw) = request.get("face") else {
            return Ok(json!({"status":"waiting_roll","sides":sides}));
        };
        let face = amount(draw)?;
        if !(1..=sides).contains(&face) {
            return Err("Invalid die face".into());
        }
        out["roll"] = json!(face);
        if let Some(bands) = roll.get("outcomes") {
            let row = rows(bands)
                .find(|row| {
                    row["min"].as_i64().is_some_and(|n| n <= face)
                        && row["max"].as_i64().is_some_and(|n| n >= face)
                })
                .ok_or("Missing outcome")?;
            out["outcome"] = json!({"id":row["id"],"label":row["label"]});
            &row["effect"]
        } else {
            let hit = face >= amount(&roll["threshold"])?;
            out["hit"] = json!(hit);
            &action[if hit { "hit" } else { "miss" }]
        }
    } else {
        out["hit"] = json!(true);
        &action["hit"]
    };
    let binding = match effect["kind"].as_str() {
        Some("adjust") => Some(("resources", "balances", "resource")),
        Some("adjust_track") => Some(("tracks", "tracks", "track")),
        Some("none") => None,
        None if effect.is_null() => None,
        _ => return Err("Unsupported effect".into()),
    };
    if let Some((section, field, key_name)) = binding {
        let id = key(&effect[key_name])?;
        let limit = amount(&definition(&spec[section], id)?["maximum"])?;
        let value = &mut after[field][target][id];
        *value = json!(amount(value)?
            .checked_add(amount(&effect["amount"])?)
            .ok_or("Balance overflow")?
            .clamp(0, limit));
    }
    for field in ["balances", "tracks", "hands"] {
        if let Some(values) = after.get(field) {
            out[field] = values.clone();
        }
    }
    Ok(out)
}
pub fn resolve(request: &str) -> Result<String> {
    let input = serde_json::from_str(request).map_err(|e| e.to_string())?;
    Ok(apply(&input)?.to_string())
}
