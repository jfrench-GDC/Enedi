//! Compile one Studio document into an authoring ruleset.
//!
//! `migration::import_checks` still translates a procedure section and leaves
//! the rest of the book outside that draft. This is the path the editor and the
//! host both call. Characters, kit, world, engine values, seats, and book links
//! are part of the ruleset. A table layout names the played seats: a player
//! face that shows Actions or Authored actions is where those procedures are
//! offered. Shelving both controls removes that offer. The GM face does not
//! receive them. A book with no procedures still keeps its definitions. A gap,
//! a prose cost, or an unreadable procedure is a diagnostic and does not
//! publish a plan.

use crate::migration;
use crate::model::*;
use crate::{compile, Report};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize)]
struct Fault {
    path: String,
    code: String,
    message: String,
}

fn fault(path: &str, code: &str, message: impl Into<String>) -> Fault {
    Fault {
        path: path.into(),
        code: code.into(),
        message: message.into(),
    }
}

fn atom(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let trimmed = out.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "play".into()
    } else {
        trimmed
    }
}

fn number(value: &Value) -> Option<i64> {
    value.as_i64()
}

fn text<'a>(row: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn entry_id(row: &Map<String, Value>, fallback: &str) -> String {
    text(row, "id")
        .filter(|id| atom(id))
        .unwrap_or(fallback)
        .to_string()
}

fn ensure_owner(rules: &mut Rules, id: &str, scope: Scope) {
    if atom(id) && !rules.owners.iter().any(|owner| owner.id == id) {
        rules.owners.push(Owner {
            id: id.into(),
            scope,
        });
    }
}

fn upsert_field(rules: &mut Rules, owner: &str, id: &str, initial: i64) {
    if let Some(field) = rules
        .fields
        .iter_mut()
        .find(|field| field.owner == owner && field.id == id)
    {
        field.initial = TypedValue::Number(initial);
        return;
    }
    rules.fields.push(Field {
        id: id.into(),
        owner: owner.into(),
        initial: TypedValue::Number(initial),
    });
}

fn upsert_value(rules: &mut Rules, owner: &str, id: &str, initial: TypedValue) {
    if let Some(field) = rules
        .values
        .iter_mut()
        .find(|field| field.owner == owner && field.id == id)
    {
        field.initial = initial;
        return;
    }
    rules.values.push(Field {
        id: id.into(),
        owner: owner.into(),
        initial,
    });
}

fn upsert_balance(
    rows: &mut Vec<Balance>,
    owner: &str,
    id: &str,
    initial: i64,
    min: i64,
    max: i64,
) {
    let min = min.min(initial);
    let max = max.max(initial);
    if let Some(row) = rows
        .iter_mut()
        .find(|row| row.owner == owner && row.id == id)
    {
        row.initial = initial;
        row.min = min;
        row.max = max;
        return;
    }
    rows.push(Balance {
        other_write: None,
        aside: None,
        each: None,
        out_at: None,
        per_character: None,
        sheet: None,
        visibility: None,
        missing: None,
        read: None,
        id: id.into(),
        owner: owner.into(),
        min,
        max,
        initial,
    });
}

fn blank(source: &Value) -> Ruleset {
    Ruleset {
        format: Version::AuthoringV2,
        presentation: Presentation {
            title: source["name"].as_str().unwrap_or("Untitled").into(),
            labels: Default::default(),
            advice: Vec::new(),
            panels: Vec::new(),
        },
        rules: Rules {
            owners: vec![Owner {
                id: "table".into(),
                scope: Scope::Global,
            }],
            ..Rules::default()
        },
    }
}

fn has_procedures(source: &Value) -> bool {
    source
        .pointer("/procedures/procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
}

fn push_import_error(faults: &mut Vec<Fault>, message: String) {
    if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&message) {
        let mut parsed = Vec::new();
        for row in rows {
            let Some(code) = row.get("code").and_then(Value::as_str) else {
                continue;
            };
            parsed.push(fault(
                row.get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("/procedures"),
                code,
                row.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(message.as_str()),
            ));
        }
        if !parsed.is_empty() {
            faults.extend(parsed);
            return;
        }
    }
    let (path, text) = import_fault_parts(&message);
    faults.push(fault(path, "INVALID", text));
}

/// Keep the path the importer named. A message that names no path is about the
/// book, so it is not blamed on the procedures.
fn import_fault_parts(message: &str) -> (&str, &str) {
    if let Some((path, text)) = message.split_once(": ") {
        if path.starts_with('/') || path == "procedures" || path.starts_with("procedures.") {
            return (path, text);
        }
    }
    if message.starts_with('/') {
        ("/procedures", message)
    } else {
        ("", message)
    }
}

fn fold_values(source: &Value, rules: &mut Rules) {
    let mut saw = false;
    if let Some(rows) = source
        .pointer("/procedures/values")
        .and_then(Value::as_array)
    {
        for row in rows {
            let Some(map) = row.as_object() else {
                continue;
            };
            let Some(id) = text(map, "id").filter(|id| atom(id)) else {
                continue;
            };
            if map.get("type").and_then(Value::as_str) != Some("number") {
                continue;
            }
            let Some(initial) = map.get("initial").and_then(number) else {
                continue;
            };
            saw = true;
            upsert_value(rules, "settings", id, TypedValue::Number(initial));
        }
    }
    if let Some(rules_obj) = source.get("rules").and_then(Value::as_object) {
        for (key, value) in rules_obj {
            if !atom(key) {
                continue;
            }
            let initial = if let Some(n) = number(value) {
                TypedValue::Number(n)
            } else if let Some(flag) = value.as_bool() {
                TypedValue::Switch(flag)
            } else {
                continue;
            };
            saw = true;
            upsert_value(rules, "settings", key, initial);
        }
    }
    if saw {
        ensure_owner(rules, "settings", Scope::Global);
    }
}

fn fold_characters(source: &Value, rules: &mut Rules) {
    let sheet = source.get("character").and_then(Value::as_object);
    let sheet_fields = sheet
        .and_then(|sheet| sheet.get("fields"))
        .and_then(Value::as_array);
    let sheet_tracks = sheet
        .and_then(|sheet| sheet.get("tracks"))
        .and_then(Value::as_array);
    let characters = source
        .get("characters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if characters.is_empty() {
        if let Some(rows) = sheet_fields {
            ensure_owner(rules, "sheet", Scope::Character);
            for row in rows {
                let Some(map) = row.as_object() else {
                    continue;
                };
                if map
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|ty| ty != "number")
                {
                    continue;
                }
                let Some(id) = text(map, "id").filter(|id| atom(id)) else {
                    continue;
                };
                let initial = map.get("initial").and_then(number).unwrap_or(0);
                upsert_field(rules, "sheet", id, initial);
            }
        }
        return;
    }
    let mut sheet_ids = BTreeSet::new();
    for row in sheet_fields
        .into_iter()
        .flatten()
        .chain(sheet_tracks.into_iter().flatten())
    {
        if let Some(id) = row.get("id").and_then(Value::as_str) {
            sheet_ids.insert(id.to_string());
        }
    }
    for character in &characters {
        let Some(map) = character.as_object() else {
            continue;
        };
        let Some(who) = text(map, "id").filter(|id| atom(id)) else {
            continue;
        };
        ensure_owner(rules, who, Scope::Character);
        if let Some(rows) = sheet_fields {
            for row in rows {
                let Some(field) = row.as_object() else {
                    continue;
                };
                if field
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|ty| ty != "number")
                {
                    continue;
                }
                let Some(id) = text(field, "id").filter(|id| atom(id)) else {
                    continue;
                };
                let initial = map
                    .get(id)
                    .and_then(number)
                    .or_else(|| field.get("initial").and_then(number))
                    .unwrap_or(0);
                upsert_field(rules, who, id, initial);
            }
        }
        if let Some(rows) = sheet_tracks {
            for row in rows {
                let Some(track) = row.as_object() else {
                    continue;
                };
                let Some(id) = text(track, "id").filter(|id| atom(id)) else {
                    continue;
                };
                let initial = map
                    .get(id)
                    .and_then(number)
                    .or_else(|| track.get("initial").and_then(number))
                    .unwrap_or(0);
                let min = track.get("min").and_then(number).unwrap_or(0);
                let max = track.get("max").and_then(number).unwrap_or(initial);
                upsert_balance(&mut rules.tracks, who, id, initial, min, max);
            }
        }
        for (key, value) in map {
            if sheet_ids.contains(key)
                || matches!(key.as_str(), "id" | "name" | "traits" | "gear" | "fields")
            {
                continue;
            }
            let Some(initial) = number(value) else {
                continue;
            };
            if atom(key) {
                upsert_field(rules, who, key, initial);
            }
        }
        if let Some(rows) = map.get("fields").and_then(Value::as_array) {
            for row in rows {
                let Some(field) = row.as_object() else {
                    continue;
                };
                if field
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(|ty| ty != "number")
                {
                    continue;
                }
                let Some(id) = text(field, "id").filter(|id| atom(id)) else {
                    continue;
                };
                let initial = field.get("initial").and_then(number).unwrap_or(0);
                upsert_field(rules, who, id, initial);
            }
        }
    }
}

fn cost_of(cost: Option<&Value>) -> Result<(String, i64), &'static str> {
    match cost {
        Some(Value::String(text)) if !text.trim().is_empty() => {
            Err("a prose cost is not an evaluator")
        }
        Some(Value::Object(cost)) => {
            let resource = text(cost, "resource").unwrap_or("");
            let amount = cost.get("amount").and_then(number);
            match amount {
                Some(amount) if atom(resource) && amount >= 1 => Ok((resource.to_string(), amount)),
                _ => Err("a cost is a resource and a positive amount"),
            }
        }
        Some(_) => Err("a play names its cost"),
        _ => Err("a cost is a resource and a positive amount"),
    }
}

fn effect_amount(effect: Option<&Value>) -> Result<i64, &'static str> {
    let Some(effect) = effect.and_then(Value::as_object) else {
        return Err("unsupported effect");
    };
    if !effect.contains_key("operation") {
        return Err("unsupported effect");
    }
    let operation = effect
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or("");
    let target = text(effect, "target").is_some();
    let amount = effect.get("amount").and_then(number);
    let parameters = effect.get("parameters").is_none_or(Value::is_object);
    if operation.is_empty() || !target || !parameters {
        return Err("unsupported effect");
    }
    amount.ok_or("unsupported effect")
}

fn unique_procedure(rules: &Rules, base: &str) -> String {
    if !rules
        .procedures
        .iter()
        .any(|procedure| procedure.id == base)
    {
        return base.to_string();
    }
    let mut n = 2;
    loop {
        let candidate = format!("{base}-{n}");
        if !rules
            .procedures
            .iter()
            .any(|procedure| procedure.id == candidate)
        {
            return candidate;
        }
        n += 1;
    }
}

fn lower_play(
    rules: &mut Rules,
    item: &str,
    play: &Map<String, Value>,
    path: &str,
    faults: &mut Vec<Fault>,
) {
    let name = text(play, "name").unwrap_or("play");
    let (resource, cost) = match cost_of(play.get("cost")) {
        Ok(cost) => cost,
        Err(message) => {
            faults.push(fault(path, "INVALID", message));
            return;
        }
    };
    let amount = match effect_amount(play.get("effect")) {
        Ok(amount) => amount,
        Err(message) => {
            faults.push(fault(path, "INVALID", message));
            return;
        }
    };
    ensure_owner(rules, "table", Scope::Global);
    ensure_owner(rules, item, Scope::Object);
    upsert_balance(&mut rules.resources, "table", &resource, 0, 0, 99);
    let proc_id = unique_procedure(rules, &slug(&format!("{item}-{name}")));
    let pool = slug(&format!("{proc_id}-mark"));
    upsert_balance(
        &mut rules.resources,
        item,
        &pool,
        0,
        amount.min(0),
        amount.max(99),
    );
    let pool_key = format!("{item}.resource.{pool}");
    rules.procedures.push(Procedure {
        id: proc_id,
        owner: item.into(),
        access: Access::Player,
        automation_level: Automation::Automated,
        steps: vec![Step::Effect {
            effect: Effect::Adjust {
                account: pool_key,
                delta: Amount::Literal(amount),
            },
        }],
        costs: vec![Cost {
            account: format!("table.resource.{resource}"),
            amount: Amount::Literal(cost),
        }],
        available: None,
        target: None,
    });
}

fn each_kit_row(kit: &Value, kind: &str, visit: &mut impl FnMut(&str, &Map<String, Value>)) {
    let table = match kit.get(kind) {
        Some(Value::Object(table)) => Some(table),
        _ => kit
            .get("tables")
            .and_then(|tables| tables.get(kind))
            .and_then(Value::as_object),
    };
    let Some(table) = table else {
        return;
    };
    for (key, row) in table {
        let Some(row) = row.as_object() else {
            continue;
        };
        let ident = entry_id(row, key);
        if atom(&ident) {
            visit(&ident, row);
        }
    }
}

fn fold_kit(source: &Value, rules: &mut Rules, faults: &mut Vec<Fault>) {
    let Some(kit) = source.get("kit") else {
        return;
    };
    each_kit_row(kit, "items", &mut |ident, row| {
        if let Some(light) = row.get("light").and_then(number) {
            ensure_owner(rules, ident, Scope::Object);
            upsert_field(rules, ident, "light", light);
        }
    });
    each_kit_row(kit, "dice", &mut |ident, row| {
        let Some(sides) = row
            .get("sides")
            .and_then(number)
            .filter(|sides| *sides >= 1)
        else {
            return;
        };
        ensure_owner(rules, "kit", Scope::Object);
        let faces = (1..=sides)
            .map(|value| Face {
                value: FaceValue::Number(value),
                weight: 1,
            })
            .collect();
        if rules
            .dice
            .iter()
            .any(|die| die.owner == "kit" && die.id == ident)
        {
            return;
        }
        rules.dice.push(Die {
            id: ident.into(),
            owner: "kit".into(),
            faces,
        });
    });
    for kind in ["items", "cards", "tokens", "dice", "enemies"] {
        each_kit_row(kit, kind, &mut |ident, row| {
            for source_name in ["abilities", "plays"] {
                let Some(plays) = row.get(source_name).and_then(Value::as_array) else {
                    continue;
                };
                for play in plays {
                    let Some(play) = play.as_object() else {
                        continue;
                    };
                    lower_play(
                        rules,
                        ident,
                        play,
                        &format!("kit.{kind}.{ident}.{source_name}"),
                        faults,
                    );
                }
            }
        });
    }
}

fn place_rows(world: &Map<String, Value>) -> Vec<(String, Map<String, Value>)> {
    let Some(places) = world.get("places").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for (key, row) in places {
        let Some(row) = row.as_object() else {
            continue;
        };
        let ident = entry_id(row, key);
        if atom(&ident) {
            rows.push((ident, row.clone()));
        }
    }
    rows
}

fn coverage_faults(table: &Map<String, Value>, path: &str) -> Vec<Fault> {
    let Some(low) = table.get("min").and_then(number) else {
        return Vec::new();
    };
    let Some(high) = table.get("max").and_then(number) else {
        return Vec::new();
    };
    let rows: Vec<&Map<String, Value>> = table
        .get("rows")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_object)
        .collect();
    let mut faults = Vec::new();
    let mut intervals = Vec::new();
    for row in &rows {
        let name = text(row, "name").unwrap_or("row");
        let Some(start) = row.get("min").and_then(number) else {
            continue;
        };
        let Some(end) = row.get("max").and_then(number) else {
            continue;
        };
        if start > end {
            faults.push(fault(
                &format!("{path}.{name}"),
                "COVERAGE",
                format!("reversed coverage {start}–{end}"),
            ));
            continue;
        }
        if start < low || end > high {
            faults.push(fault(
                &format!("{path}.{name}"),
                "COVERAGE",
                format!("{name} is outside {low}–{high}"),
            ));
        }
        intervals.push((start, end, name));
    }
    intervals.sort_by_key(|(start, _, _)| *start);
    for pair in intervals.windows(2) {
        let (_, end, name) = pair[0];
        let (next, _, other) = pair[1];
        if next <= end {
            faults.push(fault(
                path,
                "COVERAGE",
                format!("overlapping coverage {name} and {other}"),
            ));
        }
    }
    let mut cursor = low;
    for (start, end, _) in &intervals {
        if *start > cursor {
            faults.push(fault(
                path,
                "COVERAGE",
                format!("missing coverage {cursor}–{}", start - 1),
            ));
        }
        cursor = cursor.max(end + 1);
    }
    if cursor <= high {
        faults.push(fault(
            path,
            "COVERAGE",
            format!("missing coverage {cursor}–{high}"),
        ));
    }
    for row in &rows {
        let consumer = text(row, "consumer").or_else(|| text(row, "output"));
        if consumer.is_none() {
            let name = text(row, "name").unwrap_or("row");
            faults.push(fault(
                &format!("{path}.{name}"),
                "MISSING_REFERENCE",
                "every band needs a consumer",
            ));
        }
    }
    faults
}

fn fold_world(source: &Value, rules: &mut Rules, faults: &mut Vec<Fault>) {
    let Some(world) = source.get("world").and_then(Value::as_object) else {
        return;
    };
    ensure_owner(rules, "world", Scope::Location);
    if let Some(climates) = world.get("climates").and_then(Value::as_object) {
        for (climate_id, row) in climates {
            if !atom(climate_id) {
                continue;
            }
            let Some(row) = row.as_object() else {
                continue;
            };
            ensure_owner(rules, climate_id, Scope::Location);
            for field in ["severity", "vision", "sanity"] {
                if let Some(value) = row.get(field).and_then(number) {
                    upsert_field(rules, climate_id, field, value);
                }
            }
            if !rules
                .climates
                .iter()
                .any(|climate| climate.owner == *climate_id && climate.id == *climate_id)
            {
                rules.climates.push(Climate {
                    id: climate_id.clone(),
                    owner: climate_id.clone(),
                    modifiers: Vec::new(),
                });
            }
        }
    }
    let places = place_rows(world);
    for (ident, _) in &places {
        if !rules
            .places
            .iter()
            .any(|place| place.owner == "world" && place.id == *ident)
        {
            rules.places.push(Place {
                id: ident.clone(),
                owner: "world".into(),
                on_enter: Vec::new(),
            });
        }
    }
    let known: BTreeSet<&str> = places.iter().map(|(ident, _)| ident.as_str()).collect();
    for (ident, row) in &places {
        let Some(links) = row.get("connections").and_then(Value::as_array) else {
            continue;
        };
        for edge in links {
            let to = edge
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .or_else(|| edge.get("to").and_then(Value::as_str).map(str::trim))
                .unwrap_or("");
            if !atom(to) || !known.contains(to) {
                faults.push(fault(
                    &format!("world.places.{ident}"),
                    "MISSING_REFERENCE",
                    format!("{ident} connects to {to}"),
                ));
                continue;
            }
            let id = slug(&format!("{ident}-{to}"));
            if rules
                .connections
                .iter()
                .any(|connection| connection.id == id)
            {
                continue;
            }
            rules.connections.push(Connection {
                id,
                owner: "world".into(),
                from: format!("world.place.{ident}"),
                to: format!("world.place.{to}"),
                costs: Vec::new(),
            });
        }
    }
    if let Some(conditions) = world.get("conditions").and_then(Value::as_object) {
        for (key, row) in conditions {
            let Some(row) = row.as_object() else {
                continue;
            };
            let ident = entry_id(row, key);
            if !atom(&ident) {
                continue;
            }
            ensure_owner(rules, &ident, Scope::Global);
            let turns = row.get("turns").and_then(number).unwrap_or(1).max(1) as u32;
            let mut modifiers = Vec::new();
            if let Some(delta) = row.get("modifier").and_then(number) {
                upsert_field(rules, &ident, "mod", 0);
                modifiers.push(Modifier {
                    target: format!("{ident}.field.mod"),
                    delta: Amount::Literal(delta),
                });
            }
            if rules
                .conditions
                .iter()
                .any(|condition| condition.owner == ident && condition.id == ident)
            {
                continue;
            }
            rules.conditions.push(Condition {
                id: ident.clone(),
                owner: ident,
                modifiers,
                turns,
            });
        }
    }
    if let Some(clocks) = world.get("clocks").and_then(Value::as_object) {
        for (key, row) in clocks {
            let Some(row) = row.as_object() else {
                continue;
            };
            let ident = entry_id(row, key);
            if !atom(&ident) {
                continue;
            }
            let initial = row.get("initial").and_then(number).unwrap_or(0);
            let max = row.get("max").and_then(number).unwrap_or(initial);
            if max < 1 {
                faults.push(fault(
                    &format!("world.clocks.{ident}"),
                    "EMPTY_CLOCK",
                    "a clock needs a segment",
                ));
                continue;
            }
            upsert_balance(&mut rules.tracks, "world", &ident, initial, 0, max);
            if rules
                .clocks
                .iter()
                .any(|clock| clock.owner == "world" && clock.id == ident)
            {
                continue;
            }
            rules.clocks.push(Clock {
                id: ident,
                owner: "world".into(),
                segments: max as u32,
                complete: Vec::new(),
            });
        }
    }
    let tables = match world.get("tables") {
        Some(Value::Array(rows)) => rows.iter().filter_map(Value::as_object).collect(),
        Some(Value::Object(map)) => map.values().filter_map(Value::as_object).collect(),
        _ => Vec::new(),
    };
    for table in tables {
        let ident = entry_id(table, "table");
        let path = format!("world.tables.{ident}");
        let found = coverage_faults(table, &path);
        if !found.is_empty() {
            faults.extend(found);
            continue;
        }
        if !atom(&ident) {
            continue;
        }
        let low = table.get("min").and_then(number).unwrap_or(0);
        let high = table.get("max").and_then(number).unwrap_or(low);
        let mut bands = Vec::new();
        for row in table
            .get("rows")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(row) = row.as_object() else {
                continue;
            };
            let Some(start) = row.get("min").and_then(number) else {
                continue;
            };
            let Some(end) = row.get("max").and_then(number) else {
                continue;
            };
            let result = text(row, "consumer")
                .or_else(|| text(row, "output"))
                .unwrap_or("result");
            bands.push(Band {
                low: start,
                high: end,
                result: TypedValue::Text(result.into()),
            });
        }
        bands.sort_by_key(|band| band.low);
        if rules
            .tables
            .iter()
            .any(|table| table.owner == "world" && table.id == ident)
        {
            continue;
        }
        rules.tables.push(Table {
            id: ident,
            owner: "world".into(),
            min: low,
            max: high,
            rows: bands,
        });
    }
}

const PLAYED_CONTROLS: &[&str] = &["actions", "authored_actions"];

fn zones_show_actions(zones: &Map<String, Value>) -> bool {
    PLAYED_CONTROLS.iter().copied().any(|control| {
        zones.iter().any(|(zone, items)| {
            zone != "off"
                && items
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(|item| item.as_str() == Some(control)))
        })
    })
}

/// Bind player procedures to the layout faces that show them.
///
/// The procedure importer still records a synthetic `actor` seat. Once a
/// layout is present, that seat is not the one play uses.
fn publish_played_seats(source: &Value, ruleset: &mut Ruleset) -> Vec<Fault> {
    let mut faults = Vec::new();
    let Some(layout) = source.get("layout").and_then(Value::as_object) else {
        return faults;
    };
    if layout.is_empty() {
        return faults;
    }
    let mut played = Vec::new();
    for (face, zones) in layout {
        if !atom(face) {
            continue;
        }
        let Some(zones) = zones.as_object() else {
            faults.push(fault(
                &format!("/layout/{face}"),
                "INVALID",
                "A seat layout lists the controls in each zone",
            ));
            continue;
        };
        if face != "gm" && zones_show_actions(zones) {
            played.push(face.clone());
        }
    }
    if !faults.is_empty() {
        return faults;
    }
    ruleset
        .rules
        .actions
        .retain(|action| action.seat != "actor.seat.player");
    played.sort();
    let mut procedures: Vec<(String, String)> = ruleset
        .rules
        .procedures
        .iter()
        .filter(|procedure| procedure.access == Access::Player)
        .map(|procedure| {
            (
                procedure.id.clone(),
                format!("{}.procedure.{}", procedure.owner, procedure.id),
            )
        })
        .collect();
    procedures.sort();
    for face in &played {
        let seat = format!("table.seat.{face}");
        let mut bindings = Vec::new();
        for (id, procedure) in &procedures {
            let action_id = format!("{face}-{id}");
            if !ruleset
                .rules
                .actions
                .iter()
                .any(|action| action.owner == "table" && action.id == action_id)
            {
                ruleset.rules.actions.push(Action {
                    owner: "table".into(),
                    id: action_id.clone(),
                    procedure: procedure.clone(),
                    seat: seat.clone(),
                });
            }
            bindings.push(format!("table.action.{action_id}"));
        }
        if !bindings.is_empty()
            && !ruleset
                .presentation
                .panels
                .iter()
                .any(|panel| panel.seat == seat)
        {
            ruleset.presentation.panels.push(Panel { seat, bindings });
        }
    }
    faults
}

fn fold_seats(source: &Value, rules: &mut Rules) {
    let Some(layout) = source.get("layout").and_then(Value::as_object) else {
        return;
    };
    ensure_owner(rules, "table", Scope::Global);
    for key in layout.keys() {
        if !atom(key)
            || rules
                .seats
                .iter()
                .any(|seat| seat.owner == "table" && seat.id == *key)
        {
            continue;
        }
        let role = if key == "gm" {
            Access::Gm
        } else {
            Access::Player
        };
        rules.seats.push(Seat {
            id: key.clone(),
            owner: "table".into(),
            role,
        });
    }
}

fn fold_book(source: &Value, ruleset: &mut Ruleset) {
    let Some(notes) = source.pointer("/book/advice").and_then(Value::as_array) else {
        return;
    };
    for note in notes {
        let Some(note) = note.as_object() else {
            continue;
        };
        if let Some(text) = text(note, "text") {
            ruleset.presentation.advice.push(text.to_string());
        }
        let Some(rule) = text(note, "rule").filter(|rule| atom(rule)) else {
            continue;
        };
        let entry = text(note, "id").filter(|id| atom(id)).unwrap_or(rule);
        // A book with no procedures still keeps the link the note named.
        // A book that has procedures only links a rule that is one of them.
        let procedure_key = if let Some(procedure) = ruleset
            .rules
            .procedures
            .iter()
            .find(|procedure| procedure.id == rule)
        {
            format!("{}.procedure.{}", procedure.owner, procedure.id)
        } else if ruleset.rules.procedures.is_empty() {
            format!("actor.procedure.{rule}")
        } else {
            continue;
        };
        if !ruleset
            .rules
            .book_entries
            .iter()
            .any(|item| item.chapter == "book" && item.id == entry)
        {
            ruleset.rules.book_entries.push(BookEntry {
                chapter: "book".into(),
                id: entry.into(),
            });
        }
        ruleset.rules.book_links.push(BookLink {
            procedure: procedure_key,
            chapter: "book".into(),
            entry: entry.into(),
        });
    }
}

fn definition_count(index: &BTreeMap<String, String>) -> usize {
    index
        .values()
        .filter(|path| {
            [
                "/fields/",
                "/values/",
                "/resources/",
                "/tracks/",
                "/places/",
                "/connections/",
                "/climates/",
                "/conditions/",
                "/clocks/",
                "/tables/",
                "/dice/",
                "/seats/",
                "/templates/",
            ]
            .iter()
            .any(|needle| path.contains(needle))
        })
        .count()
}

fn action_list(ruleset: &Ruleset, report: &Report) -> Vec<Value> {
    let mut actions = Vec::new();
    let mut seen = BTreeSet::new();
    for keys in report.actions.values() {
        for key in keys {
            let action = ruleset
                .rules
                .actions
                .iter()
                .find(|action| format!("{}.action.{}", action.owner, action.id) == *key);
            let procedure = action.map(|action| action.procedure.as_str());
            let id = procedure
                .and_then(|name| name.rsplit('.').next())
                .unwrap_or_else(|| key.rsplit('.').next().unwrap_or(key));
            if !seen.insert(id.to_string()) {
                continue;
            }
            let label = procedure
                .and_then(|name| ruleset.presentation.labels.get(name))
                .cloned()
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| id.to_string());
            actions.push(json!({"id": id, "label": label}));
        }
    }
    actions
}

/// Compile the editable document. `ok` is false when a diagnostic was raised,
/// and the draft still carries every definition that could be read.
pub fn compile_bundle(source: &Value) -> Value {
    let mut faults = Vec::new();
    let mut ruleset = blank(source);
    let mut procedure_document = None;
    if has_procedures(source) {
        match migration::import_checks(source) {
            Ok(imported)
                if imported.get("scope").and_then(Value::as_str) == Some("procedure_document") =>
            {
                procedure_document = imported.get("document").cloned();
            }
            Ok(imported) => match serde_json::from_value(imported["draft"].clone()) {
                Ok(draft) => ruleset = draft,
                Err(error) => faults.push(fault("/procedures", "INVALID", error.to_string())),
            },
            Err(message) => push_import_error(&mut faults, message),
        }
    }
    fold_values(source, &mut ruleset.rules);
    fold_characters(source, &mut ruleset.rules);
    fold_kit(source, &mut ruleset.rules, &mut faults);
    fold_world(source, &mut ruleset.rules, &mut faults);
    fold_seats(source, &mut ruleset.rules);
    faults.extend(publish_played_seats(source, &mut ruleset));
    fold_book(source, &mut ruleset);
    if !faults.is_empty() {
        return json!({
            "ok": false,
            "diagnostics": faults,
            "draft": ruleset,
            "report": Value::Null,
            "actions": [],
            "counts": {"procedures": 0, "values": 0},
        });
    }
    if let Some(document) = procedure_document {
        let mut diagnosed = crate::procedure_diagnose::diagnose(&document);
        diagnosed.extend(crate::procedure_diagnose::unplayable(&document));
        if !diagnosed.is_empty() {
            return json!({
                "ok": false,
                "diagnostics": diagnosed.iter().map(|row| json!({
                    "path": row.path,
                    "code": "INVALID",
                    "message": row.message,
                })).collect::<Vec<_>>(),
                "draft": ruleset,
                "report": Value::Null,
                "actions": [],
                "counts": {"procedures": 0, "values": 0},
            });
        }
        return procedure_bundle(source, &document, ruleset);
    }
    let report = compile(&ruleset);
    let ok = report.diagnostics.is_empty();
    let procedures = report
        .index
        .values()
        .filter(|path| path.contains("/procedures/"))
        .count();
    let values = definition_count(&report.index);
    let actions = if ok {
        action_list(&ruleset, &report)
    } else {
        Vec::new()
    };
    json!({
        "ok": ok,
        "diagnostics": report.diagnostics,
        "draft": ruleset,
        "report": report,
        "actions": actions,
        "counts": {"procedures": procedures, "values": values},
    })
}

/// A procedure document the pin runs is the plan. The narrow importer is not
/// asked to translate fields that executor already reads.
fn procedure_bundle(_source: &Value, document: &Value, ruleset: Ruleset) -> Value {
    let procedures = document
        .get("procedures")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    let mut values = 0;
    for key in [
        "values",
        "resources",
        "tracks",
        "conditions",
        "instruments",
        "facts",
        "zones",
        "cards",
        "dice",
    ] {
        values += document
            .get(key)
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
    }
    let actions: Vec<Value> = document
        .get("procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("player_action").and_then(Value::as_bool) != Some(false))
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?.to_string();
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(id.as_str())
                .to_string();
            Some(json!({"id": id, "label": label}))
        })
        .collect();
    json!({
        "ok": true,
        "diagnostics": [],
        "draft": ruleset,
        "report": Value::Null,
        "actions": actions,
        "counts": {"procedures": procedures, "values": values},
        "scope": "procedure_document",
        "document": document,
    })
}

fn automation_name(level: Automation) -> &'static str {
    match level {
        Automation::Manual => "manual",
        Automation::Assisted => "assisted",
        Automation::Adjudicated => "adjudicated",
        Automation::Automated => "automated",
    }
}

fn qualified(owner: &str, id: &str) -> String {
    format!("{owner}.{id}")
}

/// `owner.kind.local` becomes the host id `owner.local`. The kind says whether
/// the host step spends a resource or advances a track.
fn hosted_balance(account: &str) -> Option<(&'static str, String)> {
    let mut parts = account.split('.');
    let owner = parts.next().filter(|text| !text.is_empty())?;
    let kind = parts.next()?;
    let id = parts.next().filter(|text| !text.is_empty())?;
    if parts.next().is_some() {
        return None;
    }
    let kind = match kind {
        "resource" => "resource",
        "track" => "track",
        _ => return None,
    };
    Some((kind, qualified(owner, id)))
}

fn procedure_label(ruleset: &Ruleset, procedure: &Procedure) -> String {
    let key = format!("{}.procedure.{}", procedure.owner, procedure.id);
    ruleset
        .presentation
        .labels
        .get(&key)
        .filter(|label| !label.is_empty())
        .cloned()
        .unwrap_or_else(|| procedure.id.clone())
}

fn lower_number(path: &str, amount: &Amount) -> Result<Value, Fault> {
    match amount {
        Amount::Literal(n) => Ok(json!({"lit":n})),
        Amount::Read {
            read: key,
            reading,
            at,
        } => {
            if let Some(id) = key.strip_prefix("aim.zone.") {
                let mut node = json!({"ref": format!("aim.zone.{id}")});
                if let Some(reading) = reading {
                    node["reading"] = json!(reading);
                }
                if let Some(at) = at {
                    node["at"] = if at.is_object() {
                        at.as_ref().clone()
                    } else {
                        json!({"lit": at.as_ref()})
                    };
                }
                return Ok(node);
            }
            let parts = key.split('.').collect::<Vec<_>>();
            let [owner, kind, id] = parts.as_slice() else {
                return Err(fault(path, "INVALID_REFERENCE", key.clone()));
            };
            let prefix = match *kind {
                "value" => "value",
                "field" | "resource" => "resource",
                "track" => "track",
                "zone" => "zone",
                "card" => "card",
                _ => return Err(fault(path, "NOT_EXECUTABLE", key.clone())),
            };
            let reference = if matches!(*kind, "zone" | "card") {
                format!("{prefix}.{id}")
            } else {
                format!("{prefix}.{owner}.{id}")
            };
            let mut node = json!({"ref": reference});
            if let Some(reading) = reading {
                node["reading"] = json!(reading);
            }
            if let Some(at) = at {
                node["at"] = if at.is_object() {
                    at.as_ref().clone()
                } else {
                    json!({"lit": at.as_ref()})
                };
            }
            Ok(node)
        }
    }
}

fn lower_guard(path: &str, guard: &Guard) -> Result<Value, Fault> {
    match guard {
        Guard::Compare { op, left, right } => Ok(json!({
            "calc":op, "of":[lower_number(path, left)?, lower_number(path, right)?]
        })),
        Guard::All { of } => {
            let parts = of
                .iter()
                .enumerate()
                .map(|(index, guard)| lower_guard(&format!("{path}/of/{index}"), guard))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(json!({"all":parts}))
        }
        Guard::After { procedure } => {
            let (_, id) = procedure
                .split_once(".procedure.")
                .ok_or_else(|| fault(path, "INVALID_REFERENCE", procedure.clone()))?;
            Ok(json!({"after":id}))
        }
        // Owner-scoped knowledge needs a proven scenario mapping. Dropping the
        // owner or the predicate here would expose an action to the wrong seat.
        Guard::Fact { .. } => Err(fault(
            path,
            "NOT_EXECUTABLE",
            "Bind this fact to a scenario before publication",
        )),
    }
}

fn lower_effect(path: &str, effect: &Effect) -> Result<Value, Fault> {
    match effect {
        Effect::Assign { account, value } => {
            let Some(("resource", id)) = hosted_balance(account) else {
                return Err(fault(
                    path,
                    "NOT_EXECUTABLE",
                    format!("unknown resource {account}"),
                ));
            };
            Ok(json!({"op":"adjust","resource":id,"set":lower_number(path,value)?}))
        }
        Effect::Call { procedure } => {
            let Some((_, id)) = procedure.split_once(".procedure.") else {
                return Err(fault(path, "NOT_EXECUTABLE", "select a helper procedure"));
            };
            Ok(json!({"op":"call","procedure":id,"inputs":{}}))
        }
        Effect::AdjustOther { account, delta } => {
            let Some((kind, id)) = hosted_balance(account) else {
                return Err(fault(
                    path,
                    "NOT_EXECUTABLE",
                    format!("unknown balance {account}"),
                ));
            };
            let op = if kind == "resource" {
                "adjust"
            } else {
                "advance"
            };
            Ok(json!({"op":op,(kind):id,"target":"other","amount":{"lit":delta}}))
        }
        Effect::Adjust { account, delta } => {
            let Amount::Literal(amount) = delta else {
                return Err(fault(
                    path,
                    "NOT_EXECUTABLE",
                    "a host adjustment reads a stored amount",
                ));
            };
            let Some((kind, id)) = hosted_balance(account) else {
                return Err(fault(
                    path,
                    "NOT_EXECUTABLE",
                    format!("unknown account {account}"),
                ));
            };
            if kind == "track" {
                Ok(json!({"op": "advance", "track": id, "amount": {"lit": amount}}))
            } else {
                Ok(json!({"op": "adjust", "resource": id, "amount": {"lit": amount}}))
            }
        }
        Effect::Move { card, from, to } => {
            let zone = |key: &str| {
                key.rsplit_once(".zone.")
                    .map(|(_, id)| id.to_string())
                    .unwrap_or_else(|| key.to_string())
            };
            Ok(json!({"op":"move","card":card,"from":zone(from),"to":zone(to)}))
        }
        _ => Err(fault(
            path,
            "NOT_EXECUTABLE",
            "this effect is not on the host plan",
        )),
    }
}

/// Live play names a seat by the character the table seated. Authoring names
/// the same person as `owner.seat.player`.
fn seat_actor(path: &str, seat: &str) -> Result<String, Fault> {
    seat.split_once(".seat.")
        .map(|(owner, _)| owner.to_string())
        .filter(|owner| !owner.is_empty())
        .ok_or_else(|| fault(path, "INVALID_REFERENCE", seat.to_string()))
}

fn lower_choice(
    path: &str,
    index: usize,
    seat: &str,
    prompt: &str,
    options: &[ChoiceOption],
    participants: &[String],
) -> Result<Vec<Value>, Fault> {
    let capture = format!("choice_{index}");
    seat_actor(path, seat)?;
    let mut row = json!({
        "op": "choice",
        "as": capture,
        "prompt": prompt,
        "options": options
            .iter()
            .map(|option| json!({"id": option.id, "label": option.label}))
            .collect::<Vec<_>>(),
    });
    if participants.len() >= 2 {
        let seats = participants
            .iter()
            .map(|who| seat_actor(path, who))
            .collect::<Result<Vec<_>, _>>()?;
        row["participants"] = json!(seats);
        return Ok(vec![row]);
    }
    let mut steps = vec![row];
    let mut applied = false;
    for option in options {
        if option.effects.is_empty() {
            continue;
        }
        let then = option
            .effects
            .iter()
            .map(|effect| lower_effect(path, effect))
            .collect::<Result<Vec<_>, _>>()?;
        steps.push(json!({
            "op": "branch",
            "when": {"calc": "eq", "of": [{"ref": capture}, {"lit": option.id}]},
            "then": then,
            "else": [],
        }));
        applied = true;
    }
    if applied {
        steps.push(json!({"op": "commit"}));
    }
    Ok(steps)
}

fn window_kind(window: Window) -> Option<&'static str> {
    match window {
        Window::Before => Some("before"),
        Window::After => Some("after"),
        Window::Reaction => Some("reaction"),
        Window::Action => None,
    }
}

fn window_prompt(kind: &str, optional: bool) -> &'static str {
    match kind {
        "before" => "Play before this step or pass.",
        "after" => "Play after this step or pass.",
        "reaction" if optional => "Play a reaction or pass.",
        "reaction" => "Play a reaction.",
        _ => "Play or pass.",
    }
}

fn ability_id(ability: &str) -> Option<&str> {
    ability.rsplit_once(".ability.").map(|(_, id)| id)
}

fn find_ability<'a>(rules: &'a Rules, key: &str) -> Option<&'a Ability> {
    let (template, name) = key.rsplit_once(".ability.")?;
    rules
        .templates
        .iter()
        .find(|row| format!("{}.template.{}", row.owner, row.id) == template)
        .and_then(|row| row.abilities.iter().find(|ability| ability.id == name))
}

fn lower_window(path: &str, ability: &str, window: Window, optional: bool) -> Result<Value, Fault> {
    let Some(kind) = window_kind(window) else {
        return Err(fault(
            path,
            "NOT_EXECUTABLE",
            "this step is not on the host plan",
        ));
    };
    let procedure = ability_id(ability).ok_or_else(|| {
        fault(
            path,
            "INVALID_REFERENCE",
            "a window names the procedure it plays",
        )
    })?;
    let optional = if matches!(kind, "before" | "after") {
        true
    } else {
        optional
    };
    Ok(json!({
        "op": "wait",
        "kind": kind,
        "procedure": procedure,
        "optional": optional,
        "prompt": window_prompt(kind, optional),
    }))
}

fn lower_ability_cost(path: &str, cost: &Cost) -> Result<Value, Fault> {
    let Amount::Literal(amount) = cost.amount else {
        return Err(fault(
            path,
            "NOT_EXECUTABLE",
            "a host cost reads a stored amount",
        ));
    };
    if amount < 1 {
        return Err(fault(path, "NOT_EXECUTABLE", "a cost is a positive amount"));
    }
    let Some((kind, id)) = hosted_balance(&cost.account) else {
        return Err(fault(
            path,
            "NOT_EXECUTABLE",
            format!("unknown account {}", cost.account),
        ));
    };
    if kind != "resource" {
        return Err(fault(
            path,
            "NOT_EXECUTABLE",
            "a host cost spends a resource",
        ));
    }
    Ok(json!({"resource": id, "amount": amount}))
}

fn publish_window_procedures(
    ruleset: &Ruleset,
    procedures: &mut Vec<Value>,
) -> Result<(), Vec<Fault>> {
    let mut needed = BTreeMap::new();
    for procedure in &ruleset.rules.procedures {
        for (index, step) in procedure.steps.iter().enumerate() {
            let Step::Invoke {
                ability, window, ..
            } = step
            else {
                continue;
            };
            if window_kind(*window).is_none() {
                continue;
            }
            let path = format!("/rules/procedures/{}/steps/{index}", procedure.id);
            let Some(id) = ability_id(ability) else {
                return Err(vec![fault(
                    &path,
                    "INVALID_REFERENCE",
                    "a window names the procedure it plays",
                )]);
            };
            needed
                .entry(id.to_string())
                .or_insert((ability.clone(), path));
        }
    }
    let mut faults = Vec::new();
    for (id, (ability, path)) in needed {
        if procedures
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
        {
            continue;
        }
        let Some(found) = find_ability(&ruleset.rules, &ability) else {
            faults.push(fault(
                &path,
                "INVALID_REFERENCE",
                format!("missing ability {ability}"),
            ));
            continue;
        };
        let mut steps = Vec::new();
        for effect in &found.effects {
            match lower_effect(&path, effect) {
                Ok(step) => steps.push(step),
                Err(error) => faults.push(error),
            }
        }
        if steps.is_empty() {
            steps.push(json!({"op": "commit"}));
        }
        let mut costs = Vec::new();
        for cost in &found.costs {
            match lower_ability_cost(&path, cost) {
                Ok(row) => costs.push(row),
                Err(error) => faults.push(error),
            }
        }
        let label = ruleset
            .presentation
            .labels
            .get(&ability)
            .cloned()
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| id.clone());
        let mut row = json!({
            "id": id,
            "label": label,
            "player_action": false,
            "automation_level": "automated",
            "steps": steps,
        });
        if !costs.is_empty() {
            row["cost"] = Value::Array(costs);
        }
        procedures.push(row);
    }
    if faults.is_empty() {
        Ok(())
    } else {
        Err(faults)
    }
}

fn lower_step(procedure: &Procedure, index: usize, step: &Step) -> Result<Value, Fault> {
    let path = format!("/rules/procedures/{}/steps/{index}", procedure.id);
    match step {
        Step::Effect { effect } => lower_effect(&path, effect),
        _ => Err(fault(
            &path,
            "NOT_EXECUTABLE",
            "this step is not on the host plan",
        )),
    }
}

fn lower_cost(procedure: &Procedure, index: usize, cost: &Cost) -> Result<Value, Fault> {
    let path = format!("/rules/procedures/{}/costs/{index}", procedure.id);
    let Amount::Literal(amount) = cost.amount else {
        return Err(fault(
            &path,
            "NOT_EXECUTABLE",
            "a host cost reads a stored amount",
        ));
    };
    if amount < 1 {
        return Err(fault(
            &path,
            "NOT_EXECUTABLE",
            "a cost is a positive amount",
        ));
    }
    let Some((kind, id)) = hosted_balance(&cost.account) else {
        return Err(fault(
            &path,
            "NOT_EXECUTABLE",
            format!("unknown account {}", cost.account),
        ));
    };
    if kind != "resource" {
        return Err(fault(
            &path,
            "NOT_EXECUTABLE",
            "a host cost spends a resource",
        ));
    }
    Ok(json!({"resource": id, "amount": amount}))
}

fn lower_procedure(ruleset: &Ruleset, procedure: &Procedure) -> Result<Value, Fault> {
    let mut steps = Vec::new();
    for (index, step) in procedure.steps.iter().enumerate() {
        let path = format!("/rules/procedures/{}/steps/{index}", procedure.id);
        match step {
            Step::Check {
                die,
                against,
                capture,
                output,
                again,
            } => {
                let mut roll = json!({"op":"roll","as":capture,"count":{"lit":1},"instrument":die,
                    "against":lower_number(&path,against)?});
                if let Some(n) = again {
                    roll["again"] = json!(n);
                }
                steps.push(roll);
                steps.push(json!({"op":"set","name":output,"type":"boolean",
                    "value":{"calc":"gte","of":[{"read":capture,"reading":"margin"},{"lit":0}]}}));
            }
            Step::When { output, pass, fail } => {
                let lower = |effects: &[Effect]| {
                    effects
                        .iter()
                        .map(|effect| lower_effect(&path, effect))
                        .collect::<Result<Vec<_>, _>>()
                };
                steps.push(json!({"op":"branch","when":{"ref":output},"then":lower(pass)?,"else":lower(fail)?}));
            }
            Step::Choice {
                seat,
                prompt,
                options,
                participants,
            } => {
                steps.extend(lower_choice(
                    &path,
                    index,
                    seat,
                    prompt,
                    options,
                    participants,
                )?);
            }
            Step::Invoke {
                ability,
                window,
                optional,
            } => {
                steps.push(lower_window(&path, ability, *window, *optional)?);
            }
            Step::Diff { name, left, right } => {
                steps.push(json!({
                    "op":"compare",
                    "as": name,
                    "left": lower_number(&path, left)?,
                    "right": lower_number(&path, right)?,
                }));
            }
            Step::Hold { name, kind, value } => {
                steps.push(json!({"op":"set","name":name,"type":kind,"value":value}));
            }
            Step::WhenCalc { when, pass, fail } => {
                let lower = |effects: &[Effect]| {
                    effects
                        .iter()
                        .map(|effect| lower_effect(&path, effect))
                        .collect::<Result<Vec<_>, _>>()
                };
                steps.push(
                    json!({"op":"branch","when":when,"then":lower(pass)?,"else":lower(fail)?}),
                );
            }
            Step::Sum { die, capture } => {
                steps.push(json!({
                    "op":"roll",
                    "as": capture,
                    "count": {"lit": 1},
                    "instrument": die,
                    "mode": "sum",
                }));
            }
            _ => steps.push(lower_step(procedure, index, step)?),
        }
    }
    let mut costs = Vec::new();
    for (index, cost) in procedure.costs.iter().enumerate() {
        costs.push(lower_cost(procedure, index, cost)?);
    }
    let mut row = json!({
        "id": procedure.id,
        "label": procedure_label(ruleset, procedure),
        "player_action": matches!(procedure.access, Access::Player),
        "automation_level": automation_name(procedure.automation_level),
        "steps": steps,
    });
    let outputs = procedure
        .steps
        .iter()
        .filter_map(|step| match step {
            Step::Check { output, .. } => Some(json!({"name":output,"type":"boolean"})),
            Step::Diff { name, .. } => Some(json!({"name":name,"type":"number"})),
            Step::Hold { name, kind, .. } => Some(json!({"name":name,"type":kind})),
            _ => None,
        })
        .collect::<Vec<_>>();
    if !outputs.is_empty() {
        row["outputs"] = json!(outputs);
    }
    if let Some(guard) = &procedure.available {
        row["available"] = lower_guard(
            &format!("/rules/procedures/{}/available", procedure.id),
            guard,
        )?;
    }
    if !costs.is_empty() {
        row["cost"] = Value::Array(costs);
    }
    if let Some(target) = procedure.target {
        row["target"] = json!(target);
    }
    Ok(row)
}

fn copy_balance_policy(row: &mut Value, balance: &Balance) {
    row["type"] = json!("number");
    if let Some(visibility) = balance.visibility {
        row["visibility"] = json!(match visibility {
            Visibility::Public => "public",
            Visibility::Owner => "owner",
            Visibility::Gm => "gm",
        });
    }
    if let Some(missing) = balance.missing {
        row["missing"] = json!(match missing {
            MissingPolicy::Optional => "optional",
            MissingPolicy::Required => "required",
        });
    }
    if let Some(read) = balance.read {
        row["read"] = json!(match read {
            ReadWhen::Seed => "seed",
            ReadWhen::Execution => "execution",
            ReadWhen::Linked => "linked",
        });
    }
    if let Some(aside) = balance.aside {
        row["aside"] = json!(aside);
    }
    if let Some(each) = balance.each {
        row["each"] = json!(each);
    }
    if let Some(out_at) = balance.out_at {
        row["out_at"] = json!(out_at);
    }
}

fn push_resource(
    resources: &mut Vec<Value>,
    seen: &mut BTreeMap<String, i64>,
    balance: (&str, &str, i64, i64, i64),
    path: &str,
) -> Result<(), Fault> {
    let (owner, id, initial, min, max) = balance;
    let ident = qualified(owner, id);
    let min = min.min(initial);
    let max = max.max(initial);
    if let Some(previous) = seen.get(&ident) {
        if *previous != initial {
            return Err(fault(
                path,
                "DUPLICATE_ID",
                format!("{ident} already starts at {previous}"),
            ));
        }
        return Ok(());
    }
    seen.insert(ident.clone(), initial);
    resources.push(json!({
        "id": ident,
        "label": ident,
        "min": min,
        "max": max,
        "initial": initial,
        "owner": "shared",
    }));
    Ok(())
}

pub(crate) fn lower_host(ruleset: &Ruleset) -> Option<Value> {
    host_document(ruleset).ok()
}

// The v1 host continues after a refused helper. Only publish calls that
// cannot independently require payment, admission or human approval.
fn check_host_calls<'a>(
    rules: &'a Rules,
    procedure: &'a Procedure,
    path: &mut Vec<&'a str>,
    checked: &mut BTreeSet<(&'a str, usize)>,
) -> Result<(), Vec<Fault>> {
    let error = |reason| {
        vec![fault(
            &format!("/rules/procedures/{}/steps", procedure.id),
            "NOT_EXECUTABLE",
            reason,
        )]
    };
    if path.len() >= 8 || path.contains(&procedure.id.as_str()) {
        return Err(error("Use an acyclic chain of at most eight procedures"));
    }
    if checked.contains(&(procedure.id.as_str(), path.len())) {
        return Ok(());
    }
    path.push(&procedure.id);
    let mut calls = BTreeSet::new();
    for step in &procedure.steps {
        match step {
            Step::Effect {
                effect: Effect::Call { procedure },
            } => {
                calls.insert(procedure);
            }
            Step::When { pass, fail, .. } | Step::WhenCalc { pass, fail, .. } => {
                for effect in pass.iter().chain(fail) {
                    if let Effect::Call { procedure } = effect {
                        calls.insert(procedure);
                    }
                }
            }
            _ => {}
        }
    }
    for key in calls {
        let Some(helper) = rules
            .procedures
            .iter()
            .find(|p| format!("{}.procedure.{}", p.owner, p.id) == *key)
        else {
            return Err(error("Select an existing helper"));
        };
        if helper.access != Access::Helper
            || helper.owner != procedure.owner
            || !helper.costs.is_empty()
            || helper.available.is_some()
            || helper.automation_level != Automation::Automated
        {
            return Err(error(
                "Select an automated helper with the same owner and no cost or availability guard",
            ));
        }
        check_host_calls(rules, helper, path, checked)?;
    }
    path.pop();
    checked.insert((&procedure.id, path.len()));
    Ok(())
}

fn host_document(ruleset: &Ruleset) -> Result<Value, Vec<Fault>> {
    let rules = &ruleset.rules;
    if rules.procedures.is_empty() {
        return Err(vec![fault(
            "/rules/procedures",
            "INVALID",
            "a ruleset needs a procedure",
        )]);
    }
    let mut seen_procedures = BTreeSet::new();
    for procedure in &rules.procedures {
        if !seen_procedures.insert(procedure.id.as_str()) {
            return Err(vec![fault(
                &format!("/rules/procedures/{}", procedure.id),
                "DUPLICATE_ID",
                format!("procedure {} is already on the host plan", procedure.id),
            )]);
        }
    }
    let mut checked = BTreeSet::new();
    for procedure in &rules.procedures {
        check_host_calls(rules, procedure, &mut Vec::new(), &mut checked)?;
    }
    let mut resources = Vec::new();
    let mut seen = BTreeMap::new();
    let mut faults = Vec::new();
    for balance in &rules.resources {
        let personal = rules
            .owners
            .iter()
            .any(|owner| owner.id == balance.owner && owner.scope == Scope::Character);
        let before = resources.len();
        if let Err(error) = push_resource(
            &mut resources,
            &mut seen,
            (
                &balance.owner,
                &balance.id,
                balance.initial,
                balance.min,
                balance.max,
            ),
            &format!("/rules/resources/{}.{}", balance.owner, balance.id),
        ) {
            faults.push(error);
            continue;
        }
        if let Some(row) = resources.get_mut(before) {
            if personal {
                row["owner"] = json!("personal");
                if let Some(allow) = balance.other_write {
                    row["other_write"] = json!(allow);
                }
            }
            if let Some(binding) = &balance.sheet {
                if personal
                    && matches!(
                        binding.source.as_str(),
                        "field"
                            | "track"
                            | "skill"
                            | "action"
                            | "investigative"
                            | "modifier"
                            | "stat"
                            | "attribute"
                            | "entry"
                    )
                {
                    row["sheet"] = json!({ (binding.source.clone()):binding.field });
                } else {
                    faults.push(fault(
                        &format!("/rules/resources/{}.{}/sheet", balance.owner, balance.id),
                        "NOT_EXECUTABLE",
                        "Bind a supported field on a personal resource",
                    ));
                }
            }
            copy_balance_policy(row, balance);
        }
    }
    for field in &rules.fields {
        let TypedValue::Number(initial) = field.initial else {
            faults.push(fault(
                &format!("/rules/fields/{}.{}", field.owner, field.id),
                "NOT_EXECUTABLE",
                "a host resource starts from a number",
            ));
            continue;
        };
        if let Err(error) = push_resource(
            &mut resources,
            &mut seen,
            (
                &field.owner,
                &field.id,
                initial,
                initial.min(0),
                initial.max(0),
            ),
            &format!("/rules/fields/{}.{}", field.owner, field.id),
        ) {
            faults.push(error);
        }
    }
    let mut tracks = Vec::new();
    let mut seen_tracks = BTreeSet::new();
    for track in &rules.tracks {
        let ident = qualified(&track.owner, &track.id);
        if !seen_tracks.insert(ident.clone()) {
            faults.push(fault(
                &format!("/rules/tracks/{ident}"),
                "DUPLICATE_ID",
                format!("{ident} is already on the host plan"),
            ));
            continue;
        }
        let mut row = json!({
            "id": ident,
            "label": ident,
            "min": track.min.min(track.initial),
            "max": track.max.max(track.initial),
            "initial": track.initial,
        });
        copy_balance_policy(&mut row, track);
        if track.per_character == Some(true) {
            row["owner"] = json!("personal");
            if let Some(allow) = track.other_write {
                row["other_write"] = json!(allow);
            }
        }
        tracks.push(row);
    }
    let mut values = Vec::new();
    for field in &rules.values {
        if rules
            .cards
            .iter()
            .any(|card| card.owner == field.owner && card.id == field.id)
        {
            continue;
        }
        let TypedValue::Number(initial) = field.initial else {
            faults.push(fault(
                &format!("/rules/values/{}.{}", field.owner, field.id),
                "NOT_EXECUTABLE",
                "a host value starts from a number",
            ));
            continue;
        };
        values.push(json!({
            "id": qualified(&field.owner, &field.id),
            "type": "number",
            "initial": initial,
        }));
    }
    let mut zones = Vec::new();
    for zone in &rules.zones {
        let personal = rules
            .owners
            .iter()
            .any(|owner| owner.id == zone.owner && owner.scope == Scope::Character);
        let mut row = json!({
            "id": zone.id,
            "initial": zone.cards,
            "owner": if personal { "personal" } else { zone.owner.as_str() },
            "visibility": match zone.visibility {
                Visibility::Public => "public",
                Visibility::Owner => "owner",
                Visibility::Gm => "gm",
            },
        });
        if !zone.opposed_icons.is_empty() {
            row["opposed_icons"] = json!(zone.opposed_icons);
        }
        if !zone.starts.is_empty() {
            row["starts"] = json!(zone.starts);
        }
        zones.push(row);
    }
    let mut cards = Vec::new();
    for card in &rules.cards {
        let mut row = json!({"id": card.id, "label": if card.label.is_empty() { &card.id } else { &card.label }});
        if !card.icons.is_empty() {
            row["icons"] = json!(card.icons);
        }
        cards.push(row);
    }
    let mut procedures = Vec::new();
    for procedure in &rules.procedures {
        match lower_procedure(ruleset, procedure) {
            Ok(row) => procedures.push(row),
            Err(error) => faults.push(error),
        }
    }
    if !faults.is_empty() {
        return Err(faults);
    }
    publish_window_procedures(ruleset, &mut procedures)?;
    let mut plan = json!({
        "version": 1,
        "revision": "authoring",
        "resources": resources,
        "tracks": tracks,
        "values": values,
        "zones": zones,
        "cards": cards,
        "procedures": procedures,
        "presents": {
            "format": AUTHORING_FORMAT,
            "owners": rules.owners,
            "actions": rules.actions,
            "seats": rules.seats,
            "book_entries": rules.book_entries,
            "book_links": rules.book_links,
        },
    });
    let used = rules
        .procedures
        .iter()
        .flat_map(|p| p.steps.iter())
        .filter_map(|step| match step {
            Step::Check { die, .. } | Step::Sum { die, .. } => Some(die.as_str()),
            _ => None,
        })
        .collect::<BTreeSet<_>>();
    if !used.is_empty() {
        let mut instruments = Vec::new();
        for die in &rules.dice {
            let key = format!("{}.die.{}", die.owner, die.id);
            if !used.contains(key.as_str()) {
                continue;
            }
            let instrument = json!({"id":key,"faces":die.faces});
            instruments.push(instrument);
        }
        plan["instruments"] = Value::Array(instruments);
    }
    Ok(plan)
}

fn procedure_document(source: &Value) -> bool {
    source.get("format").is_none()
        && source.get("version").and_then(Value::as_i64) == Some(1)
        && source.get("procedures").and_then(Value::as_array).is_some()
}

fn host_ops() -> &'static [&'static str] {
    &[
        "roll",
        "read",
        "compare",
        "set",
        "adjust",
        "condition",
        "choice",
        "wait",
        "call",
        "repeat",
        "branch",
        "commit",
        "cancel",
        "draw",
        "shuffle",
        "move",
        "place",
        "amend",
        "face",
        "pool",
        "react",
        "strike",
        "reveal",
        "search",
        "exchange",
        "exhaust",
        "ready",
        "token_draw",
        "token_transfer",
        "token_face",
        "token_return",
        "effect",
        "emit",
        "end",
        "advance",
        "unlock",
        "target",
        "reroll",
    ]
}

fn walk_host_ops(node: &Value, path: &str, faults: &mut Vec<Fault>) {
    match node {
        Value::Object(map) if !map.contains_key("lit") => {
            if let Some(op) = map.get("op").and_then(Value::as_str) {
                if !host_ops().contains(&op) {
                    faults.push(fault(
                        path,
                        "NOT_EXECUTABLE",
                        format!("this step is not on the host plan: {op}"),
                    ));
                }
            }
            for (key, child) in map {
                walk_host_ops(child, &format!("{path}/{key}"), faults);
            }
        }
        Value::Array(rows) => {
            for (index, child) in rows.iter().enumerate() {
                walk_host_ops(child, &format!("{path}/{index}"), faults);
            }
        }
        _ => {}
    }
}

fn lower_procedure_document(source: &Value) -> Value {
    let mut faults = Vec::new();
    let procedures = source
        .get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if procedures.is_empty() {
        faults.push(fault(
            "/procedures",
            "INVALID",
            "a ruleset needs a procedure",
        ));
    }
    for (index, procedure) in procedures.iter().enumerate() {
        walk_host_ops(procedure, &format!("/procedures/{index}"), &mut faults);
    }
    if !faults.is_empty() {
        return json!({
            "ok": false,
            "plan": Value::Null,
            "ruleset": source,
            "diagnostics": faults,
        });
    }
    json!({
        "ok": true,
        "diagnostics": [],
        "ruleset": source,
        "plan": source,
    })
}

/// The plan the installed host stores and plays.
///
/// Identities stay qualified by their authoring owner. A missing or unknown
/// format is refused before a plan is published. `migration::import_checks`
/// is not called. A version-1 procedure document, including pool, face, and
/// strike steps, lowers onto the same host plan the executor already runs.
pub fn host_plan(source: &Value) -> Value {
    if procedure_document(source) {
        return lower_procedure_document(source);
    }
    let format_message = match source.get("format") {
        Some(value) if value.as_str() == Some(AUTHORING_FORMAT) => None,
        None => Some(format!("missing format; expected {AUTHORING_FORMAT}")),
        Some(found) => Some(format!(
            "unknown format {found}; expected {AUTHORING_FORMAT}"
        )),
    };
    if let Some(message) = format_message {
        return json!({
            "ok": false,
            "plan": Value::Null,
            "ruleset": Value::Null,
            "diagnostics": [{
                "path": "/format",
                "code": "UNKNOWN_FORMAT",
                "message": message,
            }],
        });
    }
    let ruleset: Ruleset = match serde_json::from_value(source.clone()) {
        Ok(ruleset) => ruleset,
        Err(error) => {
            return json!({
                "ok": false,
                "plan": Value::Null,
                "ruleset": Value::Null,
                "diagnostics": [{
                    "path": "",
                    "code": "INVALID",
                    "message": error.to_string(),
                }],
            });
        }
    };
    let report = compile(&ruleset);
    if !report.diagnostics.is_empty() {
        return json!({
            "ok": false,
            "plan": Value::Null,
            "ruleset": Value::Null,
            "diagnostics": report.diagnostics,
        });
    }
    match host_document(&ruleset) {
        Ok(plan) => json!({
            "ok": true,
            "diagnostics": [],
            "ruleset": report.plan,
            "plan": plan,
        }),
        Err(errors) => json!({
            "ok": false,
            "plan": Value::Null,
            "ruleset": report.plan,
            "diagnostics": errors,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Ruleset;
    use crate::rehearsal::rehearse;
    use std::collections::BTreeMap;

    fn bundle(source: Value) -> Value {
        compile_bundle(&source)
    }

    #[test]
    fn a_book_with_no_procedures_keeps_its_definitions() {
        let compiled = bundle(json!({
            "name": "Lamp",
            "family": "blank",
            "sheet": "written",
            "kit": {"items": {"lamp": {"id": "lamp", "name": "Lamp", "light": 2}}},
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "world": {
                "climates": {"fog": {"label": "Fog", "severity": 1}},
                "places": {
                    "room": {"name": "The room", "connections": [{"to": "hall"}]},
                    "hall": {"name": "The hall"}
                },
                "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}}
            },
            "rules": {"target": 11},
            "layout": {"player": {"hero": ["actions"]}, "gm": {"scene": ["actions"]}},
            "book": {"advice": [{"id": "bell", "rule": "bell", "text": "Sound it."}]}
        }));
        assert_eq!(compiled["ok"], json!(true), "{}", compiled["diagnostics"]);
        assert!(compiled["counts"]["procedures"].as_u64().unwrap_or(1) == 0);
        assert!(compiled["counts"]["values"].as_u64().unwrap() >= 1);
        let fields = compiled["draft"]["rules"]["fields"].as_array().unwrap();
        assert!(fields.iter().any(|field| field["owner"] == "lamp"
            && field["id"] == "light"
            && field["initial"]["number"] == 2));
        assert!(fields.iter().any(|field| field["owner"] == "ada"
            && field["id"] == "nerve"
            && field["initial"]["number"] == 2));
        assert!(fields.iter().any(|field| field["owner"] == "fog"
            && field["id"] == "severity"
            && field["initial"]["number"] == 1));
        assert!(
            compiled["draft"]["rules"]["places"]
                .as_array()
                .unwrap()
                .len()
                == 2
        );
        assert_eq!(
            compiled["draft"]["rules"]["values"][0]["initial"]["number"],
            11
        );
        let seats = compiled["draft"]["rules"]["seats"].as_array().unwrap();
        assert!(seats
            .iter()
            .any(|seat| seat["id"] == "player" && seat["role"] == "player"));
        assert!(seats
            .iter()
            .any(|seat| seat["id"] == "gm" && seat["role"] == "gm"));
        assert_eq!(
            compiled["draft"]["rules"]["book_links"][0],
            json!({"procedure": "actor.procedure.bell", "chapter": "book", "entry": "bell"})
        );
        let digest = compiled["report"]["digest"].as_str().unwrap().to_string();
        let again = bundle(json!({
            "name": "Lamp",
            "kit": {"items": {"lamp": {"id": "lamp", "light": 5}}}
        }));
        assert_ne!(again["report"]["digest"].as_str().unwrap(), digest);
    }

    #[test]
    fn a_gap_and_a_prose_cost_are_diagnostics_and_the_lamp_remains() {
        let compiled = bundle(json!({
            "name": "Gap",
            "procedures": {"version": 1, "procedures": []},
            "kit": {"items": {
                "lamp": {"id": "lamp", "light": 2, "plays": [{"name": "Shine", "cost": "one light"}]}
            }},
            "world": {"tables": [{
                "id": "omen",
                "min": 1,
                "max": 6,
                "rows": [
                    {"name": "low", "min": 1, "max": 3, "consumer": "search"},
                    {"name": "high", "min": 5, "max": 6, "consumer": "search"}
                ]
            }]}
        }));
        assert_eq!(compiled["ok"], json!(false));
        let messages: Vec<&str> = compiled["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["message"].as_str().unwrap_or(""))
            .collect();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("missing coverage")),
            "{messages:?}"
        );
        assert!(
            messages
                .iter()
                .any(|message| message.contains("prose cost")),
            "{messages:?}"
        );
        let fields = compiled["draft"]["rules"]["fields"].as_array().unwrap();
        assert!(fields
            .iter()
            .any(|field| field["id"] == "light" && field["initial"]["number"] == 2));
    }

    fn seated(layout: Value) -> Value {
        json!({
            "name": "Table",
            "family": "blank",
            "sheet": "written",
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "procedures": {
                "version": 1,
                "revision": "seats",
                "resources": [{
                    "id": "light", "label": "Light", "min": 0, "max": 6,
                    "initial": 1, "owner": "personal"
                }],
                "procedures": [
                    {
                        "id": "search",
                        "label": "Search",
                        "player_action": true,
                        "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}]
                    },
                    {
                        "id": "helper",
                        "label": "Helper",
                        "player_action": false,
                        "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": 1}}]
                    }
                ]
            },
            "layout": layout
        })
    }

    fn action_ids(compiled: &Value) -> Vec<String> {
        compiled["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap().to_string())
            .collect()
    }

    #[test]
    fn a_table_layout_offers_search_on_the_player_seat_and_not_the_gm() {
        let shown = bundle(seated(json!({
            "player": {"play": ["actions"], "hero": ["sheet"]},
            "companion": {"play": ["scene"]},
            "gm": {"scene": ["actions"]}
        })));
        assert_eq!(shown["ok"], json!(true), "{}", shown["diagnostics"]);
        assert_eq!(action_ids(&shown), vec!["search".to_string()]);
        let report = &shown["report"]["actions"];
        assert_eq!(
            report["table.seat.player"],
            json!(["table.action.player-search"])
        );
        assert!(report.get("table.seat.companion").is_none());
        assert!(report.get("table.seat.gm").is_none());
        assert!(report.get("actor.seat.player").is_none());
        let fields = shown["draft"]["rules"]["fields"].as_array().unwrap();
        assert!(fields
            .iter()
            .any(|field| field["owner"] == "ada" && field["id"] == "nerve"));
        let procedures = shown["draft"]["rules"]["procedures"].as_array().unwrap();
        assert!(procedures.iter().any(|row| row["id"] == "helper"));

        let moved = bundle(seated(json!({
            "player": {"hero": ["actions"], "play": ["sheet"]},
            "companion": {"play": ["scene"]},
            "gm": {"scene": ["actions"]}
        })));
        assert_eq!(moved["report"]["digest"], shown["report"]["digest"]);

        let shelved = bundle(seated(json!({
            "player": {"play": ["scene"], "off": ["actions", "authored_actions"]},
            "companion": {"play": ["scene"]},
            "gm": {"scene": ["actions"]}
        })));
        assert_eq!(shelved["ok"], json!(true), "{}", shelved["diagnostics"]);
        assert!(action_ids(&shelved).is_empty());
        assert!(
            shelved["draft"]["rules"]["procedures"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "search" && row["access"] == "player"),
            "shelving the control does not remove the authored action"
        );
        assert!(
            !shelved["report"]["actions"].to_string().contains("search"),
            "no seat is offered search when the layout shelves the control: {}",
            shelved["report"]["actions"]
        );
        assert_ne!(shelved["report"]["digest"], shown["report"]["digest"]);
        let shelved_fields = shelved["draft"]["rules"]["fields"].as_array().unwrap();
        assert!(shelved_fields
            .iter()
            .any(|field| field["owner"] == "ada" && field["id"] == "nerve"));

        let imported = migration::import_checks(&seated(json!({
            "player": {"play": ["actions"]}
        })))
        .expect("the procedure importer stays on its own seat");
        let imported_actions = imported["draft"]["rules"]["actions"].as_array().unwrap();
        assert!(imported_actions
            .iter()
            .any(|action| action["seat"] == "actor.seat.player" && action["id"] == "search"));

        let rules: Ruleset = serde_json::from_value(shown["draft"].clone()).unwrap();
        let played = rehearse(
            &rules,
            serde_json::from_value(json!({
                "seed": 1,
                "commands": [{
                    "kind": "play",
                    "seat": "table.seat.player",
                    "action": "table.action.player-search"
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        let receipt = &played["receipts"][0];
        assert_eq!(receipt["accepted"], json!(true), "{receipt}");
        assert_eq!(
            receipt["state"]["balances"]["actor.resource.light"],
            json!(0)
        );

        let shelved_rules: Ruleset = serde_json::from_value(shelved["draft"].clone()).unwrap();
        let refused = rehearse(
            &shelved_rules,
            serde_json::from_value(json!({
                "seed": 1,
                "commands": [{
                    "kind": "play",
                    "seat": "actor.seat.player",
                    "action": "actor.action.search"
                }]
            }))
            .unwrap(),
        )
        .unwrap();
        let refusal = &refused["receipts"][0];
        assert_eq!(refusal["accepted"], json!(false), "{refusal}");
        assert_eq!(
            refusal["state"]["balances"]["actor.resource.light"],
            json!(1)
        );
    }

    #[test]
    fn a_seat_layout_that_is_not_zones_is_refused() {
        let compiled = bundle(seated(json!({"player": ["actions"]})));
        assert_eq!(compiled["ok"], json!(false));
        assert!(compiled["report"].is_null());
        let messages: Vec<&str> = compiled["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["message"].as_str().unwrap_or(""))
            .collect();
        assert!(
            messages
                .iter()
                .any(|message| message.contains("lists the controls")),
            "{messages:?}"
        );
    }

    fn lamp_book() -> Value {
        json!({
            "id": "lamp",
            "name": "Lamp",
            "family": "blank",
            "sheet": "written",
            "characters": [{"id": "ada", "name": "Ada", "nerve": 2}],
            "kit": {"items": {"lamp": {
                "id": "lamp", "name": "Lamp", "light": 2,
                "plays": [{
                    "name": "Shine",
                    "cost": {"resource": "light", "amount": 1},
                    "effect": {
                        "operation": "move", "target": "ally",
                        "amount": 1, "parameters": {}
                    }
                }]
            }}},
            "world": {"climates": {"fog": {"label": "Fog", "severity": 1}}},
            "rules": {"target": 11},
            "procedures": {
                "version": 1,
                "revision": "compare",
                "resources": [{
                    "id": "light", "label": "Light", "min": 0, "max": 6,
                    "initial": 1, "owner": "personal"
                }],
                "procedures": [{
                    "id": "search", "label": "Search", "player_action": true,
                    "steps": [{"op": "adjust", "resource": "light", "amount": {"lit": -1}}]
                }]
            },
            "layout": {
                "player": {"play": ["actions"]},
                "gm": {"scene": ["actions"]}
            },
            "book": {"advice": [{"id": "bell", "rule": "search", "text": "Sound it."}]}
        })
    }

    #[test]
    fn a_saved_document_keeps_identities_on_the_host_plan() {
        let bundle = compile_bundle(&lamp_book());
        assert_eq!(bundle["ok"], json!(true), "{}", bundle["diagnostics"]);
        let saved = bundle["draft"].clone();
        let lowered = host_plan(&saved);
        assert_eq!(lowered["ok"], json!(true), "{}", lowered["diagnostics"]);
        assert_eq!(lowered["ruleset"]["rules"], saved["rules"]);
        let rules = &saved["rules"];
        let plan = &lowered["plan"];
        let presents = &plan["presents"];
        assert_eq!(presents["owners"], rules["owners"]);
        assert_eq!(presents["actions"], rules["actions"]);
        assert_eq!(presents["seats"], rules["seats"]);
        assert_eq!(presents["book_links"], rules["book_links"]);
        let hosted: BTreeMap<String, i64> = plan["resources"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                (
                    row["id"].as_str().unwrap().to_string(),
                    row["initial"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(hosted["ada.nerve"], 2);
        assert_eq!(hosted["lamp.light"], 2);
        assert_eq!(hosted["fog.severity"], 1);
        assert_eq!(hosted["actor.light"], 1);
        let procedures: Vec<&str> = plan["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect();
        assert_eq!(procedures, vec!["search", "lamp-shine"]);
        assert_eq!(plan["values"][0]["id"], "settings.target");
        assert_eq!(plan["values"][0]["initial"], 11);
        let imported = migration::import_checks(&lamp_book()).expect("procedure importer");
        assert_eq!(imported["scope"], "procedures_only");
        assert!(imported["draft"]["rules"]["fields"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(imported["draft"]["rules"]["book_links"]
            .as_array()
            .unwrap()
            .is_empty());
    }

    #[test]
    fn face_procedures_lower_onto_the_host_plan() {
        let saved = json!({
            "version": 1,
            "revision": "routes-4",
            "resources": [{"id": "face_points", "min": 0, "max": 9, "initial": 1, "owner": "personal"}],
            "procedures": [
                {"id": "open_pool", "label": "Open the pool", "player_action": true,
                 "steps": [{"op": "pool"}]},
                {"id": "change_face", "label": "Change a face", "player_action": true,
                 "steps": [{"op": "face", "resource": "face_points", "die": "iron",
                            "index": 0, "attribute": "Might"}]},
                {"id": "strike_might", "label": "Strike with Might", "player_action": true,
                 "steps": [{"op": "strike", "attribute": "Might", "damage": 1, "ac": 10,
                            "cost": 1, "sides": 20, "auto_hit": 20, "auto_miss": 1}]}
            ],
            "dice": [{"id": "iron", "cap": 1, "faces": [{}, {}, {}, {}]}]
        });
        let lowered = host_plan(&saved);
        assert_eq!(lowered["ok"], json!(true), "{lowered}");
        let ops: Vec<&str> = lowered["plan"]["procedures"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|row| row["steps"].as_array().unwrap())
            .filter_map(|step| step["op"].as_str())
            .collect();
        assert_eq!(ops, vec!["pool", "face", "strike"]);
        assert_eq!(lowered["plan"]["dice"][0]["id"], "iron");
    }

    #[test]
    fn an_unknown_format_is_refused_before_a_host_plan() {
        let mut saved = compile_bundle(&lamp_book())["draft"].clone();
        saved["format"] = json!("authoring_v1");
        let refused = host_plan(&saved);
        assert_eq!(refused["ok"], json!(false));
        assert!(refused["plan"].is_null());
        assert_eq!(refused["diagnostics"][0]["code"], "UNKNOWN_FORMAT");
        assert_eq!(
            refused["diagnostics"][0]["message"],
            "unknown format \"authoring_v1\"; expected authoring_v2"
        );
        saved.as_object_mut().unwrap().remove("format");
        let missing = host_plan(&saved);
        assert_eq!(
            missing["diagnostics"][0]["message"],
            "missing format; expected authoring_v2"
        );
    }
}
