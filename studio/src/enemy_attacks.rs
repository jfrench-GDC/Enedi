//! Multi-attack enemies: several named attacks and a die that picks which one a blow uses.
//!
//! The authored shape (kit templates and scenario encounter rows, JSON in Studio, YAML on
//! disk; identical to what `engine/dmcore/attacks.py` reads)::
//!
//! ```yaml
//! attacks:
//!   - {id: strike,     name: Strike,     damage: 1d4}
//!   - {id: heavy-blow, name: Heavy Blow, damage: 1d6+1}
//! attack_choice:
//!   die: d6
//!   table:
//!     - {range: [1, 5], attack: strike}
//!     - {range: [6, 6], attack: heavy-blow}
//! ```
//!
//! This file holds the data edits and the validation (the same checks and messages as the
//! engine) and one editor that sits wherever an enemy is authored. The editor is generic
//! over *where* the enemy lives: the caller hands it an [`Edit`] that applies a change to
//! the enemy's JSON object and persists it.

use std::rc::Rc;

use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};
use serde_json::{Map, Value, json};

use crate::kit_controls as kc;
use crate::model::Studio;
use crate::{pickers, shell};

/// The dice an author may pick for the selection roll (the Studio dice picker's set).
pub const SIDES: [i64; 7] = [4, 6, 8, 10, 12, 20, 100];

pub type Enemy = Map<String, Value>;

/// Apply a change to one enemy's JSON object and persist it. The flag says the change adds
/// or removes rows, so typed text state keyed by row position must be dropped.
pub type Edit = Rc<dyn Fn(&mut Studio, bool, Box<dyn FnOnce(&mut Enemy)>)>;

const ERROR: &str = "#D4786A";

// ---------------------------------------------------------------------------------------
// Reading
// ---------------------------------------------------------------------------------------

fn attack_rows(enemy: &Enemy) -> &[Value] {
    enemy
        .get("attacks")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn table_rows(enemy: &Enemy) -> &[Value] {
    enemy
        .get("attack_choice")
        .and_then(|c| c.get("table"))
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// `"d6"`, `"D6"`, `"1d6"` or `6` -> 6, when it is one of [`SIDES`].
pub fn parse_die(value: &Value) -> Option<i64> {
    let sides = match value {
        Value::Number(n) => n.as_i64()?,
        Value::String(t) => {
            let t = t.trim().to_ascii_lowercase();
            let rest = t.strip_prefix("1d").or_else(|| t.strip_prefix('d'))?;
            rest.parse::<i64>().ok()?
        }
        _ => return None,
    };
    SIDES.contains(&sides).then_some(sides)
}

/// `[1, 5]`, `[6]`, `6` or `"1-5"` -> `(from, to)`.
pub fn parse_range(value: &Value) -> Option<(i64, i64)> {
    match value {
        Value::Number(n) => n.as_i64().map(|n| (n, n)),
        Value::Array(items) if matches!(items.len(), 1 | 2) => {
            let first = items.first()?.as_i64()?;
            let last = items.last()?.as_i64()?;
            Some((first, last))
        }
        Value::String(t) => {
            let t = t.trim();
            match t.split_once(['-', '–']) {
                Some((a, b)) => Some((a.trim().parse().ok()?, b.trim().parse().ok()?)),
                None => t.parse().ok().map(|n| (n, n)),
            }
        }
        _ => None,
    }
}

/// The selection die, when the enemy has a valid one.
pub fn die_sides(enemy: &Enemy) -> Option<i64> {
    enemy
        .get("attack_choice")
        .and_then(|c| c.get("die"))
        .and_then(parse_die)
}

fn spans(faces: &[i64]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < faces.len() {
        let start = faces[i];
        let mut end = start;
        while i + 1 < faces.len() && faces[i + 1] == end + 1 {
            i += 1;
            end = faces[i];
        }
        out.push(if start == end {
            start.to_string()
        } else {
            format!("{start}-{end}")
        });
        i += 1;
    }
    out.join(", ")
}

/// Faces of the selection die that no row covers (empty when the table is complete).
pub fn uncovered(enemy: &Enemy) -> Vec<i64> {
    let Some(sides) = die_sides(enemy) else {
        return Vec::new();
    };
    (1..=sides)
        .filter(|face| {
            !table_rows(enemy)
                .iter()
                .filter_map(|row| row.get("range").and_then(parse_range))
                .any(|(lo, hi)| lo <= *face && *face <= hi)
        })
        .collect()
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id.len() <= 40
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Problems with an enemy's `attacks` / `attack_choice`; empty when valid. Same checks and
/// wording as the engine, so what Studio shows is what a scenario launch would refuse.
pub fn validate(enemy: &Enemy) -> Vec<String> {
    let mut issues = Vec::new();
    let attacks = enemy.get("attacks");
    let choice = enemy.get("attack_choice");
    let none_attacks =
        attacks.is_none_or(|v| v.is_null() || v.as_array().is_some_and(Vec::is_empty));
    let none_choice =
        choice.is_none_or(|v| v.is_null() || v.as_object().is_some_and(Map::is_empty));
    if none_attacks && none_choice {
        return issues;
    }
    let mut ids: Vec<String> = Vec::new();
    if none_attacks {
        issues.push("attack_choice needs attacks to choose from".into());
    } else if let Some(list) = attacks.and_then(Value::as_array) {
        for (i, row) in list.iter().enumerate() {
            let n = i + 1;
            if !row.is_object() {
                issues.push(format!("attack {n} must be a mapping"));
                continue;
            }
            let id = text_of(row, "id");
            if id.is_empty() {
                issues.push(format!("attack {n} has no id"));
            } else if !valid_id(id) {
                issues.push(format!(
                    "attack id '{id}' must be lowercase letters, digits and dashes"
                ));
            } else if ids.iter().any(|seen| seen == id) {
                issues.push(format!("attack id '{id}' is defined twice"));
            } else {
                ids.push(id.to_string());
            }
            let label = if id.is_empty() {
                format!("#{n}")
            } else {
                id.to_string()
            };
            let damage = row.get("damage").map(|d| match d {
                Value::String(t) => t.trim().to_string(),
                other => other.to_string(),
            });
            match damage.as_deref() {
                None | Some("") | Some("null") => {
                    issues.push(format!("attack '{label}' has no damage formula"))
                }
                Some(formula) if kc::parse_dice(formula).is_none() => issues.push(format!(
                    "attack '{label}' damage: Malformed dice formula: '{formula}'"
                )),
                _ => {}
            }
            if row
                .get("sanity")
                .is_some_and(|v| !v.is_null() && v.as_i64().is_none())
            {
                issues.push(format!("attack '{label}' sanity must be a whole number"));
            }
        }
    } else {
        issues.push("attacks must be a list".into());
    }
    if none_choice {
        if attack_rows(enemy).len() > 1 {
            issues.push("several attacks need an attack_choice to say which one is used".into());
        }
        return issues;
    }
    if enemy
        .get("attack_table")
        .is_some_and(|t| t.as_array().is_some_and(|a| !a.is_empty()))
    {
        issues.push("attack_choice and attack_table are two selection rules; keep one".into());
    }
    let Some(choice) = choice.and_then(Value::as_object) else {
        issues.push("attack_choice must be a mapping with a die and a table".into());
        return issues;
    };
    let sides = choice.get("die").and_then(parse_die);
    if sides.is_none() {
        let shown = match choice.get("die") {
            Some(Value::String(t)) => format!("'{t}'"),
            Some(other) => other.to_string(),
            None => "None".into(),
        };
        issues.push(format!(
            "attack_choice die {shown} is not supported (use one of {})",
            SIDES
                .iter()
                .map(|s| format!("d{s}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let table = choice
        .get("table")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if table.is_empty() {
        issues.push("attack_choice table needs at least one row".into());
        return issues;
    }
    let mut seen: Vec<(i64, usize)> = Vec::new();
    for (i, row) in table.iter().enumerate() {
        let n = i + 1;
        if !row.is_object() {
            issues.push(format!("attack_choice row {n} must be a mapping"));
            continue;
        }
        let reference = text_of(row, "attack");
        if reference.is_empty() {
            issues.push(format!("attack_choice row {n} names no attack"));
        } else if !ids.iter().any(|id| id == reference) {
            issues.push(format!(
                "attack_choice row {n} names unknown attack '{reference}'"
            ));
        }
        let Some((lo, hi)) = row.get("range").and_then(parse_range) else {
            issues.push(format!(
                "attack_choice row {n} range {} must be [from, to] whole numbers",
                row.get("range")
                    .map(Value::to_string)
                    .unwrap_or_else(|| "None".into())
            ));
            continue;
        };
        if lo > hi {
            issues.push(format!(
                "attack_choice row {n} range {lo}-{hi} runs backwards"
            ));
            continue;
        }
        if let Some(sides) = sides {
            if lo < 1 || hi > sides {
                issues.push(format!(
                    "attack_choice row {n} range {lo}-{hi} falls outside 1-{sides}"
                ));
            }
        }
        let top = sides.map(|s| hi.min(s)).unwrap_or(hi);
        for face in lo.max(1)..=top {
            match seen.iter().find(|(f, _)| *f == face) {
                Some((_, first)) => issues.push(format!(
                    "attack_choice face {face} is covered by rows {first} and {n}"
                )),
                None => seen.push((face, n)),
            }
        }
    }
    if let Some(sides) = sides {
        let missing: Vec<i64> = (1..=sides)
            .filter(|f| !seen.iter().any(|(s, _)| s == f))
            .collect();
        if !missing.is_empty() {
            issues.push(format!(
                "attack_choice leaves {} {} uncovered on the d{sides}",
                if missing.len() == 1 { "face" } else { "faces" },
                spans(&missing)
            ));
        }
    }
    issues
}

// ---------------------------------------------------------------------------------------
// Editing (pure: each takes the enemy's JSON object)
// ---------------------------------------------------------------------------------------

fn free_id(enemy: &Enemy, base: &str) -> String {
    let base = if base.is_empty() { "attack" } else { base };
    let taken = |id: &str| {
        attack_rows(enemy)
            .iter()
            .any(|row| text_of(row, "id") == id)
    };
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base}-{n}"))
        .find(|id| !taken(id))
        .expect("an unused id")
}

fn attacks_mut(enemy: &mut Enemy) -> &mut Vec<Value> {
    let slot = enemy.entry("attacks").or_insert_with(|| json!([]));
    if !slot.is_array() {
        *slot = json!([]);
    }
    slot.as_array_mut().expect("array")
}

fn table_mut(enemy: &mut Enemy) -> &mut Vec<Value> {
    let choice = enemy
        .entry("attack_choice")
        .or_insert_with(|| json!({"die": "d6", "table": []}));
    if !choice.is_object() {
        *choice = json!({"die": "d6", "table": []});
    }
    let slot = choice
        .as_object_mut()
        .expect("object")
        .entry("table")
        .or_insert_with(|| json!([]));
    if !slot.is_array() {
        *slot = json!([]);
    }
    slot.as_array_mut().expect("array")
}

/// Add an attack. An enemy with no list yet keeps its single `damage` as the first attack
/// ("Strike") and gains a second, plus a d6 rule that covers every face.
pub fn add_attack(enemy: &mut Enemy) {
    if attack_rows(enemy).is_empty() {
        let damage = enemy
            .get("damage")
            .and_then(Value::as_str)
            .filter(|d| !d.trim().is_empty())
            .unwrap_or("1d4")
            .to_string();
        attacks_mut(enemy).push(json!({"id": "strike", "name": "Strike", "damage": damage}));
    }
    let n = attack_rows(enemy).len() + 1;
    let id = free_id(enemy, &format!("attack-{n}"));
    attacks_mut(enemy).push(json!({"id": id, "name": format!("Attack {n}"), "damage": "1d6"}));
    if enemy.get("attack_choice").is_none() {
        let first = text_of(&attack_rows(enemy)[0], "id").to_string();
        enemy.insert(
            "attack_choice".into(),
            json!({"die": "d6", "table": [
                {"range": [1, 5], "attack": first},
                {"range": [6, 6], "attack": id},
            ]}),
        );
    }
}

/// Remove attack `index` and every table row that named it. One attack left needs no rule.
pub fn remove_attack(enemy: &mut Enemy, index: usize) {
    let Some(removed) = attack_rows(enemy)
        .get(index)
        .map(|row| text_of(row, "id").to_string())
    else {
        return;
    };
    attacks_mut(enemy).remove(index);
    if enemy.get("attack_choice").is_some() {
        table_mut(enemy).retain(|row| text_of(row, "attack") != removed);
    }
    match attack_rows(enemy).len() {
        0 => {
            enemy.remove("attacks");
            enemy.remove("attack_choice");
        }
        1 => {
            enemy.remove("attack_choice");
        }
        _ => {}
    }
}

/// Set one field of attack `index`. Renaming re-derives an id that was derived from the
/// name, and the table rows that name it follow.
pub fn set_attack_field(enemy: &mut Enemy, index: usize, field: &str, value: &str) {
    let value = value.trim();
    let (old_id, old_name) = match attack_rows(enemy).get(index) {
        Some(row) => (
            text_of(row, "id").to_string(),
            text_of(row, "name").to_string(),
        ),
        None => return,
    };
    let mut rename: Option<String> = None;
    if field == "name" && !value.is_empty() && old_id == crate::model::slug(&old_name) {
        let base = crate::model::slug(value);
        if !base.is_empty() && base != old_id {
            let others: Enemy = {
                let mut copy = enemy.clone();
                attacks_mut(&mut copy).remove(index);
                copy
            };
            rename = Some(free_id(&others, &base));
        }
    }
    let Some(row) = attacks_mut(enemy)
        .get_mut(index)
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    match field {
        "name" | "damage" | "line" => {
            if value.is_empty() && field == "line" {
                row.remove("line");
            } else {
                row.insert(field.into(), value.into());
            }
        }
        "sanity" => match value.parse::<i64>() {
            Ok(n) => {
                row.insert("sanity".into(), n.into());
            }
            Err(_) if value.is_empty() => {
                row.remove("sanity");
            }
            Err(_) => {}
        },
        _ => return,
    }
    if let Some(new_id) = rename {
        if let Some(row) = attacks_mut(enemy)
            .get_mut(index)
            .and_then(Value::as_object_mut)
        {
            row.insert("id".into(), new_id.clone().into());
        }
        if enemy.get("attack_choice").is_some() {
            for row in table_mut(enemy) {
                if text_of(row, "attack") == old_id {
                    row["attack"] = new_id.clone().into();
                }
            }
        }
    }
}

/// Choose the selection die. Rows are kept; any face a row no longer covers is reported.
pub fn set_die(enemy: &mut Enemy, sides: i64) {
    table_mut(enemy);
    if let Some(choice) = enemy
        .get_mut("attack_choice")
        .and_then(Value::as_object_mut)
    {
        choice.insert("die".into(), format!("d{sides}").into());
    }
}

/// Add a table row over the first run of uncovered faces, naming the last attack.
pub fn add_row(enemy: &mut Enemy) {
    let sides = die_sides(enemy).unwrap_or(6);
    let gap = uncovered(enemy);
    let (lo, hi) = match gap.first() {
        Some(first) => {
            let mut end = *first;
            while gap.contains(&(end + 1)) {
                end += 1;
            }
            (*first, end)
        }
        None => (sides, sides),
    };
    let attack = attack_rows(enemy)
        .last()
        .map(|row| text_of(row, "id").to_string())
        .unwrap_or_default();
    table_mut(enemy).push(json!({"range": [lo, hi], "attack": attack}));
}

pub fn remove_row(enemy: &mut Enemy, index: usize) {
    let rows = table_mut(enemy);
    if index < rows.len() {
        rows.remove(index);
    }
}

pub fn set_row_range(enemy: &mut Enemy, index: usize, lo: i64, hi: i64) {
    if let Some(row) = table_mut(enemy).get_mut(index) {
        row["range"] = json!([lo, hi]);
    }
}

pub fn set_row_attack(enemy: &mut Enemy, index: usize, attack: &str) {
    if let Some(row) = table_mut(enemy).get_mut(index) {
        row["attack"] = attack.into();
    }
}

// ---------------------------------------------------------------------------------------
// Where an enemy lives
// ---------------------------------------------------------------------------------------

fn typed_prefix(scope: &str) -> String {
    format!("_atk.{scope}.")
}

/// A kit enemy template: its fields live in the entry's text drafts.
pub fn kit_edit() -> Edit {
    Rc::new(|s, _structural, change| {
        let mut enemy = kit_enemy(s);
        change(&mut enemy);
        for key in ["attacks", "attack_choice"] {
            let text = match enemy.get(key) {
                Some(value) if !value.is_null() => {
                    serde_json::to_string_pretty(value).unwrap_or_default()
                }
                _ => String::new(),
            };
            s.drafts.insert(key.into(), TextEdit::new(&text));
        }
        s.commit_selection();
    })
}

/// The enemy's attack data as the kit draft holds it.
pub fn kit_enemy(s: &Studio) -> Enemy {
    let mut enemy = Enemy::new();
    for key in ["attacks", "attack_choice", "attack_table", "damage"] {
        let raw = s
            .drafts
            .get(key)
            .map(|e| e.text.trim().to_string())
            .unwrap_or_default();
        if raw.is_empty() {
            continue;
        }
        enemy.insert(
            key.into(),
            serde_json::from_str::<Value>(&raw).unwrap_or(Value::String(raw)),
        );
    }
    enemy
}

// ---------------------------------------------------------------------------------------
// The editor
// ---------------------------------------------------------------------------------------

fn text_row(
    s: &Studio,
    k: &Kit,
    scope: &str,
    index: usize,
    field: &'static str,
    label: &str,
    value: &str,
    edit: &Edit,
) -> El {
    let key = format!("{}{index}.{field}", typed_prefix(scope));
    let initial = value.to_string();
    let fallback = TextEdit::new(&initial);
    let shown = s.drafts.get(&key).unwrap_or(&fallback);
    let (edit_key, change_key, edit) = (key.clone(), key.clone(), edit.clone());
    Field::new()
        .label(label)
        .control(
            TextInput::new(shown)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    s.drafts
                        .entry(edit_key.clone())
                        .or_insert_with(|| TextEdit::new(&initial))
                })
                .on_change(move |s: &mut Studio, _| {
                    let value = s
                        .drafts
                        .get(&change_key)
                        .map(|e| e.text.clone())
                        .unwrap_or_default();
                    edit(
                        s,
                        false,
                        Box::new(move |e| set_attack_field(e, index, field, &value)),
                    );
                })
                .build(k)
                .key(key),
        )
        .build(k)
}

/// The attacks and the selection rule for one enemy. `scope` names the enemy (it keys the
/// controls and their typed text), `enemy` is its current data and `edit` writes changes.
pub fn editor(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    scope: &str,
    enemy: &Enemy,
    edit: Edit,
) -> El {
    // Adding or removing a row shifts the positions typed text is keyed by: drop it first.
    let edit: Edit = {
        let inner = edit;
        let prefix = typed_prefix(scope);
        Rc::new(move |s, structural, change| {
            if structural {
                s.drafts.retain(|key, _| !key.starts_with(&prefix));
            }
            inner(s, structural, change)
        })
    };
    let attacks = attack_rows(enemy);
    let mut panel = col()
        .key(format!("attacks-{scope}"))
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Attacks"))
        .child(shell::prose(
            k,
            "Give the enemy several attacks and a die that picks which one each blow uses. \
             With none listed it uses its plain damage.",
        ));
    for (index, attack) in attacks.iter().enumerate() {
        let name = text_of(attack, "name");
        let title = format!(
            "Attack {} · {}",
            index + 1,
            if name.is_empty() {
                text_of(attack, "id")
            } else {
                name
            }
        );
        let damage_edit = edit.clone();
        let sanity_edit = edit.clone();
        let remove_edit = edit.clone();
        let sanity = attack.get("sanity").and_then(Value::as_i64);
        panel = panel.child(
            col()
                .key(format!("attack-card-{scope}-{index}"))
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &title))
                .child(text_row(
                    s,
                    k,
                    scope,
                    index,
                    "name",
                    "Name",
                    text_of(attack, "name"),
                    &edit,
                ))
                .child(kc::dice_value(
                    k,
                    layer,
                    s,
                    "Damage",
                    &format!("atk.{scope}.{index}.damage"),
                    text_of(attack, "damage"),
                    kc::set_fn(move |s, value| {
                        let value = value.to_string();
                        damage_edit(
                            s,
                            false,
                            Box::new(move |e| set_attack_field(e, index, "damage", &value)),
                        );
                    }),
                ))
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("atk.{scope}.{index}.sanity"),
                    "Sanity",
                    sanity,
                    -9..=9,
                    true,
                    move |s, picked| {
                        let value = picked.map(|n| n.to_string()).unwrap_or_default();
                        sanity_edit(
                            s,
                            false,
                            Box::new(move |e| set_attack_field(e, index, "sanity", &value)),
                        );
                    },
                ))
                .child(text_row(
                    s,
                    k,
                    scope,
                    index,
                    "line",
                    "Line",
                    text_of(attack, "line"),
                    &edit,
                ))
                .child(
                    Button::new("Remove attack")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| {
                            remove_edit(s, true, Box::new(move |e| remove_attack(e, index)))
                        })
                        .build(k)
                        .key(format!("attack-remove-{scope}-{index}")),
                ),
        );
    }
    let add_edit = edit.clone();
    panel = panel.child(
        Button::new("Add attack")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| add_edit(s, true, Box::new(add_attack)))
            .build(k)
            .w_full()
            .key(format!("attack-add-{scope}")),
    );
    if attacks.len() >= 2 || enemy.contains_key("attack_choice") {
        panel = panel.child(choice_editor(s, k, layer, scope, enemy, &edit));
    }
    let problems = validate(enemy);
    if !problems.is_empty() {
        let mut list = col()
            .key(format!("attack-problems-{scope}"))
            .w_full()
            .gap(2.0);
        for problem in problems {
            list = list.child(text(problem).font(k.ty.small).color(shell::color(ERROR)));
        }
        panel = panel.child(list);
    }
    panel
}

fn choice_editor(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    scope: &str,
    enemy: &Enemy,
    edit: &Edit,
) -> El {
    let sides = die_sides(enemy);
    let die_options: Vec<(String, String)> = SIDES
        .iter()
        .map(|n| (n.to_string(), format!("d{n}")))
        .collect();
    let current = sides.map(|n| n.to_string()).unwrap_or_else(|| {
        enemy
            .get("attack_choice")
            .and_then(|c| c.get("die"))
            .map(|d| {
                d.as_str()
                    .map(str::to_string)
                    .unwrap_or_else(|| d.to_string())
            })
            .unwrap_or_default()
    });
    let die_edit = edit.clone();
    let attack_options: Vec<(String, String)> = attack_rows(enemy)
        .iter()
        .map(|row| {
            let id = text_of(row, "id").to_string();
            let name = text_of(row, "name");
            (
                id.clone(),
                if name.is_empty() {
                    id
                } else {
                    name.to_string()
                },
            )
        })
        .collect();
    let mut panel = col()
        .key(format!("attack-choice-{scope}"))
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Which attack"))
        .child(shell::prose(
            k,
            "Roll this die each time the enemy attacks. Every face must land on exactly one row.",
        ))
        .child(
            pickers::select(
                k,
                layer,
                s,
                &format!("atk-die-{scope}"),
                "Die",
                &die_options,
                &current,
                move |s, value| {
                    let sides = value.parse::<i64>().unwrap_or(6);
                    die_edit(s, false, Box::new(move |e| set_die(e, sides)));
                },
            )
            .w(128.0),
        );
    let top = sides.unwrap_or(6);
    for (index, row_value) in table_rows(enemy).iter().enumerate() {
        let span = row_value.get("range").and_then(parse_range);
        let (lo, hi) = (span.map(|r| r.0), span.map(|r| r.1));
        let chosen = text_of(row_value, "attack").to_string();
        let (from_edit, to_edit, pick_edit, remove_edit) =
            (edit.clone(), edit.clone(), edit.clone(), edit.clone());
        panel = panel.child(
            row()
                .key(format!("attack-row-{scope}-{index}"))
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .items_end()
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("atk.{scope}.row{index}.from"),
                    "From face",
                    lo,
                    1..=top,
                    false,
                    move |s, picked| {
                        let from = picked.unwrap_or(1);
                        let to = hi.unwrap_or(from).max(from);
                        from_edit(
                            s,
                            false,
                            Box::new(move |e| set_row_range(e, index, from, to)),
                        );
                    },
                ))
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("atk.{scope}.row{index}.to"),
                    "To face",
                    hi,
                    1..=top,
                    false,
                    move |s, picked| {
                        let to = picked.unwrap_or(top);
                        let from = lo.unwrap_or(to).min(to);
                        to_edit(
                            s,
                            false,
                            Box::new(move |e| set_row_range(e, index, from, to)),
                        );
                    },
                ))
                .child(
                    pickers::select(
                        k,
                        layer,
                        s,
                        &format!("atk-pick-{scope}-{index}"),
                        "Uses",
                        &attack_options,
                        &chosen,
                        move |s, value| {
                            let value = value.to_string();
                            pick_edit(
                                s,
                                false,
                                Box::new(move |e| set_row_attack(e, index, &value)),
                            );
                        },
                    )
                    .w(180.0),
                )
                .child(shell::icon_action_ghost(
                    k,
                    &crate::icons::TRASH,
                    "Remove range",
                    format!("attack-row-remove-{scope}-{index}"),
                    move |s: &mut Studio| {
                        remove_edit(s, true, Box::new(move |e| remove_row(e, index)))
                    },
                )),
        );
    }
    let add_edit = edit.clone();
    panel.child(
        Button::new("Add range")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| add_edit(s, true, Box::new(add_row)))
            .build(k)
            .w_full()
            .key(format!("attack-row-add-{scope}")),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Selection;
    use rune::{Cx, Env, Runtime};

    fn enemy(value: Value) -> Enemy {
        value.as_object().cloned().expect("object")
    }

    fn townsman() -> Enemy {
        enemy(json!({
            "name": "Red Townsman", "hp": 3, "ac": 8, "to_hit": 0, "damage": "1d4",
            "attacks": [
                {"id": "strike", "name": "Strike", "damage": "1d4"},
                {"id": "heavy-blow", "name": "Heavy Blow", "damage": "1d6+1"},
            ],
            "attack_choice": {"die": "d6", "table": [
                {"range": [1, 5], "attack": "strike"},
                {"range": [6, 6], "attack": "heavy-blow"},
            ]},
        }))
    }

    fn errors(change: impl FnOnce(&mut Enemy)) -> String {
        let mut e = townsman();
        change(&mut e);
        validate(&e).join("\n")
    }

    #[test]
    fn the_authored_shape_is_valid_and_a_plain_enemy_has_nothing_to_check() {
        assert!(validate(&townsman()).is_empty());
        assert!(validate(&enemy(json!({"name": "Rat", "damage": "1d3"}))).is_empty());
    }

    #[test]
    fn die_and_range_parse_every_authored_spelling() {
        assert_eq!(parse_die(&json!("d6")), Some(6));
        assert_eq!(parse_die(&json!("D20")), Some(20));
        assert_eq!(parse_die(&json!(100)), Some(100));
        assert_eq!(parse_die(&json!("d7")), None);
        assert_eq!(parse_die(&json!("d3")), None);
        assert_eq!(parse_range(&json!([1, 5])), Some((1, 5)));
        assert_eq!(parse_range(&json!([6])), Some((6, 6)));
        assert_eq!(parse_range(&json!(6)), Some((6, 6)));
        assert_eq!(parse_range(&json!("1-5")), Some((1, 5)));
        assert_eq!(parse_range(&json!("soon")), None);
    }

    #[test]
    fn every_failure_reads_the_same_as_the_engine() {
        assert!(
            errors(|e| {
                e.insert(
                    "attack_choice".into(),
                    json!({"die": "d7", "table": [{"range": [1, 6], "attack": "strike"}]}),
                );
            })
            .contains("attack_choice die 'd7' is not supported")
        );
        assert!(
            errors(|e| {
                table_mut(e).pop();
            })
            .contains("leaves face 6 uncovered on the d6")
        );
        assert!(errors(|e| set_row_range(e, 0, 2, 3)).contains("faces 1, 4-5 uncovered"));
        assert!(
            errors(|e| set_row_range(e, 1, 5, 6)).contains("face 5 is covered by rows 1 and 2")
        );
        assert!(errors(|e| set_row_attack(e, 1, "slam")).contains("unknown attack 'slam'"));
        assert!(errors(|e| set_row_range(e, 1, 6, 7)).contains("falls outside 1-6"));
        assert!(errors(|e| set_row_range(e, 0, 5, 1)).contains("runs backwards"));
        assert!(
            errors(|e| {
                attacks_mut(e)[1]["id"] = "strike".into();
            })
            .contains("defined twice")
        );
        assert!(
            errors(|e| {
                attacks_mut(e)[0].as_object_mut().unwrap().remove("damage");
            })
            .contains("has no damage formula")
        );
        assert!(
            errors(|e| {
                attacks_mut(e)[0]["damage"] = "lots".into();
            })
            .contains("damage")
        );
        assert!(
            errors(|e| {
                e.remove("attacks");
            })
            .contains("needs attacks to choose from")
        );
        assert!(
            errors(|e| {
                e.remove("attack_choice");
            })
            .contains("need an attack_choice")
        );
        assert!(
            errors(|e| {
                e.insert(
                    "attack_table".into(),
                    json!([{"band": "2-40", "damage": "1d4"}]),
                );
            })
            .contains("two selection rules")
        );
    }

    #[test]
    fn every_die_the_picker_offers_can_be_covered() {
        for sides in SIDES {
            let mut e = townsman();
            set_die(&mut e, sides);
            set_row_range(&mut e, 0, 1, sides - 1);
            set_row_range(&mut e, 1, sides, sides);
            assert!(validate(&e).is_empty(), "d{sides}: {:?}", validate(&e));
        }
    }

    #[test]
    fn changing_the_die_reports_the_faces_it_uncovered_and_add_range_fills_the_gap() {
        let mut e = townsman();
        set_die(&mut e, 8);
        assert_eq!(uncovered(&e), vec![7, 8]);
        assert!(
            validate(&e)
                .join("\n")
                .contains("faces 7-8 uncovered on the d8")
        );
        add_row(&mut e);
        assert_eq!(table_rows(&e).len(), 3);
        assert_eq!(table_rows(&e)[2]["range"], json!([7, 8]));
        assert!(validate(&e).is_empty());
    }

    #[test]
    fn a_plain_enemy_gains_a_second_attack_and_a_complete_d6_rule() {
        let mut e = enemy(json!({"name": "Rat", "damage": "1d3"}));
        add_attack(&mut e);
        assert_eq!(attack_rows(&e).len(), 2);
        assert_eq!(attack_rows(&e)[0]["damage"], "1d3"); // its old single attack, unchanged
        assert_eq!(attack_rows(&e)[0]["id"], "strike");
        assert!(validate(&e).is_empty(), "{:?}", validate(&e));
        add_attack(&mut e); // a third, not yet in the table
        assert_eq!(attack_rows(&e).len(), 3);
        assert!(validate(&e).is_empty());
        assert_eq!(attack_rows(&e)[2]["id"], "attack-3");
    }

    #[test]
    fn removing_an_attack_drops_its_rows_and_the_rule_with_the_last_pair() {
        let mut e = townsman();
        remove_attack(&mut e, 1);
        assert_eq!(attack_rows(&e).len(), 1);
        assert!(!e.contains_key("attack_choice"));
        assert!(validate(&e).is_empty());
        remove_attack(&mut e, 0);
        assert!(!e.contains_key("attacks"));
        let mut three = townsman();
        add_attack(&mut three);
        remove_attack(&mut three, 1);
        assert_eq!(table_rows(&three).len(), 1);
        assert!(validate(&three).join("\n").contains("uncovered"));
    }

    #[test]
    fn renaming_follows_the_id_and_the_table() {
        let mut e = townsman();
        set_attack_field(&mut e, 1, "name", "Crushing Blow");
        assert_eq!(attack_rows(&e)[1]["id"], "crushing-blow");
        assert_eq!(table_rows(&e)[1]["attack"], "crushing-blow");
        assert!(validate(&e).is_empty());
        // An id the author picked by hand is left alone.
        let mut e = townsman();
        attacks_mut(&mut e)[0]["id"] = "opener".into();
        table_mut(&mut e)[0]["attack"] = "opener".into();
        set_attack_field(&mut e, 0, "name", "Jab");
        assert_eq!(attack_rows(&e)[0]["id"], "opener");
        // Sanity is a whole number or absent.
        set_attack_field(&mut e, 0, "sanity", "-1");
        assert_eq!(attack_rows(&e)[0]["sanity"], -1);
        set_attack_field(&mut e, 0, "sanity", "");
        assert!(attack_rows(&e)[0].get("sanity").is_none());
    }

    #[test]
    fn the_shipped_townsman_matches_what_the_editor_builds_and_round_trips_yaml() {
        let yaml =
            include_str!("../../engine/tests/python_games/scenarios/nightmare_dicebound.yaml");
        let doc: serde_yaml::Value = serde_yaml::from_str(yaml).expect("scenario parses");
        let as_json: Value = serde_json::to_value(&doc).expect("to json");
        let shipped = as_json["encounters"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|enc| enc["enemies"].as_array().cloned().unwrap_or_default())
            .find(|e| e["name"] == "Red Townsman")
            .expect("the Townsman is authored");
        let shipped = enemy(shipped);
        assert!(validate(&shipped).is_empty(), "{:?}", validate(&shipped));
        assert_eq!(die_sides(&shipped), Some(6));
        // Build the same thing from a plain 1d4 enemy with the editor's operations.
        let mut built = enemy(json!({"name": "Red Townsman", "damage": "1d4"}));
        add_attack(&mut built);
        set_attack_field(&mut built, 1, "name", "Heavy Blow");
        set_attack_field(&mut built, 1, "damage", "1d6+1");
        assert_eq!(built["attacks"], shipped["attacks"]);
        assert_eq!(built["attack_choice"], shipped["attack_choice"]);
        // What Studio writes is what the engine reads: write YAML, read it back, unchanged.
        let written = serde_yaml::to_string(&Value::Object(built.clone())).expect("yaml");
        let back: Value = serde_yaml::from_str(&written).expect("reads back");
        assert_eq!(back, Value::Object(built));
    }

    // -- the Kit inspector, driven headless ------------------------------------------------

    fn kit_view(s: &Studio, _: &mut Cx<Studio>) -> rune::El {
        let k = Kit::neutral(true);
        let mut layer = vec![];
        let body = editor(s, &k, &mut layer, "kit", &kit_enemy(s), kit_edit());
        rune::el()
            .w_full()
            .h_full()
            .child(shell::scrolling(body))
            .children(layer)
    }

    fn kit_runtime(id: &str) -> Runtime<Studio> {
        let mut s = Studio::sample();
        s.duplicate_ruleset("dicebound");
        s.show_kit();
        s.selection = Selection::KitEntry {
            kind: "enemies".into(),
            id: id.into(),
        };
        s.load_fields();
        let mut rt = Runtime::new(
            s,
            kit_view,
            (420.0, 2600.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<Studio>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn kit_row(rt: &Runtime<Studio>, id: &str) -> Value {
        rt.state
            .open_book_doc()
            .unwrap()
            .kit
            .table("enemies")
            .get(id)
            .cloned()
            .unwrap()
    }

    #[test]
    fn the_catalog_townsman_opens_with_its_two_attacks_and_a_valid_rule() {
        let rt = kit_runtime("red-townsman");
        assert!(rt.find("attack-card-kit-0").is_some());
        assert!(rt.find("attack-card-kit-1").is_some());
        assert!(rt.find("attack-card-kit-2").is_none());
        assert!(rt.find("attack-row-kit-0").is_some());
        assert!(rt.find("attack-row-kit-1").is_some());
        assert!(rt.find("atk-die-kit").is_some(), "the die is a select");
        assert!(
            rt.find("attack-problems-kit").is_none(),
            "no errors on a complete table"
        );
        let row = kit_row(&rt, "red-townsman");
        assert_eq!(row["attack_choice"]["die"], "d6");
        assert_eq!(row["attacks"][1]["damage"], "1d6+1");
    }

    #[test]
    fn a_kit_enemy_gets_attacks_a_die_and_a_range_table_without_typing_json() {
        let mut rt = kit_runtime("writhing-mass");
        assert!(rt.find("attack-card-kit-0").is_none());
        assert!(
            rt.find("attack-choice-kit").is_none(),
            "one plain attack has no rule to edit"
        );
        press(&mut rt, "attack-add-kit");
        let row = kit_row(&rt, "writhing-mass");
        assert_eq!(row["attacks"].as_array().map(Vec::len), Some(2));
        assert_eq!(row["attacks"][0]["damage"], "1d4"); // the old single attack, unchanged
        assert_eq!(row["attack_choice"]["die"], "d6");
        assert!(rt.find("attack-choice-kit").is_some());
        assert!(rt.find("attack-problems-kit").is_none());
        // Drop a range: the uncovered face is an inline error and nothing is hidden.
        press(&mut rt, "attack-row-remove-kit-1");
        assert!(rt.find("attack-problems-kit").is_some());
        assert_eq!(
            kit_row(&rt, "writhing-mass")["attack_choice"]["table"]
                .as_array()
                .map(Vec::len),
            Some(1)
        );
        // Add range fills the gap and the error clears.
        press(&mut rt, "attack-row-add-kit");
        assert!(rt.find("attack-problems-kit").is_none());
        assert_eq!(
            kit_row(&rt, "writhing-mass")["attack_choice"]["table"][1]["range"],
            json!([6, 6])
        );
        // A third attack can be added and removed; its rows follow it.
        press(&mut rt, "attack-add-kit");
        assert!(rt.find("attack-card-kit-2").is_some());
        press(&mut rt, "attack-remove-kit-2");
        assert!(rt.find("attack-card-kit-2").is_none());
        // Back to one attack: the rule goes with it.
        press(&mut rt, "attack-remove-kit-1");
        let row = kit_row(&rt, "writhing-mass");
        assert!(row.get("attack_choice").is_none());
        assert_eq!(row["attacks"].as_array().map(Vec::len), Some(1));
        assert!(rt.find("attack-choice-kit").is_none());
    }

    #[test]
    fn picking_the_die_and_an_attack_per_row_edits_the_kit_entry() {
        let mut rt = kit_runtime("red-townsman");
        press(&mut rt, "atk-die-kit-trigger");
        press(&mut rt, "option2"); // d4 d6 d8: the third option is d8
        assert_eq!(kit_row(&rt, "red-townsman")["attack_choice"]["die"], "d8");
        assert!(
            rt.find("attack-problems-kit").is_some(),
            "faces 7-8 are now uncovered"
        );
        press(&mut rt, "attack-row-add-kit");
        assert!(rt.find("attack-problems-kit").is_none());
        press(&mut rt, "atk-pick-kit-1-trigger");
        press(&mut rt, "option0");
        assert_eq!(
            kit_row(&rt, "red-townsman")["attack_choice"]["table"][1]["attack"],
            "strike"
        );
        // The saved row stays the shape the engine reads (and survives a YAML round trip).
        let row = kit_row(&rt, "red-townsman");
        let enemy = row.as_object().cloned().unwrap();
        let yaml = serde_yaml::to_string(&Value::Object(enemy.clone())).unwrap();
        let back: Value = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(back, Value::Object(enemy));
    }

    #[test]
    fn damage_name_and_sanity_are_typed_controls() {
        let mut rt = kit_runtime("red-townsman");
        rt.state
            .drafts
            .insert("_atk.kit.1.name".into(), TextEdit::new("Crushing Blow"));
        let mut change = kit_edit();
        change(
            &mut rt.state,
            false,
            Box::new(|e| set_attack_field(e, 1, "name", "Crushing Blow")),
        );
        change = kit_edit();
        change(
            &mut rt.state,
            false,
            Box::new(|e| set_attack_field(e, 1, "sanity", "-1")),
        );
        let row = kit_row(&rt, "red-townsman");
        assert_eq!(row["attacks"][1]["id"], "crushing-blow");
        assert_eq!(row["attacks"][1]["sanity"], -1);
        assert_eq!(row["attack_choice"]["table"][1]["attack"], "crushing-blow");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("attack-problems-kit").is_none());
        // The damage control is the shared dice picker, keyed per attack.
        assert!(rt.find("kit-sides-atk.kit.1.damage").is_some());
    }
}
