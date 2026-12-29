//! Canonical seated state and the replay verdict.
//!
//! [`traverse`] owns the action-log walk. The host supplies each apply result;
//! Rust loads the log shape, steps in seq order, and returns the verdict.
use serde_json::{json, Map, Value};

pub fn compare_state(left: &str, right: &str) -> Result<String, String> {
    let left: Value = serde_json::from_str(left).map_err(|err| err.to_string())?;
    let right: Value = serde_json::from_str(right).map_err(|err| err.to_string())?;
    Ok(json!({ "same": left == right }).to_string())
}

pub fn fingerprint(snapshot: &str) -> Result<String, String> {
    let snapshot: Value = serde_json::from_str(snapshot).map_err(|err| err.to_string())?;
    Ok(fingerprint_of(&snapshot).to_string())
}

pub(crate) fn fingerprint_of(snapshot: &Value) -> Value {
    let state = snapshot.get("state").cloned().unwrap_or(json!({}));
    json!({
        "values": or_empty_object(state.get("values")),
        "done_procs": or_empty_array(state.get("done_procs")),
        "conditions": or_empty_array(state.get("conditions")),
        "effects": or_empty_array(state.get("effects")),
        "zones": or_empty_object(state.get("zones")),
        "fired": or_empty_array(state.get("fired")),
        "unlocked": or_empty_array(state.get("unlocked")),
        "ended": or_empty_array(state.get("ended")),
        "revealed": or_empty_object(state.get("revealed")),
        "executor": state.get("executor").cloned().unwrap_or(Value::Null),
        "pending": pending_view(state.get("pending")),
        "inventories": named_lists(snapshot.get("inventories"), "items"),
        "entities": entities_of(snapshot.get("entities")),
        "offers": offers_of(snapshot.get("offers")),
        "seats": seats_of(snapshot.get("seat_source")),
        "rolls": or_empty_array(snapshot.get("rolls")),
        "facts": facts_of(snapshot.get("facts")),
    })
}

pub fn replay_step(step: &str) -> Result<String, String> {
    let step: Value = serde_json::from_str(step).map_err(|err| err.to_string())?;
    let mut divergences = Vec::new();
    let seq = step.get("seq").cloned().unwrap_or(Value::Null);
    let spec = step.get("spec").cloned().unwrap_or(Value::Null);
    let expect_ok = step
        .get("expect_ok")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    if let Some(error) = step.get("error").and_then(Value::as_str) {
        if expect_ok {
            divergences.push(json!({
                "seq": seq,
                "note": format!("expected success but failed: {error}"),
                "spec": spec,
            }));
        }
    } else if step.get("succeeded_unexpectedly") == Some(&json!(true)) {
        divergences.push(json!({
            "seq": seq,
            "note": "expected failure but action succeeded",
            "spec": spec,
        }));
    }
    let recorded = step.get("recorded").cloned().unwrap_or(Value::Null);
    let actual = step.get("actual").cloned().unwrap_or(Value::Null);
    let actual = rolls_since(actual, &recorded);
    if step.get("seated") == Some(&json!(true)) && !recorded.is_null() && actual != recorded {
        divergences.push(json!({
            "seq": seq,
            "note": "seated state diverged after this command",
        }));
    }
    Ok(json!({ "divergences": divergences }).to_string())
}

/// A live table keeps only the rolls each step made, and how many came before
/// them. Earlier rolls are in earlier rows, and the close compares every roll.
pub(crate) fn rolls_since(mut actual: Value, recorded: &Value) -> Value {
    let Some(before) = recorded.get("rolls_before").and_then(Value::as_u64) else {
        return actual;
    };
    if let Some(rolls) = actual.get_mut("rolls").and_then(Value::as_array_mut) {
        let before = usize::try_from(before).unwrap_or(usize::MAX);
        rolls.drain(..before.min(rolls.len()));
        actual["rolls_before"] = json!(before);
    }
    actual
}

pub fn replay_close(body: &str) -> Result<String, String> {
    let body: Value = serde_json::from_str(body).map_err(|err| err.to_string())?;
    Ok(close_value(&body).to_string())
}

/// Walk recorded steps. Each entry in `steps` is one apply result from the host:
/// `{seq, spec, expect_ok, error, succeeded_unexpectedly, seated, actual, recorded}`.
/// `close` carries final location/status fingerprints for [`replay_close`].
pub fn traverse(steps: &str, close: &str) -> Result<String, String> {
    let steps: Value = serde_json::from_str(steps).map_err(|err| err.to_string())?;
    let close: Value = serde_json::from_str(close).map_err(|err| err.to_string())?;
    let rows = steps
        .as_array()
        .ok_or_else(|| "replay steps must be an array".to_string())?;
    let mut divergences = Vec::new();
    for row in rows {
        let step = replay_step(&row.to_string())?;
        let step: Value = serde_json::from_str(&step).map_err(|err| err.to_string())?;
        if let Some(rows) = step.get("divergences").and_then(Value::as_array) {
            divergences.extend(rows.iter().cloned());
        }
    }
    let mut body = close.clone();
    if let Some(map) = body.as_object_mut() {
        map.insert("divergences".into(), Value::Array(divergences));
    }
    Ok(close_value(&body).to_string())
}

fn close_value(body: &Value) -> Value {
    let mut divergences = body
        .get("divergences")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let final_location = body.get("final_location").cloned().unwrap_or(Value::Null);
    let expected_location = body
        .get("expected_location")
        .cloned()
        .unwrap_or(Value::Null);
    let mut ok = final_location == expected_location && divergences.is_empty();
    if final_location != expected_location {
        divergences.push(json!({
            "note": format!("location {final_location} != recorded {expected_location}"),
        }));
    }
    let actual = body.get("actual").cloned().unwrap_or(Value::Null);
    let recorded = body.get("recorded").cloned().unwrap_or(Value::Null);
    if body.get("seated") == Some(&json!(true)) && actual != recorded {
        ok = false;
        divergences.push(json!({ "note": "seated state diverged" }));
    }
    json!({
        "ok": ok,
        "reason": if ok { Value::Null } else { json!("diverged") },
        "final_location": final_location,
        "expected_location": expected_location,
        "status": body.get("status").cloned().unwrap_or(Value::Null),
        "divergences": divergences,
    })
}

fn pending_view(pending: Option<&Value>) -> Value {
    let Some(pending) = pending.filter(|value| value.is_object()) else {
        return Value::Null;
    };
    let session = pending.get("session").cloned().unwrap_or(json!({}));
    let pause = session.get("pause").cloned().unwrap_or(json!({}));
    json!({
        "actor": pending.get("actor").cloned().unwrap_or(Value::Null),
        "name": pending.get("name").cloned().unwrap_or(Value::Null),
        "draws": or_empty_array(pending.get("draws")),
        "kind": pause.get("kind").cloned().unwrap_or(Value::Null),
        "prompt": pause.get("prompt").cloned().unwrap_or(Value::Null),
        "participant": pause.get("participant").cloned().unwrap_or(Value::Null),
        "automation": pause.get("automation").cloned().unwrap_or(Value::Null),
        "options": pause.get("options").cloned().unwrap_or(Value::Null),
        "projection": or_empty_array(session.get("projection")),
    })
}

fn offers_of(offers: Option<&Value>) -> Value {
    let Some(offers) = offers.and_then(Value::as_object) else {
        return json!({});
    };
    let mut canonical = Map::new();
    let mut ids: Vec<&String> = offers.keys().collect();
    ids.sort();
    for id in ids {
        let view = &offers[id];
        let actions = view
            .get("actions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| {
                json!({
                    "id": offer_id(row.get("id").and_then(Value::as_str).unwrap_or("")),
                    "blocked": row.get("blocked").and_then(Value::as_str).unwrap_or(""),
                })
            })
            .collect::<Vec<_>>();
        canonical.insert(
            id.clone(),
            json!({
                "waiting": view.get("waiting").and_then(Value::as_str).unwrap_or(""),
                "actions": actions,
                "resources": or_empty_array(view.get("resources")),
                "tracks": or_empty_array(view.get("tracks")),
            }),
        );
    }
    Value::Object(canonical)
}

fn offer_id(action_id: &str) -> String {
    let Some((head, index)) = action_id.rsplit_once('-') else {
        return action_id.to_string();
    };
    if action_id.starts_with("answer-")
        && !index.is_empty()
        && index.chars().all(|ch| ch.is_ascii_digit())
    {
        return format!("answer-{index}");
    }
    let _ = head;
    action_id.to_string()
}

fn seats_of(source: Option<&Value>) -> Value {
    let Some(source) = source.filter(|value| value.is_object()) else {
        return json!({});
    };
    let session = source.get("session").cloned().unwrap_or(json!({}));
    if session.as_object().is_none_or(|map| map.is_empty()) {
        return json!({});
    }
    let result = json!({
        "session": session,
        "events": or_empty_array(source.get("events")),
        "outputs": or_empty_object(source.get("outputs")),
    });
    let mut people = source
        .get("people")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect::<Vec<_>>();
    people.sort();
    people.dedup();
    let mut seats = Map::new();
    for who in &people {
        seats.insert(who.clone(), seat_view(&result, who));
    }
    seats.insert("gm".into(), seat_view(&result, "gm"));
    Value::Object(seats)
}

fn seat_view(result: &Value, who: &str) -> Value {
    let session = result.get("session").cloned().unwrap_or(json!({}));
    let mut frames = session
        .get("projection")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    frames.extend(
        session
            .get("frames")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .cloned(),
    );
    let mut current = Map::new();
    for frame in frames {
        if let Some(locals) = frame.get("locals_meta").and_then(Value::as_object) {
            for (name, meta) in locals {
                current.insert(name.clone(), meta.clone());
            }
        }
    }
    let mut hidden = Vec::new();
    let mut visible = Map::new();
    for (name, meta) in &current {
        if can_see(meta, who) {
            visible.insert(
                name.clone(),
                meta.get("value").cloned().unwrap_or(Value::Null),
            );
        } else {
            hidden.push(json!(name));
        }
    }
    let events = result
        .get("events")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|event| {
            can_see(
                &json!({
                    "visibility": event.get("visibility").cloned().unwrap_or(json!("public")),
                    "owner": event.get("owner").cloned().unwrap_or(Value::Null),
                    "selected": or_empty_array(event.get("selected")),
                }),
                who,
            )
        })
        .map(|event| {
            let mut copy = event.clone();
            if let Some(map) = copy.as_object_mut() {
                map.remove("session");
            }
            copy
        })
        .collect::<Vec<_>>();
    let outputs = result
        .get("outputs")
        .and_then(Value::as_object)
        .map(|outputs| {
            outputs
                .iter()
                .filter(|(key, _)| !hidden.iter().any(|name| name.as_str() == Some(key)))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<Map<_, _>>()
        })
        .unwrap_or_default();
    json!({
        "status": Value::Null,
        "events": events,
        "outputs": outputs,
        "values": visible,
        "hidden": hidden,
        "who": who,
    })
}

fn can_see(meta: &Value, who: &str) -> bool {
    if who == "gm" {
        return true;
    }
    match meta
        .get("visibility")
        .and_then(Value::as_str)
        .unwrap_or("public")
    {
        "public" => true,
        "gm" => false,
        "owner" => meta.get("owner").and_then(Value::as_str) == Some(who),
        "selected" => meta
            .get("selected")
            .and_then(Value::as_array)
            .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(who))),
        _ => false,
    }
}

fn entities_of(entities: Option<&Value>) -> Value {
    let Some(rows) = entities.and_then(Value::as_array) else {
        return json!({});
    };
    let mut ordered = rows
        .iter()
        .filter(|row| row.get("id").and_then(Value::as_str).is_some())
        .collect::<Vec<_>>();
    ordered.sort_by_key(|row| row.get("id").and_then(Value::as_str).unwrap_or(""));
    let mut map = Map::new();
    for row in ordered {
        let id = row.get("id").and_then(Value::as_str).unwrap().to_string();
        map.insert(
            id,
            json!({
                "kind": row.get("kind").cloned().unwrap_or(Value::Null),
                "name": row.get("name").cloned().unwrap_or(Value::Null),
                "data": row.get("data").cloned().unwrap_or(json!({})),
            }),
        );
    }
    Value::Object(map)
}

fn named_lists(rows: Option<&Value>, field: &str) -> Value {
    let Some(rows) = rows.and_then(Value::as_array) else {
        return json!({});
    };
    let mut ordered = rows
        .iter()
        .filter(|row| row.get("id").and_then(Value::as_str).is_some())
        .collect::<Vec<_>>();
    ordered.sort_by_key(|row| row.get("id").and_then(Value::as_str).unwrap_or(""));
    let mut map = Map::new();
    for row in ordered {
        let id = row.get("id").and_then(Value::as_str).unwrap().to_string();
        map.insert(id, or_empty_array(row.get(field)));
    }
    Value::Object(map)
}

fn facts_of(facts: Option<&Value>) -> Value {
    let Some(rows) = facts.and_then(Value::as_array) else {
        return json!([]);
    };
    let mut pairs = rows
        .iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?;
            let mut known = row
                .get("known_by")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            known.sort_by_key(|left| left.to_string());
            Some((id.to_string(), known))
        })
        .collect::<Vec<_>>();
    pairs.sort_by(|left, right| left.0.cmp(&right.0));
    Value::Array(
        pairs
            .into_iter()
            .map(|(id, known)| json!([id, known]))
            .collect(),
    )
}

fn or_empty_object(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Object(map)) => Value::Object(map.clone()),
        _ => json!({}),
    }
}

fn or_empty_array(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Array(rows)) => Value::Array(rows.clone()),
        _ => json!([]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_that_kept_only_its_own_rolls_still_answers_for_them() {
        let step = |rolls: Value, before: u64| {
            let step = json!({
                "seq": 2, "expect_ok": true, "seated": true,
                "actual": {"rolls": [{"total": 4}, {"total": 9}]},
                "recorded": {"rolls": rolls, "rolls_before": before},
            });
            let body: Value =
                serde_json::from_str(&replay_step(&step.to_string()).unwrap()).unwrap();
            body["divergences"].as_array().unwrap().len()
        };
        assert_eq!(step(json!([{"total": 9}]), 1), 0);
        assert_eq!(step(json!([{"total": 8}]), 1), 1);
        assert_eq!(step(json!([]), 1), 1);
        assert_eq!(step(json!([{"total": 9}]), 0), 1);
        assert_eq!(step(json!([]), 9), 0);
    }
}
