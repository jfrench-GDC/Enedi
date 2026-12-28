//! Shared table widgets. Markup and class names stay the ones the stylesheets already use.

use serde_json::Value;

use crate::html::{esc, json_i64, json_text, signed};

const DICE_ATTRS: [&str; 4] = ["Brawn", "Finesse", "Vision", "Resolve"];

pub fn track(label: &str, current: &Value, max: &Value, kind: &str) -> String {
    let top = json_i64(max);
    let span = if top > 0 { top } else { 1 };
    let now = json_i64(current);
    let pct = ((now as f64 / span as f64) * 100.0).clamp(0.0, 100.0);
    let bar = if kind == "mind" { "bar mind" } else { "bar" };
    format!(
        "<div class=\"track\"><span>{}</span><div class=\"{bar}\"><i style=\"width:{pct}%\"></i></div><b>{}/{}</b></div>",
        esc(label),
        esc(&json_text(current)),
        esc(&json_text(max)),
    )
}

pub fn stat(label: &str, value: &Value, note: &str) -> String {
    let extra = if note.is_empty() {
        String::new()
    } else {
        format!("<em>{}</em>", esc(note))
    };
    format!(
        "<div class=\"stat\"><div class=\"k\">{}</div><div class=\"v\">{}{extra}</div></div>",
        esc(label),
        esc(&json_text(value)),
    )
}

pub fn ratings(pairs: &[(String, String)]) -> String {
    if pairs.is_empty() {
        return String::new();
    }
    let rows = pairs
        .iter()
        .map(|(k, v)| {
            format!(
                "<div class=\"rate\"><span>{}</span><b>{}</b></div>",
                esc(k),
                esc(v)
            )
        })
        .collect::<String>();
    format!("<div class=\"ratings\">{rows}</div>")
}

fn initials(name: &str) -> String {
    let parts: Vec<&str> = name
        .split_whitespace()
        .filter(|part| !part.is_empty())
        .collect();
    match parts.as_slice() {
        [] => "?".into(),
        [one] => one.chars().take(2).collect::<String>().to_uppercase(),
        [first, .., last] => format!(
            "{}{}",
            first.chars().next().unwrap_or('?'),
            last.chars().next().unwrap_or('?')
        )
        .to_uppercase(),
    }
}

pub fn sheet(pc: &Value, system: &Value) -> String {
    let hp = pc.get("hp").cloned().unwrap_or(Value::from(0));
    let max = pc.get("max_hp").cloned().unwrap_or(Value::from(0));
    let sheet_kind = system
        .get("sheet")
        .and_then(Value::as_str)
        .unwrap_or("dice");
    let mut tiles = String::new();
    let mut extra = String::new();
    match sheet_kind {
        "percentile" => {
            let chars = pc.get("characteristics").cloned().unwrap_or(Value::Null);
            for key in ["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"] {
                if let Some(value) = chars.get(key) {
                    tiles.push_str(&stat(key, value, ""));
                }
            }
            if let Some(skills) = pc.get("skills").and_then(Value::as_object) {
                let mut rows: Vec<(String, String)> = skills
                    .iter()
                    .map(|(k, v)| (k.clone(), json_text(v)))
                    .collect();
                rows.sort_by(|a, b| {
                    json_i64(&Value::from(b.1.parse::<i64>().unwrap_or(0)))
                        .cmp(&json_i64(&Value::from(a.1.parse::<i64>().unwrap_or(0))))
                });
                extra.push_str(&ratings(&rows.into_iter().take(10).collect::<Vec<_>>()));
            }
        }
        "dice" => {
            for attr in DICE_ATTRS {
                let pts = pc
                    .pointer(&format!("/stats/{attr}"))
                    .cloned()
                    .unwrap_or(Value::from(0));
                let prof = pc
                    .pointer(&format!("/proficiency/{attr}"))
                    .map(json_i64)
                    .unwrap_or(0);
                tiles.push_str(&stat(
                    attr,
                    &pts,
                    &if prof != 0 {
                        signed(prof)
                    } else {
                        String::new()
                    },
                ));
            }
        }
        "quorum" => {}
        _ => {
            let mods = pc
                .get("modifiers")
                .or_else(|| pc.get("abilities"))
                .or_else(|| pc.get("attributes"))
                .or_else(|| pc.get("stats"))
                .cloned()
                .unwrap_or(Value::Null);
            if let Some(object) = mods.as_object() {
                let names: Vec<String> = system
                    .get("attributes")
                    .and_then(Value::as_array)
                    .map(|rows| {
                        rows.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect()
                    })
                    .unwrap_or_else(|| object.keys().cloned().collect());
                for name in names {
                    tiles.push_str(&stat(
                        &name,
                        object.get(&name).unwrap_or(&Value::from(0)),
                        "",
                    ));
                }
            }
        }
    }
    if sheet_kind != "percentile" && sheet_kind != "quorum" {
        if let Some(ac) = pc.get("ac") {
            tiles.push_str(&stat("AC", ac, ""));
        }
    }
    let who = pc.get("name").and_then(Value::as_str).unwrap_or("You");
    let portrait = pc
        .get("portrait")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let portrait_html = if portrait.is_empty() {
        format!(
            "<div class=\"sheet-portrait\" aria-hidden=\"true\"><div class=\"mono\">{}</div></div>",
            esc(&initials(who))
        )
    } else {
        format!(
            "<div class=\"sheet-portrait\"><img src=\"{}\" alt=\"\"></div>",
            esc(portrait)
        )
    };
    let head = format!(
        "<div class=\"sheet-hero\">{portrait_html}<div class=\"hero-name\">{}</div></div>",
        esc(who)
    );
    if sheet_kind == "quorum" {
        return head;
    }
    let mind_label = system
        .pointer("/labels/sanity")
        .and_then(Value::as_str)
        .unwrap_or("Sanity");
    let mind = if system.get("sanity") == Some(&Value::Bool(false)) || sheet_kind == "quorum" {
        String::new()
    } else {
        track(
            mind_label,
            pc.get("sanity").unwrap_or(&Value::Null),
            pc.get("max_sanity").unwrap_or(&Value::Null),
            "mind",
        )
    };
    format!(
        "{head}{}{mind}<div class=\"stats\">{tiles}</div>{extra}",
        track("Body", &hp, &max, "")
    )
}

pub fn pack(items: &Value) -> String {
    let rows = items.as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return "<div class=\"empty-state\"><b>Empty</b>You stepped off with nothing.</div>".into();
    }
    rows.iter()
        .map(|card| {
            let kind = esc(card.get("kind").and_then(Value::as_str).unwrap_or("item"));
            let name = esc(card.get("name").and_then(Value::as_str).unwrap_or("Item"));
            let unread = card.get("unread").and_then(Value::as_bool).unwrap_or(false);
            let mark = if unread {
                "<span class=\"pack-unread\" title=\"Not yet looked at\" aria-label=\"Unread\">?</span>"
            } else {
                ""
            };
            let unread_class = if unread { " unread" } else { "" };
            if card.get("readable").and_then(Value::as_bool).unwrap_or(false) {
                if let Some(id) = card.get("id").and_then(Value::as_str) {
                    return format!(
                        "<button type=\"button\" class=\"pack-card readable{unread_class}\" data-read=\"{}\" title=\"Read {name}\">{mark}<div class=\"k\">{kind}</div><div class=\"n\">{name}</div><div class=\"hint\">Tap to read</div></button>",
                        esc(id)
                    );
                }
            }
            format!("<div class=\"pack-card{unread_class}\">{mark}<div class=\"k\">{kind}</div><div class=\"n\">{name}</div></div>")
        })
        .collect()
}

pub fn ways(exits: &Value) -> String {
    let rows = exits.as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return String::new();
    }
    let buttons = rows
        .iter()
        .filter(|exit| exit.get("known").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|exit| {
            let id = exit.get("id").and_then(Value::as_str)?;
            let name = exit.get("name").and_then(Value::as_str).unwrap_or(id);
            let locked = exit.get("locked").and_then(Value::as_bool).unwrap_or(false);
            Some(format!(
                "<button class=\"way\" data-location=\"{}\" {}>{}</button>",
                esc(id),
                if locked { "disabled" } else { "" },
                esc(name)
            ))
        })
        .collect::<String>();
    if buttons.is_empty() {
        String::new()
    } else {
        format!("<div class=\"ways\"><div class=\"who\">Ways out</div><div class=\"way-row\">{buttons}</div></div>")
    }
}

pub fn authored_play(state: &Value, show_actions: bool) -> (String, String) {
    let Some(authored) = state.get("authored").filter(|value| value.is_object()) else {
        return (String::new(), String::new());
    };
    if state.get("seated") == Some(&Value::Bool(false)) || state.get("party_sheets").is_some() {
        return (String::new(), String::new());
    }
    let resources = authored
        .get("resources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let meters = resources
        .iter()
        .map(|row| {
            track(
                row.get("label")
                    .or_else(|| row.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
                row.get("current").unwrap_or(&Value::Null),
                row.get("maximum").unwrap_or(&Value::Null),
                "",
            )
        })
        .collect::<String>();
    let tracks = authored
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| {
            let clock = row.get("kind").and_then(Value::as_str) == Some("clock");
            format!(
                "<div class=\"authored-track\"><div class=\"hint\">{}</div>{}</div>",
                if clock { "Clock" } else { "Track" },
                track(
                    row.get("label")
                        .or_else(|| row.get("id"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                    row.get("current").unwrap_or(&Value::Null),
                    row.get("maximum").unwrap_or(&Value::Null),
                    if clock { "mind" } else { "" },
                )
            )
        })
        .collect::<String>();
    let readouts = format!(
        "<div class=\"seen\"><div class=\"who\">Resources</div>{meters}</div><div class=\"seen\"><div class=\"who\">Tracks & clocks</div>{tracks}</div>"
    );
    if !show_actions {
        return (readouts, String::new());
    }
    let waiting = authored
        .get("waiting")
        .and_then(Value::as_str)
        .or_else(|| state.get("waiting").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    let actions = authored
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|action| action.get("id").and_then(Value::as_str).is_some())
        .map(|action| {
            let id = action.get("id").and_then(Value::as_str).unwrap_or("");
            let label = action.get("label").and_then(Value::as_str).unwrap_or(id);
            let blocked = action
                .get("blocked")
                .and_then(Value::as_str)
                .filter(|reason| !reason.is_empty())
                .unwrap_or(waiting);
            let hint = if blocked.is_empty() || blocked == waiting {
                String::new()
            } else {
                format!("<div class=\"hint\">{}</div>", esc(blocked))
            };
            let spec = serde_json::json!({"type": "kernel_action", "action": id});
            let button = if action.get("target").and_then(Value::as_str) == Some("actor") {
                action
                    .get("targets")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|target| {
                        let tid = target.get("id").and_then(Value::as_str)?;
                        let name = target.get("name").and_then(Value::as_str).unwrap_or(tid);
                        let mut spec = spec.clone();
                        spec["target"] = Value::String(tid.to_string());
                        Some(chip(
                            &format!("{label} · {name}"),
                            &spec,
                            !blocked.is_empty(),
                        ))
                    })
                    .collect::<String>()
            } else {
                chip(label, &spec, !blocked.is_empty())
            };
            format!(
                "<div class=\"seen\"><div class=\"skill-name\">{}</div>{hint}{button}</div>",
                esc(label),
            )
        })
        .collect::<String>();
    let play = if actions.is_empty() {
        String::new()
    } else {
        format!("<div class=\"seen\"><div class=\"who\">Actions</div><div class=\"hand\">{actions}</div></div>")
    };
    (readouts, format!("{}{play}", roll_wait(state)))
}

/// What the table is waiting for, once, with Continue for the seat that may press it.
pub fn roll_wait(state: &Value) -> String {
    let waiting = state
        .pointer("/authored/waiting")
        .and_then(Value::as_str)
        .filter(|line| !line.trim().is_empty())
        .or_else(|| state.get("waiting").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    if waiting.is_empty() {
        return String::new();
    }
    format!(
        "{}<p class=\"wait-line\" role=\"status\" aria-live=\"polite\">{}</p>",
        continue_roll(state, waiting),
        esc(waiting)
    )
}

fn continue_roll(state: &Value, waiting: &str) -> String {
    if waiting != "Waiting for the roll" {
        return String::new();
    }
    if state.get("roll_continue") == Some(&Value::Bool(false)) {
        return String::new();
    }
    chip(
        "Continue",
        &serde_json::json!({"type": "continue_roll"}),
        false,
    )
}

pub fn chip(label: &str, spec: &Value, disabled: bool) -> String {
    format!(
        "<button type=\"button\" class=\"skill panel-chip\" data-act=\"{}\" aria-label=\"{}\" {}><div class=\"skill-name\">{}</div></button>",
        esc(&spec.to_string()),
        esc(label),
        if disabled { "disabled" } else { "" },
        esc(label)
    )
}

/// Desk rail panels other than Play live inside `#rail-scroll`.
pub fn rail_scroll_open(panel: &str) -> bool {
    !panel.is_empty() && panel != "play"
}

/// A fiction line the player can edit before sending. Used when the move needs
/// text the chip cannot send on its own.
pub fn suggest_chip(label: &str, line: &str) -> String {
    format!(
        "<button type=\"button\" class=\"skill panel-chip\" data-suggest=\"{}\" aria-label=\"{}\"><div class=\"skill-name\">{}</div></button>",
        esc(line),
        esc(label),
        esc(label)
    )
}

pub fn card_plays(hand: &Value) -> String {
    let rows = hand.as_array().cloned().unwrap_or_default();
    rows.iter()
        .flat_map(|card| {
            let item = card.get("id").and_then(Value::as_str).unwrap_or("");
            let name = card.get("name").and_then(Value::as_str).unwrap_or(item);
            card.get("abilities")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|ability| {
                    let ability_id = ability
                        .get("id")
                        .or_else(|| ability.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let label = ability
                        .get("label")
                        .or_else(|| ability.get("name"))
                        .and_then(Value::as_str)
                        .unwrap_or(ability_id);
                    let affordable = ability.get("affordable").and_then(Value::as_bool).unwrap_or(true);
                    format!(
                        "<button type=\"button\" class=\"skill\" data-use-item=\"{}\" data-use-ability=\"{}\" {}><div class=\"skill-name\">{} · {}</div></button>",
                        esc(item),
                        esc(ability_id),
                        if affordable { "" } else { "disabled" },
                        esc(name),
                        esc(label)
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn empty_authored_actions_do_not_paint_a_blank_heading() {
        let state = json!({
            "authored": {"actions": [], "resources": []},
            "seated": true
        });
        let (_resources, actions) = authored_play(&state, true);
        assert!(
            actions.is_empty(),
            "an empty authored action list must not leave an Actions heading: {actions}"
        );
    }

    #[test]
    fn pack_rail_opens_the_scroll_panel() {
        assert!(rail_scroll_open("pack"));
        assert!(rail_scroll_open("you"));
        assert!(!rail_scroll_open("play"));
        assert!(!rail_scroll_open(""));
    }

    #[test]
    fn authored_play_shows_the_wait_line() {
        let (_resources, actions) = authored_play(
            &json!({
                "authored": {
                    "waiting": "Waiting for the roll",
                    "resources": [],
                    "actions": [{"id": "strike", "label": "Strike", "target": "self"}]
                }
            }),
            true,
        );
        assert!(actions.contains("Waiting for the roll"));
        assert!(actions.contains("wait-line"));
        assert!(actions.contains("disabled"));
        assert_eq!(actions.matches("Waiting for the roll").count(), 1);
        assert!(actions.contains("continue_roll"));
    }

    #[test]
    fn a_null_authored_panel_does_not_repeat_the_wait_line() {
        let (resources, actions) = authored_play(
            &json!({
                "authored": null,
                "waiting": "Waiting for the roll"
            }),
            true,
        );
        assert!(resources.is_empty());
        assert!(actions.is_empty());
    }
}
