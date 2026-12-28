//! Character sheet markup for the open-run builder and the played sheet.

use serde_json::Value;

const LONG_LIST: usize = 20;

fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn at<'a>(sheet: &'a Value, path: &str) -> Option<&'a Value> {
    let mut here = sheet;
    for part in path.split('.') {
        here = here.get(part)?;
    }
    Some(here)
}

fn shown(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| shown(Some(row)))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Object(map)) => map
            .iter()
            .map(|(key, value)| format!("{key} {}", shown(Some(value))))
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Bool(true)) => "Yes".into(),
        Some(Value::Bool(false)) => "No".into(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
    }
}

fn num(value: Option<&Value>) -> Option<i64> {
    let text = match value {
        None | Some(Value::Null) => return None,
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    };
    if text.is_empty() {
        return None;
    }
    let trimmed = text.strip_prefix('+').unwrap_or(&text);
    trimmed.parse::<f64>().ok().map(|n| n.round() as i64)
}

fn applies(when: Option<&Value>, sheet: &Value) -> bool {
    let Some(Value::Object(when)) = when else {
        return true;
    };
    when.iter().all(|(key, allowed)| {
        let have = shown(at(sheet, key));
        match allowed {
            Value::Array(rows) => rows.iter().any(|row| shown(Some(row)) == have),
            other => shown(Some(other)) == have,
        }
    })
}

fn rating_text(section: &Value, value: i64) -> String {
    if section.get("dots").and_then(Value::as_bool) == Some(true) {
        let max = rows(section, "items")
            .iter()
            .map(|item| num(item.get("max")).unwrap_or(5))
            .fold(10, i64::min)
            .max(1);
        let filled = value.clamp(0, max);
        return format!(
            "{}{}",
            "●".repeat(filled as usize),
            "○".repeat((max - filled) as usize)
        );
    }
    if let Some(label) = section
        .get("ladder")
        .and_then(|ladder| ladder.get(value.to_string()))
        .and_then(Value::as_str)
    {
        return format!("{label} (+{value})");
    }
    if section.get("percent").and_then(Value::as_bool) == Some(true) {
        return format!("{value}%");
    }
    if section.get("dice").and_then(Value::as_bool) == Some(true) {
        return format!("{value}d");
    }
    if section.get("signed").and_then(Value::as_bool) == Some(true) && value > 0 {
        return format!("+{value}");
    }
    value.to_string()
}

fn grid(cells: &[(String, String)]) -> String {
    let mut html = String::from("<div class=\"cg-grid\">");
    for (name, value) in cells {
        html.push_str(&format!(
            "<div class=\"cg-cell\"><span class=\"cg-name\">{}</span><b>{}</b></div>",
            esc(name),
            esc(value)
        ));
    }
    html.push_str("</div>");
    html
}

fn grouped(section: &Value, cells: &[(String, String)]) -> String {
    let Some(Value::Object(groups)) = section.get("groups") else {
        return grid(cells);
    };
    let mut html = String::from("<div class=\"cg-groups\">");
    let mut used = Vec::new();
    for (group, names) in groups {
        let members: Vec<_> = cells
            .iter()
            .filter(|(name, _)| {
                names
                    .as_array()
                    .map(|rows| rows.iter().any(|row| row.as_str() == Some(name)))
                    .unwrap_or(false)
            })
            .cloned()
            .collect();
        if members.is_empty() {
            continue;
        }
        for (name, _) in &members {
            used.push(name.clone());
        }
        html.push_str(&format!("<div class=\"cg-label\">{}</div>", esc(group)));
        html.push_str(&grid(&members));
    }
    let rest: Vec<_> = cells
        .iter()
        .filter(|(name, _)| !used.iter().any(|seen| seen == name))
        .cloned()
        .collect();
    if !rest.is_empty() {
        html.push_str(&grid(&rest));
    }
    html.push_str("</div>");
    html
}

fn derived_view(section: &Value, sheet: &Value) -> Option<String> {
    let items = rows(section, "items");
    if items.is_empty() {
        let value = section.get("key").and_then(|key| at(sheet, key.as_str()?));
        if let Some(Value::Array(list)) = value {
            if !list.is_empty() {
                return Some(bullets(
                    &list.iter().map(|row| shown(Some(row))).collect::<Vec<_>>(),
                ));
            }
        }
        if let Some(Value::Object(map)) = value {
            let cells: Vec<_> = map
                .iter()
                .filter(|(_, value)| !shown(Some(value)).is_empty())
                .map(|(key, value)| (key.clone(), shown(Some(value))))
                .collect();
            return if cells.is_empty() {
                None
            } else {
                Some(grid(&cells))
            };
        }
        let text = shown(value);
        return if text.is_empty() {
            None
        } else {
            Some(format!("<p class=\"cg-lead\">{}</p>", esc(&text)))
        };
    }
    let mut cells = Vec::new();
    for item in items {
        let value = item.get("key").and_then(|key| at(sheet, key.as_str()?));
        if value.is_none() || shown(value).is_empty() {
            continue;
        }
        let mut text = shown(value);
        if let Some(modifier) = item.get("modifier").and_then(Value::as_str) {
            if let Some(mod_value) = num(at(sheet, modifier)) {
                text.push_str(&format!(
                    " ({}{})",
                    if mod_value >= 0 { "+" } else { "" },
                    mod_value
                ));
            }
        }
        cells.push((
            item.get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            text,
        ));
    }
    if cells.is_empty() {
        None
    } else {
        Some(grid(&cells))
    }
}

fn bullets(lines: &[String]) -> String {
    let mut html = String::from("<ul class=\"cg-bullets\">");
    for line in lines.iter().filter(|line| !line.is_empty()) {
        html.push_str(&format!("<li>{}</li>", esc(line)));
    }
    html.push_str("</ul>");
    html
}

fn chips(values: &[String]) -> String {
    let mut html = String::from("<div class=\"cg-chips\">");
    for value in values {
        html.push_str(&format!("<span class=\"cg-chip\">{}</span>", esc(value)));
    }
    html.push_str("</div>");
    html
}

fn face_label(face: &Value) -> String {
    match face {
        Value::Object(map) if !map.is_empty() => map
            .iter()
            .map(|(name, count)| {
                let n = num(Some(count)).unwrap_or(0);
                if n > 1 {
                    format!("{name}×{n}")
                } else {
                    name.clone()
                }
            })
            .collect::<Vec<_>>()
            .join("+"),
        _ => "blank".into(),
    }
}

/// The read-only sheet the builder and the played character show.
pub fn sheet_html(schema: &Value, sheet: &Value) -> String {
    let mut html = String::from("<div class=\"cg-sheet\">");
    for section in rows(schema, "sections") {
        if !applies(section.get("when"), sheet) {
            continue;
        }
        let body = match section.get("kind").and_then(Value::as_str).unwrap_or("") {
            "fields" => {
                let mut lines = Vec::new();
                for field in rows(section, "fields") {
                    if !applies(field.get("when"), sheet) {
                        continue;
                    }
                    let mut value =
                        shown(field.get("key").and_then(|key| at(sheet, key.as_str()?)));
                    if let Some(option) = rows(field, "options")
                        .iter()
                        .find(|row| row.get("id").and_then(Value::as_str) == Some(value.as_str()))
                    {
                        if let Some(label) = option.get("label").and_then(Value::as_str) {
                            value = label.to_string();
                        }
                    }
                    if !value.is_empty() {
                        lines.push((
                            field
                                .get("label")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string(),
                            value,
                        ));
                    }
                }
                if lines.is_empty() {
                    None
                } else {
                    let mut pairs = String::from("<dl class=\"cg-pairs\">");
                    for (label, value) in lines {
                        pairs.push_str(&format!(
                            "<dt>{}</dt><dd>{}</dd>",
                            esc(&label),
                            esc(&value)
                        ));
                    }
                    pairs.push_str("</dl>");
                    Some(pairs)
                }
            }
            "ratings" => {
                let table = section
                    .get("key")
                    .and_then(|key| at(sheet, key.as_str()?))
                    .cloned()
                    .unwrap_or(Value::Object(Default::default()));
                let items = rows(section, "items");
                let long = items.len() > LONG_LIST;
                let mut cells = Vec::new();
                for item in items {
                    let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                    let value = num(table.get(name))
                        .or_else(|| num(item.get("base")))
                        .unwrap_or(0);
                    let untaken = value == 0 && num(item.get("base")).is_none() && items.len() > 6;
                    if !(long && value == 0) && !untaken {
                        cells.push((name.to_string(), rating_text(section, value)));
                    }
                }
                if let Some(map) = table.as_object() {
                    for (name, value) in map {
                        if items
                            .iter()
                            .any(|item| item.get("name").and_then(Value::as_str) == Some(name))
                        {
                            continue;
                        }
                        if let Some(number) = num(Some(value)) {
                            if !(long && number == 0) {
                                cells.push((name.clone(), rating_text(section, number)));
                            }
                        }
                    }
                }
                if cells.is_empty() {
                    None
                } else {
                    Some(grouped(section, &cells))
                }
            }
            "derived" => derived_view(section, sheet),
            "picks" => {
                let list = section.get("key").and_then(|key| at(sheet, key.as_str()?));
                match list {
                    Some(Value::Array(rows)) if !rows.is_empty() => Some(chips(
                        &rows.iter().map(|row| shown(Some(row))).collect::<Vec<_>>(),
                    )),
                    _ => None,
                }
            }
            "list" => {
                let list = section.get("key").and_then(|key| at(sheet, key.as_str()?));
                let labels = rows(section, "labels");
                match list {
                    Some(Value::Array(rows)) if !rows.is_empty() => {
                        let lines: Vec<String> = rows
                            .iter()
                            .enumerate()
                            .map(|(index, item)| {
                                let value = match item {
                                    Value::Object(map) if !map.is_empty() => {
                                        shown(map.values().next())
                                    }
                                    other => shown(Some(other)),
                                };
                                if !value.is_empty() {
                                    if let Some(label) = labels.get(index).and_then(Value::as_str) {
                                        return format!("{label}: {value}");
                                    }
                                }
                                value
                            })
                            .collect();
                        Some(bullets(&lines))
                    }
                    _ => None,
                }
            }
            "table" => {
                let list = section.get("key").and_then(|key| at(sheet, key.as_str()?));
                match list {
                    Some(Value::Array(items)) if !items.is_empty() => {
                        let mut table = String::from("<table class=\"cg-table\"><tr>");
                        for column in rows(section, "columns") {
                            table.push_str(&format!(
                                "<th>{}</th>",
                                esc(column.get("label").and_then(Value::as_str).unwrap_or(""))
                            ));
                        }
                        table.push_str("</tr>");
                        for item in items {
                            table.push_str("<tr>");
                            for column in rows(section, "columns") {
                                let key = column.get("key").and_then(Value::as_str).unwrap_or("");
                                let text = shown(item.get(key));
                                table.push_str(&format!(
                                    "<td>{}</td>",
                                    esc(if text.is_empty() { "—" } else { &text })
                                ));
                            }
                            table.push_str("</tr>");
                        }
                        table.push_str("</table>");
                        Some(table)
                    }
                    _ => None,
                }
            }
            "dice" => {
                let dice = section.get("key").and_then(|key| at(sheet, key.as_str()?));
                match dice {
                    Some(Value::Array(list)) if !list.is_empty() => {
                        let mut pairs = String::from("<dl class=\"cg-pairs\">");
                        for (index, die) in list.iter().enumerate() {
                            let faces: Vec<String> =
                                rows(die, "faces").iter().map(face_label).collect();
                            pairs.push_str(&format!(
                                "<dt>Die {}</dt><dd class=\"cg-die-faces\" aria-label=\"{}\">",
                                index + 1,
                                esc(&faces.join(", "))
                            ));
                            for (face, label) in rows(die, "faces").iter().zip(faces.iter()) {
                                pairs.push_str(&format!(
                                    "<span class=\"cg-die-face\" title=\"{}\" data-face=\"{}\">{}</span>",
                                    esc(label),
                                    esc(&face.to_string()),
                                    esc(label)
                                ));
                            }
                            if faces.is_empty() {
                                pairs.push_str(&esc(&faces.join(" · ")));
                            }
                            pairs.push_str("</dd>");
                        }
                        pairs.push_str("</dl>");
                        Some(pairs)
                    }
                    _ => None,
                }
            }
            _ => None,
        };
        if let Some(body) = body {
            html.push_str(&format!(
                "<section class=\"cg-section\"><h3 class=\"cg-kicker\">{}</h3>{}</section>",
                esc(section.get("title").and_then(Value::as_str).unwrap_or("")),
                body
            ));
        }
    }
    html.push_str("</div>");
    html
}

fn has_detail(details: &Value, path: &str) -> bool {
    let root = path.split('.').next().unwrap_or("");
    details.get(root).is_some()
}

/// The parts of a played character that only character creation knows about.
pub fn details_html(schema: &Value, pc: &Value) -> String {
    let Some(details) = pc.get("details").filter(|value| {
        value
            .as_object()
            .map(|map| !map.is_empty())
            .unwrap_or(false)
    }) else {
        return String::new();
    };
    let mut sections = Vec::new();
    for section in rows(schema, "sections") {
        if section.get("kind").and_then(Value::as_str) == Some("fields") {
            let fields: Vec<Value> = rows(section, "fields")
                .iter()
                .filter(|field| {
                    field
                        .get("key")
                        .and_then(Value::as_str)
                        .map(|key| has_detail(details, key))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !fields.is_empty() {
                let mut next = section.clone();
                next["fields"] = Value::Array(fields);
                sections.push(next);
            }
        } else if section.get("kind").and_then(Value::as_str) == Some("derived")
            && section.get("key").is_none()
        {
            let items: Vec<Value> = rows(section, "items")
                .iter()
                .filter(|item| {
                    item.get("key")
                        .and_then(Value::as_str)
                        .map(|key| has_detail(details, key))
                        .unwrap_or(false)
                })
                .cloned()
                .collect();
            if !items.is_empty() {
                let mut next = section.clone();
                next["items"] = Value::Array(items);
                sections.push(next);
            }
        } else if section
            .get("key")
            .and_then(Value::as_str)
            .map(|key| has_detail(details, key))
            .unwrap_or(false)
        {
            sections.push(section.clone());
        }
    }
    if sections.is_empty() {
        return String::new();
    }
    let mut sheet = pc.clone();
    if let (Some(map), Some(extra)) = (sheet.as_object_mut(), details.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    let html = sheet_html(&serde_json::json!({ "sections": sections }), &sheet);
    html.replacen(
        "<div class=\"cg-sheet\">",
        "<div class=\"cg-sheet cg-details\">",
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_written_sheet_shows_the_name_and_the_traits() {
        let schema = json!({
            "sections": [
                {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                    {"key": "name", "label": "Name"},
                    {"key": "concept", "label": "Concept"}
                ]},
                {"id": "traits", "title": "Traits", "kind": "list", "key": "traits"}
            ]
        });
        let html = sheet_html(
            &schema,
            &json!({"name": "Ada", "concept": "Photographer", "traits": ["Steady hands"]}),
        );
        assert!(html.contains("Ada"), "{html}");
        assert!(html.contains("Steady hands"), "{html}");
        assert!(html.contains("cg-sheet"), "{html}");
    }

    #[test]
    fn details_keep_only_the_creation_fields_the_sheet_wrote() {
        let schema = json!({
            "sections": [
                {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                    {"key": "name", "label": "Name"},
                    {"key": "clan", "label": "Clan"}
                ]},
                {"id": "traits", "title": "Traits", "kind": "list", "key": "traits"}
            ]
        });
        let html = details_html(
            &schema,
            &json!({"name": "Ada", "details": {"clan": "Brujah"}}),
        );
        assert!(html.contains("Brujah"), "{html}");
        assert!(html.contains("cg-details"), "{html}");
        assert!(!html.contains("Ada"), "{html}");
    }
}
