//! GM desk refresh and combat readouts. The page markup stays in gm.html.

use serde_json::Value;

use crate::html::{esc, json_text};

/// Fields the GM desk paints. A fingerprint that only watches transcript
/// length, location, pc, and seats misses an enemy change or a replaced
/// last line.
pub fn refresh_fingerprint(state: &Value, seats: Option<&Value>) -> String {
    let transcript = state.get("transcript").and_then(|v| v.as_array());
    serde_json::json!({
        "n": transcript.map(|rows| rows.len()).unwrap_or(0),
        "before": state.get("transcript_before"),
        "last": transcript.and_then(|rows| rows.last()).cloned(),
        "loc": state.get("location"),
        "pc": state.get("pc"),
        "seats": seats.and_then(|value| value.get("seats")).cloned().or_else(|| state.get("party").cloned()),
        "enemies": state.get("enemies"),
        "last_gate": state.get("last_gate"),
        "last_attack": state.get("last_attack"),
        "last_check": state.get("last_check"),
        "pending_attack": state.pointer("/pc/pending_attack"),
        "authored": state.get("authored"),
        "resources": state.pointer("/authored/resources"),
        "layout": state.pointer("/system/layout/gm"),
        "quorum": state.get("quorum"),
    })
    .to_string()
}

fn signed(n: i64) -> String {
    if n >= 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn gate_html(gate: &Value) -> String {
    let outcome = esc(gate.get("outcome").and_then(|v| v.as_str()).unwrap_or(""));
    let prof = gate
        .get("proficiency")
        .and_then(|v| v.as_i64())
        .unwrap_or(0);
    let excess = gate.get("excess").and_then(|v| v.as_i64()).unwrap_or(0);
    let mut mods = vec![format!(
        "base {}",
        json_text(gate.get("base_dc").unwrap_or(&Value::Null))
    )];
    if let Some(env) = gate
        .get("env_mod")
        .and_then(|v| v.as_i64())
        .filter(|n| *n != 0)
    {
        mods.push(format!("environment {}", signed(env)));
    }
    if let Some(resist) = gate
        .get("target_mod")
        .and_then(|v| v.as_i64())
        .filter(|n| *n != 0)
    {
        mods.push(format!("resistance {}", signed(resist)));
    }
    if excess != 0 {
        mods.push(format!("excess {}", signed(excess)));
    }
    format!(
        "<div class=\"gate {outcome}\"><div class=\"gate-top\"><span class=\"pill {outcome}\">{outcome}</span><span>d20 {}{}{} = <b>{}</b> vs DC <b>{}</b></span></div><div class=\"gate-mods\">{}</div></div>",
        esc(&json_text(gate.get("d20").unwrap_or(&Value::Null))),
        if prof != 0 { format!(" {}", signed(prof)) } else { String::new() },
        if excess != 0 { format!(" {}", signed(excess)) } else { String::new() },
        esc(&json_text(gate.get("total").unwrap_or(&Value::Null))),
        esc(&json_text(gate.get("effective_dc").unwrap_or(&Value::Null))),
        mods.into_iter().map(|part| esc(&part)).collect::<Vec<_>>().join(" · ")
    )
}

fn check_html(check: &Value) -> String {
    let success = check
        .get("success")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    format!(
        "<div class=\"check {}\"><div class=\"check-top\"><span class=\"pill {}\">{}</span><span>{}: <b>{}</b> vs rating <b>{}</b> · <span class=\"lvl\">{}</span> <span>{} needed</span></div></div>",
        if success { "success" } else { "fail" },
        if success { "success" } else { "fail" },
        if success { "success" } else { "fail" },
        esc(check.get("ability").and_then(|v| v.as_str()).unwrap_or("check")),
        esc(&json_text(check.get("roll").unwrap_or(&Value::Null))),
        esc(&json_text(check.get("value").unwrap_or(&Value::Null))),
        esc(check.get("level").and_then(|v| v.as_str()).unwrap_or("?")),
        esc(check.get("difficulty").and_then(|v| v.as_str()).unwrap_or("regular"))
    )
}

pub fn readouts_html(state: &Value) -> String {
    let percentile = state.pointer("/system/sheet").and_then(|v| v.as_str()) == Some("percentile");
    let mut parts = Vec::new();
    if percentile {
        if let Some(check) = state.get("last_check").filter(|value| !value.is_null()) {
            parts.push(format!(
                "<div class=\"readout\"><b>Last check.</b>{}</div>",
                check_html(check)
            ));
        }
        return parts.join("");
    }
    if let Some(gate) = state.get("last_gate").filter(|value| !value.is_null()) {
        parts.push(format!(
            "<div class=\"readout\"><b>Last gate.</b>{}</div>",
            gate_html(gate)
        ));
    }
    if let Some(attack) = state.get("last_attack").filter(|value| !value.is_null()) {
        let dice = attack
            .get("damage_dice")
            .and_then(|v| v.as_array())
            .map(|rows| rows.iter().map(json_text).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let hit = attack.get("hit").and_then(|v| v.as_bool()).unwrap_or(false);
        let damage = attack.get("damage").and_then(|v| v.as_i64()).unwrap_or(0);
        parts.push(format!(
            "<div class=\"readout\"><b>{} attacked.</b> d20 {}{} vs AC {} → {}{}.</div>",
            esc(attack
                .get("attacker_name")
                .and_then(|v| v.as_str())
                .unwrap_or("An enemy")),
            esc(&json_text(attack.get("d20").unwrap_or(&Value::Null))),
            attack
                .get("to_hit")
                .and_then(|v| v.as_i64())
                .filter(|n| *n != 0)
                .map(|n| format!(" {}", signed(n)))
                .unwrap_or_default(),
            esc(&json_text(attack.get("ac").unwrap_or(&Value::Null))),
            if hit { "hit" } else { "miss" },
            if damage != 0 {
                format!(
                    ", {damage} damage{}",
                    if dice.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", esc(&dice))
                    }
                )
            } else {
                String::new()
            }
        ));
    }
    if let Some(pending) = state
        .pointer("/pc/pending_attack")
        .filter(|value| !value.is_null())
    {
        parts.push(format!(
            "<div class=\"readout\" style=\"border-color:var(--support-error)\"><b>Oncoming attack.</b> {} d20 {} vs AC {} → {}. Awaiting the player's reaction.</div>",
            esc(pending.get("attacker_name").and_then(|v| v.as_str()).unwrap_or("An enemy")),
            esc(&json_text(pending.get("d20").unwrap_or(&Value::Null))),
            esc(&json_text(pending.get("effective_ac").unwrap_or(&Value::Null))),
            if pending.get("would_hit").and_then(|v| v.as_bool()).unwrap_or(false) {
                "will hit"
            } else {
                "dodged"
            }
        ));
    }
    parts.join("")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn fingerprint_changes_when_an_enemy_or_the_last_line_changes() {
        let before = json!({
            "transcript": [{"role": "gm", "text": "The dock is quiet."}],
            "location": {"id": "slipway"},
            "pc": {"id": "charles"},
            "enemies": [{"id": "townsman", "hp": 8}]
        });
        let enemy = json!({
            "transcript": [{"role": "gm", "text": "The dock is quiet."}],
            "location": {"id": "slipway"},
            "pc": {"id": "charles"},
            "enemies": [{"id": "townsman", "hp": 3}]
        });
        let replaced = json!({
            "transcript": [{"role": "gm", "text": "The fog thickens."}],
            "location": {"id": "slipway"},
            "pc": {"id": "charles"},
            "enemies": [{"id": "townsman", "hp": 8}]
        });
        let first = refresh_fingerprint(&before, None);
        assert_ne!(first, refresh_fingerprint(&enemy, None));
        assert_ne!(first, refresh_fingerprint(&replaced, None));
    }

    #[test]
    fn readouts_include_gate_attack_pending_and_check() {
        let dicebound = json!({
            "system": {"sheet": "dicebound"},
            "last_gate": {"outcome": "success", "d20": 16, "total": 18, "effective_dc": 12, "base_dc": 12},
            "last_attack": {"attacker_name": "Red Townsman", "d20": 14, "to_hit": 3, "ac": 12, "hit": true, "damage": 4, "damage_dice": ["1d6"]},
            "pc": {"pending_attack": {"attacker_name": "Red Townsman", "d20": 11, "effective_ac": 13, "would_hit": false}}
        });
        let html = readouts_html(&dicebound);
        assert!(html.contains("Last gate."));
        assert!(html.contains("Red Townsman attacked."));
        assert!(html.contains("Oncoming attack."));

        let percentile = json!({
            "system": {"sheet": "percentile"},
            "last_check": {"success": true, "ability": "Spot Hidden", "roll": 22, "value": 55, "level": "hard", "difficulty": "hard"}
        });
        let html = readouts_html(&percentile);
        assert!(html.contains("Last check."));
        assert!(html.contains("Spot Hidden"));
    }
}
