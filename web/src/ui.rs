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

/// The numbers a written book declares for its characters, under its own labels.
fn declared(pc: &Value, system: &Value, kind: &str) -> String {
    if kind == "attributes" {
        return system
            .get("attributes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(|name| {
                let value = ["stats", "modifiers", "attributes"]
                    .iter()
                    .find_map(|key| pc.get(*key)?.get(name))
                    .cloned()
                    .unwrap_or(Value::from(0));
                stat(name, &value, "")
            })
            .collect();
    }
    system
        .pointer("/character/fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?;
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| {
                    let words = id.replace(['-', '_'], " ");
                    let mut letters = words.chars();
                    letters
                        .next()
                        .map(|first| first.to_uppercase().chain(letters).collect())
                        .unwrap_or_default()
                });
            Some(stat(&label, pc.get("fields")?.get(id)?, ""))
        })
        .collect()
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
        "written" => {
            tiles.push_str(&declared(pc, system, "attributes"));
            tiles.push_str(&declared(pc, system, "fields"));
        }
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
    if !["percentile", "quorum", "written"].contains(&sheet_kind) {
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
    // A book that runs its own procedures keeps health, if it has any, as one of
    // its own numbers. Nothing in it reads the built-in one.
    let own_rules = sheet_kind == "written"
        && system.get("runtime_status").and_then(Value::as_str) == Some("procedures");
    let body = if own_rules {
        String::new()
    } else {
        track("Body", &hp, &max, "")
    };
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
    format!("{head}{body}{mind}<div class=\"stats\">{tiles}</div>{extra}")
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

/// The phone's Place tab: where the seat is, as the story describes it.
pub fn place(state: &Value) -> String {
    let text = |key: &str| {
        let value = state.get("location").and_then(|row| row.get(key));
        value.and_then(Value::as_str).unwrap_or("").trim()
    };
    let name = if text("name").is_empty() {
        "Here"
    } else {
        text("name")
    };
    format!(
        "<div class=\"skill-name\">{}</div><p>{}</p>",
        esc(name),
        esc(text("description"))
    )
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
    let section = |title: &str, body: String| {
        if body.is_empty() {
            return String::new();
        }
        format!("<div class=\"seen\"><div class=\"who\">{title}</div>{body}</div>")
    };
    let readouts = [
        section("Resources", meters),
        section("Tracks & clocks", tracks),
        journey(authored),
    ]
    .concat();
    if !show_actions {
        return (format!("{readouts}{}", piles(authored)), String::new());
    }
    let waiting = authored
        .get("waiting")
        .and_then(Value::as_str)
        .or_else(|| state.get("waiting").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    let offered = rows(authored, "actions");
    let reason = |action: &Value| -> String {
        let reason = action.get("blocked").and_then(Value::as_str).unwrap_or("");
        reason.trim().to_string()
    };
    // The answers to an open question are offered beside actions that each say
    // why they wait. Only a list with no reasons of its own is held as a whole.
    let explained = offered.iter().any(|action| !reason(action).is_empty());
    let actions = offered
        .iter()
        .filter(|action| action.get("id").and_then(Value::as_str).is_some())
        .map(|action| {
            let id = action.get("id").and_then(Value::as_str).unwrap_or("");
            let label = action.get("label").and_then(Value::as_str).unwrap_or(id);
            let blocked = match reason(action) {
                own if own.is_empty() && !explained => waiting.to_string(),
                own => own,
            };
            let hint = if blocked.is_empty() || blocked == waiting {
                hint(&price(action, &resources))
            } else {
                hint(&blocked)
            };
            let spec = serde_json::json!({"type": "kernel_action", "action": id});
            let targets = rows(action, "targets");
            let aims = matches!(
                action.get("target").and_then(Value::as_str),
                Some("actor" | "other")
            );
            let button = if aims && !targets.is_empty() {
                targets
                    .iter()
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
            } else if let Some(most) = action.get("write").and_then(Value::as_i64) {
                let mut spec = spec;
                spec["text"] = Value::String(String::new());
                format!(
                    "<label class=\"cg-field\"><span class=\"cg-label\">{}</span><input id=\"write-{}\" type=\"text\" maxlength=\"{most}\" autocomplete=\"off\"></label>{}",
                    esc(label),
                    esc(id),
                    chip("Send", &spec, !blocked.is_empty()),
                )
            } else {
                chip(label, &spec, !blocked.is_empty())
            };
            format!("<div class=\"seen\">{button}{hint}</div>")
        })
        .collect::<String>();
    let play = if actions.is_empty() {
        String::new()
    } else {
        format!("<div class=\"seen\"><div class=\"who\">Actions</div><div class=\"hand\">{actions}</div></div>")
    };
    (
        readouts,
        format!(
            "{}{}{}{play}",
            roll_wait(state),
            block("Last roll", &rolled(authored)),
            piles(authored)
        ),
    )
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

fn named(row: &Value) -> &str {
    ["label", "name", "id"]
        .iter()
        .find_map(|key| row.get(*key).and_then(Value::as_str))
        .unwrap_or("")
}

fn hint(line: &str) -> String {
    if line.is_empty() {
        return String::new();
    }
    format!("<div class=\"hint\">{}</div>", esc(line))
}

/// What an action costs, in the names the book gives its numbers.
fn price(action: &Value, resources: &[Value]) -> String {
    let paid: Vec<String> = action
        .get("cost")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, amount)| amount.as_i64().is_some_and(|amount| amount > 0))
        .map(|(id, amount)| {
            let row = resources
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id));
            format!("{amount} {}", row.map_or(id.as_str(), named))
        })
        .collect();
    if paid.is_empty() {
        String::new()
    } else {
        format!("Costs {}", paid.join(", "))
    }
}

fn block(title: &str, lines: &[String]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let lines: String = lines
        .iter()
        .map(|line| format!("<p class=\"authored-line\">{}</p>", esc(line)))
        .collect();
    format!(
        "<div class=\"seen\"><div class=\"who\">{}</div>{lines}</div>",
        esc(title)
    )
}

/// Where this character stands, what they carry and what is upon them.
fn journey(authored: &Value) -> String {
    let Some(journey) = authored.get("journey").filter(|row| row.is_object()) else {
        return String::new();
    };
    let place: Vec<String> = ["place", "climate"]
        .iter()
        .filter_map(|key| journey.get(*key))
        .map(|row| named(row).to_string())
        .collect();
    let items: Vec<String> = rows(journey, "items")
        .iter()
        .map(|row| {
            let mut line = named(row).to_string();
            if row.get("worn") == Some(&Value::Bool(true)) {
                line.push_str(" (equipped)");
            }
            if let Some(left) = row.get("charges").and_then(Value::as_i64) {
                line.push_str(&format!(" · {left} left"));
            }
            line
        })
        .collect();
    let upon: Vec<String> = rows(journey, "statuses")
        .iter()
        .filter_map(|row| row.as_str().map(str::to_string))
        .chain(rows(journey, "tokens").iter().map(|row| {
            format!(
                "{} {}",
                named(row),
                row.get("count").unwrap_or(&Value::Null)
            )
        }))
        .collect();
    let foes: Vec<String> = rows(journey, "foes")
        .iter()
        .map(|row| {
            if row.get("down") == Some(&Value::Bool(true)) {
                return format!("{} · down", named(row));
            }
            let health = &row["health"];
            if health.is_null() {
                return named(row).to_string();
            }
            format!("{} · {} {}", named(row), named(health), health["current"])
        })
        .collect();
    [
        block("Where you are", &place),
        block("Carrying", &items),
        block("On you", &upon),
        block("Foes here", &foes),
    ]
    .concat()
}

/// A card's name, with what backs it where the book's cards cite others.
fn card_line(card: &Value) -> String {
    let cites: Vec<&str> = rows(card, "cites")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    if !cites.is_empty() {
        format!("{} (backed by {})", named(card), cites.join(", "))
    } else if card.get("gap") == Some(&Value::Bool(true)) {
        format!("{} (nothing backs it yet)", named(card))
    } else {
        named(card).to_string()
    }
}

/// Each pile this seat may see: its cards where they are open, else a count.
/// The dice of the last action, in words.
fn rolled(authored: &Value) -> Vec<String> {
    let rolls = authored
        .get("rolled")
        .map_or(&[][..], |row| rows(row, "rolls"));
    let word = |roll: &Value, key: &str| {
        let word = roll.get(key).and_then(Value::as_str).unwrap_or("");
        word.to_string()
    };
    rolls
        .iter()
        .map(|roll| {
            let who: Vec<String> = [word(roll, "by"), word(roll, "label")]
                .into_iter()
                .filter(|word| !word.is_empty())
                .collect();
            let faces: Vec<String> = rows(roll, "dice")
                .iter()
                .filter(|die| die.get("shows").is_none())
                .filter_map(|die| die.get("face").and_then(Value::as_i64))
                .map(|face| face.to_string())
                .collect();
            let dice = if faces.is_empty() {
                String::new()
            } else {
                format!("Dice {}. ", faces.join(", "))
            };
            format!("{}: {dice}{}", who.join(" · "), word(roll, "says"))
        })
        .collect()
}

fn piles(authored: &Value) -> String {
    let lines: Vec<String> = rows(authored, "zones")
        .iter()
        .map(|row| {
            let cards: Vec<String> = rows(row, "cards").iter().map(card_line).collect();
            let count = row.get("count").and_then(Value::as_i64).unwrap_or(0);
            let held = match (cards.is_empty(), count) {
                (false, _) => cards.join(", "),
                (true, 0) => "empty".into(),
                (true, 1) => "1 card".into(),
                (true, _) => format!("{count} cards"),
            };
            format!("{}: {held}", named(row))
        })
        .collect();
    block("Cards", &lines)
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
    fn the_last_roll_is_told_with_its_dice() {
        let (_, play) = authored_play(
            &serde_json::json!({"authored": {"actions": [], "rolled": {"number": 2, "rolls": [
                {"by": "Ada", "label": "Climb", "dice": [{"sides": 20, "face": 9}], "says": "Total 11 with +2"},
                {"by": "Ada", "label": "Round", "dice": [{"sides": 4, "face": 2, "shows": {"Wit": 1}}], "says": "Wit 1"}]}}}),
            true,
        );
        assert!(
            play.contains("Ada · Climb: Dice 9. Total 11 with +2"),
            "{play}"
        );
        assert!(play.contains("Ada · Round: Wit 1"), "{play}");
    }

    #[test]
    fn a_written_sheet_shows_only_the_numbers_its_book_declares() {
        let pc = json!({"name": "Ada", "hp": 10, "max_hp": 10, "ac": 10,
            "modifiers": {"STR": 2}, "fields": {"sea-legs": 3}});
        let mut system = json!({"sheet": "written", "runtime_status": "procedures",
            "sanity": false, "attributes": [],
            "character": {"fields": [{"id": "sea-legs", "min": 0, "max": 5}]}});
        let seen = sheet(&pc, &system);
        assert!(seen.contains("Sea legs") && seen.contains(">3<"), "{seen}");
        for built_in in ["STR", ">AC<", "Body", "sea-legs"] {
            assert!(!seen.contains(built_in), "{built_in}: {seen}");
        }
        system["attributes"] = json!(["STR"]);
        assert!(sheet(&pc, &system).contains("STR"), "an authored one shows");
    }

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
    fn a_question_in_the_players_own_words_has_a_box() {
        let (_seen, play) = authored_play(
            &json!({"authored": {
                "zones": [{"id": "wall", "label": "The wall", "count": 2, "cards": [
                    {"id": "a", "label": "It turns", "cites": ["A torn map"]},
                    {"id": "b", "label": "It <holds>", "gap": true}]}],
                "actions": [{"id": "answer-9-write", "label": "What do you say?",
                             "target": "self", "blocked": "", "write": 200}]
            }}),
            true,
        );
        assert!(play.contains("id=\"write-answer-9-write\""), "{play}");
        assert!(play.contains("maxlength=\"200\""), "{play}");
        assert!(play.contains("&quot;text&quot;:&quot;&quot;"), "{play}");
        assert!(play.contains("It turns (backed by A torn map)"), "{play}");
        assert!(
            play.contains("It &lt;holds&gt; (nothing backs it yet)"),
            "{play}"
        );
    }

    #[test]
    fn a_seat_reads_its_place_kit_and_piles_and_aims_at_what_it_is_offered() {
        let (seen, play) = authored_play(
            &json!({"authored": {
                "resources": [{"id": "resource-1", "label": "Coin", "current": 3, "maximum": 9}],
                "journey": {
                    "place": {"id": "p", "name": "The <quay>"},
                    "climate": {"id": "c", "label": "Fog"},
                    "items": [{"id": "1", "item": "x", "label": "Boat hook", "worn": true, "charges": 2}],
                    "statuses": ["Soaked"],
                    "tokens": [{"id": "t", "label": "Ember", "count": 2}],
                    "foes": [{"id": "e", "name": "Eel", "down": false,
                              "health": {"label": "Grit", "current": 4}},
                             {"id": "c", "name": "Crab", "down": false}]
                },
                "zones": [{"id": "hand", "label": "Hand", "count": 1, "cards": [{"id": "s", "label": "Spark"}]},
                          {"id": "deck", "label": "Deck", "count": 2}],
                "actions": [
                    {"id": "gaff", "label": "Gaff", "target": "other", "cost": {"resource-1": 2},
                     "targets": [{"id": "e", "name": "Eel"}], "blocked": ""},
                    {"id": "slip", "label": "Slip", "target": "other", "cost": {}, "targets": [],
                     "blocked": "No available target"}
                ]
            }}),
            true,
        );
        for line in [
            "The &lt;quay&gt;",
            "Fog",
            "Boat hook (equipped) · 2 left",
            "Soaked",
            "Ember 2",
            "Eel · Grit 4",
            "Crab",
        ] {
            assert!(seen.contains(line), "{line}: {seen}");
        }
        assert!(
            !seen.contains("null"),
            "a foe's private number is left out: {seen}"
        );
        for line in ["Hand: Spark", "Deck: 2 cards"] {
            assert!(
                play.contains(line),
                "a hand is read beside its actions: {play}"
            );
        }
        assert!(play.contains("Costs 2 Coin"), "{play}");
        assert!(play.contains("Gaff · Eel"), "{play}");
        assert!(
            play.contains("&quot;target&quot;:&quot;e&quot;"),
            "the offered target goes with the command: {play}"
        );
        assert!(play.contains("No available target") && play.contains("disabled"));
    }

    #[test]
    fn the_seat_that_is_asked_can_press_its_answers() {
        let (_, play) = authored_play(
            &json!({"authored": {"waiting": "Buy", "resources": [], "actions": [
                {"id": "answer-0", "label": "Wave", "target": "self", "blocked": ""},
                {"id": "draw", "label": "Draw", "target": "self", "blocked": "Buy"}
            ]}}),
            true,
        );
        let buttons: Vec<&str> = play.split("<button").skip(1).collect();
        assert_eq!(buttons.len(), 2, "{play}");
        assert!(!buttons[0].contains("disabled"), "{play}");
        assert!(buttons[1].contains("disabled"), "{play}");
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
