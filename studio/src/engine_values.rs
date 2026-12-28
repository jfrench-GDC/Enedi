//! Typed editors for a ruleset's engine values. Each value is drawn by what it is: a number
//! box, a switch, a list of names, a table of numbers, a die. The same `Book.mechanics` the
//! engine reads is edited in place, so there is no JSON to type and no draft to reconcile.

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};
use serde_json::{Map, Value, json};

use crate::kit_controls::{dice_text, parse_dice};
use crate::model::{Book, RulingField, Studio};
use crate::pickers;
use crate::shell;

/// Names for the words a table can rename.
const LABEL_NAMES: &[(&str, &str)] = &[
    ("pool", "The pool"),
    ("round", "Rolling the round"),
    ("look", "Looking harder"),
    ("strike", "Bare fist"),
    ("hands", "Hands"),
    ("improvised", "Within reach"),
    ("sanity", "Sanity"),
    ("luck", "Luck"),
];

const DIE_SIDES: &[i64] = &[4, 6, 8, 10, 12, 20, 100];

fn label_name(key: &str) -> String {
    // Lines the table says, not words it renames (D-038).
    match key {
        "reaction_failed" => return "When a counter fails ({action} is its name)".into(),
        "reaction_spent" => return "When no counter is left this round".into(),
        _ => {}
    }
    LABEL_NAMES.iter().find(|(id, _)| *id == key).map_or_else(
        || cap(&key.replace('_', " ")),
        |(_, name)| (*name).to_string(),
    )
}

fn cap(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// The smallest and largest a number value may be, by what it is.
fn int_range(key: &str) -> std::ops::RangeInclusive<i64> {
    match key {
        "fist_to_hit" | "easy_mod" | "hard_mod" | "difficulty_default" => -100..=100,
        "difficulty" => 2..=10,
        "again" => 0..=10,
        "marginal_at" | "complete_at" | "exceptional_at" | "willpower_gain" => 0..=10,
        "reactions_per_round" => 1..=9,
        "die_count" | "die_sides" | "face_cap" | "point_budget" | "prof_divisor"
        | "hard_divisor" | "extreme_divisor" | "crit_multiplier" | "dice" => 1..=1000,
        _ => 0..=1000,
    }
}

impl Studio {
    /// Replace one engine value. The value keeps the type it had, flags that mirror it
    /// follow, and the text draft the book is saved from is brought along.
    pub fn set_mechanic(&mut self, key: &str, next: Value) {
        if !self.book_editable() {
            self.status = "Catalog ruleset — make a copy to edit.".into();
            return;
        }
        let Some(book) = self
            .books
            .iter_mut()
            .find(|book| Some(&book.id) == self.book.as_ref())
        else {
            return;
        };
        if let Some(old) = book.mechanics.get(key) {
            let same = std::mem::discriminant(old) == std::mem::discriminant(&next);
            if !same {
                return;
            }
        }
        if matches!(key, "reactions" | "improvised" | "sanity" | "conditions") {
            if let Some(flag) = next.as_bool() {
                book.flags.insert(key.to_string(), flag);
            }
        }
        if key == "hand_slots" {
            if let Some(slots) = next.as_i64() {
                book.flags.insert("hands".into(), slots > 0);
            }
        }
        book.mechanics.insert(key.to_string(), next.clone());
        let text = next.as_str().map(str::to_owned).unwrap_or_else(|| {
            serde_json::to_string_pretty(&next).unwrap_or_else(|_| next.to_string())
        });
        self.rules_value_drafts
            .insert((false, key.to_string()), TextEdit::new(&text));
        self.dirty = true;
        self.invalidate_try_evidence();
    }

    /// Change one entry of a table value (`labels`, `env_severity`, …).
    pub fn set_mechanic_entry(&mut self, key: &str, name: &str, next: Option<Value>) {
        let mut map = self
            .mechanic(key)
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        match next {
            Some(value) => {
                map.insert(name.to_string(), value);
            }
            None => {
                map.remove(name);
            }
        }
        self.set_mechanic(key, Value::Object(map));
        self.seed_label_drafts();
    }

    /// A number, switch, list, die, or table on a new ruleset. Family settings stay put.
    pub fn add_engine_value(&mut self, kind: &str) {
        if !self.compiles_from_rules() || !self.book_editable() {
            return;
        }
        let named = self
            .drafts
            .get("@engine.value.name")
            .map(|edit| crate::model::slug(edit.text.trim()))
            .unwrap_or_default();
        let id = if named.is_empty() {
            self.next_value_id()
        } else if self.mechanic(&named).is_some() {
            return;
        } else {
            named
        };
        let amount = self
            .drafts
            .get("@engine.value.amount")
            .and_then(|edit| edit.text.trim().parse::<i64>().ok())
            .unwrap_or(0);
        let value = match kind {
            "switch" => json!(false),
            "list" => json!([]),
            "dice" => json!("1d20"),
            "table" => json!({"row": 1}),
            _ => json!(amount),
        };
        self.set_mechanic(&id, value);
        if kind != "switch" && kind != "list" && kind != "dice" && kind != "table" {
            crate::procedure_ui::bind_number_value(self, &id, amount);
        }
    }

    fn next_value_id(&self) -> String {
        let taken = self
            .open_book_doc()
            .map(|book| book.mechanics.keys().cloned().collect::<Vec<_>>())
            .unwrap_or_default();
        let mut n = 1;
        loop {
            let id = if n == 1 {
                "value".to_string()
            } else {
                format!("value-{n}")
            };
            if !taken.iter().any(|key| key == &id) {
                return id;
            }
            n += 1;
        }
    }

    pub fn mechanic(&self, key: &str) -> Option<Value> {
        self.open_book_doc()
            .and_then(|book| book.mechanics.get(key).cloned())
    }

    /// `labels.<name>` drafts, so each reworded control has a box to type in.
    pub fn seed_label_drafts(&mut self) {
        self.rules_value_drafts
            .retain(|(wait, key), _| *wait || !key.starts_with("labels."));
        let Some(map) = self.mechanic("labels").and_then(|v| v.as_object().cloned()) else {
            return;
        };
        for (name, value) in map {
            let text = value.as_str().unwrap_or_default().to_string();
            self.rules_value_drafts
                .insert((false, format!("labels.{name}")), TextEdit::new(&text));
        }
    }

    /// Append to a list value (`attributes`, `abilities`, …).
    pub fn mechanic_list_add(&mut self, key: &str, item: &str) {
        let mut items = self.mechanic_list(key);
        let item = item.trim();
        if item.is_empty() || items.iter().any(|have| have.eq_ignore_ascii_case(item)) {
            return;
        }
        items.push(item.to_string());
        self.set_mechanic(key, json!(items));
    }

    pub fn mechanic_list_remove(&mut self, key: &str, index: usize) {
        let mut items = self.mechanic_list(key);
        if index < items.len() && items.len() > 1 {
            items.remove(index);
            self.set_mechanic(key, json!(items));
        } else if index < items.len() {
            self.status = "Keep at least one.".into();
        }
    }

    pub fn mechanic_list(&self, key: &str) -> Vec<String> {
        self.mechanic(key)
            .and_then(|v| v.as_array().cloned())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The climate ids a table of numbers can be keyed by.
    fn climate_choices(&self) -> Vec<(String, String)> {
        self.world_view()
            .get("climates")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .map(|(id, row)| {
                        let name = row.get("label").and_then(Value::as_str).unwrap_or(id);
                        (id.clone(), name.to_string())
                    })
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// One engine value, drawn for what it is.
pub fn field(s: &Studio, k: &Kit, book: &Book, spec: &RulingField) -> El {
    let Some(value) = book.mechanics.get(&spec.key) else {
        return col();
    };
    draw(s, k, &spec.key, &spec.label, &spec.kind, value)
}

/// A value the section lists no kind for: choose the control from the value itself.
pub fn loose_field(s: &Studio, k: &Kit, key: &str, value: &Value) -> El {
    let kind = match value {
        Value::Bool(_) => "bool",
        Value::Number(_) => "int",
        Value::String(_) => "text",
        Value::Array(rows) if rows.iter().all(Value::is_string) => "lines",
        Value::Object(map) if !map.is_empty() && map.values().all(Value::is_number) => "map",
        _ => "",
    };
    draw(s, k, key, &cap(&key.replace('_', " ")), kind, value)
}

fn draw(s: &Studio, k: &Kit, key: &str, label: &str, kind: &str, value: &Value) -> El {
    match (kind, value) {
        ("int", Value::Number(n)) => {
            let key_owned = key.to_string();
            pickers::number_opt(
                k,
                s,
                &format!("ev:{key}"),
                label,
                n.as_i64(),
                if s.compiles_from_rules() {
                    -9999..=9999
                } else {
                    int_range(key)
                },
                false,
                move |s, picked| {
                    if let Some(n) = picked {
                        s.set_mechanic(&key_owned, json!(n));
                        crate::procedure_ui::sync_number_value(s, &key_owned, n);
                    }
                },
            )
        }
        ("bool", Value::Bool(on)) => {
            let key_owned = key.to_string();
            pickers::switch(k, label, &format!("ev-switch-{key}"), *on, move |s| {
                let now = s
                    .mechanic(&key_owned)
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                s.set_mechanic(&key_owned, json!(!now));
            })
        }
        ("lines", Value::Array(rows)) => {
            let items: Vec<String> = rows
                .iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect();
            lines(s, k, key, label, &items)
        }
        ("map", Value::Object(map)) => table(s, k, key, label, map),
        ("bands", Value::Array(rows)) => bands(s, k, key, label, rows),
        ("levels", Value::Array(rows)) => levels(s, k, key, label, rows),
        ("attr", Value::String(text)) => named_choice(s, k, key, label, text, "attributes"),
        ("ability", Value::String(text)) => named_choice(s, k, key, label, text, "abilities"),
        ("verb_phase", Value::Object(map)) => verb_phases(s, k, key, label, map),
        ("die_kinds", _) => col()
            .gap(6.0)
            .child(shell::prose(
                k,
                "Colours, faces and engravings are painted in Table Designer → Dice.",
            ))
            .child(
                Button::new("Open Dice looks")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.open_bound_editor("Dice"))
                    .build(k)
                    .key("engine-open-dice-looks"),
            ),
        ("text", Value::String(text)) if parse_dice(text).is_some() => die(s, k, key, label, text),
        ("text", Value::String(text)) => {
            let key_owned = key.to_string();
            let text_key = format!("ev-text.{}.{key}", s.book.as_deref().unwrap_or(""));
            let edit = s
                .drafts
                .get(&text_key)
                .cloned()
                .unwrap_or_else(|| TextEdit::new(text));
            let commit = key_owned.clone();
            let edit_key = text_key.clone();
            Field::new()
                .label(label)
                .control(
                    TextInput::new(&edit)
                        .label(label)
                        .width(None)
                        .on_edit(move |s: &mut Studio| {
                            let current = s
                                .mechanic(&key_owned)
                                .and_then(|v| v.as_str().map(str::to_owned))
                                .unwrap_or_default();
                            s.drafts
                                .entry(edit_key.clone())
                                .or_insert_with(|| TextEdit::new(&current))
                        })
                        .on_change(move |s: &mut Studio, _| {
                            let text = s
                                .drafts
                                .get(&text_key)
                                .map(|e| e.text.trim().to_string())
                                .unwrap_or_default();
                            if !text.is_empty() {
                                s.set_mechanic(&commit, json!(text));
                            }
                        })
                        .build(k)
                        .key(format!("ev-text-{key}")),
                )
                .build(k)
        }
        _ => fallback(s, k, key, label),
    }
}

/// Anything with no typed control yet keeps the plain text draft, so nothing is hidden.
fn fallback(s: &Studio, k: &Kit, key: &str, label: &str) -> El {
    let Some(draft) = s.rules_value_drafts.get(&(false, key.to_string())) else {
        return col();
    };
    let id = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextInput::new(draft)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| s.edit_rules_value(false, &id))
                .on_change(|s: &mut Studio, _| s.dirty = true)
                .build(k)
                .key(format!("profile-false-{key}")),
        )
        .build(k)
}

/// A list of names as chips, with an add row.
fn lines(s: &Studio, k: &Kit, key: &str, label: &str, items: &[String]) -> El {
    let remove_key = key.to_string();
    let add_key = key.to_string();
    let chips = pickers::removable_chips(k, &format!("ev-list-{key}"), items, move |s, at| {
        s.mechanic_list_remove(&remove_key, at);
    });
    let adder = pickers::add_row(k, s, &format!("_add.ev.{key}"), "Add", move |s, value| {
        s.mechanic_list_add(&add_key, &value);
    });
    Field::new()
        .label(label)
        .control(col().w_full().gap(6.0).child(chips).child(adder))
        .build(k)
}

/// `1d20`, `3d6`: how many dice, and how many faces each.
fn die(s: &Studio, k: &Kit, key: &str, label: &str, text: &str) -> El {
    let (count, sides, bonus) = parse_dice(text).unwrap_or((1, 20, 0));
    let count_key = key.to_string();
    let sides_key = key.to_string();
    let options: Vec<(String, String)> = DIE_SIDES
        .iter()
        .map(|n| (n.to_string(), format!("d{n}")))
        .collect();
    let chosen = sides.to_string();
    let how_many = pickers::number_opt(
        k,
        s,
        &format!("ev-die-count:{key}"),
        "Count",
        Some(count),
        1..=10,
        false,
        move |s, picked| {
            if let Some(n) = picked {
                s.set_mechanic(&count_key, json!(dice_text(n, sides, bonus)));
            }
        },
    );
    let faces = pickers::choice_chips(
        k,
        "Faces",
        &format!("ev-die-sides-{key}"),
        &options,
        std::slice::from_ref(&chosen),
        move |s, picked| {
            if let Ok(n) = picked.parse::<i64>() {
                s.set_mechanic(&sides_key, json!(dice_text(count, n, bonus)));
            }
        },
    );
    Field::new()
        .label(label)
        .control(
            row()
                .w_full()
                .gap(12.0)
                .items_end()
                .flex_wrap()
                .child(how_many)
                .child(col().grow(1.0).min_w(0.0).child(faces)),
        )
        .build(k)
}

/// Every verb the combat lock knows, each a choice of the three phases it can hold.
const VERB_PHASES: &[(&str, &str)] = &[
    ("combat", "Combat"),
    ("noncombat", "Not in combat"),
    ("either", "Either"),
];

fn verb_label(verb: &str) -> String {
    cap(&verb.replace('_', " "))
}

fn verb_phases(_s: &Studio, k: &Kit, key: &str, label: &str, map: &Map<String, Value>) -> El {
    let options: Vec<(String, String)> = VERB_PHASES
        .iter()
        .map(|(id, name)| ((*id).to_string(), (*name).to_string()))
        .collect();
    let mut body = col().w_full().gap(8.0);
    for (verb, value) in map {
        let chosen = value.as_str().unwrap_or("either").to_string();
        let table = key.to_string();
        let name = verb.clone();
        body = body.child(pickers::choice_chips(
            k,
            &verb_label(verb),
            &format!("ev-phase-{verb}"),
            &options,
            std::slice::from_ref(&chosen),
            move |s, picked| {
                if VERB_PHASES.iter().any(|(id, _)| *id == picked) {
                    s.set_mechanic_entry(&table, &name, Some(json!(picked)));
                }
            },
        ));
    }
    Field::new().label(label).control(body).build(k)
}

/// A table from a name to a number (a climate, a control) or to a word.
fn table(s: &Studio, k: &Kit, key: &str, label: &str, map: &Map<String, Value>) -> El {
    let numbers = !map.is_empty() && map.values().all(Value::is_number);
    let words = !map.is_empty() && map.values().all(Value::is_string);
    if !numbers && !words && !map.is_empty() {
        return fallback(s, k, key, label);
    }
    let climates = s.climate_choices();
    let is_words = words || (map.is_empty() && key == "labels");
    let mut body = col().w_full().gap(6.0);
    for (name, value) in map {
        let shown = if is_words {
            label_name(name)
        } else {
            climates
                .iter()
                .find(|(id, _)| id == name)
                .map_or_else(|| cap(name), |(_, label)| label.clone())
        };
        let remove_key = key.to_string();
        let remove_name = name.clone();
        let remove = shell::icon_action_ghost(
            k,
            &crate::icons::TRASH,
            "Remove",
            format!("ev-remove-{key}-{name}"),
            move |s: &mut Studio| s.set_mechanic_entry(&remove_key, &remove_name, None),
        );
        let control = if is_words {
            let draft_key = format!("labels.{name}");
            let edit = s
                .rules_value_drafts
                .get(&(false, draft_key.clone()))
                .cloned()
                .unwrap_or_else(|| TextEdit::new(value.as_str().unwrap_or_default()));
            let edit_name = name.clone();
            let commit_name = name.clone();
            let commit_key = key.to_string();
            col().grow(1.0).min_w(0.0).child(
                Field::new()
                    .label(&shown)
                    .control(
                        TextInput::new(&edit)
                            .label(&shown)
                            .width(None)
                            .on_edit(move |s: &mut Studio| {
                                s.edit_rules_value(false, &format!("labels.{edit_name}"))
                            })
                            .on_change(move |s: &mut Studio, _| {
                                let text = s
                                    .rules_value_drafts
                                    .get(&(false, format!("labels.{commit_name}")))
                                    .map(|e| e.text.trim().to_string())
                                    .unwrap_or_default();
                                if !text.is_empty() {
                                    let mut map = s
                                        .mechanic(&commit_key)
                                        .and_then(|v| v.as_object().cloned())
                                        .unwrap_or_default();
                                    map.insert(commit_name.clone(), json!(text));
                                    s.set_mechanic(&commit_key, Value::Object(map));
                                }
                            })
                            .build(k)
                            .key(format!("ev-word-{name}")),
                    )
                    .build(k),
            )
        } else {
            let set_key = key.to_string();
            let set_name = name.clone();
            col().grow(1.0).min_w(0.0).child(pickers::number_opt(
                k,
                s,
                &format!("ev:{key}.{name}"),
                &shown,
                value.as_i64(),
                -20..=20,
                false,
                move |s, picked| {
                    if let Some(n) = picked {
                        s.set_mechanic_entry(&set_key, &set_name, Some(json!(n)));
                    }
                },
            ))
        };
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(control)
                .child(remove),
        );
    }
    let free: Vec<(String, String)> = if is_words {
        LABEL_NAMES
            .iter()
            .filter(|(id, _)| !map.contains_key(*id))
            .map(|(id, name)| ((*id).to_string(), (*name).to_string()))
            .collect()
    } else {
        climates
            .iter()
            .filter(|(id, _)| !map.contains_key(id))
            .cloned()
            .collect()
    };
    if !free.is_empty() {
        let add_key = key.to_string();
        let seed = if is_words { json!("") } else { json!(0) };
        let mut line = row().w_full().gap(6.0).flex_wrap().items_center();
        for (id, name) in free {
            let add_key = add_key.clone();
            let seed = seed.clone();
            let entry = id.clone();
            line = line.child(
                Button::new(format!("+ {name}"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        let seed = if seed == json!("") {
                            json!(label_name(&entry))
                        } else {
                            seed.clone()
                        };
                        s.set_mechanic_entry(&add_key, &entry, Some(seed));
                    })
                    .build(k)
                    .key(format!("ev-add-{key}-{id}")),
            );
        }
        body = body.child(line);
    }
    Field::new().label(label).control(body).build(k)
}

/// One name from an engine list (an attribute, or an ability).
fn named_choice(s: &Studio, k: &Kit, key: &str, label: &str, text: &str, source: &str) -> El {
    let options: Vec<(String, String)> = s
        .mechanic_list(source)
        .into_iter()
        .map(|name| (name.clone(), name))
        .collect();
    if options.is_empty() {
        return fallback(s, k, key, label);
    }
    let selected = vec![text.to_string()];
    let key_owned = key.to_string();
    pickers::choice_chips(
        k,
        label,
        &format!("ev-one-{key}"),
        &options,
        &selected,
        move |s, picked| s.set_mechanic(&key_owned, json!(picked)),
    )
}

/// Health levels: `[level, penalty, name, _]`. A penalty of -99 means the character cannot act.
fn levels(s: &Studio, k: &Kit, key: &str, label: &str, rows: &[Value]) -> El {
    let mut body = col()
        .w_full()
        .gap(8.0)
        .child(shell::prose(
            k,
            "Each row is one health level. The penalty is dice lost. −99 means the character cannot act.",
        ));
    for (at, row_value) in rows.iter().enumerate() {
        let Some(cells) = row_value.as_array() else {
            continue;
        };
        let level = cells
            .first()
            .and_then(Value::as_i64)
            .unwrap_or((at as i64) + 1);
        let penalty = cells.get(1).and_then(Value::as_i64);
        let name = cells
            .get(2)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let write =
            |cells: &[Value], at: usize, index: usize, value: Value, key: &str, s: &mut Studio| {
                let mut rows = s
                    .mechanic(key)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                let mut next = cells.to_vec();
                while next.len() < 4 {
                    next.push(json!(0));
                }
                next[index] = value;
                if at < rows.len() {
                    rows[at] = Value::Array(next);
                }
                s.set_mechanic(key, Value::Array(rows));
            };
        let cells_pen = cells.clone();
        let key_pen = key.to_string();
        let name_key = format!(
            "ev-level-name.{}.{key}.{at}",
            s.book.as_deref().unwrap_or("")
        );
        let edit = s
            .drafts
            .get(&name_key)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(&name));
        let edit_key = name_key.clone();
        let edit_seed = name.clone();
        let cells_name = cells.clone();
        let key_name = key.to_string();
        let key_remove = key.to_string();
        body = body.child(
            pickers::card(
                k,
                &format!("{level}. {name}"),
                &format!("ev-level-card-{key}-{at}"),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_end()
                    .flex_wrap()
                    .child(
                        Field::new()
                            .label("Name")
                            .control(
                                TextInput::new(&edit)
                                    .label("Name")
                                    .width(None)
                                    .on_edit(move |s: &mut Studio| {
                                        s.drafts
                                            .entry(edit_key.clone())
                                            .or_insert_with(|| TextEdit::new(&edit_seed))
                                    })
                                    .on_change(move |s: &mut Studio, _| {
                                        let text = s
                                            .drafts
                                            .get(&name_key)
                                            .map(|e| e.text.trim().to_string())
                                            .unwrap_or_default();
                                        if !text.is_empty() {
                                            write(&cells_name, at, 2, json!(text), &key_name, s);
                                        }
                                    })
                                    .build(k)
                                    .key(format!("ev-level-name-{key}-{at}")),
                            )
                            .build(k),
                    )
                    .child(pickers::number_opt(
                        k,
                        s,
                        &format!("ev-level:{key}.{at}.pen"),
                        "Penalty",
                        penalty,
                        -99..=0,
                        false,
                        move |s, picked| {
                            if let Some(n) = picked {
                                write(&cells_pen, at, 1, json!(n), &key_pen, s);
                            }
                        },
                    ))
                    .child(shell::icon_action_ghost(
                        k,
                        &crate::icons::TRASH,
                        "Remove level",
                        format!("ev-level-remove-{key}-{at}"),
                        move |s: &mut Studio| {
                            let mut rows = s
                                .mechanic(&key_remove)
                                .and_then(|v| v.as_array().cloned())
                                .unwrap_or_default();
                            if at < rows.len() {
                                rows.remove(at);
                            }
                            s.set_mechanic(&key_remove, Value::Array(rows));
                        },
                    )),
            ),
        );
    }
    let key_add = key.to_string();
    let next_level = rows.len() as i64 + 1;
    body = body.child(
        Button::new("Add level")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| {
                let mut rows = s
                    .mechanic(&key_add)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                rows.push(json!([next_level, 0, "New level", 0]));
                s.set_mechanic(&key_add, Value::Array(rows));
            })
            .build(k)
            .key(format!("ev-level-add-{key}")),
    );
    Field::new().label(label).control(body).build(k)
}

/// Damage bonus bands: `[low, high, bonus, build]` rows.
fn bands(s: &Studio, k: &Kit, key: &str, label: &str, rows: &[Value]) -> El {
    let mut body = col().w_full().gap(8.0);
    for (at, row_value) in rows.iter().enumerate() {
        let Some(cells) = row_value.as_array() else {
            continue;
        };
        let low = cells.first().and_then(Value::as_i64);
        let high = cells.get(1).and_then(Value::as_i64);
        let bonus = cells
            .get(2)
            .and_then(Value::as_str)
            .unwrap_or("0")
            .to_string();
        let build = cells.get(3).and_then(Value::as_i64);
        let write =
            |cells: &[Value], at: usize, index: usize, value: Value, key: &str, s: &mut Studio| {
                let mut rows = s
                    .mechanic(key)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                let mut next = cells.to_vec();
                if index < next.len() {
                    next[index] = value;
                }
                if at < rows.len() {
                    rows[at] = Value::Array(next);
                }
                s.set_mechanic(key, Value::Array(rows));
            };
        let mut line = row().w_full().gap(8.0).items_end().flex_wrap();
        for (index, (name, value)) in [("From", low), ("To", high)].into_iter().enumerate() {
            let cells = cells.clone();
            let key_owned = key.to_string();
            line = line.child(pickers::number_opt(
                k,
                s,
                &format!("ev-band:{key}.{at}.{index}"),
                name,
                value,
                0..=2000,
                false,
                move |s, picked| {
                    if let Some(n) = picked {
                        write(&cells, at, index, json!(n), &key_owned, s);
                    }
                },
            ));
        }
        let key_bonus = key.to_string();
        let cells_bonus = cells.clone();
        let bonus_draft = format!(
            "ev-band-bonus.{}.{key}.{at}",
            s.book.as_deref().unwrap_or("")
        );
        let edit = s
            .drafts
            .get(&bonus_draft)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(&bonus));
        let edit_key = bonus_draft.clone();
        let edit_seed = bonus.clone();
        line = line.child(
            col().w(110.0).child(
                Field::new()
                    .label("Bonus")
                    .control(
                        TextInput::new(&edit)
                            .label("Bonus")
                            .width(None)
                            .on_edit(move |s: &mut Studio| {
                                s.drafts
                                    .entry(edit_key.clone())
                                    .or_insert_with(|| TextEdit::new(&edit_seed))
                            })
                            .on_change(move |s: &mut Studio, _| {
                                let text = s
                                    .drafts
                                    .get(&bonus_draft)
                                    .map(|e| e.text.trim().to_string())
                                    .unwrap_or_default();
                                if !text.is_empty() {
                                    write(&cells_bonus, at, 2, json!(text), &key_bonus, s);
                                }
                            })
                            .build(k)
                            .key(format!("ev-band-bonus-{at}")),
                    )
                    .build(k),
            ),
        );
        let cells_build = cells.clone();
        let key_build = key.to_string();
        line = line.child(pickers::number_opt(
            k,
            s,
            &format!("ev-band:{key}.{at}.3"),
            "Build",
            build,
            -10..=10,
            false,
            move |s, picked| {
                if let Some(n) = picked {
                    write(&cells_build, at, 3, json!(n), &key_build, s);
                }
            },
        ));
        let key_remove = key.to_string();
        line = line.child(shell::icon_action_ghost(
            k,
            &crate::icons::TRASH,
            "Remove band",
            format!("ev-band-remove-{key}-{at}"),
            move |s: &mut Studio| {
                let mut rows = s
                    .mechanic(&key_remove)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                if at < rows.len() {
                    rows.remove(at);
                }
                s.drafts
                    .retain(|name, _| !name.starts_with("ev-band-bonus."));
                s.set_mechanic(&key_remove, Value::Array(rows));
            },
        ));
        let title = match (low, high) {
            (Some(low), Some(high)) => format!("{low} to {high}"),
            _ => format!("Band {}", at + 1),
        };
        body =
            body.child(pickers::card(k, &title, &format!("ev-band-card-{key}-{at}")).child(line));
    }
    let key_add = key.to_string();
    let next_low = rows
        .last()
        .and_then(|row| row.get(1))
        .and_then(Value::as_i64)
        .map_or(0, |high| high + 1);
    body = body.child(
        Button::new("Add band")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| {
                let mut rows = s
                    .mechanic(&key_add)
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default();
                rows.push(json!([next_low, next_low + 19, "0", 0]));
                s.set_mechanic(&key_add, Value::Array(rows));
            })
            .build(k)
            .key(format!("ev-band-add-{key}")),
    );
    Field::new().label(label).control(body).build(k)
}
