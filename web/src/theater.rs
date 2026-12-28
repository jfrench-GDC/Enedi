//! Dice theater: covered bands, then the settled face.

use serde_json::Value;

use crate::html::{esc, json_text};

pub const D20_FRAMES: &[&str] = &[
    "·", "4", "17", "2", "19", "8", "13", "6", "20", "11", "3", "15", "9", "1", "16",
];
pub const D100_FRAMES: &[&str] = &[
    "·", "17", "44", "03", "88", "62", "25", "71", "09", "55", "96", "33",
];
pub const D6_FRAMES: &[&str] = &["·", "2", "5", "1", "6", "3", "4"];
pub const D10_FRAMES: &[&str] = &["·", "3", "8", "1", "10", "5", "2", "9", "4", "7", "6"];
pub const FUDGE_FRAMES: &[&str] = &["····", "+···", "·−··", "++··", "−−··", "+·−·", "·+·−"];

pub fn theater_mode(gate: &Value) -> String {
    gate.get("mode")
        .and_then(|v| v.as_str())
        .unwrap_or("d20")
        .to_ascii_lowercase()
}

pub fn is_hits(gate: &Value) -> bool {
    theater_mode(gate) == "hits"
}

/// A later paint of the same gate must not start another tumble. The 8 second
/// refresh redraws the desk; replaying the gate would overwrite a settled face.
pub fn theater_should_animate(previous_key: &str, next_key: &str) -> bool {
    previous_key != next_key
}

/// An older tumble must stop writing once a later render has taken the theater.
pub fn theater_tick_applies(tick_gen: u64, current_gen: u64) -> bool {
    tick_gen == current_gen
}

pub fn face_key(gate: &Value) -> String {
    serde_json::json!([
        gate.get("d20"),
        gate.get("natural"),
        gate.get("outcome"),
        gate.get("action"),
        gate.get("mode"),
        gate.get("total"),
        gate.get("note")
    ])
    .to_string()
}

fn theater_object(value: Option<&Value>) -> Option<Value> {
    value.filter(|item| item.is_object()).cloned()
}

pub fn pick_theater(state: &Value) -> Option<Value> {
    let theater = theater_object(state.get("last_theater"));
    let gate = theater_object(state.get("last_gate"));
    match (theater, gate) {
        (None, gate) => gate,
        (theater, None) => theater,
        (Some(theater), Some(gate)) => {
            if face_key(&theater) == face_key(&gate) {
                Some(theater)
            } else {
                Some(gate)
            }
        }
    }
}

/// What the theater shows for one die: the player's roll, the blow that answers
/// it, or the omen it left behind.
#[derive(Clone, Debug, PartialEq)]
pub struct Beat {
    pub key: String,
    pub face: Value,
    pub omen: bool,
}

/// The dice waiting to be seen, in table order. Continue steps through them.
pub fn beats(state: &Value) -> Vec<Beat> {
    let mut queue: Vec<Beat> = Vec::new();
    let faces = [
        (pick_theater(state), false),
        (theater_object(state.get("last_incoming")), false),
        (theater_object(state.get("last_omen")), true),
    ];
    for (face, omen) in faces {
        let Some(face) = face else { continue };
        let key = if omen {
            format!(
                "omen {}",
                serde_json::json!([face["d20"], face["name"], face["line"]])
            )
        } else {
            // Two rolls can show the same numbers. The event tells them apart.
            face.get("event_id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| face_key(&face))
        };
        if queue.iter().all(|beat| beat.key != key) {
            queue.push(Beat { key, face, omen });
        }
    }
    queue
}

/// The first die this seat has not continued past.
pub fn next_beat(state: &Value, seen: &[String]) -> Option<Beat> {
    beats(state)
        .into_iter()
        .find(|beat| !seen.contains(&beat.key))
}

/// Remember a continued die, and forget the ones the table no longer holds.
pub fn see_beat(state: &Value, seen: &[String]) -> Vec<String> {
    let current = next_beat(state, seen).map(|beat| beat.key);
    beats(state)
        .into_iter()
        .map(|beat| beat.key)
        .filter(|key| seen.contains(key) || current.as_ref() == Some(key))
        .collect()
}

/// Whose die this is. The player's own needs no label.
pub fn die_kind(beat: &Beat) -> (&'static str, &'static str) {
    let word = |key: &str| {
        beat.face
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let flag = |key: &str| beat.face.get(key).and_then(|v| v.as_bool()) == Some(true);
    if beat.omen || word("die") == "red" {
        ("red-die", "Red Die")
    } else if word("die") == "boss" || word("tier") == "boss" {
        ("boss-die", "Boss Die")
    } else if flag("incoming") || flag("enemy") || word("kind") == "enemy_attack" {
        ("enemy-die", "Enemy Die")
    } else {
        ("", "")
    }
}

/// A boss throws two dice, and so does an omen thrown at a disadvantage.
pub fn second_face(beat: &Beat) -> Option<String> {
    let (kind, _) = die_kind(beat);
    if kind != "boss-die" && kind != "red-die" {
        return None;
    }
    let dice = beat.face.get("dice")?.as_array()?;
    dice.get(1).map(json_text).filter(|text| !text.is_empty())
}

pub fn first_face(beat: &Beat) -> String {
    if second_face(beat).is_some() {
        return json_text(&beat.face["dice"][0]);
    }
    theater_face(&beat.face)
}

pub fn covered_html(beat: &Beat) -> String {
    if beat.omen {
        omen_brief(&beat.face)
    } else {
        brief_html(&beat.face, false)
    }
}

pub fn settled_html(beat: &Beat) -> String {
    if beat.omen {
        omen_brief(&beat.face)
    } else {
        gate_html(&beat.face)
    }
}

pub fn theater_face(gate: &Value) -> String {
    let mode = theater_mode(gate);
    if mode == "fudge" {
        if let Some(face) = gate
            .get("d20")
            .map(json_text)
            .filter(|text| !text.is_empty())
        {
            return face;
        }
        return gate
            .get("dice")
            .and_then(|v| v.as_array())
            .map(|dice| {
                dice.iter()
                    .map(|die| match json_text(die).as_str() {
                        "-1" => "−",
                        "0" => "·",
                        "1" => "+",
                        _ => "?",
                    })
                    .collect::<String>()
            })
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "····".into());
    }
    if mode == "protocol" {
        return "◇".into();
    }
    if let Some(face) = gate
        .get("natural")
        .map(json_text)
        .filter(|text| !text.is_empty())
    {
        return face;
    }
    if let Some(face) = gate
        .get("d20")
        .map(json_text)
        .filter(|text| !text.is_empty())
    {
        return face;
    }
    "·".into()
}

pub fn frames(gate: &Value) -> &'static [&'static str] {
    match theater_mode(gate).as_str() {
        "percentile" => D100_FRAMES,
        "d6" => D6_FRAMES,
        "fudge" => FUDGE_FRAMES,
        "hits" => {
            let sides = gate.get("sides").and_then(|v| v.as_i64()).unwrap_or(10);
            if sides <= 6 {
                D6_FRAMES
            } else if sides <= 10 {
                D10_FRAMES
            } else {
                D20_FRAMES
            }
        }
        "protocol" => &[],
        _ => D20_FRAMES,
    }
}

fn action_label(gate: &Value) -> String {
    if let Some(label) = gate.get("action").and_then(|v| v.as_str()) {
        return label.to_string();
    }
    if let Some(ability) = gate.get("ability").and_then(|v| v.as_str()) {
        return format!("A {ability} check");
    }
    "The roll".into()
}

fn band_rows(gate: &Value) -> Vec<(&'static str, &'static str, String)> {
    let bands = gate.get("bands").cloned().unwrap_or(Value::Null);
    let text = |key: &str, fallback: &str| {
        bands
            .get(key)
            .and_then(|v| v.as_str())
            .unwrap_or(fallback)
            .to_string()
    };
    match theater_mode(gate).as_str() {
        "percentile" => vec![
            (
                "critical",
                "Critical",
                text("critical", "A critical success."),
            ),
            ("regular", "Regular", text("regular", "The check succeeds.")),
            ("fail", "Fail", text("fail", "The check fails.")),
            ("fumble", "Fumble", text("fumble", "A fumble.")),
        ],
        "protocol" => vec![
            ("success", "Resolved", text("success", "The move lands.")),
            ("fail", "Blocked", text("fail", "The move fails.")),
        ],
        "d6" => vec![
            ("style", "Style", text("style", "Clean retrieve.")),
            ("success", "Success", text("success", "Retrieve succeeds.")),
            ("fail", "Fail", text("fail", "Retrieve fails.")),
        ],
        _ => {
            let dc = gate
                .get("effective_dc")
                .or_else(|| gate.get("base_dc"))
                .or_else(|| gate.get("target"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let width = gate.get("partial").and_then(|v| v.as_i64()).unwrap_or(0);
            let mut rows = Vec::new();
            let mut success = String::new();
            if dc != 0 {
                success.push_str(&format!("Need {dc} or better. "));
            }
            success.push_str(&text("success", "Clear the mark."));
            rows.push(("success", "Success", success));
            if width > 0 {
                rows.push((
                    "partial",
                    "Partial Success",
                    format!(
                        "{}–{}. {}",
                        dc - width,
                        dc - 1,
                        text("partial", "A near miss — not quite enough this time.")
                    ),
                ));
            }
            let mut fail = String::new();
            if dc != 0 {
                if width > 0 {
                    fail.push_str(&format!("{} or less. ", dc - width - 1));
                } else {
                    fail.push_str(&format!("Below {dc}. "));
                }
            }
            fail.push_str(&text("fail", "Miss the mark."));
            rows.push(("fail", "Failure", fail));
            rows
        }
    }
}

fn band_key(outcome: &str) -> &str {
    match outcome {
        "critical" | "style" | "exceptional" => outcome,
        "partial" => "partial",
        "fail" | "failure" | "fumble" | "botch" => "fail",
        "success" | "regular" | "complete" | "marginal" => "success",
        other => other,
    }
}

pub fn brief_html(gate: &Value, reveal: bool) -> String {
    let hit = band_key(gate.get("outcome").and_then(|v| v.as_str()).unwrap_or(""));
    let bands = band_rows(gate)
        .into_iter()
        .filter_map(|(key, label, body)| {
            if reveal && !hit.is_empty() && key != hit && !(hit == "regular" && key == "success") {
                return None;
            }
            let covered = !reveal || key != hit;
            let body_html = if covered {
                format!("<div class=\"theater-band-body\" aria-hidden=\"true\">{}</div>", esc(&body))
            } else {
                format!("<div class=\"theater-band-body\">{}</div>", esc(&body))
            };
            Some(format!(
                "<div class=\"theater-band{}\" data-band=\"{}\"><div class=\"theater-band-label\">{}</div>{body_html}</div>",
                if covered { " is-covered" } else { " is-hit" },
                esc(key),
                esc(label)
            ))
        })
        .collect::<String>();
    format!(
        "<div class=\"theater-brief\"><div class=\"theater-action\">{}</div><div class=\"theater-bands\">{bands}</div></div>",
        esc(&action_label(gate))
    )
}

pub fn math_html(gate: &Value) -> String {
    let outcome = esc(gate.get("outcome").and_then(|v| v.as_str()).unwrap_or(""));
    let mode = theater_mode(gate);
    if mode == "percentile" {
        return format!(
            "<div class=\"gate\"><span class=\"pill\">{outcome}</span> d100 {} vs {} ({})</div>",
            esc(&json_text(
                gate.get("natural")
                    .or_else(|| gate.get("d20"))
                    .unwrap_or(&Value::Null)
            )),
            esc(&json_text(gate.get("value").unwrap_or(&Value::Null))),
            esc(gate
                .get("difficulty")
                .and_then(|v| v.as_str())
                .unwrap_or("regular"))
        );
    }
    if mode == "protocol" {
        let note = gate
            .get("note")
            .and_then(|v| v.as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or("The move resolved.");
        return format!(
            "<div class=\"gate\"><span class=\"pill\">{outcome}</span> {}</div>",
            esc(note)
        );
    }
    let d20 = json_text(gate.get("d20").unwrap_or(&Value::Null));
    let total = json_text(gate.get("total").unwrap_or(&Value::Null));
    let target = json_text(
        gate.get("effective_dc")
            .or_else(|| gate.get("base_dc"))
            .or_else(|| gate.get("target"))
            .unwrap_or(&Value::Null),
    );
    format!(
        "<div class=\"gate\"><span class=\"pill\">{outcome}</span> d20 {} = <b>{}</b> vs {}</div>",
        esc(&d20),
        esc(&total),
        esc(&target)
    )
}

pub fn gate_html(gate: &Value) -> String {
    format!("{}{}", brief_html(gate, true), math_html(gate))
}

pub fn omen_brief(omen: &Value) -> String {
    let name = omen
        .get("name")
        .and_then(|v| v.as_str())
        .filter(|name| !name.is_empty())
        .unwrap_or("Omen");
    let tier = omen
        .get("tier")
        .and_then(|v| v.as_str())
        .filter(|tier| !tier.is_empty())
        .map(|tier| format!(" · {tier}"))
        .unwrap_or_default();
    format!(
        "<div class=\"theater-brief omen\"><div class=\"theater-action\">{}{}</div><div class=\"theater-bands\"><div class=\"theater-band\"><div class=\"theater-band-label\">Red Die</div><div class=\"theater-band-body omen-prose\">{}</div></div></div></div>",
        esc(name),
        esc(&tier),
        esc(omen.get("line").and_then(|v| v.as_str()).unwrap_or("An omen takes hold."))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn json_null_rolls_are_not_a_theater() {
        let state = json!({
            "last_theater": null,
            "last_gate": null
        });
        assert!(
            pick_theater(&state).is_none(),
            "a fresh table with JSON null rolls must not open the theater"
        );
        let missing = json!({});
        assert!(pick_theater(&missing).is_none());
        let gate_only = json!({
            "last_theater": null,
            "last_gate": {"d20": 18, "outcome": "success", "action": "search"}
        });
        let picked = pick_theater(&gate_only).expect("a real gate still opens");
        assert_eq!(picked["d20"], 18);
    }

    #[test]
    fn a_fresh_gate_wins_over_a_stale_theater() {
        let state = json!({
            "last_theater": {"d20": 4, "outcome": "fail", "action": "old"},
            "last_gate": {"d20": 18, "outcome": "success", "action": "new"}
        });
        let picked = pick_theater(&state).unwrap();
        assert_eq!(picked["d20"], 18);
    }

    #[test]
    fn the_same_gate_does_not_replay_on_the_next_render() {
        let gate = json!({"d20": 18, "outcome": "success", "action": "search"});
        let key = face_key(&gate);
        assert!(theater_should_animate("", &key));
        assert!(
            !theater_should_animate(&key, &key),
            "redrawing the desk must not restart the same gate animation"
        );
        let later = face_key(&json!({"d20": 4, "outcome": "fail", "action": "search"}));
        assert!(theater_should_animate(&key, &later));
    }

    #[test]
    fn continue_keeps_the_same_roll_dismissed() {
        let roll =
            |d20: i64| json!({"last_gate": {"d20": d20, "outcome": "fail", "action": "check"}});
        let seen = see_beat(&roll(4), &[]);
        assert!(next_beat(&roll(4), &seen).is_none());
        assert!(next_beat(&roll(18), &seen).is_some());
        assert!(next_beat(&roll(4), &[]).is_some());
    }

    #[test]
    fn continue_steps_from_the_blow_to_its_answer_to_the_omen() {
        let state = json!({
            "last_gate": {"d20": 12, "outcome": "success", "action": "Strike"},
            "last_incoming": {"d20": 17, "outcome": "fail", "action": "Townsman", "event_id": "b"},
            "last_omen": {"d20": 6, "name": "Fear", "line": "Your hands shake."}
        });
        let mut seen = Vec::new();
        let mut shown = Vec::new();
        while let Some(beat) = next_beat(&state, &seen) {
            shown.push((beat.face["d20"].as_i64().unwrap(), beat.omen));
            seen = see_beat(&state, &seen);
        }
        assert_eq!(shown, [(12, false), (17, false), (6, true)]);
        assert!(
            next_beat(&state, &seen).is_none(),
            "a repaint must not reopen them"
        );

        // A new answer opens alone. The old roll and omen stay put away.
        let mut later = state.clone();
        later["last_incoming"]["event_id"] = json!("c");
        assert_eq!(next_beat(&later, &seen).unwrap().key, "c");
        let quiet = json!({"last_gate": null});
        assert!(see_beat(&quiet, &seen).is_empty());
    }

    #[test]
    fn an_omen_reads_as_its_own_die() {
        let state = json!({"last_omen": {
            "d20": 6, "name": "Fear", "tier": "minor", "line": "Your <hands> shake."}});
        let beat = next_beat(&state, &[]).unwrap();
        let html = settled_html(&beat);
        assert!(
            html.contains("Red Die") && html.contains("Fear · minor"),
            "{html}"
        );
        assert!(html.contains("Your &lt;hands&gt; shake."), "{html}");
        assert_eq!(theater_face(&beat.face), "6");
    }

    #[test]
    fn each_die_says_whose_it_is() {
        let state = json!({
            "last_gate": {"d20": 12, "outcome": "success", "action": "Strike"},
            "last_incoming": {"d20": 9, "dice": [9, 14], "tier": "boss", "incoming": true},
            "last_omen": {"d20": 6, "dice": [6], "name": "", "tier": ""}
        });
        let shown: Vec<_> = beats(&state)
            .iter()
            .map(|beat| (die_kind(beat).1, first_face(beat), second_face(beat)))
            .collect();
        assert_eq!(
            shown,
            [
                ("", "12".into(), None),
                ("Boss Die", "9".into(), Some("14".into())),
                ("Red Die", "6".into(), None)
            ]
        );
        let omen = settled_html(&beats(&state)[2]);
        assert!(omen.contains(">Omen</div>"), "{omen}");
    }

    #[test]
    fn an_older_theater_tick_cannot_overwrite_a_later_render() {
        assert!(theater_tick_applies(3, 3));
        assert!(
            !theater_tick_applies(2, 3),
            "a leaked tumble from an earlier gate must not write the later theater"
        );
    }

    #[test]
    fn protocol_theater_does_not_invent_a_d20_line() {
        let gate = json!({
            "mode": "protocol",
            "action": "Lodge",
            "outcome": "success",
            "natural": null,
            "total": null,
            "target": null,
            "note": "digest a546d8c8b9a2; Pulse closed"
        });
        let html = math_html(&gate);
        assert!(
            !html.contains("d20"),
            "a protocol move has no d20 faces: {html}"
        );
        assert!(html.contains("digest a546d8c8b9a2"), "{html}");
        assert!(
            frames(&gate).is_empty(),
            "protocol theater must not tumble d20 faces"
        );
        assert_eq!(theater_face(&gate), "◇");
    }
}
