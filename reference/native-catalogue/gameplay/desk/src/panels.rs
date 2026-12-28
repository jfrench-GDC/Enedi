//! Desk panel markup. Family modules still register their own sheets.

use serde_json::{json, Map, Value};

pub fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

pub fn signed(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value >= 0.0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

pub fn track(label: &str, current: &Value, max: &Value, kind: &str) -> String {
    let top = number(max);
    let span = if top.is_finite() && top > 0.0 {
        top
    } else {
        1.0
    };
    let now = number(current);
    let pct = if now.is_finite() {
        (now / span * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let bar = if kind == "mind" { "bar mind" } else { "bar" };
    format!(
        "<div class=\"track\"><span>{}</span><div class=\"{bar}\"><i style=\"width:{pct}%\"></i></div><b>{}/{}</b></div>",
        esc(label),
        esc(&display(current)),
        esc(&display(max)),
    )
}

pub fn stat(label: &str, value: &str, note: &str) -> String {
    let extra = if note.is_empty() {
        String::new()
    } else {
        format!("<em>{}</em>", esc(note))
    };
    format!(
        "<div class=\"stat\"><div class=\"k\">{}</div><div class=\"v\">{}{extra}</div></div>",
        esc(label),
        esc(value),
    )
}

pub fn ratings(pairs: &Value) -> String {
    let rows = pairs.as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        return String::new();
    }
    let body = rows
        .iter()
        .map(|row| {
            let key = row.get(0).map(display).unwrap_or_default();
            let value = row.get(1).map(display).unwrap_or_default();
            format!(
                "<div class=\"rate\"><span>{}</span><b>{}</b></div>",
                esc(&key),
                esc(&value)
            )
        })
        .collect::<String>();
    format!("<div class=\"ratings\">{body}</div>")
}

pub fn list_block(title: &str, rows: &Value) -> String {
    let items: Vec<String> = rows
        .as_array()
        .into_iter()
        .flatten()
        .map(display)
        .filter(|row| !row.is_empty())
        .collect();
    if items.is_empty() {
        return String::new();
    }
    let head = if title.is_empty() {
        String::new()
    } else {
        format!("<div class=\"who\">{}</div>", esc(title))
    };
    let body = items
        .iter()
        .map(|row| format!("<div class=\"stack-line\">{}</div>", esc(row)))
        .collect::<String>();
    format!("{head}<div class=\"stack-list\">{body}</div>")
}

pub fn section(who: &str, body: &str) -> String {
    if body.is_empty() {
        return String::new();
    }
    let head = if who.is_empty() {
        String::new()
    } else {
        format!("<div class=\"who\">{}</div>", esc(who))
    };
    format!("<div class=\"seen\">{head}{body}</div>")
}

pub fn pack_cards(items: &Value) -> String {
    items
        .as_array()
        .into_iter()
        .flatten()
        .filter(|card| !card.is_null())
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
            if card.get("readable").and_then(Value::as_bool).unwrap_or(false)
                && card.get("id").and_then(Value::as_str).is_some_and(|id| !id.is_empty())
            {
                let id = esc(card.get("id").and_then(Value::as_str).unwrap_or(""));
                let title = if unread {
                    format!("Unread — tap to read {name}")
                } else {
                    format!("Read {name}")
                };
                let hint = if unread {
                    "Unread — tap to read"
                } else {
                    "Tap to read"
                };
                format!(
                    "<button type=\"button\" class=\"pack-card readable{unread_class}\" data-read=\"{id}\"\n          title=\"{title}\">\n          {mark}\n          <div class=\"k\">{kind}</div>\n          <div class=\"n\">{name}</div>\n          <div class=\"hint\">{hint}</div>\n        </button>"
                )
            } else {
                format!(
                    "<div class=\"pack-card{unread_class}\">{mark}<div class=\"k\">{kind}</div><div class=\"n\">{name}</div></div>"
                )
            }
        })
        .collect()
}

pub fn framed_pack(label: &str, items: &Value, empty_html: Option<&str>) -> String {
    let title = if label.is_empty() { "Pack" } else { label };
    let list = items.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return empty_html.map(str::to_string).unwrap_or_else(|| {
            format!(
                "<div class=\"empty-state\"><b>{}</b>Nothing carried yet.</div>",
                esc(title)
            )
        });
    }
    section(title, &pack_cards(items))
}

pub fn pack_label(state: &Value, fallback: &str) -> String {
    let sys = state.get("system").cloned().unwrap_or(Value::Null);
    text(sys.pointer("/rail/pack"))
        .or_else(|| text(sys.pointer("/labels/pack")))
        .or_else(|| {
            if fallback.is_empty() {
                None
            } else {
                Some(fallback.to_string())
            }
        })
        .unwrap_or_else(|| "Pack".into())
}

pub fn plays_block(chips: &str) -> String {
    if chips.is_empty() {
        String::new()
    } else {
        format!("<div class=\"plays\">{chips}</div>")
    }
}

pub fn append_plays(parts: &Value, html: &str, place: &str) -> Value {
    let mut next = parts.as_object().cloned().unwrap_or_default();
    if html.is_empty() {
        return Value::Object(next);
    }
    let actions = next
        .get("actions")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let open = "<div class=\"plays\">";
    let close = "</div>";
    if let Some(at) = actions.find(open) {
        if let Some(end) = actions[at..].find(close).map(|rel| at + rel) {
            if end > at {
                let inner = if html.contains(open) {
                    let start = html.find(open).unwrap_or(0) + open.len();
                    let stop = html.rfind(close).unwrap_or(html.len());
                    html[start..stop].to_string()
                } else {
                    html.to_string()
                };
                let merged = if place == "before" {
                    format!(
                        "{}{}{}",
                        &actions[..at + open.len()],
                        inner,
                        &actions[at + open.len()..]
                    )
                } else {
                    format!("{}{}{}", &actions[..end], inner, &actions[end..])
                };
                next.insert("actions".into(), Value::String(merged));
                return Value::Object(next);
            }
        }
    }
    let merged = if place == "before" {
        format!("{html}{actions}")
    } else if let Some(well) = actions.find("<div class=\"dice-well\">") {
        format!("{}{html}{}", &actions[..well], &actions[well..])
    } else if actions.is_empty() {
        html.to_string()
    } else {
        format!("{actions}{html}")
    };
    next.insert("actions".into(), Value::String(merged));
    Value::Object(next)
}

pub fn icon_label(id: &str) -> String {
    match id {
        "skull" => "Skull".into(),
        "elder_sign" => "Elder Sign".into(),
        "tentacle" => "Tentacle".into(),
        "scroll" => "Scroll".into(),
        other => other.into(),
    }
}

pub fn authored_play(state: &Value, show_actions: bool) -> Value {
    let Some(authored) = state.get("authored").filter(|value| value.is_object()) else {
        return json!({});
    };
    if state.get("seated") == Some(&Value::Bool(false)) || state.get("party_sheets").is_some() {
        return json!({});
    }
    let resources = authored
        .get("resources")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let labels: Map<String, Value> = resources
        .iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?;
            Some((
                id.to_string(),
                Value::String(
                    row.get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                ),
            ))
        })
        .collect();
    let meters = resources
        .iter()
        .map(|row| {
            let id = row.get("id").and_then(Value::as_str).unwrap_or("");
            let label = labels.get(id).and_then(Value::as_str).unwrap_or(id);
            track(
                label,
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
            let kind = if clock {
                if row.get("filled") == Some(&Value::Bool(true)) {
                    "Clock · Filled"
                } else {
                    "Clock"
                }
            } else {
                "Track"
            };
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .or_else(|| row.get("id").and_then(Value::as_str))
                .unwrap_or("");
            format!(
                "<div class=\"authored-track\"><div class=\"hint\">{kind}</div>\n        {}</div>",
                track(
                    label,
                    row.get("current").unwrap_or(&Value::Null),
                    row.get("maximum").unwrap_or(&Value::Null),
                    if clock { "mind" } else { "" },
                )
            )
        })
        .collect::<String>();
    let readouts = section("Resources", &meters) + &section("Tracks & clocks", &tracks);
    if !show_actions {
        return json!({ "authored_resources": readouts });
    }
    let hand_rows = authored
        .get("hand")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let hand: Map<String, Value> = hand_rows
        .iter()
        .filter_map(|card| {
            let id = card.get("id").and_then(Value::as_str)?;
            Some((
                id.to_string(),
                Value::String(
                    card.get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                ),
            ))
        })
        .collect();
    let action_labels: Map<String, Value> = authored
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|action| {
            let id = action.get("id").and_then(Value::as_str)?;
            Some((
                id.to_string(),
                Value::String(
                    action
                        .get("label")
                        .and_then(Value::as_str)
                        .unwrap_or(id)
                        .to_string(),
                ),
            ))
        })
        .collect();
    let icons = authored
        .get("icons")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let vocabulary = if icons.is_empty() {
        String::new()
    } else {
        let line = icons
            .iter()
            .filter_map(Value::as_str)
            .map(icon_label)
            .collect::<Vec<_>>()
            .join(" · ");
        list_block("Icons", &json!([line]))
    };
    let cards = if authored.get("hand").and_then(Value::as_array).is_some() {
        if hand_rows.is_empty() {
            section("Hand", "<p class=\"empty-line\">No cards in hand.</p>")
        } else {
            let body = hand_rows
                .iter()
                .map(|card| {
                    let id = card.get("id").and_then(Value::as_str).unwrap_or("");
                    let counts = icons
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|icon| {
                            card.get("icons")
                                .and_then(Value::as_object)
                                .is_some_and(|map| map.contains_key(*icon))
                        })
                        .map(|icon| {
                            format!(
                                "{} {}",
                                display(
                                    card.pointer(&format!("/icons/{icon}"))
                                        .unwrap_or(&Value::Null)
                                ),
                                icon_label(icon)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let plays = card
                        .get("plays")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .filter_map(Value::as_str)
                        .map(|play| {
                            action_labels
                                .get(play)
                                .and_then(Value::as_str)
                                .unwrap_or(play)
                                .to_string()
                        })
                        .collect::<Vec<_>>()
                        .join(" · ");
                    let mut html = format!(
                        "<div class=\"skill\"><div class=\"skill-name\">{}</div>",
                        esc(hand.get(id).and_then(Value::as_str).unwrap_or(id))
                    );
                    if !counts.is_empty() {
                        html.push_str(&format!(
                            "\n          <div class=\"hint\">{}</div>",
                            esc(&counts)
                        ));
                    }
                    if !plays.is_empty() {
                        html.push_str(&format!(
                            "\n          <div class=\"hint\">Plays: {}</div>",
                            esc(&plays)
                        ));
                    }
                    html.push_str("</div>");
                    html
                })
                .collect::<String>();
            section("Hand", &format!("<div class=\"hand\">{body}</div>"))
        }
    } else {
        String::new()
    };
    let actions = authored
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|action| {
            action
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
        })
        .map(|action| action_card(action, &labels, &hand))
        .collect::<String>();
    let actions_html = if actions.is_empty() {
        String::new()
    } else {
        format!("<div class=\"hand\">{actions}</div>")
    };
    json!({
        "authored_resources": readouts,
        "authored_actions": format!("{vocabulary}{cards}{}", section("Actions", &actions_html)),
    })
}

fn action_card(action: &Value, labels: &Map<String, Value>, hand: &Map<String, Value>) -> String {
    let id = action.get("id").and_then(Value::as_str).unwrap_or("");
    let label = action.get("label").and_then(Value::as_str).unwrap_or(id);
    let cost = action
        .get("cost")
        .and_then(Value::as_object)
        .map(|cost| {
            cost.iter()
                .map(|(key, amount)| {
                    format!(
                        "{} {}",
                        display(amount),
                        labels.get(key).and_then(Value::as_str).unwrap_or(key)
                    )
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let spec = json!({"type": "kernel_action", "action": id});
    let targeted = action.get("target").and_then(Value::as_str) == Some("actor");
    let targets: Vec<&Value> = action
        .get("targets")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|target| {
            target
                .get("id")
                .and_then(Value::as_str)
                .is_some_and(|id| !id.is_empty())
        })
        .collect();
    let blocked = text(action.get("blocked")).unwrap_or_else(|| {
        if targeted && targets.is_empty() {
            "No available target".into()
        } else {
            String::new()
        }
    });
    let buttons = if targeted {
        targets
            .iter()
            .map(|target| {
                let target_id = target.get("id").and_then(Value::as_str).unwrap_or("");
                let name = target
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(target_id);
                let mut act = spec.clone();
                act["target"] = json!(target_id);
                chip(
                    &format!("{label} · {name}"),
                    "",
                    Some(&act),
                    target.get("kind").and_then(Value::as_str).unwrap_or(""),
                    !blocked.is_empty(),
                )
            })
            .collect::<String>()
    } else if action.get("target").and_then(Value::as_str) == Some("self") {
        chip(label, "", Some(&spec), "", !blocked.is_empty())
    } else {
        String::new()
    };
    let card = action.get("card").and_then(Value::as_str).map(|card_id| {
        format!(
            "Card: {} · {} {}",
            hand.get(card_id).and_then(Value::as_str).unwrap_or(card_id),
            display(action.get("icon_cost").unwrap_or(&Value::Null)),
            icon_label(action.get("icon").and_then(Value::as_str).unwrap_or(""))
        )
    });
    let bands = action
        .pointer("/roll/outcomes")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|band| {
            let min = display(band.get("min").unwrap_or(&Value::Null));
            let max = display(band.get("max").unwrap_or(&Value::Null));
            let name = band
                .get("label")
                .and_then(Value::as_str)
                .or_else(|| band.get("id").and_then(Value::as_str))
                .unwrap_or("");
            if min == max {
                format!("{min} {name}")
            } else {
                format!("{min}–{max} {name}")
            }
        })
        .collect::<Vec<_>>();
    let sides = action
        .pointer("/roll/sides")
        .map(display)
        .unwrap_or_default();
    let details = [
        if cost.is_empty() { "Free".into() } else { cost },
        card.unwrap_or_default(),
        if bands.is_empty() {
            String::new()
        } else {
            format!("d{sides} · {}", bands.join(" · "))
        },
        blocked,
    ];
    let lines = details
        .iter()
        .filter(|line| !line.is_empty())
        .map(|line| format!("<div class=\"hint\">{}</div>", esc(line)))
        .collect::<String>();
    format!(
        "<div class=\"seen\"><div class=\"skill-name\">{}</div>\n        {lines}{buttons}</div>",
        esc(label)
    )
}

pub(crate) fn chip(
    label: &str,
    text: &str,
    act: Option<&Value>,
    hint: &str,
    disabled: bool,
) -> String {
    let disabled_attr = if disabled { "disabled" } else { "" };
    let hint_html = if hint.is_empty() {
        String::new()
    } else {
        format!("<div class=\"hint\">{}</div>", esc(hint))
    };
    if let Some(spec) = act.filter(|spec| spec.get("type").and_then(Value::as_str).is_some()) {
        let encoded = esc(&spec.to_string());
        let kernel =
            if spec.get("type").and_then(Value::as_str) == Some("kernel_action") && !disabled {
                " data-kernel-ready"
            } else {
                ""
            };
        format!(
            "<button type=\"button\" class=\"skill panel-chip\" data-act=\"{encoded}\"{kernel} {disabled_attr}>\n        <div class=\"skill-name\">{}</div>{hint_html}</button>",
            esc(label)
        )
    } else {
        format!(
            "<button type=\"button\" class=\"skill panel-chip\" data-suggest=\"{}\" {disabled_attr}>\n      <div class=\"skill-name\">{}</div>{hint_html}</button>",
            esc(text),
            esc(label)
        )
    }
}

fn number(value: &Value) -> f64 {
    match value {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => s.parse().unwrap_or(f64::NAN),
        Value::Bool(true) => 1.0,
        Value::Bool(false) => 0.0,
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(v) => v.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_track_clamps_the_bar_and_escapes_the_label() {
        let html = track("Light <dock>", &json!(3), &json!(4), "");
        assert!(html.contains("Light &lt;dock&gt;"));
        assert!(html.contains("width:75%"));
        assert!(html.contains("<b>3/4</b>"));
    }

    #[test]
    fn a_pack_label_prefers_the_authored_rail() {
        let state = json!({"system": {"rail": {"pack": "Satchel"}, "labels": {"pack": "Bag"}}});
        assert_eq!(pack_label(&state, "Pack"), "Satchel");
    }

    #[test]
    fn authored_play_stays_empty_when_the_seat_is_unclaimed() {
        let state = json!({"seated": false, "authored": {"resources": []}});
        assert_eq!(authored_play(&state, true), json!({}));
    }
}
