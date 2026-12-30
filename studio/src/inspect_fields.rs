//! Typed controls over the Board's existing JSON drafts. Edit one path at a time
//! so fields from other rulesets (and unrecognized shapes) survive.

use std::rc::Rc;

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextArea, TextInput};
use serde_json::{Value, json};

use super::{Studio, clocks, pair, reference, select, shell};

const TYPED: &str = "@inspector.typed.";
const ABILITY: &str = "@inspector.selected-ability";

fn draft<'a>(s: &'a Studio, key: &str) -> &'a str {
    s.drafts
        .get(key)
        .map(|edit| edit.text.as_str())
        .unwrap_or_default()
}

fn parse(text: &str) -> serde_json::Result<Value> {
    if text.trim().is_empty() {
        Ok(Value::Null)
    } else {
        serde_json::from_str(text)
    }
}

fn path(parent: &str, key: &str) -> String {
    format!("{parent}/{}", key.replace('~', "~0").replace('/', "~1"))
}

fn clear_typed(s: &mut Studio, root: &str) {
    let prefix = format!("{TYPED}{root}:");
    s.drafts.retain(|key, _| !key.starts_with(&prefix));
}

fn update(s: &mut Studio, root: &str, structural: bool, edit: impl FnOnce(&mut Value)) {
    let Ok(mut value) = parse(draft(s, root)) else {
        return;
    };
    let old = value.clone();
    edit(&mut value);
    if value != old {
        if structural {
            clear_typed(s, root);
        }
        s.set_draft(root, &value.to_string());
    }
}

fn object_at<'a>(
    value: &'a mut Value,
    target: &str,
) -> Option<&'a mut serde_json::Map<String, Value>> {
    let value = value.pointer_mut(target)?;
    if value.is_null() {
        *value = json!({});
    }
    value.as_object_mut()
}

fn insert(s: &mut Studio, root: &str, target: &str, key: &str, value: Value) {
    update(s, root, true, |doc| {
        if let Some(map) = object_at(doc, target) {
            map.entry(key.to_owned()).or_insert(value);
        }
    });
}

fn remove_key(s: &mut Studio, root: &str, target: &str, key: &str) {
    update(s, root, true, |doc| {
        if let Some(map) = doc.pointer_mut(target).and_then(Value::as_object_mut) {
            map.remove(key);
        }
    });
}

fn button(k: &Kit, label: &str, id: String, edit: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(edit)
        .build(k)
        .key(id)
}

fn group(k: &Kit, label: &str) -> El {
    col().w_full().gap(8.0).child(shell::kicker(k, label))
}

fn raw(s: &Studio, k: &Kit, root: &'static str, show: bool) -> El {
    let toggle = format!("@inspector.raw.{root}");
    let open = show || draft(s, &toggle) == "true";
    let mut group = col().w_full().gap(6.0);
    if !show {
        let label = if open { "Hide raw data" } else { "Raw data" };
        group = group.child(button(k, label, toggle.clone(), move |s| {
            s.draft_mut(&toggle).text = (!open).to_string();
        }));
    }
    if let Some(edit) = s.drafts.get(root).filter(|_| open) {
        group = group.child(
            Field::new()
                .label("Authored JSON")
                .control(
                    TextArea::new(edit)
                        .label("Authored JSON")
                        .width(None)
                        .rows(4)
                        .on_edit(move |s: &mut Studio| s.draft_mut(root))
                        .on_change(move |s: &mut Studio, _| {
                            clear_typed(s, root);
                            s.commit_selection();
                        })
                        .build(k),
                )
                .build(k),
        );
    }
    group
}

#[derive(Clone, Copy)]
enum Input {
    Integer,
    Text,
    Damage,
}

impl Input {
    fn read(self, text: &str) -> Option<Value> {
        match self {
            Self::Integer => text.trim().parse::<i64>().ok().map(Value::from),
            Self::Text => Some(Value::from(text)),
            Self::Damage => {
                let text = text.trim();
                if text.is_empty() {
                    None
                } else {
                    Some(
                        text.parse::<i64>()
                            .map(Value::from)
                            .unwrap_or_else(|_| Value::from(text)),
                    )
                }
            }
        }
    }
}

/// Write a field. One shown with its usual value has no place yet, so make it.
fn place_in(doc: &mut Value, target: &str, value: Value) {
    let mut at = doc;
    for name in target.split('/').skip(1) {
        let name = name.replace("~1", "/").replace("~0", "~");
        let next = match at {
            Value::Object(held) => Some(held.entry(name).or_insert_with(|| json!({}))),
            Value::Array(rows) => name.parse().ok().and_then(|i: usize| rows.get_mut(i)),
            _ => None,
        };
        let Some(next) = next else { return };
        at = next;
    }
    *at = value;
}

fn value_input(
    s: &Studio,
    k: &Kit,
    root: &'static str,
    target: String,
    label: &str,
    value: &Value,
    kind: Input,
) -> El {
    let initial = match (kind, value) {
        (Input::Integer | Input::Damage, Value::Number(n)) if n.is_i64() => n.to_string(),
        (Input::Text | Input::Damage, Value::String(text)) => text.clone(),
        _ => {
            return shell::prose(
                k,
                &format!("{label} uses an authored value; edit it under Raw data."),
            );
        }
    };
    let key = format!("{TYPED}{root}:{target}");
    let fallback = TextEdit::new(&initial);
    let edit = s.drafts.get(&key).unwrap_or(&fallback);
    let invalid = kind.read(&edit.text).is_none();
    let read = key.clone();
    let place = format!("typed-{root}{}", target.replace('/', "-"));
    Field::new()
        .label(label)
        .control(
            col().w_full().key(place).child(
                TextInput::new(edit)
                    .label(label)
                    .width(None)
                    .invalid(invalid)
                    .on_edit(move |s: &mut Studio| {
                        s.drafts
                            .entry(key.clone())
                            .or_insert_with(|| TextEdit::new(&initial))
                    })
                    .on_change(move |s: &mut Studio, _| {
                        let Some(next) = kind.read(draft(s, &read)) else {
                            return;
                        };
                        update(s, root, false, |doc| {
                            place_in(doc, &target, next);
                        });
                    })
                    .build(k),
            ),
        )
        .build(k)
}

pub(super) fn ability_choices(s: &Studio, tags: bool) -> Vec<(String, String)> {
    keys(s, tags)
}

/// Attribute / ability names for the open scenario's ruleset only.
///
/// Profiles store them under mechanics `attributes` (Dicebound) or `abilities`
/// (Ember-Lite and similar). A hardcoded union across every family used to leak
/// CHA next to Brawn in Environment shifts and feature checks.
fn ruleset_ability_names(s: &Studio) -> Vec<String> {
    let id = s
        .open_scenario()
        .map(|scene| scene.ruleset.as_str())
        .unwrap_or("");
    let book = s.books.iter().find(|book| book.id == id);
    let named = |key: &str| {
        book.and_then(|book| book.mechanics.get(key))
            .and_then(|value| value.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.trim().is_empty())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };
    let mut names = named("attributes");
    if names.is_empty() {
        names = named("abilities");
    }
    names
}

fn keys(s: &Studio, tags: bool) -> Vec<(String, String)> {
    let mut names = ruleset_ability_names(s);
    if tags {
        names.push("perception".into());
    }
    if let Some(scene) = s.open_scenario() {
        for feature in scene.places.iter().flat_map(|place| &place.features) {
            names.push(feature.check.ability.clone());
            if tags {
                names.push(feature.check.tag.clone());
            }
        }
    }
    names.retain(|name| !name.trim().is_empty());
    names.sort_unstable();
    names.dedup();
    names.into_iter().map(|name| (name.clone(), name)).collect()
}

fn without_present(value: &Value, mut options: Vec<(String, String)>) -> Vec<(String, String)> {
    options.retain(|(key, _)| value.get(key).is_none());
    options
}

fn numeric_map(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    root: &'static str,
    target: &str,
    title: &str,
    value: &Value,
    is_shift: bool,
) -> El {
    let mut group = group(k, title);
    if let Some(map) = value.as_object() {
        for (key, value) in map {
            let full = path(target, key);
            group = group.child(value_input(
                s,
                k,
                root,
                full.clone(),
                key,
                value,
                Input::Integer,
            ));
            if value.as_i64().is_some() {
                let parent = target.to_owned();
                let key = key.clone();
                group = group.child(button(
                    k,
                    &format!("Remove {key}"),
                    format!("remove-{root}{full}"),
                    move |s| remove_key(s, root, &parent, &key),
                ));
            }
        }
    } else if !value.is_null() {
        return group.child(shell::prose(
            k,
            "This uses an authored shape; edit it under Raw data.",
        ));
    }
    let parent = target.to_owned();
    let options = without_present(value, keys(s, is_shift));
    let label = if is_shift {
        "Add ability or tag"
    } else {
        "Add resource cost"
    };
    let initial = if is_shift { 0 } else { 1 };
    if !options.is_empty() {
        group = group.child(select(
            k,
            s,
            layer,
            label,
            &format!("add-{root}{target}"),
            "",
            options,
            move |s, key| insert(s, root, &parent, key, json!(initial)),
        ));
    }
    let key = format!("@inspector.custom.{root}:{target}");
    let read = key.clone();
    let write = key.clone();
    let parent = target.to_owned();
    let empty = TextEdit::new("");
    let edit = s.drafts.get(&key).unwrap_or(&empty);
    group.child(
        row()
            .gap(6.0)
            .items_center()
            .child(
                TextInput::new(edit)
                    .label("Custom ability or tag")
                    .placeholder("Custom name")
                    .width(None)
                    .on_edit(move |s: &mut Studio| s.draft_mut(&write))
                    .build(k)
                    .min_w(0.0)
                    .grow(1.0),
            )
            .child(button(k, "Add", key, move |s| {
                let name = draft(s, &read).trim().to_owned();
                if !name.is_empty() {
                    insert(s, root, &parent, &name, json!(initial));
                    s.drafts.remove(&read);
                }
            })),
    )
}

pub(super) fn environment(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let root = "environment";
    let parsed = parse(draft(s, root));
    let bad = !matches!(parsed, Ok(Value::Object(_) | Value::Null));
    let mut panel = col().w_full().gap(8.0);
    if !bad {
        panel = panel
            .child(shell::prose(
                k,
                "A shift changes a check’s DC. The check tag takes precedence over its ability.",
            ))
            .child(numeric_map(
                s,
                k,
                layer,
                root,
                "",
                "Environment shifts",
                &parsed.unwrap_or_default(),
                true,
            ));
    } else {
        panel = panel.child(shell::prose(
            k,
            "Environment shifts use an authored shape or invalid JSON.",
        ));
    }
    panel.child(raw(s, k, root, bad))
}

const EFFECTS: &[(&str, &str)] = &[
    ("damage", "Damage (number or dice)"),
    ("heal", "Heal"),
    ("sanity", "Sanity"),
    ("grant", "Grant item"),
    ("learn", "Learn fact"),
    ("journal", "Journal text"),
    ("condition", "Condition"),
];

fn refs(s: &Studio, item: bool) -> Vec<(String, String)> {
    s.open_scenario()
        .map(|scene| {
            if item {
                scene
                    .items
                    .iter()
                    .map(|row| reference(&row.id, &row.name))
                    .collect()
            } else {
                scene
                    .facts
                    .iter()
                    .map(|row| reference(&row.id, &row.text))
                    .collect()
            }
        })
        .unwrap_or_default()
}

fn ref_effect(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    root: &'static str,
    target: String,
    label: &str,
    value: &Value,
    options: Vec<(String, String)>,
) -> El {
    let mut panel = group(k, label);
    if let Some(rows) = value.as_array() {
        for (i, row) in rows.iter().enumerate() {
            let Some(id) = row.as_str() else { continue };
            let at = path(&target, &i.to_string());
            let replace = at.clone();
            panel = panel.child(select(
                k,
                s,
                layer,
                label,
                &format!("{root}{at}"),
                id,
                options.clone(),
                move |s, id| {
                    update(s, root, true, |doc| {
                        if let Some(slot) = doc.pointer_mut(&replace) {
                            *slot = json!(id);
                        }
                    })
                },
            ));
            let delete = target.clone();
            panel = panel.child(button(
                k,
                "Remove reference",
                format!("remove-{root}{at}"),
                move |s| {
                    update(s, root, true, |doc| {
                        if let Some(rows) = doc.pointer_mut(&delete).and_then(Value::as_array_mut) {
                            if i < rows.len() {
                                rows.remove(i);
                            }
                        }
                    })
                },
            ));
        }
        if rows.iter().any(|row| !row.is_string()) {
            panel = panel.child(shell::prose(
                k,
                "Other authored references are available under Raw data.",
            ));
        }
        let add = target.clone();
        let choices = options
            .into_iter()
            .filter(|(id, _)| !rows.iter().any(|row| row.as_str() == Some(id)))
            .collect::<Vec<_>>();
        if !choices.is_empty() {
            panel = panel.child(select(
                k,
                s,
                layer,
                "Add reference",
                &format!("add-{root}{target}"),
                "",
                choices,
                move |s, id| {
                    update(s, root, true, |doc| {
                        if let Some(rows) = doc.pointer_mut(&add).and_then(Value::as_array_mut) {
                            rows.push(json!(id));
                        }
                    })
                },
            ));
        }
    } else if let Some(id) = value.as_str() {
        let set = target.clone();
        panel = panel.child(select(
            k,
            s,
            layer,
            label,
            &format!("{root}{target}"),
            id,
            options,
            move |s, id| {
                update(s, root, true, |doc| {
                    if let Some(slot) = doc.pointer_mut(&set) {
                        *slot = json!(id);
                    }
                })
            },
        ));
    } else {
        panel = panel.child(shell::prose(
            k,
            "This reference uses an authored shape; edit it under Raw data.",
        ));
    }
    panel
}

fn effects(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    root: &'static str,
    target: &str,
    title: &str,
    value: &Value,
) -> El {
    let mut panel = group(k, title);
    if !value.is_null() && !value.is_object() {
        return panel.child(shell::prose(
            k,
            "This effect uses an authored shape; edit it under Raw data.",
        ));
    }
    let mut options = vec![];
    for (key, label) in EFFECTS {
        let Some(value) = value.get(key) else {
            options.push(pair(key, label));
            continue;
        };
        let at = path(target, key);
        panel = panel.child(match *key {
            "grant" | "learn" => ref_effect(
                s,
                k,
                layer,
                root,
                at.clone(),
                label,
                value,
                refs(s, *key == "grant"),
            ),
            _ => value_input(
                s,
                k,
                root,
                at.clone(),
                label,
                value,
                match *key {
                    "damage" => Input::Damage,
                    "heal" | "sanity" => Input::Integer,
                    _ => Input::Text,
                },
            ),
        });
        let parent = target.to_owned();
        panel = panel.child(button(
            k,
            &format!("Remove {label}"),
            format!("remove-{root}{at}"),
            move |s| remove_key(s, root, &parent, key),
        ));
    }
    if value.as_object().is_some_and(|map| {
        map.keys()
            .any(|key| !EFFECTS.iter().any(|(known, _)| known == key))
    }) {
        panel = panel.child(shell::prose(
            k,
            "Other authored effects are kept under Raw data.",
        ));
    }
    if !options.is_empty() {
        let parent = target.to_owned();
        panel = panel.child(select(
            k,
            s,
            layer,
            "Add effect",
            &format!("add-{root}{target}"),
            "",
            options,
            move |s, key| {
                insert(
                    s,
                    root,
                    &parent,
                    key,
                    match key {
                        "grant" | "learn" => json!([]),
                        "journal" | "condition" => json!(""),
                        _ => json!(0),
                    },
                )
            },
        ));
    }
    panel
}

fn ability(s: &Studio, k: &Kit, layer: &mut Vec<El>, i: usize, value: &Value) -> El {
    let root = "abilities";
    let at = format!("/{i}");
    let mut panel = col().w_full().gap(12.0);
    if !value.is_object() {
        return panel.child(shell::prose(
            k,
            "This ability uses an authored shape; edit it under Raw data.",
        ));
    }
    panel = panel.child(value.get("name").map_or_else(
        || {
            button(k, "Add a name", format!("name-{i}"), move |s| {
                insert(s, root, &format!("/{i}"), "name", json!(""))
            })
        },
        |name| value_input(s, k, root, path(&at, "name"), "Name", name, Input::Text),
    ));
    for (field, title) in [
        ("cost", "Resource costs"),
        ("check", "Check"),
        ("effect", "Success"),
        ("partial_effect", "Partial success"),
        ("fail_effect", "Failure"),
    ] {
        let target = path(&at, field);
        let value = value.get(field).unwrap_or(&Value::Null);
        if value.is_null() {
            panel = panel.child(button(
                k,
                &format!("Add {title}"),
                format!("add-ability{target}"),
                move |s| {
                    update(s, root, true, |doc| {
                        if let Some(map) = object_at(doc, &format!("/{i}")) {
                            let slot = map.entry(field).or_insert(Value::Null);
                            if slot.is_null() {
                                *slot = json!({});
                            }
                        }
                    });
                },
            ));
        } else if field == "cost" {
            panel = panel.child(numeric_map(s, k, layer, root, &target, title, value, false));
        } else if field == "check" {
            panel = panel.child(check(s, k, layer, root, &target, value));
        } else {
            panel = panel.child(effects(s, k, layer, root, &target, title, value));
        }
    }
    panel.child(button(
        k,
        "Remove ability",
        format!("remove-ability-{i}"),
        move |s| {
            update(s, root, true, |doc| {
                if let Some(rows) = doc.as_array_mut() {
                    if i < rows.len() {
                        rows.remove(i);
                    }
                }
            });
            s.drafts.remove(ABILITY);
        },
    ))
}

fn check(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    root: &'static str,
    at: &str,
    value: &Value,
) -> El {
    let mut panel = group(k, "Check");
    if !value.is_object() {
        return panel.child(shell::prose(
            k,
            "This check uses an authored shape; edit it under Raw data.",
        ));
    }
    let ability = value.get("ability").unwrap_or(&Value::Null);
    if ability.is_null() || ability.is_string() {
        let parent = at.to_owned();
        let mut options = vec![pair("", "Any ability")];
        options.extend(keys(s, false));
        panel = panel.child(select(
            k,
            s,
            layer,
            "Ability",
            &format!("{root}{at}/ability"),
            ability.as_str().unwrap_or_default(),
            options,
            move |s, key| {
                update(s, root, true, |doc| {
                    if let Some(map) = object_at(doc, &parent) {
                        map.insert("ability".into(), json!(key));
                    }
                });
            },
        ));
    }
    for (key, label, kind, default) in [
        ("tag", "Tag", Input::Text, json!("")),
        ("dc", "DC", Input::Integer, json!(10)),
        ("partial", "Partial width", Input::Integer, json!(0)),
        ("choice", "Choice", Input::Integer, json!(0)),
        ("per_point", "Per point", Input::Integer, json!(0)),
    ] {
        let target = path(at, key);
        panel = panel.child(if let Some(val) = value.get(key) {
            value_input(s, k, root, target, label, val, kind)
        } else {
            let parent = at.to_owned();
            button(
                k,
                &format!("Set {label}"),
                format!("add-check{target}"),
                move |s| insert(s, root, &parent, key, default.clone()),
            )
        });
    }
    let parent = at
        .rsplit_once('/')
        .map_or("", |(parent, _)| parent)
        .to_owned();
    panel.child(button(
        k,
        "Remove check",
        format!("remove-check{at}"),
        move |s| remove_key(s, root, &parent, "check"),
    ))
}

pub(super) fn item(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let effect = parse(draft(s, "effect"));
    let bad_effect = !matches!(effect, Ok(Value::Object(_) | Value::Null));
    let mut panel = col().w_full().gap(12.0);
    if !bad_effect {
        panel = panel.child(effects(
            s,
            k,
            layer,
            "effect",
            "",
            "Item effects",
            &effect.unwrap_or_default(),
        ));
    } else {
        panel = panel.child(shell::prose(
            k,
            "Item effects use an authored shape or invalid JSON.",
        ));
    }
    panel = panel
        .child(raw(s, k, "effect", bad_effect))
        .child(shell::kicker(k, "Item abilities"));
    let abilities = match parse(draft(s, "abilities")) {
        Ok(Value::Null) => vec![],
        Ok(Value::Array(rows)) => rows,
        _ => {
            return panel
                .child(shell::prose(
                    k,
                    "Item abilities use an authored shape or invalid JSON.",
                ))
                .child(raw(s, k, "abilities", true));
        }
    };
    let root = "abilities";
    if !abilities.is_empty() {
        let selected = draft(s, ABILITY)
            .parse::<usize>()
            .ok()
            .filter(|i| *i < abilities.len())
            .unwrap_or(0);
        let options = abilities
            .iter()
            .enumerate()
            .map(|(i, row)| {
                (
                    i.to_string(),
                    format!(
                        "{} · {}",
                        i + 1,
                        row.get("name")
                            .or_else(|| row.get("id"))
                            .and_then(Value::as_str)
                            .filter(|name| !name.trim().is_empty())
                            .unwrap_or("Unnamed ability")
                    ),
                )
            })
            .collect();
        panel = panel
            .child(select(
                k,
                s,
                layer,
                "Ability",
                ABILITY,
                &selected.to_string(),
                options,
                |s, id| s.draft_mut(ABILITY).text = id.into(),
            ))
            .child(
                ability(s, k, layer, selected, &abilities[selected])
                    .key(format!("ability-row-{selected}")),
            );
    }
    panel
        .child(button(k, "Add ability", "add-ability".into(), |s| {
            let mut selected = None;
            update(s, root, true, |doc| {
                if doc.is_null() {
                    *doc = json!([]);
                }
                if let Some(rows) = doc.as_array_mut() {
                    selected = Some(rows.len());
                    rows.push(json!({"name": ""}));
                }
            });
            if let Some(i) = selected {
                s.draft_mut(ABILITY).text = i.to_string();
            }
        }))
        .child(raw(s, k, root, false))
}

pub(super) fn enemies(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let root = "enemies";
    let parsed = parse(draft(s, root));
    let mut panel = col().w_full().gap(8.0).child(shell::prose(
        k,
        "Each enemy needs a name. Hit points, armor, to-hit, and damage are optional. Clocks use the World catalog.",
    ));
    // A book with rules of its own can read further numbers from an enemy.
    let own = s
        .open_scenario()
        .and_then(|scene| s.books.iter().find(|book| book.id == scene.ruleset))
        .and_then(|book| book.mechanics.get("procedures"))
        .map(crate::procedure_ui::journeys_page::enemy_numbers)
        .unwrap_or_default();
    match parsed {
        Ok(Value::Array(rows)) => {
            for (i, row) in rows.iter().enumerate() {
                let target = format!("/{i}");
                let name = row.get("name").and_then(Value::as_str).unwrap_or("Enemy");
                let mut card = group(k, name);
                for (key, label, kind) in [
                    ("name", "Name", Input::Text),
                    ("hp", "Hit points", Input::Integer),
                    ("ac", "Armor", Input::Integer),
                    ("to_hit", "To hit", Input::Integer),
                    ("damage", "Damage", Input::Damage),
                ] {
                    let value = match (kind, row.get(key)) {
                        (_, Some(value)) => value.clone(),
                        (Input::Integer, None) => json!(0),
                        _ => json!(""),
                    };
                    let path = format!("{target}/{key}");
                    card = card.child(value_input(s, k, root, path, label, &value, kind));
                }
                for (key, label, usual) in &own {
                    let value = row["numbers"].get(key).cloned();
                    let value = value.unwrap_or(json!(usual));
                    let path = format!("{target}/numbers/{key}");
                    card = card.child(value_input(s, k, root, path, label, &value, Input::Integer));
                }
                let scope = match &s.selection {
                    crate::model::Selection::Threat(id) => format!("{id}.{i}"),
                    _ => format!("enemy.{i}"),
                };
                let enemy = row.as_object().cloned().unwrap_or_default();
                let edit: crate::enemy_attacks::Edit = Rc::new(move |s, structural, change| {
                    update(s, root, structural, |doc| {
                        if let Some(map) = doc
                            .pointer_mut(&format!("/{i}"))
                            .and_then(Value::as_object_mut)
                        {
                            change(map);
                        }
                    });
                });
                card = card.child(crate::enemy_attacks::editor(
                    s, k, layer, &scope, &enemy, edit,
                ));
                card = card.child(clocks::enemy_clock_editor(s, k, layer, root, i));
                card = card.child(button(
                    k,
                    "Remove enemy",
                    format!("remove-enemy-{i}"),
                    move |s| {
                        update(s, root, true, |doc| {
                            if let Some(rows) = doc.as_array_mut() {
                                if i < rows.len() {
                                    rows.remove(i);
                                }
                            }
                        });
                    },
                ));
                panel = panel.child(card);
            }
            panel = panel.child(button(k, "Add enemy", "add-enemy".into(), |s| {
                update(s, root, true, |doc| {
                    let rows = match doc {
                        Value::Array(rows) => rows,
                        _ => {
                            *doc = json!([]);
                            doc.as_array_mut().unwrap()
                        }
                    };
                    rows.push(
                        json!({"name": "Enemy", "hp": 3, "ac": 10, "to_hit": 0, "damage": "1d4"}),
                    );
                });
            }));
            panel.child(raw(s, k, root, false))
        }
        Ok(Value::Null) => panel
            .child(button(k, "Add enemy", "add-enemy".into(), |s| {
                s.set_draft(
                    root,
                    "[{\"name\":\"Enemy\",\"hp\":3,\"ac\":10,\"to_hit\":0,\"damage\":\"1d4\"}]",
                );
            }))
            .child(raw(s, k, root, false)),
        _ => panel
            .child(shell::prose(
                k,
                "Enemies use an authored shape or invalid JSON.",
            ))
            .child(raw(s, k, root, true)),
    }
}

pub(super) fn reward(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let root = "reward";
    let parsed = parse(draft(s, root));
    let mut panel = col().w_full().gap(8.0).child(shell::prose(
        k,
        "Rewards can name items from this scenario or free-form notes.",
    ));
    let items = s
        .open_scenario()
        .map(|scene| {
            scene
                .items
                .iter()
                .map(|item| {
                    (
                        item.id.clone(),
                        if item.name.is_empty() {
                            item.id.clone()
                        } else {
                            item.name.clone()
                        },
                    )
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    match parsed {
        Ok(Value::Array(rows)) => {
            for (i, row) in rows.iter().enumerate() {
                let current = row.as_str().unwrap_or_default();
                let mut options = items.clone();
                if !current.is_empty() && options.iter().all(|(id, _)| id != current) {
                    options.push((current.to_owned(), format!("{current} (authored)")));
                }
                let idx = i;
                panel = panel
                    .child(select(
                        k,
                        s,
                        layer,
                        &format!("Reward {}", i + 1),
                        &format!("reward-{i}"),
                        current,
                        options,
                        move |s, value| {
                            update(s, root, false, |doc| {
                                if let Some(rows) = doc.as_array_mut() {
                                    if let Some(slot) = rows.get_mut(idx) {
                                        *slot = json!(value);
                                    }
                                }
                            });
                        },
                    ))
                    .child(button(
                        k,
                        "Remove",
                        format!("remove-reward-{i}"),
                        move |s| {
                            update(s, root, true, |doc| {
                                if let Some(rows) = doc.as_array_mut() {
                                    if i < rows.len() {
                                        rows.remove(i);
                                    }
                                }
                            });
                        },
                    ));
            }
            let options = items;
            panel = panel.child(select(
                k,
                s,
                layer,
                "Add item reward",
                "add-reward-item",
                "",
                options,
                move |s, value| {
                    update(s, root, true, |doc| {
                        let rows = match doc {
                            Value::Array(rows) => rows,
                            _ => {
                                *doc = json!([]);
                                doc.as_array_mut().unwrap()
                            }
                        };
                        rows.push(json!(value));
                    });
                },
            ));
            panel
                .child(button(k, "Add note", "add-reward-note".into(), |s| {
                    update(s, root, true, |doc| {
                        let rows = match doc {
                            Value::Array(rows) => rows,
                            _ => {
                                *doc = json!([]);
                                doc.as_array_mut().unwrap()
                            }
                        };
                        rows.push(json!("reward"));
                    });
                }))
                .child(raw(s, k, root, false))
        }
        Ok(Value::Null) => panel
            .child(button(k, "Add note", "add-reward-note".into(), |s| {
                s.set_draft(root, "[\"reward\"]");
            }))
            .child(raw(s, k, root, false)),
        _ => panel
            .child(shell::prose(
                k,
                "Rewards use an authored shape or invalid JSON.",
            ))
            .child(raw(s, k, root, true)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_edits_keep_unknown_ability_fields_and_uneditable_rows() {
        let mut s = Studio::sample();
        let original = json!([
            {"name": "read", "effect": {"sanity": -1, "extension": {"deep": [1, null]}},
             "check": {"partial": true}, "homebrew": "unchanged"},
            "a future row"
        ]);
        s.draft_mut("abilities").text = original.to_string();
        update(&mut s, "abilities", false, |doc| {
            *doc.pointer_mut("/0/effect/sanity").unwrap() = Input::Integer.read("+2").unwrap();
        });
        let mut expected = original;
        expected[0]["effect"]["sanity"] = json!(2);
        assert_eq!(parse(draft(&s, "abilities")).unwrap(), expected);
    }

    #[test]
    fn shift_paths_escape_authored_keys_and_do_not_replace_invalid_json() {
        let mut s = Studio::sample();
        let before = r#"{"alien":[1,2]}"#;
        s.draft_mut("environment").text = before.into();
        insert(&mut s, "environment", "", "slash/~", json!(1));
        update(&mut s, "environment", false, |doc| {
            *doc.pointer_mut(&path("", "slash/~")).unwrap() = json!(-3);
        });
        assert_eq!(
            parse(draft(&s, "environment")).unwrap(),
            json!({"alien": [1, 2], "slash/~": -3})
        );
        s.draft_mut("environment").text = "{".into();
        insert(&mut s, "environment", "", "Vision", json!(0));
        assert_eq!(draft(&s, "environment"), "{");
        assert!(Input::Integer.read("2.5").is_none());
    }

    #[test]
    fn ability_choices_stay_on_the_open_scenario_ruleset() {
        let mut s = Studio::sample();
        s.open_scenario_board("ember-hollow");
        let ember: Vec<_> = ability_choices(&s, false)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert!(ember.iter().any(|name| name == "STR" || name == "DEX"));
        assert!(!ember.iter().any(|name| name == "Brawn" || name == "CON"));

        s.open_scenario_board("minster-requiem");
        let dicebound: Vec<_> = ability_choices(&s, false)
            .into_iter()
            .map(|(key, _)| key)
            .collect();
        assert!(dicebound.iter().any(|name| name == "Brawn"));
        assert!(dicebound.iter().any(|name| name == "Finesse"));
        assert!(!dicebound.iter().any(|name| {
            matches!(name.as_str(), "STR" | "DEX" | "CON" | "INT" | "WIS" | "CHA")
        }));
    }

    #[test]
    fn a_scenario_enemy_edits_its_attacks_and_selection_die_in_the_inspector() {
        let _older = crate::hold::older_games();
        use rune::{Cx, Env, Runtime};

        fn view(s: &Studio, _: &mut Cx<Studio>) -> El {
            let k = Kit::neutral(true);
            let mut layer = vec![];
            let body = enemies(s, &k, &mut layer);
            rune::el()
                .w_full()
                .h_full()
                .child(shell::scrolling(body))
                .children(layer)
        }
        fn press(rt: &mut Runtime<Studio>, key: &str) {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        fn authored(rt: &Runtime<Studio>) -> Value {
            let scene = rt.state.open_scenario().unwrap();
            let threat = scene
                .threats
                .iter()
                .find(|t| t.id == "red-procession")
                .unwrap();
            serde_json::from_str(&threat.enemies).unwrap()
        }

        let mut s = Studio::sample();
        s.open_scenario_board("minster-requiem");
        s.select_threat("red-procession");
        let mut rt = Runtime::new(
            s,
            view,
            (420.0, 6000.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let original = authored(&rt);
        assert_eq!(original[0]["attack_choice"]["die"], "d6");
        // The Townsman's two attacks and the range table show as cards and rows.
        for key in [
            "attack-card-red-procession.0-0",
            "attack-card-red-procession.0-1",
            "attack-row-red-procession.0-0",
            "attack-row-red-procession.0-1",
            "atk-die-red-procession.0-trigger",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        assert!(rt.find("attack-problems-red-procession.0").is_none());
        // Remove the 6 row: the gap is named inline, the rest of the enemy is untouched.
        press(&mut rt, "attack-row-remove-red-procession.0-1");
        assert!(rt.find("attack-problems-red-procession.0").is_some());
        assert_eq!(
            authored(&rt)[0]["attack_choice"]["table"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        assert_eq!(authored(&rt)[0]["clocks"], original[0]["clocks"]);
        // Add range puts the face back; the rule is valid and equals what shipped.
        press(&mut rt, "attack-row-add-red-procession.0");
        assert!(rt.find("attack-problems-red-procession.0").is_none());
        let rule = authored(&rt)[0]["attack_choice"].clone();
        assert_eq!(rule["table"][1]["range"], json!([6, 6]));
        // Choosing which attack the 6 uses is a select over this enemy's attacks.
        press(&mut rt, "atk-pick-red-procession.0-1-trigger");
        press(&mut rt, "option0");
        assert_eq!(
            authored(&rt)[0]["attack_choice"]["table"][1]["attack"],
            "strike"
        );
        // A new enemy gets attacks from the same panel.
        press(&mut rt, "add-enemy");
        press(&mut rt, "attack-add-red-procession.1");
        let rows = authored(&rt);
        assert_eq!(rows[1]["attacks"][0]["damage"], "1d4");
        assert_eq!(rows[1]["attack_choice"]["die"], "d6");
        assert!(rt.find("attack-card-red-procession.1-1").is_some());
    }
}
