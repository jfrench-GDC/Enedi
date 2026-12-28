//! Place light for the Studio World panel.
//!
//! The climate ladder, weather layers, and held light come from the ruleset's
//! world catalogue. An unknown climate is refused.

use serde_json::{json, Map, Value};
use std::collections::HashMap;

/// Effective climate, Sanity drain, and source light for a GM context line.
pub(crate) fn gm_reading(
    status: &str,
    sources: &[Value],
    weather: &[String],
    world: &Value,
    rules: &Value,
) -> (String, i64, i64) {
    let climates = climates(world);
    let (mut severity, _vision, mut sanity, _entry) = climate_tables(&climates);
    if let Some(rows) = rules.get("env_severity").and_then(Value::as_object) {
        severity = rows
            .iter()
            .filter_map(|(key, value)| value.as_i64().map(|n| (key.clone(), n)))
            .collect();
    }
    if let Some(rows) = rules.get("env_sanity").and_then(Value::as_object) {
        sanity = rows
            .iter()
            .filter_map(|(key, value)| value.as_i64().map(|n| (key.clone(), n)))
            .collect();
    }
    let tier = source_light(sources);
    let place = place_light(status, weather, &severity, &climates);
    let level = level_for(place, tier, &severity);
    let drain = sanity.get(&level).copied().unwrap_or(0);
    (level, drain, tier)
}

/// What a place plays at, for Studio's World test panel.
pub fn studio_reading(request: &Value) -> Result<Value, String> {
    let world = request.get("world").cloned().unwrap_or(json!({}));
    let climates = climates(&world);
    let status = text(request.get("status")).to_ascii_lowercase();
    if !climates.contains_key(&status) && !default_known(&status) {
        return Err("Choose a climate from this ruleset's World.".into());
    }
    let weather: Vec<String> = request
        .get("weather")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|row| text(Some(row)).to_ascii_lowercase())
        .filter(|row| !row.is_empty())
        .collect();
    let held = request
        .get("held")
        .and_then(Value::as_i64)
        .or_else(|| {
            request
                .get("held")
                .and_then(Value::as_str)
                .and_then(|text| text.parse().ok())
        })
        .unwrap_or(0)
        .max(0);
    let sources = if held > 0 {
        vec![json!({"name": "Held light", "light": held, "held": true, "lit": true})]
    } else {
        Vec::new()
    };
    let (severity, vision, sanity, entry) = climate_tables(&climates);
    let reading = reading(&status, &sources, &severity, &weather, &climates);
    let level = reading
        .get("level")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut out = reading;
    out["raw"] = json!({
        "vision": vision.get(&status).copied().unwrap_or(0),
        "sanity": sanity.get(&status).copied().unwrap_or(0),
        "entry_heal": entry.get(&status).copied().unwrap_or(0),
    });
    out["effective"] = json!({
        "vision": vision.get(&level).copied().unwrap_or(0),
        "sanity": sanity.get(&level).copied().unwrap_or(0),
        "entry_heal": lit_entry_heal(
            &status,
            entry.get(&status).copied(),
            &weather,
            &severity,
            &climates,
        ),
    });
    Ok(out)
}

fn reading(
    status: &str,
    sources: &[Value],
    severity: &HashMap<String, i64>,
    weather: &[String],
    climates: &HashMap<String, Value>,
) -> Value {
    let base = light_value(status, severity);
    let layers = layers(status, weather, climates);
    let mut parts = Vec::new();
    if let Some(base) = base {
        let mut part = json!({"label": status, "light": base});
        if !layers.is_empty() && base > 0 {
            part["light"] = json!(0);
            part["note"] = json!("smothered");
        }
        parts.push(part);
    }
    for layer in &layers {
        parts.push(json!({
            "label": layer,
            "light": light_value(layer, severity).unwrap_or(0).min(0),
        }));
    }
    let place = place_light(status, weather, severity, climates);
    let rows: Vec<Value> = sources
        .iter()
        .filter(|src| src.get("light").and_then(Value::as_i64).unwrap_or(0) > 0)
        .cloned()
        .collect();
    let strongest = rows
        .iter()
        .filter(|row| {
            row.get("held").and_then(Value::as_bool) != Some(true)
                && row.get("lit").and_then(Value::as_bool) != Some(false)
        })
        .max_by_key(|row| row.get("light").and_then(Value::as_i64).unwrap_or(0));
    for row in &rows {
        let mut part = json!({
            "label": text(row.get("name")),
            "light": row.get("light").and_then(Value::as_i64).unwrap_or(0),
            "held": row.get("held").and_then(Value::as_bool).unwrap_or(false),
        });
        if part["label"].as_str().unwrap_or("").is_empty() {
            part["label"] = json!("light");
        }
        if row.get("lit").and_then(Value::as_bool) == Some(false) {
            part["light"] = json!(0);
            part["note"] = json!("unlit");
        } else if row.get("held").and_then(Value::as_bool) != Some(true)
            && strongest.is_none_or(|best| best != row)
        {
            part["light"] = json!(0);
            part["note"] = json!("outshone");
        }
        parts.push(part);
    }
    let added = source_light(&rows);
    let known = base.is_some() || !layers.is_empty();
    json!({
        "status": status,
        "weather": layers,
        "base": base,
        "place": if known { json!(place) } else { Value::Null },
        "sources": rows,
        "source": rows.iter().max_by_key(|row| row.get("light").and_then(Value::as_i64).unwrap_or(0)).cloned(),
        "added": added,
        "parts": parts,
        "light": if known { json!(place + added) } else { Value::Null },
        "level": if known { json!(level_for(place, added, severity)) } else { json!("") },
    })
}

type ClimateTables = (
    HashMap<String, i64>,
    HashMap<String, i64>,
    HashMap<String, i64>,
    HashMap<String, i64>,
);

fn climate_tables(climates: &HashMap<String, Value>) -> ClimateTables {
    let mut severity = HashMap::new();
    let mut vision = HashMap::new();
    let mut sanity = HashMap::new();
    let mut entry = HashMap::new();
    for (id, row) in climates {
        let sev = row.get("severity").and_then(Value::as_i64).unwrap_or(0);
        if id != "lit" && sev >= 0 {
            severity.insert(id.clone(), sev);
        }
        vision.insert(
            id.clone(),
            row.get("vision").and_then(Value::as_i64).unwrap_or(0),
        );
        sanity.insert(
            id.clone(),
            row.get("sanity").and_then(Value::as_i64).unwrap_or(0),
        );
        entry.insert(
            id.clone(),
            row.get("entry_heal").and_then(Value::as_i64).unwrap_or(0),
        );
    }
    if severity.is_empty() {
        severity.insert("darkness".into(), 2);
        severity.insert("fog".into(), 1);
        severity.insert("dim".into(), 0);
    }
    vision.entry("lit".into()).or_insert(0);
    (severity, vision, sanity, entry)
}

fn climates(world: &Value) -> HashMap<String, Value> {
    let mut out = default_climates();
    if let Some(rows) = world.get("climates").and_then(Value::as_object) {
        if !rows.is_empty() {
            out.clear();
            for (key, row) in rows {
                let id = slug(key);
                if id.is_empty() {
                    continue;
                }
                out.insert(id.clone(), normalize_climate(&id, row, out.get(&id)));
            }
        }
    }
    out
}

fn default_climates() -> HashMap<String, Value> {
    let mut out = HashMap::new();
    out.insert(
        "lit".into(),
        json!({"label": "Lit", "severity": -1, "vision": 0, "sanity": 0, "entry_heal": 1}),
    );
    out.insert(
        "dim".into(),
        json!({"label": "Dim", "severity": 0, "vision": 0, "sanity": 0, "entry_heal": 0}),
    );
    out.insert(
        "fog".into(),
        json!({"label": "Fog", "severity": 1, "vision": 1, "sanity": -1, "entry_heal": 0, "weather": true}),
    );
    out.insert(
        "darkness".into(),
        json!({"label": "Darkness", "severity": 2, "vision": 2, "sanity": -2, "entry_heal": 0}),
    );
    out.insert(
        "pitch".into(),
        json!({"label": "Pitch black", "severity": 3, "vision": 3, "sanity": -3, "entry_heal": 0}),
    );
    out
}

fn normalize_climate(id: &str, row: &Value, prior: Option<&Value>) -> Value {
    let prior = prior.cloned().unwrap_or(json!({}));
    let mut entry = Map::new();
    entry.insert(
        "label".into(),
        json!(text(row.get("label")).if_empty(text(prior.get("label")).if_empty(id.to_string()))),
    );
    entry.insert(
        "severity".into(),
        json!(row
            .get("severity")
            .and_then(Value::as_i64)
            .or_else(|| prior.get("severity").and_then(Value::as_i64))
            .unwrap_or(0)),
    );
    for key in ["vision", "sanity", "entry_heal"] {
        entry.insert(
            key.into(),
            json!(row
                .get(key)
                .and_then(Value::as_i64)
                .or_else(|| prior.get(key).and_then(Value::as_i64))
                .unwrap_or(0)),
        );
    }
    let weather = row
        .get("weather")
        .and_then(Value::as_bool)
        .or_else(|| prior.get("weather").and_then(Value::as_bool))
        .unwrap_or(false);
    if weather {
        entry.insert("weather".into(), json!(true));
    }
    Value::Object(entry)
}

fn light_value(status: &str, severity: &HashMap<String, i64>) -> Option<i64> {
    if status == "lit" {
        let floor = severity.values().copied().min().unwrap_or(0);
        return Some(1 - floor);
    }
    severity.get(status).map(|value| -*value)
}

fn place_light(
    status: &str,
    weather: &[String],
    severity: &HashMap<String, i64>,
    climates: &HashMap<String, Value>,
) -> i64 {
    let mut total = light_value(status, severity).unwrap_or(0);
    let layers = layers(status, weather, climates);
    if !layers.is_empty() {
        total = total.min(0);
    }
    for layer in layers {
        total += light_value(&layer, severity).unwrap_or(0).min(0);
    }
    total
}

fn layers(status: &str, weather: &[String], climates: &HashMap<String, Value>) -> Vec<String> {
    let weather_ids: Vec<String> = climates
        .iter()
        .filter(|(_, row)| row.get("weather").and_then(Value::as_bool) == Some(true))
        .map(|(id, _)| id.clone())
        .collect();
    weather
        .iter()
        .filter(|layer| {
            let layer = layer.as_str();
            !layer.is_empty() && !(layer == status && weather_ids.iter().any(|id| id == status))
        })
        .cloned()
        .collect()
}

fn source_light(sources: &[Value]) -> i64 {
    let mut held = 0;
    let mut room = 0;
    for src in sources {
        let value = src.get("light").and_then(Value::as_i64).unwrap_or(0);
        if value <= 0 || src.get("lit").and_then(Value::as_bool) == Some(false) {
            continue;
        }
        if src.get("held").and_then(Value::as_bool) == Some(true) {
            held += value;
        } else {
            room = room.max(value);
        }
    }
    held + room
}

fn level_for(place: i64, added: i64, severity: &HashMap<String, i64>) -> String {
    if place >= light_value("lit", severity).unwrap_or(1) {
        return "lit".into();
    }
    let mut by_light: HashMap<i64, String> = HashMap::new();
    for (name, value) in severity {
        by_light.insert(-*value, name.clone());
    }
    let floor = by_light.keys().copied().min().unwrap_or(0);
    let top = by_light.keys().copied().max().unwrap_or(0);
    let mut total = (place + added.max(0)).clamp(floor, top);
    while !by_light.contains_key(&total) && total < top {
        total += 1;
    }
    by_light
        .get(&total)
        .cloned()
        .unwrap_or_else(|| "dim".into())
}

fn lit_entry_heal(
    status: &str,
    amount: Option<i64>,
    weather: &[String],
    severity: &HashMap<String, i64>,
    climates: &HashMap<String, Value>,
) -> i64 {
    if status != "lit" {
        return 0;
    }
    let heal = amount.unwrap_or(1);
    if level_for(
        place_light(status, weather, severity, climates),
        0,
        severity,
    ) == "lit"
    {
        heal
    } else {
        0
    }
}

fn default_known(status: &str) -> bool {
    matches!(status, "pitch" | "darkness" | "fog" | "dim" | "lit")
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in text.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

trait IfEmpty {
    fn if_empty(self, fallback: String) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: String) -> String {
        if self.is_empty() {
            fallback
        } else {
            self
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> Value {
        json!({"climates": default_climates()})
    }

    #[test]
    fn weather_over_darkness_is_pitch_and_a_held_light_lifts_it() {
        let bare = studio_reading(&json!({
            "world": world(),
            "status": "darkness",
            "weather": ["fog"]
        }))
        .unwrap();
        assert_eq!(bare["level"], "pitch");
        assert_eq!(bare["place"], -3);
        assert_eq!(bare["raw"]["vision"], 2);
        assert_eq!(bare["effective"]["vision"], 3);
        let lit = studio_reading(&json!({
            "world": world(),
            "status": "darkness",
            "weather": ["fog"],
            "held": 2
        }))
        .unwrap();
        assert_eq!(lit["level"], "fog");
        assert_eq!(lit["added"], 2);
        let labels: Vec<_> = lit["parts"]
            .as_array()
            .unwrap()
            .iter()
            .map(|part| part["label"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(labels, ["darkness", "fog", "Held light"]);
    }

    #[test]
    fn an_unknown_climate_is_refused() {
        let err = studio_reading(&json!({"world": world(), "status": "mist"})).unwrap_err();
        assert!(err.contains("Choose a climate"));
    }
}
