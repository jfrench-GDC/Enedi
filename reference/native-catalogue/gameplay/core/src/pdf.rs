//! Extract text and printed structures from a PDF.
//!
//! This reader reports what the file already contains. It does not invent a
//! scenario, fill a kit row, or author a missing place. A kit draft keeps the
//! printed name, hit points, armour, attacks, and magic items; a missing
//! number stays missing. Harvest keeps the printed parts, areas, encounters,
//! and objectives, and it does not invent a start place. YAML and JSON import
//! stay in [`crate::content`].

use crate::compiler::Diagnostic;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

const MAX_CHARS: usize = 120_000;
const SIZE_WORDS: &[&str] = &["Tiny", "Small", "Medium", "Large", "Huge", "Gargantuan"];

/// Read one PDF path. A missing, unreadable, encrypted, truncated, or non-PDF
/// file is refused and no extract is returned.
pub fn extract_pdf(path: &str) -> String {
    extract_pdf_report(path).to_string()
}

/// Parse structures already present in extracted PDF text.
pub fn parse_pdf_text(text: &str) -> String {
    parse_report(text).to_string()
}

/// Shape printed stat blocks and magic items into a kit draft.
/// Missing hit points, armour, or damage stay missing.
pub fn kit_from_pdf_text(text: &str) -> String {
    kit_report(text).to_string()
}

/// Keep the printed parts, areas, encounters, and objectives.
/// A start place is not invented.
pub fn harvest_pdf_text(text: &str) -> String {
    harvest_report(text).to_string()
}

fn extract_pdf_report(path: &str) -> Value {
    let path_obj = Path::new(path);
    if !path_obj.exists() {
        return refused(
            path,
            "MISSING_FILE",
            format!("{path} is missing. Choose an existing PDF file."),
        );
    }
    let bytes = match fs::read(path_obj) {
        Ok(bytes) => bytes,
        Err(err) => {
            return refused(
                path,
                "UNREADABLE",
                format!("{path} could not be read ({err}). Check the file permissions."),
            );
        }
    };
    if bytes.is_empty() {
        return refused(
            path,
            "TRUNCATED",
            format!("{path} is empty. Provide a complete PDF."),
        );
    }
    if !looks_like_pdf(&bytes) {
        return refused(
            path,
            "NOT_PDF",
            format!("{path} is not a PDF. Provide a file that starts with %PDF."),
        );
    }
    if is_truncated(&bytes) {
        return refused(
            path,
            "TRUNCATED",
            format!("{path} is truncated. Provide a complete PDF that ends with %%EOF."),
        );
    }
    if is_encrypted(&bytes) {
        return refused(
            path,
            "ENCRYPTED",
            format!("{path} is encrypted. Provide an unlocked PDF."),
        );
    }
    let extracted = match std::panic::catch_unwind(|| extract_pages(&bytes)) {
        Ok(Ok(text)) => text,
        Ok(Err(err)) => {
            let message = err.to_string();
            let lower = message.to_ascii_lowercase();
            if lower.contains("encrypt") || lower.contains("password") {
                return refused(
                    path,
                    "ENCRYPTED",
                    format!("{path} is encrypted. Provide an unlocked PDF."),
                );
            }
            return refused(
                path,
                "UNREADABLE",
                format!("{path} could not be parsed as a PDF ({message})."),
            );
        }
        Err(_) => {
            return refused(
                path,
                "UNREADABLE",
                format!("{path} could not be parsed as a PDF."),
            );
        }
    };
    let text = clip_text(&extracted);
    if text.trim().is_empty() {
        return refused(
            path,
            "EMPTY_EXTRACT",
            format!("{path} has no extractable text. Provide a PDF with a text layer."),
        );
    }
    let mut report = parse_report(&text);
    report["path"] = json!(path);
    report
}

fn parse_report(text: &str) -> Value {
    let stat_blocks = parse_stat_blocks(text);
    let magic_items = parse_magic_items(text);
    let body = harvest_body(text);
    let kit = kit_from_printed(&stat_blocks, &magic_items);
    let harvest = harvest_from_printed(&body);
    json!({
        "ok": true,
        "text": text,
        "stat_blocks": stat_blocks,
        "magic_items": magic_items,
        "handouts": parse_handouts(text),
        "body": body,
        "kit": kit,
        "harvest": harvest,
        "diagnostics": [],
    })
}

fn kit_report(text: &str) -> Value {
    let parsed = parse_report(text);
    json!({
        "ok": true,
        "kit": parsed["kit"],
        "diagnostics": [],
    })
}

fn harvest_report(text: &str) -> Value {
    let parsed = parse_report(text);
    json!({
        "ok": true,
        "harvest": parsed["harvest"],
        "diagnostics": [],
    })
}

fn refused(path: &str, code: &'static str, message: String) -> Value {
    json!({
        "ok": false,
        "path": path,
        "diagnostics": [Diagnostic {
            path: path.to_string(),
            code,
            message,
        }],
    })
}

fn looks_like_pdf(bytes: &[u8]) -> bool {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(0);
    bytes.get(start..start + 4) == Some(b"%PDF")
}

fn is_truncated(bytes: &[u8]) -> bool {
    let tail = if bytes.len() > 2048 {
        &bytes[bytes.len() - 2048..]
    } else {
        bytes
    };
    !contains_ascii(tail, b"%%EOF")
}

fn is_encrypted(bytes: &[u8]) -> bool {
    contains_ascii(bytes, b"/Encrypt")
}

fn contains_ascii(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

fn extract_pages(bytes: &[u8]) -> Result<String, pdf_extract::OutputError> {
    let pages = pdf_extract::extract_text_from_mem_by_pages(bytes)?;
    Ok(pages
        .into_iter()
        .map(|page| page.trim().to_string())
        .filter(|page| !page.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n"))
}

fn clip_text(text: &str) -> String {
    if text.chars().count() <= MAX_CHARS {
        return text.to_string();
    }
    text.chars().take(MAX_CHARS).collect()
}

fn parse_stat_blocks(text: &str) -> Vec<Value> {
    let appendix = appendix_slice(text);
    let lines = clean_lines(&appendix);
    let size_indexes: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, line)| is_size_line(line))
        .map(|(i, _)| i)
        .collect();
    let mut names = Vec::new();
    let mut name_starts = Vec::new();
    for &size_i in &size_indexes {
        let (name, name_i) = name_above_size(&lines, size_i);
        names.push(name);
        name_starts.push(name_i);
    }
    let mut out = Vec::new();
    for (bi, &size_i) in size_indexes.iter().enumerate() {
        let name = names[bi].trim();
        if name.is_empty() || name.len() > 80 {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "monster/npc statistics" | "statistics" | "appendix 1" | "actions"
        ) {
            continue;
        }
        let block_end = if bi + 1 < name_starts.len() {
            name_starts[bi + 1]
        } else {
            lines.len()
        };
        let block = lines[size_i..block_end].join("\n");
        if find_labeled_number(&block, "armor class").is_none()
            && find_labeled_number(&block, "hit points").is_none()
        {
            continue;
        }
        let mut row = Map::new();
        row.insert("name".into(), json!(name));
        row.insert("size_line".into(), json!(lines[size_i]));
        if let Some(ac) = find_labeled_number(&block, "armor class") {
            row.insert("ac".into(), json!(ac));
        }
        if let Some(hp) = find_labeled_number(&block, "hit points") {
            row.insert("hp".into(), json!(hp));
        }
        if let Some((challenge, xp)) = find_challenge(&block) {
            row.insert("challenge".into(), json!(challenge));
            if !xp.is_empty() {
                row.insert("challenge_note".into(), json!(xp));
            }
        }
        let attacks = parse_attacks(&block);
        if !attacks.is_empty() {
            row.insert("attacks".into(), json!(attacks));
        }
        out.push(Value::Object(row));
    }
    out
}

fn parse_magic_items(text: &str) -> Vec<Value> {
    let lines = clean_lines(text);
    let mut items = Vec::new();
    let mut i = 0;
    while i + 1 < lines.len() {
        let name = lines[i].trim();
        let rarity = lines[i + 1].trim();
        if is_magic_rarity(rarity) && is_item_name(name) {
            let mut effect_lines = Vec::new();
            let mut j = i + 2;
            while j < lines.len() && effect_lines.len() < 6 {
                let line = lines[j].trim();
                if line.is_empty() {
                    if !effect_lines.is_empty() {
                        break;
                    }
                    j += 1;
                    continue;
                }
                if is_magic_rarity(line) || is_size_line(line) || is_handout_label(line) {
                    break;
                }
                if j + 1 < lines.len() && is_magic_rarity(lines[j + 1].trim()) {
                    break;
                }
                effect_lines.push(line.to_string());
                j += 1;
            }
            let effect = collapse_ws(&effect_lines.join(" "));
            items.push(json!({
                "name": name,
                "rarity": rarity,
                "effect": effect,
            }));
            i = j;
            continue;
        }
        i += 1;
    }
    items
}

fn parse_handouts(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let mut seen = Vec::new();
    for raw in text.lines() {
        let label = collapse_ws(raw);
        if !is_handout_label(&label) {
            continue;
        }
        if seen
            .iter()
            .any(|prev: &String| prev.eq_ignore_ascii_case(&label))
        {
            continue;
        }
        seen.push(label.clone());
        let kind = if label.to_ascii_lowercase().starts_with("map") {
            "map"
        } else {
            "handout"
        };
        out.push(json!({
            "name": label,
            "kind": kind,
        }));
    }
    out
}

fn harvest_body(text: &str) -> Value {
    let body = body_before_appendix(text);
    let lines = clean_lines(&body);
    let mut parts = Vec::new();
    let mut areas = Vec::new();
    let mut encounters = Vec::new();
    let mut sections = Vec::new();
    let mut marks: Vec<(usize, &str, String, String)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if let Some((key, title)) = parse_part_heading(line) {
            marks.push((i, "part", key, title));
        } else if let Some((key, title)) = parse_area_heading(line) {
            marks.push((i, "area", key, title));
        } else if let Some((key, title)) = parse_encounter_heading(line) {
            marks.push((i, "encounter", key, title));
        } else if let Some(key) = parse_numbered_section(line) {
            marks.push((i, "section", key, line.clone()));
        }
    }
    let mut current_part = String::new();
    for (idx, (line_i, kind, key, title)) in marks.iter().enumerate() {
        let start = line_i + 1;
        let end = marks.get(idx + 1).map(|m| m.0).unwrap_or(lines.len());
        let blob = lines[start..end]
            .iter()
            .filter(|line| !line.is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n");
        match *kind {
            "part" => {
                current_part = title.clone();
                parts.push(json!({
                    "key": key,
                    "name": title,
                    "text": blob,
                }));
            }
            "area" => {
                let mut row = json!({
                    "key": key,
                    "name": title,
                    "text": blob,
                });
                if !current_part.is_empty() {
                    row["part"] = json!(current_part);
                }
                areas.push(row);
            }
            "encounter" => {
                encounters.push(json!({
                    "key": key,
                    "name": title,
                    "text": blob,
                }));
            }
            "section" => {
                sections.push(json!({
                    "key": key,
                    "name": title,
                    "text": blob,
                }));
            }
            _ => {}
        }
    }
    json!({
        "parts": parts,
        "areas": areas,
        "encounters": encounters,
        "sections": sections,
        "objectives": parse_objectives(&body),
        "treasure": parse_treasure(&body),
    })
}

fn kit_from_printed(stat_blocks: &[Value], magic_items: &[Value]) -> Value {
    let mut enemies = Map::new();
    let mut seen = BTreeSet::new();
    for block in stat_blocks {
        let name = block
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let id = unique_slug(name, &mut seen);
        let mut row = Map::new();
        row.insert("id".into(), json!(id));
        row.insert("name".into(), json!(name));
        if let Some(hp) = block.get("hp") {
            row.insert("hp".into(), hp.clone());
        }
        if let Some(ac) = block.get("ac") {
            row.insert("ac".into(), ac.clone());
        }
        if let Some(challenge) = block.get("challenge") {
            row.insert("challenge".into(), challenge.clone());
        }
        if let Some(note) = block.get("challenge_note") {
            row.insert("challenge_note".into(), note.clone());
        }
        if let Some(size) = block.get("size_line") {
            row.insert("size_line".into(), size.clone());
        }
        let attacks = block
            .get("attacks")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if let Some(first) = attacks.first() {
            if let Some(to_hit) = first.get("to_hit") {
                row.insert("to_hit".into(), to_hit.clone());
            }
            if let Some(damage) = first.get("damage").and_then(Value::as_str) {
                if !damage.is_empty() {
                    row.insert("damage".into(), json!(damage));
                }
            }
        }
        if !attacks.is_empty() {
            row.insert("attacks".into(), json!(attacks.clone()));
            row.insert(
                "attack_table".into(),
                json!(attacks
                    .iter()
                    .map(|attack| {
                        json!({
                            "name": attack.get("name").cloned().unwrap_or(json!("")),
                            "damage": attack.get("damage").cloned().unwrap_or(json!("")),
                            "line": attack.get("line").cloned().unwrap_or(json!("")),
                        })
                    })
                    .collect::<Vec<_>>()),
            );
        }
        enemies.insert(id, Value::Object(row));
    }
    let mut items = Map::new();
    let mut item_seen = BTreeSet::new();
    for item in magic_items {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        if name.is_empty() {
            continue;
        }
        let id = unique_slug(name, &mut item_seen);
        let mut row = Map::new();
        row.insert("id".into(), json!(id));
        row.insert("name".into(), json!(name));
        if let Some(rarity) = item.get("rarity") {
            row.insert("rarity".into(), rarity.clone());
        }
        if let Some(effect) = item.get("effect").and_then(Value::as_str) {
            if !effect.is_empty() {
                row.insert("effect".into(), json!(effect));
            }
        }
        items.insert(id, Value::Object(row));
    }
    json!({
        "kinds": [],
        "tables": {
            "enemies": enemies.clone(),
            "npcs": {},
            "items": items.clone(),
        },
        "enemies": enemies,
        "npcs": {},
        "items": items,
    })
}

fn harvest_from_printed(body: &Value) -> Value {
    let mut locations = Vec::new();
    for part in body
        .get("parts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        locations.push(printed_place(part, "part"));
    }
    for area in body
        .get("areas")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        locations.push(printed_place(area, "area"));
    }
    for section in body
        .get("sections")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        locations.push(printed_place(section, "section"));
    }
    let encounters = body
        .get("encounters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let name = row.get("name").and_then(Value::as_str).unwrap_or("");
            json!({
                "id": slug(name),
                "name": name,
                "text": row.get("text").cloned().unwrap_or(json!("")),
            })
        })
        .collect::<Vec<_>>();
    let objectives = body
        .get("objectives")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let name = row.get("name").and_then(Value::as_str).unwrap_or("");
            json!({
                "id": slug(name),
                "name": name,
                "text": row.get("text").cloned().unwrap_or(json!("")),
            })
        })
        .collect::<Vec<_>>();
    let items = body
        .get("treasure")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            let name = row.get("name").and_then(Value::as_str).unwrap_or("");
            json!({
                "id": slug(name),
                "name": name,
                "text": row.get("text").cloned().unwrap_or(json!("")),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "locations": locations,
        "encounters": encounters,
        "objectives": objectives,
        "items": items,
        "facts": [],
    })
}

fn printed_place(row: &Value, kind: &str) -> Value {
    let name = row.get("name").and_then(Value::as_str).unwrap_or("");
    let mut place = json!({
        "id": slug(name),
        "name": name,
        "text": row.get("text").cloned().unwrap_or(json!("")),
        "kind": kind,
        "exits": [],
        "features": [],
    });
    if let Some(part) = row.get("part") {
        place["part"] = part.clone();
    }
    place
}

fn unique_slug(name: &str, seen: &mut BTreeSet<String>) -> String {
    let base = {
        let slug = slug(name);
        if slug.is_empty() {
            "entry".to_string()
        } else {
            slug
        }
    };
    if seen.insert(base.clone()) {
        return base;
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if seen.insert(candidate.clone()) {
            return candidate;
        }
        n += 1;
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
        if out.len() >= 40 {
            break;
        }
    }
    out.trim_matches('-').to_string()
}

fn appendix_slice(text: &str) -> String {
    if let Some(start) = find_appendix_start(text) {
        let body = &text[start..];
        if let Some(end) = find_appendix_end(body) {
            return body[..end].to_string();
        }
        return body.to_string();
    }
    text.to_string()
}

fn body_before_appendix(text: &str) -> String {
    if let Some(start) = find_appendix_start(text) {
        return text[..start].to_string();
    }
    for (i, line) in text.lines().enumerate() {
        if is_handout_label(&collapse_ws(line)) {
            let offset = text
                .lines()
                .take(i)
                .map(|l| l.len() + 1)
                .sum::<usize>()
                .min(text.len());
            return text[..offset].to_string();
        }
    }
    text.to_string()
}

fn find_appendix_start(text: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    if let Some(at) = lower.find("monster/npc") {
        let rest = &lower[at + "monster/npc".len()..];
        if rest.trim_start().starts_with("statistics") {
            return Some(at);
        }
    }
    None
}

fn find_appendix_end(body: &str) -> Option<usize> {
    let mut offset = 0;
    for line in body.lines() {
        let trimmed = collapse_ws(line);
        if is_handout_label(&trimmed) {
            return Some(offset);
        }
        let lower = trimmed.to_ascii_lowercase();
        if lower.starts_with("appendix ") && lower.contains(':') && !lower.contains("monster/npc") {
            return Some(offset);
        }
        offset += line.len() + 1;
    }
    None
}

fn clean_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    for raw in text.replace(['\u{2212}', '\u{2013}'], "-").lines() {
        let mut line = collapse_ws(raw);
        if line.is_empty() {
            if lines.last().is_some_and(|prev: &String| !prev.is_empty()) {
                lines.push(String::new());
            }
            continue;
        }
        if is_boilerplate(&line) {
            continue;
        }
        if line.chars().all(|c| c.is_ascii_digit()) && line.len() <= 3 {
            continue;
        }
        if let Some(stripped) = strip_running_header(&line) {
            if stripped.is_empty() {
                continue;
            }
            line = stripped;
        }
        lines.push(line);
    }
    lines
}

fn is_boilerplate(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("not for resale.")
        || lower.starts_with("permission granted to print")
        || (line.starts_with('©') && line.chars().nth(1).is_some_and(|c| c.is_ascii_digit()))
}

fn strip_running_header(line: &str) -> Option<String> {
    if line.to_ascii_lowercase().contains("armor class") || is_size_line(line) {
        return None;
    }
    let (base, digits) = split_trailing_page(line)?;
    if digits.is_empty() {
        return None;
    }
    if base.split_whitespace().count() <= 8 && !base.ends_with(',') {
        let lower = base.to_ascii_lowercase();
        if lower.contains("of the") || lower.ends_with("route") {
            return Some(String::new());
        }
        return Some(base);
    }
    None
}

fn split_trailing_page(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    let bytes = trimmed.as_bytes();
    let mut i = bytes.len();
    while i > 0 && bytes[i - 1].is_ascii_digit() {
        i -= 1;
    }
    if i == bytes.len() || bytes.len() - i > 3 || i == 0 {
        return None;
    }
    if !bytes[i - 1].is_ascii_whitespace() {
        return None;
    }
    let base = trimmed[..i].trim().to_string();
    let digits = trimmed[i..].to_string();
    if base.is_empty() {
        None
    } else {
        Some((base, digits))
    }
}

fn is_size_line(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let Some(first) = lower.split_whitespace().next() else {
        return false;
    };
    SIZE_WORDS
        .iter()
        .any(|word| first.eq_ignore_ascii_case(word))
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
    if is_size_line(second) || second.to_ascii_lowercase().starts_with("armor class") {
        return (String::new(), size_i);
    }
    let mut j = i - 1;
    while j >= 0 && lines[j as usize].trim().is_empty() {
        j -= 1;
    }
    if j >= 0 && lines[j as usize].trim().ends_with(',') {
        let first = lines[j as usize].trim().trim_end_matches(',').trim();
        let role = second.trim_end_matches(',').trim();
        let name = collapse_ws(&format!("{first}, {role}"));
        return (name.chars().take(80).collect(), j as usize);
    }
    let name = collapse_ws(
        second
            .trim_end_matches(',')
            .trim_matches(|c| c == ' ' || c == ','),
    );
    (name.chars().take(80).collect(), i as usize)
}

fn find_labeled_number(block: &str, label: &str) -> Option<i64> {
    let lower = block.to_ascii_lowercase();
    let at = lower.find(label)?;
    let rest = block[at + label.len()..].trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn find_challenge(block: &str) -> Option<(String, String)> {
    let lower = block.to_ascii_lowercase();
    let at = lower.find("challenge")?;
    let rest = block[at + "challenge".len()..].trim_start();
    let mut chars = rest.chars().peekable();
    let mut challenge = String::new();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() || c == '/' {
            challenge.push(c);
            chars.next();
        } else {
            break;
        }
    }
    if challenge.is_empty() {
        return None;
    }
    let rest: String = chars.collect();
    let note = rest
        .trim()
        .strip_prefix('(')
        .and_then(|s| s.split(')').next())
        .unwrap_or("")
        .trim()
        .to_string();
    Some((challenge, note))
}

fn parse_attacks(block: &str) -> Vec<Value> {
    let mut attacks = Vec::new();
    let lower = block.to_ascii_lowercase();
    let mut search_from = 0;
    while let Some(rel) = lower[search_from..].find("weapon attack:") {
        let at = search_from + rel;
        let before = &block[..at];
        let name = attack_name(before);
        let after = &block[at + "weapon attack:".len()..];
        let to_hit = parse_to_hit(after);
        let hit_at = after.to_ascii_lowercase().find("hit:");
        let hit = hit_at
            .map(|i| after[i + 4..].trim())
            .unwrap_or("")
            .lines()
            .next()
            .unwrap_or("")
            .trim();
        let damage = parse_damage(hit);
        let line = {
            let start = before.rfind('\n').map(|i| i + 1).unwrap_or(0);
            let end = hit_at
                .map(|i| at + "weapon attack:".len() + i + 4 + hit.len())
                .unwrap_or(block.len());
            collapse_ws(&block[start..end.min(block.len())])
        };
        if !name.is_empty() {
            let mut row = json!({
                "name": name,
                "line": line.chars().take(240).collect::<String>(),
            });
            if let Some(to_hit) = to_hit {
                row["to_hit"] = json!(to_hit);
            }
            if !damage.is_empty() {
                row["damage"] = json!(damage);
            }
            attacks.push(row);
        }
        search_from = at + "weapon attack:".len();
    }
    attacks
}

fn attack_name(before: &str) -> String {
    let line = before.rsplit('\n').next().unwrap_or(before).trim();
    let name = line
        .rsplit_once('.')
        .map(|(head, _)| head)
        .unwrap_or(line)
        .trim();
    // The attack type words sit between the name and "Weapon Attack:".
    let cleaned = name
        .trim_end_matches("Melee or Ranged")
        .trim_end_matches("melee or ranged")
        .trim_end_matches("Melee")
        .trim_end_matches("Ranged")
        .trim_end_matches("melee")
        .trim_end_matches("ranged")
        .trim()
        .trim_end_matches('.')
        .trim();
    cleaned.chars().take(80).collect()
}

fn parse_to_hit(after: &str) -> Option<i64> {
    let lower = after.to_ascii_lowercase();
    let at = lower.find("to hit")?;
    let before = after[..at].trim();
    let token = before
        .split_whitespace()
        .last()
        .unwrap_or("")
        .trim_end_matches(',');
    token.parse().ok()
}

fn parse_damage(hit: &str) -> String {
    if let Some(dice) = find_dice(hit) {
        return dice;
    }
    let digits: String = hit
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits
}

fn find_dice(text: &str) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    for i in 0..chars.len() {
        if !chars[i].is_ascii_digit() {
            continue;
        }
        let mut j = i;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j >= chars.len() || (chars[j] != 'd' && chars[j] != 'D') {
            continue;
        }
        j += 1;
        let dice_start = j;
        while j < chars.len() && chars[j].is_ascii_digit() {
            j += 1;
        }
        if j == dice_start {
            continue;
        }
        let mut k = j;
        while k < chars.len() && chars[k].is_whitespace() {
            k += 1;
        }
        if k < chars.len() && (chars[k] == '+' || chars[k] == '-') {
            k += 1;
            while k < chars.len() && chars[k].is_whitespace() {
                k += 1;
            }
            let mod_start = k;
            while k < chars.len() && chars[k].is_ascii_digit() {
                k += 1;
            }
            if k > mod_start {
                j = k;
            }
        }
        let expr: String = chars[i..j].iter().collect();
        return Some(expr.replace(' ', ""));
    }
    None
}

fn is_magic_rarity(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("magic weapon")
        || lower.starts_with("magic item")
        || lower.starts_with("magic armor")
        || lower.starts_with("magic wand")
        || lower.starts_with("magic staff")
        || lower.starts_with("magic ring")
        || lower.starts_with("magic wondrous item")
}

fn is_item_name(name: &str) -> bool {
    if name.is_empty() || name.len() > 60 {
        return false;
    }
    let lower = name.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "item name" | "treasure awards" | "permanent magic item distribution"
    ) {
        return false;
    }
    if lower.contains("gp value") {
        return false;
    }
    name.chars().any(|c| c.is_ascii_alphabetic())
}

fn is_handout_label(label: &str) -> bool {
    let lower = label.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("player handout") {
        return rest.trim().chars().all(|c| c.is_ascii_digit()) && !rest.trim().is_empty();
    }
    if let Some(rest) = lower.strip_prefix("map ") {
        let mut chars = rest.chars();
        let mut saw_digit = false;
        while let Some(c) = chars.next() {
            if c.is_ascii_digit() {
                saw_digit = true;
                continue;
            }
            return saw_digit && c == ':' && !chars.as_str().trim().is_empty();
        }
    }
    false
}

fn parse_part_heading(line: &str) -> Option<(String, String)> {
    let lower = line.to_ascii_lowercase();
    let rest = if let Some(rest) = lower.strip_prefix("part ") {
        rest
    } else {
        lower.strip_prefix("episode ")?
    };
    let prefix_len = line.len() - rest.len();
    let original_rest = &line[prefix_len..];
    let (key, title) = original_rest.split_once(':')?;
    let key = key.trim();
    let title = title.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if title.is_empty() || title.len() > 48 || title.split_whitespace().count() > 8 {
        return None;
    }
    if title.contains(". ") || title.matches('.').count() > 1 {
        return None;
    }
    Some((key.to_string(), title.to_string()))
}

fn parse_area_heading(line: &str) -> Option<(String, String)> {
    let (key, rest) = split_numbered_heading(line, '.')?;
    let title = rest.trim().trim_end_matches('.').trim();
    if !is_area_title(title) {
        return None;
    }
    Some((key, title.to_string()))
}

fn parse_encounter_heading(line: &str) -> Option<(String, String)> {
    let lower = line.to_ascii_lowercase();
    let rest = lower.strip_prefix("encounter ")?;
    let prefix_len = line.len() - rest.len();
    let original = &line[prefix_len..];
    let (key, title) = original.split_once('.')?;
    let key = key.trim();
    let title = title.trim();
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) || title.is_empty() {
        return None;
    }
    Some((key.to_string(), title.to_string()))
}

fn parse_numbered_section(line: &str) -> Option<String> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix('#')?;
    if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
        Some(rest.to_string())
    } else {
        None
    }
}

fn split_numbered_heading(line: &str, sep: char) -> Option<(String, String)> {
    let mut chars = line.chars();
    let mut key = String::new();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            key.push(c);
            continue;
        }
        if key.is_empty() {
            return None;
        }
        if c.is_ascii_alphabetic() && key.chars().all(|d| d.is_ascii_digit()) {
            key.push(c);
            let next = chars.next()?;
            if next != sep {
                return None;
            }
            let rest: String = chars.collect();
            return Some((key, rest));
        }
        if c == sep {
            let rest: String = chars.collect();
            return Some((key, rest));
        }
        return None;
    }
    None
}

fn is_area_title(name: &str) -> bool {
    let name = name.trim().trim_end_matches('.');
    if name.is_empty() || name.len() > 60 {
        return false;
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    if words.is_empty() || words.len() > 7 {
        return false;
    }
    let first = words[0];
    if !first.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
        return false;
    }
    let low = format!(" {} ", name.to_ascii_lowercase());
    if low.contains(" is ") || low.contains(" are ") || low.contains(" can ") {
        return false;
    }
    true
}

fn parse_objectives(body: &str) -> Vec<Value> {
    let mut out = Vec::new();
    let lower = body.to_ascii_lowercase();
    let mut from = 0;
    while let Some(rel) = lower[from..].find("faction assignment") {
        let at = from + rel;
        let rest = &body[at + "faction assignment".len()..];
        let rest_trim = rest.trim_start();
        if let Some(inner) = rest_trim.strip_prefix('(') {
            if let Some((faction, after)) = inner.split_once(')') {
                let detail = after.trim_start().strip_prefix(':').unwrap_or(after).trim();
                let detail = detail
                    .split("Faction Assignment")
                    .next()
                    .unwrap_or(detail)
                    .trim();
                if !faction.trim().is_empty() {
                    out.push(json!({
                        "name": faction.trim(),
                        "text": collapse_ws(detail),
                    }));
                }
            }
        }
        from = at + "faction assignment".len();
    }
    out
}

fn parse_treasure(body: &str) -> Vec<Value> {
    let lower = body.to_ascii_lowercase();
    let Some(at) = lower.find("treasure awards") else {
        return Vec::new();
    };
    let rest = &body[at + "treasure awards".len()..];
    let mut out = Vec::new();
    for line in rest.lines() {
        let trimmed = collapse_ws(line);
        if trimmed.is_empty() {
            if !out.is_empty() {
                break;
            }
            continue;
        }
        let lower_line = trimmed.to_ascii_lowercase();
        if lower_line.starts_with("item name") || lower_line.contains("gp value") {
            continue;
        }
        if lower_line.starts_with("faction assignment")
            || lower_line.starts_with("appendix")
            || lower_line.starts_with("player handout")
        {
            break;
        }
        if let Some((name, gp)) = split_treasure_row(&trimmed) {
            out.push(json!({"name": name, "gp": gp}));
        }
    }
    out
}

fn split_treasure_row(line: &str) -> Option<(String, i64)> {
    let mut parts = line.rsplitn(2, char::is_whitespace);
    let gp = parts.next()?.trim();
    let name = parts.next()?.trim();
    if name.len() < 3 || !gp.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if name.to_ascii_lowercase().contains("item name") {
        return None;
    }
    Some((name.to_string(), gp.parse().ok()?))
}

fn collapse_ws(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const SAMPLE: &str = "\
Appendix 1:
Monster/NPC
Statistics
Bandit
Medium humanoid (any race), any non-lawful alignment

Armor Class 12 (leather armor)
Hit Points 11 (2d8 + 2)
Speed 30 ft.

Senses passive Perception 10
Languages any one language (usually Common)
Challenge 1/8 (25 XP)
Actions
Scimitar. Melee Weapon Attack: +3 to hit, reach 5 ft., one target.
Hit: 4 (1d6 + 1) slashing damage.
Light Crossbow. Ranged Weapon Attack: +3 to hit, range 80 ft./320
ft., one target. Hit: 5 (1d8 + 1) piercing damage.

Jeralla, Sorcerer
Medium humanoid (dragonborn), chaotic evil

Armor Class 13 (mage armor)
Hit Points 21 (5d6 + 5)
Speed 30 ft.

Challenge 2 (450 XP)

Actions
Dagger. Melee Weapon Attack: +4 to hit, reach 5 ft., one target.
Hit: 4 (1d4 + 2) piercing damage.

Player Handout 1

Map 1: Grimshackle Jail
";

    const BODY: &str = "\
Lantern Ferry

A short original adventure used as a redistributable pack-import fixture.

Part 1: Gate Riot
The square fills with shouting dock workers.

1. Plaza Steps
Reed Scouts attack from the steps. Combat starts at once.

2. Wagon Yard
A Thorn Bear breaks its chain and attacks the yard.

3. Bell Tower
A quiet stair. Make a DC 12 Wisdom (Perception) check.

Part 2: River Dock
The characters reach the ferry slips.

4. North Slip
Dock Guards attack anyone who boards without a token.

5. Rope Loft
Coils of wet rope. A DC 15 Dexterity check frees a skiff.

6. Chart Room
Maps of the channel cover one wall.

Part 3: Mill Island
The mill sits on a stone pier.

7. Grind Hall
Mara Voss watches the stones and attacks if the hall wakes.

8. Grain Bin
Sacks of grain hide a narrow crawl.

9. Kiln Shed
Ash Crows attack from the rafters.

Part 4: Beacon Cliff
The last stretch is a cliff road.

10. Switchback
Marsh Wolves attack along the narrow road.

11. Beacon Stair
Lantern Cultists attack at the landing.

12. Signal Platform
The fire basket is cold. A DC 11 Constitution saving throw.

Encounter 1. Shock Party
A small group of Ferry Hands assaults the characters.

Treasure Awards
Item Name  GP Value
Voss tent  125
Scout cache  50

Faction Assignment (Harbor Watch): Securing the ferry satisfies this assignment.
Faction Assignment (Mill Compact): Taking Mara Voss alive satisfies this assignment.
";

    fn report(text: &str) -> Value {
        serde_json::from_str(&parse_pdf_text(text)).unwrap()
    }

    fn write_pdf(path: &Path, pages: &[&str]) {
        let mut objects: Vec<Vec<u8>> = Vec::new();
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let kids: Vec<String> = (0..pages.len())
            .map(|i| format!("{} 0 R", 3 + i * 2))
            .collect();
        objects.push(
            format!(
                "<< /Type /Pages /Kids [{}] /Count {} >>",
                kids.join(" "),
                pages.len()
            )
            .into_bytes(),
        );
        let font_id = 3 + pages.len() * 2;
        for (i, page) in pages.iter().enumerate() {
            let page_id = 3 + i * 2;
            let content_id = page_id + 1;
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents {content_id} 0 R /Resources << /Font << /F1 {font_id} 0 R >> >> >>"
                )
                .into_bytes(),
            );
            let mut stream = String::from("BT\n/F1 12 Tf\n54 740 Td\n");
            for (n, line) in page.lines().enumerate() {
                let escaped = line
                    .replace('\\', "\\\\")
                    .replace('(', "\\(")
                    .replace(')', "\\)");
                if n > 0 {
                    stream.push_str("0 -14 Td\n");
                }
                stream.push_str(&format!("({escaped}) Tj\n"));
            }
            stream.push_str("ET\n");
            let body = format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len());
            objects.push(body.into_bytes());
        }
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());

        let mut out = Vec::from(&b"%PDF-1.4\n"[..]);
        let mut offsets = vec![0usize];
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
        out.extend_from_slice(b"0000000000 65535 f \n");
        for offset in offsets.iter().skip(1) {
            out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        out.extend_from_slice(
            format!(
                "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
                objects.len() + 1
            )
            .as_bytes(),
        );
        let mut file = fs::File::create(path).unwrap();
        file.write_all(&out).unwrap();
    }

    fn temp_pdf(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join("enedi-pdf-extract");
        fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    #[test]
    fn parse_sample_stat_blocks_and_handouts() {
        let parsed = report(SAMPLE);
        let blocks = parsed["stat_blocks"].as_array().unwrap();
        let names: Vec<&str> = blocks.iter().map(|b| b["name"].as_str().unwrap()).collect();
        assert!(names.contains(&"Bandit"), "{names:?}");
        assert!(names.contains(&"Jeralla, Sorcerer"), "{names:?}");
        let bandit = blocks.iter().find(|b| b["name"] == "Bandit").unwrap();
        assert_eq!(bandit["hp"], json!(11));
        assert_eq!(bandit["ac"], json!(12));
        assert_eq!(bandit["challenge"], json!("1/8"));
        let attacks = bandit["attacks"].as_array().unwrap();
        assert!(attacks.len() >= 2, "{attacks:?}");
        assert_eq!(attacks[0]["to_hit"], json!(3));
        assert!(attacks[0]["damage"].as_str().unwrap().contains("1d6"));
        let handouts = parsed["handouts"].as_array().unwrap();
        let labels: Vec<&str> = handouts
            .iter()
            .map(|h| h["name"].as_str().unwrap())
            .collect();
        assert!(labels.contains(&"Player Handout 1"), "{labels:?}");
        assert!(labels.iter().any(|l| l.starts_with("Map 1")), "{labels:?}");
    }

    #[test]
    fn parse_magic_item_keeps_the_printed_name() {
        let text = "\
Lantern Cloak
Magic wondrous item, uncommon
The wearer sheds dim light in a 10-foot radius.
";
        let parsed = report(text);
        let items = parsed["magic_items"].as_array().unwrap();
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0]["name"], json!("Lantern Cloak"));
        assert!(items[0]["rarity"]
            .as_str()
            .unwrap()
            .to_ascii_lowercase()
            .contains("uncommon"));
    }

    #[test]
    fn harvest_keeps_printed_parts_areas_and_objectives() {
        let parsed = report(BODY);
        let body = &parsed["body"];
        let parts = body["parts"].as_array().unwrap();
        let areas = body["areas"].as_array().unwrap();
        assert_eq!(parts.len(), 4, "{parts:?}");
        assert_eq!(areas.len(), 12, "{areas:?}");
        assert_eq!(parts[0]["name"], json!("Gate Riot"));
        assert_eq!(areas[0]["name"], json!("Plaza Steps"));
        assert_eq!(body["encounters"][0]["name"], json!("Shock Party"));
        let objectives = body["objectives"].as_array().unwrap();
        assert_eq!(objectives.len(), 2, "{objectives:?}");
        assert_eq!(objectives[0]["name"], json!("Harbor Watch"));
        let treasure = body["treasure"].as_array().unwrap();
        assert!(treasure.iter().any(|row| row["name"] == "Voss tent"));
        assert!(parsed.get("title").is_none());
        assert!(parsed.get("scenario").is_none());
    }

    #[test]
    fn missing_hp_is_not_filled() {
        let text = "\
Wisp
Tiny undead, chaotic evil
Armor Class 13
Challenge 1 (200 XP)
";
        let parsed = report(text);
        let block = &parsed["stat_blocks"][0];
        assert_eq!(block["name"], json!("Wisp"));
        assert_eq!(block["ac"], json!(13));
        assert!(block.get("hp").is_none(), "{block}");
        let kit = parsed["kit"]["enemies"]["wisp"].clone();
        assert_eq!(kit["ac"], json!(13));
        assert!(kit.get("hp").is_none(), "{kit}");
        assert!(kit.get("damage").is_none(), "{kit}");
        assert!(parsed["kit"]["npcs"].as_object().unwrap().is_empty());
        assert!(parsed["harvest"].get("starting_location").is_none());
    }

    #[test]
    fn kit_and_harvest_keep_printed_rows_without_a_start() {
        let parsed = report(SAMPLE);
        let bandit = &parsed["kit"]["enemies"]["bandit"];
        assert_eq!(bandit["hp"], json!(11));
        assert_eq!(bandit["ac"], json!(12));
        assert!(bandit["damage"].as_str().unwrap().contains("1d6"));
        assert!(parsed["kit"]["npcs"].as_object().unwrap().is_empty());

        let harvested = report(BODY);
        let locations = harvested["harvest"]["locations"].as_array().unwrap();
        assert!(locations.iter().any(|row| row["name"] == "Gate Riot"));
        assert!(locations.iter().any(|row| row["name"] == "Plaza Steps"));
        assert!(harvested["harvest"].get("starting_location").is_none());
        assert!(harvested.get("scenario").is_none());
    }

    #[test]
    fn extract_reads_a_simple_pdf() {
        let path = temp_pdf("simple.pdf");
        write_pdf(
            &path,
            &["Lantern Ferry\nPart 1: Gate Riot\n1. Plaza Steps\nReed Scout"],
        );
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(true), "{extracted}");
        let text = extracted["text"].as_str().unwrap();
        assert!(text.contains("Lantern Ferry"), "{text}");
        assert!(text.contains("Plaza Steps"), "{text}");
        assert_eq!(extracted["body"]["parts"][0]["name"], json!("Gate Riot"));
        assert_eq!(extracted["body"]["areas"][0]["name"], json!("Plaza Steps"));
    }

    #[test]
    fn missing_file_is_refused_without_an_extract() {
        let path = temp_pdf("no-such-file.pdf");
        let _ = fs::remove_file(&path);
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(false));
        assert_eq!(extracted["diagnostics"][0]["code"], json!("MISSING_FILE"));
        assert!(extracted.get("text").is_none());
        assert!(extracted["diagnostics"][0]["path"]
            .as_str()
            .unwrap()
            .contains("no-such-file"));
        assert!(extracted["diagnostics"][0]["message"]
            .as_str()
            .unwrap()
            .contains("missing"));
    }

    #[test]
    fn non_pdf_bytes_are_refused() {
        let path = temp_pdf("notes.txt");
        fs::write(&path, b"this is not a pdf").unwrap();
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(false), "{extracted}");
        assert_eq!(extracted["diagnostics"][0]["code"], json!("NOT_PDF"));
        assert!(extracted.get("text").is_none());
    }

    #[test]
    fn truncated_pdf_is_refused() {
        let path = temp_pdf("truncated.pdf");
        write_pdf(&path, &["Lantern Ferry"]);
        let mut bytes = fs::read(&path).unwrap();
        bytes.truncate(bytes.len().saturating_sub(12));
        fs::write(&path, bytes).unwrap();
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(false), "{extracted}");
        assert_eq!(extracted["diagnostics"][0]["code"], json!("TRUNCATED"));
        assert!(extracted.get("text").is_none());
    }

    #[test]
    fn encrypted_pdf_is_refused() {
        let path = temp_pdf("encrypted.pdf");
        write_pdf(&path, &["Lantern Ferry"]);
        let mut bytes = fs::read(&path).unwrap();
        let trailer = b"/Encrypt 9 0 R ";
        if let Some(at) = bytes.windows(8).position(|w| w == b"/Root 1 ") {
            bytes.splice(at..at, trailer.iter().copied());
        }
        fs::write(&path, bytes).unwrap();
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(false), "{extracted}");
        assert_eq!(extracted["diagnostics"][0]["code"], json!("ENCRYPTED"));
        assert!(extracted.get("text").is_none());
    }

    #[test]
    fn empty_extract_is_refused() {
        let path = temp_pdf("blank.pdf");
        write_pdf(&path, &[""]);
        let extracted: Value = serde_json::from_str(&extract_pdf(path.to_str().unwrap())).unwrap();
        assert_eq!(extracted["ok"], json!(false), "{extracted}");
        assert_eq!(extracted["diagnostics"][0]["code"], json!("EMPTY_EXTRACT"));
        assert!(extracted.get("text").is_none());
    }
}
