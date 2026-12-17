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
    faults.push(fault("/procedures", "INVALID", message));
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
    if has_procedures(source) {
        match migration::import_checks(source) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Ruleset;
    use crate::rehearsal::rehearse;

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
}
