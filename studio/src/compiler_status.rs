//! Counts, offered actions, and field errors from the in-process compiler.
//!
//! A blank ruleset is imported and compiled with `enedi_core`. The input is the
//! procedure document plus the character, kit, world, and book advice stored on
//! the book. A field the procedure importer leaves outside its scope, and does
//! not execute, is named on the status. A family ruleset is compiled by the
//! Python profile compiler, which this process cannot call. Those pages say so.
//! They do not invent a second compiler.

use enedi_core::{compile, migration, model::Ruleset};
use rune::{El, col};
use rune_kit::Kit;
use serde_json::{Map, Value, json};

use crate::model::{Book, Studio};
use crate::shell;

pub const UNAVAILABLE: &str = "This ruleset is compiled by the Python profile compiler. Studio cannot call that compiler from here, so these counts, Runs badges, and offered actions are not taken from a second compiler.";

/// Operations a versioned kit play may name. The same list the procedure host uses.
const PLAY_OPERATIONS: &[&str] = &[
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
];

pub enum CompilerView {
    /// `import_checks` produced a ruleset and `compile` accepted it.
    Ready {
        procedures: usize,
        values: usize,
        actions: Vec<(String, String)>,
    },
    /// The in-process compiler or its importer refused the document.
    Faults(Vec<Fault>),
    /// Only the Python profile compiler knows this ruleset.
    Unavailable,
}

#[derive(Debug)]
pub struct Fault {
    pub code: String,
    /// Dotted field path. Empty when the importer reported a document error.
    pub path: String,
    pub message: String,
}

/// What the open ruleset can tell the in-process compiler.
pub fn view(s: &Studio) -> CompilerView {
    let Some(book) = s.open_book_doc() else {
        return CompilerView::Unavailable;
    };
    if book.family != "blank" || book.built_in || book.kernels.is_some() {
        return CompilerView::Unavailable;
    }
    let procedures = s.mechanic("procedures").unwrap_or_else(|| json!({}));
    let source = authored_source(book, &procedures);
    let pending = unexecuted(&source);
    let rows = procedures.get("procedures").and_then(Value::as_array);
    if rows.is_none_or(|rows| rows.is_empty()) {
        if pending.is_empty() {
            return CompilerView::Ready {
                procedures: 0,
                values: 0,
                actions: Vec::new(),
            };
        }
        return CompilerView::Faults(pending);
    }
    match migration::import_checks(&source) {
        Ok(imported) => {
            if !pending.is_empty() {
                return CompilerView::Faults(pending);
            }
            ready(&imported)
        }
        Err(message) => {
            let mut faults = faults_from(&message);
            faults.extend(pending);
            CompilerView::Faults(faults)
        }
    }
}

/// Actions the compiler published. `None` when it did not produce a plan.
pub fn offered(s: &Studio) -> Option<Vec<(String, String)>> {
    match view(s) {
        CompilerView::Ready { actions, .. } => Some(actions),
        _ => None,
    }
}

/// The unavailable line or the compiler's field errors. Empty when a plan is ready.
pub fn notice(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Unavailable => {
            shell::prose(k, UNAVAILABLE).key(format!("{page}-compiler-unavailable"))
        }
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        CompilerView::Ready {
            procedures,
            actions,
            ..
        } => shell::prose(
            k,
            &format!(
                "{procedures} procedures and {} offered actions come from the compiler.",
                actions.len()
            ),
        )
        .key(format!("{page}-compiler-ready")),
    }
}

/// Field errors for a page that only speaks when the compiler refused something.
pub fn faults(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        _ => col(),
    }
}

fn fault_column(k: &Kit, page: &str, faults: &[Fault]) -> El {
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key(format!("{page}-compiler"));
    for fault in faults {
        column = column.child(shell::prose(k, &fault.message).key(fault_key(page, fault)));
    }
    column
}

fn fault_key(page: &str, fault: &Fault) -> String {
    if fault.path.is_empty() {
        format!("{page}-compiler-{}", fault.code)
    } else {
        format!(
            "{page}-compiler-{}-{}",
            fault.code,
            fault.path.replace(['.', '/'], "-")
        )
    }
}

/// Procedure document plus the character, kit, world, and book advice on this book.
fn authored_source(book: &Book, procedures: &Value) -> Value {
    let advice: Vec<Value> = book
        .advice
        .iter()
        .map(|note| json!({"id": note.id, "text": note.text, "rule": note.rule}))
        .collect();
    let kit = serde_json::to_value(&book.kit).unwrap_or_else(|_| json!({}));
    json!({
        "family": "blank",
        "sheet": "written",
        "name": book.name,
        "procedures": procedures,
        "character": book.character,
        "characters": book.characters,
        "kit": kit,
        "world": book.world,
        "book": {"advice": advice},
    })
}

/// Fields the procedure importer does not execute.
///
/// Clocks, a condition without a modifier, and a sheet number the owner still
/// matches are executed by the profile compiler, so they are not listed here.
/// Book advice is stored with the document and is not a rule.
fn unexecuted(source: &Value) -> Vec<Fault> {
    let mut faults = Vec::new();
    character_fields(source, &mut faults);
    if let Some(kit) = source.get("kit") {
        kit_fields(kit, &mut faults);
    }
    if let Some(world) = source.get("world") {
        world_fields(world, &mut faults);
    }
    faults
}

fn character_fields(source: &Value, faults: &mut Vec<Fault>) {
    let characters = source.get("characters").and_then(Value::as_array);
    if let Some(rows) = characters {
        for character in rows {
            let Some(who) = character.as_object() else {
                continue;
            };
            let id = text_at(who, "id").unwrap_or("character");
            for field in who
                .get("fields")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let Some(field) = field.as_object() else {
                    continue;
                };
                if field.get("type").and_then(Value::as_str) != Some("number") {
                    continue;
                }
                let field_id = text_at(field, "id").unwrap_or("");
                faults.push(named(
                    &format!("characters.{id}.fields.{field_id}"),
                    "NOT_EXECUTABLE",
                    "an owned field is not a global resource",
                ));
            }
        }
    }
    let Some(sheet) = source.get("character").and_then(Value::as_object) else {
        return;
    };
    for field in sheet
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(field) = field.as_object() else {
            continue;
        };
        if field
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|ty| ty != "number")
        {
            continue;
        }
        let Some(field_id) = text_at(field, "id").filter(|id| !id.is_empty()) else {
            continue;
        };
        let low = whole(field.get("min"), 0);
        let initial = whole(field.get("initial"), low);
        refuse_collapsed(characters, field_id, initial, faults);
    }
    for track in sheet
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(track) = track.as_object() else {
            continue;
        };
        let Some(track_id) = text_at(track, "id").filter(|id| !id.is_empty()) else {
            continue;
        };
        let low = whole(track.get("min"), 0);
        let initial = whole(track.get("initial"), low);
        refuse_collapsed(characters, track_id, initial, faults);
    }
}

fn refuse_collapsed(
    characters: Option<&Vec<Value>>,
    key: &str,
    initial: i64,
    faults: &mut Vec<Fault>,
) {
    let owned = owned_numbers(characters, key);
    let distinct: std::collections::BTreeSet<i64> = owned.iter().map(|(_, value)| *value).collect();
    let (code, message) = if distinct.len() > 1 {
        ("OWNER_COLLISION", "owned values stay with their owner")
    } else if !distinct.is_empty() && !distinct.contains(&initial) {
        ("NOT_EXECUTABLE", "an owned value is not a global resource")
    } else {
        return;
    };
    for (who, _) in &owned {
        faults.push(named(&format!("characters.{who}.{key}"), code, message));
    }
}

fn owned_numbers(characters: Option<&Vec<Value>>, key: &str) -> Vec<(String, i64)> {
    let Some(rows) = characters else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for who in rows {
        let Some(map) = who.as_object() else { continue };
        let Some(value) = map.get(key).and_then(Value::as_i64) else {
            continue;
        };
        let id = text_at(map, "id").unwrap_or("character").to_string();
        found.push((id, value));
    }
    found
}

fn kit_fields(kit: &Value, faults: &mut Vec<Fault>) {
    if let Some(items) = kit.get("items").and_then(Value::as_object) {
        for (item_id, item) in items {
            let Some(item) = item.as_object() else {
                continue;
            };
            let item_key = entry_id(item, item_id);
            if item.contains_key("light") {
                faults.push(named(
                    &format!("kit.items.{item_key}.light"),
                    "NOT_EXECUTABLE",
                    "an item's light is not a global resource",
                ));
            }
            for play in item
                .get("plays")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(message) = cost_message(play.get("cost")) {
                    faults.push(named(
                        &format!("kit.items.{item_key}.plays"),
                        "INVALID",
                        message,
                    ));
                }
            }
        }
    }
    for kind in ["items", "cards", "tokens", "dice", "enemies"] {
        let Some(table) = kit_table(kit, kind) else {
            continue;
        };
        for (key, row) in table {
            let Some(row) = row.as_object() else { continue };
            let ident = entry_id(row, key);
            let mut abilities = false;
            for source in ["abilities", "plays"] {
                for play in row
                    .get(source)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    match play_ability(play) {
                        Play::Skip => {}
                        Play::Ability => abilities = true,
                        Play::Refused(message) => {
                            faults.push(named(&format!("kit.{kind}.{ident}"), "INVALID", message));
                        }
                    }
                }
            }
            let sides = kind == "dice" && row.get("sides").and_then(Value::as_i64).is_some();
            if abilities || sides {
                faults.push(named(
                    &format!("definitions.templates.{ident}"),
                    "NOT_EXECUTABLE",
                    "templates are not executed by this host",
                ));
            }
        }
    }
}

fn kit_table<'a>(kit: &'a Value, kind: &str) -> Option<&'a Map<String, Value>> {
    match kit.get(kind) {
        Some(Value::Object(table)) => Some(table),
        _ => kit
            .get("tables")
            .and_then(|tables| tables.get(kind))
            .and_then(Value::as_object),
    }
}

fn world_fields(world: &Value, faults: &mut Vec<Fault>) {
    if let Some(climates) = world.get("climates").and_then(Value::as_object) {
        for (climate_id, row) in climates {
            let Some(row) = row.as_object() else { continue };
            for field in ["severity", "vision", "sanity"] {
                if row.contains_key(field) {
                    faults.push(named(
                        &format!("world.climates.{climate_id}.{field}"),
                        "NOT_EXECUTABLE",
                        "a climate value stays on the climate",
                    ));
                }
            }
        }
    }
    if let Some(places) = world.get("places").and_then(Value::as_object) {
        for (key, row) in places {
            let Some(row) = row.as_object() else { continue };
            let ident = entry_id(row, key);
            if ident.is_empty() {
                continue;
            }
            faults.push(named(
                &format!("definitions.places.{ident}"),
                "NOT_EXECUTABLE",
                "places are not executed by this host",
            ));
        }
    }
    if let Some(conditions) = world.get("conditions").and_then(Value::as_object) {
        for (key, row) in conditions {
            let Some(row) = row.as_object() else { continue };
            let ident = entry_id(row, key);
            if ident.is_empty() || !row.contains_key("modifier") {
                continue;
            }
            faults.push(named(
                &format!("world.conditions.{ident}.modifier"),
                "NOT_EXECUTABLE",
                "a condition modifier is not a global resource",
            ));
        }
    }
    for table in table_rows(world) {
        let Some(table) = table.as_object() else {
            continue;
        };
        let ident = entry_id(table, "table");
        faults.push(named(
            &format!("definitions.tables.{ident}"),
            "NOT_EXECUTABLE",
            "tables are not executed by this host",
        ));
        let path = format!("world.tables.{ident}");
        let rows: Vec<&Value> = table
            .get("rows")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|row| row.is_object())
            .collect();
        if let (Some(low), Some(high)) = (
            table.get("min").and_then(Value::as_i64),
            table.get("max").and_then(Value::as_i64),
        ) {
            for (suffix, message) in coverage_messages(&rows, low, high) {
                faults.push(named(&format!("{path}{suffix}"), "COVERAGE", &message));
            }
        }
        for row in &rows {
            let consumer = row
                .get("consumer")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty());
            let output = row
                .get("output")
                .and_then(Value::as_str)
                .filter(|text| !text.trim().is_empty());
            if consumer.or(output).is_none() {
                let name = row
                    .get("name")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
                    .unwrap_or("row");
                faults.push(named(
                    &format!("{path}.{name}"),
                    "MISSING_REFERENCE",
                    "every band needs a consumer",
                ));
            }
        }
    }
}

fn table_rows(world: &Value) -> Vec<&Value> {
    match world.get("tables") {
        Some(Value::Array(rows)) => rows.iter().filter(|row| row.is_object()).collect(),
        Some(Value::Object(map)) => map.values().filter(|row| row.is_object()).collect(),
        _ => Vec::new(),
    }
}

fn coverage_messages(rows: &[&Value], low: i64, high: i64) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut intervals = Vec::new();
    for row in rows {
        let name = row
            .get("name")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .or_else(|| {
                row.get("result")
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or("row");
        let Some(start) = row.get("min").and_then(Value::as_i64) else {
            continue;
        };
        let Some(end) = row.get("max").and_then(Value::as_i64) else {
            continue;
        };
        if start > end {
            found.push((
                format!(".{name}"),
                format!("reversed coverage {start}–{end}"),
            ));
            continue;
        }
        if start < low || end > high {
            found.push((
                format!(".{name}"),
                format!("{name} is outside {low}–{high}"),
            ));
        }
        intervals.push((start, end, name.to_string()));
    }
    intervals.sort();
    for pair in intervals.windows(2) {
        let (_, end, name) = &pair[0];
        let (next, _, other) = &pair[1];
        if next <= end {
            found.push((
                String::new(),
                format!("overlapping coverage {name} and {other}"),
            ));
        }
    }
    let mut cursor = low;
    for (start, end, _) in &intervals {
        if *start > cursor {
            found.push((
                String::new(),
                format!("missing coverage {cursor}–{}", start - 1),
            ));
        }
        cursor = cursor.max(end + 1);
    }
    if cursor <= high {
        found.push((String::new(), format!("missing coverage {cursor}–{high}")));
    }
    found
}

enum Play {
    Skip,
    Ability,
    Refused(&'static str),
}

fn play_ability(play: &Value) -> Play {
    if !play.is_object() {
        return Play::Skip;
    }
    match versioned_effect(play.get("effect")) {
        Effect::Absent => return Play::Skip,
        Effect::Refused(message) => return Play::Refused(message),
        Effect::Ready => {}
    }
    match cost_message(play.get("cost")) {
        Some(message) => Play::Refused(message),
        None if play.get("cost").is_some_and(Value::is_object) => Play::Ability,
        None => Play::Refused("a cost is a resource and a positive amount"),
    }
}

enum Effect {
    Absent,
    Ready,
    Refused(&'static str),
}

fn versioned_effect(effect: Option<&Value>) -> Effect {
    let Some(effect) = effect.and_then(Value::as_object) else {
        return Effect::Absent;
    };
    if !effect.contains_key("operation") {
        let prose = effect.contains_key("kind")
            || ["damage", "status", "status_rounds", "journal", "sanity"]
                .iter()
                .any(|key| effect.contains_key(*key));
        return if prose {
            Effect::Absent
        } else {
            Effect::Refused("unsupported effect")
        };
    }
    let operation = effect
        .get("operation")
        .and_then(Value::as_str)
        .unwrap_or("");
    let target = effect.get("target").and_then(Value::as_str).is_some();
    let amount = effect.get("amount").and_then(Value::as_i64).is_some();
    let parameters = effect.get("parameters").is_none_or(Value::is_object);
    if !PLAY_OPERATIONS.contains(&operation) || !target || !amount || !parameters {
        Effect::Refused("unsupported effect")
    } else {
        Effect::Ready
    }
}

fn cost_message(cost: Option<&Value>) -> Option<&'static str> {
    match cost {
        Some(Value::String(text)) if !text.trim().is_empty() => {
            Some("a prose cost is not an evaluator")
        }
        Some(Value::String(_)) | None | Some(Value::Null) => None,
        Some(Value::Object(cost)) => {
            let resource = cost
                .get("resource")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let amount = cost.get("amount").and_then(Value::as_i64);
            if resource.is_empty() || amount.is_none_or(|value| value < 1) {
                Some("a cost is a resource and a positive amount")
            } else {
                None
            }
        }
        Some(_) => Some("a play names its cost"),
    }
}

fn named(path: &str, code: &str, message: &str) -> Fault {
    Fault {
        code: code.into(),
        path: path.into(),
        message: format!("{path} {code}: {message}"),
    }
}

fn entry_id(row: &Map<String, Value>, fallback: &str) -> String {
    text_at(row, "id")
        .filter(|id| !id.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn text_at<'a>(row: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn whole(value: Option<&Value>, default: i64) -> i64 {
    value.and_then(Value::as_i64).unwrap_or(default)
}

fn ready(imported: &Value) -> CompilerView {
    let Ok(ruleset) = serde_json::from_value::<Ruleset>(imported["draft"].clone()) else {
        return CompilerView::Faults(vec![Fault {
            code: "error".into(),
            path: String::new(),
            message: "The imported draft could not be read.".into(),
        }]);
    };
    let report = compile(&ruleset);
    if !report.diagnostics.is_empty() {
        return CompilerView::Faults(
            report
                .diagnostics
                .iter()
                .map(|row| Fault {
                    code: row.code.into(),
                    path: String::new(),
                    message: format!("{} {}: {}", row.path, row.code, row.message),
                })
                .collect(),
        );
    }
    let procedures = report
        .index
        .values()
        .filter(|path| path.contains("/procedures/"))
        .count();
    let values = report
        .index
        .values()
        .filter(|path| path.contains("/values/"))
        .count();
    let mut actions = Vec::new();
    for keys in report.actions.values() {
        for key in keys {
            let id = key.rsplit('.').next().unwrap_or(key);
            let label = ruleset
                .presentation
                .labels
                .get(&format!("actor.procedure.{id}"))
                .cloned()
                .filter(|text| !text.is_empty())
                .unwrap_or_else(|| id.to_string());
            actions.push((id.to_string(), label));
        }
    }
    CompilerView::Ready {
        procedures,
        values,
        actions,
    }
}

fn faults_from(message: &str) -> Vec<Fault> {
    if let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(message) {
        let faults: Vec<Fault> = rows
            .iter()
            .filter_map(|row| {
                let code = row.get("code").and_then(Value::as_str)?.to_string();
                let path = row.get("path").and_then(Value::as_str).unwrap_or("");
                let text = row
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(message);
                Some(Fault {
                    code,
                    path: String::new(),
                    message: format!("{path} {text}"),
                })
            })
            .collect();
        if !faults.is_empty() {
            return faults;
        }
    }
    vec![Fault {
        code: "error".into(),
        path: String::new(),
        message: message.to_string(),
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::BookNote;
    use rune::TextEdit;
    use std::collections::BTreeMap;

    fn glance() -> Value {
        json!({
            "version": 1,
            "procedures": [{
                "id": "glance",
                "label": "Glance",
                "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}]
            }]
        })
    }

    fn open_blank(name: &str) -> Studio {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_family = "blank".into();
        studio.draft_name = TextEdit::new(name);
        studio.write_ruleset();
        assert!(studio.blank_authoring(), "{}", studio.status);
        studio
    }

    fn book_mut(studio: &mut Studio) -> &mut Book {
        let id = studio.book.clone().expect("open book");
        studio
            .books
            .iter_mut()
            .find(|book| book.id == id)
            .expect("open book")
    }

    fn ready_actions(studio: &Studio) -> Vec<(String, String)> {
        match view(studio) {
            CompilerView::Ready {
                actions,
                procedures,
                ..
            } => {
                assert!(procedures >= 1, "the procedure document was not compiled");
                actions
            }
            CompilerView::Faults(faults) => panic!("expected a plan, got {faults:?}"),
            CompilerView::Unavailable => panic!("expected a plan, compiler unavailable"),
        }
    }

    #[test]
    fn compiler_keeps_a_procedure_document_ready() {
        let mut studio = open_blank("Compiler Ready");
        studio.set_mechanic("procedures", glance());
        let actions = ready_actions(&studio);
        assert_eq!(actions, vec![("glance".into(), "Glance".into())]);

        {
            let book = book_mut(&mut studio);
            book.advice.push(BookNote {
                id: "note".into(),
                text: "Different advice.".into(),
                rule: String::new(),
            });
            book.character = json!({"budget": 4, "loadout": 2, "fields": [{"id": "nerve", "type": "number", "initial": 1}]});
            book.characters = vec![json!({"id": "ada", "name": "Ada", "nerve": 1})];
            book.world = json!({
                "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}},
                "conditions": {"wet": {"label": "Wet"}},
            });
            book.kit
                .items
                .insert("lamp".into(), json!({"id": "lamp", "name": "Lamp"}));
        }
        assert_eq!(
            ready_actions(&studio),
            actions,
            "advice, a clock, and a matching sheet stay on the plan"
        );
    }

    #[test]
    fn compiler_sends_the_book_and_names_unexecuted_fields() {
        let mut studio = open_blank("Compiler Input");
        studio.set_mechanic("procedures", glance());
        {
            let book = book_mut(&mut studio);
            book.advice.push(BookNote {
                id: "note".into(),
                text: "This sentence is not a rule.".into(),
                rule: String::new(),
            });
            book.character = json!({"fields": [{"id": "nerve", "type": "number", "initial": 1}]});
            book.characters = vec![json!({"id": "ada", "name": "Ada", "nerve": 2})];
            book.kit.items.insert(
                "lamp".into(),
                json!({"id": "lamp", "name": "Lamp", "light": 2}),
            );
            let mut cards = BTreeMap::new();
            cards.insert(
                "gift".into(),
                json!({
                    "id": "gift",
                    "name": "Gift",
                    "plays": [{
                        "name": "Send",
                        "cost": {"resource": "action", "amount": 1},
                        "effect": {
                            "operation": "move",
                            "target": "ally",
                            "amount": 2,
                            "parameters": {"what": "counters"}
                        }
                    }]
                }),
            );
            book.kit.tables.insert("cards".into(), cards);
            book.world = json!({
                "climates": {"fog": {"label": "Fog", "severity": 1}},
                "conditions": {"wet": {"label": "Wet", "modifier": 1}},
                "places": {"room": {"name": "The room"}},
                "tables": [{
                    "id": "omen",
                    "min": 1,
                    "max": 6,
                    "rows": [
                        {"name": "low", "min": 1, "max": 3, "consumer": "search"},
                        {"name": "high", "min": 5, "max": 6, "consumer": "search"}
                    ]
                }]
            });
        }

        {
            let book = studio.open_book_doc().expect("open");
            let source = authored_source(book, &studio.mechanic("procedures").expect("procedures"));
            assert_eq!(source["procedures"]["procedures"][0]["id"], "glance");
            assert_eq!(source["character"]["fields"][0]["id"], "nerve");
            assert_eq!(source["characters"][0]["id"], "ada");
            assert_eq!(source["kit"]["items"]["lamp"]["light"], 2);
            assert_eq!(source["world"]["climates"]["fog"]["severity"], 1);
            assert_eq!(
                source["book"]["advice"][0]["text"],
                "This sentence is not a rule."
            );
            let imported =
                migration::import_checks(&source).expect("the procedure section still imports");
            assert_eq!(imported["scope"], "procedures_only");
            let outside: Vec<&str> = imported["outside_scope"]
                .as_array()
                .unwrap()
                .iter()
                .filter_map(Value::as_str)
                .collect();
            for key in ["character", "characters", "kit", "world", "book"] {
                assert!(outside.contains(&key), "{key} was dropped: {outside:?}");
            }
        }

        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("unexecuted fields should refuse the plan");
        };
        let paths: Vec<&str> = faults
            .iter()
            .filter(|fault| fault.code == "NOT_EXECUTABLE")
            .map(|fault| fault.path.as_str())
            .collect();
        for path in [
            "characters.ada.nerve",
            "kit.items.lamp.light",
            "definitions.templates.gift",
            "world.climates.fog.severity",
            "world.conditions.wet.modifier",
            "definitions.places.room",
            "definitions.tables.omen",
        ] {
            assert!(paths.contains(&path), "missing {path} in {paths:?}");
        }
        assert!(faults.iter().any(|fault| fault.code == "COVERAGE" && fault.message.contains("missing coverage")));

        book_mut(&mut studio).kit.items.insert(
            "lamp".into(),
            json!({"id": "lamp", "name": "Lamp", "plays": [{"name": "Shine", "cost": "one light"}]}),
        );
        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("a prose cost is not a plan");
        };
        assert!(faults.iter().any(|fault| fault.code == "INVALID"
            && fault.path == "kit.items.lamp.plays"
            && fault.message.contains("prose cost")));
    }

    #[test]
    fn compiler_names_a_kit_field_when_the_book_has_no_procedure() {
        let mut studio = open_blank("Compiler Lamp");
        book_mut(&mut studio).kit.items.insert(
            "lamp".into(),
            json!({"id": "lamp", "name": "Lamp", "light": 2}),
        );
        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("an unexecuted light should not be dropped");
        };
        assert!(faults.iter().any(|fault| fault.code == "NOT_EXECUTABLE" && fault.path == "kit.items.lamp.light"));
    }

    #[test]
    fn compiler_leaves_builtin_and_family_rulesets_unavailable() {
        let mut studio = Studio::sample();
        studio.open_rules_book("dicebound");
        assert!(matches!(view(&studio), CompilerView::Unavailable));

        let mut studio = open_blank("Compiler Kernel");
        book_mut(&mut studio).kernels = Some(json!({}));
        assert!(matches!(view(&studio), CompilerView::Unavailable));

        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Ember Compiler");
        studio.write_ruleset();
        assert_ne!(studio.open_book_doc().expect("ember").family, "blank");
        studio.set_mechanic("procedures", glance());
        assert!(matches!(view(&studio), CompilerView::Unavailable));
    }
}
