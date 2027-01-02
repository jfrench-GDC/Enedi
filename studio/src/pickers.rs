//! Typed controls for the ruleset builder: a dropdown, number field, switch, chips and an
//! add row, each bound to Studio state through a callback. They exist so an author picks a
//! known value instead of typing it, and never has to write JSON.

use rune::{El, TextEdit, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, NumberField, NumberFieldState, Select, SelectAppearance,
    Switch, TextInput,
};

use crate::model::Studio;
use crate::shell;

/// A dropdown over `(value, label)` pairs. `current` is a value; one that is not in the
/// list is shown as it is, flagged, so a saved value is never hidden.
pub fn select(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &Studio,
    menu: &str,
    label: &str,
    options: &[(String, String)],
    current: &str,
    on_choose: impl Fn(&mut Studio, &str) + 'static,
) -> El {
    let mut pairs: Vec<(String, String)> = options.to_vec();
    let current = current.trim();
    if !pairs.iter().any(|(value, _)| value == current) && !current.is_empty() {
        pairs.push((current.to_string(), format!("{current} (not in the list)")));
    }
    let labels: Vec<String> = pairs.iter().map(|(_, label)| label.clone()).collect();
    let shown = pairs
        .iter()
        .find(|(value, _)| value == current)
        .map(|(_, label)| label.clone());
    let on_choose = std::rc::Rc::new(on_choose);
    let open = s.audio_menu == menu;
    let menu_toggle = menu.to_string();
    let menu_close = menu.to_string();
    Field::new()
        .label(label)
        .control(
            Select::new(menu, &labels)
                .appearance(SelectAppearance::Field)
                .fill()
                .label(label)
                .placeholder("Choose…")
                .current(shown.as_deref())
                .open(open)
                .on_toggle(move |s: &mut Studio| {
                    if s.audio_menu == menu_toggle {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = menu_toggle.clone();
                    }
                })
                .on_close(move |s: &mut Studio| {
                    if s.audio_menu == menu_close {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, picked: &str, _| {
                    s.audio_menu.clear();
                    if let Some((value, _)) = pairs.iter().find(|(_, label)| label == picked) {
                        on_choose(s, value);
                    }
                })
                .build(k, layer),
        )
        .build(k)
        .key(menu.to_string())
}

/// Names a built `Select` for a test or a scroll. The key goes on a box around it: the
/// open list hangs from the trigger's own key, and draws nowhere once that is replaced.
pub fn keyed(key: impl Into<String>, select: El) -> El {
    col()
        .key(key.into())
        .w_full()
        .min_w(0.0)
        .shrink()
        .child(select)
}

/// An integer field kept in `Studio::rules_numbers` under `key` and reported on commit.
pub fn number(
    k: &Kit,
    s: &Studio,
    key: &str,
    label: &str,
    value: i64,
    range: std::ops::RangeInclusive<i64>,
    on_commit: impl Fn(&mut Studio, i64) + 'static,
) -> El {
    number_opt(
        k,
        s,
        key,
        label,
        Some(value),
        range,
        false,
        move |s, picked| {
            if let Some(picked) = picked {
                on_commit(s, picked);
            }
        },
    )
}

/// An integer field that may be left empty (`None` is "not set"). The box follows the saved
/// value unless the author is typing in it.
#[allow(clippy::too_many_arguments)]
pub fn number_opt(
    k: &Kit,
    s: &Studio,
    key: &str,
    label: &str,
    value: Option<i64>,
    range: std::ops::RangeInclusive<i64>,
    allow_empty: bool,
    on_commit: impl Fn(&mut Studio, Option<i64>) + 'static,
) -> El {
    let shown = value.map(|v| v as f64);
    let state = match s.rules_numbers.get(key) {
        Some(state) if state.is_focused() || state.value() == shown => state.clone(),
        _ => NumberFieldState::new(shown),
    };
    let state_key = key.to_string();
    let field = Field::new()
        .label(label)
        .control(
            NumberField::new(&state)
                .label(label)
                .integer()
                .allow_empty(allow_empty)
                .stepper(true)
                .range(*range.start() as f64..=*range.end() as f64)
                .width(Some(118.0))
                .on_edit(move |s: &mut Studio| s.rules_number_mut(&state_key, shown))
                .on_change(move |s: &mut Studio, picked: Option<f64>| {
                    on_commit(s, picked.map(|v| v.round() as i64));
                })
                .build(k),
        )
        .build(k)
        .w(128.0)
        .key(key.to_string());
    name_number_focus(field, key)
}

/// Name the kit number editor. The kit still builds that editor as `input`.
/// Only the editor takes focus, so the wrapper keeps the same key for its stepper path.
pub fn name_number_focus(field: El, key: &str) -> El {
    let mut field = field;
    // A Rune update that moves the children costs the name, never the window.
    let Some(offset) = children_offset() else {
        return field;
    };
    rename_kit_input(&mut field, key, offset);
    field
}

fn rename_kit_input(el: &mut El, key: &str, offset: usize) {
    if el.key_ref() == Some("input") {
        el.set_key(key.to_string());
    }
    for child in el_children_mut(el, offset) {
        rename_kit_input(child, key, offset);
    }
}

/// `El::children` is crate-private. The offset is discovered from a marked tree
/// because rustc may reorder `El` fields.
fn el_children_mut(el: &mut El, offset: usize) -> &mut Vec<El> {
    unsafe { &mut *((el as *mut El as *mut u8).add(offset) as *mut Vec<El>) }
}

#[cfg(test)]
fn el_children(el: &El) -> &Vec<El> {
    let offset = children_offset().expect("Rune's element tree keeps its children");
    unsafe { &*((el as *const El as *const u8).add(offset) as *const Vec<El>) }
}

fn children_offset() -> Option<usize> {
    static OFFSET: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(discover_children_offset)
}

fn discover_children_offset() -> Option<usize> {
    const MARK: &str = "enedi-el-child-probe";
    let parent = rune::el().child(rune::el().key(MARK));
    let size = std::mem::size_of::<El>();
    let vec_size = std::mem::size_of::<Vec<El>>();
    let align = std::mem::align_of::<Vec<El>>();
    let base = &parent as *const El as *const u8;
    for offset in (0..=size.saturating_sub(vec_size)).step_by(align) {
        let candidate = unsafe { &*base.add(offset).cast::<Vec<El>>() };
        if candidate.len() != 1 || !(1..=8).contains(&candidate.capacity()) {
            continue;
        }
        let ptr = candidate.as_ptr();
        if ptr.is_null() || !ptr.is_aligned() {
            continue;
        }
        if candidate.first().and_then(|child| child.key_ref()) == Some(MARK) {
            return Some(offset);
        }
    }
    None
}

#[cfg(test)]
fn tree_has_key(el: &El, key: &str) -> bool {
    if el.key_ref() == Some(key) {
        return true;
    }
    el_children(el).iter().any(|child| tree_has_key(child, key))
}

/// An on/off switch.
pub fn switch(
    k: &Kit,
    label: &str,
    key: &str,
    on: bool,
    on_toggle: impl Fn(&mut Studio) + 'static,
) -> El {
    Switch::new(on)
        .label(label)
        .on_toggle(on_toggle)
        .build(k)
        .key(key.to_string())
}

/// One-line text input over a draft, committed on change.
pub fn text_line(
    k: &Kit,
    s: &Studio,
    key: &str,
    label: &str,
    on_commit: impl Fn(&mut Studio, String) + 'static,
) -> El {
    let fallback = TextEdit::new("");
    let edit = s.drafts.get(key).unwrap_or(&fallback);
    let edit_key = key.to_string();
    let commit_key = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&edit_key))
                .on_change(move |s: &mut Studio, _| {
                    let value = s
                        .drafts
                        .get(&commit_key)
                        .map(|edit| edit.text.clone())
                        .unwrap_or_default();
                    on_commit(s, value);
                })
                .build(k)
                .key(key.to_string()),
        )
        .build(k)
}

/// Chips you can turn on and off: a multi-select over known choices.
pub fn choice_chips(
    k: &Kit,
    label: &str,
    key: &str,
    options: &[(String, String)],
    selected: &[String],
    on_toggle: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap().items_center();
    for (value, shown) in options {
        let on = selected.iter().any(|item| item == value);
        let value = value.clone();
        let press = on_toggle.clone();
        let chip_key = format!("{key}-{value}");
        line = line.child(
            Button::new(shown.clone())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| press(s, &value))
                .build(k)
                .key(chip_key)
                .press_on_return(),
        );
    }
    Field::new().label(label).control(line).build(k)
}

/// A list of values with a remove button on each.
pub fn removable_chips(
    k: &Kit,
    key: &str,
    items: &[String],
    on_remove: impl Fn(&mut Studio, usize) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap().items_center();
    if items.is_empty() {
        return line.child(shell::prose(k, "None yet."));
    }
    for (index, item) in items.iter().enumerate() {
        let press = on_remove.clone();
        line = line.child(
            Button::new(format!("{item}  ✕"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| press(s, index))
                .build(k)
                .key(format!("{key}-{index}")),
        );
    }
    line
}

/// A text input and an Add button: type a new value, press Add.
pub fn add_row(
    k: &Kit,
    s: &Studio,
    key: &str,
    label: &str,
    on_add: impl Fn(&mut Studio, String) + 'static,
) -> El {
    let fallback = TextEdit::new("");
    let edit = s.drafts.get(key).unwrap_or(&fallback);
    let edit_key = key.to_string();
    let add_key = key.to_string();
    row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(
            Field::new()
                .label(label)
                .control(
                    TextInput::new(edit)
                        .label(label)
                        .width(None)
                        .on_edit(move |s: &mut Studio| s.draft_mut(&edit_key))
                        .build(k)
                        .key(key.to_string()),
                )
                .build(k)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new("Add")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    let value = s
                        .drafts
                        .get(&add_key)
                        .map(|edit| edit.text.trim().to_string())
                        .unwrap_or_default();
                    if value.is_empty() {
                        return;
                    }
                    s.drafts.insert(add_key.clone(), TextEdit::new(""));
                    on_add(s, value);
                })
                .build(k)
                .key(format!("{key}-add")),
        )
}

/// A titled card that groups one row of an editor.
pub fn card(k: &Kit, title: &str, key: &str) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .radius(4.0)
        .border(1.0, shell::edge(k))
        .child(
            text(title.to_string())
                .font(k.ty.body_medium)
                .color(if k.dark {
                    shell::bone()
                } else {
                    crate::paper::ink()
                }),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_field_editor_uses_the_named_focus_key() {
        let k = crate::shell::theme();
        let state = NumberFieldState::new(Some(4.0));
        let field = NumberField::new(&state)
            .integer()
            .stepper(true)
            .build(&k)
            .key("ev:target");
        assert!(
            tree_has_key(&field, "input"),
            "the kit number editor starts as input"
        );
        let named = name_number_focus(field, "ev:target");
        assert!(
            tree_has_key(&named, "ev:target"),
            "the named number editor keeps the field key"
        );
        assert!(
            !tree_has_key(&named, "input"),
            "the kit editor must not stay keyed input"
        );
    }
}
