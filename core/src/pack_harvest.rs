//! Deterministic adventure harvest from PDF text the extractor already kept.
//!
//! Places, encounters, kit rows, and aims come from headings and tables the
//! source already wrote. A missing title is not invented from an id.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

const STUB_START: &str = "start";
const WEAK_TITLES: &[&str] = &[
    "introduction",
    "contents",
    "table of contents",
    "overview",
    "preface",
    "chapter 1",
    "chapter i",
    "adventure",
    "credits",
    "copyright",
];
const BODY_STOPWORDS: &[&str] = &[
    "introduction",
    "overview",
    "adventure background",
    "adventure hooks",
    "adventure pacing",
    "pacing the adventure",
    "developments",
    "development",
    "treasure",
    "treasure awards",
    "xp award",
    "adjusting the adventure",
    "adjusting the encounter",
    "roleplaying",
    "credits",
    "renown",
    "downtime",
    "dm rewards",
    "actions",
    "reactions",
    "statistics",
    "appendix",
    "permanent magic item distribution",
    "the d&d adventurers",
    "league",
    "death",
    "creating characters",
    "general features",
    "tactics",
    "deception",
    "stealth",
    "assault",
    "spreading fire",
    "hostage negotiation",
    "running the assault",
    "the burning banner",
    "features",
    "prerequisites",
    "adventure summary",
    "sidebar",
    "using this adventure",
    "conclusion",
    "rewards",
    "experience",
    "combat awards",
    "noncombat awards",
    "non-combat awards",
    "magic item rewards",
    "character rewards",
    "downtime awards",
    "item name",
    "gp value",
];
const SCENE_PREFIX_BLOCK: &[&str] = &[
    "roleplaying ",
    "adjusting ",
    "using ",
    "running ",
    "creating ",
    "optional ",
    "important ",
    "note ",
    "tips ",
    "sidebar ",
];

pub fn slug(value: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    trimmed.chars().take(40).collect()
}

pub fn kit_from_pdf_text(text: &str) -> Value {
    let mut enemies = Map::new();
    let mut npcs = Map::new();
    for entry in parse_stat_blocks(text) {
        let id = entry["id"].as_str().unwrap_or("enemy").to_string();
        let enemy = json!({
            "id": id,
            "name": entry["name"],
            "hp": entry["hp"],
            "max_hp": entry["max_hp"],
            "ac": entry["ac"],
            "to_hit": entry["to_hit"],
            "damage": entry["damage"],
            "tier": entry["tier"],
            "notes": entry["notes"],
            "attack_table": entry["attack_table"],
        });
        if entry.get("npc").and_then(Value::as_bool) == Some(true) {
            let display = entry["name"]
                .as_str()
                .unwrap_or("")
                .split(',')
                .next()
                .unwrap_or("")
                .trim();
            npcs.insert(
                id.clone(),
                json!({
                    "id": id,
                    "name": if display.is_empty() { entry["name"].clone() } else { json!(display) },
                    "notes": entry["notes"],
                    "personality": "",
                    "motivations": "",
                }),
            );
        }
        enemies.insert(id, enemy);
    }
    let items = parse_magic_items(text);
    json!({
        "kinds": [],
        "tables": {
            "enemies": enemies,
            "npcs": npcs,
            "items": items,
        },
        "enemies": enemies,
        "npcs": npcs,
        "items": items,
    })
}

pub fn harvest_adventure_body(text: &str, enemies: &Value, title_hint: &str) -> Value {
    let enemies = enemies.as_object().cloned().unwrap_or_default();
    let body = body_text_before_appendix(text);
    let lines = clean_pdf_lines(&body);
    let mut rough: Vec<(usize, &str, String, String)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some((key, title)) = parse_part(line) {
            if is_part_title(&title) {
                rough.push((i, "part", key, title));
            }
            continue;
        }
        if let Some((key, title)) = parse_area(line) {
            if is_area_title(&title) {
                rough.push((i, "area", key, title.trim_end_matches('.').to_string()));
            }
            continue;
        }
        if let Some((key, title)) = parse_encounter(line) {
            rough.push((i, "encounter", key, title));
        }
    }
    let mut part_keys_with_areas = BTreeSet::new();
    let mut pending_part: Option<String> = None;
    for (_, kind, key, _) in &rough {
        if *kind == "part" {
            pending_part = Some(key.clone());
        } else if *kind == "area" {
            if let Some(part) = &pending_part {
                part_keys_with_areas.insert(part.clone());
            }
        }
    }
    let mut marks: Vec<(usize, &str, String, String)> = Vec::new();
    pending_part = None;
    let mut rough_i = 0;
    for (i, line) in lines.iter().enumerate() {
        while rough_i < rough.len() && rough[rough_i].0 < i {
            rough_i += 1;
        }
        if rough_i < rough.len() && rough[rough_i].0 == i {
            if rough[rough_i].1 == "part" {
                pending_part = Some(rough[rough_i].2.clone());
            }
            marks.push(rough[rough_i].clone());
            rough_i += 1;
            continue;
        }
        if let Some(part) = &pending_part {
            if !part_keys_with_areas.contains(part) && is_scene_title(line) {
                marks.push((i, "scene", line.clone(), line.clone()));
            }
        }
    }
    let block_at = |idx: usize| -> String {
        let start = marks[idx].0 + 1;
        let end = marks.get(idx + 1).map(|row| row.0).unwrap_or(lines.len());
        lines[start..end].join("\n").trim().to_string()
    };

    let mut parts: Vec<Value> = Vec::new();
    let mut areas_by_part: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut scenes_by_part: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut encounters: Vec<Value> = Vec::new();
    let mut current_part_id: Option<String> = None;
    let mut current_place_id: Option<String> = None;
    let mut part_chunks: Vec<Value> = Vec::new();
    let mut current_part_key: Option<String> = None;

    for idx in 0..marks.len() {
        let (line_i, kind, key, title) = marks[idx].clone();
        let blob = block_at(idx);
        match kind {
            "part" => {
                let pid = {
                    let candidate = slug(&format!("part-{key}-{title}"));
                    if candidate.is_empty() {
                        format!("part-{key}")
                    } else {
                        candidate
                    }
                };
                current_part_id = Some(pid.clone());
                current_part_key = Some(key.clone());
                current_place_id = Some(pid.clone());
                parts.push(json!({
                    "id": pid,
                    "name": title.chars().take(80).collect::<String>(),
                    "text": first_readaloud(&blob).unwrap_or_else(|| format!("Part {key}: {title}")),
                    "exits": [],
                    "features": harvest_location_features(&blob),
                    "draws": "",
                    "kind": "part",
                    "part_id": pid,
                }));
                areas_by_part.entry(pid.clone()).or_default();
                scenes_by_part.entry(pid.clone()).or_default();
                let mut j = idx + 1;
                while j < marks.len() && marks[j].1 != "part" {
                    j += 1;
                }
                let chunk_end = marks.get(j).map(|row| row.0).unwrap_or(lines.len());
                let chunk: String = lines[line_i..chunk_end]
                    .join("\n")
                    .chars()
                    .take(12000)
                    .collect();
                part_chunks.push(json!({"id": pid, "name": title, "text": chunk}));
            }
            "area" => {
                let Some(part_id) = current_part_id.clone() else {
                    continue;
                };
                let aid = {
                    let candidate = slug(&format!("area-{key}-{title}"));
                    if candidate.is_empty() {
                        format!("area-{key}")
                    } else {
                        candidate
                    }
                };
                let foes = match_enemies_in_text(&blob, &enemies);
                let combatish = contains_any(
                    &blob.to_lowercase(),
                    &[
                        "combat", "fight", "attack", "ambush", "guard", "guards", "bandit",
                        "bandits", "orc", "orcs", "kobold", "kobolds", "assault",
                    ],
                );
                let mut enc_id = String::new();
                if !foes.is_empty() && combatish {
                    enc_id = slug(&format!("enc-{aid}"));
                    if enc_id.is_empty() {
                        enc_id = format!("enc-{aid}");
                    }
                    encounters.push(json!({
                        "id": enc_id,
                        "name": title.chars().take(80).collect::<String>(),
                        "location": aid,
                        "trigger": format!("Entering {title}"),
                        "enemies": foes.into_iter().take(4).collect::<Vec<_>>(),
                        "note": format!("Area {key}."),
                    }));
                }
                areas_by_part
                    .entry(part_id.clone())
                    .or_default()
                    .push(json!({
                        "id": aid,
                        "name": title.chars().take(80).collect::<String>(),
                        "text": first_readaloud(&blob).unwrap_or_else(|| title.clone()),
                        "exits": [],
                        "features": harvest_location_features(&blob),
                        "draws": enc_id,
                        "kind": "area",
                        "part_id": part_id,
                        "area_key": key,
                    }));
                current_place_id = Some(aid);
            }
            "scene" => {
                let Some(part_id) = current_part_id.clone() else {
                    continue;
                };
                if let Some(part) = parts.last() {
                    if slug(&title) == slug(part["name"].as_str().unwrap_or("")) {
                        continue;
                    }
                }
                if current_part_key
                    .as_ref()
                    .is_some_and(|key| part_keys_with_areas.contains(key))
                {
                    continue;
                }
                if title.split_whitespace().count() == 1
                    && enemies.values().any(|enemy| {
                        enemy["name"]
                            .as_str()
                            .unwrap_or("")
                            .split(',')
                            .next()
                            .unwrap_or("")
                            .eq_ignore_ascii_case(&title)
                    })
                {
                    continue;
                }
                if scenes_by_part
                    .get(&part_id)
                    .map(|rows| rows.len())
                    .unwrap_or(0)
                    >= 5
                {
                    continue;
                }
                let sid = {
                    let candidate = slug(&format!("scene-{title}"));
                    if candidate.is_empty() {
                        "scene".into()
                    } else {
                        candidate
                    }
                };
                if scenes_by_part
                    .get(&part_id)
                    .is_some_and(|rows| rows.iter().any(|row| row["id"] == sid))
                {
                    continue;
                }
                let foes = match_enemies_in_text(&blob, &enemies);
                let mut enc_id = String::new();
                if !foes.is_empty()
                    && contains_any(
                        &title.to_lowercase(),
                        &[
                            "combat",
                            "fight",
                            "attack",
                            "riot",
                            "assault",
                            "ambush",
                            "looter",
                            "looters",
                            "prison break",
                        ],
                    )
                {
                    enc_id = slug(&format!("enc-{sid}"));
                    encounters.push(json!({
                        "id": enc_id,
                        "name": title.chars().take(80).collect::<String>(),
                        "location": sid,
                        "trigger": format!("Scene: {title}"),
                        "enemies": foes.into_iter().take(4).collect::<Vec<_>>(),
                        "note": "Scene encounter.",
                    }));
                }
                scenes_by_part
                    .entry(part_id.clone())
                    .or_default()
                    .push(json!({
                        "id": sid,
                        "name": title.chars().take(80).collect::<String>(),
                        "text": first_readaloud(&blob).unwrap_or_else(|| title.clone()),
                        "exits": [],
                        "features": harvest_location_features(&blob),
                        "draws": enc_id,
                        "kind": "scene",
                        "part_id": part_id,
                    }));
                current_place_id = Some(sid);
            }
            "encounter" => {
                let place = current_place_id
                    .clone()
                    .or_else(|| current_part_id.clone())
                    .unwrap_or_else(|| STUB_START.to_string());
                let mut foes = match_enemies_in_text(&format!("{blob} {title}"), &enemies);
                if foes.is_empty() {
                    foes = match_enemies_in_text(&title, &enemies);
                }
                let eid = {
                    let candidate = slug(&format!("encounter-{key}-{title}"));
                    if candidate.is_empty() {
                        format!("encounter-{key}")
                    } else {
                        candidate
                    }
                };
                encounters.push(json!({
                    "id": eid,
                    "name": title.chars().take(80).collect::<String>(),
                    "location": place,
                    "trigger": format!("Encounter {key}: {title}"),
                    "enemies": foes.into_iter().take(4).collect::<Vec<_>>(),
                    "note": format!("Encounter {key}."),
                }));
                for group in parts
                    .iter_mut()
                    .chain(areas_by_part.values_mut().flatten())
                    .chain(scenes_by_part.values_mut().flatten())
                {
                    if group["id"] == place && group["draws"].as_str().unwrap_or("").is_empty() {
                        group["draws"] = json!(eid);
                    }
                }
            }
            _ => {}
        }
    }

    let mut locations = Vec::new();
    for (i, part) in parts.iter().enumerate() {
        let mut part = part.clone();
        let mut exits = Vec::new();
        if i > 0 {
            exits.push(parts[i - 1]["id"].clone());
        }
        if i + 1 < parts.len() {
            exits.push(parts[i + 1]["id"].clone());
        }
        let pid = part["id"].as_str().unwrap_or("").to_string();
        let mut children = scenes_by_part.get(&pid).cloned().unwrap_or_default();
        children.extend(areas_by_part.get(&pid).cloned().unwrap_or_default());
        for child in &children {
            exits.push(child["id"].clone());
        }
        part["exits"] = json!(unique_values(exits));
        locations.push(part);
        for (ci, child) in children.iter().enumerate() {
            let mut child = child.clone();
            let mut child_exits = vec![json!(pid)];
            if ci > 0 {
                child_exits.push(children[ci - 1]["id"].clone());
            }
            if ci + 1 < children.len() {
                child_exits.push(children[ci + 1]["id"].clone());
            }
            child["exits"] = json!(unique_values(child_exits));
            locations.push(child);
        }
    }

    let (loot_items, objectives, facts) = harvest_treasure_and_objectives(text);
    let mut start = parts
        .first()
        .and_then(|part| part["id"].as_str())
        .unwrap_or("")
        .to_string();
    if let Some(part) = parts.first() {
        if let Some(scenes) = scenes_by_part.get(part["id"].as_str().unwrap_or("")) {
            if let Some(first) = scenes.first() {
                start = first["id"].as_str().unwrap_or(&start).to_string();
            }
        }
    }
    let mut enc_by_id = Map::new();
    for enc in encounters {
        enc_by_id.insert(enc["id"].as_str().unwrap_or("").to_string(), enc);
    }
    let result = json!({
        "locations": locations,
        "encounters": enc_by_id.values().cloned().collect::<Vec<_>>(),
        "objectives": objectives,
        "facts": facts,
        "items": loot_items,
        "starting_location": start,
        "part_chunks": part_chunks,
    });
    if result["locations"]
        .as_array()
        .map(|rows| rows.len())
        .unwrap_or(0)
        < 4
    {
        let areas_only = harvest_areas_only(text, &enemies, title_hint);
        if areas_only["locations"]
            .as_array()
            .map(|rows| rows.len())
            .unwrap_or(0)
            > result["locations"]
                .as_array()
                .map(|rows| rows.len())
                .unwrap_or(0)
        {
            return areas_only;
        }
    }
    result
}

/// The parts of a PDF's text that `document` does not hold, in reading order.
/// Lines that stand together are one part, across the blank lines between them.
pub fn unplaced(text: &str, document: &Value) -> Vec<String> {
    let held = format!(" {} ", spoken(document));
    let there = |line: &str| {
        let said = words_of(line);
        said.is_empty() || held.contains(&format!(" {said} "))
    };
    let mut parts: Vec<Vec<String>> = vec![Vec::new()];
    for line in clean_pdf_lines(text) {
        if line.is_empty() {
            continue;
        }
        let name = parse_part(&line)
            .or_else(|| parse_area(&line))
            .or_else(|| parse_encounter(&line))
            .map(|(_, name)| name);
        if there(&line) || name.is_some_and(|name| there(&name)) {
            parts.push(Vec::new());
        } else if let Some(part) = parts.last_mut() {
            part.push(line);
        }
    }
    parts
        .into_iter()
        .map(|part| part.join(" "))
        .filter(|part| part.split_whitespace().count() > 1)
        .collect()
}

/// Every text in `value`, as [`words_of`] reads it, with a bar between texts so
/// that a match cannot run from one into the next.
fn spoken(value: &Value) -> String {
    match value {
        Value::String(text) => words_of(text),
        Value::Array(rows) => rows.iter().map(spoken).collect::<Vec<_>>().join(" | "),
        Value::Object(rows) => rows.values().map(spoken).collect::<Vec<_>>().join(" | "),
        _ => String::new(),
    }
}

fn words_of(text: &str) -> String {
    text.to_lowercase()
        .split(|ch: char| !ch.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Why nothing was read from a PDF, given what the extractor reported.
pub fn pdf_fault(extracted: &Value) -> String {
    let said = extracted["diagnostics"][0]["message"].as_str();
    match said.filter(|_| extracted["ok"] != true) {
        Some(message) => format!("The PDF could not be read: {message}"),
        None => "No extractable text (scanned PDF?).".into(),
    }
}

/// Mark on each PDF row what the scan could not place in `document`. `texts`
/// holds the row's place in the queue and the text read from it.
pub fn note_unplaced(queue: &mut Value, texts: &[(usize, String)], limit: usize, document: &Value) {
    let creatures = queue["kit"]["enemies"]
        .as_object()
        .or_else(|| queue["kit"]["tables"]["enemies"].as_object())
        .is_some_and(|rows| !rows.is_empty());
    for (at, text) in texts {
        // Stat blocks that were read become the kit's creatures instead.
        let end = find_ascii_ci(text, "monster/npc statistics", 0).filter(|_| creatures);
        let parts = unplaced(&text[..end.unwrap_or(text.len())], document);
        let row = &mut queue["rows"][*at];
        let mut issues = row["issues"].as_array().cloned().unwrap_or_default();
        if text.chars().count() >= limit {
            issues.push(json!(format!(
                "Only the first {limit} characters were read. Split the PDF to import the rest."
            )));
        }
        issues.extend(unplaced_words(&parts).map(Value::String));
        row["issues"] = json!(issues);
        row["payload"]["unplaced"] = json!(parts);
    }
}

fn unplaced_words(parts: &[String]) -> Option<String> {
    let named: Vec<String> = parts
        .iter()
        .take(3)
        .map(|part| {
            let start: Vec<&str> = part.split_whitespace().take(6).collect();
            format!("\u{201c}{}\u{2026}\u{201d}", start.join(" "))
        })
        .collect();
    let count = match parts.len() {
        0 => return None,
        1 => "1 part of the text is".to_string(),
        many => format!("{many} parts of the text are"),
    };
    let more = if parts.len() > 3 { ", and more" } else { "" };
    Some(format!(
        "{count} not in the scenario: {}{more}. Copy what you need from the PDF.",
        named.join(", ")
    ))
}

/// What the author should know about a pack that was imported as `document`.
pub fn import_warnings(queue: &Value, document: &Value) -> Vec<String> {
    let mut warnings = Vec::new();
    for row in queue["rows"].as_array().into_iter().flatten() {
        if row["action"] != "pdf" || row["selected"] != true {
            continue;
        }
        let parts: Vec<String> = row["payload"]["unplaced"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter(|part| !unplaced(part, document).is_empty())
            .map(str::to_string)
            .collect();
        if let Some(words) = unplaced_words(&parts) {
            let file = row["source"].as_str().unwrap_or("The PDF");
            warnings.push(format!("{file}: {words}"));
        }
    }
    let stock: Vec<&str> = document["locations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|place| {
            matches!(
                (place["id"].as_str(), place["name"].as_str()),
                (Some("start"), Some("Starting Place")) | (Some("hub"), Some("Crossroads"))
            )
        })
        .filter_map(|place| place["name"].as_str())
        .collect();
    if !stock.is_empty() {
        warnings.push(format!(
            "The pack names too few places, so the scenario starts with stock ones: {}. Rename or replace them.",
            stock.join(" and ")
        ));
    }
    let mut alone = Vec::new();
    crate::scenario_check::unreachable(document, &mut alone);
    warnings.extend(alone.iter().map(|line| line.replacen("warning: n", "N", 1)));
    warnings
}

pub fn body_harvest_to_ops(harvest: &Value) -> Vec<Value> {
    let locations = harvest["locations"].as_array().cloned().unwrap_or_default();
    if locations.is_empty() {
        return Vec::new();
    }
    let start = harvest["starting_location"]
        .as_str()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| locations[0]["id"].as_str().unwrap_or(STUB_START));
    let mut ops = vec![
        json!({"op": "remove", "collection": "locations", "id": "start"}),
        json!({"op": "remove", "collection": "locations", "id": "hub"}),
        json!({"op": "set", "path": "starting_location", "value": start}),
    ];
    for loc in locations {
        let id = loc["id"].as_str().unwrap_or("").to_string();
        ops.push(json!({
            "op": "upsert",
            "collection": "locations",
            "id": id,
            "value": loc,
        }));
    }
    for enc in harvest["encounters"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        ops.push(json!({
            "op": "upsert",
            "collection": "encounters",
            "id": enc["id"],
            "value": enc,
        }));
    }
    for obj in harvest["objectives"]
        .as_array()
        .cloned()
        .unwrap_or_default()
    {
        ops.push(json!({
            "op": "upsert",
            "collection": "objectives",
            "id": obj["id"],
            "value": obj,
        }));
    }
    for fact in harvest["facts"].as_array().cloned().unwrap_or_default() {
        ops.push(json!({
            "op": "upsert",
            "collection": "facts",
            "id": fact["id"],
            "value": fact,
        }));
    }
    ops
}

pub fn setup_from_pdf_text(text: &str, title: &str) -> String {
    let mut lines = Vec::new();
    for line in text.lines() {
        let s = line.trim();
        if s.is_empty() {
            if lines.last().is_some_and(|prev: &String| !prev.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        let low = s.to_lowercase();
        if low.starts_with("not for resale")
            || low.starts_with("permission granted")
            || s.starts_with('©')
            || low.starts_with("dungeons & dragons")
        {
            continue;
        }
        lines.push(s.to_string());
    }
    let mut body = lines.join("\n").trim().to_string();
    if !title.is_empty() && body.to_lowercase().starts_with(&title.to_lowercase()) {
        body = body[title.len()..]
            .trim_start_matches([' ', '\n', ':', '-'])
            .to_string();
    }
    let paras: Vec<&str> = body
        .split("\n\n")
        .map(str::trim)
        .filter(|para| !para.is_empty())
        .collect();
    let mut pick = "";
    for para in &paras {
        if para.len() < 40 {
            continue;
        }
        let low = para.to_lowercase();
        if low.starts_with("credits")
            || low.starts_with("adventure code")
            || low.starts_with("debut:")
            || low.starts_with("release:")
        {
            continue;
        }
        pick = para;
        break;
    }
    if pick.is_empty() {
        pick = paras.first().copied().unwrap_or("");
    }
    let fallback = format!(
        "Imported adventure: {}",
        if title.is_empty() { "Untitled" } else { title }
    );
    let chosen = if pick.is_empty() {
        fallback.as_str()
    } else {
        pick
    };
    chosen.chars().take(900).collect()
}

pub fn guess_title(text: &str) -> String {
    for line in text.lines() {
        let line = line.trim();
        if line.len() > 3 && line.len() < 80 && !line.starts_with("http") {
            if WEAK_TITLES.contains(&line.to_lowercase().as_str()) || looks_like_sentence(line) {
                continue;
            }
            if line.chars().all(|ch| ch.is_ascii_digit()) {
                continue;
            }
            return line.to_string();
        }
    }
    String::new()
}

pub fn title_from_stem(stem: &str) -> String {
    let raw = stem.replace(['_', '-'], " ").trim().to_string();
    if raw.is_empty() {
        return String::new();
    }
    raw.split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn looks_like_sentence(line: &str) -> bool {
    let low = line.to_lowercase();
    low.starts_with("this ")
        || low.starts_with("the following")
        || low.starts_with("welcome to")
        || low.starts_with("note:")
        || low.starts_with("please ")
        || low.starts_with("all ")
        || line.ends_with('.')
        || low.contains(" using ")
        || low.contains(" module ")
}

pub fn handout_markers(text: &str) -> Vec<Value> {
    let mut markers = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        let label = line.trim();
        let low = label.to_lowercase();
        let is_handout = low.starts_with("player handout ");
        let is_map = low.starts_with("map ") && label.contains(':');
        if !is_handout && !is_map {
            continue;
        }
        let id = slug(label);
        if id.is_empty() || !seen.insert(id.clone()) {
            continue;
        }
        markers.push(json!({
            "id": id,
            "name": label.chars().take(80).collect::<String>(),
            "kind": if is_map { "maps" } else { "facts" },
        }));
    }
    markers
}

fn harvest_areas_only(text: &str, enemies: &Map<String, Value>, title_hint: &str) -> Value {
    let body = body_text_before_appendix(text);
    let lines = clean_pdf_lines(&body);
    let mut marks = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some((key, title)) = parse_area(line) {
            if is_area_title(&title) && title.len() >= 4 {
                marks.push((i, key, title.trim_end_matches('.').to_string()));
            }
        }
    }
    if marks.len() < 4 {
        return json!({
            "locations": [],
            "encounters": [],
            "objectives": [],
            "facts": [],
            "items": {},
            "starting_location": "",
            "part_chunks": [],
        });
    }
    let mut hub_name = if title_hint.is_empty() {
        guess_title(text)
    } else {
        title_hint.to_string()
    };
    if looks_like_sentence(&hub_name)
        || WEAK_TITLES.contains(&hub_name.to_lowercase().as_str())
        || hub_name.len() < 4
    {
        hub_name = "Adventure Site".into();
    }
    let hub_id = {
        let candidate = slug(&hub_name);
        if candidate.is_empty() {
            "adventure-site".into()
        } else {
            candidate
        }
    };
    let mut locations = vec![json!({
        "id": hub_id,
        "name": hub_name,
        "text": hub_name,
        "exits": [],
        "features": [],
        "kind": "part",
    })];
    let mut encounters = Vec::new();
    let mut area_ids = Vec::new();
    for (idx, (line_i, key, title)) in marks.iter().enumerate() {
        let start = line_i + 1;
        let end = marks.get(idx + 1).map(|row| row.0).unwrap_or(lines.len());
        let blob = lines[start..end].join("\n");
        let aid = {
            let candidate = slug(&format!("area-{key}-{title}"));
            if candidate.is_empty() {
                format!("area-{key}")
            } else {
                candidate
            }
        };
        let foes = match_enemies_in_text(&blob, enemies);
        let combatish = contains_any(
            &blob.to_lowercase(),
            &[
                "combat", "fight", "attack", "ambush", "guard", "guards", "undead", "zombie",
                "skeleton", "wolf", "wolves",
            ],
        );
        let mut draws = String::new();
        if !foes.is_empty() && combatish {
            draws = slug(&format!("enc-{aid}"));
            encounters.push(json!({
                "id": draws,
                "name": title,
                "location": aid,
                "trigger": format!("Entering {title}"),
                "enemies": foes.into_iter().take(4).collect::<Vec<_>>(),
                "note": format!("Area {key}."),
            }));
        }
        area_ids.push(aid.clone());
        locations.push(json!({
            "id": aid,
            "name": title,
            "text": first_readaloud(&blob).unwrap_or_else(|| title.clone()),
            "exits": [hub_id.clone()],
            "features": harvest_location_features(&blob),
            "draws": draws,
            "kind": "area",
        }));
    }
    locations[0]["exits"] = json!(area_ids);
    let (items, objectives, facts) = harvest_treasure_and_objectives(text);
    json!({
        "locations": locations,
        "encounters": encounters,
        "objectives": objectives,
        "facts": facts,
        "items": items,
        "starting_location": hub_id,
        "part_chunks": [],
    })
}

fn parse_stat_blocks(text: &str) -> Vec<Value> {
    let appendix = appendix_slice(text);
    let lines = clean_pdf_lines(&appendix);
    let size_indexes: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_size_line(line))
        .map(|(i, _)| i)
        .collect();
    let mut names = Vec::new();
    let mut name_starts = Vec::new();
    for size_i in &size_indexes {
        let (name, name_i) = name_above_size(&lines, *size_i);
        names.push(name);
        name_starts.push(name_i);
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for (bi, size_i) in size_indexes.iter().enumerate() {
        let name = names[bi].clone();
        if name.is_empty() || name.len() > 80 {
            continue;
        }
        let low = name.to_lowercase();
        if matches!(
            low.as_str(),
            "monster/npc statistics" | "statistics" | "appendix 1" | "actions"
        ) {
            continue;
        }
        let mut block_end = if bi + 1 < name_starts.len() {
            name_starts[bi + 1]
        } else {
            lines.len()
        };
        while block_end > *size_i && lines[block_end - 1].trim().is_empty() {
            block_end -= 1;
        }
        let block = lines[*size_i..block_end].join("\n");
        let ac = find_prefixed_number(&block, "armor class");
        let hp = find_prefixed_number(&block, "hit points");
        if ac.is_none() && hp.is_none() {
            continue;
        }
        let mut id = slug(&name);
        if id.is_empty() {
            id = "enemy".into();
        }
        if seen.contains(&id) {
            let mut n = 2;
            while seen.contains(&format!("{id}-{n}")) {
                n += 1;
            }
            id = format!("{id}-{n}");
        }
        seen.insert(id.clone());
        let attacks = attacks(&block);
        let (to_hit, damage) = attacks
            .first()
            .map_or((0, "1d4"), |first| (first.to_hit, first.damage.as_str()));
        let attack_table: Vec<Value> = attacks
            .iter()
            .take(8)
            .map(|attack| {
                json!({"band": "", "name": attack.name, "damage": attack.damage, "line": attack.line})
            })
            .collect();
        let cr = challenge_rating(&block);
        let mut tier = "minion";
        if let Some(value) = cr {
            if value >= 3.0 {
                tier = "boss";
            } else if value >= 1.0 {
                tier = "elite";
            } else if value >= 0.5 {
                tier = "standard";
            }
        }
        let mut notes = Vec::new();
        if let Some(size) = lines.get(*size_i) {
            notes.push(size.clone());
        }
        if let Some(value) = cr {
            notes.push(format!("CR {value}"));
        }
        let mut entry = json!({
            "id": id,
            "name": name.chars().take(80).collect::<String>(),
            "hp": hp.unwrap_or(1),
            "max_hp": hp.unwrap_or(1),
            "ac": ac.unwrap_or(10),
            "to_hit": to_hit,
            "damage": damage,
            "tier": tier,
            "notes": notes.join("; ").chars().take(500).collect::<String>(),
            "attack_table": attack_table,
        });
        if name.contains(',') && !low.starts_with("the ") && !low.starts_with("a ") {
            entry["npc"] = json!(true);
        }
        out.push(entry);
    }
    out
}

fn parse_magic_items(text: &str) -> Map<String, Value> {
    let lines = clean_pdf_lines(text);
    let mut items = Map::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        let name = lines[i].trim();
        let rarity = lines[i + 1].trim();
        if rarity.to_lowercase().starts_with("magic ")
            && name.len() > 2
            && name.len() <= 60
            && name
                .chars()
                .next()
                .is_some_and(|ch| ch.is_ascii_alphabetic() || ch == '+')
        {
            let low = name.to_lowercase();
            if !matches!(
                low.as_str(),
                "item name" | "treasure awards" | "permanent magic item distribution"
            ) && !low.contains("gp value")
            {
                let id = slug(&name.replace('+', "plus "));
                if !id.is_empty() && !items.contains_key(&id) {
                    let effect = lines
                        .get(i + 2)
                        .map(|line| line.trim().to_string())
                        .unwrap_or_else(|| rarity.to_string());
                    items.insert(
                        id.clone(),
                        json!({
                            "id": id,
                            "name": name.chars().take(80).collect::<String>(),
                            "kind": "magic",
                            "effect": effect.chars().take(500).collect::<String>(),
                            "notes": rarity.chars().take(200).collect::<String>(),
                            "text": effect.chars().take(500).collect::<String>(),
                        }),
                    );
                }
            }
        }
        i += 1;
    }
    items
}

fn harvest_location_features(block: &str) -> Vec<Value> {
    let mut features = Vec::new();
    let mut seen = BTreeSet::new();
    let mut search_from = 0;
    while let Some(at) = find_ascii_ci(block, "dc ", search_from) {
        let rest = match block.get(at + 3..) {
            Some(rest) => rest,
            None => break,
        };
        let dc: String = rest.chars().take_while(|ch| ch.is_ascii_digit()).collect();
        if dc.is_empty() {
            search_from = at + 3;
            continue;
        }
        let after_dc = rest[dc.len()..].trim_start();
        let ability: String = after_dc
            .chars()
            .take_while(|ch| ch.is_ascii_alphabetic())
            .collect();
        if ability.is_empty() {
            search_from = at + 3;
            continue;
        }
        let mut skill = String::new();
        let after_ability = after_dc[ability.len()..].trim_start();
        if after_ability.starts_with('(') {
            if let Some(end) = after_ability.find(')') {
                skill = after_ability[1..end].trim().to_string();
            }
        }
        let label = if skill.is_empty() {
            format!("DC {dc} {ability}")
        } else {
            format!("DC {dc} {ability} ({skill})")
        };
        let fid = slug(&format!(
            "dc-{dc}-{}",
            if skill.is_empty() { &ability } else { &skill }
        ));
        if seen.insert(fid.clone()) {
            let start = floor_char_boundary(block, at.saturating_sub(80));
            let end = ceil_char_boundary(block, (at + 120).min(block.len()));
            features.push(json!({
                "id": fid,
                "name": label.chars().take(80).collect::<String>(),
                "text": block[start..end].split_whitespace().collect::<Vec<_>>().join(" ").chars().take(400).collect::<String>(),
            }));
        }
        if features.len() >= 8 {
            break;
        }
        search_from = at + 3;
    }
    for line in block.lines() {
        let name = line.trim();
        let low = name.to_lowercase();
        if [
            "poisonous ",
            "trapped ",
            "hidden ",
            "secret ",
            "collapsed ",
            "burning ",
            "cursed ",
            "locked ",
        ]
        .iter()
        .any(|prefix| low.starts_with(prefix))
            && name.len() < 48
        {
            let fid = slug(name);
            if seen.insert(fid.clone()) {
                features.push(json!({
                    "id": fid,
                    "name": name.chars().take(80).collect::<String>(),
                    "text": name,
                }));
            }
        }
        if features.len() >= 12 {
            break;
        }
    }
    features
}

fn harvest_treasure_and_objectives(text: &str) -> (Map<String, Value>, Vec<Value>, Vec<Value>) {
    let mut items = Map::new();
    let mut objectives = Vec::new();
    let mut facts = Vec::new();
    if let Some(at) = find_ascii_ci(text, "treasure awards", 0) {
        let rest = text.get(at + "treasure awards".len()..).unwrap_or("");
        for line in rest.lines() {
            let s = line.trim();
            if s.is_empty() || s.to_lowercase().starts_with("item name") {
                continue;
            }
            if s.to_lowercase().starts_with("faction assignment")
                || s.to_lowercase().starts_with("appendix")
            {
                break;
            }
            let mut parts = s.rsplitn(2, char::is_whitespace);
            let gp = parts.next().unwrap_or("");
            let name = parts.next().unwrap_or("").trim();
            if gp.chars().all(|ch| ch.is_ascii_digit()) && !gp.is_empty() && name.len() >= 3 {
                let id = slug(name);
                if !id.is_empty() && !items.contains_key(&id) {
                    items.insert(
                        id.clone(),
                        json!({
                            "id": id,
                            "name": name.chars().take(80).collect::<String>(),
                            "kind": "loot",
                            "notes": format!("{gp} gp"),
                            "effect": format!("Worth about {gp} gp."),
                            "text": format!("Treasure award: {name} ({gp} gp)."),
                        }),
                    );
                }
            }
        }
    }
    for line in text.lines() {
        let s = line.trim();
        let low = s.to_lowercase();
        if let Some(rest) = low.strip_prefix("faction assignment (") {
            if let Some((faction_low, detail_low)) = rest.split_once("):") {
                let faction = s
                    .get(s.find('(').unwrap_or(0) + 1..s.find(')').unwrap_or(s.len()))
                    .unwrap_or(faction_low)
                    .trim();
                let detail = s
                    .split_once(':')
                    .map(|(_, d)| d.trim())
                    .unwrap_or(detail_low);
                let oid = slug(&format!("faction-{faction}"));
                objectives.push(json!({
                    "id": oid,
                    "name": format!("{faction} assignment"),
                    "text": detail.chars().take(500).collect::<String>(),
                }));
                facts.push(json!({
                    "id": format!("{oid}-note"),
                    "kind": "gm_secret",
                    "text": format!("Faction Assignment ({faction}): {}", detail.chars().take(400).collect::<String>()),
                }));
            }
        }
    }
    (items, objectives, facts)
}

fn match_enemies_in_text(blob: &str, enemies: &Map<String, Value>) -> Vec<Value> {
    let low = blob.to_lowercase();
    let mut ranked: Vec<_> = enemies.iter().collect();
    ranked.sort_by(|a, b| {
        let an = a.1["name"].as_str().unwrap_or(a.0).len();
        let bn = b.1["name"].as_str().unwrap_or(b.0).len();
        bn.cmp(&an)
    });
    let mut found = Vec::new();
    let mut used = BTreeSet::new();
    for (eid, enemy) in ranked {
        let name = enemy["name"].as_str().unwrap_or(eid);
        let primary = name.split(',').next().unwrap_or(name).trim();
        let hit = [name, primary]
            .iter()
            .any(|needle| needle.len() >= 3 && word_mentioned(&low, &needle.to_lowercase()));
        if !hit || !used.insert(eid.clone()) {
            continue;
        }
        found.push(json!({
            "id": format!("{eid}-foe"),
            "template_id": eid,
            "name": if primary.is_empty() { name } else { primary },
            "hp": enemy.get("hp").cloned().unwrap_or(json!(10)),
            "ac": enemy.get("ac").cloned().unwrap_or(json!(10)),
            "to_hit": enemy.get("to_hit").cloned().unwrap_or(json!(0)),
            "damage": enemy.get("damage").cloned().unwrap_or(json!("1d4")),
        }));
        if found.len() >= 6 {
            break;
        }
    }
    found
}

fn word_mentioned(hay: &str, needle: &str) -> bool {
    hay.split(|ch: char| !ch.is_ascii_alphanumeric())
        .any(|word| word == needle || word == format!("{needle}s"))
}

fn clean_pdf_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.replace(['\u{2212}', '\u{2013}'], "-").lines() {
        let line = raw.trim();
        if line.is_empty() {
            if lines.last().is_some_and(|prev: &String| !prev.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        let low = line.to_lowercase();
        if low.starts_with("not for resale")
            || low.starts_with("permission granted to print")
            || low.starts_with("dungeons & dragons")
            || line.starts_with('©')
            || (line.len() <= 3 && line.chars().all(|ch| ch.is_ascii_digit()))
        {
            continue;
        }
        lines.push(line.to_string());
    }
    lines
}

fn appendix_slice(text: &str) -> String {
    if let Some(at) = find_ascii_ci(text, "monster/npc statistics", 0) {
        return text
            .get(at + "monster/npc statistics".len()..)
            .unwrap_or("")
            .to_string();
    }
    text.to_string()
}

fn body_text_before_appendix(text: &str) -> String {
    if let Some(at) = find_ascii_ci(text, "appendix", 0) {
        return text.get(..at).unwrap_or(text).to_string();
    }
    if let Some(at) = find_ascii_ci(text, "player handout", 0) {
        return text.get(..at).unwrap_or(text).to_string();
    }
    text.to_string()
}

fn parse_part(line: &str) -> Option<(String, String)> {
    let rest = strip_prefix_ignore_ascii_case(line, "part ")
        .or_else(|| strip_prefix_ignore_ascii_case(line, "episode "))?;
    let (num, title) = rest.split_once(':')?;
    let key = num.trim();
    if key.is_empty() || !key.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some((key.to_string(), title.trim().to_string()))
}

fn parse_area(line: &str) -> Option<(String, String)> {
    let (key, title) = line.split_once('.')?;
    let key = key.trim();
    if key.is_empty()
        || !key
            .chars()
            .all(|ch| ch.is_ascii_digit() || ch.is_ascii_lowercase())
        || !key.chars().next().is_some_and(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let title = title.trim();
    if title.len() < 2
        || title.len() > 60
        || !title
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
    {
        return None;
    }
    Some((key.to_string(), title.to_string()))
}

fn parse_encounter(line: &str) -> Option<(String, String)> {
    let original = strip_prefix_ignore_ascii_case(line, "encounter ")?;
    let (num, title) = original.split_once('.')?;
    let key = num.trim();
    if key.is_empty() || !key.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    Some((key.to_string(), title.trim().to_string()))
}

fn is_part_title(title: &str) -> bool {
    let title = title.trim();
    !title.is_empty()
        && title.len() <= 48
        && !title.contains(". ")
        && title.matches('.').count() <= 1
        && title.split_whitespace().count() <= 8
}

fn is_area_title(name: &str) -> bool {
    let name = name.trim().trim_end_matches('.');
    if name.is_empty() || name.len() > 60 || name.split_whitespace().count() > 7 {
        return false;
    }
    let low = format!(" {} ", name.to_lowercase());
    ![" is ", " are ", " can ", " the rowboat ", " empty "]
        .iter()
        .any(|tok| low.contains(tok))
}

fn is_scene_title(line: &str) -> bool {
    let s = line.trim();
    if s.len() < 3 || s.len() > 48 {
        return false;
    }
    let words: Vec<&str> = s.split_whitespace().collect();
    if words.is_empty() || words.len() > 6 {
        return false;
    }
    if !words.iter().all(|word| {
        word.chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_uppercase())
    }) {
        return false;
    }
    let low = s.to_lowercase();
    if BODY_STOPWORDS.contains(&low.as_str()) {
        return false;
    }
    if low.starts_with("part ")
        || low.starts_with("appendix")
        || low.starts_with("chapter ")
        || low.starts_with("table ")
        || low.starts_with("encounter ")
    {
        return false;
    }
    if SCENE_PREFIX_BLOCK
        .iter()
        .any(|prefix| low.starts_with(prefix))
    {
        return false;
    }
    !low.contains("gp value") && !low.starts_with("item name")
}

fn is_size_line(line: &str) -> bool {
    let low = line.to_lowercase();
    [
        "tiny ",
        "small ",
        "medium ",
        "large ",
        "huge ",
        "gargantuan ",
    ]
    .iter()
    .any(|prefix| low.starts_with(prefix))
        && line.contains(',')
}

fn name_above_size(lines: &[String], size_i: usize) -> (String, usize) {
    let mut i = size_i as isize - 1;
    while i >= 0 && lines[i as usize].trim().is_empty() {
        i -= 1;
    }
    if i < 0 {
        return (String::new(), size_i);
    }
    let second = lines[i as usize].trim();
    if is_size_line(second) || second.to_lowercase().starts_with("armor class") {
        return (String::new(), size_i);
    }
    (
        second.trim_end_matches(',').chars().take(80).collect(),
        i as usize,
    )
}

fn first_readaloud(block: &str) -> Option<String> {
    for para in block.split("\n\n") {
        let para = para.trim();
        if para.len() < 40 {
            continue;
        }
        let first = para.lines().next().unwrap_or("");
        if parse_part(first).is_some() || parse_area(first).is_some() {
            continue;
        }
        return Some(
            para.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(700)
                .collect(),
        );
    }
    None
}

fn find_prefixed_number(block: &str, prefix: &str) -> Option<i64> {
    for line in block.lines() {
        let low = line.to_lowercase();
        if let Some(rest) = low.strip_prefix(prefix) {
            let digits: String = rest
                .chars()
                .skip_while(|ch| !ch.is_ascii_digit())
                .take_while(|ch| ch.is_ascii_digit())
                .collect();
            if let Ok(value) = digits.parse() {
                return Some(value);
            }
        }
    }
    None
}

struct Attack {
    name: String,
    to_hit: i64,
    damage: String,
    line: String,
}

/// Every attack a stat block lists. A line that was broken in the PDF is joined again.
fn attacks(block: &str) -> Vec<Attack> {
    let mut found: Vec<String> = Vec::new();
    for line in block.lines() {
        if line.to_lowercase().contains("to hit") {
            found.push(line.trim().to_string());
        } else if let Some(attack) = found.last_mut() {
            if !line.trim().is_empty() {
                attack.push(' ');
                attack.push_str(line.trim());
            }
        }
    }
    let read = |line: String| {
        let hit = find_ascii_ci(&line, "hit:", 0).map_or("", |at| &line[at..]);
        Attack {
            name: line.split('.').next().unwrap_or("Attack").trim().into(),
            to_hit: line
                .split_whitespace()
                .find(|word| word.starts_with('+') || word.starts_with('-'))
                .and_then(|word| word.trim_end_matches(',').parse().ok())
                .unwrap_or(0),
            damage: if hit.is_empty() {
                "1d4".into()
            } else {
                parse_damage(hit)
            },
            line: line.chars().take(240).collect(),
        }
    };
    found.into_iter().map(read).collect()
}

fn parse_damage(hit: &str) -> String {
    let mut chars = hit.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch.is_ascii_digit() {
            let mut expr = ch.to_string();
            while let Some(next) = chars.peek() {
                if next.is_ascii_digit()
                    || *next == 'd'
                    || *next == '+'
                    || *next == '-'
                    || *next == ' '
                {
                    expr.push(chars.next().unwrap());
                } else {
                    break;
                }
            }
            if expr.contains('d') {
                return expr.replace(' ', "");
            }
        }
    }
    hit.chars().take(40).collect()
}

fn challenge_rating(block: &str) -> Option<f64> {
    for line in block.lines() {
        let low = line.to_lowercase();
        if let Some(rest) = low.strip_prefix("challenge ") {
            let token = rest.split_whitespace().next().unwrap_or("");
            if let Some((num, den)) = token.split_once('/') {
                let num: f64 = num.parse().ok()?;
                let den: f64 = den.parse().ok()?;
                if den != 0.0 {
                    return Some(num / den);
                }
            }
            return token.parse().ok();
        }
    }
    None
}

fn contains_any(hay: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| hay.contains(needle))
}

fn find_ascii_ci(hay: &str, needle: &str, from: usize) -> Option<usize> {
    let from = ceil_char_boundary(hay, from.min(hay.len()));
    hay.get(from..)?
        .to_ascii_lowercase()
        .find(&needle.to_ascii_lowercase())
        .map(|rel| from + rel)
}

fn strip_prefix_ignore_ascii_case<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        line.get(prefix.len()..)
    } else {
        None
    }
}

fn floor_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn ceil_char_boundary(text: &str, mut index: usize) -> usize {
    if index >= text.len() {
        return text.len();
    }
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

fn unique_values(values: Vec<Value>) -> Vec<Value> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for value in values {
        let key = value.as_str().unwrap_or("").to_string();
        if seen.insert(key) {
            out.push(value);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn harvest_keeps_utf8_around_a_dc_check() {
        let block = "The café door needs a DC 15 Strength (Athletics) check — quietly.";
        let features = harvest_location_features(block);
        assert!(!features.is_empty(), "{features:?}");
        assert!(features[0]["text"].as_str().unwrap().contains("DC 15"));
    }

    #[test]
    fn appendix_split_uses_the_original_bytes() {
        let text = "İstanbul road.\nAppendix\nMonster/NPC Statistics\nGoblin";
        let body = body_text_before_appendix(text);
        assert!(body.contains("İstanbul"), "{body}");
        assert!(!body.to_ascii_lowercase().contains("appendix"), "{body}");
        let appendix = appendix_slice(text);
        assert!(appendix.contains("Goblin"), "{appendix}");
    }
}
