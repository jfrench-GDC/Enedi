//! Authoring controls shared by the Overview, procedure inspector and Engine values.
//! Edit the same document that the catalogue saves and Try It submits.
use super::*;
use crate::{paper, pickers};

pub(super) const VALUE: &str = "@engine.definition";
const KIND: &str = "@engine.definition_kind";
const SECTION: &str = "@engine.value_section";

fn focus(s: &Studio, key: &str) -> String {
    s.drafts
        .get(key)
        .map(|v| v.text.clone())
        .unwrap_or_default()
}

fn unique(rows: &[Value], prefix: &str) -> String {
    let mut n = rows.len() + 1;
    while rows.iter().any(|v| pid(v) == format!("{prefix}-{n}")) {
        n += 1;
    }
    format!("{prefix}-{n}")
}

fn change(s: &mut Studio, f: impl FnOnce(&mut Value)) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    let id = open_id(s);
    if let Some(p) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.iter_mut().find(|p| pid(p) == id))
    {
        f(p);
        save_document(s, doc);
    }
}

fn patch_step(s: &mut Studio, at: usize, f: impl FnOnce(&mut Value)) {
    change(s, |p| {
        if let Some(step) = p["steps"].get_mut(at) {
            f(step);
        }
    });
}

fn definitions(s: &Studio, kind: &str) -> Vec<Value> {
    let mut rows = document_map(s)
        .get(kind)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let extra: Vec<Value> = match kind {
        "resources" => sheet_rows(s),
        "tracks" => sheet_rows(s)
            .into_iter()
            .filter(|row| row["sheet"] == "tracks")
            .collect(),
        _ => Vec::new(),
    };
    for row in extra {
        let id = pid(&row);
        if omitted(s, kind, &id) {
            continue;
        }
        if !rows.iter().any(|have| pid(have) == id) {
            rows.push(row);
        }
    }
    rows
}

fn omitted_in(doc: &serde_json::Map<String, Value>, kind: &str, id: &str) -> bool {
    doc.get("presents")
        .and_then(|presents| presents.get("studio_omitted"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|row| row.as_str() == Some(&format!("{kind}:{id}")))
}

fn omitted(s: &Studio, kind: &str, id: &str) -> bool {
    omitted_in(&document_map(s), kind, id)
}

fn omit_sheet_value(doc: &mut serde_json::Map<String, Value>, kind: &str, id: &str) {
    let presents = doc.entry("presents").or_insert_with(|| json!({}));
    let Some(map) = presents.as_object_mut() else {
        return;
    };
    let rows = map.entry("studio_omitted").or_insert_with(|| json!([]));
    let Some(list) = rows.as_array_mut() else {
        return;
    };
    let key = format!("{kind}:{id}");
    if !list.iter().any(|row| row.as_str() == Some(&key)) {
        list.push(json!(key));
    }
}

/// Character fields and tracks, in the shape a procedure resource uses.
fn sheet_rows(s: &Studio) -> Vec<Value> {
    let Some(book) = s.open_book_doc() else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    for key in ["fields", "tracks"] {
        let Some(list) = book.character.get(key).and_then(Value::as_array) else {
            continue;
        };
        for row in list {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if id.is_empty() {
                continue;
            }
            let initial = row.get("initial").and_then(Value::as_i64).unwrap_or(0);
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| pretty(&id));
            rows.push(json!({
                "id": id,
                "label": label,
                "type": "number",
                "initial": initial,
                "min": row.get("min").and_then(Value::as_i64).unwrap_or(0),
                "max": row.get("max").and_then(Value::as_i64).unwrap_or(6),
                "owner": "personal",
                "sheet": key,
            }));
        }
    }
    rows
}

fn number_values(s: &Studio) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Some(rows) = document_map(s).get("values").and_then(Value::as_array) {
        for row in rows {
            let id = pid(row);
            if !id.is_empty() {
                out.push((id, label_of(row)));
            }
        }
    }
    if s.compiles_from_rules() {
        if let Some(book) = s.open_book_doc() {
            for (key, value) in &book.mechanics {
                if key == "procedures" || family_setting(key) || value.as_i64().is_none() {
                    continue;
                }
                if out.iter().any(|(id, _)| id == key) {
                    continue;
                }
                out.push((key.clone(), key.clone()));
            }
        }
    }
    out
}

fn character_amount_in(s: &Studio, characters: &[Value], id: &str) -> Option<i64> {
    let prefer = s
        .drafts
        .get("@try.actor")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    if !prefer.is_empty() {
        let chosen = characters.iter().find(|person| {
            person.get("id").and_then(Value::as_str) == Some(prefer.as_str())
                || person.get("name").and_then(Value::as_str) == Some(prefer.as_str())
        });
        // A missing value belongs to this actor. Never borrow another sheet.
        return chosen.and_then(|person| person.get(id).and_then(Value::as_i64));
    }
    match characters {
        [only] => only.get(id).and_then(Value::as_i64),
        _ => None,
    }
}

/// A sheet field or track becomes a resource the runner can read. Tracks can also advance.
fn ensure_sheet_row(s: &mut Studio, id: &str) {
    let Some(row) = sheet_rows(s).into_iter().find(|row| pid(row) == id) else {
        return;
    };
    let track = row["sheet"] == "tracks";
    let mut stored = row.clone();
    stored["sheet"] = if track {
        json!({"track":id})
    } else {
        json!({"field":id})
    };
    let mut doc = document_map(s);
    if !omitted(s, "resources", id) {
        ensure_row(&mut doc, "resources", stored);
    }
    if track && !omitted(s, "tracks", id) {
        ensure_row(
            &mut doc,
            "tracks",
            json!({
                "id": id,
                "label": row["label"],
                "type": "number",
                "min": row["min"],
                "max": row["max"],
                "initial": row["initial"],
            }),
        );
    }
    save_document(s, doc);
}

/// Project a chosen character into the transient Try It document only.
pub(super) fn preview_sheet(s: &Studio, doc: &mut serde_json::Map<String, Value>) {
    let Some(book) = s.open_book_doc() else {
        return;
    };
    let sheet = sheet_rows(s);
    if let Some(resources) = doc.get_mut("resources").and_then(Value::as_array_mut) {
        for resource in resources {
            let (kind, key) = if let Some(key) = resource["sheet"]["field"].as_str() {
                ("fields", key)
            } else if let Some(key) = resource["sheet"]["track"].as_str() {
                ("tracks", key)
            } else {
                continue;
            };
            if let Some(source) = sheet
                .iter()
                .find(|source| source["sheet"] == kind && source["id"] == key)
            {
                resource["initial"] = character_amount_in(s, &book.characters, key)
                    .map(Value::from)
                    .unwrap_or_else(|| source["initial"].clone());
            }
        }
    }
}

/// Materialise sheet declarations and Engine numbers without a player's private values.
pub(crate) fn apply_sheet(s: &Studio, doc: &mut serde_json::Map<String, Value>) {
    for row in sheet_rows(s) {
        let track = row["sheet"] == "tracks";
        let id = pid(&row);
        let omitted_resource = omitted_in(doc, "resources", &id);
        let omitted_track = omitted_in(doc, "tracks", &id);
        if !omitted_resource {
            let mut stored = row.clone();
            stored["sheet"] = if track {
                json!({"track":row["id"]})
            } else {
                json!({"field":row["id"]})
            };
            ensure_row(doc, "resources", stored);
        }
        if track && !omitted_track {
            ensure_row(
                doc,
                "tracks",
                json!({
                    "id": row["id"],
                    "label": row["label"],
                    "type": "number",
                    "min": row["min"],
                    "max": row["max"],
                    "initial": row["initial"],
                }),
            );
        }
    }
    if !s.compiles_from_rules() {
        return;
    }
    let Some(book) = s.open_book_doc() else {
        return;
    };
    for (key, value) in &book.mechanics {
        let Some(amount) = value.as_i64() else {
            continue;
        };
        if key == "procedures" || family_setting(key) {
            continue;
        }
        ensure_row(
            doc,
            "values",
            json!({"id": key, "label": key, "type": "number", "initial": amount}),
        );
    }
    let cards = book
        .kit
        .table("cards")
        .iter()
        .map(|(id, row)| json!({"id": id, "name": row.get("name").and_then(Value::as_str).unwrap_or(id.as_str())}))
        .collect::<Vec<_>>();
    if !cards.is_empty() {
        ensure_zone(doc, "draw", cards);
        ensure_zone(doc, "hand", Vec::new());
        ensure_zone(doc, "discard", Vec::new());
    }
    let tokens = book
        .kit
        .table("tokens")
        .iter()
        .map(|(id, row)| json!({"id": id, "name": row.get("name").and_then(Value::as_str).unwrap_or(id.as_str())}))
        .collect::<Vec<_>>();
    if !tokens.is_empty() {
        ensure_zone(doc, "bag", tokens);
    }
}

pub(crate) fn count(s: &Studio) -> usize {
    definitions(s, "resources").len() + definitions(s, "tracks").len()
}

fn stored_row(s: &Studio, kind: &str, id: &str) -> Option<Value> {
    document_map(s)
        .get(kind)
        .and_then(Value::as_array)
        .and_then(|rows| rows.iter().find(|row| pid(row) == id).cloned())
}

/// Sheet fields appear in the list before they are stored. Editing one writes it.
fn ensure_stored(s: &mut Studio, kind: &str, id: &str) {
    if stored_row(s, kind, id).is_some() {
        return;
    }
    if omitted(s, kind, id) {
        return;
    }
    if kind == "resources" || kind == "tracks" {
        ensure_sheet_row(s, id);
    }
}

fn visibility_caption(value: &str) -> &'static str {
    match value {
        "public" => "Everyone sees this",
        "gm" => "Only the GM sees this",
        _ => "This character sees this",
    }
}

fn sheet_caption(binding: &Value) -> Option<String> {
    if let Some(field) = binding.get("field").and_then(Value::as_str) {
        return Some(format!("Sheet field · {}", pretty(field)));
    }
    if let Some(track) = binding.get("track").and_then(Value::as_str) {
        return Some(format!("Sheet track · {}", pretty(track)));
    }
    if let Some(path) = binding.get("entry").and_then(Value::as_str) {
        return Some(format!("Made with the character · {path}"));
    }
    None
}

/// Stored rows use `{field}` or `{track}`. A sheet row that is not stored yet
/// still carries `fields` or `tracks` until the author edits it.
fn sheet_caption_of(row: &Value) -> Option<String> {
    if let Some(caption) = sheet_caption(&row["sheet"]) {
        return Some(caption);
    }
    match row["sheet"].as_str() {
        Some("fields") => Some(format!("Sheet field · {}", label_of(row))),
        Some("tracks") => Some(format!("Sheet track · {}", label_of(row))),
        _ => None,
    }
}

fn bound_to_sheet(row: &Value, field: &str, track: bool) -> bool {
    if track {
        row["sheet"]["track"] == field || (row["sheet"] == "tracks" && pid(row) == field)
    } else {
        row["sheet"]["field"] == field || (row["sheet"] == "fields" && pid(row) == field)
    }
}

/// The parts of the sheet with a number for each of several names.
fn creation_tables(s: &Studio) -> Vec<(String, String)> {
    s.open_book_doc()
        .map(|book| enedi_core::creation_plan::tables(&book.creation))
        .unwrap_or_default()
}

/// The numbers this book's own character creation works out.
fn creation_numbers(s: &Studio) -> Vec<(String, String)> {
    s.open_book_doc()
        .map(|book| enedi_core::creation_plan::numbers(&book.creation))
        .unwrap_or_default()
}

fn sheet_missing(s: &Studio, binding: &Value) -> Option<String> {
    let book = s.open_book_doc()?;
    if let Some(path) = binding.get("entry").and_then(Value::as_str) {
        let mut numbers = creation_numbers(s);
        numbers.extend(creation_tables(s));
        let found = numbers.iter().any(|(id, _)| id == path);
        if !found {
            return Some(format!(
                "Making a character no longer gives {}. Choose a number that exists, or keep the starting value.",
                pretty(path)
            ));
        }
    }
    if let Some(field) = binding.get("field").and_then(Value::as_str) {
        let found = book
            .character
            .get("fields")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(field));
        if !found {
            return Some(format!(
                "The sheet has no field named {}. Choose a field that exists, or keep the starting value.",
                pretty(field)
            ));
        }
    }
    if let Some(track) = binding.get("track").and_then(Value::as_str) {
        let found = book
            .character
            .get("tracks")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(track));
        if !found {
            return Some(format!(
                "The sheet has no track named {}. Choose a track that exists, or keep the starting value.",
                pretty(track)
            ));
        }
    }
    None
}

fn readers_of(s: &Studio, kind: &str, id: &str) -> Vec<(String, String)> {
    procedures(s)
        .into_iter()
        .filter(|proc| uses(proc, id, kind))
        .map(|proc| (pid(&proc), label_of(&proc)))
        .collect()
}

fn opening_for(person: &Value, resource: &Value) -> i64 {
    let fallback = resource["initial"].as_i64().unwrap_or(0);
    let id = pid(resource);
    if let Some(field) = resource["sheet"]["field"].as_str() {
        return person
            .get(field)
            .and_then(Value::as_i64)
            .unwrap_or(fallback);
    }
    if let Some(track) = resource["sheet"]["track"].as_str() {
        return person
            .get(track)
            .and_then(Value::as_i64)
            .unwrap_or(fallback);
    }
    if resource["sheet"] == "fields" || resource["sheet"] == "tracks" {
        return person.get(&id).and_then(Value::as_i64).unwrap_or(fallback);
    }
    fallback
}

/// Broken references the author can repair from Overview, Book, or Engine values.
pub(crate) fn dangling(s: &Studio) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let resources = definitions(s, "resources");
    let tracks = definitions(s, "tracks");
    let values = number_values(s);
    for proc in procedures(s) {
        let name = label_of(&proc);
        for cost in proc["cost"].as_array().into_iter().flatten() {
            if let Some(id) = cost["resource"].as_str() {
                if !resources.iter().any(|row| pid(row) == id) {
                    out.push((
                        format!("cost-{}-{id}", pid(&proc)),
                        format!("{name} spends a resource that is no longer defined. Add it in Engine values or remove the cost."),
                    ));
                }
            }
        }
        collect_missing_refs(&proc, &resources, &tracks, &values, &name, &mut out);
    }
    for resource in definitions(s, "resources") {
        if let Some(message) = sheet_missing(s, &resource["sheet"]) {
            out.push((format!("sheet-{}", pid(&resource)), message));
        }
        if resource["owner"] == "shared" && sheet_caption_of(&resource).is_some() {
            out.push((
                format!("owner-{}", pid(&resource)),
                format!(
                    "{} is shared by the table and also bound to a sheet. Keep the table owner and clear the sheet, or choose Each character and keep the sheet.",
                    label_of(&resource)
                ),
            ));
        }
    }
    let doc = Value::Object(document_map(s));
    if let Some(links) = doc["presents"]["studio_book"].as_object() {
        for (procedure, _) in links {
            if !procedures(s).iter().any(|row| pid(row) == *procedure) {
                out.push((
                    format!("book-{procedure}"),
                    "A Book passage points at a procedure that is gone. Link the passage again or restore the procedure.".into(),
                ));
            }
        }
    }
    out
}

fn collect_missing_refs(
    value: &Value,
    resources: &[Value],
    tracks: &[Value],
    values: &[(String, String)],
    name: &str,
    out: &mut Vec<(String, String)>,
) {
    match value {
        Value::Object(map) => {
            if let Some(id) = map.get("resource").and_then(Value::as_str) {
                if !resources.iter().any(|row| pid(row) == id)
                    && !out.iter().any(|(key, _)| key == &format!("resource-{id}"))
                {
                    out.push((
                        format!("resource-{id}"),
                        format!("{name} reads a resource that is no longer defined. Restore it in Engine values."),
                    ));
                }
            }
            if let Some(id) = map.get("track").and_then(Value::as_str) {
                if !tracks.iter().any(|row| pid(row) == id) {
                    out.push((
                        format!("track-{id}"),
                        format!("{name} reads a track that is no longer defined. Restore it in Engine values."),
                    ));
                }
            }
            if let Some(reference) = map.get("ref").and_then(Value::as_str) {
                if let Some(id) = reference.strip_prefix("value.") {
                    if !values.iter().any(|(have, _)| have == id) {
                        out.push((
                            format!("value-{id}"),
                            format!("{name} reads a number that is no longer defined. Add it in Engine values."),
                        ));
                    }
                }
            }
            for child in map.values() {
                collect_missing_refs(child, resources, tracks, values, name, out);
            }
        }
        Value::Array(items) => {
            for child in items {
                collect_missing_refs(child, resources, tracks, values, name, out);
            }
        }
        _ => {}
    }
}

fn remove_value(s: &mut Studio, kind: &str, id: &str) {
    let readers = readers_of(s, kind, id);
    if !readers.is_empty() {
        let names = readers
            .iter()
            .map(|(_, label)| label.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        s.status = format!("Keep this value. {names} still reads it. Remove those steps first.");
        return;
    }
    let sheet_backed = sheet_rows(s).iter().any(|row| {
        pid(row) == id && (kind == "resources" || (kind == "tracks" && row["sheet"] == "tracks"))
    });
    patch_doc(s, |doc| {
        if let Some(rows) = doc.get_mut(kind).and_then(Value::as_array_mut) {
            rows.retain(|row| pid(row) != id);
        }
        if sheet_backed {
            omit_sheet_value(doc, kind, id);
        }
    });
    remember(s, VALUE, "");
}

/// Overview, Book, and Engine share this consumer and dangling-link block.
pub(crate) fn has_broken_links(s: &Studio) -> bool {
    !dangling(s).is_empty()
}

pub(crate) fn binding_report(s: &Studio, k: &Kit, page: &str) -> El {
    let mut body = col().w_full().gap(8.0).key(format!("{page}-bindings"));
    let broken = dangling(s);
    if broken.is_empty() {
        body = body.child(shell::prose(
            k,
            "Every binding names a value that still exists.",
        ));
    } else {
        body = body.child(paper::label(k, "Dangling links"));
        for (key, message) in broken {
            body = body.child(shell::prose(k, &message).key(format!("{page}-dangling-{key}")));
        }
    }
    body = body.child(paper::label(k, "Consumers"));
    let mut any = false;
    for kind in ["resources", "tracks"] {
        for item in definitions(s, kind) {
            let id = pid(&item);
            let readers = readers_of(s, kind, &id);
            if readers.is_empty() {
                continue;
            }
            any = true;
            let names = readers
                .iter()
                .map(|(_, label)| label.clone())
                .collect::<Vec<_>>()
                .join(" · ");
            let open_kind = kind.to_string();
            let open_id = id.clone();
            body = body.child(paper::entry(
                k,
                format!("{page}-consumer-{kind}-{id}"),
                "C",
                &label_of(&item),
                &names,
                "Engine values",
                false,
                move |studio| open_definitions(studio, &open_kind, &open_id),
            ));
        }
    }
    if let Some(book) = s.open_book_doc() {
        for key in book.mechanics.keys() {
            if key == "procedures" || key == "pinned_check" {
                continue;
            }
            let readers: Vec<String> = procedures(s)
                .into_iter()
                .filter(|proc| reads_setting(proc, key))
                .map(|proc| label_of(&proc))
                .collect();
            if readers.is_empty() {
                continue;
            }
            any = true;
            let open = key.clone();
            body = body.child(paper::entry(
                k,
                format!("{page}-consumer-{key}"),
                "C",
                &pretty(key),
                &readers.join(" · "),
                "Engine values",
                false,
                move |studio| open_definitions(studio, "index", &open),
            ));
        }
    }
    if !any {
        body = body.child(shell::prose(
            k,
            "No procedure reads a resource, track, or number yet.",
        ));
    }
    let people = s
        .open_book_doc()
        .map(|book| book.characters.clone())
        .unwrap_or_default();
    if !people.is_empty() {
        body = body.child(paper::label(k, "Opening balances by seat"));
        for person in &people {
            let who = person
                .get("name")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .or_else(|| person.get("id").and_then(Value::as_str))
                .unwrap_or("Character");
            let seat = person
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or(who)
                .to_string();
            for (kind, item) in definitions(s, "resources")
                .into_iter()
                .map(|item| ("resources", item))
                .chain(
                    definitions(s, "tracks")
                        .into_iter()
                        .map(|item| ("tracks", item)),
                )
            {
                let id = pid(&item);
                let start = opening_for(person, &item);
                body = body.child(
                    shell::prose(k, &format!("{who} · {} {start}", label_of(&item)))
                        .key(format!("{page}-seat-{seat}-{kind}-{id}")),
                );
            }
        }
    }
    body
}

fn select_value(s: &mut Studio, kind: &str, id: &str) {
    if kind == "resources" || kind == "tracks" {
        ensure_stored(s, kind, id);
    }
    remember(s, SECTION, if kind == "facts" { "tracks" } else { kind });
    remember(s, KIND, kind);
    remember(s, VALUE, id);
    if kind == "cards" {
        seed_card_name(s, id);
    }
    s.inspector.set_open(true);
}

fn create_fact(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let taken = fact_rows(s);
    let id = unique(&taken, "fact");
    patch_doc(s, |doc| {
        let rows = doc.entry("facts").or_insert_with(|| json!([]));
        if let Some(list) = rows.as_array_mut() {
            list.push(json!({"id": id, "label": pretty(&id), "type": "fact"}));
        }
    });
    select_value(s, "facts", &id);
}

fn fact_form(s: &Studio, k: &Kit, id: &str) -> El {
    let Some(fact) = fact_rows(s).into_iter().find(|row| pid(row) == id) else {
        return col();
    };
    let prefix = format!("definition-{}-facts-{id}", s.book.as_deref().unwrap_or(""));
    let mut form = col()
        .w_full()
        .gap(8.0)
        .child(paper::label(k, "Edit fact"))
        .child(paper::lead(k, &label_of(&fact)))
        .child(paper::label(k, "Type"))
        .child(press(
            k,
            "Fact",
            format!("{prefix}-type-fact"),
            true,
            |_| {},
        ));
    if s.book_editable() {
        let name_id = id.to_string();
        form = form.child(pickers::text_line(
            k,
            s,
            &format!("{prefix}-name"),
            "Rename",
            move |studio, name| {
                if name.trim().is_empty() {
                    return;
                }
                let next = name.trim().to_string();
                patch_doc(studio, |doc| {
                    if let Some(rows) = doc.get_mut("facts").and_then(Value::as_array_mut) {
                        if let Some(row) = rows.iter_mut().find(|row| fact_id(row) == name_id) {
                            if row.is_string() {
                                *row = json!({"id": name_id, "label": next, "type": "fact"});
                            } else {
                                row["label"] = json!(next);
                            }
                        }
                    }
                });
            },
        ));
        let readers: Vec<(String, String)> = procedures(s)
            .into_iter()
            .filter(|proc| proc["available"]["fact"] == id)
            .map(|proc| (pid(&proc), label_of(&proc)))
            .collect();
        form = form.child(paper::label(k, "Readers"));
        if readers.is_empty() {
            form = form.child(shell::prose(k, "No procedure requires this fact yet."));
        } else {
            for (proc_id, label) in readers {
                form = form.child(press(
                    k,
                    &label,
                    format!("{prefix}-reader-{proc_id}"),
                    false,
                    move |studio| jump_to(studio, &proc_id),
                ));
            }
        }
    }
    form
}

fn create_value(s: &mut Studio, kind: &str) {
    if !s.book_editable() {
        return;
    }
    let taken = definitions(s, kind);
    let mut doc = document_map(s);
    let Some(rows) = doc.entry(kind).or_insert_with(|| json!([])).as_array_mut() else {
        return;
    };
    let track = kind == "tracks";
    let id = unique(&taken, if track { "track" } else { "resource" });
    let initial = if track { 0 } else { 1 };
    let mut v = json!({"id":id,"label":pretty(&id),"type":"number","initial":initial,"min":0,"max":6,"visibility":"owner"});
    if !track {
        v["owner"] = json!("personal");
    } else {
        v["visibility"] = json!("public");
    }
    rows.push(v);
    save_document(s, doc);
    select_value(s, kind, &id);
}

fn patch_value(s: &mut Studio, kind: &str, id: &str, field: &str, value: Value) {
    ensure_stored(s, kind, id);
    let mut doc = document_map(s);
    if let Some(item) = doc
        .get_mut(kind)
        .and_then(Value::as_array_mut)
        .and_then(|a| a.iter_mut().find(|v| pid(v) == id))
    {
        match item.as_object_mut() {
            Some(held) if value.is_null() => _ = held.remove(field),
            _ => item[field] = value,
        }
        save_document(s, doc);
    }
}

fn patch_sheet(s: &mut Studio, id: &str, binding: Option<Value>) {
    ensure_stored(s, "resources", id);
    let mut doc = document_map(s);
    if let Some(item) = doc
        .get_mut("resources")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.iter_mut().find(|row| pid(row) == id))
    {
        if binding.is_some() && item["owner"] == "shared" {
            s.status = "A sheet binding belongs to each character. Choose Each character to bind the sheet, or keep The table and leave the starting value.".into();
            return;
        }
        if let Some(map) = item.as_object_mut() {
            map.remove("each");
        }
        match binding {
            Some(sheet) => item["sheet"] = sheet,
            None => {
                if let Some(map) = item.as_object_mut() {
                    map.remove("sheet");
                    map.remove("missing");
                    map.remove("read");
                }
            }
        }
        save_document(s, doc);
    }
}

pub(crate) fn overview(s: &Studio, k: &Kit) -> El {
    let mut links = row().w_full().flex_wrap().gap(8.0);
    if s.book_editable() {
        links = links.child(press(
            k,
            "+ Procedure",
            "overview-new-action",
            true,
            add_procedure_from_overview,
        ));
    }
    let rows = procedures(s);
    let exposed = rows.iter().filter(|p| p["player_action"] == true).count();
    let mut actions = col().w_full().gap(6.0);
    if exposed == 0 {
        actions = actions.child(paper::lead(k, "Create a check, add a cost or rating in Engine values, then route its result to an effect."));
    } else {
        actions = actions.child(paper::label(k, "Player actions"));
        for (i, p) in rows
            .iter()
            .filter(|p| p["player_action"] == true)
            .enumerate()
        {
            let id = pid(p);
            let mut impact = Vec::new();
            for kind in ["resources", "tracks"] {
                for item in definitions(s, kind) {
                    if uses(p, &pid(&item), kind) {
                        impact.push(label_of(&item));
                    }
                }
            }
            if let Some(book) = s.open_book_doc() {
                for key in book.mechanics.keys().filter(|key| reads_setting(p, key)) {
                    impact.push(pretty(key));
                }
            }
            impact.extend(calls_of(p));
            let detail = if impact.is_empty() {
                cost_line(p)
            } else {
                impact.join(" · ")
            };
            actions = actions.child(paper::entry(
                k,
                format!("overview-action-{id}"),
                &(i + 1).to_string(),
                &label_of(p),
                &detail,
                "Preview",
                false,
                move |s| {
                    s.open_named_procedure(&id);
                    remember(s, TAB, "runner");
                },
            ));
        }
    }
    col()
        .w_full()
        .gap(8.0)
        .child(paper::label(k, "Working copy"))
        .child(
            links
                .child(press(k, "Engine", "overview-edit", false, |s| {
                    s.show_engine_procedures();
                    remember(s, OPEN, "");
                }))
                .child(press(
                    k,
                    "Engine values",
                    "overview-definitions",
                    false,
                    |s| {
                        s.show_engine_values();
                        remember(s, SECTION, "resources");
                    },
                ))
                .child(press(k, "Table Designer", "overview-table", false, |s| {
                    s.show_table_designer()
                })),
        )
        .child(paper::support(
            k,
            &format!(
                "{exposed} player actions · {} resources and tracks · {}",
                count(s),
                if s.dirty { "Unsaved changes" } else { "Saved" }
            ),
        ))
        .child(actions)
        .child(paper::hairline())
}

pub(crate) fn value_tabs(s: &Studio, k: &Kit) -> El {
    let raw = focus(s, SECTION);
    let section = match raw.as_str() {
        "book" => "book",
        "tracks" | "resources" => "tracks",
        "piles" | "zones" => "piles",
        "cards" => "cards",
        "dice" => "dice",
        "check" => "check",
        "play" => "play",
        _ => "rules",
    };
    paper::underline_tabs(
        k,
        "values-tab",
        &[
            ("book", "Book"),
            ("tracks", "Tracks"),
            ("piles", "Piles"),
            ("cards", "Cards"),
            ("rules", "Rules"),
            ("dice", "Dice"),
            ("check", "Check"),
            ("play", "Play"),
        ],
        section,
        |studio, kind| {
            remember(studio, SECTION, kind);
            if kind == "cards" {
                if let Some(id) = card_rows(studio).first().map(pid) {
                    seed_card_name(studio, &id);
                }
            }
        },
    )
}

pub(crate) fn values(s: &Studio, k: &Kit) -> Option<El> {
    let section = focus(s, SECTION);
    if section == "piles" || section == "zones" {
        return Some(piles::page(s, k));
    }
    if section == "play" {
        return Some(journeys_page::page(s, k));
    }
    if section == "dice" {
        return Some(dice::page(s, k));
    }
    if section == "check" {
        return Some(crate::pinned_checks::page(s, k));
    }
    if section == "book" {
        return Some(book_values(s, k));
    }
    if section == "cards" {
        return Some(card_values(s, k));
    }
    let (kind, title) = match section.as_str() {
        "index" => return settings_index(s, k),
        "resources" => ("resources", "Resource"),
        "tracks" => ("tracks", "Track"),
        _ => return None,
    };
    let mut body = col().w_full().gap(10.0).child(value_tabs(s, k));
    if kind == "tracks" || kind == "resources" {
        body = body.child(paper::label(k, "Resources and tracks"));
    }
    body = body
        .child(paper::lead(k, if kind == "resources" {
            "Spend a resource before a roll, add its balance to a check or restore it with an effect."
        } else {
            "Tracks are shared by the table. Advance one on an outcome and use its level to open another action."
        }));
    if s.book_editable() {
        if kind == "tracks" || kind == "resources" {
            body = body.child(press(
                k,
                "+ Resource",
                "value-create-resource",
                kind == "resources",
                |s| create_value(s, "resources"),
            ));
            body = body.child(press(
                k,
                "+ Track",
                "value-create-track",
                kind == "tracks",
                |s| create_value(s, "tracks"),
            ));
        } else {
            body = body.child(press(
                k,
                &format!("+ {title}"),
                "value-create",
                true,
                move |s| create_value(s, kind),
            ));
        }
        body = body.child(press(k, "+ Fact", "value-create-fact", false, create_fact));
    }
    let from = focus(s, "@binding.from");
    if !from.is_empty() {
        let index = focus(s, "@binding.step");
        let section = focus(s, "@binding.tab");
        body = body.child(press(
            k,
            "Return to procedure",
            "binding-return",
            false,
            move |s| {
                s.open_named_procedure(&from);
                remember(s, TAB, &section);
                remember(s, STEP, &index);
            },
        ));
    }
    let selected = focus(s, VALUE);
    let kinds: Vec<&str> = if kind == "tracks" || kind == "resources" {
        vec!["resources", "tracks"]
    } else {
        vec![kind]
    };
    let mut index = 0;
    for listed in kinds {
        for item in definitions(s, listed) {
            index += 1;
            let id = pid(&item);
            let mut desc = format!(
                "Number · Starting value {} of {}",
                item["initial"].as_i64().unwrap_or(0),
                item["max"].as_i64().unwrap_or(0)
            );
            if let Some(caption) = sheet_caption_of(&item) {
                desc = format!("{desc} · {caption}");
            }
            if let Some(visibility) = item["visibility"].as_str() {
                desc = format!("{desc} · {}", visibility_caption(visibility));
            }
            let readers = readers_of(s, listed, &id).len();
            if readers > 0 {
                desc = format!("{desc} · {readers} readers");
            }
            let picked = listed.to_string();
            body = body.child(paper::entry(
                k,
                format!("definition-{listed}-{id}"),
                &index.to_string(),
                &label_of(&item),
                &desc,
                if selected == id { "Editing" } else { "" },
                selected == id,
                move |s| select_value(s, &picked, &id),
            ));
        }
    }
    for fact in fact_rows(s) {
        index += 1;
        let id = pid(&fact);
        let picked = id.clone();
        body = body.child(paper::entry(
            k,
            format!("definition-facts-{id}"),
            &index.to_string(),
            &label_of(&fact),
            "Fact · Required knowledge",
            if selected == id { "Editing" } else { "" },
            selected == id,
            move |s| select_value(s, "facts", &picked),
        ));
    }
    if !selected.is_empty() {
        if fact_rows(s).iter().any(|row| pid(row) == selected) {
            body = body.child(fact_form(s, k, &selected));
        } else {
            let remembered = focus(s, KIND);
            let form_kind = if remembered == "tracks" || remembered == "resources" {
                remembered.as_str()
            } else if definitions(s, "resources")
                .iter()
                .any(|row| pid(row) == selected)
            {
                "resources"
            } else {
                "tracks"
            };
            body = body.child(definition_form(s, k, form_kind, &selected));
        }
    }
    body = body.child(binding_report(s, k, "values"));
    Some(paper::page(
        k,
        "engine-definitions",
        "Ruleset / Shared inputs",
        "Engine values",
        body,
    ))
}

fn definition_form(s: &Studio, k: &Kit, kind: &str, id: &str) -> El {
    let Some(v) = definitions(s, kind).into_iter().find(|row| pid(row) == id) else {
        return col();
    };
    let prefix = format!("definition-{}-{kind}-{id}", s.book.as_deref().unwrap_or(""));
    let heading = if kind == "tracks" {
        "Edit track"
    } else {
        "Edit resource"
    };
    let mut form = col()
        .w_full()
        .gap(8.0)
        .child(paper::label(k, heading))
        .child(paper::lead(k, &label_of(&v)));
    if s.book_editable() {
        let name_id = id.to_string();
        let name_kind = kind.to_string();
        form = form.child(pickers::text_line(
            k,
            s,
            &format!("{prefix}-name"),
            "Rename",
            move |studio, name| {
                if !name.trim().is_empty() {
                    patch_value(studio, &name_kind, &name_id, "label", json!(name.trim()));
                }
            },
        ));
        form = form.child(paper::label(k, "Type"));
        form = form.child(press(
            k,
            "Number",
            format!("{prefix}-type-number"),
            v.get("type").and_then(Value::as_str).unwrap_or("number") == "number",
            {
                let type_id = id.to_string();
                let type_kind = kind.to_string();
                move |studio| patch_value(studio, &type_kind, &type_id, "type", json!("number"))
            },
        ));
        form = form.child(paper::label(k, "Scope"));
        if kind == "resources" {
            let personal = id.to_string();
            let shared = id.to_string();
            form = form.child(press(
                k,
                "Each character",
                format!("{prefix}-personal"),
                matches!(v["owner"].as_str(), None | Some("personal")),
                move |studio| {
                    patch_value(studio, "resources", &personal, "owner", json!("personal"));
                },
            ));
            let located = id.to_string();
            form = form.child(press(
                k,
                "Each place",
                format!("{prefix}-place"),
                v["owner"] == "location",
                move |studio| keep_elsewhere(studio, &located, "location"),
            ));
            form = form.child(press(
                k,
                "The table",
                format!("{prefix}-shared"),
                v["owner"] == "shared",
                move |studio| keep_elsewhere(studio, &shared, "shared"),
            ));
            if v["owner"] == "location" {
                form = form.child(shell::prose(
                    k,
                    "Each place on the Play tab's Travel page keeps its own balance. Set what a place opens with there.",
                ));
            }
            if v["owner"] == "shared" {
                form = form.child(shell::prose(
                    k,
                    "The table keeps one balance. A sheet binding needs Each character.",
                ));
            }
        } else {
            form = form.child(shell::prose(k, "The table"));
        }
        if kind == "resources" {
            form = form.child(paper::label(k, "Sheet source"));
            form = form.child(shell::prose(
                k,
                "Choose a named field or track, or a number the character's own creation gives. Zero is a value.",
            ));
            let bound_none = sheet_caption_of(&v).is_none() && v["each"] != true;
            let clear_id = id.to_string();
            form = form.child(press(
                k,
                "Keep the starting value",
                format!("{prefix}-bind-none"),
                bound_none,
                move |studio| patch_sheet(studio, &clear_id, None),
            ));
            for row in sheet_rows(s) {
                let field = pid(&row);
                let track = row["sheet"] == "tracks";
                let caption = if track {
                    format!("Sheet track · {}", label_of(&row))
                } else {
                    format!("Sheet field · {}", label_of(&row))
                };
                let on = bound_to_sheet(&v, &field, track);
                let bind_id = id.to_string();
                let source = field.clone();
                form = form.child(press(
                    k,
                    &caption,
                    format!(
                        "{prefix}-bind-{}-{field}",
                        if track { "track" } else { "field" }
                    ),
                    on,
                    move |studio| {
                        let sheet = if track {
                            json!({"track": source})
                        } else {
                            json!({"field": source})
                        };
                        patch_sheet(studio, &bind_id, Some(sheet));
                    },
                ));
            }
            for (path, label) in creation_tables(s) {
                let bind_id = id.to_string();
                form = form.child(press(
                    k,
                    &format!("One for each name · {label}"),
                    format!("{prefix}-bind-each-{}", path.replace('.', "-")),
                    v["each"] == true && v["sheet"]["entry"] == path,
                    move |studio| {
                        patch_sheet(studio, &bind_id, Some(json!({"entry": path})));
                        patch_value(studio, "resources", &bind_id, "each", json!(true));
                    },
                ));
            }
            let bind_id = id.to_string();
            form = form.child(press(
                k,
                "One for each name · Filled in during play",
                format!("{prefix}-each"),
                v["each"] == true && v["sheet"].is_null(),
                move |studio| {
                    patch_sheet(studio, &bind_id, None);
                    patch_value(studio, "resources", &bind_id, "each", json!(true));
                },
            ));
            for (path, label) in creation_numbers(s) {
                let bind_id = id.to_string();
                form = form.child(press(
                    k,
                    &format!("Made with the character · {label}"),
                    format!("{prefix}-bind-entry-{}", path.replace('.', "-")),
                    v["sheet"]["entry"] == path,
                    move |studio| {
                        patch_sheet(studio, &bind_id, Some(json!({"entry": path})));
                    },
                ));
            }
            if let Some(message) = sheet_missing(s, &v["sheet"]) {
                form = form.child(shell::prose(k, &message).key(format!("{prefix}-sheet-missing")));
            }
            if sheet_caption_of(&v).is_some() {
                form = form.child(paper::label(k, "If the sheet has no number"));
                for (value, caption) in [
                    ("optional", "Keep the starting value"),
                    ("required", "Require the sheet"),
                ] {
                    let miss_id = id.to_string();
                    form = form.child(press(
                        k,
                        caption,
                        format!("{prefix}-missing-{value}"),
                        v["missing"].as_str().unwrap_or("optional") == value,
                        move |studio| {
                            patch_value(studio, "resources", &miss_id, "missing", json!(value))
                        },
                    ));
                }
                form = form.child(paper::label(k, "When the sheet is read"));
                for (value, caption) in [
                    ("seed", "Seed once"),
                    ("execution", "Read at execution"),
                    ("linked", "Keep it on the sheet"),
                ] {
                    let read_id = id.to_string();
                    form = form.child(press(
                        k,
                        caption,
                        format!("{prefix}-read-{value}"),
                        v["read"].as_str().unwrap_or("seed") == value,
                        move |studio| {
                            patch_value(studio, "resources", &read_id, "read", json!(value))
                        },
                    ));
                }
                form = form.child(shell::prose(
                    k,
                    "Seed once fills the balance the first time. Read at execution uses the current sheet on each action. Keep it on the sheet also writes the number back when an action changes it.",
                ));
            }
        }
        form = form.child(paper::label(k, "Visibility"));
        for (value, caption) in [
            ("public", "Everyone sees this"),
            ("owner", "This character sees this"),
            ("gm", "Only the GM sees this"),
        ] {
            let vis_id = id.to_string();
            let vis_kind = kind.to_string();
            let chosen = value;
            form = form.child(press(
                k,
                caption,
                format!("{prefix}-visibility-{value}"),
                v["visibility"].as_str().unwrap_or(if kind == "tracks" {
                    "public"
                } else {
                    "owner"
                }) == value,
                move |studio| patch_value(studio, &vis_kind, &vis_id, "visibility", json!(chosen)),
            ));
        }
        if kind == "resources" {
            let (aside, own) = (v["aside"] == true, id.to_string());
            form = form.child(pickers::switch(
                k,
                "Only the rules use this, so leave it off the play panel",
                &format!("{prefix}-aside"),
                aside,
                move |studio| patch_value(studio, "resources", &own, "aside", json!(!aside)),
            ));
        }
        for (key, title) in [
            ("initial", "Starting value"),
            ("min", "Minimum"),
            ("max", "Maximum"),
        ] {
            let value_id = id.to_string();
            let value_kind = kind.to_string();
            form = form.child(pickers::number(
                k,
                s,
                &format!("{prefix}-{key}"),
                title,
                v[key].as_i64().unwrap_or(0),
                if kind == "resources" { -9999 } else { 0 }..=9999,
                move |studio, next| patch_value(studio, &value_kind, &value_id, key, json!(next)),
            ));
        }
        if kind == "resources" {
            let own = id.to_string();
            form = form.child(pickers::number_opt(
                k,
                s,
                &format!("{prefix}-out-at"),
                "Counts as run out at (empty is the minimum)",
                v["out_at"].as_i64(),
                -9999..=9999,
                true,
                move |studio, next| patch_value(studio, "resources", &own, "out_at", json!(next)),
            ));
        }
        if kind == "tracks" {
            let personal = id.to_string();
            let table = id.to_string();
            form = form.child(paper::label(k, "Scope"));
            form = form.child(press(
                k,
                "Each character",
                format!("{prefix}-personal"),
                v["owner"].as_str() == Some("personal"),
                move |studio| {
                    patch_value(studio, "tracks", &personal, "owner", json!("personal"));
                },
            ));
            form = form.child(press(
                k,
                "The table",
                format!("{prefix}-shared"),
                v["owner"].as_str() != Some("personal"),
                move |studio| {
                    patch_doc(studio, |doc| {
                        if let Some(row) = doc
                            .get_mut("tracks")
                            .and_then(Value::as_array_mut)
                            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == table))
                        {
                            if let Some(map) = row.as_object_mut() {
                                map.remove("owner");
                                map.remove("other_write");
                            }
                        }
                    });
                },
            ));
        }
        if (kind == "resources" && v["owner"].as_str() != Some("shared"))
            || (kind == "tracks" && v["owner"].as_str() == Some("personal"))
        {
            let permitted = v["other_write"] == true;
            let permit_id = id.to_string();
            let permit_kind = kind.to_string();
            form = form.child(press(
                k,
                if permitted {
                    "Block changes by other characters"
                } else {
                    "Allow changes by other characters"
                },
                format!("{prefix}-other-write"),
                permitted,
                move |studio| {
                    if !permitted {
                        patch_value(studio, &permit_kind, &permit_id, "owner", json!("personal"));
                    }
                    patch_value(
                        studio,
                        &permit_kind,
                        &permit_id,
                        "other_write",
                        json!(!permitted),
                    );
                },
            ));
        }
        let readers = readers_of(s, kind, id);
        form = form.child(paper::label(k, "Readers"));
        if readers.is_empty() {
            form = form.child(shell::prose(k, "No procedure uses this value yet."));
        } else {
            for (proc_id, label) in &readers {
                let jump = proc_id.clone();
                form = form.child(press(
                    k,
                    label,
                    format!("{prefix}-reader-{proc_id}"),
                    false,
                    move |studio| jump_to(studio, &jump),
                ));
            }
        }
        let remove_id = id.to_string();
        let remove_kind = kind.to_string();
        form = form.child(press(
            k,
            "Remove this value",
            format!("{prefix}-remove"),
            false,
            move |studio| remove_value(studio, &remove_kind, &remove_id),
        ));
    }
    form
}

fn jump_to(s: &mut Studio, procedure: &str) {
    jump(s, procedure, None);
}

fn book_values(s: &Studio, k: &Kit) -> El {
    let selected = focus(s, VALUE);
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(value_tabs(s, k))
        .child(
            row()
                .w_full()
                .center_y()
                .child(paper::label(k, "Book definitions").grow(1.0))
                .child(press(k, "+ Entry", "values-book-new", false, |studio| {
                    studio.show_book_nav()
                })),
        )
        .child(paper::lead(
            k,
            "Choose a definition to edit its source and follow the steps that read it.",
        ));
    let book = s.open_book_doc();
    let entries = book
        .iter()
        .flat_map(|book| book.chapters.iter())
        .flat_map(|chapter| {
            chapter.entries.iter().filter_map(|entry| {
                if !matches!(entry.kind.as_str(), "stats" | "track" | "clock" | "bound") {
                    return None;
                }
                let title = entry.display_title().trim().to_string();
                if title.is_empty() {
                    return None;
                }
                Some((
                    chapter.id.clone(),
                    entry.id.clone(),
                    title,
                    entry.kind.clone(),
                ))
            })
        });
    for (chapter, id, title, kind) in entries {
        let on = selected == id;
        body = body.child(paper::entry(
            k,
            format!("book-value-{id}"),
            "B",
            &title,
            &kind,
            "",
            on,
            move |studio| {
                remember(studio, SECTION, "book");
                remember(studio, VALUE, &id);
                remember(studio, "@engine.book_chapter", &chapter);
                studio.inspector.set_open(true);
            },
        ));
    }
    paper::page(
        k,
        "engine-definitions",
        "Ruleset / Shared inputs",
        "Engine values",
        body,
    )
}

fn jump(s: &mut Studio, procedure: &str, index: Option<usize>) {
    s.open_named_procedure(procedure);
    if let Some(i) = index {
        remember(s, STEP, &i.to_string());
    } else {
        remember(s, TAB, "details");
    }
}

fn uses(value: &Value, id: &str, kind: &str) -> bool {
    let key = if kind == "tracks" {
        "track"
    } else {
        "resource"
    };
    match value {
        Value::Object(obj) => {
            obj.get(key).and_then(Value::as_str) == Some(id)
                || obj
                    .get("ref")
                    .and_then(Value::as_str)
                    .is_some_and(|r| r == format!("{key}.{id}"))
                || obj.values().any(|v| uses(v, id, kind))
        }
        Value::Array(items) => items.iter().any(|v| uses(v, id, kind)),
        _ => false,
    }
}

pub(crate) fn value_inspector(s: &Studio, k: &Kit) -> Option<El> {
    let section = focus(s, SECTION);
    if section == "piles" || section == "zones" {
        return Some(piles::inspector(s, k));
    }
    if section == "play" {
        return Some(journeys_page::inspector(s, k));
    }
    if section == "cards" {
        return Some(piles::card_inspector(s, k, &selected_card(s)));
    }
    if section == "dice" {
        return Some(dice::inspector(s, k));
    }
    if section == "check" {
        return Some(crate::pinned_checks::inspector(s, k));
    }
    if section == "book" {
        let id = focus(s, VALUE);
        let chapter = focus(s, "@engine.book_chapter");
        let title = s
            .open_book_doc()
            .and_then(|book| {
                book.chapters
                    .iter()
                    .find(|row| row.id == chapter)
                    .and_then(|row| row.entries.iter().find(|entry| entry.id == id))
                    .map(|entry| entry.display_title().to_string())
            })
            .unwrap_or_else(|| "Engine value".into());
        let mut panel = col()
            .w_full()
            .min_w(0.0)
            .padding(16.0)
            .gap(10.0)
            .child(shell::kicker(k, "Engine value"))
            .child(shell::stack_title(k, &title));
        if !id.is_empty() {
            let open_chapter = chapter.clone();
            let open_id = id.clone();
            panel = panel.child(follow(
                k,
                "values-open-book".into(),
                "Open in Book",
                move |studio| {
                    studio.show_book_nav();
                    studio.open_chapter(&open_chapter);
                    studio.select_entry(&open_id);
                },
            ));
        }
        return Some(shell::scrolling(panel.child(shell::prose(
            k,
            "Open the Book entry to edit the wording. The steps that read it stay on Engine.",
        ))));
    }
    if section == "index" {
        return setting_editor(s, k);
    }
    if section != "resources" && section != "tracks" {
        return None;
    }
    let id = focus(s, VALUE);
    let remembered = focus(s, KIND);
    let kind = if remembered == "resources" || remembered == "tracks" {
        remembered.as_str()
    } else if definitions(s, "resources").iter().any(|row| pid(row) == id) {
        "resources"
    } else if definitions(s, "tracks").iter().any(|row| pid(row) == id) {
        "tracks"
    } else if section == "tracks" {
        "tracks"
    } else {
        "resources"
    };
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Live preview"))
        .child(paper::side_title(k, "Opening balances"));
    let people: Vec<serde_json::Value> = s
        .open_book_doc()
        .map(|book| book.characters.clone())
        .unwrap_or_default();
    let rows = definitions(s, "resources")
        .into_iter()
        .chain(definitions(s, "tracks"))
        .collect::<Vec<_>>();
    if people.is_empty() {
        for row in &rows {
            panel = panel.child(shell::prose(
                k,
                &format!("{} {}", label_of(row), row["initial"].as_i64().unwrap_or(0)),
            ));
        }
    } else {
        for person in &people {
            let name = person
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or("Character");
            for row in &rows {
                let start = opening_for(person, row);
                panel = panel.child(shell::prose(
                    k,
                    &format!("{name} · {} {start}", label_of(row)),
                ));
            }
        }
    }
    if s.book_editable() {
        panel = panel.child(paper::command(
            k,
            if kind == "tracks" {
                "Add a track"
            } else {
                "Add a resource"
            },
            "value-add-track",
            true,
            true,
            {
                let created = if kind == "tracks" {
                    "tracks"
                } else {
                    "resources"
                };
                move |studio| create_value(studio, created)
            },
        ));
    }
    if id.is_empty() {
        return Some(shell::scrolling(panel));
    }
    panel = panel.child(shell::kicker(k, "Referenced by"));
    let mut linked = false;
    for p in procedures(s) {
        let name = pid(&p);
        if uses(&p["cost"], &id, kind) || uses(&p["available"], &id, kind) {
            linked = true;
            let proc_id = name.clone();
            panel = panel.child(follow(
                k,
                format!("dep-{name}-cost"),
                &format!("{} · Requirements", label_of(&p)),
                move |s| jump(s, &proc_id, None),
            ));
        }
        for (at, step) in p["steps"].as_array().into_iter().flatten().enumerate() {
            if !uses(step, &id, kind) {
                continue;
            }
            linked = true;
            let proc_id = name.clone();
            panel = panel.child(follow(
                k,
                format!("dep-{name}-{at}"),
                &format!("{} · Step {}", label_of(&p), at + 1),
                move |s| jump(s, &proc_id, Some(at)),
            ));
        }
    }
    if !linked {
        panel = panel.child(shell::prose(k, "No procedure uses this value yet."));
    }
    Some(shell::scrolling(panel.child(follow(
        k,
        "definition-engine".into(),
        "Open Engine",
        |s| s.show_engine_procedures(),
    ))))
}

pub(crate) fn new_action(s: &mut Studio) {
    s.show_engine_procedures();
    add_check(s);
    remember(s, TAB, "details");
}

fn add_procedure_from_overview(s: &mut Studio) {
    s.show_engine_procedures();
    crate::procedure_ui::add_procedure(s);
    remember(s, TAB, "details");
}

/// The place and name of each number this procedure takes.
fn number_inputs(p: &Value) -> Vec<(usize, String)> {
    p["inputs"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, slot)| slot["type"] == "number" && slot["name"] != "actor")
        .filter_map(|(at, slot)| Some((at, slot["name"].as_str()?.to_string())))
        .collect()
}

fn clear_source(p: &mut Value, at: usize) {
    if let Some(slot) = p["inputs"][at].as_object_mut() {
        slot.remove("source");
    }
}

/// Every number a player action can read, as the reference it stores.
fn number_sources(s: &Studio) -> Vec<(String, String)> {
    let switches: Vec<String> = definitions(s, "values")
        .iter()
        .filter(|row| row["type"].as_str().unwrap_or("number") != "number")
        .map(pid)
        .collect();
    let balances = definitions(s, "resources")
        .into_iter()
        .map(|row| (format!("resource.{}", pid(&row)), label_of(&row)));
    let settings = number_values(s)
        .into_iter()
        .filter(|(id, _)| !switches.contains(id))
        .map(|(id, label)| (format!("value.{id}"), format!("Setting · {label}")));
    let doc = Value::Object(document_map(s));
    let table = enedi_core::teams::names(&doc);
    let turns = enedi_core::turns::refs(&doc);
    let hands = enedi_core::matches::refs(&doc);
    balances
        .chain(settings)
        .chain(table)
        .chain(turns)
        .chain(hands)
        .chain(enedi_core::modules::refs(&doc))
        .collect()
}

/// Store the definition a source names. Studio lists some before they are saved.
fn store_source(s: &mut Studio, reference: &str) {
    if let Some(id) = reference.strip_prefix("resource.") {
        ensure_sheet_row(s, id);
    } else if let Some(id) = reference.strip_prefix("value.") {
        if let Some(amount) = s.mechanic(id).and_then(|value| value.as_i64()) {
            bind_number_value(s, id, amount);
        }
    }
}

fn source_choices(s: &Studio, k: &Kit, p: &Value) -> El {
    let mut body = col().w_full().gap(8.0);
    let sources = number_sources(s);
    for (at, name) in number_inputs(p) {
        if p["player_action"] != true {
            body = body.child(paper::support(
                k,
                &format!(
                    "{} comes from the procedure that calls this one.",
                    pretty(&name)
                ),
            ));
            continue;
        }
        let stored = p["inputs"][at]["source"]["ref"].as_str().unwrap_or("");
        let mut choices = row().w_full().gap(8.0).flex_wrap().child(press(
            k,
            "Not chosen",
            format!("unbind-input-{name}"),
            stored.is_empty(),
            move |s| change(s, |p| clear_source(p, at)),
        ));
        for (reference, label) in &sources {
            let picked = reference.clone();
            choices = choices.child(press(
                k,
                label,
                format!("bind-input-{name}-{reference}"),
                stored == reference,
                move |s| {
                    store_source(s, &picked);
                    change(s, |p| {
                        p["inputs"][at]["source"] = json!({"ref": picked});
                    });
                },
            ));
        }
        let note = if sources.iter().any(|(reference, _)| reference == stored) {
            "This number is read when the action starts, before any cost is paid."
        } else {
            "Choose a source before you publish."
        };
        body = body
            .child(paper::label(k, &format!("Source for {}", pretty(&name))))
            .child(choices)
            .child(paper::support(k, note));
    }
    body
}

/// Turn an older document's shared names into chosen sources the author can see.
/// A number with no match stays open, and publishing asks for it.
fn choose_sources(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let known: Vec<String> = number_sources(s).into_iter().map(|(id, _)| id).collect();
    let mut used = Vec::new();
    let mut doc = document_map(s);
    for p in doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .into_iter()
        .flatten()
        .filter(|p| p["player_action"] == true)
    {
        for (at, name) in number_inputs(p) {
            let found = [format!("resource.{name}"), format!("value.{name}")]
                .into_iter()
                .find(|reference| known.contains(reference));
            if let Some(reference) = found {
                p["inputs"][at]["source"] = json!({"ref": reference});
                used.push(reference);
            }
        }
    }
    doc.insert("binding_version".into(), json!(2));
    save_document(s, doc);
    for reference in &used {
        store_source(s, reference);
    }
}

pub(crate) fn details(s: &Studio, k: &Kit, p: &Value) -> El {
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(paper::label(k, "Who can start this procedure?"));
    if !s.book_editable() {
        return body
            .child(paper::lead(k, &when_line(p)))
            .child(paper::support(k, &cost_line(p)))
            .child(paper::support(
                k,
                "Make a working copy to change this procedure.",
            ));
    }
    let chosen = document_map(s).get("binding_version") == Some(&json!(2));
    let numbers = number_inputs(p);
    if !chosen && p["player_action"] == true && !numbers.is_empty() {
        body = body.child(press(
            k,
            "Choose where numbers come from",
            "choose-input-sources",
            false,
            choose_sources,
        ));
    }
    for (_, key) in numbers.iter().filter(|_| !chosen) {
        let key = key.as_str();
        if let Some(resource) = definitions(s, "resources").iter().find(|v| pid(v) == key) {
            body = body.child(paper::support(
                k,
                &format!(
                    "{} reads the actor’s {} balance",
                    pretty(key),
                    label_of(resource)
                ),
            ));
            continue;
        }
        let id = key.to_owned();
        let bound = definitions(s, "values").iter().any(|v| pid(v) == key);
        let n = s.mechanic(key).and_then(|v| v.as_i64());
        if bound && n.is_some() {
            body = body.child(press(
                k,
                &format!("{} · {}", pretty(key), n.unwrap_or_default()),
                format!("edit-input-{key}"),
                false,
                move |s| open_definitions(s, "index", &id),
            ));
        } else if s.compiles_from_rules()
            && (n.is_some() || s.mechanic(key).is_none())
            && key != "procedures"
        {
            body = body.child(press(
                k,
                &format!("Bind {} to Engine values", pretty(key)),
                format!("bind-input-{key}"),
                false,
                move |s| {
                    let mut doc = document_map(s);
                    let Some(values) = doc
                        .entry("values")
                        .or_insert_with(|| json!([]))
                        .as_array_mut()
                    else {
                        return;
                    };
                    if !bound {
                        values.push(json!({"id":id,"type":"number","initial":n.unwrap_or(0)}));
                    }
                    if n.is_none() {
                        s.set_mechanic(&id, json!(0));
                    }
                    save_document(s, doc);
                    open_definitions(s, "index", &id);
                },
            ));
        }
    }
    let mut roles = row().w_full().gap(8.0).flex_wrap();
    for (flag, title) in [(true, "Player action"), (false, "Internal call")] {
        roles = roles.child(press(
            k,
            title,
            format!("role-{flag}"),
            p["player_action"] == flag,
            move |s| {
                change(s, |p| {
                    p["player_action"] = json!(flag);
                    // An internal call takes its numbers from its caller.
                    for (at, _) in number_inputs(p).into_iter().filter(|_| !flag) {
                        clear_source(p, at);
                    }
                })
            },
        ));
    }
    body = body.child(roles).child(paper::support(k,
        "Player actions appear on procedure-backed tables. Internal procedures run through a call. Existing native rulesets keep their own dispatcher."));
    if chosen {
        body = body.child(source_choices(s, k, p));
    }
    body = body.child(paper::label(k, "Cost before resolution"));
    for (i, cost) in p["cost"].as_array().into_iter().flatten().enumerate() {
        let label = definitions(s, "resources")
            .iter()
            .find(|r| r["id"] == cost["resource"])
            .map(label_of)
            .unwrap_or_else(|| "Missing resource".into());
        body = body
            .child(pickers::number(
                k,
                s,
                &format!("{}-cost-{i}", pid(p)),
                &label,
                cost["amount"].as_i64().unwrap_or(1),
                1..=9999,
                move |s, n| change(s, |p| p["cost"][i]["amount"] = json!(n)),
            ))
            .child(press(
                k,
                "Remove cost",
                format!("delete-cost-{i}"),
                false,
                move |s| {
                    change(s, |p| {
                        if let Some(a) = p["cost"].as_array_mut() {
                            if i < a.len() {
                                a.remove(i);
                            }
                        }
                    })
                },
            ));
    }
    let mut costs = row().w_full().flex_wrap().gap(8.0);
    for r in definitions(s, "resources") {
        let id = pid(&r);
        if uses(&p["cost"], &id, "resources") {
            continue;
        }
        costs = costs.child(press(
            k,
            &format!("Spend {}", label_of(&r)),
            format!("spend-{id}"),
            false,
            move |s| {
                ensure_sheet_row(s, &id);
                change(s, |p| {
                    if p["cost"].is_null() {
                        p["cost"] = json!([]);
                    }
                    if let Some(a) = p["cost"].as_array_mut() {
                        a.push(json!({"resource":id,"amount":1}));
                    }
                });
            },
        ));
    }
    body = body
        .child(
            costs.child(press(k, "+ Resource", "go-resources", false, |s| {
                open_definitions(s, "resources", "");
            })),
        )
        .child(paper::label(k, "Availability"));
    if p.get("available").is_some() {
        let reads = p["available"]["of"][0]["ref"].as_str().unwrap_or("");
        let level = p["available"].pointer("/of/1/lit").and_then(Value::as_i64);
        if let Some(level) = level.filter(|_| !reads.starts_with("seat.")) {
            body = body.child(pickers::number(
                k,
                s,
                &format!("{}-guard", pid(p)),
                "Minimum level",
                level,
                0..=9999,
                |s, n| change(s, |p| p["available"]["of"][1]["lit"] = json!(n)),
            ));
        }
        body = body.child(press(k, "Clear requirement", "clear-guard", false, |s| {
            change(s, |p| {
                if let Some(obj) = p.as_object_mut() {
                    obj.remove("available");
                }
            })
        }));
    }
    let doc = Value::Object(document_map(s));
    for (list, part) in [("teams", "team"), ("roles", "role")] {
        for row in doc["table"][list].as_array().into_iter().flatten() {
            let reads = format!("seat.{part}.{}", pid(row));
            let on = p["available"]["of"][0]["ref"] == reads.as_str();
            body = body.child(press(
                k,
                &format!("Only for {}", label_of(row)),
                format!("guard-{part}-{}", pid(row)),
                on,
                move |s| {
                    change(s, |p| {
                        p["available"] = json!({"calc":"gte","of":[{"ref":reads},{"lit":1}]});
                    })
                },
            ));
        }
    }
    body = body.child(paper::label(k, "Required knowledge"));
    let facts = fact_rows(s);
    if facts.is_empty() {
        body = body.child(shell::prose(
            k,
            "Name a fact this action requires. The table learns it during play.",
        ));
    }
    for fact in &facts {
        let id = fact_id(fact);
        let on = p["available"]["fact"] == id.as_str();
        let pick = id.clone();
        body = body.child(press(
            k,
            &label_of(fact),
            format!("guard-fact-{id}"),
            on,
            move |s| change(s, |p| p["available"] = json!({"fact": pick})),
        ));
    }
    if let Some(required) = p["available"]["fact"].as_str() {
        if !facts.iter().any(|fact| fact_id(fact) == required) {
            let pick = required.to_string();
            body = body.child(press(
                k,
                &pretty(required),
                format!("guard-fact-{required}"),
                true,
                move |s| change(s, |p| p["available"] = json!({"fact": pick})),
            ));
            body = body.child(
                shell::prose(
                    k,
                    &format!(
                        "This action still requires {}. Add that fact, or clear the requirement.",
                        pretty(required)
                    ),
                )
                .key("guard-fact-unlisted"),
            );
        }
    }
    let fact_key = format!("guard-fact-{}-{}", s.book.as_deref().unwrap_or(""), pid(p));
    body = body
        .child(pickers::text_line(
            k,
            s,
            &fact_key,
            "New fact name",
            |_, _| {},
        ))
        .child(press(k, "Add this fact", "guard-fact", false, move |s| {
            let name = focus(s, &fact_key);
            let id = crate::model::slug(name.trim());
            if id.is_empty() {
                s.status = "Name the fact before this action can require it.".into();
                return;
            }
            patch_doc(s, |doc| {
                let rows = doc.entry("facts").or_insert_with(|| json!([]));
                if let Some(list) = rows.as_array_mut() {
                    if !list.iter().any(|row| fact_id(row) == id) {
                        list.push(json!({"id": id, "label": name.trim()}));
                    }
                }
            });
            change(s, |p| p["available"] = json!({"fact": id}));
        }));
    for other in procedures(s) {
        let id = pid(&other);
        if id == pid(p) {
            continue;
        }
        body = body.child(press(
            k,
            &format!("After {}", label_of(&other)),
            format!("after-{id}"),
            p["available"]["after"] == id.as_str(),
            move |s| change(s, |p| p["available"] = json!({"after":id})),
        ));
    }
    for track in definitions(s, "tracks") {
        let id = pid(&track);
        let path = format!("track.{id}");
        body = body.child(press(
            k,
            &format!("Require {}", label_of(&track)),
            format!("guard-{id}"),
            uses(&p["available"], &id, "tracks"),
            move |s| {
                change(s, |p| {
                    p["available"] = json!({"calc":"gte","of":[{"ref":path},{"lit":1}]});
                })
            },
        ));
    }
    body.child(press(k, "+ Track", "go-tracks", false, |s| {
        open_definitions(s, "tracks", "");
    }))
    .child(press(k, "Edit steps", "details-steps", true, |s| {
        remember(s, TAB, "steps")
    }))
}

fn append_effect(s: &mut Studio, at: usize, side: &'static str, effect: Value) {
    patch_step(s, at, |step| {
        if step[side].is_null() {
            step[side] = json!([]);
        }
        if let Some(items) = step[side].as_array_mut() {
            items.push(effect);
        }
    });
}

fn options(s: &Studio, k: &Kit, at: usize, side: &'static str) -> El {
    let mut list = col().w_full().gap(5.0);
    for kind in ["resources", "tracks"] {
        for item in definitions(s, kind) {
            let id = pid(&item);
            let op = if kind == "resources" {
                json!({"op":"adjust","resource":id,"amount":{"lit":1}})
            } else {
                json!({"op":"advance","track":id,"amount":{"lit":1}})
            };
            list = list.child(follow(
                k,
                format!("insert-{at}-{side}-{kind}-{id}"),
                &format!("+ Change {}", label_of(&item)),
                move |s| {
                    ensure_sheet_row(s, &id);
                    if side.is_empty() {
                        add_step(s, op.clone());
                    } else {
                        append_effect(s, at, side, op.clone());
                    }
                },
            ));
        }
    }
    for condition in document_conditions(s) {
        let id = pid(&condition);
        let turns = condition["turns"].as_i64().unwrap_or(1).max(1);
        list = list.child(follow(
            k,
            format!("insert-{at}-{side}-condition-{id}"),
            &format!("+ Apply {}", label_of(&condition)),
            move |s| {
                let effect =
                    json!({"op":"condition","id":id,"target":"self","duration":{"turns":turns}});
                if side.is_empty() {
                    add_step(s, effect);
                } else {
                    append_effect(s, at, side, effect);
                }
            },
        ));
    }
    list = list.child(follow(
        k,
        format!("insert-{at}-{side}-condition-new"),
        "+ New condition",
        move |s| {
            let id = next_condition(s);
            let stored = id.clone();
            patch_doc(s, move |doc| {
                if let Some(rows) = doc
                    .entry("conditions")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                {
                    let label = stored.clone();
                    rows.push(json!({"id":stored,"label":label,"turns":1}));
                }
            });
            let effect = json!({"op":"condition","id":id,"target":"self","duration":{"turns":1}});
            if side.is_empty() {
                add_step(s, effect);
            } else {
                append_effect(s, at, side, effect);
            }
        },
    ));
    for p in procedures(s) {
        let id = pid(&p);
        if id == open_id(s) {
            continue;
        }
        list = list.child(follow(
            k,
            format!("insert-{at}-{side}-call-{id}"),
            &format!("+ Call {}", label_of(&p)),
            move |s| {
                let call = json!({"op":"call","procedure":id,"max_depth":8});
                if side.is_empty() {
                    add_step(s, call);
                } else {
                    append_effect(s, at, side, call);
                }
            },
        ));
    }
    let key = format!(
        "fact-{}-{}-{at}-{side}",
        s.book.as_deref().unwrap_or(""),
        open_id(s)
    );
    list.child(pickers::text_line(k, s, &key, "Scenario fact ID", |_,_| {}))
        .child(follow(k, format!("grant-{at}-{side}"), "+ Teach acting character", move |s| {
            let fact = focus(s, &key);
            if fact.trim().is_empty() { s.status = "Enter the scenario fact ID.".into(); return; }
            let effect = json!({"op":"emit","for":"scenario","event":"learn","payload":{"fact":fact.trim()}});
            if side.is_empty() { add_step(s, effect); } else { append_effect(s, at, side, effect); }
        }))
}

fn bind_setting(s: &mut Studio, at: usize, id: &str, number: i64) {
    let mut doc = document_map(s);
    let Some(values) = doc
        .entry("values")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return;
    };
    if !values.iter().any(|row| pid(row) == id) {
        values.push(json!({"id":id,"type":"number","initial":number}));
    }
    let current = open_id(s);
    if let Some(step) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.iter_mut().find(|p| pid(p) == current))
        .and_then(|p| p["steps"].get_mut(at))
    {
        step["against"] = json!({"ref":format!("value.{id}")});
        save_document(s, doc);
    }
}

fn route_margin(s: &mut Studio, capture: &str, width: i64) {
    // All three branches read the same modified roll. Effects stay editable
    // with the normal branch editor and no extra roll or payment is made.
    let margin = json!({"read":capture, "reading":"margin"});
    for (label, test) in [
        ("Full", json!({"calc":"gte","of":[margin,{"lit":0}]})),
        (
            "Partial",
            json!({"all":[{"calc":"lt","of":[margin,{"lit":0}]},
            {"calc":"gte","of":[margin,{"lit":-width}]}]}),
        ),
        ("Miss", json!({"calc":"lt","of":[margin,{"lit":-width}]})),
    ] {
        add_step(
            s,
            json!({"op":"branch","label":format!("{label} · {capture}"),
            "when":test,"then":[{"op":"commit"}],"else":[]}),
        );
    }
}

fn difficulty_sources(s: &Studio, k: &Kit, at: usize, step: &Value) -> El {
    let mut body = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Difficulty source").color(shell::muted()));
    let reference = step["against"]["ref"].as_str().unwrap_or("");
    let gm = reference.starts_with("gm_target_");
    if gm {
        body = body.child(shell::prose(
            k,
            "Play waits for a GM ruling. The actor pays once.",
        ));
    }
    if gm || !reference.is_empty() {
        let old = reference.to_owned();
        body = body.child(press(
            k,
            "Use a fixed difficulty",
            format!("fixed-{at}"),
            false,
            move |s| {
                change(s, |p| {
                    let Some(steps) = p["steps"].as_array_mut() else {
                        return;
                    };
                    if at >= steps.len() {
                        return;
                    }
                    steps[at]["against"] = json!({"lit":4});
                    if gm
                        && at > 0
                        && steps[at - 1]["as"] == old.as_str()
                        && steps[at - 1]["op"] == "choice"
                    {
                        steps.remove(at - 1);
                    }
                });
                if gm {
                    remember(s, STEP, &at.saturating_sub(1).to_string());
                }
            },
        ));
    }
    if gm {
        return body;
    }
    if let Some(book) = s.open_book_doc() {
        for (key, value) in &book.mechanics {
            let Some(n) = value.as_i64() else { continue };
            let id = key.clone();
            body = body.child(press(
                k,
                &format!("{} · {n}", pretty(key)),
                format!("dc-{at}-{id}"),
                reference == format!("value.{key}"),
                move |s| bind_setting(s, at, &id, n),
            ));
        }
    }
    body.child(press(
        k,
        "Ask the GM at play",
        format!("gm-dc-{at}"),
        false,
        move |s| {
            change(s, |p| {
                let Some(steps) = p["steps"].as_array_mut() else {
                    return;
                };
                if at >= steps.len() {
                    return;
                }
                let mut sequence = 1;
                while steps
                    .iter()
                    .any(|v| v["as"] == format!("gm_target_{sequence}").as_str())
                {
                    sequence += 1;
                }
                let key = format!("gm_target_{sequence}");
                steps[at]["against"] = json!({"ref":key});
                steps.insert(
                    at,
                    json!({"op":"choice","as":key,"participant":"gm","type":"number",
                "prompt":"Set the difficulty for this check.",
                "external":{"domain":{"type":"integer","min":1,"max":100},"audience":"gm",
                    "timeout":"hold","continuation":"resume"}}),
                );
            });
            remember(s, STEP, &(at + 1).to_string());
        },
    ))
}

fn patch_doc(s: &mut Studio, f: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    f(&mut doc);
    save_document(s, doc);
}

fn fact_id(row: &Value) -> String {
    if let Some(id) = row.as_str() {
        return id.to_string();
    }
    pid(row)
}

fn fact_rows(s: &Studio) -> Vec<Value> {
    document_map(s)
        .get("facts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|row| {
            if row.is_string() {
                let id = row.as_str().unwrap_or("").to_string();
                json!({"id": id, "label": pretty(&id)})
            } else {
                row
            }
        })
        .collect()
}

fn document_conditions(s: &Studio) -> Vec<Value> {
    document_map(s)
        .get("conditions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn next_condition(s: &Studio) -> String {
    let rows = document_conditions(s);
    if rows.iter().all(|row| pid(row) != "marked") {
        return "marked".into();
    }
    next_id(&rows, "marked")
}

fn instrument_rows(s: &Studio) -> Vec<Value> {
    document_map(s)
        .get("instruments")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn face_caption(face: &Value, index: usize) -> String {
    let value = &face["value"];
    let shown = if let Some(number) = value["number"].as_i64() {
        number.to_string()
    } else if let Some(symbol) = value["symbol"].as_str() {
        symbol.to_string()
    } else if value == "blank" {
        "blank".into()
    } else {
        "face".into()
    };
    let weight = face["weight"].as_i64().unwrap_or(1);
    format!("{} · {shown} ×{weight}", index + 1)
}

fn write_faces(s: &mut Studio, at: usize, id: &str, faces: Value) {
    let sides = faces
        .as_array()
        .map(|rows| rows.len() as i64)
        .unwrap_or(2)
        .max(2);
    let key = id.to_string();
    patch_doc(s, |doc| {
        if let Some(row) = doc
            .get_mut("instruments")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == key))
        {
            row["faces"] = faces;
        }
    });
    patch_step(s, at, |step| {
        step["instrument"] = json!(id);
        step["sides"] = json!(sides);
    });
}

fn instrument_controls(s: &Studio, k: &Kit, at: usize, step: &Value) -> El {
    let mut body = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Instrument").color(shell::muted()));
    let current = step["instrument"].as_str().unwrap_or("");
    body = body.child(press(
        k,
        "Numbered faces",
        format!("instrument-clear-{at}"),
        current.is_empty(),
        move |s| {
            patch_step(s, at, |step| {
                step.as_object_mut().map(|map| map.remove("instrument"));
            });
        },
    ));
    for row in instrument_rows(s) {
        let id = pid(&row);
        let on = current == id;
        body = body.child(press(
            k,
            &label_of(&row),
            format!("instrument-pick-{id}"),
            on,
            move |s| {
                let faces = instrument_rows(s)
                    .into_iter()
                    .find(|row| pid(row) == id)
                    .and_then(|row| row.get("faces").cloned())
                    .unwrap_or_else(|| json!([]));
                let count = faces
                    .as_array()
                    .map(|rows| rows.len() as i64)
                    .unwrap_or(2)
                    .max(2);
                patch_step(s, at, |step| {
                    step["instrument"] = json!(id);
                    step["sides"] = json!(count);
                });
            },
        ));
    }
    body = body.child(press(
        k,
        "Use a custom die",
        "instrument-use",
        false,
        move |s| {
            let sides = {
                let doc = Value::Object(document_map(s));
                doc["procedures"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|row| pid(row) == open_id(s)))
                    .and_then(|proc| proc["steps"].get(at))
                    .and_then(|step| step["sides"].as_i64())
                    .filter(|n| (2..=1000).contains(n))
                    .unwrap_or(20)
            };
            let id = next_id(&instrument_rows(s), "die");
            let faces = json!(
                (1..=sides)
                    .map(|n| json!({"value":{"number":n},"weight":1}))
                    .collect::<Vec<_>>()
            );
            let stored = id.clone();
            patch_doc(s, move |doc| {
                if let Some(rows) = doc
                    .entry("instruments")
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                {
                    rows.push(json!({"id":stored,"label":stored,"faces":faces}));
                }
            });
            patch_step(s, at, |step| {
                step["instrument"] = json!(id);
                step["sides"] = json!(sides);
            });
        },
    ));
    let Some(id) = step["instrument"].as_str().map(str::to_owned) else {
        return body;
    };
    let Some(row) = instrument_rows(s).into_iter().find(|row| pid(row) == id) else {
        return body;
    };
    let faces = row["faces"].as_array().cloned().unwrap_or_default();
    let selected = focus(s, "@engine.instrument.face")
        .parse::<usize>()
        .unwrap_or(0)
        .min(faces.len().saturating_sub(1));
    body = body.child(shell::kicker(k, "Faces").color(shell::muted()));
    for (index, face) in faces.iter().enumerate() {
        body = body.child(press(
            k,
            &face_caption(face, index),
            format!("instrument-face-{index}"),
            index == selected,
            move |s| remember(s, "@engine.instrument.face", &index.to_string()),
        ));
    }
    if let Some(face) = faces.get(selected) {
        let kind = if face["value"]["number"].is_i64() {
            "number"
        } else if face["value"]["symbol"].is_string() {
            "symbol"
        } else {
            "blank"
        };
        for (name, label) in [
            ("number", "Number"),
            ("symbol", "Symbol"),
            ("blank", "Blank"),
        ] {
            let pick = id.clone();
            body = body.child(press(
                k,
                label,
                format!("instrument-kind-{name}"),
                kind == name,
                move |s| {
                    let mut faces = instrument_rows(s)
                        .into_iter()
                        .find(|row| pid(row) == pick)
                        .and_then(|row| row["faces"].as_array().cloned())
                        .unwrap_or_default();
                    let Some(face) = faces.get_mut(selected) else {
                        return;
                    };
                    let weight = face["weight"].as_i64().unwrap_or(1).max(1);
                    face["value"] = match name {
                        "number" => json!({"number": selected as i64 + 1}),
                        "symbol" => json!({"symbol": "omen"}),
                        _ => json!("blank"),
                    };
                    face["weight"] = json!(weight);
                    write_faces(s, at, &pick, json!(faces));
                },
            ));
        }
        if let Some(number) = face["value"]["number"].as_i64() {
            let pick = id.clone();
            body = body.child(pickers::number(
                k,
                s,
                &format!("instrument-{id}-value"),
                "Face value",
                number,
                -9999..=9999,
                move |s, n| {
                    let mut faces = instrument_rows(s)
                        .into_iter()
                        .find(|row| pid(row) == pick)
                        .and_then(|row| row["faces"].as_array().cloned())
                        .unwrap_or_default();
                    if let Some(face) = faces.get_mut(selected) {
                        face["value"] = json!({"number": n});
                        write_faces(s, at, &pick, json!(faces));
                    }
                },
            ));
        }
        if face["value"]["symbol"].is_string() {
            let pick = id.clone();
            let draft = format!("instrument-{id}-symbol");
            body = body.child(pickers::text_line(
                k,
                s,
                &draft,
                "Symbol",
                move |s, text| {
                    let text = text.trim().to_string();
                    if text.is_empty() {
                        return;
                    }
                    let mut faces = instrument_rows(s)
                        .into_iter()
                        .find(|row| pid(row) == pick)
                        .and_then(|row| row["faces"].as_array().cloned())
                        .unwrap_or_default();
                    if let Some(face) = faces.get_mut(selected) {
                        face["value"] = json!({"symbol": text});
                        write_faces(s, at, &pick, json!(faces));
                    }
                },
            ));
        }
        if let Some(weight) = face["weight"].as_i64() {
            let pick = id.clone();
            body = body.child(pickers::number(
                k,
                s,
                &format!("instrument-{id}-weight"),
                "Weight",
                weight,
                1..=9999,
                move |s, n| {
                    let mut faces = instrument_rows(s)
                        .into_iter()
                        .find(|row| pid(row) == pick)
                        .and_then(|row| row["faces"].as_array().cloned())
                        .unwrap_or_default();
                    if let Some(face) = faces.get_mut(selected) {
                        face["weight"] = json!(n);
                        write_faces(s, at, &pick, json!(faces));
                    }
                },
            ));
        }
    }
    let add = id.clone();
    let remove = id.clone();
    body = body
        .child(press(
            k,
            "Add a symbol face",
            "instrument-add-symbol",
            false,
            move |s| {
                let mut faces = instrument_rows(s)
                    .into_iter()
                    .find(|row| pid(row) == add)
                    .and_then(|row| row["faces"].as_array().cloned())
                    .unwrap_or_default();
                faces.push(json!({"value":{"symbol":"omen"},"weight":1}));
                write_faces(s, at, &add, json!(faces));
            },
        ))
        .child(press(
            k,
            "Remove last face",
            "instrument-remove-face",
            false,
            move |s| {
                let mut faces = instrument_rows(s)
                    .into_iter()
                    .find(|row| pid(row) == remove)
                    .and_then(|row| row["faces"].as_array().cloned())
                    .unwrap_or_default();
                if faces.len() <= 2 {
                    return;
                }
                faces.pop();
                write_faces(s, at, &remove, json!(faces));
            },
        ));
    body
}

fn expansion_range(s: &Studio, step: &Value) -> Option<(i64, i64)> {
    let (low, high) = if let Some(id) = step.get("instrument") {
        let die = instrument_rows(s)
            .into_iter()
            .find(|die| die["id"] == *id)?;
        let values = die["faces"]
            .as_array()?
            .iter()
            .map(|f| f["value"]["number"].as_i64())
            .collect::<Option<Vec<_>>>()?;
        (*values.iter().min()?, *values.iter().max()?)
    } else {
        (1, step["sides"].as_i64()?)
    };
    (low < high && high != 0).then_some((low.saturating_add(1), high))
}

fn expansion_controls(s: &Studio, k: &Kit, at: usize, step: &Value, prefix: &str) -> El {
    let mut panel = col().w_full().min_w(0.0).gap(6.0);
    let active = step.get("again").is_some() || step["explode"] == true;
    let bounds = expansion_range(s, step);
    if !active && (bounds.is_none() || step["against"].is_null() || step["count"]["lit"] != 1) {
        return panel;
    }
    let upper = bounds.map(|(_, high)| high);
    panel = panel.child(press(
        k,
        if active {
            "Remove extra rolls"
        } else {
            "Roll again on high faces"
        },
        format!("{prefix}-expand"),
        active,
        move |s| {
            patch_step(s, at, |step| {
                if let Some(map) = step.as_object_mut() {
                    map.remove("explode");
                    map.remove("again");
                    if !active && let Some(high) = upper {
                        map.insert("again".into(), json!(high));
                    }
                }
            })
        },
    ));
    if active {
        if let Some((low, high)) = bounds {
            let threshold = step["again"].as_i64().unwrap_or(high);
            panel = panel.child(pickers::number(
                k,
                s,
                &format!("{prefix}-again"),
                "Roll again at or above",
                threshold,
                low..=high,
                move |s, n| {
                    patch_step(s, at, |step| {
                        if let Some(map) = step.as_object_mut() {
                            map.remove("explode");
                        }
                        step["again"] = json!(n);
                    })
                },
            ));
            if threshold == 0 || !(low..=high).contains(&threshold) {
                panel = panel.child(shell::prose(
                    k,
                    &format!("Choose a threshold from {low} to {high}, excluding zero."),
                ));
            }
        } else {
            panel = panel.child(shell::prose(
                k,
                "Choose a die with two different numeric faces or remove extra rolls.",
            ));
        }
    }
    panel
}

fn adjustment_target(
    s: &Studio,
    k: &Kit,
    prefix: &str,
    at: usize,
    branch: Option<(&'static str, usize)>,
    step: &Value,
) -> El {
    let mut body = col().w_full().min_w(0.0).gap(6.0);
    if step["op"] != "adjust" || !step["amount"]["lit"].is_i64() {
        return body;
    }
    let Some(id) = step["resource"].as_str() else {
        return body;
    };
    let doc = document_map(s);
    let personal = doc
        .get("resources")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|r| pid(r) == id && r["owner"] == "personal")
        });
    let other = step["target"] == "other";
    if personal.is_none() && !other {
        return body;
    }
    let permitted = personal.is_some_and(|r| r["other_write"] == true);
    body = body.child(shell::prose(k, "Whose resource changes?"));
    for (name, target) in [("Acting character", false), ("Another character", true)] {
        if target && !permitted && !other {
            continue;
        }
        let key = if target { "other" } else { "self" };
        body = body.child(press(
            k,
            name,
            format!("{prefix}-{key}"),
            target == other && (target || !step["target"].is_object()),
            move |s| {
                patch_step(s, at, |parent| {
                    let child = match branch {
                        Some((side, index)) => &mut parent[side][index],
                        None => parent,
                    };
                    if target {
                        child["target"] = json!("other");
                    } else if let Some(row) = child.as_object_mut() {
                        row.remove("target");
                    }
                })
            },
        ));
    }
    if other && !permitted {
        body = body.child(shell::prose(
            k,
            "Blocked. Choose the acting character or allow changes to a personal resource.",
        ));
    }
    if let Some(resource) = personal {
        let id = id.to_owned();
        let verb = if permitted { "Block" } else { "Allow" };
        body = body
            .child(shell::prose(
                k,
                &format!(
                    "This permission applies to {} in every procedure.",
                    label_of(resource)
                ),
            ))
            .child(press(
                k,
                &format!("{verb} changes by other characters"),
                format!("{prefix}-permit"),
                false,
                move |s| {
                    patch_doc(s, |doc| {
                        if let Some(row) = doc
                            .get_mut("resources")
                            .and_then(Value::as_array_mut)
                            .and_then(|rows| {
                                rows.iter_mut()
                                    .find(|r| pid(r) == id && r["owner"].as_str() != Some("shared"))
                            })
                        {
                            if !permitted {
                                row["owner"] = json!("personal");
                            }
                            row["other_write"] = json!(!permitted);
                        }
                    })
                },
            ));
    }
    body
}

pub(crate) fn step_controls(s: &Studio, k: &Kit, at: usize, step: &Value) -> El {
    let mut body = col().w_full().min_w(0.0).gap(8.0);
    if !s.book_editable() {
        return body;
    }
    let prefix = format!(
        "step-{}-{}-{at}",
        s.book.as_deref().unwrap_or(""),
        open_id(s)
    );
    match step["op"].as_str().unwrap_or("") {
        "choice" => {
            let title = step["prompt"].as_str().unwrap_or("Decision prompt");
            body = body.child(pickers::text_line(
                k,
                s,
                &format!("{prefix}-question"),
                title,
                move |s, text| patch_step(s, at, |v| v["prompt"] = json!(text)),
            ));
            if step["participant"] == "gm" {
                body = body.child(shell::prose(
                    k,
                    "The GM answers on the GM desk. Play resumes at this step.",
                ));
                for field in ["min", "max"] {
                    if let Some(n) = step["external"]["domain"][field].as_i64() {
                        body = body.child(pickers::number(
                            k,
                            s,
                            &format!("{prefix}-{field}"),
                            &pretty(field),
                            n,
                            -9999..=9999,
                            move |s, n| {
                                patch_step(s, at, |v| v["external"]["domain"][field] = json!(n))
                            },
                        ));
                    }
                }
            } else if step["ask"].is_null()
                && !matches!(step["type"].as_str(), Some("text" | "card" | "face"))
            {
                // A player who writes or picks from their own things answers alone.
                body = body.child(super::choice_seats(s, k, at, step));
            }
        }
        "roll" => {
            if let Some(sides) = step["sides"].as_i64() {
                body = body.child(pickers::number(
                    k,
                    s,
                    &format!("{prefix}-sides"),
                    "Die sides",
                    sides,
                    2..=1000,
                    move |s, n| {
                        patch_step(s, at, |step| {
                            step["sides"] = json!(n);
                            if step.get("instrument").is_some() {
                                step.as_object_mut().map(|map| map.remove("instrument"));
                            }
                        })
                    },
                ));
            }
            body = body
                .child(expansion_controls(s, k, at, step, &prefix))
                .child(instrument_controls(s, k, at, step));
            for (field, title) in [("count", "Dice"), ("against", "Difficulty")] {
                if let Some(v) = step[field]["lit"].as_i64() {
                    body = body.child(pickers::number(
                        k,
                        s,
                        &format!("{prefix}-{field}"),
                        title,
                        v,
                        if field == "count" { 1..=100 } else { 0..=9999 },
                        move |s, n| patch_step(s, at, |step| step[field]["lit"] = json!(n)),
                    ));
                }
            }
            body = body.child(difficulty_sources(s, k, at, step));
            if let Some(name) = step["as"].as_str().filter(|_| !step["against"].is_null()) {
                let capture = name.to_owned();
                let key = format!("{prefix}-partial");
                let draft = key.clone();
                let width = focus(s, &key).parse::<i64>().unwrap_or(3).clamp(1, 9999);
                body = body
                    .child(shell::kicker(k, "Three outcomes").color(shell::muted()))
                    .child(pickers::number(
                        k,
                        s,
                        &format!("{key}-input"),
                        "Partial if short by up to",
                        width,
                        1..=9999,
                        move |s, n| remember(s, &draft, &n.to_string()),
                    ))
                    .child(press(
                        k,
                        "Add full, partial and miss",
                        format!("{prefix}-bands"),
                        false,
                        move |s| route_margin(s, &capture, width),
                    ));
            }
            body = body.child(shell::kicker(k, "Add a rating").color(shell::muted()));
            for item in definitions(s, "resources") {
                let id = pid(&item);
                let reference = format!("resource.{id}");
                let on = uses(&step["modifiers"], &id, "resources");
                let title = label_of(&item);
                body = body.child(press(
                    k,
                    &title.clone(),
                    format!("{prefix}-plus-{id}"),
                    on,
                    move |s| {
                        ensure_sheet_row(s, &id);
                        patch_step(s, at, |step| {
                            if step["modifiers"].is_null() {
                                step["modifiers"] = json!([]);
                            }
                            if let Some(mods) = step["modifiers"].as_array_mut() {
                                if on {
                                    mods.retain(|m| m["value"]["ref"] != reference.as_str());
                                } else {
                                    mods.push(json!({"label":title,"value":{"ref":reference}}));
                                }
                            }
                        });
                    },
                ));
            }
        }
        "compare" => {
            body = body.child(shell::kicker(k, "Compare against"));
            let values = number_values(s);
            if values.is_empty() {
                body = body.child(shell::prose(
                    k,
                    "Add a number in Engine values, then choose it here.",
                ));
            }
            for (id, label) in values {
                let reference = format!("value.{id}");
                let on = step["right"]["ref"] == reference.as_str();
                body = body.child(press(
                    k,
                    &label,
                    format!("{prefix}-value-{id}"),
                    on,
                    move |s| {
                        let amount = s
                            .mechanic(&id)
                            .and_then(|value| value.as_i64())
                            .unwrap_or(0);
                        bind_number_value(s, &id, amount);
                        patch_step(s, at, |step| step["right"] = json!({"ref": reference}));
                    },
                ));
            }
        }
        "call" => {
            for other in procedures(s) {
                let id = pid(&other);
                if id == open_id(s) {
                    continue;
                }
                body = body.child(press(
                    k,
                    &label_of(&other),
                    format!("{prefix}-call-{id}"),
                    step["procedure"] == id.as_str(),
                    move |s| {
                        patch_step(s, at, |step| {
                            step["procedure"] = json!(id);
                            step["inputs"] = json!({});
                        })
                    },
                ));
            }
        }
        "wait" => {
            body = body.child(super::window_controls(s, k, step));
        }
        "adjust" | "advance" => {
            body = body.child(adjustment_target(s, k, &prefix, at, None, step));
            if let Some(n) = step["amount"]["lit"].as_i64() {
                body = body.child(pickers::number(
                    k,
                    s,
                    &format!("{prefix}-amount"),
                    "Change by",
                    n,
                    -9999..=9999,
                    move |s, n| patch_step(s, at, |step| step["amount"]["lit"] = json!(n)),
                ));
            }
        }
        "branch" => {
            let outcomes = step["when"]["ref"] == "success";
            for side in ["then", "else"] {
                if step["label"].as_str().is_some_and(|v| v.contains(" · "))
                    && side == "else"
                    && step[side].as_array().is_some_and(Vec::is_empty)
                {
                    continue;
                }
                let title = match (outcomes, side) {
                    (true, "then") => "On success",
                    (true, _) => "On failure",
                    (false, "then") => "When true",
                    _ => "When false",
                };
                body = body.child(shell::kicker(k, title));
                for (i, child) in step[side].as_array().into_iter().flatten().enumerate() {
                    body = body.child(shell::prose(k, &step_sentence(child)));
                    if child["op"] == "adjust" {
                        body = body.child(adjustment_target(
                            s,
                            k,
                            &format!("{prefix}-{side}-{i}"),
                            at,
                            Some((side, i)),
                            child,
                        ));
                    }
                    if let Some(n) = child["amount"]["lit"].as_i64() {
                        body = body.child(pickers::number(
                            k,
                            s,
                            &format!("{prefix}-{side}-{i}"),
                            "Change by",
                            n,
                            -9999..=9999,
                            move |s, n| {
                                patch_step(s, at, |step| step[side][i]["amount"]["lit"] = json!(n))
                            },
                        ));
                    }
                    if let Some(n) = child["duration"]["turns"].as_i64() {
                        let condition = child["id"].as_str().unwrap_or("").to_string();
                        body = body.child(pickers::number(
                            k,
                            s,
                            &format!("{prefix}-{side}-{i}-turns"),
                            "Turns",
                            n,
                            1..=9999,
                            move |s, n| {
                                patch_step(s, at, |step| {
                                    step[side][i]["duration"]["turns"] = json!(n)
                                });
                                patch_doc(s, |doc| {
                                    if let Some(row) = doc
                                        .get_mut("conditions")
                                        .and_then(Value::as_array_mut)
                                        .and_then(|rows| {
                                            rows.iter_mut().find(|row| pid(row) == condition)
                                        })
                                    {
                                        row["turns"] = json!(n);
                                    }
                                });
                            },
                        ));
                    }
                    body = body.child(follow(
                        k,
                        format!("{prefix}-{side}-delete-{i}"),
                        "Remove effect",
                        move |s| {
                            patch_step(s, at, |step| {
                                if let Some(a) = step[side].as_array_mut() {
                                    if i < a.len() {
                                        a.remove(i);
                                    }
                                }
                            });
                        },
                    ));
                }
                body = body.child(options(s, k, at, side));
            }
        }
        _ => {}
    }
    body.child(
        row()
            .flex_wrap()
            .gap(6.0)
            .child(press(k, "Up", "step-up", false, |s| move_selected(s, -1)))
            .child(press(k, "Down", "step-down", false, |s| {
                move_selected(s, 1)
            }))
            .child(press(k, "Remove", "step-remove", false, move |s| {
                change(s, |p| {
                    if let Some(a) = p["steps"].as_array_mut() {
                        if at < a.len() {
                            a.remove(at);
                        }
                    }
                });
                remember(s, STEP, "");
            })),
    )
    .child(follow(
        k,
        "step-add-effect".into(),
        "Add effect or call",
        add_effect,
    ))
}

pub(crate) fn insert_outcome(s: &mut Studio) {
    let Some(p) = procedures(s).into_iter().find(|v| pid(v) == open_id(s)) else {
        return;
    };
    if !p["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|step| step["name"] == "success")
    {
        s.status = "Start with a check to branch on success.".into();
        return;
    }
    add_step(
        s,
        json!({"op":"branch","when":{"ref":"success"},"then":[{"op":"commit"}],"else":[]}),
    );
}

pub(crate) fn add_effect(s: &mut Studio) {
    remember(s, STEP, "");
    remember(s, TAB, "effects");
}

pub(crate) fn effects(s: &Studio, k: &Kit) -> El {
    col().w_full().gap(8.0)
        .child(paper::lead(k,"Choose a value, procedure or scenario fact. Add a resource or track in Engine values first."))
        .child(options(s,k,0,""))
        .child(press(k,"Back to steps","effects-back",false,|s| remember(s,TAB,"steps")))
}

pub(crate) fn next_id(rows: &[Value], prefix: &str) -> String {
    unique(rows, prefix)
}

/// Source references are presentation metadata. Renaming a Book entry does not
/// change a roll or its identity, and two chapters can use the same local ID.
fn matches_entry(link: &Value, chapter: &str, id: &str, procedure: &str) -> bool {
    if link.is_null() {
        return id == procedure;
    }
    link["chapter"] == chapter && link["entry"] == id
}

pub(crate) fn linked(s: &Studio, id: &str) -> bool {
    procedures(s).iter().any(|p| entry_linked(s, id, &pid(p)))
}

pub(crate) fn procedure_on_chapter(s: &Studio, procedure: &str) -> bool {
    let doc = Value::Object(document_map(s));
    let link = &doc["presents"]["studio_book"][procedure];
    if link.is_null() {
        return s.open_book_doc().is_some_and(|book| {
            book.chapters.iter().any(|chapter| {
                chapter.id == s.chapter && chapter.entries.iter().any(|entry| entry.id == procedure)
            })
        });
    }
    link["chapter"] == s.chapter.as_str()
}

pub(crate) fn entry_linked(s: &Studio, entry: &str, procedure: &str) -> bool {
    let doc = Value::Object(document_map(s));
    matches_entry(
        &doc["presents"]["studio_book"][procedure],
        &s.chapter,
        entry,
        procedure,
    )
}

pub(crate) fn book_link(s: &Studio, k: &Kit, entry: &crate::model::Entry) -> El {
    let mut body = col().w_full().gap(6.0);
    let chapter = s.chapter.clone();
    let id = entry.id.clone();
    let doc = Value::Object(document_map(s));
    let links = &doc["presents"]["studio_book"];
    let mut found = false;
    for proc in procedures(s) {
        let name = pid(&proc);
        let link = &links[name.as_str()];
        if matches_entry(link, &chapter, &id, &name) {
            found = true;
            let action = if proc["player_action"] == true {
                "Player action"
            } else {
                "Procedure"
            };
            body = body
                .child(shell::kicker(k, action))
                .child(shell::prose(k, &cost_line(&proc)))
                .child(shell::prose(
                    k,
                    &format!(
                        "{} steps · {} calls",
                        proc["steps"].as_array().map_or(0, Vec::len),
                        calls_of(&proc).len()
                    ),
                ));
            if link.is_null() {
                body = body.child(follow(
                    k,
                    "open-in-engine".into(),
                    "Open in Engine",
                    move |s| s.open_entry_in_engine(&name),
                ));
            } else {
                body = body.child(follow(
                    k,
                    format!("entry-proc-{name}"),
                    &format!("Open in Engine · {}", label_of(&proc)),
                    move |s| s.open_named_procedure(&name),
                ));
            }
            for kind in ["resources", "tracks"] {
                for item in definitions(s, kind) {
                    let id = pid(&item);
                    if !uses(&proc, &id, kind) {
                        continue;
                    }
                    let mut line = format!("Reads {}", label_of(&item));
                    if let Some(caption) = sheet_caption_of(&item) {
                        line = format!("{line} · {caption}");
                    }
                    body =
                        body.child(shell::prose(k, &line).key(format!("book-reads-{kind}-{id}")));
                }
            }
        }
    }
    if let Some(links) = doc["presents"]["studio_book"].as_object() {
        for (procedure, link) in links {
            if matches_entry(link, &chapter, &id, procedure)
                && !procedures(s).iter().any(|row| pid(row) == *procedure)
            {
                body = body.child(
                    shell::prose(
                        k,
                        "This passage points at a procedure that is gone. Create the linked check again.",
                    )
                    .key(format!("book-dangling-{procedure}")),
                );
            }
        }
    }
    if found && s.passage_is_stale(&chapter, &id) {
        body = body.child(
            shell::prose(
                k,
                "The rule changed after this wording was written. Read it again.",
            )
            .key("entry-passage-stale"),
        );
        if s.book_editable() && !entry.locked {
            let (chapter, id) = (chapter.clone(), id.clone());
            body = body.child(follow(
                k,
                "entry-passage-fits".into(),
                "The wording still fits",
                move |s| s.confirm_passage(&chapter, &id),
            ));
        }
    }
    if s.book_editable() && !entry.locked && holds_rule(entry) {
        body = body
            .child(shell::prose(
                k,
                "This entry holds a rule that Engine does not run yet.",
            ))
            .child(follow(
                k,
                "entry-move-to-engine".into(),
                "Move this rule to Engine",
                move_to_engine,
            ));
        if !s.page_status().is_empty() {
            body = body.child(shell::prose(k, s.page_status()).key("entry-move-said"));
        }
    }
    if !found
        && s.book_editable()
        && !entry.locked
        && matches!(entry.kind.as_str(), "rule" | "resolution")
    {
        let title = entry.display_title().to_string();
        body = body
            .child(follow(
                k,
                "entry-create-action".into(),
                "Create linked check",
                move |s| {
                    if !s.book_editable() {
                        return;
                    }
                    let mut doc = document_map(s);
                    let presents = doc.entry("presents").or_insert_with(|| json!({}));
                    if !presents.is_object()
                        || !(presents["studio_book"].is_null()
                            || presents["studio_book"].is_object())
                    {
                        s.status = "This presentation format cannot store a Book link.".into();
                        return;
                    }
                    new_action(s);
                    let proc_id = open_id(s);
                    let mut doc = document_map(s);
                    let presents = doc.entry("presents").or_insert_with(|| json!({}));
                    presents["studio_book"][proc_id.as_str()] =
                        json!({"chapter":chapter, "entry":id});
                    save_document(s, doc);
                    rename_open(s, title.clone());
                    remember(s, "@engine.label", &title);
                    s.confirm_passage(&chapter, &id);
                },
            ))
            .child(shell::prose(
                k,
                "The wording stays here. Choose the cost, dice and outcomes in Engine.",
            ));
    }
    body
}

/// Whether an entry's own fields say how something plays.
fn holds_rule(entry: &crate::model::Entry) -> bool {
    let fields = &entry.details;
    match entry.kind.as_str() {
        "resolution" => !fields.die_sides.trim().is_empty(),
        "card" => fields
            .plays
            .iter()
            .any(|play| play.spend().is_some() && play.effect.is_versioned()),
        _ => false,
    }
}

/// Move the open entry's rule into the procedure document. Its wording stays,
/// linked to the procedure, so the rule is written in one place.
pub(crate) fn move_to_engine(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let Some(entry) = s.selected_rule_entry().filter(|entry| !entry.locked) else {
        return;
    };
    let (id, chapter) = (entry.id.clone(), s.chapter.clone());
    let document = Value::Object(document_map(s));
    let moved = enedi_core::book_plan::lift(&json!(entry), &chapter, &document).and_then(
        |(document, entry)| {
            let entry = serde_json::from_value(entry).map_err(|error| error.to_string())?;
            Ok((document, entry))
        },
    );
    match moved {
        Ok((document, entry)) => {
            s.remember_move();
            s.put_rule_entry(entry);
            if let Value::Object(document) = document {
                save_document(s, document);
            }
            s.settle_move();
            s.confirm_passage(&chapter, &id);
            s.status = "The rule is in Engine. The wording stays here.".into();
        }
        Err(reason) => s.status = reason,
    }
}

pub(crate) fn back_to_entry(s: &Studio, k: &Kit, id: &str) -> Option<El> {
    let doc = Value::Object(document_map(s));
    let link = &doc["presents"]["studio_book"][id];
    let (chapter, entry) = if link.is_null() {
        let source = s
            .open_book_doc()?
            .chapters
            .iter()
            .find(|c| c.entries.iter().any(|e| e.id == id))?;
        (source.id.clone(), id.to_owned())
    } else {
        (
            link["chapter"].as_str()?.to_owned(),
            link["entry"].as_str()?.to_owned(),
        )
    };
    Some(press(
        k,
        "Back to Book",
        "procedure-book",
        false,
        move |s| {
            s.open_chapter(&chapter);
            s.select_entry(&entry);
            s.inspector.set_open(true);
        },
    ))
}

pub(crate) fn new_plain(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    let Some(items) = doc
        .entry("procedures")
        .or_insert_with(|| json!([]))
        .as_array_mut()
    else {
        return;
    };
    let id = unique(items, "action");
    items.push(json!({"id":id,"label":"New action","player_action":false,
        "steps":[{"op":"commit"}],"inputs":[],"outputs":[]}));
    save_document(s, doc);
    note_open(s, &id);
    remember(s, TAB, "details");
}

pub(super) fn open_definitions(s: &mut Studio, kind: &str, id: &str) {
    let from = open_id(s);
    let index = focus(s, STEP);
    let tab = tab(s);
    s.show_engine_values();
    select_value(s, kind, id);
    remember(s, "@binding.from", &from);
    remember(s, "@binding.tab", tab);
    remember(s, "@binding.step", &index);
}

pub(super) fn dependencies(s: &Studio, k: &Kit, p: &Value) -> El {
    let mut links = col().w_full().gap(6.0);
    if let Some(book) = s.open_book_doc() {
        for (key, value) in &book.mechanics {
            if !reads_setting(p, key) {
                continue;
            }
            let id = key.clone();
            links = links.child(press(
                k,
                &format!("{} · {}", pretty(key), value),
                format!("setting-dependency-{id}"),
                false,
                move |s| open_definitions(s, "index", &id),
            ));
        }
    }
    for kind in ["resources", "tracks"] {
        for v in definitions(s, kind) {
            let id = pid(&v);
            if !uses(p, &id, kind) {
                continue;
            }
            let mut impact = Vec::new();
            if uses(&p["cost"], &id, kind) {
                impact.push("cost".to_owned());
            }
            if uses(&p["available"], &id, kind) {
                impact.push("availability".to_owned());
            }
            for (i, step) in p["steps"].as_array().into_iter().flatten().enumerate() {
                if uses(step, &id, kind) {
                    impact.push(format!("step {}", i + 1));
                }
            }
            let mut line = format!("{} · {}", label_of(&v), impact.join(", "));
            if let Some(caption) = sheet_caption_of(&v) {
                line = format!("{line} · {caption}");
            }
            links = links.child(press(
                k,
                &line,
                format!("dependency-{kind}-{id}"),
                false,
                move |s| open_definitions(s, kind, &id),
            ));
        }
    }
    links
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_links_respect_chapter_and_explicit_mapping() {
        let link = json!({"chapter":"play","entry":"search"});
        assert!(matches_entry(&link, "play", "search", "check-1"));
        assert!(!matches_entry(&link, "sheet", "search", "search"));
        assert!(matches_entry(&Value::Null, "play", "search", "search"));
    }

    #[test]
    fn editing_a_compiled_check_preserves_its_shared_difficulty() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = rune::TextEdit::new("Shared checks");
        studio.write_ruleset();
        studio.show_engine_procedures();
        studio.set_mechanic("difficulty", json!(12));
        studio.set_mechanic(
            "procedures",
            json!({"version":1,"revision":"book-plan",
            "procedures":[{"id":"search","steps":[{"op":"roll","as":"roll","count":{"lit":1},
                "sides":20,"against":{"lit":10}}]}]}),
        );
        studio.open_named_procedure("search");
        bind_setting(&mut studio, 0, "difficulty", 12);
        studio.set_mechanic("difficulty", json!(15));
        let prepared = prepared_document(&studio);
        assert_eq!(prepared["revision"], "studio-1");
        assert_eq!(prepared["values"][0]["initial"], 15);
        assert_eq!(
            prepared["procedures"][0]["steps"][0]["against"]["ref"],
            "value.difficulty"
        );
    }

    #[test]
    fn preview_seeds_only_selected_bindings_and_never_another_character() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_family = "blank".into();
        studio.draft_name = rune::TextEdit::new("Shoals");
        studio.write_ruleset();
        let book = studio
            .books
            .iter_mut()
            .find(|b| Some(&b.id) == studio.book.as_ref())
            .unwrap();
        book.character = json!({"fields":[{"id":"insight","initial":3},{"id":"depth","initial":2}],
            "tracks":[{"id":"light","initial":4}]});
        book.characters = vec![json!({"id":"ada","depth":6}), json!({"id":"bo","light":0})];
        studio.set_draft("@try.actor", "bo");
        studio.set_mechanic(
            "procedures",
            json!({"version":1,"revision":"1","procedures":[],"resources":[
                {"id":"insight","initial":1},{"id":"light","initial":1},
                {"id":"reach","initial":1,"sheet":{"field":"depth"}},
                {"id":"fuel","initial":1,"sheet":{"track":"light"}}
            ]}),
        );
        let doc = prepared_document(&studio);
        let rows = &doc["resources"];
        assert_eq!(rows[0]["initial"], 1);
        assert_eq!(rows[1]["initial"], 1);
        assert_eq!(rows[2]["initial"], 2);
        assert_eq!(rows[3]["initial"], 0);
        studio.set_draft("@try.actor", "ada");
        assert_eq!(prepared_document(&studio)["resources"][2]["initial"], 6);
        let mut saved = document_map(&studio);
        apply_sheet(&studio, &mut saved);
        assert_eq!(saved["resources"][2]["initial"], 1);
        let depth = saved["resources"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == "depth")
            .unwrap();
        assert_eq!(depth["initial"], 2);
        assert_eq!(depth["sheet"]["field"], "depth");
    }

    #[test]
    fn links_ignore_words_and_follow_nested_effects() {
        let nested =
            json!({"op":"branch","then":[{"op":"advance","track":"hope","amount":{"lit":1}}]});
        assert!(uses(&nested, "hope", "tracks"));
        assert!(!uses(&nested, "hope", "resources"));
        assert!(!uses(&json!({"label":"hope"}), "hope", "tracks"));
        assert!(uses(
            &json!({"modifiers":[{"value":{"ref":"resource.wit"}}]}),
            "wit",
            "resources"
        ));
    }

    #[test]
    fn identity_survives_a_gap_in_the_catalogue() {
        assert_eq!(unique(&[json!({"id":"check-2"})], "check"), "check-3");
    }
}

fn settings_index(s: &Studio, k: &Kit) -> Option<El> {
    let book = s.open_book_doc()?;
    let selected = focus(s, VALUE);
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(value_tabs(s, k))
        .child(paper::lead(
            k,
            "Select a shared setting to edit it and follow its readers.",
        ));
    if s.compiles_from_rules() && s.book_editable() {
        body = body
            .child(pickers::text_line(
                k,
                s,
                "@engine.value.name",
                "New setting name",
                |_, _| {},
            ))
            .child(pickers::text_line(
                k,
                s,
                "@engine.value.amount",
                "Starting number",
                |_, _| {},
            ))
            .child(press(k, "+ Number", "index-create-number", true, |s| {
                let id = crate::model::slug(focus(s, "@engine.value.name").trim());
                if id.is_empty() || s.mechanic(&id).is_some() {
                    s.status = "Choose an unused setting name.".into();
                    return;
                }
                s.add_engine_value("number");
                select_value(s, "index", &id);
            }));
    }
    let rows = procedures(s);
    for (i, (key, v)) in book
        .mechanics
        .iter()
        .filter(|(key, _)| key.as_str() != "procedures")
        .enumerate()
    {
        let id = key.clone();
        let detail = match v {
            Value::Array(a) => format!("{} entries", a.len()),
            Value::Object(a) => format!("{} fields", a.len()),
            Value::String(x) => x.clone(),
            _ => v.to_string(),
        };
        let readers = rows.iter().filter(|p| reads_setting(p, key)).count();
        body = body.child(paper::entry(
            k,
            format!("setting-{key}"),
            &(i + 1).to_string(),
            &pretty(key),
            &detail,
            &format!("{readers} readers"),
            selected == *key,
            move |s| select_value(s, "index", &id),
        ));
    }
    Some(paper::page(
        k,
        "engine-settings-index",
        "Ruleset / Shared inputs",
        "Engine values",
        body,
    ))
}

fn setting_editor(s: &Studio, k: &Kit) -> Option<El> {
    let book = s.open_book_doc()?;
    let id = focus(s, VALUE);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Shared setting"));
    if let Some(value) = book.mechanics.get(&id).filter(|_| id != "procedures") {
        panel = panel.child(shell::stack_title(k, &pretty(&id)));
        if let Some(field) = book
            .ruling_sections
            .iter()
            .flat_map(|g| g.fields.iter())
            .find(|f| f.key == id)
        {
            panel = panel.child(crate::engine_values::field(s, k, book, field));
        } else {
            panel = panel.child(crate::engine_values::loose_field(s, k, &id, value));
        }
        if let Some(links) = read_by(s, k, &id) {
            panel = panel.child(links);
        } else {
            panel = panel.child(shell::prose(k, "No procedure names this setting directly."));
        }
    } else {
        panel = panel.child(shell::prose(k, "Choose a setting from the index."));
    }
    Some(shell::scrolling(panel))
}

fn pile_rows(s: &Studio) -> Vec<Value> {
    definitions(s, "zones")
}

fn card_rows(s: &Studio) -> Vec<Value> {
    definitions(s, "cards")
}

fn character_ids(s: &Studio) -> Vec<(String, String)> {
    s.open_book_doc()
        .map(|book| {
            book.characters
                .iter()
                .filter_map(|person| {
                    let id = person.get("id").and_then(Value::as_str)?.to_string();
                    let name = person
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string();
                    Some((id, name))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The card the Cards tab edits: the chosen one, or the first.
fn selected_card(s: &Studio) -> String {
    let rows = card_rows(s);
    let remembered = focus(s, VALUE);
    if rows.iter().any(|row| pid(row) == remembered) {
        remembered
    } else {
        rows.first().map(pid).unwrap_or_default()
    }
}

fn card_values(s: &Studio, k: &Kit) -> El {
    let selected = selected_card(s);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(value_tabs(s, k))
        .child(
            paper::lead(k, "A card keeps a name and the icons a pile counts.")
                .key("engine-cards-lead"),
        );
    if s.book_editable() {
        body = body.child(press(k, "+ Card", "value-create-card", true, |studio| {
            create_card(studio);
        }));
    }
    let rows = card_rows(s);
    if rows.is_empty() {
        body = body.child(shell::prose(
            k,
            "Add a card before a pile can start with one.",
        ));
    }
    for (index, item) in rows.iter().enumerate() {
        let id = pid(item);
        let picked = id.clone();
        body = body.child(paper::entry(
            k,
            format!("definition-cards-{id}"),
            &(index + 1).to_string(),
            &label_of(item),
            "Card",
            if selected == id { "Editing" } else { "" },
            selected == id,
            move |studio| select_value(studio, "cards", &picked),
        ));
    }
    if !selected.is_empty() && rows.iter().any(|row| pid(row) == selected) {
        body = body.child(card_form(s, k, &selected));
    }
    paper::page(
        k,
        "engine-cards",
        "Ruleset / Shared inputs",
        "Engine values",
        body,
    )
}

pub(crate) fn create_pile(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let taken = pile_rows(s);
    let id = unique(&taken, "pile");
    let mut doc = document_map(s);
    let rows = doc.entry("zones").or_insert_with(|| json!([]));
    if let Some(list) = rows.as_array_mut() {
        list.push(json!({
            "id": id,
            "initial": [],
            "owner": "personal",
            "visibility": "owner"
        }));
    }
    save_document(s, doc);
    remember(s, SECTION, "piles");
    piles::select(s, "zones", &id);
}

pub(crate) fn create_card(s: &mut Studio) {
    if !s.book_editable() {
        return;
    }
    let taken = card_rows(s);
    let id = unique(&taken, "card");
    let mut doc = document_map(s);
    let rows = doc.entry("cards").or_insert_with(|| json!([]));
    if let Some(list) = rows.as_array_mut() {
        list.push(json!({"id": id, "label": pretty(&id), "icons": {}}));
    }
    save_document(s, doc);
    select_value(s, "cards", &id);
    seed_card_name(s, &id);
}

fn seed_card_name(s: &mut Studio, id: &str) {
    let key = format!("definition-card-{id}-name");
    if s.drafts.contains_key(&key) {
        return;
    }
    let label = card_rows(s)
        .into_iter()
        .find(|row| pid(row) == id)
        .map(|row| label_of(&row))
        .unwrap_or_default();
    if !label.is_empty() {
        s.set_draft(&key, &label);
    }
}

/// Starting hands and opposed icons for the pile the inspector names. The
/// inspector holds its name, its owner, who sees it and the starting order.
pub(super) fn pile_form(s: &Studio, k: &Kit, id: &str) -> El {
    let Some(zone) = pile_rows(s).into_iter().find(|row| pid(row) == id) else {
        return col();
    };
    let prefix = format!("definition-pile-{id}");
    let mut form = col().w_full().gap(8.0);
    form = form.child(paper::label(k, "Starting cards"));
    let cards = card_rows(s);
    if cards.is_empty() {
        form = form.child(shell::prose(
            k,
            "Add a card before this pile can start with one.",
        ));
    }
    let held: Vec<String> = zone["initial"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|card| {
            card.as_str()
                .map(str::to_string)
                .or_else(|| card.get("id").and_then(Value::as_str).map(str::to_string))
        })
        .collect();
    for card in &cards {
        let card_id = pid(card);
        let on = held.iter().any(|have| have == &card_id);
        let zone_id = id.to_string();
        let pick = card_id.clone();
        form = form.child(press(
            k,
            &label_of(card),
            format!("{prefix}-start-{card_id}"),
            on,
            move |studio| toggle_zone_card(studio, &zone_id, &pick, None),
        ));
        if on {
            form = form.child(copies(
                s,
                k,
                &format!("{prefix}-start-{card_id}-copies"),
                id,
                &card_id,
                None,
                held.iter().filter(|have| *have == &card_id).count(),
            ));
        }
    }
    if matches!(zone["owner"].as_str(), None | Some("personal")) {
        form = form.child(paper::label(k, "Opposed icons"));
        if zone["visibility"].as_str().unwrap_or("owner") != "owner" {
            form = form.child(shell::prose(
                k,
                "Opposed icons need a pile only this character sees.",
            ));
        }
        let icons = card_icons(s);
        if icons.is_empty() {
            form = form.child(shell::prose(
                k,
                "Add an icon on a card before this pile can oppose one.",
            ));
        }
        let chosen: Vec<String> = zone["opposed_icons"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|icon| icon.as_str().map(str::to_string))
            .collect();
        for icon in icons {
            let on = chosen.iter().any(|have| have == &icon);
            let zone_id = id.to_string();
            let pick = icon.clone();
            form = form.child(press(
                k,
                &pretty(&icon),
                format!("{prefix}-icon-{icon}"),
                on,
                move |studio| toggle_opposed_icon(studio, &zone_id, &pick),
            ));
        }
        form = form.child(paper::label(k, "Starting cards for each character"));
        let people = character_ids(s);
        if people.is_empty() {
            form = form.child(shell::prose(
                k,
                "Add a character before this pile can start a hand for them.",
            ));
        }
        for (actor, name) in people {
            form = form.child(shell::kicker(k, &name));
            let started: Vec<String> = zone["starts"][&actor]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|card| card.as_str().map(str::to_string))
                .collect();
            for card in &cards {
                let card_id = pid(card);
                let on = started.iter().any(|have| have == &card_id);
                let zone_id = id.to_string();
                let pick = card_id.clone();
                let who = actor.clone();
                form = form.child(press(
                    k,
                    &label_of(card),
                    format!("{prefix}-starts-{actor}-{card_id}"),
                    on,
                    move |studio| toggle_zone_card(studio, &zone_id, &pick, Some(&who)),
                ));
                if on {
                    form = form.child(copies(
                        s,
                        k,
                        &format!("{prefix}-starts-{actor}-{card_id}-copies"),
                        id,
                        &card_id,
                        Some(&actor),
                        started.iter().filter(|have| *have == &card_id).count(),
                    ));
                }
            }
        }
    }
    form
}

fn card_form(s: &Studio, k: &Kit, id: &str) -> El {
    let Some(card) = card_rows(s).into_iter().find(|row| pid(row) == id) else {
        return col();
    };
    let prefix = format!("definition-card-{id}");
    let mut form = col().w_full().gap(8.0).child(paper::label(k, "Edit card"));
    let rename = id.to_string();
    form = form.child(pickers::text_line(
        k,
        s,
        &format!("{prefix}-name"),
        "Name",
        move |studio, name| {
            if !name.trim().is_empty() {
                patch_value(studio, "cards", &rename, "label", json!(name.trim()));
            }
        },
    ));
    form = form.child(paper::label(k, "Icons"));
    let icons = card
        .get("icons")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if icons.is_empty() {
        form = form.child(shell::prose(k, "Add an icon this card carries."));
    }
    for (icon, count) in &icons {
        let card_id = id.to_string();
        let icon_id = icon.clone();
        form = form.child(pickers::number(
            k,
            s,
            &format!("{prefix}-icon-{icon}"),
            &pretty(icon),
            count.as_i64().unwrap_or(0),
            0..=12,
            move |studio, next| set_card_icon(studio, &card_id, &icon_id, next),
        ));
    }
    let add_id = id.to_string();
    form = form.child(pickers::add_row(
        k,
        s,
        &format!("{prefix}-new-icon"),
        "New icon",
        move |studio, name| {
            let icon = crate::model::slug(name.trim());
            if icon.is_empty() {
                studio.status = "Choose a short icon name.".into();
                return;
            }
            set_card_icon(studio, &add_id, &icon, 1);
        },
    ));
    form
}

fn card_icons(s: &Studio) -> Vec<String> {
    let mut icons = Vec::new();
    for card in card_rows(s) {
        if let Some(map) = card.get("icons").and_then(Value::as_object) {
            for icon in map.keys() {
                if !icons.iter().any(|have| have == icon) {
                    icons.push(icon.clone());
                }
            }
        }
    }
    icons
}

/// Let the table or each place keep a number instead of each character.
fn keep_elsewhere(s: &mut Studio, id: &str, owner: &str) {
    let row = definitions(s, "resources")
        .into_iter()
        .find(|row| pid(row) == id)
        .unwrap_or(json!({}));
    if sheet_caption_of(&row).is_some() {
        s.status = "Clear the sheet source before sharing this value with the table.".into();
        return;
    }
    patch_doc(s, |doc| {
        if let Some(row) = doc
            .get_mut("resources")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == id))
        {
            row["owner"] = json!(owner);
            if let Some(map) = row.as_object_mut() {
                map.remove("other_write");
            }
        }
    });
}

/// How many of one card a pile starts with.
fn copies(
    s: &Studio,
    k: &Kit,
    key: &str,
    zone: &str,
    card: &str,
    actor: Option<&str>,
    now: usize,
) -> El {
    let (zone, card) = (zone.to_string(), card.to_string());
    let actor = actor.map(str::to_string);
    pickers::number(k, s, key, "Copies", now as i64, 1..=99, move |s, count| {
        patch_doc(s, |doc| {
            let held = doc["zones"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .find(|row| pid(row) == zone)
                .and_then(|row| match &actor {
                    Some(actor) => row.pointer_mut(&format!("/starts/{actor}")),
                    None => row.get_mut("initial"),
                })
                .and_then(Value::as_array_mut);
            if let Some(held) = held {
                set_copies(held, &card, count.max(1) as usize);
            }
        });
    })
}

/// Extra copies go beside the last one, and the first copies stay where they are.
fn set_copies(rows: &mut Vec<Value>, card: &str, count: usize) {
    let is = |row: &Value| row.as_str() == Some(card) || row["id"] == card;
    let places: Vec<usize> = (0..rows.len()).filter(|at| is(&rows[*at])).collect();
    let Some(last) = places.last().copied() else {
        return;
    };
    for _ in places.len()..count {
        rows.insert(last + 1, rows[last].clone());
    }
    for at in places.iter().skip(count).rev() {
        rows.remove(*at);
    }
}

fn toggle_zone_card(s: &mut Studio, zone: &str, card: &str, actor: Option<&str>) {
    patch_doc(s, |doc| {
        let Some(row) = doc
            .get_mut("zones")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == zone))
        else {
            return;
        };
        if let Some(actor) = actor {
            let starts = row
                .as_object_mut()
                .map(|map| map.entry("starts").or_insert_with(|| json!({})));
            let Some(starts) = starts.and_then(Value::as_object_mut) else {
                return;
            };
            let held = starts.entry(actor.to_string()).or_insert_with(|| json!([]));
            toggle_card_list(held, card);
        } else {
            let initial = row
                .as_object_mut()
                .map(|map| map.entry("initial").or_insert_with(|| json!([])));
            if let Some(initial) = initial {
                toggle_card_list(initial, card);
            }
        }
    });
}

fn toggle_card_list(list: &mut Value, card: &str) {
    let Some(rows) = list.as_array_mut() else {
        *list = json!([]);
        toggle_card_list(list, card);
        return;
    };
    let before = rows.len();
    rows.retain(|item| {
        item.as_str() != Some(card) && item.get("id").and_then(Value::as_str) != Some(card)
    });
    if rows.len() == before {
        rows.push(json!(card));
    }
}

fn toggle_opposed_icon(s: &mut Studio, zone: &str, icon: &str) {
    patch_doc(s, |doc| {
        let Some(row) = doc
            .get_mut("zones")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == zone))
        else {
            return;
        };
        if row["owner"] == "shared" || row["visibility"].as_str().unwrap_or("owner") != "owner" {
            return;
        }
        let icons = row
            .as_object_mut()
            .map(|map| map.entry("opposed_icons").or_insert_with(|| json!([])));
        let Some(list) = icons.and_then(Value::as_array_mut) else {
            return;
        };
        if let Some(index) = list.iter().position(|item| item.as_str() == Some(icon)) {
            list.remove(index);
        } else {
            list.push(json!(icon));
        }
    });
}

pub(crate) fn set_card_icon(s: &mut Studio, card: &str, icon: &str, count: i64) {
    patch_doc(s, |doc| {
        let Some(row) = doc
            .get_mut("cards")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.iter_mut().find(|row| pid(row) == card))
        else {
            return;
        };
        let icons = row
            .as_object_mut()
            .map(|map| map.entry("icons").or_insert_with(|| json!({})));
        if let Some(map) = icons.and_then(Value::as_object_mut) {
            if count <= 0 {
                map.remove(icon);
            } else {
                map.insert(icon.to_string(), json!(count));
            }
        }
    });
}
