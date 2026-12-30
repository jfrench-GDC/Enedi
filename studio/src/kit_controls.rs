//! Typed controls for the Kit inspector. A Kit entry is edited through text drafts that the
//! model parses back into data; these controls sit on top of those drafts so an author picks
//! a number, a dropdown value or a list item instead of typing the text format. Each control
//! rewrites its draft and then calls `set`, which commits the same way typing would.

use std::rc::Rc;

use rune::{El, TextEdit, col, row, text};
use rune_kit::{Field, Kit};

use crate::model::Studio;
use crate::pickers;
use crate::shell;

pub type Set = Rc<dyn Fn(&mut Studio, &str)>;

pub fn set_fn(f: impl Fn(&mut Studio, &str) + 'static) -> Set {
    Rc::new(f)
}

/// Top-level entry field: write the draft and commit the entry.
pub fn top(key: &str) -> Set {
    let key = key.to_string();
    Rc::new(move |s, value| s.set_draft(&key, value))
}

fn draft(s: &Studio, key: &str) -> Option<String> {
    s.drafts.get(key).map(|edit| edit.text.clone())
}

fn missing(k: &Kit, label: &str) -> El {
    text(format!("{label} is missing")).font(k.ty.small)
}

fn write(s: &mut Studio, key: &str, value: &str, set: &Set) {
    s.drafts.insert(key.to_string(), TextEdit::new(value));
    set(s, value);
}

pub fn num(
    k: &Kit,
    s: &Studio,
    label: &str,
    key: &str,
    range: std::ops::RangeInclusive<i64>,
    set: Set,
) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let value = raw.trim().parse::<i64>().ok();
    let draft_key = key.to_string();
    pickers::number_opt(
        k,
        s,
        &format!("kit:{key}"),
        label,
        value,
        range,
        true,
        move |s, picked| {
            let text = picked.map(|n| n.to_string()).unwrap_or_default();
            write(s, &draft_key, &text, &set);
        },
    )
}

pub fn choice(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    label: &str,
    key: &str,
    options: &[(String, String)],
    set: Set,
) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let draft_key = key.to_string();
    pickers::select(
        k,
        layer,
        s,
        &format!("kit-pick-{key}"),
        label,
        options,
        raw.trim(),
        move |s, value| write(s, &draft_key, value, &set),
    )
}

pub fn flag(k: &Kit, s: &Studio, label: &str, key: &str, set: Set) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let on = matches!(raw.trim(), "true" | "1" | "yes" | "on");
    let draft_key = key.to_string();
    pickers::switch(k, label, &format!("kit-flag-{key}"), on, move |s| {
        write(s, &draft_key, if on { "false" } else { "true" }, &set)
    })
}

/// `NdS±B`, if `text` is one.
pub fn parse_dice(text: &str) -> Option<(i64, i64, i64)> {
    let text = text.trim().to_lowercase().replace(' ', "");
    let (count, rest) = text.split_once('d')?;
    let count: i64 = if count.is_empty() {
        1
    } else {
        count.parse().ok()?
    };
    let (sides, bonus) = match rest.find(['+', '-']) {
        Some(at) => (&rest[..at], rest[at..].parse::<i64>().ok()?),
        None => (rest, 0),
    };
    Some((count, sides.parse().ok()?, bonus))
}

pub fn dice_text(count: i64, sides: i64, bonus: i64) -> String {
    match bonus {
        0 => format!("{count}d{sides}"),
        b if b > 0 => format!("{count}d{sides}+{b}"),
        b => format!("{count}d{sides}{b}"),
    }
}

/// A damage expression: how many dice, what sort, and a flat bonus. An expression that is not
/// a plain dice roll (a fixed number, say) is shown as it is, with a way to replace it.
pub fn dice(k: &Kit, layer: &mut Vec<El>, s: &Studio, label: &str, key: &str, set: Set) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let draft_key = key.to_string();
    let persist: Set = Rc::new(move |s, value| write(s, &draft_key, value, &set));
    dice_value(k, layer, s, label, key, &raw, persist)
}

/// The same dice control over a value held anywhere (not only in a kit draft): `current` is
/// the expression shown and `set` persists a new one. `key` namespaces the control's own state.
pub fn dice_value(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    label: &str,
    key: &str,
    current: &str,
    set: Set,
) -> El {
    let trimmed = current.trim().to_string();
    let parsed = parse_dice(&trimmed);
    if !trimmed.is_empty() && parsed.is_none() {
        return col()
            .w_full()
            .gap(4.0)
            .child(shell::prose(k, &format!("{label}: {trimmed}")))
            .child(
                rune_kit::Button::new("Use dice instead")
                    .variant(rune_kit::ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| set(s, "1d6"))
                    .build(k)
                    .key(format!("kit-dice-reset-{key}")),
            );
    }
    let (count, sides, bonus) = parsed
        .map(|(c, d, b)| (Some(c), d, b))
        .unwrap_or((None, 6, 0));
    let sides_options: Vec<(String, String)> = [2, 3, 4, 6, 8, 10, 12, 20, 100]
        .iter()
        .map(|n| (n.to_string(), format!("d{n}")))
        .collect();
    let (set_count, set_sides, set_bonus) = (set.clone(), set.clone(), set);
    let body = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(pickers::number_opt(
            k,
            s,
            &format!("kit:{key}.n"),
            "Dice",
            count,
            1..=20,
            true,
            move |s, picked| {
                let text = picked
                    .map(|n| dice_text(n, sides, bonus))
                    .unwrap_or_default();
                set_count(s, &text);
            },
        ))
        .child(
            pickers::select(
                k,
                layer,
                s,
                &format!("kit-sides-{key}"),
                "Sides",
                &sides_options,
                &sides.to_string(),
                move |s, value| {
                    let n = value.parse().unwrap_or(6);
                    set_sides(s, &dice_text(count.unwrap_or(1), n, bonus));
                },
            )
            .w(128.0),
        )
        .child(pickers::number_opt(
            k,
            s,
            &format!("kit:{key}.b"),
            "Bonus",
            Some(bonus),
            -20..=20,
            false,
            move |s, picked| {
                let b = picked.unwrap_or(0);
                set_bonus(s, &dice_text(count.unwrap_or(1), sides, b));
            },
        ));
    Field::new().label(label).control(body).build(k)
}

/// `name: n` pairs from a draft (JSON object or lines).
pub fn parse_pairs(text: &str) -> Vec<(String, i64)> {
    crate::model::parse_tag_map(text.trim())
        .into_iter()
        .filter_map(|(key, value)| value.as_i64().map(|n| (key, n)))
        .collect()
}

fn join_pairs(pairs: &[(String, i64)]) -> String {
    pairs
        .iter()
        .map(|(key, n)| format!("{key}: {n}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// A map of name to number. `fixed` gives every name in `options` a box (a cost per
/// attribute); otherwise the author adds names from `options` and removes them again.
#[allow(clippy::too_many_arguments)]
pub fn pairs(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    label: &str,
    key: &str,
    options: &[(String, String)],
    fixed: bool,
    range: std::ops::RangeInclusive<i64>,
    set: Set,
) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let current = parse_pairs(&raw);
    let mut body = col().w_full().gap(6.0);
    if fixed {
        let mut line = row().w_full().gap(8.0).flex_wrap();
        for (name, shown) in options {
            let have = current.iter().find(|(n, _)| n == name).map(|(_, v)| *v);
            let (draft_key, name_key, set) = (key.to_string(), name.clone(), set.clone());
            let cur = current.clone();
            line = line.child(pickers::number_opt(
                k,
                s,
                &format!("kit:{key}.{name}"),
                shown,
                have,
                range.clone(),
                true,
                move |s, picked| {
                    let mut next: Vec<(String, i64)> = cur
                        .iter()
                        .filter(|(n, _)| *n != name_key)
                        .cloned()
                        .collect();
                    if let Some(n) = picked.filter(|n| *n != 0) {
                        next.push((name_key.clone(), n));
                    }
                    write(s, &draft_key, &join_pairs(&next), &set);
                },
            ));
        }
        return Field::new().label(label).control(body.child(line)).build(k);
    }
    if current.is_empty() {
        body = body.child(shell::prose(k, "None."));
    }
    for (at, (name, value)) in current.iter().enumerate() {
        let shown = options
            .iter()
            .find(|(id, _)| id == name)
            .map(|(_, l)| l.clone())
            .unwrap_or_else(|| name.clone());
        let (draft_key, name_set, name_del) = (key.to_string(), name.clone(), name.clone());
        let (cur_set, cur_del) = (current.clone(), current.clone());
        let (set_num, set_del) = (set.clone(), set.clone());
        let draft_del = key.to_string();
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("kit:{key}.{name}"),
                    &shown,
                    Some(*value),
                    range.clone(),
                    false,
                    move |s, picked| {
                        let n = picked.unwrap_or(1);
                        let next: Vec<(String, i64)> = cur_set
                            .iter()
                            .map(|(id, v)| (id.clone(), if *id == name_set { n } else { *v }))
                            .collect();
                        write(s, &draft_key, &join_pairs(&next), &set_num);
                    },
                ))
                .child(shell::icon_action_ghost(
                    k,
                    &crate::icons::TRASH,
                    "Remove",
                    format!("kit-pair-remove-{key}-{at}"),
                    move |s: &mut Studio| {
                        let next: Vec<(String, i64)> = cur_del
                            .iter()
                            .filter(|(id, _)| *id != name_del)
                            .cloned()
                            .collect();
                        write(s, &draft_del, &join_pairs(&next), &set_del);
                    },
                )),
        );
    }
    let free: Vec<(String, String)> = options
        .iter()
        .filter(|(id, _)| !current.iter().any(|(n, _)| n == id))
        .cloned()
        .collect();
    if !free.is_empty() {
        let draft_key = key.to_string();
        let cur = current.clone();
        body = body.child(pickers::select(
            k,
            layer,
            s,
            &format!("kit-pairadd-{key}"),
            "Add",
            &free,
            "",
            move |s, value| {
                let mut next = cur.clone();
                next.push((value.to_string(), 1));
                write(s, &draft_key, &join_pairs(&next), &set);
            },
        ));
    }
    Field::new().label(label).control(body).build(k)
}

/// A list kept in one draft: `sep` separates the values (`","` or `"\n"`). Values are removed
/// with their chip and added by picking from `options`, or by typing when there is no list
/// to pick from.
#[allow(clippy::too_many_arguments)]
pub fn list(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    label: &str,
    key: &str,
    options: Option<&[(String, String)]>,
    sep: &'static str,
    set: Set,
) -> El {
    let Some(raw) = draft(s, key) else {
        return missing(k, label);
    };
    let items: Vec<String> = raw
        .split(|c| c == '\n' || sep.contains(c))
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect();
    let shown: Vec<String> = items
        .iter()
        .map(|id| {
            options
                .and_then(|rows| rows.iter().find(|(value, _)| value == id))
                .map(|(_, label)| label.clone())
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    let join = move |items: &[String]| items.join(if sep == "," { ", " } else { "\n" });
    let (draft_key, remove_set, remove_items) = (key.to_string(), set.clone(), items.clone());
    let chips = pickers::removable_chips(k, &format!("kit-list-{key}"), &shown, move |s, at| {
        let mut next = remove_items.clone();
        if at < next.len() {
            next.remove(at);
        }
        write(s, &draft_key, &join(&next), &remove_set);
    });
    let draft_key = key.to_string();
    let add_items = items.clone();
    let adder = match options {
        Some(rows) => {
            let free: Vec<(String, String)> = rows
                .iter()
                .filter(|(id, _)| !items.contains(id))
                .cloned()
                .collect();
            if free.is_empty() {
                None
            } else {
                Some(pickers::select(
                    k,
                    layer,
                    s,
                    &format!("kit-listadd-{key}"),
                    "Add",
                    &free,
                    "",
                    move |s, value| {
                        let mut next = add_items.clone();
                        next.push(value.to_string());
                        write(s, &draft_key, &join(&next), &set);
                    },
                ))
            }
        }
        None => Some(pickers::add_row(
            k,
            s,
            &format!("_add.{key}"),
            "Add",
            move |s, value| {
                let mut next = add_items.clone();
                next.push(value);
                write(s, &draft_key, &join(&next), &set);
            },
        )),
    };
    let mut body = col().w_full().gap(6.0).child(chips);
    if let Some(adder) = adder {
        body = body.child(adder);
    }
    Field::new().label(label).control(body).build(k)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Selection;
    use serde_json::json;

    fn open(kind: &str, id: &str) -> Studio {
        let mut s = Studio::sample();
        s.books_before_steps();
        s.duplicate_ruleset("dicebound");
        s.show_kit();
        s.selection = Selection::KitEntry {
            kind: kind.into(),
            id: id.into(),
        };
        s.load_fields();
        s
    }

    fn row(s: &Studio, kind: &str, id: &str) -> serde_json::Value {
        s.open_book_doc()
            .unwrap()
            .kit
            .table(kind)
            .get(id)
            .cloned()
            .unwrap()
    }

    #[test]
    fn dice_expressions_parse_and_compose() {
        assert_eq!(parse_dice("1d6+1"), Some((1, 6, 1)));
        assert_eq!(parse_dice("2d8-2"), Some((2, 8, -2)));
        assert_eq!(parse_dice("d20"), Some((1, 20, 0)));
        assert_eq!(parse_dice("3"), None);
        assert_eq!(dice_text(2, 6, 0), "2d6");
        assert_eq!(dice_text(1, 4, 3), "1d4+3");
        assert_eq!(dice_text(1, 4, -1), "1d4-1");
    }

    #[test]
    fn an_item_pickup_effect_is_edited_field_by_field() {
        let mut s = open("items", "crowbar");
        s.set_kit_effect_field("heal", "2");
        s.set_kit_effect_field("status", "Exposed");
        s.set_kit_effect_field("grant", "knife, coins");
        let effect = row(&s, "items", "crowbar")["effect"].clone();
        assert_eq!(effect["heal"], 2);
        assert_eq!(effect["status"], "Exposed");
        assert_eq!(effect["grant"], json!(["knife", "coins"]));
        s.set_kit_effect_field("heal", "");
        s.set_kit_effect_field("status", "");
        s.set_kit_effect_field("grant", "");
        assert!(row(&s, "items", "crowbar").get("effect").is_none());
    }

    #[test]
    fn token_plays_are_rows_not_json() {
        let mut s = open("items", "knife");
        s.open_kit_kind("tokens");
        s.add_kit_entry();
        s.add_kit_play();
        s.add_kit_play();
        s.set_kit_play_field(1, "cost", "Brawn: 1");
        let Selection::KitEntry { kind, id } = s.selection.clone() else {
            panic!("no entry")
        };
        let plays = row(&s, &kind, &id)["plays"].clone();
        assert_eq!(plays.as_array().map(Vec::len), Some(2));
        assert_eq!(plays[1]["cost"], "Brawn: 1");
        s.remove_kit_play(0);
        assert_eq!(
            row(&s, &kind, &id)["plays"].as_array().map(Vec::len),
            Some(1)
        );
    }

    #[test]
    fn ability_extras_are_typed() {
        let mut s = open("items", "knife");
        s.set_kit_ability_field(0, "condition", "Wounded");
        s.set_kit_ability_field(0, "status_rounds", "2");
        let ability = row(&s, "items", "knife")["abilities"][0].clone();
        assert_eq!(ability["effect"]["condition"], "Wounded");
        assert_eq!(ability["effect"]["status_rounds"], 2);
    }
}
