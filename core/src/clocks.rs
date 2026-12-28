//! The decisions inside an authored clock: which beats are due, how far a track
//! moves, and whether a beat's chance comes up. The host supplies the die and
//! copies the result.

use serde_json::{json, Value};

fn whole(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|n| n as i64)),
        Value::String(text) => text.trim().parse().ok(),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn decimal(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn op(beat: &Value) -> &str {
    ["op", "do"]
        .iter()
        .filter_map(|key| beat.get(key).and_then(Value::as_str))
        .find(|text| !text.is_empty())
        .unwrap_or("note")
}

fn after(beat: &Value) -> i64 {
    beat.get("after")
        .filter(|value| !value.is_null())
        .or_else(|| beat.get("after_round"))
        .map_or(0, |value| whole(Some(value)).unwrap_or(0))
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn marked(runtime: &Value, key: &str, name: &str) -> bool {
    rows(runtime, key)
        .iter()
        .any(|held| held.as_str() == Some(name))
}

/// Count one round and name every beat due on it. A delay moves the cast off,
/// and everything authored for that round or later.
fn schedule(request: &Value) -> Value {
    let runtime = &request["runtime"];
    let token = whole(runtime.get("token")).unwrap_or(0) + 1;
    let delay = whole(request.get("delay")).unwrap_or(0);
    let beats = rows(&request["clock"], "beats");
    let cast_at = beats
        .iter()
        .find(|beat| op(beat) == "cast_off")
        .map_or(0, after);
    let due: Vec<_> = beats
        .iter()
        .enumerate()
        .filter(|(_, beat)| beat.is_object())
        .filter_map(|(index, beat)| {
            let when = after(beat);
            let shifted = if delay != 0 && cast_at != 0 && when >= cast_at {
                when + delay
            } else {
                when
            };
            let key = format!("{when}:{}", op(beat));
            (shifted == token && !marked(runtime, "fired", &key))
                .then(|| json!({"index": index, "key": key}))
        })
        .collect();
    json!({"token": token, "due": due})
}

fn progress(request: &Value) -> Value {
    let (clock, runtime) = (&request["clock"], &request["runtime"]);
    let maximum = [clock.get("maximum"), runtime.get("maximum")]
        .into_iter()
        .find_map(|value| whole(value).filter(|n| *n != 0))
        .unwrap_or(1)
        .max(1);
    let before = whole(runtime.get("current").or_else(|| clock.get("current"))).unwrap_or(0);
    let amount = whole(request.get("amount")).unwrap_or(1).max(0);
    let current = before.saturating_add(amount).min(maximum);
    let milestones: Vec<_> = rows(clock, "on")
        .iter()
        .enumerate()
        .filter(|(_, row)| row.is_object())
        .filter_map(|(index, row)| {
            let at = whole(row.get("at")).unwrap_or(0);
            let key = format!("at:{at}");
            (before < at && at <= current && !marked(runtime, "milestones_fired", &key))
                .then(|| json!({"index": index, "key": key}))
        })
        .collect();
    json!({
        "current": current, "maximum": maximum, "milestones": milestones,
        "filled": before < maximum && maximum <= current,
    })
}

/// Ask for the die, or read the face it showed. A beat with no chance always runs.
fn chance(request: &Value) -> Value {
    let beat = &request["beat"];
    let face = whole(request.get("face"));
    let told = |ok: bool, detail: String| json!({"ok": ok, "roll": face, "detail": detail});
    let die = match beat.get("chance_die") {
        Some(Value::String(text)) if !text.is_empty() => {
            let text = text.trim();
            Some(if text.is_empty() { "1d100" } else { text })
        }
        _ => None,
    };
    if let Some(formula) = die {
        let Some(face) = face else {
            return json!({"draw": formula});
        };
        let ok = match beat.get("chance_on") {
            Some(Value::Array(faces)) if !faces.is_empty() => {
                faces.iter().any(|on| whole(Some(on)) == Some(face))
            }
            Some(on @ Value::Number(_)) => face >= whole(Some(on)).unwrap_or(50),
            _ => face >= 50,
        };
        return told(ok, format!("{formula}→{face}"));
    }
    let Some(raw) = beat.get("chance").and_then(decimal) else {
        return json!({"ok": true, "roll": null, "detail": ""});
    };
    let Some(face) = face else {
        return json!({"draw": "1d100"});
    };
    // Above one is a percentage. One and below is a fraction.
    let share = if raw > 1.0 { raw / 100.0 } else { raw }.clamp(0.0, 1.0);
    let threshold = (share * 100.0).round_ties_even() as i64;
    told(face <= threshold, format!("d100≤{threshold}→{face}"))
}

pub fn decide(request: &str) -> Result<String, String> {
    let request: Value = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let answer = match request["type"].as_str() {
        Some("schedule") => schedule(&request),
        Some("progress") => progress(&request),
        Some("chance") => chance(&request),
        _ => return Err("unknown clock question".into()),
    };
    Ok(answer.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_beat_due_on_a_round_is_named_once() {
        let clock = json!({"beats": [
            {"after": 1, "op": "note"}, {"after": 1, "op": "climate"}, {"after": 9, "op": "note"}
        ]});
        let first = schedule(&json!({"clock": clock, "runtime": {}}));
        assert_eq!(
            first,
            json!({"token": 1, "due": [
                {"index": 0, "key": "1:note"}, {"index": 1, "key": "1:climate"}
            ]})
        );
        let again =
            schedule(&json!({"clock": clock, "runtime": {"token": 0, "fired": ["1:note"]}}));
        assert_eq!(again["due"], json!([{"index": 1, "key": "1:climate"}]));
    }

    #[test]
    fn a_delay_moves_the_cast_off_and_what_follows_it() {
        let clock = json!({"beats": [
            {"after": 2, "op": "note"}, {"after": 3, "op": "cast_off"}, {"after": 4, "op": "close_in"}
        ]});
        let due = |token: i64| {
            schedule(&json!({"clock": clock, "runtime": {"token": token - 1}, "delay": 2}))["due"]
                .as_array()
                .unwrap()
                .iter()
                .map(|row| row["key"].as_str().unwrap().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(due(2), ["2:note"]);
        assert!(due(3).is_empty() && due(4).is_empty());
        assert_eq!(due(5), ["3:cast_off"]);
        assert_eq!(due(6), ["4:close_in"]);
    }

    #[test]
    fn a_chance_asks_for_its_die_and_then_reads_it() {
        let ask = |beat: Value| chance(&json!({"beat": beat}));
        assert_eq!(ask(json!({}))["ok"], json!(true));
        assert_eq!(ask(json!({"chance": 0.01})), json!({"draw": "1d100"}));
        let read = |beat: Value, face: i64| {
            chance(&json!({"beat": beat, "face": face}))["ok"] == json!(true)
        };
        assert!(read(json!({"chance": 0.01}), 1) && !read(json!({"chance": 0.01}), 2));
        assert!(read(json!({"chance": 35}), 35) && !read(json!({"chance": 35}), 36));
        assert!(read(json!({"chance_die": "1d6", "chance_on": [2, 5]}), 5));
        assert!(!read(json!({"chance_die": "1d6", "chance_on": 4}), 3));
    }

    #[test]
    fn progress_stops_at_its_maximum_and_names_what_it_passed() {
        let clock = json!({"maximum": 4, "on": [{"at": 2}, {"at": 4}]});
        let row = progress(&json!({"clock": clock, "runtime": {"current": 1}, "amount": 9}));
        assert_eq!(row["current"], json!(4));
        assert_eq!(row["filled"], json!(true));
        assert_eq!(row["milestones"].as_array().unwrap().len(), 2);
    }
}
