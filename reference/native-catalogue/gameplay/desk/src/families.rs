//! Family desk panels. Each sheet decides its own You, Pack, Hands, and Play markup.

use crate::panels::{
    self, append_plays, chip, esc, framed_pack, list_block, pack_cards, pack_label, plays_block,
    ratings, section, signed, stat, track,
};
use serde_json::{json, Map, Value};

pub fn you_replace(id: &str) -> bool {
    matches!(id, "tiny" | "icrpg" | "gurps" | "quorum")
}

pub fn you(id: &str, pc: &Value, system: &Value) -> String {
    match id {
        "dicebound" => dicebound_you(pc),
        "tiny" => tiny_you(pc),
        "pool" => pool_you(pc),
        "ore" => ore_you(pc),
        "ember" => ember_you(pc, system),
        "gumshoe" => gumshoe_you(pc),
        "amber" => amber_you(pc, system),
        "d20" => d20_you(pc),
        "osr" => osr_you(pc),
        "fifth" => fifth_you(pc),
        "fourth" => fourth_you(pc),
        "fitd" => fitd_you(pc, system),
        "icrpg" => icrpg_you(pc, system),
        "gurps" => gurps_you(pc),
        "fate" => fate_you(pc),
        "brp" => brp_you(pc),
        "quorum" => quorum_you(pc),
        "storyteller" => storyteller_you(pc),
        _ => String::new(),
    }
}

pub fn pack(id: &str, items: &Value, state: &Value) -> Value {
    let html = match id {
        "dicebound" => None,
        "tiny" => Some(tiny_pack(items)),
        "pool" => Some(framed_pack(&pack_label(state, "Gear"), items, None)),
        "ore" => Some(framed_pack(&pack_label(state, "Gear"), items, None)),
        "ember" => Some(framed_pack(
            "Gear",
            items,
            Some("<div class=\"empty-state\"><b>No gear</b>Weapons, tools, and kit will show here.</div>"),
        )),
        "gumshoe" => Some(framed_pack(
            "Gear",
            items,
            Some("<div class=\"empty-state\"><b>Gear</b>Nothing packed for the case.</div>"),
        )),
        "amber" => Some(amber_pack(items, state)),
        "d20" => Some(framed_pack(
            "Gear",
            items,
            Some("<div class=\"empty-state\"><b>Gear</b>Nothing on the belt yet.</div>"),
        )),
        "osr" => Some(framed_pack(
            "Gear",
            items,
            Some("<div class=\"empty-state\"><b>Gear</b>Empty pack — torches, rations, and rope wait elsewhere.</div>"),
        )),
        "fifth" => Some(framed_pack(
            "Inventory",
            items,
            Some("<div class=\"empty-state\"><b>Inventory</b>Nothing carried.</div>"),
        )),
        "fourth" => Some(framed_pack(
            "Gear",
            items,
            Some("<div class=\"empty-state\"><b>No gear</b>Arms, implements, and kit will show here.</div>"),
        )),
        "fitd" => Some(fitd_pack(items, state)),
        "icrpg" => Some(icrpg_pack(items, state)),
        "gurps" => Some(gurps_pack(items, state)),
        "fate" => Some(fate_pack(items, state)),
        "brp" => Some(brp_pack(items, state)),
        "quorum" => Some(quorum_pack(items, state)),
        "storyteller" => Some(framed_pack(&pack_label(state, "Gear"), items, None)),
        _ => None,
    };
    json!({ "html": html })
}

pub fn hands(id: &str, state: &Value) -> Value {
    let html = match id {
        "gumshoe" => Some(gumshoe_hands(state)),
        "fourth" => Some(fourth_hands(state)),
        "fate" => Some(fate_hands(state)),
        "quorum" => Some(quorum_hands(state)),
        _ => None,
    };
    json!({ "html": html })
}

pub fn play(id: &str, state: &Value, parts: &Value) -> Value {
    match id {
        "dicebound" => dicebound_play(state, parts),
        "tiny" => tiny_play(parts),
        "pool" => pool_play(state, parts),
        "ore" => ore_play(state, parts),
        "ember" => ember_play(state, parts),
        "gumshoe" => gumshoe_play(state, parts),
        "amber" => amber_play(state, parts),
        "d20" => d20_play(state, parts),
        "osr" => osr_play(state, parts),
        "fifth" => fifth_play(state, parts),
        "fourth" => fourth_play(state, parts),
        "fitd" => fitd_play(state, parts),
        "icrpg" => icrpg_play(state, parts),
        "gurps" => gurps_play(state, parts),
        "fate" => fate_play(state, parts),
        "brp" => brp_play(state, parts),
        "quorum" => quorum_play(state, parts),
        "storyteller" => storyteller_play(state, parts),
        _ => parts.clone(),
    }
}

fn dicebound_you(pc: &Value) -> String {
    let attrs = ["Brawn", "Finesse", "Vision", "Resolve"];
    let mut body = String::new();
    let prof: Vec<Value> = attrs
        .iter()
        .filter(|name| num(pc.pointer(&format!("/proficiency/{name}"))) != 0.0)
        .map(|name| {
            json!([
                name,
                signed(num(pc.pointer(&format!("/proficiency/{name}"))))
            ])
        })
        .collect();
    if !prof.is_empty() {
        body.push_str(&section("Proficiency", &ratings(&json!(prof))));
    }
    let faces = die_face_rows(pc);
    if !faces.is_empty() {
        body.push_str(&section("Die faces", &list_block("", &json!(faces))));
    }
    body
}

fn die_face_rows(pc: &Value) -> Vec<String> {
    pc.get("dice")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(index, die)| {
            let id = die
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("die-{}", index + 1));
            let marked: Vec<String> = die
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(face_label)
                .filter(|row| !row.is_empty())
                .collect();
            if marked.is_empty() {
                None
            } else {
                Some(format!("{id}: {}", marked.join("; ")))
            }
        })
        .collect()
}

fn face_label(face: &Value) -> String {
    pairs(face)
        .into_iter()
        .filter(|(_, value)| num(Some(value)) > 0.0)
        .map(|(key, value)| format!("{key} {}", display(&value)))
        .collect::<Vec<_>>()
        .join(" · ")
}

fn dicebound_play(state: &Value, parts: &Value) -> Value {
    let labels = state
        .pointer("/system/labels")
        .cloned()
        .unwrap_or(json!({}));
    let vision = num(state.pointer("/pc/pool/Vision"));
    let look = text(labels.get("look")).unwrap_or_else(|| "Look harder".into());
    let mut chips = vec![if vision < 1.0 {
        chip(
            &format!("{look} · needs Vision 1"),
            "",
            None,
            "Spend Vision from the pool",
            true,
        )
    } else {
        chip(&look, "", Some(&json!({"type": "look"})), "Vision 1", false)
    }];
    for place in state
        .get("places")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if place.get("closer") != Some(&Value::Bool(true)) {
            continue;
        }
        let Some(id) = text(place.get("id")) else {
            continue;
        };
        let name = text(place.get("name")).unwrap_or_else(|| id.clone());
        let hint = text(place.get("hint")).unwrap_or_default();
        let ok = place.get("affordable") != Some(&Value::Bool(false));
        let label = if hint.is_empty() {
            name.clone()
        } else {
            format!("{name} · {hint}")
        };
        chips.push(if ok {
            chip(
                &label,
                "",
                Some(&json!({"type": "examine", "feature": id})),
                if hint.is_empty() { "Open" } else { &hint },
                false,
            )
        } else {
            chip(
                &format!("Needs {}", if hint.is_empty() { &name } else { &hint }),
                "",
                None,
                if hint.is_empty() {
                    "Missing tool or pool"
                } else {
                    &hint
                },
                true,
            )
        });
    }
    chips.push(chip(
        &text(labels.get("strike")).unwrap_or_else(|| "Bare fist".into()),
        "I strike with a bare fist.",
        None,
        "",
        false,
    ));
    append_plays(parts, &plays_block(&chips.concat()), "")
}

fn tiny_you(pc: &Value) -> String {
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(&text(pc.get("name")).unwrap_or_else(|| "Hero".into()))
    );
    html.push_str(&track(
        "Hit points",
        &json!(num(pc.get("hp"))),
        &json!(nonzero(num(pc.get("max_hp")), 1.0)),
        "",
    ));
    let mut tiles = String::new();
    if let Some(heritage) = text(pc.get("heritage")) {
        tiles.push_str(&stat("Heritage", &heritage, ""));
    }
    if let Some(group) = text(pc.get("weapon_group")) {
        tiles.push_str(&stat("Weapon group", &group, ""));
    }
    if !tiles.is_empty() {
        html.push_str(&format!("<div class=\"stats\">{tiles}</div>"));
    }
    let traits: Vec<String> = pc
        .get("traits")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| text(Some(row)))
        .collect();
    if !traits.is_empty() {
        html.push_str(&section("Traits", &list_block("", &json!(traits))));
    }
    html
}

fn tiny_pack(items: &Value) -> String {
    let list: Vec<Value> = items
        .as_array()
        .into_iter()
        .flatten()
        .map(|card| {
            if let Some(name) = card.as_str() {
                json!({"name": name, "kind": "weapon"})
            } else {
                let mut row = card.as_object().cloned().unwrap_or_default();
                if text(row.get("kind")).is_none() {
                    row.insert("kind".into(), json!("weapon"));
                }
                Value::Object(row)
            }
        })
        .collect();
    framed_pack(
        "Weapons",
        &json!(list),
        Some("<div class=\"empty-state\"><b>No weapons</b>Pick a weapon group on the sheet, then take gear from the scene.</div>"),
    )
}

fn tiny_play(parts: &Value) -> Value {
    let chips = [
        chip(
            "Test",
            "I make a test",
            None,
            "2d6 — any 5–6 succeeds",
            false,
        ),
        chip(
            "Attack",
            "I attack",
            None,
            "Strike with my weapon group",
            false,
        ),
        chip(
            "Test + Advantage",
            "I make a test with advantage",
            None,
            "3d6",
            false,
        ),
        chip(
            "Attack + Advantage",
            "I attack with advantage",
            None,
            "3d6",
            false,
        ),
        chip("Focus", "I focus", None, "Next test succeeds on 4+", false),
        chip("Evade", "I evade", None, "Test to avoid each hit", false),
    ]
    .concat();
    let block = format!(
        "<div class=\"seen\"><div class=\"who\">Actions</div>{}</div>",
        plays_block(&chips)
    );
    append_plays(parts, &block, "before")
}

fn pool_you(pc: &Value) -> String {
    let skills = skill_pairs_desc(pc.get("skills").unwrap_or(&json!({})));
    if skills.is_empty() {
        String::new()
    } else {
        section("Skills", &ratings(&json!(skills)))
    }
}

fn pool_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let system = state.get("system").cloned().unwrap_or(json!({}));
    let attrs = attr_names(&pc, &system, &["Strength", "Agility", "Wits", "Empathy"]);
    let mut chips = Vec::new();
    for (skill, rank) in skill_pairs_desc(pc.get("skills").unwrap_or(&json!({})))
        .into_iter()
        .filter(|(_, rank)| num(Some(rank)) > 0.0)
        .take(10)
    {
        let attr = skill_attr(&system, &skill, &attrs);
        let dice = num(pc.pointer(&format!("/attributes/{attr}"))) + num(Some(&rank));
        chips.push(chip(
            &format!("{attr}+{skill}"),
            &format!("I roll {attr}+{skill} to …"),
            None,
            &format!(
                "{} dice",
                if dice == 0.0 {
                    display(&rank)
                } else {
                    trim_num(dice)
                }
            ),
            false,
        ));
    }
    if chips.is_empty() {
        for attr in &attrs {
            let dice = pc
                .pointer(&format!("/attributes/{attr}"))
                .map(display)
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| "?".into());
            chips.push(chip(
                attr,
                &format!("I roll {attr} to …"),
                None,
                &format!("{dice} dice"),
                false,
            ));
        }
    }
    append_plays(parts, &plays_block(&chips.concat()), "")
}

fn ore_you(pc: &Value) -> String {
    let mut body = String::new();
    let skills = skill_pairs_desc(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&json!({})),
    );
    if !skills.is_empty() {
        body.push_str(&section("Skills", &ratings(&json!(skills))));
    }
    let locs = location_rows(pc);
    if locs.is_empty() {
        body.push_str(&section(
            "Wound locations",
            &list_block(
                "",
                &json!([
                    "Height 1 Left leg · 2 Right leg · 3–4 Left arm · 5–6 Right arm · 7–9 Torso · 10 Head.",
                    "Shock fills a box; killing crosses it out. A full location turns further shock into killing."
                ]),
            ),
        ));
    } else {
        body.push_str(&section("Wound locations", &list_block("", &json!(locs))));
    }
    body
}

fn location_rows(pc: &Value) -> Vec<String> {
    pairs(pc.get("locations").unwrap_or(&Value::Null))
        .into_iter()
        .filter_map(|(name, row)| {
            if row.is_null() {
                return None;
            }
            if row.is_string() || row.is_number() {
                return Some(format!("{name}: {}", display(&row)));
            }
            let shock = num(row.get("shock"));
            let killing = num(row.get("killing"));
            let cap = row
                .get("boxes")
                .map(|boxes| format!("/{}", trim_num(num(Some(boxes)))))
                .unwrap_or_default();
            Some(format!(
                "{name}: shock {}, killing {} ({}{cap})",
                trim_num(shock),
                trim_num(killing),
                trim_num(shock + killing)
            ))
        })
        .collect()
}

fn ore_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let mut chips = vec![
        chip(
            "Declare set",
            "I declare a set: …",
            None,
            "Width × height",
            false,
        ),
        chip(
            "Strike",
            "I Strike with …",
            None,
            "Width damage · height location",
            false,
        ),
    ];
    for (name, n) in skill_pairs_desc(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&json!({})),
    )
    .into_iter()
    .filter(|(_, n)| num(Some(n)) > 0.0)
    .take(8)
    {
        chips.push(chip(
            &format!("Declare · {name}"),
            &format!("I declare {name} ({}d) to …", display(&n)),
            None,
            "Pool",
            false,
        ));
    }
    append_plays(parts, &plays_block(&chips.concat()), "")
}

fn ember_you(pc: &Value, system: &Value) -> String {
    let mods = ability_map(pc, system);
    let mut body = String::new();
    let pairs: Vec<Value> = mods
        .iter()
        .map(|(key, value)| json!([key, signed(num(Some(value)))]))
        .collect();
    if !pairs.is_empty() {
        body.push_str(&section("Ability modifiers", &ratings(&json!(pairs))));
    }
    let mut combat = Vec::new();
    if pc.get("to_hit").is_some() {
        combat.push(json!(["To hit", signed(num(pc.get("to_hit")))]));
    }
    if let Some(damage) = pc.get("damage").filter(|value| *value != &json!("")) {
        combat.push(json!(["Damage", damage]));
    }
    if let Some(ac) = pc.get("ac") {
        combat.push(json!(["AC", ac]));
    }
    if !combat.is_empty() {
        body.push_str(&section("Combat", &ratings(&json!(combat))));
    }
    body
}

fn ember_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let system = state.get("system").cloned().unwrap_or(json!({}));
    let mods = ability_map(&pc, &system);
    let mut chips: Vec<String> = mods
        .iter()
        .map(|(name, value)| {
            chip(
                &format!("{name} {}", signed(num(Some(value)))),
                &format!("I make a {name} check."),
                Some(&json!({"type": "check", "ability": name, "difficulty": "medium"})),
                "d20 check",
                false,
            )
        })
        .collect();
    let hit = pc.get("to_hit").map(|_| signed(num(pc.get("to_hit"))));
    let dmg = pc
        .get("damage")
        .filter(|value| *value != &json!(""))
        .map(display);
    let mut attack_label = "Attack".to_string();
    let mut attack_hint = "Attack roll".to_string();
    if hit.is_some() || dmg.is_some() {
        let bits: Vec<String> = [hit.clone(), dmg.clone()].into_iter().flatten().collect();
        attack_label = format!("Attack ({})", bits.join(" / "));
        attack_hint = match (&hit, &dmg) {
            (Some(hit), Some(dmg)) => format!("d20 {hit}, damage {dmg}"),
            (Some(hit), None) => format!("d20 {hit}"),
            (None, Some(dmg)) => format!("Damage {dmg}"),
            _ => attack_hint,
        };
    }
    if let Some(foe) = primary_enemy(state) {
        let id = text(foe.get("id")).unwrap_or_default();
        let name = text(foe.get("name")).unwrap_or(id.clone());
        chips.push(chip(
            &attack_label,
            &format!("I attack {name}."),
            Some(&json!({"type": "attack", "target": id})),
            &attack_hint,
            false,
        ));
    } else {
        chips.push(chip(&attack_label, "I attack …", None, &attack_hint, false));
    }
    chips.push(chip(
        &text(system.pointer("/labels/look")).unwrap_or_else(|| "Search".into()),
        "I search the area.",
        None,
        "",
        false,
    ));
    append_plays(parts, &plays_block(&chips.concat()), "before")
}

fn gumshoe_you(pc: &Value) -> String {
    let mut html = String::new();
    let inv = sorted_pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&json!({})),
    );
    let gen: Vec<(String, Value)> = sorted_pairs(
        pc.get("general")
            .or_else(|| pc.get("pools"))
            .unwrap_or(&json!({})),
    )
    .into_iter()
    .filter(|(key, _)| key != "Health" && key != "Stability")
    .collect();
    if !inv.is_empty() {
        html.push_str(&section("Investigative", &ratings(&json!(inv))));
    }
    if !gen.is_empty() {
        html.push_str(&section("General pools", &ratings(&json!(gen))));
    }
    html
}

fn gumshoe_hands(state: &Value) -> String {
    let sys = state.get("system").cloned().unwrap_or(json!({}));
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let label = text(sys.pointer("/labels/hands")).unwrap_or_else(|| "Pools".into());
    let chips = gumshoe_pool_chips(&pc);
    let body = if chips.is_empty() {
        "<p class=\"empty-line\">No investigative or general pools on the sheet yet.</p>".into()
    } else {
        chips
    };
    section(&label, &format!("<div class=\"hand\">{body}</div>"))
}

fn gumshoe_pool_chips(pc: &Value) -> String {
    let mut chips = String::new();
    for (name, raw) in sorted_pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&json!({})),
    ) {
        let n = num(Some(&raw));
        chips.push_str(&chip(
            &if n > 0.0 {
                format!("{name} ({})", trim_num(n))
            } else {
                name.clone()
            },
            &format!("Spend 1 {name} to …"),
            None,
            if n > 0.0 {
                "Investigative spend"
            } else {
                "Pool empty"
            },
            n <= 0.0,
        ));
    }
    for (name, raw) in sorted_pairs(
        pc.get("general")
            .or_else(|| pc.get("pools"))
            .unwrap_or(&json!({})),
    ) {
        let n = num(Some(&raw));
        chips.push_str(&chip(
            &if n > 0.0 {
                format!("{name} ({})", trim_num(n))
            } else {
                name.clone()
            },
            &format!("Test {name} difficulty …"),
            None,
            if name == "Health" || name == "Stability" {
                "General / track"
            } else {
                "General test (0 spend ok)"
            },
            false,
        ));
    }
    chips
}

fn gumshoe_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let mut chips = Vec::new();
    for (name, raw) in sorted_pairs(
        pc.get("investigative")
            .or_else(|| pc.get("skills"))
            .unwrap_or(&json!({})),
    ) {
        let n = num(Some(&raw));
        chips.push(chip(
            &if n > 0.0 {
                format!("Investigate · {name}")
            } else {
                name.clone()
            },
            &if n > 0.0 {
                format!("Spend 1 {name} to …")
            } else {
                format!("Look with {name}")
            },
            None,
            "Investigative",
            false,
        ));
    }
    for (name, _) in sorted_pairs(
        pc.get("general")
            .or_else(|| pc.get("pools"))
            .unwrap_or(&json!({})),
    ) {
        if name == "Health" || name == "Stability" {
            continue;
        }
        chips.push(chip(
            &format!("Test · {name}"),
            &format!("Test {name} difficulty …"),
            None,
            "General",
            false,
        ));
    }
    if chips.is_empty() {
        parts.clone()
    } else {
        append_plays(parts, &plays_block(&chips.concat()), "before")
    }
}

fn amber_you(pc: &Value, system: &Value) -> String {
    let mut body = String::new();
    let ranks = amber_ranks(pc, system);
    if !ranks.is_empty() {
        body.push_str(&section("Ranks", &ratings(&json!(ranks))));
    }
    let powers = power_list(pc);
    if !powers.is_empty() {
        body.push_str(&section("Powers", &list_block("", &json!(powers))));
    }
    let stuff = stuff_note(pc.get("stuff"));
    if !stuff.is_empty() {
        body.push_str(&section("Stuff", &list_block("", &json!([stuff]))));
    }
    body
}

fn amber_ranks(pc: &Value, system: &Value) -> Vec<(String, Value)> {
    let raw = pc
        .get("ranks")
        .or_else(|| pc.get("attributes"))
        .or_else(|| pc.get("stats"))
        .cloned()
        .unwrap_or(json!({}));
    let names = attr_names(pc, system, &["Psyche", "Strength", "Endurance", "Warfare"]);
    let mut rows: Vec<(String, Value)> = names
        .iter()
        .map(|name| (name.clone(), raw.get(name).cloned().unwrap_or(json!("—"))))
        .collect();
    for (name, value) in pairs(&raw) {
        if !names.iter().any(|known| known == &name) {
            rows.push((name, value));
        }
    }
    rows
}

fn amber_pack(items: &Value, state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let powers = power_list(&pc);
    let label = pack_label(state, "Powers");
    let mut body = String::new();
    if !powers.is_empty() {
        body.push_str(&list_block("", &json!(powers)));
    }
    if items.as_array().is_some_and(|list| !list.is_empty()) {
        body.push_str(&pack_cards(items));
    }
    if body.is_empty() {
        format!(
            "<div class=\"empty-state\"><b>{}</b>No powers or gear on the sheet yet.</div>",
            esc(&label)
        )
    } else {
        section(&label, &body)
    }
}

fn amber_play(state: &Value, parts: &Value) -> Value {
    let system = state.get("system").cloned().unwrap_or(json!({}));
    let names = attr_names(
        &json!({}),
        &system,
        &["Psyche", "Strength", "Endurance", "Warfare"],
    );
    let mut chips: Vec<String> = names
        .iter()
        .map(|attr| {
            chip(
                &format!("Contest · {attr}"),
                &format!("I contest {attr} …"),
                None,
                "Rank compare",
                false,
            )
        })
        .collect();
    for (tactic, text) in [
        (
            "attribute",
            "I change the footing — test a different attribute …",
        ),
        ("help", "I change the footing by getting help …"),
        ("cheat", "I change the footing by cheating …"),
        ("leave", "I leave the contest …"),
    ] {
        chips.push(chip(
            &format!("Footing · {tactic}"),
            text,
            None,
            "Change the footing",
            false,
        ));
    }
    append_plays(parts, &plays_block(&chips.concat()), "")
}

fn d20_you(pc: &Value) -> String {
    let mut html = String::new();
    let mut combat = String::new();
    if present(pc.get("to_hit")) {
        combat.push_str(&stat("BAB", &fmt_bonus(pc.get("to_hit")), ""));
    }
    if present(pc.get("ac")) {
        combat.push_str(&stat("AC", &display(pc.get("ac").unwrap()), ""));
    }
    if present(pc.get("damage")) {
        combat.push_str(&stat("Damage", &display(pc.get("damage").unwrap()), ""));
    }
    let class = first_text(pc, &["class", "background", "occupation"]);
    if !class.is_empty() {
        combat.push_str(&stat("Class", &class, ""));
    }
    if pc.get("level").is_some() {
        combat.push_str(&stat("Level", &display(pc.get("level").unwrap()), ""));
    }
    if !combat.is_empty() {
        html.push_str(&section(
            "Combat",
            &format!("<div class=\"stats\">{combat}</div>"),
        ));
    }
    let saves = d20_saves(pc);
    if !saves.is_empty() {
        let rows: Vec<Value> = saves
            .iter()
            .map(|(name, value)| json!([name, fmt_bonus(Some(value))]))
            .collect();
        html.push_str(&section("Saves", &ratings(&json!(rows))));
    }
    let skills: Vec<Value> = d20_skills(pc)
        .into_iter()
        .take(10)
        .map(|(name, value)| json!([name, fmt_bonus(Some(&value))]))
        .collect();
    if !skills.is_empty() {
        html.push_str(&section("Skills", &ratings(&json!(skills))));
    }
    html
}

fn d20_saves(pc: &Value) -> Vec<(String, Value)> {
    let pools = d20_pools(pc);
    ["Fortitude", "Reflex", "Will"]
        .into_iter()
        .filter_map(|name| {
            pools
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| (name.to_string(), value.clone()))
        })
        .collect()
}

fn d20_pools(pc: &Value) -> Vec<(String, Value)> {
    let mut out = Map::new();
    for key in ["saves", "stats", "skills", "pools"] {
        for (name, value) in pairs(pc.get(key).unwrap_or(&Value::Null)) {
            out.entry(name).or_insert(value);
        }
    }
    out.into_iter().collect()
}

fn d20_skills(pc: &Value) -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = pairs(pc.get("skills").unwrap_or(&json!({})))
        .into_iter()
        .filter(|(key, _)| {
            !["fortitude", "reflex", "will"]
                .iter()
                .any(|save| key.eq_ignore_ascii_case(save))
        })
        .collect();
    rows.sort_by(|a, b| {
        num(Some(&b.1))
            .partial_cmp(&num(Some(&a.1)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn d20_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let mut chips = Vec::new();
    let bab = pc.get("to_hit").map(|value| fmt_bonus(Some(value)));
    chips.push(chip(
        &bab.as_ref()
            .map(|bab| format!("Attack ({bab})"))
            .unwrap_or_else(|| "Attack".into()),
        "Attack …",
        None,
        &bab.as_ref()
            .map(|bab| format!("BAB {bab}"))
            .unwrap_or_else(|| "Attack roll".into()),
        false,
    ));
    for (name, raw) in d20_saves(&pc) {
        chips.push(chip(
            &format!("Save · {name}"),
            &format!("Save {name} …"),
            None,
            &fmt_bonus(Some(&raw)),
            false,
        ));
    }
    for (name, raw) in d20_skills(&pc).into_iter().take(12) {
        chips.push(chip(
            &name,
            &format!("Check {name} …"),
            None,
            &fmt_bonus(Some(&raw)),
            false,
        ));
    }
    if chips.len() == 1
        && pc.get("skills").is_none()
        && d20_saves(&pc).is_empty()
        && pc.get("to_hit").is_none()
    {
        // keep the attack chip; original still appended even with only Attack
    }
    append_plays(parts, &plays_block(&chips.concat()), "before")
}

fn osr_you(pc: &Value) -> String {
    let mut html = String::new();
    let mut identity = String::new();
    let class = first_text(pc, &["class", "background", "occupation"]);
    if !class.is_empty() {
        identity.push_str(&stat("Class", &class, ""));
    }
    if pc.get("level").is_some() {
        identity.push_str(&stat("Level", &display(pc.get("level").unwrap()), ""));
    }
    if present(pc.get("to_hit")) {
        identity.push_str(&stat("To hit", &signed(num(pc.get("to_hit"))), ""));
    }
    if present(pc.get("ac")) {
        identity.push_str(&stat("AC", &display(pc.get("ac").unwrap()), ""));
    }
    if present(pc.get("damage")) {
        identity.push_str(&stat("Damage", &display(pc.get("damage").unwrap()), ""));
    }
    if !identity.is_empty() {
        html.push_str(&section(
            "Adventurer",
            &format!("<div class=\"stats\">{identity}</div>"),
        ));
    }
    let saves = osr_saves(pc);
    if !saves.is_empty() {
        let rows: Vec<Value> = saves
            .iter()
            .map(|(name, value)| json!([name, fmt_target(value)]))
            .collect();
        html.push_str(&section("Saving throws", &ratings(&json!(rows))));
    }
    let thief = thief_pairs(pc);
    if !thief.is_empty() {
        let rows: Vec<Value> = thief
            .iter()
            .map(|(name, value)| json!([name, fmt_pct(value)]))
            .collect();
        html.push_str(&section("Thief skills", &ratings(&json!(rows))));
    }
    html
}

fn osr_saves(pc: &Value) -> Vec<(String, Value)> {
    let mut pools = Map::new();
    for key in ["saves", "stats", "pools"] {
        if let Some(map) = pc.get(key).and_then(Value::as_object) {
            for (name, value) in map {
                pools.insert(name.clone(), value.clone());
            }
        }
    }
    ["Death", "Wands", "Paralysis", "Breath", "Spells"]
        .into_iter()
        .filter_map(|name| {
            pools
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case(name))
                .map(|(_, value)| (name.to_string(), value.clone()))
        })
        .collect()
}

fn thief_pairs(pc: &Value) -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = pairs(
        pc.get("skills")
            .or_else(|| pc.get("pools"))
            .unwrap_or(&json!({})),
    )
    .into_iter()
    .filter(|(name, _)| is_thief_skill(name))
    .collect();
    rows.sort_by(|a, b| {
        num(Some(&b.1))
            .partial_cmp(&num(Some(&a.1)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn is_thief_skill(name: &str) -> bool {
    let low = name.to_lowercase();
    if low == "attack"
        || ["death", "wands", "paralysis", "breath", "spells"]
            .iter()
            .any(|save| low == *save)
    {
        return false;
    }
    [
        "open locks",
        "remove traps",
        "find traps",
        "climb walls",
        "hear noise",
        "move silently",
        "hide in shadows",
        "pick pockets",
        "climb",
        "sneak",
        "hide",
        "locks",
        "traps",
        "pick pocket",
    ]
    .iter()
    .any(|hint| low.contains(hint) || hint.contains(&low))
}

fn osr_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let th = pc.get("to_hit").map(|_| signed(num(pc.get("to_hit"))));
    let mut chips = vec![
        chip(
            &th.as_ref()
                .map(|th| format!("Attack ({th})"))
                .unwrap_or_else(|| "Attack".into()),
            "Attack …",
            None,
            "To-hit",
            false,
        ),
        chip("Search", "Search the room …", None, "1-in-6 chance", false),
        chip(
            "Listen",
            "Listen at the door …",
            None,
            "1-in-6 chance",
            false,
        ),
        chip(
            "Force door",
            "Force the door …",
            None,
            "Dungeon chance",
            false,
        ),
    ];
    for (name, raw) in osr_saves(&pc) {
        chips.push(chip(
            &format!("Save · {name}"),
            &format!("Save {name} …"),
            None,
            &format!("Target {}", fmt_target(&raw)),
            false,
        ));
    }
    for (name, raw) in thief_pairs(&pc).into_iter().take(8) {
        chips.push(chip(
            &name,
            &format!("Use {name} …"),
            None,
            &fmt_pct(&raw),
            false,
        ));
    }
    append_plays(parts, &plays_block(&chips.concat()), "before")
}

fn fifth_you(pc: &Value) -> String {
    let mut html = String::new();
    let mut identity = String::new();
    let class = first_text(pc, &["class", "background", "occupation"]);
    let species = first_text(pc, &["species", "heritage", "race"]);
    if !class.is_empty() {
        identity.push_str(&stat("Class", &class, ""));
    }
    if !species.is_empty() {
        identity.push_str(&stat("Species", &species, ""));
    }
    if pc.get("level").is_some() {
        identity.push_str(&stat("Level", &display(pc.get("level").unwrap()), ""));
    }
    if let Some(atk) = fifth_attack(pc) {
        identity.push_str(&stat("Attack", &fmt_bonus(Some(&atk)), ""));
    }
    if present(pc.get("damage")) {
        identity.push_str(&stat("Damage", &display(pc.get("damage").unwrap()), ""));
    }
    if present(pc.get("ac")) {
        identity.push_str(&stat("AC", &display(pc.get("ac").unwrap()), ""));
    }
    if !identity.is_empty() {
        html.push_str(&section(
            "Character",
            &format!("<div class=\"stats\">{identity}</div>"),
        ));
    }
    let skills: Vec<Value> = fifth_skills(pc)
        .into_iter()
        .map(|(name, value)| json!([name, fmt_bonus(Some(&value))]))
        .collect();
    if !skills.is_empty() {
        html.push_str(&section("Skills", &ratings(&json!(skills))));
    }
    html
}

fn fifth_skills(pc: &Value) -> Vec<(String, Value)> {
    let mut rows: Vec<(String, Value)> = pairs(pc.get("skills").unwrap_or(&json!({})))
        .into_iter()
        .filter(|(key, _)| {
            let low = key.to_lowercase();
            ![
                "str",
                "dex",
                "con",
                "int",
                "wis",
                "cha",
                "strength",
                "dexterity",
                "constitution",
                "intelligence",
                "wisdom",
                "charisma",
                "attack",
            ]
            .contains(&low.as_str())
        })
        .collect();
    rows.sort_by(|a, b| {
        num(Some(&b.1))
            .partial_cmp(&num(Some(&a.1)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn fifth_attack(pc: &Value) -> Option<Value> {
    if present(pc.get("to_hit")) {
        return pc.get("to_hit").cloned();
    }
    pc.pointer("/skills/Attack")
        .or_else(|| pc.pointer("/skills/attack"))
        .cloned()
}

fn fifth_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let atk = fifth_attack(&pc);
    let mut chips = vec![
        chip("Check", "Check …", None, "Ability or skill", false),
        chip(
            &atk.as_ref()
                .map(|atk| format!("Attack ({})", fmt_bonus(Some(atk))))
                .unwrap_or_else(|| "Attack".into()),
            "Attack …",
            None,
            &atk.as_ref()
                .map(|atk| fmt_bonus(Some(atk)))
                .unwrap_or_else(|| "Attack roll".into()),
            false,
        ),
        chip("Save", "Save …", None, "Saving throw", false),
    ];
    let skills = fifth_skills(&pc);
    if let Some((name, raw)) = skills
        .iter()
        .find(|(name, _)| name.to_lowercase().contains("perception"))
    {
        chips.push(chip(
            &format!("Perception ({})", fmt_bonus(Some(raw))),
            "Make a Perception check …",
            None,
            &fmt_bonus(Some(raw)),
            false,
        ));
        let _ = name;
    } else {
        chips.push(chip(
            "Perception",
            "Make a Perception check …",
            None,
            "Look / notice",
            false,
        ));
    }
    for (name, raw) in skills.into_iter().take(10) {
        if name.to_lowercase().contains("perception") {
            continue;
        }
        let low = name.to_lowercase();
        if low.contains("save")
            || low.contains("fortitude")
            || low.contains("reflex")
            || low.contains("will")
        {
            chips.push(chip(
                &format!("Save · {name}"),
                &format!("Save {name} …"),
                None,
                &fmt_bonus(Some(&raw)),
                false,
            ));
        } else {
            chips.push(chip(
                &name,
                &format!("Check {name} …"),
                None,
                &fmt_bonus(Some(&raw)),
                false,
            ));
        }
    }
    append_plays(parts, &plays_block(&chips.concat()), "before")
}

fn fourth_you(pc: &Value) -> String {
    let mut html = String::new();
    let defs = defense_pairs(pc);
    if !defs.is_empty() {
        html.push_str(&section("Defenses", &ratings(&json!(defs))));
    }
    if let Some(background) = text(pc.get("background")) {
        html.push_str(&section(
            "Class / role",
            &list_block("", &json!([background])),
        ));
    }
    let powers = power_names(pc);
    if !powers.is_empty() {
        html.push_str(&section("Powers", &list_block("", &json!(powers))));
    }
    let skills = skill_pairs_desc(pc.get("skills").unwrap_or(&json!({})));
    if !skills.is_empty() {
        html.push_str(&section("Skills", &ratings(&json!(skills))));
    }
    html
}

fn defense_pairs(pc: &Value) -> Vec<(String, Value)> {
    let stats = pc.get("stats").cloned().unwrap_or(json!({}));
    let mut pairs_out = Vec::new();
    let mut used = Vec::new();
    let push = |label: &str,
                value: Value,
                pairs_out: &mut Vec<(String, Value)>,
                used: &mut Vec<String>| {
        if value.is_null() || value == json!("") {
            return;
        }
        let key = label.to_lowercase();
        if used.iter().any(|seen| seen == &key) {
            return;
        }
        used.push(key);
        pairs_out.push((label.to_string(), value));
    };
    for key in [
        "AC",
        "Armor Class",
        "Fortitude",
        "Fort",
        "Reflex",
        "Ref",
        "Will",
    ] {
        if let Some(value) = stats.get(key) {
            let label = match key {
                "Armor Class" => "AC",
                "Fort" => "Fortitude",
                "Ref" => "Reflex",
                other => other,
            };
            push(label, value.clone(), &mut pairs_out, &mut used);
        }
    }
    for (key, value) in pairs(&stats) {
        let low = key.to_lowercase();
        if low.starts_with("ac")
            || low.starts_with("armor")
            || low.starts_with("fort")
            || low.starts_with("reflex")
            || low.starts_with("will")
            || low.starts_with("defen")
        {
            push(&key, value, &mut pairs_out, &mut used);
        }
    }
    pairs_out
}

fn power_names(pc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    let mut add = |value: &Value| {
        if value.is_null() || value == &json!("") {
            return;
        }
        if value.is_object() {
            if let Some(name) = text(value.get("name"))
                .or_else(|| text(value.get("id")))
                .or_else(|| text(value.get("power")))
                .or_else(|| text(value.get("title")))
            {
                let key = name.to_lowercase();
                if !seen.iter().any(|row| row == &key) {
                    seen.push(key);
                    out.push(name);
                }
            }
            return;
        }
        let name = display(value).trim().to_string();
        if name.is_empty() {
            return;
        }
        let key = name.to_lowercase();
        if !seen.iter().any(|row| row == &key) {
            seen.push(key);
            out.push(name);
        }
    };
    for key in ["traits", "powers"] {
        for value in pc.get(key).and_then(Value::as_array).into_iter().flatten() {
            add(value);
        }
    }
    out
}

fn fourth_hands(state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let sys = state.get("system").cloned().unwrap_or(json!({}));
    let label = text(sys.pointer("/labels/hands")).unwrap_or_else(|| "Surges".into());
    let (surges, max_surges) = surge_counts(&pc);
    let mut body = track("Healing surges", &json!(surges), &json!(max_surges), "");
    let mut chips = vec![chip(
        "Spend healing surge",
        "Spend a healing surge to regain hit points.",
        None,
        if surges > 0.0 { "" } else { "No surges left" },
        surges <= 0.0,
    )];
    let powers = power_names(&pc);
    if powers.is_empty() {
        chips.push(chip(
            "Use encounter power …",
            "Use encounter power …",
            None,
            "",
            false,
        ));
    } else {
        for name in powers {
            chips.push(chip(
                &format!("Use encounter power · {name}"),
                &format!("Use encounter power {name}."),
                None,
                "",
                false,
            ));
        }
    }
    body.push_str(&format!("<div class=\"hand\">{}</div>", chips.concat()));
    section(&label, &body)
}

fn surge_counts(pc: &Value) -> (f64, f64) {
    let max_hp = num(pc.get("max_hp").or_else(|| pc.get("hp")));
    let fallback = if max_hp.is_finite() && max_hp > 0.0 {
        (max_hp / 6.0).floor().max(1.0)
    } else {
        6.0
    };
    let max = if present(pc.get("max_surges")) {
        num(pc.get("max_surges"))
    } else {
        fallback
    };
    let max_safe = if max.is_finite() && max > 0.0 {
        max
    } else {
        fallback
    };
    let cur = if present(pc.get("surges")) {
        num(pc.get("surges"))
    } else {
        max_safe
    };
    (
        if cur.is_finite() {
            cur.max(0.0)
        } else {
            max_safe
        },
        max_safe,
    )
}

fn fourth_play(state: &Value, parts: &Value) -> Value {
    let powers = power_names(state.get("pc").unwrap_or(&json!({})));
    if powers.is_empty() {
        return parts.clone();
    }
    let chips = powers
        .iter()
        .map(|name| chip(name, &format!("I use {name}."), None, "", false))
        .collect::<Vec<_>>()
        .concat();
    append_plays(parts, &plays_block(&chips), "before")
}

fn fitd_you(pc: &Value, system: &Value) -> String {
    let actions = action_map(pc, system);
    let mut body = String::new();
    let attrs = attribute_dots(&actions);
    if attrs.iter().any(|(_, n)| *n > 0.0) {
        let rows: Vec<Value> = attrs.iter().map(|(name, n)| json!([name, n])).collect();
        body.push_str(&section("Attributes", &ratings(&json!(rows))));
    }
    if !actions.is_empty() {
        let rows: Vec<Value> = actions.iter().map(|(name, n)| json!([name, n])).collect();
        body.push_str(&section("Actions", &ratings(&json!(rows))));
    }
    body.push_str(&track(
        "Stress",
        &json!(num(pc.get("stress").or_else(|| pc.get("sanity")))),
        &json!(nonzero(
            num(pc.get("max_stress").or_else(|| pc.get("max_sanity"))),
            9.0
        )),
        "mind",
    ));
    if pc.get("trauma").is_some() {
        body.push_str(&track(
            "Trauma",
            &json!(num(pc.get("trauma"))),
            &json!(nonzero(num(pc.get("max_trauma")), 4.0)),
            "mind",
        ));
    }
    let harm = harm_lines(pc.get("harm"));
    if !harm.is_empty() {
        body.push_str(&section("Harm", &list_block("", &json!(harm))));
    }
    let specials = special_rows(pc);
    if !specials.is_empty() {
        body.push_str(&section("Specials", &list_block("", &json!(specials))));
    }
    if let Some(background) = text(pc.get("background")) {
        body.push_str(&section("Playbook", &list_block("", &json!([background]))));
    }
    body
}

fn action_map(pc: &Value, system: &Value) -> Vec<(String, f64)> {
    let raw = pc
        .get("actions")
        .or_else(|| pc.get("skills"))
        .cloned()
        .unwrap_or(json!({}));
    let names = if system
        .get("attributes")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        system
            .get("attributes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>()
    } else {
        pairs(&raw).into_iter().map(|(name, _)| name).collect()
    };
    let mut map = Vec::new();
    for name in &names {
        map.push((name.clone(), num(raw.get(name))));
    }
    for (name, value) in pairs(&raw) {
        if !map.iter().any(|(known, _)| known == &name) {
            map.push((name, num(Some(&value))));
        }
    }
    map
}

fn attribute_dots(actions: &[(String, f64)]) -> Vec<(String, f64)> {
    [
        ("Insight", ["Hunt", "Study", "Survey", "Tinker"]),
        ("Prowess", ["Finesse", "Prowl", "Skirmish", "Wreck"]),
        ("Resolve", ["Attune", "Command", "Consort", "Sway"]),
    ]
    .into_iter()
    .map(|(attr, row)| {
        let n = row
            .iter()
            .filter(|name| {
                actions
                    .iter()
                    .find(|(known, _)| known == *name)
                    .is_some_and(|(_, value)| *value >= 1.0)
            })
            .count() as f64;
        (attr.to_string(), n)
    })
    .collect()
}

fn harm_lines(harm: Option<&Value>) -> Vec<String> {
    let Some(harm) = harm.filter(|value| !value.is_null() && **value != json!("")) else {
        return Vec::new();
    };
    if let Some(rows) = harm.as_array() {
        return rows
            .iter()
            .filter_map(|row| {
                if row.is_null() {
                    return None;
                }
                if let Some(text) = row.as_str() {
                    return Some(text.to_string());
                }
                if row.is_object() {
                    let level = row.get("level").map(|level| format!("L{}", display(level)));
                    let text = text(row.get("text"))
                        .or_else(|| text(row.get("name")))
                        .or_else(|| text(row.get("injury")))
                        .or_else(|| text(row.get("description")))
                        .unwrap_or_default();
                    let line = [level.unwrap_or_default(), text]
                        .into_iter()
                        .filter(|part| !part.is_empty())
                        .collect::<Vec<_>>()
                        .join(" — ");
                    return if line.is_empty() { None } else { Some(line) };
                }
                Some(display(row))
            })
            .collect();
    }
    if harm.is_object() {
        return pairs(harm)
            .into_iter()
            .filter_map(|(key, value)| {
                if value.is_null() || value == json!("") {
                    return None;
                }
                if value.is_object() {
                    Some(format!(
                        "{key}: {}",
                        text(value.get("text"))
                            .or_else(|| text(value.get("name")))
                            .unwrap_or_default()
                    ))
                } else {
                    Some(format!("{key}: {}", display(&value)))
                }
            })
            .collect();
    }
    vec![display(harm)]
}

fn special_rows(pc: &Value) -> Vec<String> {
    let mut rows = Vec::new();
    for key in ["traits", "specials"] {
        for value in pc.get(key).and_then(Value::as_array).into_iter().flatten() {
            if let Some(text) = text(Some(value)) {
                if !rows.iter().any(|row| row == &text) {
                    rows.push(text);
                }
            }
        }
    }
    match pc.get("powers") {
        Some(Value::Array(powers)) => {
            for value in powers {
                if let Some(text) = text(Some(value)) {
                    if !rows.iter().any(|row| row == &text) {
                        rows.push(text);
                    }
                }
            }
        }
        Some(value) if !value.is_null() => {
            let text = display(value);
            if !text.is_empty() && !rows.iter().any(|row| row == &text) {
                rows.push(text);
            }
        }
        _ => {}
    }
    rows
}

fn fitd_pack(items: &Value, state: &Value) -> String {
    let label = pack_label(state, "Load");
    framed_pack(
        &label,
        items,
        Some(&format!(
            "<div class=\"empty-state\"><b>{}</b>Nothing on your load yet — mark light, normal, or heavy when you gear up.</div>",
            esc(&label)
        )),
    )
}

fn fitd_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let system = state.get("system").cloned().unwrap_or(json!({}));
    let mut chips: Vec<String> = action_map(&pc, &system)
        .into_iter()
        .filter(|(_, value)| *value > 0.0)
        .map(|(name, _)| chip(&name, &format!("I {name} to …"), None, "", false))
        .collect();
    chips.push(chip("Resist", "I resist with …", None, "", false));
    chips.push(chip("Push", "I push myself to …", None, "", false));
    append_plays(parts, &plays_block(&chips.concat()), "")
}

fn icrpg_you(pc: &Value, system: &Value) -> String {
    let hp = num(pc.get("hp"));
    let max = nonzero(num(pc.get("max_hp")), 1.0);
    let hearts = ((max / 10.0).ceil() as i64).max(1);
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(&text(pc.get("name")).unwrap_or_else(|| "Hero".into()))
    );
    html.push_str(&track("Hearts", &json!(hp), &json!(max), ""));
    html.push_str(&format!(
        "<div class=\"ratings\"><div class=\"rate\"><span>Hearts</span><b>{}</b></div></div>",
        esc(&hearts.to_string())
    ));
    let mods = pc
        .get("stats")
        .or_else(|| pc.get("modifiers"))
        .cloned()
        .unwrap_or(json!({}));
    let names = attr_names(pc, system, &["STR", "DEX", "CON", "INT", "WIS", "CHA"]);
    let mut tiles = names
        .iter()
        .filter(|key| mods.get(*key).is_some())
        .map(|key| stat(key, &display(mods.get(key).unwrap()), ""))
        .collect::<String>();
    if tiles.is_empty() {
        tiles = pairs(&mods)
            .into_iter()
            .map(|(key, value)| stat(&key, &display(&value), ""))
            .collect();
    }
    if !tiles.is_empty() {
        html.push_str(&format!("<div class=\"stats\">{tiles}</div>"));
    }
    let effort = effort_pairs(pc.get("effort"));
    if !effort.is_empty() {
        html.push_str(&section("Effort dice", &ratings(&json!(effort))));
    }
    let loot: Vec<String> = pc
        .get("loot")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(loot_label)
        .filter(|name| !name.is_empty())
        .collect();
    if !loot.is_empty() {
        html.push_str(&section("Loot cards", &list_block("", &json!(loot))));
    }
    html
}

fn effort_pairs(effort: Option<&Value>) -> Vec<(String, String)> {
    let map = effort.cloned().unwrap_or(json!({}));
    let mut seen = Vec::new();
    let mut pairs_out = Vec::new();
    for key in ["Basic", "Weapons", "Guns", "Magic", "Ultimate"] {
        if let Some(value) = map.get(key) {
            seen.push(key.to_string());
            pairs_out.push((key.to_string(), format!("d{}", display(value))));
        }
    }
    for (key, value) in pairs(&map) {
        if !seen.iter().any(|known| known == &key) {
            pairs_out.push((key, format!("d{}", display(&value))));
        }
    }
    pairs_out
}

fn loot_label(entry: &Value) -> String {
    if let Some(text) = entry.as_str() {
        return text.to_string();
    }
    text(entry.get("name"))
        .or_else(|| text(entry.get("id")))
        .or_else(|| text(entry.get("title")))
        .unwrap_or_default()
}

fn icrpg_pack(items: &Value, state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let mut list = Vec::new();
    for entry in pc
        .get("loot")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let name = loot_label(entry);
        if name.is_empty() {
            continue;
        }
        if entry.is_string() {
            list.push(json!({"name": name, "kind": "loot"}));
        } else {
            let mut row = entry.as_object().cloned().unwrap_or_default();
            row.insert("name".into(), json!(name));
            if text(row.get("kind")).is_none() {
                row.insert("kind".into(), json!("loot"));
            }
            list.push(Value::Object(row));
        }
    }
    for card in items.as_array().into_iter().flatten() {
        if let Some(name) = card.as_str() {
            list.push(json!({"name": name, "kind": "loot"}));
        } else {
            let mut row = card.as_object().cloned().unwrap_or_default();
            if text(row.get("kind")).is_none() {
                row.insert("kind".into(), json!("loot"));
            }
            list.push(Value::Object(row));
        }
    }
    framed_pack(
        "Loot",
        &json!(list),
        Some("<div class=\"empty-state\"><b>No loot</b>Most of what you can do comes from loot cards.</div>"),
    )
}

fn icrpg_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let sys = state.get("system").cloned().unwrap_or(json!({}));
    let mods = pc
        .get("stats")
        .or_else(|| pc.get("modifiers"))
        .cloned()
        .unwrap_or(json!({}));
    let names = attr_names(&pc, &sys, &["STR", "DEX", "CON", "INT", "WIS", "CHA"]);
    let mut chips = Vec::new();
    let mut used = Vec::new();
    for key in &names {
        let Some(value) = mods.get(key) else {
            continue;
        };
        used.push(key.clone());
        let bonus = num(Some(value));
        chips.push(chip(
            &format!("Attempt {key}"),
            &format!("I attempt with {key}"),
            None,
            &format!("d20 {}", signed(bonus)),
            false,
        ));
    }
    for (key, value) in pairs(&mods) {
        if used.iter().any(|known| known == &key) {
            continue;
        }
        chips.push(chip(
            &format!("Attempt {key}"),
            &format!("I attempt with {key}"),
            None,
            &format!("d20 {}", signed(num(Some(&value)))),
            false,
        ));
    }
    if chips.is_empty() {
        chips.push(chip(
            "Attempt",
            "I attempt",
            None,
            "d20 + stat vs room target",
            false,
        ));
    }
    chips.push(chip(
        "Easy attempt",
        "I attempt easy",
        None,
        "Target − 3",
        false,
    ));
    chips.push(chip(
        "Hard attempt",
        "I attempt hard",
        None,
        "Target + 3",
        false,
    ));
    chips.push(chip(
        "Roll effort",
        "I roll effort",
        None,
        "Effort die vs hearts",
        false,
    ));
    let block = format!(
        "<div class=\"seen\"><div class=\"who\">Attempts</div>{}</div>",
        plays_block(&chips.concat())
    );
    append_plays(parts, &block, "before")
}

fn gurps_you(pc: &Value) -> String {
    let hp = num(pc.get("hp").or_else(|| pc.pointer("/stats/HP")));
    let max = nonzero(
        num(pc.get("max_hp").or_else(|| pc.pointer("/stats/HP"))),
        1.0,
    );
    let mut html = format!(
        "<div class=\"hero-name\">{}</div>",
        esc(&text(pc.get("name")).unwrap_or_else(|| "Character".into()))
    );
    html.push_str(&track("HP", &json!(hp), &json!(max), ""));
    let attrs = pc.get("attributes").cloned().unwrap_or(json!({}));
    let mut tiles = ["ST", "DX", "IQ", "HT"]
        .into_iter()
        .filter(|key| attrs.get(*key).is_some())
        .map(|key| stat(key, &display(attrs.get(key).unwrap()), ""))
        .collect::<String>();
    if tiles.is_empty() {
        tiles = pairs(&attrs)
            .into_iter()
            .map(|(key, value)| stat(&key, &display(&value), ""))
            .collect();
    }
    if !tiles.is_empty() {
        html.push_str(&format!("<div class=\"stats\">{tiles}</div>"));
    }
    let stats = pc.get("stats").cloned().unwrap_or(json!({}));
    let mut secondary = Vec::new();
    let mut seen = Vec::new();
    for key in [
        "Will",
        "Per",
        "Basic Speed",
        "Basic Move",
        "Dodge",
        "Parry",
        "Block",
        "DR",
    ] {
        if let Some(value) = stats.get(key) {
            seen.push(key.to_string());
            secondary.push((key.to_string(), value.clone()));
        }
    }
    for (key, value) in pairs(&stats) {
        if seen.iter().any(|known| known == &key) || key == "FP" || key == "HP" {
            continue;
        }
        secondary.push((key, value));
    }
    if !secondary.is_empty() {
        html.push_str(&section("Secondary", &ratings(&json!(secondary))));
    }
    if let Some(fp) = gurps_fp(pc) {
        html.push_str(&track(
            "FP",
            &json!(fp),
            &json!(nonzero(num(stats.get("FP")), fp)),
            "mind",
        ));
    }
    let skills = skill_pairs_desc(pc.get("skills").unwrap_or(&json!({})));
    if !skills.is_empty() {
        html.push_str(&section("Skills", &ratings(&json!(skills))));
    }
    html
}

fn gurps_fp(pc: &Value) -> Option<f64> {
    if pc.get("fp").is_some() {
        return Some(num(pc.get("fp")));
    }
    pc.pointer("/stats/FP").map(|value| num(Some(value)))
}

fn gurps_pack(items: &Value, state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let mut list = Vec::new();
    for gear in pc
        .get("gear")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        if gear.is_null() {
            continue;
        }
        if let Some(name) = gear.as_str() {
            list.push(json!({"name": name, "kind": "gear"}));
        } else {
            let mut row = gear.as_object().cloned().unwrap_or_default();
            if text(row.get("name")).is_none() {
                if let Some(id) = text(row.get("id")) {
                    row.insert("name".into(), json!(id));
                }
            }
            if text(row.get("kind")).is_none() {
                row.insert("kind".into(), json!("gear"));
            }
            list.push(Value::Object(row));
        }
    }
    for card in items.as_array().into_iter().flatten() {
        if let Some(name) = card.as_str() {
            list.push(json!({"name": name, "kind": "gear"}));
        } else {
            let mut row = card.as_object().cloned().unwrap_or_default();
            if text(row.get("kind")).is_none() {
                row.insert("kind".into(), json!("gear"));
            }
            list.push(Value::Object(row));
        }
    }
    framed_pack("Gear", &json!(list), None)
}

fn gurps_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let stats = pc.get("stats").cloned().unwrap_or(json!({}));
    let skills = skill_pairs_desc(pc.get("skills").unwrap_or(&json!({})));
    let mut block = String::new();
    if !skills.is_empty() {
        let chips = skills
            .iter()
            .take(12)
            .map(|(name, level)| {
                chip(
                    name,
                    &format!("I use {name}"),
                    None,
                    &format!("3d6 ≤ {}", display(level)),
                    false,
                )
            })
            .collect::<Vec<_>>()
            .concat();
        block.push_str(&format!(
            "<div class=\"seen\"><div class=\"who\">Skills</div>{}</div>",
            plays_block(&chips)
        ));
    }
    let maneuvers = [
        ("Attack", "I attack", "One strike"),
        ("All-Out Attack", "I all-out attack", "No active defense"),
        ("All-Out Defense", "I all-out defend", "Better defenses"),
        ("Move", "I move", "Change position"),
        ("Aim", "I aim", "Prepare a shot"),
        ("Ready", "I ready", "Draw or prepare"),
    ]
    .into_iter()
    .map(|(label, text, hint)| chip(label, text, None, hint, false))
    .collect::<Vec<_>>()
    .concat();
    block.push_str(&format!(
        "<div class=\"seen\"><div class=\"who\">Maneuvers</div>{}</div>",
        plays_block(&maneuvers)
    ));
    let defenses: Vec<(&str, Option<&Value>)> = ["Dodge", "Parry", "Block"]
        .into_iter()
        .map(|label| (label, stats.get(label)))
        .filter(|(_, value)| value.is_some())
        .collect();
    let def_rows = if defenses.is_empty() {
        vec![("Dodge", None), ("Parry", None), ("Block", None)]
    } else {
        defenses
    };
    let chips = def_rows
        .into_iter()
        .map(|(label, score)| {
            chip(
                label,
                &format!("I {}", label.to_lowercase()),
                None,
                &score
                    .map(|score| format!("3d6 ≤ {}", display(score)))
                    .unwrap_or_else(|| "Active defense".into()),
                false,
            )
        })
        .collect::<Vec<_>>()
        .concat();
    block.push_str(&format!(
        "<div class=\"seen\"><div class=\"who\">Active defense</div>{}</div>",
        plays_block(&chips)
    ));
    append_plays(parts, &block, "before")
}

fn fate_you(pc: &Value) -> String {
    let mut html = String::new();
    let phys = stress_boxes("Physical stress", pc.get("physical_stress"));
    let ment = stress_boxes("Mental stress", pc.get("mental_stress"));
    if !phys.is_empty() || !ment.is_empty() {
        html.push_str(&format!("<div class=\"stats\">{phys}{ment}</div>"));
    }
    let mut by_rank: Vec<(i64, Vec<String>)> = Vec::new();
    for (name, value) in pairs(pc.get("skills").unwrap_or(&json!({}))) {
        let bonus = num(Some(&value)) as i64;
        if let Some((_, names)) = by_rank.iter_mut().find(|(rank, _)| *rank == bonus) {
            names.push(name);
        } else {
            by_rank.push((bonus, vec![name]));
        }
    }
    by_rank.sort_by(|a, b| b.0.cmp(&a.0));
    if !by_rank.is_empty() {
        let rows: Vec<String> = by_rank
            .into_iter()
            .map(|(rank, mut names)| {
                names.sort();
                format!("{}: {}", ladder_label(rank as f64), names.join(", "))
            })
            .collect();
        html.push_str(&section("Skill pyramid", &list_block("", &json!(rows))));
    }
    let cons = pc.get("consequences").cloned().unwrap_or(json!({}));
    let rows: Vec<String> = [("mild", 2), ("moderate", 4), ("severe", 6)]
        .into_iter()
        .map(|(sev, absorb)| {
            let title = {
                let mut chars = sev.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => sev.to_string(),
                }
            };
            let raw = cons.get(sev).map(display).unwrap_or_default();
            if raw.trim().is_empty() {
                format!("{title} (−{absorb}): free")
            } else {
                format!("{title} (−{absorb}): {}", raw.trim())
            }
        })
        .collect();
    html.push_str(&section("Consequences", &list_block("", &json!(rows))));
    html
}

fn stress_boxes(label: &str, boxes: Option<&Value>) -> String {
    let Some(rows) = boxes
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    else {
        return String::new();
    };
    let text = rows
        .iter()
        .map(|box_| format!("[{}]", display(box_)))
        .collect::<Vec<_>>()
        .join(" ");
    stat(label, if text.is_empty() { "—" } else { &text }, "")
}

fn ladder_label(bonus: f64) -> String {
    let name = match bonus as i64 {
        8 => Some("Legendary"),
        7 => Some("Epic"),
        6 => Some("Fantastic"),
        5 => Some("Superb"),
        4 => Some("Great"),
        3 => Some("Good"),
        2 => Some("Fair"),
        1 => Some("Average"),
        0 => Some("Mediocre"),
        -1 => Some("Poor"),
        -2 => Some("Terrible"),
        _ => None,
    };
    match name {
        Some(name) => format!("{name} ({})", signed(bonus)),
        None => signed(bonus),
    }
}

fn fate_pack(items: &Value, state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let stunts = stunt_list(&pc);
    let mut html = if stunts.is_empty() {
        section(
            "Stunts",
            "<p class=\"empty-line\">No stunts on the sheet yet.</p>",
        )
    } else {
        section("Stunts", &list_block("", &json!(stunts)))
    };
    if items.as_array().is_some_and(|list| !list.is_empty()) {
        html.push_str(&section("Inventory", &pack_cards(items)));
    } else {
        html.push_str(&section(
            "Inventory",
            "<p class=\"empty-line\">Nothing carried.</p>",
        ));
    }
    html
}

fn fate_hands(state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let sys = state.get("system").cloned().unwrap_or(json!({}));
    let label = text(sys.pointer("/labels/hands")).unwrap_or_else(|| "Fate points".into());
    let fp = num(pc
        .get("fate_points")
        .or_else(|| pc.get("pool"))
        .or(Some(&json!(3))));
    let refresh = nonzero(num(pc.get("refresh").or(Some(&json!(3)))), 3.0);
    let aspects = aspect_list(&pc);
    let skill = top_skill(&pc);
    let mut body = track("Fate points", &json!(fp), &json!(refresh), "mind");
    body.push_str("<p class=\"empty-line\">Spend to invoke; gain one when you accept a compel.</p><div class=\"plays\">");
    if aspects.is_empty() {
        let invoke = json!({"type": "check", "ability": skill.0, "invokes": 1, "purpose": "invoke", "dc": 0});
        body.push_str(&chip(
            "Invoke an aspect",
            "Invoke an aspect for +2",
            if fp > 0.0 { Some(&invoke) } else { None },
            &if fp > 0.0 {
                format!("{} +2", skill.0)
            } else {
                "No fate points".into()
            },
            fp <= 0.0,
        ));
        body.push_str(&chip("Accept a compel", "Accept a compel", None, "", false));
    } else {
        for aspect in aspects {
            let short = short_aspect(&aspect, 28);
            let invoke = json!({"type": "check", "ability": skill.0, "invokes": 1, "purpose": "invoke", "dc": 0});
            body.push_str(&chip(
                &format!("Invoke {short}"),
                &format!("Invoke {aspect} for +2"),
                if fp > 0.0 { Some(&invoke) } else { None },
                &if fp > 0.0 {
                    format!("{} +2", skill.0)
                } else {
                    "No fate points".into()
                },
                fp <= 0.0,
            ));
            body.push_str(&chip(
                &format!("Compel: {short}"),
                &format!("Accept a compel on {aspect}"),
                None,
                "",
                false,
            ));
        }
    }
    body.push_str("</div>");
    section(&label, &body)
}

fn fate_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let skill = top_skill(&pc);
    let mut chips: Vec<String> = [
        ("Create advantage", "create"),
        ("Overcome", "overcome"),
        ("Attack", "attack"),
        ("Defend", "defend"),
    ]
    .into_iter()
    .map(|(label, purpose)| {
        chip(
            label,
            label,
            Some(&json!({"type": "check", "ability": skill.0, "purpose": purpose, "dc": 0})),
            &format!("{} {}", skill.0, signed(skill.1)),
            false,
        )
    })
    .collect();
    let fp = num(pc.get("fate_points").or_else(|| pc.get("pool")));
    for aspect in aspect_list(&pc) {
        let invoke = json!({"type": "check", "ability": skill.0, "invokes": 1, "purpose": "invoke", "dc": 0});
        chips.push(chip(
            &format!("Invoke {}", short_aspect(&aspect, 28)),
            &format!("Invoke {aspect}"),
            if fp > 0.0 { Some(&invoke) } else { None },
            if fp > 0.0 {
                "Spend fate point"
            } else {
                "No fate points"
            },
            fp <= 0.0,
        ));
    }
    let block = format!(
        "<div class=\"seen\"><div class=\"who\">Four actions</div>{}</div>",
        plays_block(&chips.concat())
    );
    append_plays(parts, &block, "before")
}

fn brp_you(pc: &Value) -> String {
    let mut bits = String::new();
    if pc.get("luck").is_none() {
        if let Some(luck) = pc.get("Luck") {
            bits.push_str(&stat("Luck", &display(luck), ""));
        }
    }
    if pc.get("magic_points").is_none() {
        if let Some(alt) = pc.get("mp").or_else(|| pc.get("MP")) {
            let alt_max = pc.get("max_mp").or_else(|| pc.get("max_MP")).unwrap_or(alt);
            bits.push_str(&track("Magic", alt, alt_max, "mind"));
        }
    }
    let occ: Vec<String> = pc
        .get("occupation_skills")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|name| text(Some(name)))
        .collect();
    if !occ.is_empty() {
        let skills = skill_map(pc);
        let rows: Vec<Value> = occ
            .iter()
            .map(|name| {
                json!([
                    name,
                    find_skill(&skills, name)
                        .map(|(_, value)| json!(value))
                        .unwrap_or(json!("—"))
                ])
            })
            .collect();
        bits.push_str(&section("Occupation skills", &ratings(&json!(rows))));
    }
    let weapons = weapon_rows(pc);
    if !weapons.is_empty() {
        bits.push_str(&section("Weapons", &list_block("", &json!(weapons))));
    }
    let story = pc.get("backstory").cloned().unwrap_or(json!({}));
    let keys = [
        "personal",
        "ideology",
        "people",
        "locations",
        "possessions",
        "traits",
        "injuries",
        "phobias",
        "arcane",
        "encounters",
    ];
    let base = ["personal", "traits", "injuries", "phobias"];
    let mut extra = Vec::new();
    for key in keys {
        if base.contains(&key) {
            continue;
        }
        if let Some(value) = story
            .get(key)
            .filter(|value| *value != &json!("") && !value.is_null())
        {
            let mut chars = key.chars();
            let title = match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => key.to_string(),
            };
            extra.push(format!("{title}: {}", display(value)));
        }
    }
    for (key, value) in pairs(&story) {
        if keys.contains(&key.as_str()) || value.is_null() || value == json!("") {
            continue;
        }
        extra.push(format!("{key}: {}", display(&value)));
    }
    if !extra.is_empty() {
        bits.push_str(&format!(
            "<details class=\"skill-more\"><summary>Background</summary>{}</details>",
            list_block("", &json!(extra))
        ));
    }
    bits
}

fn brp_pack(items: &Value, state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let label = pack_label(state, "Kit");
    let notes = gear_notes(&pc);
    let inv = items.as_array().cloned().unwrap_or_default();
    if inv.is_empty() && notes.is_empty() {
        return format!(
            "<div class=\"seen\"><div class=\"who\">{}</div>\n          <div class=\"empty-state\"><b>Empty kit</b>No carried gear or sheet notes yet.</div></div>",
            esc(&label)
        );
    }
    if inv.is_empty() {
        return format!(
            "<div class=\"seen\"><div class=\"who\">{}</div>\n          <p class=\"empty-line\">Sheet gear (not yet in the pack inventory).</p>\n          {}</div>",
            esc(&label),
            list_block("", &json!(notes))
        );
    }
    let mut html = format!(
        "<div class=\"seen\"><div class=\"who\">{}</div>{}",
        esc(&label),
        pack_cards(items)
    );
    if !notes.is_empty() {
        html.push_str(&format!(
            "<p class=\"empty-line\">Sheet notes</p>{}",
            list_block("", &json!(notes))
        ));
    }
    html.push_str("</div>");
    html
}

fn brp_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let skills = skill_map(&pc);
    let mut chips = Vec::new();
    let mut seen = Vec::new();
    let add = |name: String, value: f64, chips: &mut Vec<String>, seen: &mut Vec<String>| {
        let key = name.to_lowercase();
        if seen.iter().any(|row| row == &key) {
            return;
        }
        seen.push(key);
        let pct = if value.is_finite() {
            format!(" · {}%", trim_num(value))
        } else {
            String::new()
        };
        chips.push(chip(
            &format!("{name}{pct}"),
            &format!("I use {name} to …"),
            Some(&json!({"type": "check", "ability": name, "difficulty": "regular"})),
            "Percentile check",
            false,
        ));
    };
    for name in [
        "Spot Hidden",
        "Listen",
        "Library Use",
        "Psychology",
        "Persuade",
        "Charm",
        "Intimidate",
        "Fast Talk",
        "Stealth",
        "Fighting",
        "Fighting (Brawl)",
        "Firearms (Handgun)",
        "Firearms (Rifle/Shotgun)",
        "Dodge",
        "First Aid",
        "Medicine",
        "Occult",
        "History",
        "Navigate",
        "Track",
    ] {
        if let Some((found, value)) = find_skill(&skills, name) {
            add(found, value, &mut chips, &mut seen);
        }
    }
    if chips.len() < 4 {
        let mut rows: Vec<(String, f64)> = skills
            .iter()
            .filter(|(_, value)| value.is_finite() && *value > 0.0)
            .map(|(name, value)| (name.clone(), *value))
            .collect();
        rows.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        for (name, value) in rows {
            if chips.len() >= 8 {
                break;
            }
            add(name, value, &mut chips, &mut seen);
        }
    }
    if let Some(luck) = pc.get("luck").or_else(|| pc.get("Luck")) {
        chips.push(chip(
            &format!("Luck · {}%", display(luck)),
            "I push my Luck to …",
            Some(&json!({"type": "check", "ability": "Luck", "difficulty": "regular"})),
            "Luck roll",
            false,
        ));
    }
    let san_hint = match (pc.get("sanity"), pc.get("max_sanity")) {
        (Some(san), Some(max)) => format!("{}/{}", display(san), display(max)),
        (Some(san), None) => display(san),
        _ => "Sanity".into(),
    };
    chips.push(chip(
        "Face the unnatural",
        "I steady myself against the unnatural and take the Sanity cost if it comes.",
        None,
        &format!("Sanity {san_hint}"),
        false,
    ));
    let block = format!(
        "<div class=\"seen\"><div class=\"who\">Checks</div>{}</div>",
        plays_block(&chips.concat())
    );
    append_plays(parts, &block, "before")
}

fn quorum_you(pc: &Value) -> String {
    let role = text(pc.get("role")).unwrap_or_else(|| "—".into());
    let attn = pc
        .get("attention")
        .map(display)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "—".into());
    let refresh = pc
        .get("refresh_attention")
        .map(display)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| attn.clone());
    let mut html = format!(
        "<div class=\"hero-name\">{}</div><div class=\"stats\">{}{}</div>",
        esc(&text(pc.get("name")).unwrap_or_else(|| "You".into())),
        stat("Role", &role, ""),
        stat("Attention", &format!("{attn} / {refresh}"), ""),
    );
    let stance: Vec<String> = pc
        .get("stance")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(display)
        .map(|row| row.trim().to_string())
        .filter(|row| !row.is_empty())
        .collect();
    if !stance.is_empty() {
        html.push_str(&section("Stance", &list_block("", &json!(stance))));
    }
    html
}

fn quorum_pack(items: &Value, state: &Value) -> String {
    let q = state.get("quorum").cloned().unwrap_or(json!({}));
    let desk = q.get("desk").cloned().unwrap_or(json!({}));
    let ledger = q
        .get("ledger")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let label = text(desk.get("ledger_label")).unwrap_or_else(|| "Ledger".into());
    let head = if ledger.is_empty() {
        label.clone()
    } else {
        format!("{label} · {}", count_phrase(ledger.len(), "fact", "facts"))
    };
    let mut html = if ledger.is_empty() {
        section(&label, "<p class=\"empty-line\">No citable facts yet.</p>")
    } else {
        let rows: Vec<String> = ledger
            .iter()
            .map(|fact| {
                format!(
                    "{}: {}{}",
                    display(fact.get("id").unwrap_or(&json!(""))),
                    display(fact.get("text").unwrap_or(&json!(""))),
                    text(fact.get("source"))
                        .map(|source| format!(" ({source})"))
                        .unwrap_or_default()
                )
            })
            .collect();
        section(&head, &list_block("", &json!(rows)))
    };
    if items.as_array().is_some_and(|list| !list.is_empty()) {
        html.push_str(&section("Hooks / gear", &pack_cards(items)));
    } else if ledger.is_empty() {
        html.push_str("<p class=\"empty-line\">Retrieve from the cache to grow the Ledger.</p>");
    }
    html
}

fn quorum_hands(state: &Value) -> String {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let sys = state.get("system").cloned().unwrap_or(json!({}));
    let q = state.get("quorum").cloned().unwrap_or(json!({}));
    let label = text(sys.pointer("/labels/hands")).unwrap_or_else(|| "Attention".into());
    let attn = num(pc.get("attention"));
    let refresh = nonzero(num(pc.get("refresh_attention").or(Some(&json!(attn)))), 3.0);
    let mut body = track(&label, &json!(attn), &json!(refresh), "mind");
    body.push_str(&list_block(
        "",
        &json!([
            format!("Pulse {}", dash(q.get("pulse"))),
            format!("Ticks left {}", dash(q.get("ticks"))),
            format!(
                "Drift {} / {}",
                dash(q.get("drift")),
                dash(q.get("max_drift"))
            ),
            format!(
                "Digest {}",
                text(q.get("digest")).unwrap_or_else(|| "—".into())
            ),
            format!("Cache left {}", dash(q.get("cache_remaining"))),
        ]),
    ));
    section(&label, &body)
}

fn quorum_play(state: &Value, parts: &Value) -> Value {
    let q = state.get("quorum").cloned().unwrap_or(json!({}));
    let desk = q.get("desk").cloned().unwrap_or(json!({}));
    let frame = q
        .get("frame")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let seals = q
        .get("seals")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let seal_lines = if seals.is_empty() {
        vec!["No Seals yet".to_string()]
    } else {
        seals
            .iter()
            .map(|(who, dig)| format!("{who} → {}", display(dig)))
            .collect()
    };
    let frame_label = text(desk.get("frame_label")).unwrap_or_else(|| "Frame".into());
    let frame_head = if frame.is_empty() {
        frame_label.clone()
    } else {
        format!(
            "{frame_label} · {}",
            count_phrase(frame.len(), "warrant", "warrants")
        )
    };
    let mut block = section(
        &frame_head,
        &if frame.is_empty() {
            "<p class=\"empty-line\">Frame blank — propose a warrant.</p>".into()
        } else {
            list_block(
                "",
                &json!(frame.iter().map(warrant_line).collect::<Vec<_>>()),
            )
        },
    );
    block.push_str(&section("Seals", &list_block("", &json!(seal_lines))));
    if let Some(challenges) = q
        .get("challenges")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    {
        let rows: Vec<String> = challenges
            .iter()
            .map(|row| {
                format!(
                    "{} (by {}, due pulse {})",
                    display(row.get("warrant").unwrap_or(&json!(""))),
                    display(row.get("by").unwrap_or(&json!(""))),
                    display(row.get("due_pulse").unwrap_or(&json!("")))
                )
            })
            .collect();
        block.push_str(&section("Open challenges", &list_block("", &json!(rows))));
    }
    if q.get("locked") == Some(&Value::Bool(true)) {
        block.push_str(&section(
            "Status",
            "<p class=\"empty-line\">Frame locked.</p>",
        ));
    } else if q.get("failed") == Some(&Value::Bool(true)) {
        block.push_str(&section(
            "Status",
            &format!(
                "<p class=\"empty-line\">{}</p>",
                esc(&text(q.get("fail_reason")).unwrap_or_else(|| "Failed.".into()))
            ),
        ));
    }
    let ended = q.get("locked") == Some(&Value::Bool(true))
        || q.get("failed") == Some(&Value::Bool(true))
        || state.get("status").and_then(Value::as_str) == Some("won")
        || state.get("status").and_then(Value::as_str) == Some("lost");
    if !ended {
        let cache_left = num(q.get("cache_remaining"));
        let can_retrieve = !cache_left.is_finite() || cache_left > 0.0;
        let first = frame.first().and_then(|row| text(row.get("id")));
        let mut chips = vec![chip(
            "Propose",
            "I propose a warrant on the Frame with cites from the Ledger",
            None,
            "",
            false,
        )];
        chips.push(if let Some(id) = &first {
            chip(
                "Challenge",
                &format!("I challenge warrant {id}"),
                Some(&json!({"type": "challenge", "warrant": id})),
                id,
                false,
            )
        } else {
            chip(
                "Challenge",
                "I challenge a warrant on the Frame",
                None,
                "",
                false,
            )
        });
        chips.push(chip(
            "Cite",
            "I cite Ledger facts onto a warrant",
            None,
            "",
            false,
        ));
        let retrieve = json!({"type": "retrieve"});
        chips.push(chip(
            "Retrieve",
            "I retrieve from the cache into the Ledger",
            if can_retrieve { Some(&retrieve) } else { None },
            if can_retrieve {
                "d6 vs opacity"
            } else {
                "Cache empty"
            },
            !can_retrieve,
        ));
        let seal = json!({"type": "seal"});
        chips.push(chip(
            "Seal",
            "I Seal the current Frame digest",
            if frame.is_empty() { None } else { Some(&seal) },
            if frame.is_empty() {
                "Frame empty"
            } else {
                "Lock digest"
            },
            frame.is_empty(),
        ));
        chips.push(chip(
            "Pass",
            "I pass this Pulse",
            Some(&json!({"type": "pass"})),
            "",
            false,
        ));
        block.push_str(&format!(
            "<div class=\"seen\"><div class=\"who\">Protocol moves</div>{}</div>",
            plays_block(&chips.concat())
        ));
    }
    append_plays(parts, &block, "before")
}

fn storyteller_you(pc: &Value) -> String {
    let mut body = String::new();
    if let Some(wp) = willpower(pc) {
        if wp.is_finite() {
            body.push_str(&track(
                "Willpower",
                &json!(wp),
                &json!(nonzero(
                    num(pc
                        .pointer("/pools/max_willpower")
                        .or_else(|| pc.get("max_fp"))
                        .or(Some(&json!(wp.max(10.0))))),
                    10.0
                )),
                "mind",
            ));
        }
    }
    if let Some(blood) = blood_fuel(pc) {
        if blood.is_finite() {
            body.push_str(&track(
                "Blood / fuel",
                &json!(blood),
                &json!(nonzero(
                    num(pc
                        .pointer("/pools/max_blood")
                        .or(Some(&json!(blood.max(10.0))))),
                    10.0
                )),
                "",
            ));
        }
    }
    let hum = pc
        .pointer("/pools/humanity")
        .or_else(|| pc.get("humanity"))
        .map(|value| num(Some(value)));
    if let Some(hum) = hum.filter(|value| value.is_finite()) {
        body.push_str(&track("Humanity", &json!(hum), &json!(10), "mind"));
    }
    let abilities = skill_pairs_desc(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&json!({})),
    );
    if !abilities.is_empty() {
        body.push_str(&section("Abilities", &ratings(&json!(abilities))));
    }
    body
}

fn storyteller_play(state: &Value, parts: &Value) -> Value {
    let pc = state.get("pc").cloned().unwrap_or(json!({}));
    let system = state.get("system").cloned().unwrap_or(json!({}));
    let attrs = attr_names(
        &pc,
        &system,
        &[
            "Strength",
            "Dexterity",
            "Stamina",
            "Charisma",
            "Manipulation",
            "Appearance",
            "Perception",
            "Intelligence",
            "Wits",
        ],
    );
    let abilities: Vec<(String, Value)> = skill_pairs_desc(
        pc.get("skills")
            .or_else(|| pc.get("abilities"))
            .unwrap_or(&json!({})),
    )
    .into_iter()
    .filter(|(_, value)| num(Some(value)) > 0.0)
    .collect();
    let mut chips = Vec::new();
    for (ability, dots) in abilities.iter().take(10) {
        let attr = ability_attr(ability)
            .or_else(|| attrs.first().cloned())
            .unwrap_or_else(|| "Attribute".into());
        let pool = num(pc.pointer(&format!("/attributes/{attr}"))) + num(Some(dots));
        chips.push(chip(
            &format!("{attr}+{ability}"),
            &format!("I roll {attr}+{ability} to …"),
            None,
            &format!(
                "{} dice",
                if pool == 0.0 {
                    display(dots)
                } else {
                    trim_num(pool)
                }
            ),
            false,
        ));
    }
    if abilities.is_empty() {
        for attr in &attrs {
            chips.push(chip(
                attr,
                &format!("I roll {attr}+Ability to …"),
                None,
                &pc.pointer(&format!("/attributes/{attr}"))
                    .map(display)
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| "Pool".into()),
                false,
            ));
        }
    }
    if let Some(wp) = willpower(&pc).filter(|value| *value > 0.0) {
        chips.push(chip(
            "Spend Willpower",
            "I spend Willpower for an automatic success …",
            None,
            &format!("{} left", trim_num(wp)),
            false,
        ));
    }
    if chips.is_empty() {
        parts.clone()
    } else {
        append_plays(parts, &plays_block(&chips.concat()), "")
    }
}

fn ability_attr(ability: &str) -> Option<String> {
    let compact = ability.replace(' ', "");
    let table = [
        ("Athletics", "Strength"),
        ("Brawl", "Strength"),
        ("Intimidation", "Strength"),
        ("Drive", "Dexterity"),
        ("Firearms", "Dexterity"),
        ("Larceny", "Dexterity"),
        ("Stealth", "Dexterity"),
        ("Survival", "Stamina"),
        ("AnimalKen", "Charisma"),
        ("Empathy", "Charisma"),
        ("Expression", "Charisma"),
        ("Persuasion", "Manipulation"),
        ("Subterfuge", "Manipulation"),
        ("Streetwise", "Wits"),
        ("Awareness", "Perception"),
        ("Investigation", "Perception"),
        ("Academics", "Intelligence"),
        ("Computer", "Intelligence"),
        ("Crafts", "Intelligence"),
        ("Medicine", "Intelligence"),
        ("Occult", "Intelligence"),
        ("Politics", "Intelligence"),
        ("Science", "Intelligence"),
        ("Technology", "Intelligence"),
    ];
    table
        .iter()
        .find(|(name, _)| *name == ability || *name == compact)
        .map(|(_, attr)| (*attr).to_string())
}

fn willpower(pc: &Value) -> Option<f64> {
    pc.pointer("/pools/willpower")
        .or_else(|| pc.get("fp"))
        .or_else(|| pc.get("willpower"))
        .map(|value| num(Some(value)))
}

fn blood_fuel(pc: &Value) -> Option<f64> {
    pc.pointer("/pools/blood")
        .or_else(|| pc.pointer("/pools/fuel"))
        .or_else(|| pc.get("luck"))
        .or_else(|| pc.get("blood"))
        .map(|value| num(Some(value)))
}

fn skill_map(pc: &Value) -> Vec<(String, f64)> {
    pairs(pc.get("skills").unwrap_or(&json!({})))
        .into_iter()
        .map(|(name, value)| (name, num(Some(&value))))
        .collect()
}

fn find_skill(skills: &[(String, f64)], name: &str) -> Option<(String, f64)> {
    if let Some((found, value)) = skills
        .iter()
        .find(|(key, value)| key == name && value.is_finite())
    {
        return Some((found.clone(), *value));
    }
    let lower = name.to_lowercase();
    if let Some((found, value)) = skills
        .iter()
        .find(|(key, value)| key.eq_ignore_ascii_case(name) && value.is_finite())
    {
        return Some((found.clone(), *value));
    }
    if lower == "fighting" || lower == "firearms" {
        let mut best: Option<(String, f64)> = None;
        for (key, value) in skills {
            let kl = key.to_lowercase();
            if !(kl == lower
                || kl.starts_with(&format!("{lower} "))
                || kl.starts_with(&format!("{lower}("))
                || kl.starts_with(&format!("{lower} (")))
            {
                continue;
            }
            if !value.is_finite() {
                continue;
            }
            if best.as_ref().is_none_or(|(_, current)| *value > *current) {
                best = Some((key.clone(), *value));
            }
        }
        return best;
    }
    None
}

fn weapon_rows(pc: &Value) -> Vec<String> {
    pc.get("weapons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|weapon| {
            if weapon.is_null() {
                return None;
            }
            if let Some(text) = weapon.as_str() {
                return Some(text.to_string());
            }
            let name = text(weapon.get("name"))?;
            let mut bits = vec![name];
            if let Some(skill) = text(weapon.get("skill")) {
                bits.push(skill);
            }
            if let Some(damage) = text(weapon.get("damage")) {
                bits.push(damage);
            }
            if let Some(range) = text(weapon.get("range")) {
                bits.push(format!("rng {range}"));
            }
            if present(weapon.get("ammo")) {
                bits.push(format!("ammo {}", display(weapon.get("ammo").unwrap())));
            }
            Some(bits.join(" · "))
        })
        .collect()
}

fn gear_notes(pc: &Value) -> Vec<String> {
    match pc.get("gear") {
        Some(Value::String(text)) if !text.trim().is_empty() => vec![text.trim().to_string()],
        Some(Value::Array(rows)) => rows
            .iter()
            .filter_map(|gear| {
                if gear.is_null() {
                    return None;
                }
                if let Some(text) = gear.as_str() {
                    return Some(text.to_string());
                }
                if let Some(name) = text(gear.get("name")) {
                    let note = text(gear.get("note"))
                        .or_else(|| text(gear.get("notes")))
                        .or_else(|| text(gear.get("detail")))
                        .unwrap_or_default();
                    return Some(if note.is_empty() {
                        name
                    } else {
                        format!("{name} — {note}")
                    });
                }
                Some(display(gear))
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn ability_map(pc: &Value, system: &Value) -> Map<String, Value> {
    let mods = pc
        .get("abilities")
        .or_else(|| pc.get("modifiers"))
        .or_else(|| pc.get("attributes"))
        .or_else(|| pc.get("stats"))
        .cloned()
        .unwrap_or(json!({}));
    let names = if system
        .get("attributes")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        system
            .get("attributes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>()
    } else {
        pairs(&mods).into_iter().map(|(name, _)| name).collect()
    };
    let mut out = Map::new();
    for name in names {
        out.insert(name.clone(), json!(num(mods.get(&name))));
    }
    out
}

fn primary_enemy(state: &Value) -> Option<Value> {
    let list = state.get("enemies").and_then(Value::as_array)?;
    list.iter()
        .find(|enemy| {
            text(enemy.get("id")).is_some()
                && enemy
                    .get("hp")
                    .map(|hp| num(Some(hp)) > 0.0)
                    .unwrap_or(true)
        })
        .cloned()
        .or_else(|| list.first().cloned())
}

fn attr_names(pc: &Value, system: &Value, defaults: &[&str]) -> Vec<String> {
    if let Some(rows) = system
        .get("attributes")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    {
        return rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    let keys: Vec<String> = pairs(
        pc.get("attributes")
            .or_else(|| pc.get("stats"))
            .unwrap_or(&json!({})),
    )
    .into_iter()
    .map(|(name, _)| name)
    .collect();
    if keys.is_empty() {
        defaults.iter().map(|name| (*name).to_string()).collect()
    } else {
        keys
    }
}

fn skill_attr(system: &Value, skill: &str, attrs: &[String]) -> String {
    text(system.pointer(&format!("/skill_attributes/{skill}")))
        .or_else(|| attrs.first().cloned())
        .unwrap_or_else(|| "Attribute".into())
}

fn skill_pairs_desc(map: &Value) -> Vec<(String, Value)> {
    let mut rows = pairs(map);
    rows.sort_by(|a, b| {
        num(Some(&b.1))
            .partial_cmp(&num(Some(&a.1)))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    rows
}

fn sorted_pairs(map: &Value) -> Vec<(String, Value)> {
    let mut rows = pairs(map);
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn pairs(map: &Value) -> Vec<(String, Value)> {
    map.as_object()
        .map(|map| {
            map.iter()
                .filter(|(key, _)| !key.is_empty())
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect()
        })
        .unwrap_or_default()
}

fn aspect_list(pc: &Value) -> Vec<String> {
    pc.get("aspects")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|aspect| {
            if let Some(map) = aspect.as_object() {
                map.iter()
                    .map(|(key, value)| format!("{key}: {}", display(value)))
                    .collect::<Vec<_>>()
                    .join(" · ")
                    .trim()
                    .to_string()
            } else {
                display(aspect).trim().to_string()
            }
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn stunt_list(pc: &Value) -> Vec<String> {
    pc.get("stunts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| display(row).trim().to_string())
        .filter(|row| !row.is_empty())
        .collect()
}

fn top_skill(pc: &Value) -> (String, f64) {
    let mut best: Option<(String, f64)> = None;
    for (name, value) in pairs(pc.get("skills").unwrap_or(&json!({}))) {
        let n = num(Some(&value));
        if best.as_ref().is_none_or(|(_, current)| n > *current) {
            best = Some((name, n));
        }
    }
    best.unwrap_or_else(|| ("Athletics".into(), 0.0))
}

fn short_aspect(text: &str, max: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        format!(
            "{}…",
            trimmed
                .chars()
                .take(max.saturating_sub(1))
                .collect::<String>()
        )
    }
}

fn power_list(pc: &Value) -> Vec<String> {
    match pc.get("powers") {
        Some(Value::Array(rows)) => rows
            .iter()
            .map(display)
            .filter(|row| !row.is_empty())
            .collect(),
        Some(value) if !value.is_null() => {
            let text = display(value);
            if text.is_empty() {
                Vec::new()
            } else {
                vec![text]
            }
        }
        _ => Vec::new(),
    }
}

fn stuff_note(stuff: Option<&Value>) -> String {
    let Some(stuff) = stuff.filter(|value| !value.is_null() && **value != json!("")) else {
        return String::new();
    };
    let n = num(Some(stuff));
    if !n.is_finite() {
        return display(stuff);
    }
    if n > 0.0 {
        format!("Good stuff {}", trim_num(n))
    } else if n < 0.0 {
        format!("Bad stuff {}", trim_num(n.abs()))
    } else {
        "Stuff 0".into()
    }
}

fn warrant_line(warrant: &Value) -> String {
    let cites = warrant
        .get("cites")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(display)
                .filter(|row| !row.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| {
            if warrant.get("gap") == Some(&Value::Bool(true)) {
                "GAP".into()
            } else {
                "—".into()
            }
        });
    format!(
        "{} [{cites}]",
        text(warrant.get("text"))
            .or_else(|| text(warrant.get("id")))
            .unwrap_or_default()
    )
}

fn count_phrase(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn fmt_bonus(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "—".into();
    };
    let n = num(Some(value));
    if n.is_finite() {
        signed(n)
    } else {
        let text = display(value);
        if text.is_empty() {
            "—".into()
        } else {
            text
        }
    }
}

fn fmt_target(value: &Value) -> String {
    let n = num(Some(value));
    if n.is_finite() {
        trim_num(n)
    } else {
        let text = display(value);
        if text.is_empty() {
            "—".into()
        } else {
            text
        }
    }
}

fn fmt_pct(value: &Value) -> String {
    let n = num(Some(value));
    if n.is_finite() {
        format!("{}%", trim_num(n))
    } else {
        let text = display(value);
        if text.is_empty() {
            "—".into()
        } else {
            text
        }
    }
}

fn first_text(pc: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| text(pc.get(*key)))
        .unwrap_or_default()
}

fn present(value: Option<&Value>) -> bool {
    value.is_some_and(|value| !value.is_null() && value != &json!(""))
}

fn dash(value: Option<&Value>) -> String {
    value
        .map(display)
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "—".into())
}

fn num(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => text.parse().unwrap_or(0.0),
        Some(Value::Bool(true)) => 1.0,
        Some(Value::Bool(false)) | Some(Value::Null) | None => 0.0,
        _ => f64::NAN,
    }
}

fn nonzero(value: f64, fallback: f64) -> f64 {
    if value.is_finite() && value != 0.0 {
        value
    } else {
        fallback
    }
}

fn trim_num(value: f64) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        value.to_string()
    }
}

fn display(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    match value {
        Some(Value::String(text)) if !text.trim().is_empty() => Some(text.trim().to_string()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

#[allow(dead_code)]
fn _keep_panels() {
    let _ = panels::esc;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gumshoe_hands_render_a_section() {
        let html = hands("gumshoe", &json!({"pc": {"investigative": {"Notice": 2}}}));
        let body = html["html"].as_str().unwrap();
        assert!(body.contains("class=\"seen\""));
        assert!(body.contains("Notice"));
    }

    #[test]
    fn dicebound_pack_stays_with_the_default_sheet() {
        assert!(pack("dicebound", &json!([]), &json!({}))["html"].is_null());
    }
}
