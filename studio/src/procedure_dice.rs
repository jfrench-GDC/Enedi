//! Named dice on the seated procedure document. A face is blank or a map of
//! attributes to pip counts. The numeric instrument faces are a different shape.
use super::*;
use crate::{paper, pickers};

const SELECTED: &str = "@engine.dice.selection";
const FACE: &str = "@engine.dice.face";

fn draft<'a>(s: &'a Studio, key: &str) -> &'a str {
    s.drafts.get(key).map(|d| d.text.as_str()).unwrap_or("")
}

fn document(s: &Studio) -> Value {
    Value::Object(document_map(s))
}

fn change(s: &mut Studio, edit: impl FnOnce(&mut Value)) {
    if s.book_editable() {
        let mut doc = document(s);
        edit(&mut doc);
        save_document(
            s,
            doc.as_object_mut().map(std::mem::take).unwrap_or_default(),
        );
    }
}

fn dice(doc: &Value) -> impl Iterator<Item = &Value> {
    doc["dice"].as_array().into_iter().flatten()
}

fn die_id(row: &Value) -> &str {
    row["id"].as_str().unwrap_or("")
}

fn die_name<'a>(doc: &'a Value, id: &'a str) -> &'a str {
    doc["presents"]["studio_dice"][id].as_str().unwrap_or(id)
}

fn attributes(s: &Studio, doc: &Value) -> Vec<String> {
    let mut names = s
        .open_book_doc()
        .and_then(|book| book.mechanics.get("attributes"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str().map(str::to_owned))
                .filter(|name| !name.is_empty())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    if names.is_empty() {
        names = s
            .open_book_doc()
            .and_then(|book| book.mechanics.get("abilities"))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
    }
    for die in dice(doc) {
        for face in die["faces"].as_array().into_iter().flatten() {
            if let Some(map) = face.as_object() {
                for name in map.keys() {
                    if !names.iter().any(|have| have == name) {
                        names.push(name.clone());
                    }
                }
            }
        }
    }
    names
}

fn face_total(face: &Value) -> i64 {
    face.as_object()
        .map(|map| map.values().filter_map(Value::as_i64).sum())
        .unwrap_or(0)
}

fn face_caption(face: &Value, index: usize) -> String {
    let Some(map) = face.as_object().filter(|map| !map.is_empty()) else {
        return format!("Face {} · blank", index + 1);
    };
    let shown = map
        .iter()
        .map(|(name, count)| format!("{name} {count}"))
        .collect::<Vec<_>>()
        .join(", ");
    format!("Face {} · {shown}", index + 1)
}

fn issues(doc: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for die in dice(doc) {
        let id = die_id(die);
        if die["sheet"].is_string() {
            continue;
        }
        let cap = die["cap"].as_i64().unwrap_or(0);
        if cap < 1 {
            found.push(format!("{} needs a positive cap.", die_name(doc, id)));
        }
        let faces = die["faces"].as_array().cloned().unwrap_or_default();
        if faces.is_empty() {
            found.push(format!("{} needs at least one face.", die_name(doc, id)));
        }
        for (index, face) in faces.iter().enumerate() {
            if !face.is_object() {
                found.push(format!(
                    "{} face {} is blank or a map of attributes.",
                    die_name(doc, id),
                    index + 1
                ));
                continue;
            }
            if cap > 0 && face_total(face) > cap {
                found.push(format!(
                    "{} face {} holds more than {cap} points.",
                    die_name(doc, id),
                    index + 1
                ));
            }
        }
    }
    found
}

fn select(s: &mut Studio, id: &str) {
    remember(s, SELECTED, id);
    remember(s, FACE, "0");
    s.inspector.set_open(true);
}

fn create(s: &mut Studio, name: &str) {
    let doc = document(s);
    let mut id = crate::model::slug(name);
    if id.is_empty() {
        s.status = "Give this die a name with at least one letter or number.".into();
        return;
    }
    let stem = id.clone();
    let mut suffix = 2;
    while dice(&doc).any(|row| die_id(row) == id) {
        id = format!("{stem}-{suffix}");
        suffix += 1;
    }
    change(s, |doc| {
        if doc["dice"].is_null() {
            doc["dice"] = json!([]);
        }
        if let Some(rows) = doc["dice"].as_array_mut() {
            rows.push(json!({"id": id, "cap": 3, "faces": [{}, {}]}));
        }
        doc["presents"]["studio_dice"][&id] = json!(name);
    });
    select(s, &id);
}

fn edit_die(s: &mut Studio, id: &str, edit: impl FnOnce(&mut Value)) {
    change(s, |doc| {
        if let Some(row) = doc["dice"]
            .as_array_mut()
            .and_then(|rows| rows.iter_mut().find(|row| die_id(row) == id))
        {
            edit(row);
        }
    });
}

fn used(doc: &Value, id: &str) -> bool {
    fn walk(value: &Value, id: &str) -> bool {
        match value {
            Value::Array(rows) => rows.iter().any(|row| walk(row, id)),
            Value::Object(map) => {
                map.get("die").and_then(Value::as_str) == Some(id)
                    || map.values().any(|row| walk(row, id))
            }
            _ => false,
        }
    }
    doc["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|row| walk(row, id))
}

pub(super) fn page(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(author::value_tabs(s, k))
        .child(paper::lead(
            k,
            "Define the named dice this Book runs. A face is blank or shows one or more attributes. The points on a face cannot exceed the die cap.",
        ));
    if s.book_editable() {
        body = body.child(pickers::add_row(
            k,
            s,
            "@engine.dice.add-die",
            "New die name",
            |s, name| create(s, &name),
        ));
    }
    if dice(&doc).next().is_none() {
        body = body.child(shell::prose(k, "No named dice yet."));
    }
    for die in dice(&doc) {
        let id = die_id(die).to_string();
        let selected = draft(s, SELECTED) == id;
        let caption = if die["sheet"].is_string() {
            format!("{} · each character's own", die_name(&doc, &id))
        } else {
            format!(
                "{} · cap {}",
                die_name(&doc, &id),
                die["cap"].as_i64().unwrap_or(0)
            )
        };
        body = body.child(press(k, &caption, format!("die-select-{id}"), selected, {
            let id = id.clone();
            move |s| select(s, &id)
        }));
    }
    for issue in issues(&doc) {
        body = body.child(shell::prose(k, &issue));
    }
    paper::page(
        k,
        "engine-dice-scroll",
        "Engine values / Dice",
        "Dice",
        body,
    )
}

pub(super) fn inspector(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let id = draft(s, SELECTED);
    let Some(die) = dice(&doc).find(|row| die_id(row) == id) else {
        return shell::scrolling(
            col()
                .w_full()
                .padding(16.0)
                .gap(8.0)
                .child(shell::stack_title(k, "Dice"))
                .child(shell::prose(k, "Select a die to set its cap and faces.")),
        );
    };
    let faces = die["faces"].as_array().cloned().unwrap_or_default();
    let selected = draft(s, FACE)
        .parse::<usize>()
        .unwrap_or(0)
        .min(faces.len().saturating_sub(1));
    let cap = die["cap"].as_i64().unwrap_or(1).max(1);
    let owned = id.to_string();
    let mut side = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Named die"))
        .child(shell::stack_title(k, die_name(&doc, id)))
        .child(pickers::number(
            k,
            s,
            &format!("die-cap-{id}"),
            "Face cap",
            cap,
            1..=12,
            {
                let owned = owned.clone();
                move |s, value| edit_die(s, &owned, |row| row["cap"] = json!(value))
            },
        ));
    side = side.child(brought(s, k, die, id));
    if die["sheet"].is_string() {
        return shell::scrolling(side.child(remove_die(s, k, id)));
    }
    for (index, face) in faces.iter().enumerate() {
        side = side.child(press(
            k,
            &face_caption(face, index),
            format!("die-face-{index}"),
            index == selected,
            move |s| remember(s, FACE, &index.to_string()),
        ));
    }
    if s.book_editable() {
        side = side.child(press(k, "Add a face", "die-add-face", false, {
            let owned = owned.clone();
            move |s| {
                edit_die(s, &owned, |row| {
                    if row["faces"].as_array().is_none() {
                        row["faces"] = json!([]);
                    }
                    if let Some(faces) = row["faces"].as_array_mut() {
                        faces.push(json!({}));
                    }
                });
                let count = document(s)["dice"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .find(|row| die_id(row) == owned)
                    .and_then(|row| row["faces"].as_array())
                    .map(|faces| faces.len().saturating_sub(1))
                    .unwrap_or(0);
                remember(s, FACE, &count.to_string());
            }
        }));
    }
    if let Some(face) = faces.get(selected) {
        let names = attributes(s, &doc);
        if names.is_empty() {
            side = side.child(shell::prose(
                k,
                "Add an attribute on the Book, then put it on this face.",
            ));
        }
        for name in names {
            let count = face[&name].as_i64().unwrap_or(0);
            let chosen = count > 0;
            side = side.child(press(k, &name, format!("die-attr-{name}"), chosen, {
                let owned = owned.clone();
                let name = name.clone();
                move |s| {
                    edit_die(s, &owned, |row| {
                        let Some(face) = row["faces"]
                            .as_array_mut()
                            .and_then(|faces| faces.get_mut(selected))
                        else {
                            return;
                        };
                        if !face.is_object() {
                            *face = json!({});
                        }
                        if face[&name].as_i64().unwrap_or(0) > 0 {
                            if let Some(map) = face.as_object_mut() {
                                map.remove(&name);
                            }
                        } else {
                            face[&name] = json!(1);
                        }
                    });
                }
            }));
            if chosen {
                side = side.child(pickers::number(
                    k,
                    s,
                    &format!("die-pip-{id}-{selected}-{name}"),
                    &format!("{name} pips"),
                    count,
                    1..=cap,
                    {
                        let owned = owned.clone();
                        let name = name.clone();
                        move |s, value| {
                            edit_die(s, &owned, |row| {
                                if let Some(face) = row["faces"]
                                    .as_array_mut()
                                    .and_then(|faces| faces.get_mut(selected))
                                {
                                    face[&name] = json!(value);
                                }
                            });
                        }
                    },
                ));
            }
        }
        if face_total(face) > cap {
            side = side.child(shell::prose(
                k,
                &format!(
                    "This face holds more than {cap} points. Lower a pip count or raise the cap."
                ),
            ));
        } else if face.as_object().is_some_and(|map| map.is_empty()) {
            side = side.child(shell::prose(k, "A blank face adds nothing to the pool."));
        }
        if s.book_editable() && faces.len() > 1 {
            side = side.child(press(k, "Remove this face", "die-remove-face", false, {
                let owned = owned.clone();
                move |s| {
                    edit_die(s, &owned, |row| {
                        if let Some(faces) = row["faces"].as_array_mut() {
                            if selected < faces.len() && faces.len() > 1 {
                                faces.remove(selected);
                            }
                        }
                    });
                    remember(s, FACE, "0");
                }
            }));
        }
    }
    shell::scrolling(side.child(remove_die(s, k, id)))
}

/// Whether this die is the book's, or the ones each character was made with.
fn brought(s: &Studio, k: &Kit, die: &Value, id: &str) -> El {
    let book = s.books.iter().find(|row| Some(&row.id) == s.book.as_ref());
    let mut from: Vec<(String, String)> = book
        .and_then(|row| row.creation["sections"].as_array())
        .into_iter()
        .flatten()
        .filter(|part| part["kind"] == "dice")
        .filter_map(|part| {
            let key = part["key"].as_str()?;
            let title = part["title"].as_str().unwrap_or(key);
            Some((key.to_string(), format!("Each character's own · {title}")))
        })
        .collect();
    let now = die["sheet"].as_str().unwrap_or("");
    let body = col().w_full().min_w(0.0).gap(6.0);
    if from.is_empty() && now.is_empty() {
        return body.child(shell::prose(
            k,
            "To let players make their own dice, add that part where the book says how a character is made.",
        ));
    }
    from.insert(0, (String::new(), "The faces set here".into()));
    let owned = id.to_string();
    body.child(pickers::choice_chips(
        k,
        "Whose faces",
        &format!("die-sheet-{id}"),
        &from,
        &[now.to_string()],
        move |s, key| {
            edit_die(s, &owned, |row| {
                let Some(row) = row.as_object_mut() else {
                    return;
                };
                if key.is_empty() {
                    row.remove("sheet");
                    row.entry("faces").or_insert(json!([{}, {}]));
                } else {
                    row.remove("faces");
                    row.insert("sheet".into(), json!(key));
                }
            })
        },
    ))
}

fn remove_die(s: &Studio, k: &Kit, id: &str) -> El {
    let owned = id.to_string();
    let mut side = col().w_full();
    if s.book_editable() {
        side = side.child(press(k, "Remove this die", "die-remove", false, {
            let owned = owned.clone();
            move |s| {
                let doc = document(s);
                if used(&doc, &owned) {
                    s.status =
                        "This die is still used by a procedure. Change that step first.".into();
                    return;
                }
                change(s, |doc| {
                    if let Some(rows) = doc["dice"].as_array_mut() {
                        rows.retain(|row| die_id(row) != owned);
                    }
                    if let Some(names) = doc["presents"]["studio_dice"].as_object_mut() {
                        names.remove(&owned);
                    }
                });
                remember(s, SELECTED, "");
            }
        }));
    }
    side
}
