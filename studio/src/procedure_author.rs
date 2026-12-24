//! Authoring controls shared by the Overview, procedure inspector and Engine values.
//! Edit the same document that the catalogue saves and Try It submits.
use super::*;
use crate::{paper, pickers};

const VALUE: &str = "@engine.definition";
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
        if !rows.iter().any(|have| pid(have) == pid(&row)) {
            rows.push(row);
        }
    }
    rows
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
            if key == "fields" && row["type"].as_str().is_some_and(|kind| kind != "number") {
                continue;
            }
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
                .unwrap_or(id.as_str())
                .to_string();
            rows.push(json!({
                "id": id,
                "label": label,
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
                if key == "procedures" || value.as_i64().is_none() {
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

fn chosen_character(s: &Studio) -> Option<&Value> {
    let characters = &s.open_book_doc()?.characters;
    let prefer = focus(s, "@try.actor");
    if prefer.is_empty() {
        return (characters.len() == 1).then(|| &characters[0]);
    }
    characters
        .iter()
        .find(|person| person["id"] == prefer)
        .or_else(|| {
            let mut named = characters.iter().filter(|person| person["name"] == prefer);
            let first = named.next()?;
            named.next().is_none().then_some(first)
        })
}

fn binding(row: &Value) -> Value {
    match row["sheet"].as_str() {
        Some("tracks") => json!({"track":row["id"]}),
        Some("fields") => json!({"field":row["id"]}),
        _ => row["sheet"].clone(),
    }
}

fn same_source(a: &Value, b: &Value) -> bool {
    ["field", "track"]
        .iter()
        .any(|&kind| a[kind].is_string() && a[kind] == b[kind])
}

fn source_name(s: &Studio, row: &Value) -> Option<String> {
    let source = binding(row);
    if !source.is_object() {
        return None;
    }
    sheet_rows(s)
        .iter()
        .find(|r| same_source(&binding(r), &source))
        .map(|r| {
            format!(
                "{} · {}",
                if r["sheet"] == "tracks" {
                    "Track"
                } else {
                    "Field"
                },
                label_of(r)
            )
        })
        .or_else(|| Some("Source unavailable · choose a replacement".into()))
}

fn character_source<'a>(person: &'a Value, table: &str, key: &str) -> Option<&'a Value> {
    match person.get(table) {
        Some(source) if source.is_object() => source.get(key),
        _ => person.get(key),
    }
}

pub(super) fn rehearsal_sheet(s: &Studio, doc: &Value) -> Result<Value, String> {
    let mut projected = json!({});
    let Some(person) = chosen_character(s) else {
        return Ok(projected);
    };
    for row in doc["resources"].as_array().into_iter().flatten() {
        for (kind, table) in [("field", "fields"), ("track", "tracks")] {
            if let Some(key) = row["sheet"][kind].as_str() {
                if let Some(v) =
                    character_source(person, table, key).filter(|v| !v.is_null() && *v != "")
                {
                    projected["actor"][kind][key] = json!(
                        v.as_i64()
                            .ok_or_else(|| format!("{} needs a whole number.", label_of(row)))?
                    );
                }
            }
        }
    }
    Ok(projected)
}

fn opening_amount(row: &Value, person: &Value) -> Result<i64, String> {
    let initial = row["initial"].as_i64().unwrap_or(0);
    let selector = binding(row);
    if selector.is_null() {
        return Ok(initial);
    }
    let mut sheet = json!({});
    for (kind, table) in [("field", "fields"), ("track", "tracks")] {
        if let Some(key) = selector[kind].as_str() {
            let value = character_source(person, table, key);
            if let Some(v) = value {
                sheet[table][key] = v.clone();
            }
        }
    }
    let mut resource = row.clone();
    resource["sheet"] = selector;
    let values = enedi_core::sheet::seed(&json!({"preview":resource}), &sheet)?;
    Ok(values["preview"].as_i64().unwrap_or(initial))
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
    ensure_row(&mut doc, "resources", stored);
    if track {
        ensure_row(
            &mut doc,
            "tracks",
            json!({
                "id": id,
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
    let Some(person) = chosen_character(s) else {
        return;
    };
    if let Some(resources) = doc.get_mut("resources").and_then(Value::as_array_mut) {
        for resource in resources.iter_mut().filter(|r| r["sheet"].is_object()) {
            match opening_amount(resource, person) {
                Ok(amount) => resource["initial"] = json!(amount),
                Err(_) => resource["initial"] = Value::Null,
            }
        }
    }
}

/// Materialise sheet declarations and Engine numbers without a player's private values.
pub(crate) fn apply_sheet(s: &Studio, doc: &mut serde_json::Map<String, Value>) {
    for row in sheet_rows(s) {
        let track = row["sheet"] == "tracks";
        let mut stored = row.clone();
        stored["sheet"] = if track {
            json!({"track":row["id"]})
        } else {
            json!({"field":row["id"]})
        };
        ensure_row(doc, "resources", stored);
        if track {
            ensure_row(
                doc,
                "tracks",
                json!({
                    "id": row["id"],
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
        if key == "procedures" {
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

fn select_value(s: &mut Studio, kind: &str, id: &str) {
    remember(s, SECTION, kind);
    remember(s, VALUE, id);
    s.inspector.set_open(true);
}

fn create_value(s: &mut Studio, kind: &str) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    let Some(rows) = doc.entry(kind).or_insert_with(|| json!([])).as_array_mut() else {
        return;
    };
    let track = kind == "tracks";
    let id = unique(
        &definitions(s, kind),
        if track { "track" } else { "resource" },
    );
    let initial = if track { 0 } else { 1 };
    let mut v = json!({"id":id,"label":pretty(&id),"initial":initial,"min":0,"max":6});
    if !track {
        v["owner"] = json!("personal");
    }
    rows.push(v);
    save_document(s, doc);
    select_value(s, kind, &id);
}

fn patch_value(s: &mut Studio, kind: &str, id: &str, field: &str, value: Value) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    if field == "sheet" {
        doc.insert("binding_version".into(), json!(2));
    }
    if !doc
        .get(kind)
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|r| pid(r) == id))
    {
        if let Some(mut row) = definitions(s, kind).into_iter().find(|r| pid(r) == id) {
            if kind == "resources" {
                row["sheet"] = binding(&row);
            } else {
                row.as_object_mut().unwrap().remove("sheet");
                row.as_object_mut().unwrap().remove("owner");
            }
            ensure_row(&mut doc, kind, row);
        }
    }
    if let Some(item) = doc
        .get_mut(kind)
        .and_then(Value::as_array_mut)
        .and_then(|a| a.iter_mut().find(|v| pid(v) == id))
    {
        if field == "owner" && value == "shared" {
            item.as_object_mut().unwrap().remove("sheet");
            item.as_object_mut().unwrap().remove("other_write");
        }
        if value.is_null() {
            item.as_object_mut().unwrap().remove(field);
        } else {
            item[field] = value;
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
            new_action,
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
                        impact.push(
                            source_name(s, &item)
                                .filter(|_| kind == "resources")
                                .map_or_else(
                                    || label_of(&item),
                                    |source| format!("{} ← {source}", label_of(&item)),
                                ),
                        );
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
        _ => "rules",
    };
    paper::underline_tabs(
        k,
        "values-tab",
        &[("book", "Book"), ("tracks", "Tracks"), ("rules", "Rules")],
        section,
        |studio, kind| remember(studio, SECTION, kind),
    )
}

pub(crate) fn values(s: &Studio, k: &Kit) -> Option<El> {
    let section = focus(s, SECTION);
    if section == "book" {
        return Some(book_values(s, k));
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
        body = body.child(press(
            k,
            &format!("+ {title}"),
            "value-create",
            true,
            move |s| create_value(s, kind),
        ));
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
    let kinds: Vec<&str> = if kind == "tracks" {
        vec!["resources", "tracks"]
    } else {
        vec![kind]
    };
    let mut index = 0;
    for listed in kinds {
        for item in definitions(s, listed) {
            index += 1;
            let id = pid(&item);
            let desc = format!(
                "Starting value {} of {}",
                item["initial"].as_i64().unwrap_or(0),
                item["max"].as_i64().unwrap_or(0)
            );
            let picked = listed.to_string();
            body = body.child(paper::entry(
                k,
                format!("definition-{listed}-{id}"),
                &index.to_string(),
                &label_of(&item),
                &desc,
                if selected == id && listed == kind {
                    "Editing"
                } else {
                    ""
                },
                selected == id && listed == kind,
                move |s| select_value(s, &picked, &id),
            ));
        }
    }
    if !selected.is_empty() {
        body = body.child(definition_form(s, k, kind, &selected));
    }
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
    let mut form = col()
        .w_full()
        .gap(8.0)
        .child(paper::label(
            k,
            if kind == "tracks" {
                "Edit track"
            } else {
                "Edit resource"
            },
        ))
        .child(paper::lead(k, &label_of(&v)));
    if s.book_editable() {
        if kind == "resources" && v["owner"] != "shared" {
            let selected = binding(&v);
            let picked = id.to_owned();
            let mut options = row().w_full().flex_wrap().gap(8.0).child(press(
                k,
                "Starting value",
                format!("{prefix}-unbound"),
                selected.is_null(),
                move |studio| patch_value(studio, "resources", &picked, "sheet", Value::Null),
            ));
            for source in sheet_rows(s) {
                let mut choice = binding(&source);
                for flag in ["required", "live"] {
                    if selected[flag] == true {
                        choice[flag] = json!(true);
                    }
                }
                let picked = id.to_owned();
                options = options.child(press(
                    k,
                    &source_name(s, &source).unwrap(),
                    format!(
                        "{prefix}-{}-{}",
                        source["sheet"].as_str().unwrap(),
                        pid(&source)
                    ),
                    same_source(&selected, &choice),
                    move |studio| {
                        patch_value(studio, "resources", &picked, "sheet", choice.clone())
                    },
                ));
            }
            form = form.child(paper::label(k, "Source")).child(options);
            if selected["field"].is_string() || selected["track"].is_string() {
                for (flag, title) in [
                    ("required", "Require a value on the sheet"),
                    ("live", "Read the sheet before each action"),
                ] {
                    let picked = id.to_string();
                    let mut next = selected.clone();
                    let on = next[flag] == true;
                    if on {
                        next.as_object_mut().unwrap().remove(flag);
                    } else {
                        next[flag] = json!(true);
                    }
                    form = form.child(press(
                        k,
                        &format!("{title} · {}", if on { "Yes" } else { "No" }),
                        format!("{prefix}-{flag}"),
                        on,
                        move |studio| {
                            patch_value(studio, "resources", &picked, "sheet", next.clone())
                        },
                    ));
                }
                let timing = if selected["live"] == true {
                    "Read-only. Costs and changes need a starting balance."
                } else {
                    "Seed once. Saved balances stay unchanged."
                };
                let missing = if selected["required"] == true {
                    "A missing value blocks dependent actions."
                } else {
                    "Missing values use the starting value."
                };
                form = form.child(paper::support(k, &format!("{timing} {missing}")));
            }
        }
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
                0..=9999,
                move |studio, next| patch_value(studio, &value_kind, &value_id, key, json!(next)),
            ));
        }
        if kind == "resources" {
            for owner in ["personal", "shared"] {
                let picked = id.to_string();
                let owner_kind = kind.to_string();
                form = form.child(press(
                    k,
                    &pretty(owner),
                    format!("{prefix}-{owner}"),
                    v["owner"].as_str() == Some(owner),
                    move |studio| {
                        patch_value(studio, &owner_kind, &picked, "owner", json!(owner));
                    },
                ));
            }
        }
    }
    form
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

pub(super) fn uses(value: &Value, id: &str, kind: &str) -> bool {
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
                || obj
                    .iter()
                    .any(|(field, v)| field != "lit" && uses(v, id, kind))
        }
        Value::Array(items) => items.iter().any(|v| uses(v, id, kind)),
        _ => false,
    }
}

pub(crate) fn value_inspector(s: &Studio, k: &Kit) -> Option<El> {
    let section = focus(s, SECTION);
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
            .child(shell::kicker(k, "Engine value").color(shell::muted()))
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
    let kind = match section.as_str() {
        "index" => return setting_editor(s, k),
        "resources" => "resources",
        "tracks" => "tracks",
        _ => return None,
    };
    let id = focus(s, VALUE);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Live preview").color(shell::muted()))
        .child(paper::side_title(k, "Opening balances"));
    let people: Vec<serde_json::Value> = s
        .open_book_doc()
        .map(|book| book.characters.clone())
        .unwrap_or_default();
    for row in definitions(s, kind)
        .iter()
        .filter(|row| id.is_empty() || pid(row) == id)
    {
        if let Some(source) = source_name(s, row).filter(|_| kind == "resources") {
            panel = panel.child(shell::prose(k, &source));
        }
        if people.is_empty() || kind == "tracks" || row["owner"] == "shared" {
            panel = panel.child(shell::prose(
                k,
                &format!("{} {}", label_of(row), row["initial"]),
            ));
        } else {
            for person in &people {
                let name = person["name"].as_str().unwrap_or("Character");
                let start = opening_amount(row, person)
                    .map(|n| n.to_string())
                    .unwrap_or_else(|_| "Check the source and bounds".into());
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
            "Add a track",
            "value-add-track",
            true,
            true,
            |studio| create_value(studio, "tracks"),
        ));
    }
    if id.is_empty() {
        return Some(shell::scrolling(panel));
    }
    panel = panel.child(shell::kicker(k, "Referenced by").color(shell::muted()));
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
    let document = document_map(s);
    for (index, input) in p["inputs"].as_array().into_iter().flatten().enumerate() {
        if input["type"] != "number" {
            continue;
        }
        let Some(key) = input["name"].as_str() else {
            continue;
        };
        if document.get("binding_version") == Some(&json!(2)) {
            if p["player_action"] != true {
                body = body.child(paper::support(
                    k,
                    &format!("{} comes from the calling procedure.", pretty(key)),
                ));
                continue;
            }
            let mut choices = row().w_full().gap(6.0).flex_wrap().child(press(
                k,
                "Unbound",
                format!("unbind-input-{key}"),
                input.get("source").is_none(),
                move |s| {
                    change(s, |p| {
                        if let Some(slot) = p["inputs"][index].as_object_mut() {
                            slot.remove("source");
                        }
                    })
                },
            ));
            for (section, kind, title) in [
                ("resources", "resource", "Balance"),
                ("values", "value", "Setting"),
            ] {
                for value in document
                    .get(section)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                {
                    if section == "values" && value["type"] != "number" {
                        continue;
                    }
                    let reference = format!("{kind}.{}", pid(value));
                    choices = choices.child(press(
                        k,
                        &format!("{title} · {}", label_of(value)),
                        format!("bind-input-{key}-{reference}"),
                        input["source"]["ref"] == reference,
                        move |s| {
                            change(s, |p| {
                                p["inputs"][index]["source"] = json!({"ref":reference})
                            })
                        },
                    ));
                }
            }
            body = body
                .child(paper::label(k, &format!("Source for {}", pretty(key))))
                .child(choices);
            continue;
        }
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
                    if !flag {
                        for slot in p
                            .get_mut("inputs")
                            .and_then(Value::as_array_mut)
                            .into_iter()
                            .flatten()
                        {
                            if let Some(slot) = slot.as_object_mut() {
                                slot.remove("source");
                            }
                        }
                    }
                })
            },
        ));
    }
    body = body.child(roles).child(paper::support(k,
        "Player actions appear on procedure-backed tables. Internal procedures run through a call. Existing native rulesets keep their own dispatcher."))
        .child(paper::label(k, "Cost before resolution"));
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
        if let Some(level) = p["available"].pointer("/of/1/lit").and_then(Value::as_i64) {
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
    let fact_key = format!("guard-fact-{}-{}", s.book.as_deref().unwrap_or(""), pid(p));
    let caption = p["available"]["fact"]
        .as_str()
        .map(|id| format!("Requires knowledge of {id}"))
        .unwrap_or_else(|| "Required scenario fact ID".into());
    body = body
        .child(pickers::text_line(k, s, &fact_key, &caption, |_, _| {}))
        .child(press(
            k,
            "Require this knowledge",
            "guard-fact",
            false,
            move |s| {
                let fact = focus(s, &fact_key);
                if !fact.trim().is_empty() {
                    change(s, |p| p["available"] = json!({"fact":fact.trim()}));
                }
            },
        ));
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
            target == other,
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
                                    .find(|r| pid(r) == id && r["owner"] == "personal")
                            })
                        {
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
            for row in definitions(s, "resources")
                .iter()
                .filter(|r| uses(&proc, &pid(r), "resources"))
            {
                if let Some(name) = source_name(s, row) {
                    let key = pid(row);
                    body = body.child(follow(
                        k,
                        format!("book-source-{name}-{key}-{}", pid(&proc)),
                        &format!("{} ← {name}", label_of(row)),
                        move |s| open_definitions(s, "resources", &key),
                    ));
                }
            }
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
                },
            ))
            .child(shell::prose(
                k,
                "The wording stays here. Choose the cost, dice and outcomes in Engine.",
            ));
    }
    body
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
            links = links.child(press(
                k,
                &format!(
                    "{} · {}",
                    source_name(s, &v)
                        .filter(|_| kind == "resources")
                        .map_or_else(|| label_of(&v), |name| format!("{} ← {name}", label_of(&v))),
                    impact.join(", ")
                ),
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
        assert_eq!(
            rows[2]["initial"], 1,
            "missing optional source preserves the authored fallback"
        );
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
    fn reader_identity_uses_only_typed_references() {
        let row = json!({"inputs":[{"name":"again","type":"number"}],"steps":[
            {"op":"adjust","resource":"reaction","set":{"lit":1}},
            {"op":"set","value":{"lit":{"ref":"value.again"}}}
        ]});
        assert!(!reads_setting(&row, "again"));
        assert!(!reads_setting(&row, "reactions_per_round"));
        assert!(reads_setting(
            &json!({"available":{"ref":"value.again"}}),
            "again"
        ));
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
