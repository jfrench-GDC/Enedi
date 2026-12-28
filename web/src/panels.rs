//! Catalogue family panels. Resolution uses system.id, then family, then sheet.
//! Behaviour comes from the authored system fields, not from a label.

use serde_json::Value;

use crate::html::{esc, json_i64, json_text, signed};
use crate::ui::{self, chip, pack, ratings, stat, suggest_chip, track};

pub const FAMILIES: [&str; 18] = [
    "dicebound",
    "brp",
    "ember",
    "ore",
    "fitd",
    "gumshoe",
    "osr",
    "tiny",
    "icrpg",
    "gurps",
    "d20",
    "fourth",
    "fifth",
    "fate",
    "quorum",
    "storyteller",
    "amber",
    "pool",
];

pub fn resolve(system: &Value) -> Option<&'static str> {
    for key in ["id", "family", "sheet"] {
        if let Some(id) = system.get(key).and_then(Value::as_str) {
            if FAMILIES.contains(&id) {
                return Some(FAMILIES.iter().copied().find(|name| *name == id).unwrap());
            }
        }
    }
    None
}

fn section(who: &str, body: &str) -> String {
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

fn list_block(rows: &[String]) -> String {
    let items: Vec<&String> = rows.iter().filter(|row| !row.is_empty()).collect();
    if items.is_empty() {
        return String::new();
    }
    format!(
        "<div class=\"stack-list\">{}</div>",
        items
            .iter()
            .map(|row| format!("<div class=\"stack-line\">{}</div>", esc(row)))
            .collect::<String>()
    )
}

fn plays_block(chips: &str) -> String {
    if chips.is_empty() {
        String::new()
    } else {
        format!("<div class=\"plays\">{chips}</div>")
    }
}

fn framed_pack(label: &str, items: &Value, empty: &str) -> String {
    let list = items.as_array().cloned().unwrap_or_default();
    if list.is_empty() {
        return empty.to_string();
    }
    section(label, &pack(items))
}

fn pairs(value: &Value) -> Vec<(String, String)> {
    value
        .as_object()
        .map(|map| map.iter().map(|(k, v)| (k.clone(), json_text(v))).collect())
        .unwrap_or_default()
}

fn sorted_num(mut rows: Vec<(String, String)>) -> Vec<(String, String)> {
    rows.sort_by(|a, b| {
        json_i64(&Value::from(b.1.parse::<f64>().unwrap_or(0.0) as i64)).cmp(&json_i64(
            &Value::from(a.1.parse::<f64>().unwrap_or(0.0) as i64),
        ))
    });
    rows
}

fn pc_of(state: &Value) -> Value {
    state.get("pc").cloned().unwrap_or(Value::Null)
}

fn system_of(state: &Value) -> Value {
    state.get("system").cloned().unwrap_or(Value::Null)
}

pub fn you(pc: &Value, system: &Value, base: &str) -> String {
    let Some(family) = resolve(system) else {
        return base.to_string();
    };
    let extra = family_you(family, pc, system);
    if matches!(family, "gurps" | "tiny" | "icrpg" | "quorum") {
        if extra.is_empty() {
            base.to_string()
        } else {
            extra
        }
    } else {
        format!("{base}{extra}")
    }
}

pub fn pack_html(items: &Value, state: &Value) -> String {
    let system = system_of(state);
    match resolve(&system) {
        Some("brp") => brp_pack(items, state),
        Some("ember") => framed_pack(
            "Gear",
            items,
            "<div class=\"empty-state\"><b>No gear</b>Weapons, tools, and kit will show here.</div>",
        ),
        Some("d20") => framed_pack(
            "Gear",
            items,
            "<div class=\"empty-state\"><b>Gear</b>Nothing on the belt yet.</div>",
        ),
        Some("fifth") => framed_pack(
            "Inventory",
            items,
            "<div class=\"empty-state\"><b>Inventory</b>Nothing carried.</div>",
        ),
        Some("osr") => framed_pack(
            "Gear",
            items,
            "<div class=\"empty-state\"><b>Gear</b>Empty pack — torches, rations, and rope wait elsewhere.</div>",
        ),
        Some("gumshoe") => framed_pack(
            "Gear",
            items,
            "<div class=\"empty-state\"><b>Gear</b>Nothing packed for the case.</div>",
        ),
        Some("fourth") => framed_pack(
            "Gear",
            items,
            "<div class=\"empty-state\"><b>No gear</b>Arms, implements, and kit will show here.</div>",
        ),
        Some("fitd") => framed_pack(
            "Load",
            items,
            "<div class=\"empty-state\"><b>Load</b>Nothing on your load yet — mark light, normal, or heavy when you gear up.</div>",
        ),
        Some("tiny") => framed_pack(
            "Weapons",
            items,
            "<div class=\"empty-state\"><b>No weapons</b>Pick a weapon group on the sheet, then take gear from the scene.</div>",
        ),
        Some("icrpg") => framed_pack(
            "Loot",
            items,
            "<div class=\"empty-state\"><b>No loot</b>Most of what you can do comes from loot cards.</div>",
        ),
        Some("fate") => fate_pack(items, state),
        Some("quorum") => quorum_pack(items, state),
        Some("amber") => amber_pack(items, state),
        Some(_) => framed_pack("Gear", items, &pack(items)),
        None => pack(items),
    }
}

pub fn hands(state: &Value) -> Option<String> {
    let system = system_of(state);
    if system.get("hands") != Some(&Value::Bool(true)) {
        return None;
    }
    match resolve(&system) {
        Some("gumshoe") => Some(gumshoe_hands(state)),
        Some("fate") => Some(fate_hands(state)),
        Some("fourth") => Some(fourth_hands(state)),
        Some("quorum") => Some(quorum_hands(state)),
        Some("dicebound") => None,
        Some(_)
            if system.get("pool") == Some(&Value::Bool(true))
                || system.get("sheet").and_then(Value::as_str) == Some("dice") =>
        {
            None
        }
        Some(_) => Some(section(
            system
                .pointer("/labels/hands")
                .and_then(Value::as_str)
                .unwrap_or("Hands"),
            "<p class=\"empty-line\">No hands panel for this ruleset yet.</p>",
        )),
        None => None,
    }
}

pub fn place_brief(state: &Value) -> String {
    let location = state.get("location").unwrap_or(&Value::Null);
    let name = location
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("Here");
    let desc = location
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or("");
    let system = system_of(state);
    let line = if resolve(&system) == Some("quorum") {
        quorum_place_line(state, desc)
    } else {
        desc.to_string()
    };
    format!(
        "<div class=\"room-name\">{}</div><p>{}</p>",
        esc(name),
        esc(&line)
    )
}

fn quorum_place_line(state: &Value, authored: &str) -> String {
    let frame = state
        .pointer("/quorum/frame")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if frame.is_empty() {
        return authored.to_string();
    }
    let lines: Vec<String> = frame.iter().map(quorum_warrant_line).collect();
    let n = lines.len();
    let summary = if n == 1 {
        "Frame: 1 warrant".to_string()
    } else {
        format!("Frame: {n} warrants")
    };
    if lines.iter().all(|line| line.is_empty()) {
        summary
    } else {
        format!("{summary}. {}", lines.join(" · "))
    }
}

fn quorum_warrant_line(warrant: &Value) -> String {
    let text = warrant
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let id = warrant
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let body = if !text.is_empty() { text } else { id };
    if body.is_empty() {
        return String::new();
    }
    let cites: Vec<&str> = warrant
        .get("cites")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .filter(|cite| !cite.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let cite = if !cites.is_empty() {
        cites.join(", ")
    } else if warrant.get("gap").and_then(Value::as_bool).unwrap_or(false) {
        "GAP".to_string()
    } else {
        "—".to_string()
    };
    format!("{body} [{cite}]")
}

pub fn play(state: &Value, actions: &str) -> String {
    // An authored panel carries its own wait line. Every other family gets it here,
    // so a parked roll always shows the seat how to go on.
    if state.get("authored").is_some_and(Value::is_object) {
        return family_strip(state, actions);
    }
    format!("{}{}", ui::roll_wait(state), family_strip(state, actions))
}

fn family_strip(state: &Value, actions: &str) -> String {
    let system = system_of(state);
    let Some(family) = resolve(&system) else {
        return actions.to_string();
    };
    let extra = family_play(family, state);
    if extra.is_empty() {
        actions.to_string()
    } else {
        format!("{extra}{actions}")
    }
}

fn family_you(family: &str, pc: &Value, system: &Value) -> String {
    match family {
        "dicebound" => dicebound_you(pc),
        "brp" => brp_you(pc),
        "ember" => ember_you(pc, system),
        "ore" => ore_you(pc),
        "fitd" => fitd_you(pc, system),
        "gumshoe" => gumshoe_you(pc),
        "osr" => osr_you(pc),
        "tiny" => tiny_you(pc),
        "icrpg" => icrpg_you(pc, system),
        "gurps" => gurps_you(pc),
        "d20" => d20_you(pc),
        "fourth" => fourth_you(pc),
        "fifth" => fifth_you(pc),
        "fate" => fate_you(pc),
        "quorum" => quorum_you(pc),
        "storyteller" => storyteller_you(pc),
        "amber" => amber_you(pc, system),
        "pool" => {
            let skills = sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)));
            if skills.is_empty() {
                String::new()
            } else {
                section("Skills", &ratings(&skills))
            }
        }
        _ => String::new(),
    }
}

fn family_play(family: &str, state: &Value) -> String {
    match family {
        "dicebound" => dicebound_play(state),
        "brp" => brp_play(state),
        "ember" => ember_play(state),
        "ore" => ore_play(state),
        "fitd" => fitd_play(state),
        "gumshoe" => gumshoe_play(state),
        "osr" => osr_play(state),
        "tiny" => plays_block(&tiny_chips()),
        "icrpg" => icrpg_play(state),
        "gurps" => gurps_play(state),
        "d20" => d20_play(state),
        "fourth" => fourth_play(state),
        "fifth" => fifth_play(state),
        "fate" => fate_play(state),
        "quorum" => quorum_play(state),
        "storyteller" => storyteller_play(state),
        "amber" => amber_play(state),
        "pool" => pool_play(state),
        _ => String::new(),
    }
}

fn dicebound_you(pc: &Value) -> String {
    let mut body = String::new();
    let prof: Vec<(String, String)> = ["Brawn", "Finesse", "Vision", "Resolve"]
        .into_iter()
        .filter_map(|attr| {
            let n = pc
                .pointer(&format!("/proficiency/{attr}"))
                .map(json_i64)
                .unwrap_or(0);
            if n != 0 {
                Some((attr.to_string(), signed(n)))
            } else {
                None
            }
        })
        .collect();
    if !prof.is_empty() {
        body.push_str(&section("Proficiency", &ratings(&prof)));
    }
    let mut faces = Vec::new();
    if let Some(dice) = pc.get("dice").and_then(Value::as_array) {
        for (di, die) in dice.iter().enumerate() {
            let id = die
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("die-{}", di + 1));
            let marked = die
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|face| {
                    let rows: Vec<String> = face
                        .as_object()
                        .into_iter()
                        .flatten()
                        .filter(|(_, v)| json_i64(v) > 0)
                        .map(|(k, v)| format!("{k} {}", json_text(v)))
                        .collect();
                    if rows.is_empty() {
                        None
                    } else {
                        Some(rows.join(" · "))
                    }
                })
                .collect::<Vec<_>>();
            if !marked.is_empty() {
                faces.push(format!("{id}: {}", marked.join("; ")));
            }
        }
    }
    if !faces.is_empty() {
        body.push_str(&section("Die faces", &list_block(&faces)));
    }
    body
}

fn dicebound_play(state: &Value) -> String {
    let labels = state
        .pointer("/system/labels")
        .cloned()
        .unwrap_or(Value::Null);
    let vision = state.pointer("/pc/pool/Vision").map(json_i64).unwrap_or(0);
    let look = labels
        .get("look")
        .and_then(Value::as_str)
        .unwrap_or("Look harder");
    let waiting = state
        .get("waiting")
        .and_then(Value::as_str)
        .or_else(|| state.pointer("/authored/waiting").and_then(Value::as_str))
        .unwrap_or("")
        .trim();
    let held = !waiting.is_empty();
    let mut chips = if held {
        String::new()
    } else {
        chip("Roll", &serde_json::json!({"type": "roll_round"}), false)
    };
    chips.push_str(&if vision < 1 {
        chip(
            &format!("{look} · needs Vision 1"),
            &serde_json::json!({}),
            true,
        )
    } else {
        chip(look, &serde_json::json!({"type": "look"}), held)
    });
    if let Some(places) = state.get("places").and_then(Value::as_array) {
        for place in places {
            if place.get("closer") != Some(&Value::Bool(true)) {
                continue;
            }
            let Some(id) = place.get("id").and_then(Value::as_str) else {
                continue;
            };
            let name = place.get("name").and_then(Value::as_str).unwrap_or(id);
            let short = place.get("affordable") == Some(&Value::Bool(false));
            let label = if short {
                format!("{name} · {}", closer_cost(place))
            } else {
                name.to_string()
            };
            chips.push_str(&chip(
                &label,
                &serde_json::json!({"type": "examine", "feature": id}),
                held || short,
            ));
        }
    }
    chips.push_str(&chip(
        labels
            .get("strike")
            .and_then(Value::as_str)
            .unwrap_or("Bare fist"),
        &serde_json::json!({"type": "kernel_action", "action": "strike"}),
        held,
    ));
    plays_block(&chips)
}

fn brp_you(pc: &Value) -> String {
    let mut bits = String::new();
    if pc.get("luck").is_none() {
        if let Some(luck) = pc.get("Luck") {
            bits.push_str(&stat("Luck", luck, ""));
        }
    }
    bits
}

fn brp_pack(items: &Value, state: &Value) -> String {
    framed_pack("Kit", items, &pack(items)).to_string()
        + &{
            let _ = state;
            String::new()
        }
}

fn brp_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = String::new();
    for (name, value) in sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)))
        .into_iter()
        .take(8)
    {
        chips.push_str(&chip(
            &format!("{name} · {value}%"),
            &serde_json::json!({"type": "check", "ability": name, "difficulty": "regular"}),
            false,
        ));
    }
    if chips.is_empty() {
        String::new()
    } else {
        section("Checks", &plays_block(&chips))
    }
}

fn ember_you(pc: &Value, system: &Value) -> String {
    let mods = pc
        .get("abilities")
        .or_else(|| pc.get("modifiers"))
        .or_else(|| pc.get("attributes"))
        .or_else(|| pc.get("stats"))
        .cloned()
        .unwrap_or(Value::Null);
    let names: Vec<String> = system
        .get("attributes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| {
            mods.as_object()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default()
        });
    let pairs: Vec<(String, String)> = names
        .iter()
        .map(|name| {
            (
                name.clone(),
                signed(mods.get(name).map(json_i64).unwrap_or(0)),
            )
        })
        .collect();
    let mut body = String::new();
    if !pairs.is_empty() {
        body.push_str(&section("Ability modifiers", &ratings(&pairs)));
    }
    body
}

fn ember_play(state: &Value) -> String {
    let pc = pc_of(state);
    let system = system_of(state);
    let mods = pc
        .get("abilities")
        .or_else(|| pc.get("modifiers"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut chips = String::new();
    if let Some(map) = mods.as_object() {
        for name in map.keys() {
            chips.push_str(&chip(
                name,
                &serde_json::json!({"type": "check", "ability": name, "difficulty": "medium"}),
                false,
            ));
        }
    }
    let _ = system;
    plays_block(&chips)
}

fn ore_you(pc: &Value) -> String {
    let skills = sorted_num(pairs(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&Value::Null),
    ));
    let mut body = String::new();
    if !skills.is_empty() {
        body.push_str(&section("Skills", &ratings(&skills)));
    }
    body
}

/// What a closer look is short of, so a greyed-out place says why.
fn closer_cost(place: &Value) -> String {
    let mut needs: Vec<String> = place
        .get("cost")
        .and_then(Value::as_object)
        .map(|cost| {
            cost.iter()
                .map(|(name, n)| format!("{name} {}", json_i64(n)))
                .collect()
        })
        .unwrap_or_default();
    if let Some(tool) = place.get("requires_name").and_then(Value::as_str) {
        needs.push(tool.to_string());
    }
    if needs.is_empty() {
        "not available now".into()
    } else {
        format!("needs {}", needs.join(", "))
    }
}

fn ore_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = suggest_chip("Declare set", "I declare a set: …")
        + &suggest_chip("Strike", "I Strike with …");
    for (name, n) in sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)))
        .into_iter()
        .filter(|(_, v)| v.parse::<f64>().unwrap_or(0.0) > 0.0)
        .take(8)
    {
        chips.push_str(&suggest_chip(
            &format!("Declare · {name}"),
            &format!("I declare {name} ({n}d) to …"),
        ));
    }
    plays_block(&chips)
}

fn fitd_you(pc: &Value, system: &Value) -> String {
    let raw = pc
        .get("actions")
        .or_else(|| pc.get("skills"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut body = String::new();
    let pairs = pairs(&raw);
    if !pairs.is_empty() {
        body.push_str(&section("Actions", &ratings(&pairs)));
    }
    body.push_str(&track(
        "Stress",
        pc.get("stress")
            .or_else(|| pc.get("sanity"))
            .unwrap_or(&Value::from(0)),
        pc.get("max_stress")
            .or_else(|| pc.get("max_sanity"))
            .unwrap_or(&Value::from(9)),
        "mind",
    ));
    let _ = system;
    body
}

fn fitd_play(state: &Value) -> String {
    let pc = pc_of(state);
    let raw = pc
        .get("actions")
        .or_else(|| pc.get("skills"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut chips = String::new();
    for (name, value) in pairs(&raw) {
        if value.parse::<f64>().unwrap_or(0.0) > 0.0 {
            chips.push_str(&suggest_chip(&name, &format!("I {name} to …")));
        }
    }
    chips.push_str(&suggest_chip("Resist", "I resist with …"));
    chips.push_str(&suggest_chip("Push", "I push myself to …"));
    plays_block(&chips)
}

fn gumshoe_you(pc: &Value) -> String {
    let inv = pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&Value::Null),
    );
    let gen: Vec<(String, String)> = pairs(
        pc.get("general")
            .or_else(|| pc.get("pools"))
            .unwrap_or(&Value::Null),
    )
    .into_iter()
    .filter(|(k, _)| k != "Health" && k != "Stability")
    .collect();
    let mut html = String::new();
    if !inv.is_empty() {
        html.push_str(&section("Investigative", &ratings(&inv)));
    }
    if !gen.is_empty() {
        html.push_str(&section("General pools", &ratings(&gen)));
    }
    html
}

fn gumshoe_hands(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = String::new();
    for (name, raw) in pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&Value::Null),
    ) {
        let n = raw.parse::<i64>().unwrap_or(0);
        chips.push_str(&if n > 0 {
            suggest_chip(&format!("{name} ({n})"), &format!("Spend 1 {name} to …"))
        } else {
            chip(&format!("{name} · none left"), &serde_json::json!({}), true)
        });
    }
    section(
        system_of(state)
            .pointer("/labels/hands")
            .and_then(Value::as_str)
            .unwrap_or("Pools"),
        &format!("<div class=\"hand\">{chips}</div>"),
    )
}

fn gumshoe_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = String::new();
    for (name, _) in pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&Value::Null),
    ) {
        chips.push_str(&suggest_chip(
            &format!("Investigate · {name}"),
            &format!("Look with {name}"),
        ));
    }
    plays_block(&chips)
}

fn osr_you(pc: &Value) -> String {
    let mut html = String::new();
    let mut identity = String::new();
    if let Some(cls) = pc
        .get("class")
        .or_else(|| pc.get("background"))
        .and_then(Value::as_str)
    {
        identity.push_str(&stat("Class", &Value::String(cls.into()), ""));
    }
    if !identity.is_empty() {
        html.push_str(&section(
            "Adventurer",
            &format!("<div class=\"stats\">{identity}</div>"),
        ));
    }
    html
}

fn osr_play(_state: &Value) -> String {
    plays_block(
        &(suggest_chip("Attack", "Attack …")
            + &suggest_chip("Search", "Search the room …")
            + &suggest_chip("Listen", "Listen at the door …")
            + &suggest_chip("Force door", "Force the door …")),
    )
}

fn tiny_you(pc: &Value) -> String {
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(pc.get("name").and_then(Value::as_str).unwrap_or("Hero"))
    );
    html.push_str(&track(
        "Hit points",
        pc.get("hp").unwrap_or(&Value::from(0)),
        pc.get("max_hp").unwrap_or(&Value::from(1)),
        "",
    ));
    html
}

fn tiny_chips() -> String {
    [
        ("Test", "I make a test"),
        ("Attack", "I attack"),
        ("Test + Advantage", "I make a test with advantage"),
        ("Attack + Advantage", "I attack with advantage"),
        ("Focus", "I focus"),
        ("Evade", "I evade"),
    ]
    .into_iter()
    .map(|(label, line)| suggest_chip(label, line))
    .collect()
}

fn icrpg_you(pc: &Value, system: &Value) -> String {
    let hp = pc.get("hp").cloned().unwrap_or(Value::from(0));
    let max = pc.get("max_hp").cloned().unwrap_or(Value::from(1));
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(pc.get("name").and_then(Value::as_str).unwrap_or("Hero"))
    );
    html.push_str(&track("Hearts", &hp, &max, ""));
    let mods = pc
        .get("stats")
        .or_else(|| pc.get("modifiers"))
        .cloned()
        .unwrap_or(Value::Null);
    let names: Vec<String> = system
        .get("attributes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| {
            ["STR", "DEX", "CON", "INT", "WIS", "CHA"]
                .into_iter()
                .map(str::to_string)
                .collect()
        });
    let tiles = names
        .iter()
        .filter_map(|k| mods.get(k).map(|v| stat(k, v, "")))
        .collect::<String>();
    if !tiles.is_empty() {
        html.push_str(&format!("<div class=\"stats\">{tiles}</div>"));
    }
    html
}

fn icrpg_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mods = pc
        .get("stats")
        .or_else(|| pc.get("modifiers"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut chips = String::new();
    if let Some(map) = mods.as_object() {
        for key in map.keys() {
            chips.push_str(&suggest_chip(
                &format!("Attempt {key}"),
                &format!("I attempt with {key}"),
            ));
        }
    }
    plays_block(&chips)
}

fn gurps_you(pc: &Value) -> String {
    let hp = pc
        .get("hp")
        .or_else(|| pc.pointer("/stats/HP"))
        .cloned()
        .unwrap_or(Value::from(0));
    let max = pc
        .get("max_hp")
        .or_else(|| pc.pointer("/stats/HP"))
        .cloned()
        .unwrap_or(Value::from(1));
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(pc
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("Character"))
    );
    html.push_str(&track("HP", &hp, &max, ""));
    html
}

fn gurps_play(state: &Value) -> String {
    let pc = pc_of(state);
    let skills = sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)));
    let mut block = String::new();
    if !skills.is_empty() {
        let chips = skills
            .iter()
            .take(12)
            .map(|(name, _)| suggest_chip(name, &format!("I use {name}")))
            .collect::<String>();
        block.push_str(&section("Skills", &plays_block(&chips)));
    }
    block
}

fn d20_you(pc: &Value) -> String {
    let skills = sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)));
    if skills.is_empty() {
        String::new()
    } else {
        section(
            "Skills",
            &ratings(&skills.into_iter().take(10).collect::<Vec<_>>()),
        )
    }
}

fn d20_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = suggest_chip("Attack", "Attack …");
    for (name, _) in sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)))
        .into_iter()
        .take(12)
    {
        chips.push_str(&suggest_chip(&name, &format!("Check {name} …")));
    }
    plays_block(&chips)
}

fn fourth_you(pc: &Value) -> String {
    let skills = sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)));
    if skills.is_empty() {
        String::new()
    } else {
        section("Skills", &ratings(&skills))
    }
}

fn fourth_hands(state: &Value) -> String {
    let pc = pc_of(state);
    let max = pc.get("max_surges").map(json_i64).unwrap_or(6).max(1);
    let cur = pc.get("surges").map(json_i64).unwrap_or(max);
    section(
        "Surges",
        &format!(
            "{}<div class=\"hand\">{}</div>",
            track("Healing surges", &Value::from(cur), &Value::from(max), ""),
            if cur > 0 {
                suggest_chip(
                    "Spend healing surge",
                    "Spend a healing surge to regain hit points.",
                )
            } else {
                chip(
                    "Spend healing surge · none left",
                    &serde_json::json!({}),
                    true,
                )
            }
        ),
    )
}

fn fourth_play(state: &Value) -> String {
    let _ = state;
    String::new()
}

fn fifth_you(pc: &Value) -> String {
    let skills = sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)));
    if skills.is_empty() {
        String::new()
    } else {
        section("Skills", &ratings(&skills))
    }
}

fn fifth_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = suggest_chip("Check", "Check …")
        + &suggest_chip("Attack", "Attack …")
        + &suggest_chip("Save", "Save …");
    for (name, _) in sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)))
        .into_iter()
        .take(10)
    {
        chips.push_str(&suggest_chip(&name, &format!("Check {name} …")));
    }
    plays_block(&chips)
}

fn fate_you(pc: &Value) -> String {
    let mut html = String::new();
    html.push_str(&section(
        "Consequences",
        &list_block(&[
            "Mild (−2): free".into(),
            "Moderate (−4): free".into(),
            "Severe (−6): free".into(),
        ]),
    ));
    let _ = pc;
    html
}

fn fate_pack(items: &Value, state: &Value) -> String {
    let _ = state;
    section("Inventory", &pack(items))
}

fn fate_hands(state: &Value) -> String {
    let pc = pc_of(state);
    let fp = pc
        .get("fate_points")
        .or_else(|| pc.get("pool"))
        .map(json_i64)
        .unwrap_or(3);
    let refresh = pc.get("refresh").map(json_i64).unwrap_or(3).max(1);
    section(
        "Fate points",
        &track(
            "Fate points",
            &Value::from(fp),
            &Value::from(refresh),
            "mind",
        ),
    )
}

fn fate_play(_state: &Value) -> String {
    section(
        "Four actions",
        &plays_block(
            &(chip(
                "Create advantage",
                &serde_json::json!({"type":"check","purpose":"create"}),
                false,
            ) + &chip(
                "Overcome",
                &serde_json::json!({"type":"check","purpose":"overcome"}),
                false,
            ) + &chip(
                "Attack",
                &serde_json::json!({"type":"check","purpose":"attack"}),
                false,
            ) + &chip(
                "Defend",
                &serde_json::json!({"type":"check","purpose":"defend"}),
                false,
            )),
        ),
    )
}

fn quorum_you(pc: &Value) -> String {
    format!(
        "<div class=\"hero-name\">{}</div><div class=\"stats\">{}{}</div>",
        esc(pc.get("name").and_then(Value::as_str).unwrap_or("You")),
        stat(
            "Role",
            pc.get("role_label")
                .filter(|value| value.as_str().is_some_and(|label| !label.is_empty()))
                .or_else(|| pc.get("role"))
                .unwrap_or(&Value::String("—".into())),
            ""
        ),
        stat(
            "Attention",
            &Value::String(format!(
                "{} / {}",
                json_text(pc.get("attention").unwrap_or(&Value::Null)),
                json_text(
                    pc.get("refresh_attention")
                        .or_else(|| pc.get("attention"))
                        .unwrap_or(&Value::Null)
                )
            )),
            ""
        )
    )
}

fn quorum_pack(items: &Value, state: &Value) -> String {
    let ledger = state
        .pointer("/quorum/ledger")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let rows: Vec<String> = ledger
        .iter()
        .map(|f| {
            format!(
                "{}: {}",
                json_text(f.get("id").unwrap_or(&Value::Null)),
                json_text(f.get("text").unwrap_or(&Value::Null))
            )
        })
        .collect();
    let mut html = if rows.is_empty() {
        section(
            "Ledger",
            "<p class=\"empty-line\">No citable facts yet.</p>",
        )
    } else {
        section("Ledger", &list_block(&rows))
    };
    if items.as_array().map(|a| !a.is_empty()).unwrap_or(false) {
        html.push_str(&section("Hooks / gear", &pack(items)));
    }
    html
}

fn quorum_hands(state: &Value) -> String {
    let pc = pc_of(state);
    let attn = pc.get("attention").map(json_i64).unwrap_or(0);
    let refresh = pc
        .get("refresh_attention")
        .map(json_i64)
        .unwrap_or(attn)
        .max(1);
    section(
        "Attention",
        &track(
            "Attention",
            &Value::from(attn),
            &Value::from(refresh),
            "mind",
        ),
    )
}

fn quorum_offer<'a>(state: &'a Value, op: &str) -> Option<&'a Value> {
    state
        .pointer("/quorum/offers")?
        .as_array()?
        .iter()
        .find(|row| row.get("op").and_then(Value::as_str) == Some(op))
}

fn quorum_move_id(state: &Value, op: &str, fallback: &str) -> String {
    quorum_offer(state, op)
        .and_then(|row| row.get("id").and_then(Value::as_str))
        .filter(|id| !id.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// Why the rules refuse this move now. An older table sends no reason.
fn quorum_refusal<'a>(state: &'a Value, op: &str) -> Option<&'a str> {
    let offer = quorum_offer(state, op)?;
    (offer.get("blocked").and_then(Value::as_bool) == Some(true)).then(|| {
        offer
            .get("reason")
            .and_then(Value::as_str)
            .filter(|reason| !reason.is_empty())
            .unwrap_or("Not available now")
    })
}

fn quorum_move_label(id: &str) -> String {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn quorum_play(state: &Value) -> String {
    let insert = quorum_move_id(state, "insert_warrant", "propose");
    let cite = quorum_move_id(state, "add_cites", "cite");
    let challenge = quorum_move_id(state, "open_challenge", "challenge");
    let revise = quorum_move_id(state, "amend_warrant", "revise");
    let retrieve = quorum_move_id(state, "reveal_fact", "retrieve");
    let seal = quorum_move_id(state, "seal_frame", "seal");
    let wait = quorum_move_id(state, "wait", "pass");
    let frame = state
        .pointer("/quorum/frame")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let first_warrant = frame
        .first()
        .and_then(|row| row.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let frame_label = state
        .pointer("/quorum/desk/frame_label")
        .and_then(Value::as_str)
        .filter(|label| !label.is_empty())
        .unwrap_or("Frame");
    let frame_head = if frame.is_empty() {
        frame_label.to_string()
    } else if frame.len() == 1 {
        format!("{frame_label} · 1 warrant")
    } else {
        format!("{frame_label} · {} warrants", frame.len())
    };
    let frame_body = if frame.is_empty() {
        format!(
            "<p class=\"empty-line\">Frame blank — {} a warrant.</p>",
            esc(&insert)
        )
    } else {
        list_block(
            &frame
                .iter()
                .map(quorum_warrant_line)
                .collect::<Vec<String>>(),
        )
    };
    let target = quorum_offer(state, "open_challenge")
        .and_then(|row| row.get("targets").and_then(Value::as_array))
        .and_then(|rows| rows.first().and_then(Value::as_str))
        .unwrap_or(first_warrant);
    let challenge_spec = if target.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::json!({"type": challenge, "warrant": target})
    };
    let revise_line = if first_warrant.is_empty() {
        format!("I {revise} a warrant on the Frame")
    } else {
        format!("I {revise} warrant {first_warrant}")
    };
    let write = |op: &str, id: &str, line: &str| {
        let label = quorum_move_label(id);
        if quorum_refusal(state, op).is_some() {
            chip(&label, &serde_json::json!({}), true)
        } else {
            suggest_chip(&label, line)
        }
    };
    let play = |op: &str, id: &str, spec: Value, blocked: bool| {
        chip(
            &quorum_move_label(id),
            &spec,
            blocked || quorum_refusal(state, op).is_some(),
        )
    };
    let chips = [
        write(
            "insert_warrant",
            &insert,
            &format!("I {insert} a warrant: "),
        ),
        play(
            "open_challenge",
            &challenge,
            challenge_spec,
            target.is_empty(),
        ),
        write(
            "add_cites",
            &cite,
            &format!("I {cite} Ledger facts onto a warrant"),
        ),
        write("amend_warrant", &revise, &revise_line),
        play(
            "reveal_fact",
            &retrieve,
            serde_json::json!({"type": retrieve}),
            false,
        ),
        play(
            "seal_frame",
            &seal,
            serde_json::json!({"type": seal}),
            false,
        ),
        play("wait", &wait, serde_json::json!({"type": wait}), false),
    ]
    .concat();
    // One line per reason, naming the moves it stops.
    let mut reasons: Vec<(&str, Vec<String>)> = Vec::new();
    for (op, id) in [
        ("insert_warrant", &insert),
        ("open_challenge", &challenge),
        ("add_cites", &cite),
        ("amend_warrant", &revise),
        ("reveal_fact", &retrieve),
        ("seal_frame", &seal),
        ("wait", &wait),
    ] {
        if let Some(reason) = quorum_refusal(state, op) {
            let label = quorum_move_label(id);
            match reasons.iter_mut().find(|(said, _)| *said == reason) {
                Some((_, moves)) => moves.push(label),
                None => reasons.push((reason, vec![label])),
            }
        }
    }
    let hints: String = reasons
        .iter()
        .map(|(reason, moves)| {
            format!(
                "<div class=\"hint\">{}: {}</div>",
                esc(&moves.join(", ")),
                esc(reason)
            )
        })
        .collect();
    section(&frame_head, &frame_body) + &section("Protocol moves", &(plays_block(&chips) + &hints))
}

fn storyteller_you(pc: &Value) -> String {
    let abilities = sorted_num(pairs(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&Value::Null),
    ));
    if abilities.is_empty() {
        String::new()
    } else {
        section("Abilities", &ratings(&abilities))
    }
}

fn storyteller_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = String::new();
    for (ability, _) in sorted_num(pairs(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&Value::Null),
    ))
    .into_iter()
    .take(10)
    {
        chips.push_str(&suggest_chip(&ability, &format!("I roll {ability} to …")));
    }
    plays_block(&chips)
}

fn amber_you(pc: &Value, system: &Value) -> String {
    let raw = pc
        .get("ranks")
        .or_else(|| pc.get("attributes"))
        .or_else(|| pc.get("stats"))
        .cloned()
        .unwrap_or(Value::Null);
    let names: Vec<String> = system
        .get("attributes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| {
            ["Psyche", "Strength", "Endurance", "Warfare"]
                .into_iter()
                .map(str::to_string)
                .collect()
        });
    let ranks: Vec<(String, String)> = names
        .iter()
        .map(|n| {
            (
                n.clone(),
                json_text(raw.get(n).unwrap_or(&Value::String("—".into()))),
            )
        })
        .collect();
    section("Ranks", &ratings(&ranks))
}

fn amber_pack(items: &Value, _state: &Value) -> String {
    pack(items)
}

fn amber_play(state: &Value) -> String {
    let system = system_of(state);
    let names: Vec<String> = system
        .get("attributes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_else(|| {
            ["Psyche", "Strength", "Endurance", "Warfare"]
                .into_iter()
                .map(str::to_string)
                .collect()
        });
    let chips = names
        .iter()
        .map(|attr| suggest_chip(&format!("Contest · {attr}"), &format!("I contest {attr} …")))
        .collect::<String>();
    plays_block(&chips)
}

fn pool_play(state: &Value) -> String {
    let pc = pc_of(state);
    let mut chips = String::new();
    for (skill, _) in sorted_num(pairs(pc.get("skills").unwrap_or(&Value::Null)))
        .into_iter()
        .take(10)
    {
        chips.push_str(&suggest_chip(&skill, &format!("I roll {skill} to …")));
    }
    plays_block(&chips)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn button_for(html: &str, label: &str) -> String {
        let needle = format!(">{label}</div>");
        let end = html
            .find(&needle)
            .unwrap_or_else(|| panic!("{label} missing from {html}"));
        let start = html[..end]
            .rfind("<button")
            .unwrap_or_else(|| panic!("{label} has no button in {html}"));
        html[start..=end + needle.len()].to_string()
    }

    #[test]
    fn every_greyed_out_action_says_why_and_the_rest_can_be_used() {
        let families = [
            "brp",
            "ember",
            "ore",
            "fitd",
            "gumshoe",
            "osr",
            "tiny",
            "icrpg",
            "gurps",
            "d20",
            "fourth",
            "fifth",
            "fate",
            "storyteller",
            "amber",
            "pool",
            "dicebound",
        ];
        let state = serde_json::json!({
            "pc": {
                "skills": {"Brawl": 2, "Drive": 1}, "actions": {"Prowl": 1},
                "stats": {"STR": 1}, "surges": 0, "max_surges": 6, "pool": {"Vision": 0}
            },
            "system": {},
            "places": [
                {"id": "barrel", "name": "Barrel", "closer": true, "affordable": false,
                 "cost": {"Brawn": 2}, "requires_name": "Crowbar"}
            ]
        });
        for family in families {
            let mut html = family_play(family, &state);
            if family == "fourth" {
                html.push_str(&fourth_hands(&state));
            }
            for button in html.split("<button").skip(1) {
                let label = button
                    .split("aria-label=\"")
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
                    .unwrap_or("");
                if button.contains(" disabled") {
                    assert!(
                        label.contains(" · needs ") || label.contains(" · none left"),
                        "{family}: {label} is off without a reason"
                    );
                } else {
                    assert!(
                        !button.contains("data-act=\"{}\""),
                        "{family}: {label} does nothing"
                    );
                }
            }
        }
        assert!(family_play("dicebound", &state).contains("Barrel · needs Brawn 2, Crowbar"));
        assert!(family_play("storyteller", &state).contains("I roll Brawl to …"));
    }

    #[test]
    fn a_refused_frame_move_is_disabled_with_the_reason_from_the_rules() {
        let state = |acted: bool| {
            let offer = |id: &str, op: &str| {
                serde_json::json!({"id": id, "op": op, "blocked": acted, "targets": ["w2"],
                                   "reason": acted.then_some("Ada already acted this Pulse")})
            };
            serde_json::json!({"quorum": {
                "frame": [{"id": "w1", "text": "Carrier holds", "cites": ["L1"]}, {"id": "w2", "text": "It fades", "gap": true}],
                "offers": [offer("finish", "seal_frame"), offer("dig", "reveal_fact"),
                           offer("hold", "wait"), offer("doubt", "open_challenge"),
                           offer("write", "insert_warrant")]
            }})
        };
        let open = quorum_play(&state(false));
        assert!(!open.contains("disabled"), "{open}");
        assert!(open.contains("w2") && open.contains("Finish"), "{open}");
        let refused = quorum_play(&state(true));
        assert_eq!(refused.matches("disabled").count(), 5, "{refused}");
        assert!(
            refused.contains("Write, Doubt, Dig, Finish, Hold: Ada already acted this Pulse"),
            "{refused}"
        );
    }

    #[test]
    fn every_catalogue_family_resolves() {
        for family in FAMILIES {
            let system = json!({"family": family});
            assert_eq!(resolve(&system), Some(family));
        }
    }

    #[test]
    fn a_renamed_family_key_still_resolves_from_sheet() {
        assert_eq!(resolve(&json!({"sheet": "fate"})), Some("fate"));
        assert_eq!(resolve(&json!({"id": "quorum"})), Some("quorum"));
        assert_eq!(resolve(&json!({"family": "blank"})), None);
    }

    #[test]
    fn hands_required_families_paint_a_section_even_on_an_empty_sheet() {
        for (family, body) in [
            ("gumshoe", "class=\"hand\""),
            ("fate", "Fate points"),
            ("fourth", "Healing surges"),
        ] {
            let html = hands(&json!({"system": {"family": family, "hands": true}, "pc": {}}))
                .unwrap_or_else(|| panic!("{family} painted no hands"));
            assert!(html.starts_with("<div class=\"seen\">"), "{family}: {html}");
            assert!(html.contains("<div class=\"who\">"), "{family}: {html}");
            assert!(html.contains(body), "{family}: {html}");
            assert!(!html.contains("No hands panel"), "{family}: {html}");
        }
        assert_eq!(hands(&json!({"system": {"family": "gumshoe"}})), None);
    }

    #[test]
    fn each_family_paints_you_pack_and_play() {
        for family in FAMILIES {
            let system = json!({"family": family, "hands": true});
            let pc = json!({
                "name": "Ada",
                "proficiency": {"Brawn": 2},
                "investigative": {"Notice": 1},
                "skills": {"Athletics": 1},
                "fate_points": 3
            });
            let state = json!({"system": system, "pc": pc, "items": []});
            let sheet = you(&pc, &system, "<p>base</p>");
            assert!(!sheet.is_empty(), "{family} painted an empty You sheet");
            let pack = pack_html(&json!([]), &state);
            assert!(!pack.is_empty(), "{family} painted an empty pack");
            let played = play(&state, "<button>Act</button>");
            assert!(played.contains("Act"), "{family} dropped the play actions");
        }
        let ledger = pack_html(
            &json!([]),
            &json!({
                "system": {"id": "lodge-relay", "family": "quorum", "sheet": "quorum"},
                "quorum": {"ledger": [{"id": "seed-carrier", "text": "Carrier frequency locked at 19.2 kHz"}]}
            }),
        );
        assert!(
            ledger.contains("seed-carrier") && ledger.contains("Carrier frequency locked"),
            "the Quorum pack rail must show the Ledger: {ledger}"
        );
        let shipped = play(
            &json!({"system": {"family": "quorum"}, "quorum": {"frame": [{"id": "w1", "text": "Carrier holds at 19.2 kHz", "cites": ["seed-carrier"]}]}}),
            "",
        );
        assert!(shipped.contains("Revise"), "{shipped}");
        assert!(
            shipped.contains("Carrier holds at 19.2 kHz") && shipped.contains("seed-carrier"),
            "Play is the Frame rail and must list warrant text: {shipped}"
        );
        let blank = place_brief(&json!({
            "system": {"family": "quorum"},
            "location": {"name": "Relay Core", "description": "A glass rack and a blank Beacon Frame."},
            "quorum": {"frame": []}
        }));
        assert!(blank.contains("blank Beacon Frame"), "{blank}");
        let lodged = place_brief(&json!({
            "system": {"family": "quorum"},
            "location": {"name": "Relay Core", "description": "A glass rack and a blank Beacon Frame."},
            "quorum": {"frame": [{"id": "w1", "text": "Carrier holds at 19.2 kHz", "cites": ["seed-carrier"]}]}
        }));
        assert!(
            !lodged.to_lowercase().contains("blank"),
            "after Lodge the location line must not still say the Frame is blank: {lodged}"
        );
        assert!(lodged.contains("Carrier holds at 19.2 kHz"), "{lodged}");
        let propose = button_for(&shipped, "Propose");
        let cite = button_for(&shipped, "Cite");
        let revise = button_for(&shipped, "Revise");
        assert!(
            propose.contains("data-suggest=\"I propose a warrant: \""),
            "{propose}"
        );
        assert!(
            propose.contains("aria-label=\"Propose\""),
            "Frame chips need an accessible name: {propose}"
        );
        assert!(
            propose.contains("data-suggest") && !propose.contains("disabled"),
            "{propose}"
        );
        assert!(
            cite.contains("data-suggest=\"I cite Ledger facts onto a warrant\""),
            "{cite}"
        );
        assert!(!cite.contains("disabled"), "{cite}");
        assert!(
            revise.contains("data-suggest=\"I revise warrant w1\""),
            "{revise}"
        );
        assert!(!revise.contains("disabled"), "{revise}");
        let renamed = play(
            &json!({
                "system": {"family": "quorum"},
                "quorum": {
                    "frame": [{"id": "w1"}],
                    "offers": [
                        {"id": "lodge", "op": "insert_warrant"},
                        {"id": "contest", "op": "open_challenge"},
                        {"id": "ground", "op": "add_cites"},
                        {"id": "rewrite", "op": "amend_warrant"},
                        {"id": "fetch", "op": "reveal_fact"},
                        {"id": "bind", "op": "seal_frame"},
                        {"id": "hold", "op": "wait"}
                    ]
                }
            }),
            "",
        );
        assert!(renamed.contains("Rewrite"), "{renamed}");
        assert!(!renamed.contains(">Revise</div>"), "{renamed}");
        let lodge = button_for(&renamed, "Lodge");
        let ground = button_for(&renamed, "Ground");
        let rewrite = button_for(&renamed, "Rewrite");
        assert!(
            lodge.contains("data-suggest=\"I lodge a warrant: \""),
            "{lodge}"
        );
        assert!(
            lodge.contains("aria-label=\"Lodge\""),
            "renamed Frame chips keep the authored accessible name: {lodge}"
        );
        assert!(!lodge.contains("disabled"), "{lodge}");
        assert!(
            ground.contains("data-suggest=\"I ground Ledger facts onto a warrant\""),
            "{ground}"
        );
        assert!(
            rewrite.contains("data-suggest=\"I rewrite warrant w1\""),
            "{rewrite}"
        );
        assert!(!rewrite.contains("disabled"), "{rewrite}");
        let gumshoe = json!({
            "system": {"family": "gumshoe", "hands": true},
            "pc": {"investigative": {"Notice": 1}}
        });
        let hands_html = hands(&gumshoe).expect("gumshoe hands");
        assert!(hands_html.contains("Notice"));
        let dicebound_you = you(
            &json!({"proficiency": {"Brawn": 2}}),
            &json!({"family": "dicebound"}),
            "",
        );
        assert!(dicebound_you.contains("Brawn"));
        let fate_you = you(&json!({}), &json!({"family": "fate"}), "");
        assert!(fate_you.contains("Consequences"));
        let quorum_you_sheet = you(
            &json!({
                "name": "Relay One",
                "role": "composer",
                "role_label": "Composer",
                "attention": 3,
                "refresh_attention": 3
            }),
            &json!({"family": "quorum"}),
            "",
        );
        assert!(quorum_you_sheet.contains("Composer"), "{quorum_you_sheet}");
        assert!(
            !quorum_you_sheet.contains(">composer<"),
            "You must print the authored role label: {quorum_you_sheet}"
        );
    }

    #[test]
    fn every_family_shows_one_wait_line_and_continue_to_the_rolling_seat() {
        for family in FAMILIES.into_iter().chain(["house-rules"]) {
            let mut state = json!({
                "system": {"family": family},
                "pc": {"pool": {"Vision": 1}},
                "waiting": "Waiting for the roll",
                "roll_continue": true
            });
            let mine = play(&state, "<button>Act</button>");
            assert_eq!(mine.matches("wait-line").count(), 1, "{family}: {mine}");
            assert_eq!(mine.matches("continue_roll").count(), 1, "{family}: {mine}");
            assert!(mine.contains("Act"), "{family} dropped the play actions");
            state["roll_continue"] = json!(false);
            state["waiting"] = json!("Waiting for the acting player");
            let other = play(&state, "");
            assert_eq!(other.matches("wait-line").count(), 1, "{family}: {other}");
            assert!(!other.contains("continue_roll"), "{family}: {other}");
        }
    }

    #[test]
    fn dicebound_play_shows_the_wait_line() {
        let html = play(
            &json!({
                "system": {"family": "dicebound"},
                "pc": {"pool": {"Vision": 1}},
                "waiting": "Waiting for the roll"
            }),
            "",
        );
        assert!(html.contains("Waiting for the roll"));
        assert!(html.contains("wait-line"));
        assert!(html.contains("disabled"));
    }
}

// silence unused import in native tests
#[allow(dead_code)]
fn _ui() {
    let _ = ui::sheet;
}
