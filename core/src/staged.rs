//! What a rulebook gives each character before their first action: their dice,
//! their pool of symbols, and the blow that is coming at them. The table shows
//! it and the rules spend it, so both read it from here.

use serde_json::{json, Map, Value};

type Kept = Map<String, Value>;

fn number(row: &Value, key: &str) -> i64 {
    row[key].as_i64().unwrap_or(0)
}

pub(crate) fn dice(document: &Value, kept: &mut Kept, actor: &str) {
    let Some(rows) = document["dice"].as_array() else {
        return;
    };
    // Dice kept on the sheet come with the table's own copy of it.
    if rows.is_empty() || rows.iter().any(|row| row["sheet"].is_string()) {
        return;
    }
    kept.entry(actor).or_insert_with(|| json!(rows));
}

pub(crate) fn pool(document: &Value, kept: &mut Kept, actor: &str) {
    let staged = document.get("pools").or_else(|| document.get("pool"));
    if let Some(staged) = staged.and_then(Value::as_object) {
        if !staged.is_empty() {
            kept.entry(actor).or_insert_with(|| json!(staged));
        }
    }
}

pub(crate) fn blows(document: &Value, kept: &mut Kept, actor: &str) {
    if kept.contains_key(actor) {
        return;
    }
    let rows = document["blows"].as_array().into_iter().flatten();
    let blows: Kept = rows
        .filter_map(|row| Some((row["id"].as_str()?.to_string(), blow(row))))
        .collect();
    if !blows.is_empty() {
        kept.insert(actor.into(), Value::Object(blows));
    }
}

fn blow(row: &Value) -> Value {
    let (face, to_hit) = (number(row, "face"), number(row, "to_hit"));
    let (ac, defence) = (number(row, "ac"), number(row, "defence"));
    json!({
        "face": face, "ac": ac, "to_hit": to_hit, "defence": defence,
        "would_hit": face + to_hit >= ac + defence,
    })
}

/// The piles that everyone shares, as the rulebook deals them.
pub(crate) fn shared_piles(document: &Value) -> Kept {
    let zones = document["zones"].as_array().into_iter().flatten();
    zones
        .filter(|zone| !crate::piles::personal(zone))
        .filter_map(|zone| {
            let cards = zone.get("initial").cloned().unwrap_or_else(|| json!([]));
            Some((zone["id"].as_str()?.to_string(), cards))
        })
        .collect()
}
