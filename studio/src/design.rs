//! In-play scenario editor. The same sheet as `design_mode.js`: eight tabs, the
//! same fields, saved by POST `/api/scenario` with `{ document }`. The studio
//! does not write the scenario YAML itself.

use rune::{El, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, Slider, TextArea, TextInput};
use serde_json::{Value, json};

use crate::icons;
use crate::model::Studio;
use crate::shell;

const TABS: &[(&str, &str)] = &[
    ("place", "Place"),
    ("beds", "Beds"),
    ("features", "Features"),
    ("items", "Items"),
    ("people", "People"),
    ("aims", "Aims"),
    ("journal", "Journal"),
    ("scenario", "Scenario"),
];

const SURFACES: &[&str] = &["", "wood", "stone", "gravel", "leaves", "mud"];
const CLOCK_DO: &[&str] = &[
    "note",
    "cast_off",
    "close_in",
    "draw",
    "wake",
    "climate",
    "status",
    "break_item",
    "unlock_ability",
    "emit_event",
    "effect",
];
const UNLOCK_ON: &[&str] = &[
    "start", "read", "talk", "learn", "examine", "take", "arrive",
];
const LINE_KEYS: &[&str] = &[
    "ask",
    "stay",
    "plea_success",
    "plea_fail",
    "knife_resolve",
    "knife_force",
    "knife_force_fail",
    "knife_fail",
    "knife_hold",
];

pub fn save_body(doc: &Value, revision: &str) -> Value {
    json!({ "document": doc, "revision": revision })
}

/// The scenario editor, beside the story it edits. The story and the message box stay
/// in view and in use while it is open: it used to take their place, so pressing Edit
/// in the middle of a game made the game vanish.
pub fn sheet(s: &Studio, k: &Kit, story: El) -> El {
    if !s.editor_open {
        return story;
    }
    row()
        .w_full()
        .h_full()
        .min_h(0.0)
        // Both give way as the window narrows, the editor first.
        .child(story.grow(1.0).min_w(240.0))
        .child(panel(s, k).w(520.0).shrink().min_w(280.0).h_full())
}

fn panel(s: &Studio, k: &Kit) -> El {
    let doc = s.editor_doc.clone().unwrap_or(Value::Null);
    let loc_id = location_id(s);
    let title = sheet_title(&s.editor_tab, &doc, &loc_id);
    let mut body = col()
        .w_full()
        .h_full()
        .fill(shell::ink_deep())
        .border_sides([0.0, 0.0, 0.0, 1.0], crate::parts::line(k))
        .key("design-sheet")
        .child(header(k, &title, s.editor_open))
        .child(tabs(k, &s.editor_tab))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .px(16.0)
                .py(12.0)
                .child(tab_body(s, k, &doc, &loc_id)),
        );
    if s.editor_confirm {
        body = body.child(confirm_line(k));
    }
    let status_color = if s.editor_status.starts_with("Saved") {
        shell::color("#7DDBA0")
    } else if s.editor_status == "Unsaved changes"
        || s.editor_status == "Saving…"
        || s.editor_status.is_empty()
    {
        shell::muted()
    } else {
        shell::color("#F0A090")
    };
    body.child(
        text(s.editor_status.clone())
            .font(k.ty.small)
            .color(status_color)
            .wrap()
            .w_full()
            .min_w(0.0)
            .px(16.0)
            .py(8.0)
            .key("design-status"),
    )
}

fn header(k: &Kit, title: &str, open: bool) -> El {
    let _ = open;
    row()
        .w_full()
        .items_center()
        .gap(8.0)
        .px(16.0)
        .py(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k))
        .child(
            text(title.to_owned())
                .font(TextStyle {
                    family: rune::Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(shell::cream())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new("Save")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.save_editor())
                .build(k)
                .key("design-save"),
        )
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.request_close_editor())
                .build(k)
                .key("design-close"),
        )
}

fn tabs(k: &Kit, current: &str) -> El {
    // Each page shows its name under its mark, as the table's own panel does.
    let mut line = row()
        .w_full()
        .items_stretch()
        .px(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k))
        .role("tablist")
        .focus_group()
        .key("design-tabs");
    for (id, label) in TABS {
        let on = *id == current;
        let page = (*id).to_string();
        let ink = if on { shell::bone() } else { shell::muted() };
        line = line.child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .min_h(56.0)
                .pt(8.0)
                .gap(4.0)
                .items_center()
                .justify_between()
                .child(icon(tab_icon(id), 20.0).color(ink).a11y_hidden())
                .child(
                    text(*label)
                        .font(crate::parts::Type::Fine.style(k))
                        .color(ink)
                        .min_w(0.0)
                        .truncate_fade(),
                )
                .child(el().h(3.0).w_full().fill(if on {
                    shell::brass()
                } else {
                    shell::bone().alpha(0.0)
                }))
                .on_press(move |s: &mut Studio| {
                    s.editor_tab = page.clone();
                    s.editor_menu.clear();
                    s.seed_editor_fields();
                })
                .key(format!("design-tab-{id}"))
                .role("tab")
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .label(*label),
        );
    }
    line
}

fn tab_icon(id: &str) -> &'static rune::Icon {
    match id {
        "place" => &icons::JOURNAL_LOCATIONS,
        "beds" => &icons::LANTERN,
        "features" => &icons::MAP,
        "items" => &icons::CHEST,
        "people" => &icons::RAIL_YOU,
        "aims" => &icons::JOURNAL_EVIDENCE,
        "journal" => &icons::RAIL_JOURNAL,
        _ => &icons::JOURNAL_SCENARIO,
    }
}

fn tab_body(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    if s.editor_doc.is_none() {
        return shell::prose(k, "Loading the scenario…");
    }
    match s.editor_tab.as_str() {
        "beds" => beds_tab(s, k, doc, loc_id),
        "features" => features_tab(s, k, doc, loc_id),
        "items" => items_tab(s, k, doc, loc_id),
        "people" => people_tab(s, k, doc, loc_id),
        "aims" => aims_tab(s, k, doc),
        "journal" => journal_tab(s, k, doc),
        "scenario" => scenario_tab(s, k, doc),
        _ => place_tab(s, k, doc, loc_id),
    }
}

fn place_tab(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    let Some(loc) = location(doc, loc_id) else {
        return shell::prose(k, "No location loaded.");
    };
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(text_line(k, s, "Name", "place.name"))
        .child(locked(k, "Id", loc_id))
        .child(area_line(k, s, "Description", "place.description"))
        .child(text_line(k, s, "Environment", "place.environment"))
        .child(choice(
            k,
            s,
            "Surface",
            "place.surface",
            &surface_options(&str_of(loc, "surface")),
            &surface_label(&str_of(loc, "surface")),
        ))
        .child(text_line(k, s, "Draws", "place.draws"))
        .child(text_line(k, s, "Exits (comma ids)", "place.exits"))
        .child(section(k, "Clock"))
        .child(add_button(k, "Add clock beat", "design-add-clock", |s| {
            s.editor_add_clock()
        }));
    let beats = loc
        .get("clock")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if beats.is_empty() {
        column = column.child(shell::prose(k, "No clock beats yet."));
    }
    for (index, beat) in beats.iter().enumerate() {
        let verb = str_of(beat, "do");
        let verb = if verb.is_empty() { "note".into() } else { verb };
        column = column
            .child(card_title(k, &format!("Beat {}", index + 1)))
            .child(text_line(
                k,
                s,
                "After round",
                &format!("clock.{index}.after_round"),
            ))
            .child(choice(
                k,
                s,
                "Do",
                &format!("clock.{index}.do"),
                &verb_options(&verb),
                &verb,
            ))
            .child(text_line(
                k,
                s,
                "Encounter (optional)",
                &format!("clock.{index}.encounter"),
            ))
            .child(area_line(k, s, "Text", &format!("clock.{index}.text")))
            .child(remove_button(
                k,
                "Remove",
                &format!("design-remove-clock-{index}"),
                index,
                |s, i| {
                    s.editor_remove_clock(i);
                },
            ));
    }
    column
}

fn beds_tab(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    let Some(loc) = location(doc, loc_id) else {
        return shell::prose(k, "No location loaded.");
    };
    let ambience = str_of(loc, "ambience");
    let music = str_of(loc, "music");
    let amb_gain = loc
        .get("ambience_gain")
        .and_then(Value::as_f64)
        .unwrap_or(0.82) as f32;
    let mus_gain = loc
        .get("music_gain")
        .and_then(Value::as_f64)
        .unwrap_or(0.55) as f32;
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(audio_choice(k, s, "Ambience", "place.ambience", &ambience))
        .child(gain(k, "Ambience gain", "place.ambience_gain", amb_gain))
        .child(audio_choice(k, s, "Music", "place.music", &music))
        .child(gain(k, "Music gain", "place.music_gain", mus_gain))
        .child(add_button(k, "Add layer", "design-add-layer", |s| {
            s.editor_add_layer()
        }));
    let layers = loc
        .get("ambience_layers")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (index, row) in layers.iter().enumerate() {
        let (file, level) = layer_of(row);
        column = column
            .child(card_title(k, &format!("Layer {}", index + 1)))
            .child(audio_choice(
                k,
                s,
                "File",
                &format!("layer.{index}.file"),
                &file,
            ))
            .child(gain(k, "Gain", &format!("layer.{index}.gain"), level))
            .child(remove_button(
                k,
                "Remove",
                &format!("design-remove-layer-{index}"),
                index,
                |s, i| {
                    s.editor_remove_layer(i);
                },
            ));
    }
    column
}

fn features_tab(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    let Some(loc) = location(doc, loc_id) else {
        return shell::prose(k, "No location loaded.");
    };
    let feats = loc
        .get("features")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if feats.is_empty() {
        return shell::prose(k, "No features here.");
    }
    let mut column = col().w_full().gap(8.0);
    for (index, feat) in feats.iter().enumerate() {
        let hidden = feat.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        column = column
            .child(card_title(
                k,
                &fallback(&str_of(feat, "name"), &str_of(feat, "id"), "Feature"),
            ))
            .child(text_line(k, s, "Name", &format!("feat.{index}.name")))
            .child(area_line(k, s, "Look text", &format!("feat.{index}.text")))
            .child(text_line(k, s, "Words", &format!("feat.{index}.words")))
            .child(toggle(k, "Hidden", &format!("feat.{index}.hidden"), hidden))
            .child(text_line(
                k,
                s,
                "Check ability",
                &format!("feat.{index}.check.ability"),
            ))
            .child(text_line(
                k,
                s,
                "Check DC",
                &format!("feat.{index}.check.dc"),
            ))
            .child(text_line(
                k,
                s,
                "Partial width",
                &format!("feat.{index}.check.partial"),
            ))
            .child(area_line(
                k,
                s,
                "Prose fail",
                &format!("feat.{index}.prose.fail"),
            ))
            .child(area_line(
                k,
                s,
                "Prose partial",
                &format!("feat.{index}.prose.partial"),
            ))
            .child(area_line(
                k,
                s,
                "Prose open",
                &format!("feat.{index}.prose.open"),
            ))
            .child(sounds(
                k,
                s,
                &format!("feat.{index}"),
                feat,
                &["fail", "partial", "open"],
            ));
    }
    column
}

fn items_tab(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    let indexes = items_here(doc, s, loc_id);
    if indexes.is_empty() {
        return shell::prose(k, "No items authored at this place.");
    }
    let items = doc
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut column = col().w_full().gap(8.0);
    for index in indexes {
        let Some(item) = items.get(index) else {
            continue;
        };
        let tucked = item.get("tucked").and_then(Value::as_bool).unwrap_or(false);
        column = column
            .child(card_title(
                k,
                &fallback(&str_of(item, "name"), &str_of(item, "id"), "Item"),
            ))
            .child(text_line(k, s, "Name", &format!("item.{index}.name")))
            .child(area_line(k, s, "Found", &format!("item.{index}.found")))
            .child(area_line(
                k,
                s,
                "Text / page",
                &format!("item.{index}.text"),
            ))
            .child(text_line(k, s, "Journal", &format!("item.{index}.journal")))
            .child(text_line(k, s, "Feature", &format!("item.{index}.feature")))
            .child(toggle(k, "Tucked", &format!("item.{index}.tucked"), tucked))
            .child(sounds(
                k,
                s,
                &format!("item.{index}"),
                item,
                &["read", "take"],
            ));
    }
    column
}

fn people_tab(s: &Studio, k: &Kit, doc: &Value, loc_id: &str) -> El {
    let indexes = people_here(doc, s, loc_id);
    if indexes.is_empty() {
        return shell::prose(k, "No people authored here.");
    }
    let npcs = doc
        .get("npcs")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut column = col().w_full().gap(8.0);
    for index in indexes {
        let Some(npc) = npcs.get(index) else { continue };
        let keys = npc_line_keys(npc);
        column = column
            .child(card_title(
                k,
                &fallback(&str_of(npc, "name"), &str_of(npc, "id"), "Person"),
            ))
            .child(area_line(
                k,
                s,
                "Personality",
                &format!("npc.{index}.personality"),
            ))
            .child(area_line(
                k,
                s,
                "Motivations",
                &format!("npc.{index}.motivations"),
            ))
            .child(area_line(
                k,
                s,
                "Knowledge (one per line)",
                &format!("npc.{index}.knowledge"),
            ));
        for key in &keys {
            column = column.child(area_line(k, s, key, &format!("npc.{index}.line.{key}")));
        }
        let sound_keys: Vec<&str> = keys
            .iter()
            .filter(|key| !key.to_ascii_lowercase().ends_with("dc"))
            .map(String::as_str)
            .collect();
        column = column.child(sounds(k, s, &format!("npc.{index}"), npc, &sound_keys));
    }
    column
}

fn aims_tab(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows = doc
        .get("objectives")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut column =
        col()
            .w_full()
            .gap(8.0)
            .child(add_button(k, "Add aim", "design-add-aim", |s| {
                s.editor_add_aim()
            }));
    if rows.is_empty() {
        column = column.child(shell::prose(
            k,
            "No aims yet. Add one for the Journal Aims list.",
        ));
    }
    for (index, aim) in rows.iter().enumerate() {
        let when = str_of(aim, "when");
        let when = if when.is_empty() {
            "start".into()
        } else {
            when
        };
        column = column
            .child(card_title(k, &format!("Aim {}", index + 1)))
            .child(text_line(k, s, "Name", &format!("aim.{index}.name")))
            .child(area_line(
                k,
                s,
                "Description",
                &format!("aim.{index}.description"),
            ))
            .child(choice(
                k,
                s,
                "Shown",
                &format!("aim.{index}.when"),
                &when_options(&when),
                &when_label(&when),
            ))
            .child(text_line(
                k,
                s,
                "Requires fact",
                &format!("aim.{index}.requires_fact"),
            ))
            .child(remove_button(
                k,
                "Remove",
                &format!("design-remove-aim-{index}"),
                index,
                |s, i| s.editor_remove_aim(i),
            ));
    }
    column
}

fn journal_tab(s: &Studio, k: &Kit, doc: &Value) -> El {
    let file = str_of(doc, "journal_file");
    let note = if file.trim().is_empty() {
        "Entries save inline on the scenario YAML.".to_string()
    } else {
        format!("Entries save to {file}.")
    };
    let rows = doc
        .get("journal")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::prose(k, &note))
        .child(add_button(
            k,
            "Add journal entry",
            "design-add-journal",
            |s| s.editor_add_journal(),
        ));
    if rows.is_empty() {
        column = column.child(shell::prose(k, "No journal entries yet."));
    }
    for (index, entry) in rows.iter().enumerate() {
        let unlock = entry.get("unlock").cloned().unwrap_or(Value::Null);
        let on = str_of(&unlock, "on");
        let on = if on.is_empty() { "start".into() } else { on };
        let heading = {
            let title = str_of(entry, "title");
            if !title.is_empty() {
                title
            } else {
                let id = str_of(entry, "id");
                if id.is_empty() {
                    format!("Entry {}", index + 1)
                } else {
                    id
                }
            }
        };
        column = column
            .child(card_title(k, &heading))
            .child(text_line(k, s, "Id", &format!("journal.{index}.id")))
            .child(text_line(
                k,
                s,
                "Expands",
                &format!("journal.{index}.expands"),
            ))
            .child(text_line(k, s, "Title", &format!("journal.{index}.title")))
            .child(area_line(k, s, "Text", &format!("journal.{index}.text")))
            .child(choice(
                k,
                s,
                "Unlock on",
                &format!("journal.{index}.unlock.on"),
                &unlock_options(&on),
                &on,
            ))
            .child(text_line(
                k,
                s,
                "Unlock item",
                &format!("journal.{index}.unlock.item"),
            ))
            .child(text_line(
                k,
                s,
                "Unlock fact",
                &format!("journal.{index}.unlock.fact"),
            ))
            .child(text_line(
                k,
                s,
                "Unlock feature",
                &format!("journal.{index}.unlock.feature"),
            ))
            .child(text_line(
                k,
                s,
                "Unlock npc",
                &format!("journal.{index}.unlock.npc"),
            ))
            .child(remove_button(
                k,
                "Remove",
                &format!("design-remove-journal-{index}"),
                index,
                |s, i| {
                    s.editor_remove_journal(i);
                },
            ));
    }
    column
}

fn scenario_tab(s: &Studio, k: &Kit, _doc: &Value) -> El {
    let _ = s;
    col()
        .w_full()
        .gap(8.0)
        .child(text_line(k, s, "Title", "scenario.title"))
        .child(area_line(k, s, "Description", "scenario.description"))
        .child(area_line(k, s, "Opening setup", "scenario.setup"))
        .child(
            Button::new("Open full Scenario Builder")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.open_scenario_builder())
                .build(k)
                .key("design-builder"),
        )
}

fn sounds(k: &Kit, s: &Studio, owner: &str, row: &Value, keys: &[&str]) -> El {
    let mut column = col().w_full().gap(8.0);
    for cue in keys {
        let (file, level) = sound_of(row, cue);
        column = column
            .child(audio_choice(
                k,
                s,
                &format!("{cue} sound"),
                &format!("sound.{owner}.{cue}"),
                &file,
            ))
            .child(gain(k, "Gain", &format!("soundgain.{owner}.{cue}"), level))
            .child(preview_button(k, owner, cue));
    }
    column
}

fn text_line(k: &Kit, s: &Studio, label: &str, key: &str) -> El {
    let Some(edit) = s.editor_text.get(key) else {
        return shell::prose(k, label);
    };
    let write = key.to_string();
    let change = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| s.editor_text.get_mut(&write).expect("editor field"))
                .on_change(move |s: &mut Studio, _| s.editor_write(&change))
                .build(k),
        )
        .build(k)
        .key(format!("design-field-{key}"))
}

fn area_line(k: &Kit, s: &Studio, label: &str, key: &str) -> El {
    let Some(edit) = s.editor_text.get(key) else {
        return shell::prose(k, label);
    };
    let write = key.to_string();
    let change = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(4)
                .on_edit(move |s: &mut Studio| s.editor_text.get_mut(&write).expect("editor field"))
                .on_change(move |s: &mut Studio, _| s.editor_write(&change))
                .build(k),
        )
        .build(k)
        .key(format!("design-field-{key}"))
}

fn choice(
    k: &Kit,
    s: &Studio,
    label: &str,
    key: &str,
    options: &[(String, String)],
    current: &str,
) -> El {
    let shown = options
        .iter()
        .find(|(_, value)| value == current)
        .map(|(label, _)| label.clone())
        .unwrap_or_else(|| {
            if current.is_empty() {
                "None".into()
            } else {
                current.to_string()
            }
        });
    let menu = key.to_string();
    let open = s.editor_menu == key;
    let mut block = col()
        .w_full()
        .gap(4.0)
        .child(shell::kicker(k, label))
        .child(
            Button::new(shown)
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    if s.editor_menu == menu {
                        s.editor_menu.clear();
                    } else {
                        s.editor_menu = menu.clone();
                    }
                })
                .build(k)
                .key(format!("design-field-{key}")),
        );
    if open {
        for (label, value) in options {
            let write = key.to_string();
            let stored = value.clone();
            let option = if value.is_empty() {
                "none".into()
            } else {
                value.clone()
            };
            block = block.child(
                Button::new(label.clone())
                    .variant(if value == current {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |s: &mut Studio| {
                        s.editor_menu.clear();
                        s.editor_choose(&write, &stored);
                    })
                    .build(k)
                    .key(format!("design-option-{key}-{option}")),
            );
        }
    }
    block
}

fn audio_choice(k: &Kit, s: &Studio, label: &str, key: &str, current: &str) -> El {
    let options = audio_options(&s.editor_files, current);
    choice(k, s, label, key, &options, current)
}

fn gain(k: &Kit, label: &str, key: &str, value: f32) -> El {
    let write = key.to_string();
    col()
        .w_full()
        .gap(4.0)
        .child(shell::kicker(k, label))
        .child(
            row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    Slider::new(key, value)
                        .label(label)
                        .hide_label()
                        .range(0.0..=crate::audio::GAIN_MAX)
                        .step(0.01)
                        .width(220.0)
                        .on_change(move |s: &mut Studio, next, _| s.editor_gain(&write, next))
                        .build(k),
                )
                .child(el().grow(1.0))
                .child(
                    text(format!("{value:.2}"))
                        .font(k.ty.small)
                        .color(shell::cream())
                        .w(44.0),
                ),
        )
}

fn toggle(k: &Kit, label: &str, key: &str, on: bool) -> El {
    let write = key.to_string();
    Button::new(if on {
        format!("{label} on")
    } else {
        label.to_string()
    })
    .variant(if on {
        ButtonVariant::Submit
    } else {
        ButtonVariant::Outline
    })
    .on_press(move |s: &mut Studio| s.editor_toggle(&write))
    .build(k)
    .key(format!("design-field-{key}"))
}

fn preview_button(k: &Kit, owner: &str, cue: &str) -> El {
    let owner_key = owner.to_string();
    let cue_key = cue.to_string();
    let owner_press = owner_key.clone();
    let cue_press = cue_key.clone();
    Button::new("Preview")
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| s.preview_sound(&owner_press, &cue_press))
        .build(k)
        .key(format!("design-preview-{owner_key}-{cue_key}"))
}

fn add_button(k: &Kit, label: &str, key: &str, go: fn(&mut Studio)) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| go(s))
        .build(k)
        .key(key)
}

fn remove_button(k: &Kit, label: &str, key: &str, index: usize, go: fn(&mut Studio, usize)) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| go(s, index))
        .build(k)
        .key(key)
}

fn locked(k: &Kit, label: &str, value: &str) -> El {
    col()
        .w_full()
        .gap(4.0)
        .child(shell::kicker(k, label))
        .child(
            text(value.to_owned())
                .font(k.ty.body)
                .color(shell::muted())
                .wrap(),
        )
        .key("design-field-place.id")
}

fn confirm_line(k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .child(shell::prose(k, "Discard unsaved design changes?"))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Discard")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Studio| s.discard_editor())
                        .build(k)
                        .key("design-discard"),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.editor_confirm = false)
                        .build(k)
                        .key("design-keep"),
                ),
        )
}

fn section(k: &Kit, label: &str) -> El {
    text(label.to_uppercase())
        .font(TextStyle {
            weight: 650.0,
            size: 13.0,
            tracking: 1.2,
            ..k.ty.small
        })
        .color(shell::muted())
}

fn card_title(k: &Kit, label: &str) -> El {
    text(label.to_owned())
        .font(TextStyle {
            family: rune::Family::Named("IM FELL English"),
            size: 14.0,
            weight: 400.0,
            ..k.ty.body
        })
        .color(shell::cream())
        .wrap()
}

fn sheet_title(tab: &str, doc: &Value, loc_id: &str) -> String {
    match tab {
        "aims" => "Aims".into(),
        "journal" => "Journal".into(),
        "scenario" => "Scenario".into(),
        _ => location(doc, loc_id)
            .map(|loc| str_of(loc, "name"))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| {
                if loc_id.is_empty() {
                    "Edit place".into()
                } else {
                    loc_id.to_string()
                }
            }),
    }
}

fn location<'a>(doc: &'a Value, id: &str) -> Option<&'a Value> {
    let index = loc_index(doc, id)?;
    doc.get("locations")?.as_array()?.get(index)
}

fn loc_index(doc: &Value, id: &str) -> Option<usize> {
    doc.get("locations")?
        .as_array()?
        .iter()
        .position(|row| row.get("id").and_then(Value::as_str) == Some(id))
}

fn location_id(s: &Studio) -> String {
    s.table_state
        .as_ref()
        .and_then(|state| state.get("location"))
        .and_then(|loc| loc.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn items_here(doc: &Value, s: &Studio, loc_id: &str) -> Vec<usize> {
    let held = held_ids(s);
    doc.get("items")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let id = str_of(row, "id");
                    let at = str_of(row, "at");
                    if at == loc_id || held.iter().any(|held| held == &id) {
                        Some(index)
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn people_here(doc: &Value, s: &Studio, loc_id: &str) -> Vec<usize> {
    let present = present_ids(s);
    doc.get("npcs")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .enumerate()
                .filter_map(|(index, row)| {
                    let id = str_of(row, "id");
                    if str_of(row, "location") == loc_id || present.iter().any(|id2| id2 == &id) {
                        Some(index)
                    } else {
                        None
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

fn held_ids(s: &Studio) -> Vec<String> {
    let Some(state) = s.table_state.as_ref() else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for key in ["hand", "ground"] {
        for row in state
            .get(key)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let id = str_of(row, "id");
            if !id.is_empty() {
                ids.push(id);
            }
        }
    }
    if let Some(hands) = state
        .get("pc")
        .and_then(|pc| pc.get("hands"))
        .and_then(Value::as_array)
    {
        for row in hands {
            let id = str_of(row, "id");
            if id.is_empty() {
                let item = str_of(row, "item");
                if !item.is_empty() {
                    ids.push(item);
                }
            } else {
                ids.push(id);
            }
        }
    }
    ids
}

fn present_ids(s: &Studio) -> Vec<String> {
    s.table_state
        .as_ref()
        .and_then(|state| state.get("present"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| str_of(row, "id"))
                .filter(|id| !id.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn str_of(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn fallback(name: &str, id: &str, generic: &str) -> String {
    if !name.is_empty() {
        name.to_string()
    } else if !id.is_empty() {
        id.to_string()
    } else {
        generic.to_string()
    }
}

fn layer_of(row: &Value) -> (String, f32) {
    match row {
        Value::String(text) => (text.clone(), 0.32),
        _ => {
            let file = str_of(row, "file");
            let file = if file.is_empty() {
                str_of(row, "name")
            } else {
                file
            };
            let gain = row.get("gain").and_then(Value::as_f64).unwrap_or(0.32) as f32;
            (file, gain)
        }
    }
}

fn sound_of(row: &Value, cue: &str) -> (String, f32) {
    let Some(raw) = row.get("sounds").and_then(|sounds| sounds.get(cue)) else {
        return (String::new(), 0.7);
    };
    match raw {
        Value::String(text) => (text.clone(), 0.7),
        _ => {
            let file = str_of(raw, "file");
            let file = if file.is_empty() {
                str_of(raw, "name")
            } else {
                file
            };
            let gain = raw.get("gain").and_then(Value::as_f64).unwrap_or(0.7) as f32;
            (file, gain)
        }
    }
}

fn npc_line_keys(npc: &Value) -> Vec<String> {
    let mut keys: Vec<String> = LINE_KEYS.iter().map(|key| (*key).to_string()).collect();
    if let Some(lines) = npc.get("lines").and_then(Value::as_object) {
        for (key, value) in lines {
            if value.is_string() && !keys.iter().any(|have| have == key) {
                keys.push(key.clone());
            }
        }
    }
    keys
}

fn audio_options(files: &[String], current: &str) -> Vec<(String, String)> {
    let mut rows = vec![("None".into(), String::new())];
    if !current.is_empty() && !files.iter().any(|file| file == current) {
        rows.push((current.to_string(), current.to_string()));
    }
    for file in files {
        rows.push((file.clone(), file.clone()));
    }
    rows
}

fn surface_options(current: &str) -> Vec<(String, String)> {
    let mut values: Vec<&str> = SURFACES.to_vec();
    if !current.is_empty() && !values.contains(&current) {
        values.push(current);
    }
    values
        .into_iter()
        .map(|value| {
            let label = if value.is_empty() { "None" } else { value };
            (label.to_string(), value.to_string())
        })
        .collect()
}

fn surface_label(value: &str) -> String {
    if value.is_empty() {
        "None".into()
    } else {
        value.to_string()
    }
}

fn verb_options(current: &str) -> Vec<(String, String)> {
    listed(CLOCK_DO, current)
}

fn unlock_options(current: &str) -> Vec<(String, String)> {
    listed(UNLOCK_ON, current)
}

fn listed(base: &[&str], current: &str) -> Vec<(String, String)> {
    let mut values: Vec<String> = base.iter().map(|value| (*value).to_string()).collect();
    if !current.is_empty() && !values.iter().any(|value| value == current) {
        values.insert(0, current.to_string());
    }
    values
        .into_iter()
        .map(|value| (value.clone(), value))
        .collect()
}

fn when_options(current: &str) -> Vec<(String, String)> {
    let mut rows = vec![
        ("From the start".into(), "start".into()),
        ("After they notice something".into(), "noticed".into()),
    ];
    if current != "start" && current != "noticed" && !current.is_empty() {
        rows.push((current.to_string(), current.to_string()));
    }
    rows
}

fn when_label(value: &str) -> String {
    match value {
        "noticed" => "After they notice something".into(),
        "start" | "" => "From the start".into(),
        other => other.to_string(),
    }
}

impl Studio {
    pub fn open_editor(&mut self) {
        if self.editor_open {
            self.request_close_editor();
            return;
        }
        self.editor_open = true;
        self.editor_confirm = false;
        self.editor_tab = "place".into();
        self.editor_status.clear();
        if let Some(desk) = &self.desk {
            self.editor_revision = None;
            self.editor_doc = None;
            self.editor_text.clear();
            let port = desk.port;
            let token = desk.token().to_string();
            crate::table::fetch_editor(port, &token, true);
        } else if self.editor_doc.is_none() {
            self.editor_status = "The table is not open.".into();
        }
        self.seed_editor_fields();
    }

    pub fn request_close_editor(&mut self) {
        if self.editor_dirty {
            self.editor_confirm = true;
            return;
        }
        self.finish_close_editor();
    }

    pub fn discard_editor(&mut self) {
        self.editor_dirty = false;
        self.finish_close_editor();
    }

    fn finish_close_editor(&mut self) {
        self.editor_open = false;
        self.editor_confirm = false;
        self.editor_menu.clear();
        self.sync_scene_audio();
    }

    pub fn save_editor(&mut self) {
        let Some(doc) = self.editor_doc.clone() else {
            return;
        };
        let Some(desk) = &self.desk else {
            self.editor_status = "The table is not open.".into();
            return;
        };
        let Some(revision) = self.editor_revision.as_deref() else {
            self.editor_status = "Reopen the editor to load the scenario revision.".into();
            return;
        };
        self.editor_status = "Saving…".into();
        let port = desk.port;
        let token = desk.token().to_string();
        crate::table::save_editor(port, &token, true, save_body(&doc, revision));
    }

    pub fn take_editor_note(&mut self) -> bool {
        let Some(note) = crate::table::take_editor() else {
            return false;
        };
        if let Some(err) = note.error {
            self.editor_status = err;
            return true;
        }
        if let Some(doc) = note.document {
            self.editor_doc = Some(doc);
            self.editor_revision = note.revision;
            self.editor_text.clear();
        }
        if !note.files.is_empty() {
            self.editor_files = note.files;
        }
        if note.saved {
            if let Some(scene) = self.desk.as_ref().and_then(|desk| {
                self.scenarios
                    .iter_mut()
                    .find(|scene| scene.id == desk.scenario_id)
            }) {
                // Preserve pending Board edits. Its revision check will flag the conflict.
                let path = crate::hold::scenarios_dir().join(&scene.file);
                if !self.dirty {
                    if let Some(mut loaded) = crate::catalog::read_scenario(&path) {
                        loaded.art = scene.art.clone();
                        *scene = loaded;
                    }
                }
            }
            self.editor_dirty = false;
            self.editor_confirm = false;
            self.editor_status = self.editor_revision.as_deref().map(|revision| {
                format!("Saved revision {}. The live scenario uses this revision; existing campaign state is retained.",
                    revision.get(..8).unwrap_or(revision))
            }).unwrap_or_else(|| "Saved to YAML".into());
            self.seed_editor_fields();
            self.sync_editor_beds();
            return true;
        }
        self.seed_editor_fields();
        if self.editor_status == "Saving…" {
            self.editor_status.clear();
        }
        true
    }

    pub fn seed_editor_fields(&mut self) {
        let Some(doc) = self.editor_doc.clone() else {
            return;
        };
        let loc_id = location_id(self);
        for (key, value) in text_fields(&doc, &loc_id) {
            self.editor_text
                .entry(key)
                .or_insert_with(|| rune::TextEdit::new(&value));
        }
    }

    pub fn editor_write(&mut self, key: &str) {
        let raw = self
            .editor_text
            .get(key)
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        self.write_raw(key, &raw);
    }

    pub fn editor_choose(&mut self, key: &str, value: &str) {
        self.write_raw(key, value);
    }

    pub fn editor_gain(&mut self, key: &str, value: f32) {
        let shown = (value.clamp(0.0, crate::audio::GAIN_MAX) * 100.0).round() / 100.0;
        self.write_raw(key, &format!("{shown:.2}"));
        let Some(rest) = key.strip_prefix("soundgain.") else {
            return;
        };
        let Some((owner, cue)) = rest.rsplit_once('.') else {
            return;
        };
        let Some(doc) = self.editor_doc.clone() else {
            return;
        };
        let loc_id = location_id_of(self.table_state.as_ref());
        let Some((file, gain)) = sound_ref(&doc, &loc_id, owner, cue) else {
            return;
        };
        self.tune_shot(&file, gain);
    }

    pub fn editor_toggle(&mut self, key: &str) {
        let Some(doc) = self.editor_doc.as_mut() else {
            return;
        };
        let loc_id = location_id_of(self.table_state.as_ref());
        apply_bool(doc, &loc_id, key);
        self.mark_editor();
    }

    fn write_raw(&mut self, key: &str, raw: &str) {
        let loc_id = location_id_of(self.table_state.as_ref());
        let Some(doc) = self.editor_doc.as_mut() else {
            return;
        };
        apply(doc, &loc_id, key, raw);
        let beds = bed_key(key);
        self.mark_editor();
        if beds {
            self.sync_editor_beds();
        }
    }

    fn mark_editor(&mut self) {
        self.editor_dirty = true;
        self.editor_confirm = false;
        self.editor_status = "Unsaved changes".into();
    }

    pub fn editor_add_clock(&mut self) {
        let loc_id = location_id_of(self.table_state.as_ref());
        if let Some(doc) = self.editor_doc.as_mut() {
            add_clock(doc, &loc_id);
        }
        self.mark_editor();
        self.seed_editor_fields();
    }

    pub fn editor_remove_clock(&mut self, index: usize) {
        let loc_id = location_id_of(self.table_state.as_ref());
        if let Some(doc) = self.editor_doc.as_mut() {
            remove_clock(doc, &loc_id, index);
        }
        self.mark_editor();
        self.seed_editor_fields();
    }

    pub fn editor_add_layer(&mut self) {
        let loc_id = location_id_of(self.table_state.as_ref());
        if let Some(doc) = self.editor_doc.as_mut() {
            add_layer(doc, &loc_id);
        }
        self.mark_editor();
        self.sync_editor_beds();
        self.seed_editor_fields();
    }

    pub fn editor_remove_layer(&mut self, index: usize) {
        let loc_id = location_id_of(self.table_state.as_ref());
        if let Some(doc) = self.editor_doc.as_mut() {
            remove_layer(doc, &loc_id, index);
        }
        self.mark_editor();
        self.sync_editor_beds();
        self.seed_editor_fields();
    }

    pub fn editor_add_aim(&mut self) {
        if let Some(doc) = self.editor_doc.as_mut() {
            add_aim(doc);
        }
        self.mark_editor();
        self.seed_editor_fields();
    }

    pub fn editor_remove_aim(&mut self, index: usize) {
        if let Some(doc) = self.editor_doc.as_mut() {
            remove_aim(doc, index);
        }
        self.mark_editor();
    }

    pub fn editor_add_journal(&mut self) {
        if let Some(doc) = self.editor_doc.as_mut() {
            add_journal(doc);
        }
        self.mark_editor();
        self.seed_editor_fields();
    }

    pub fn editor_remove_journal(&mut self, index: usize) {
        if let Some(doc) = self.editor_doc.as_mut() {
            remove_journal(doc, index);
        }
        self.mark_editor();
    }

    pub fn preview_sound(&mut self, owner: &str, cue: &str) {
        let Some(doc) = self.editor_doc.clone() else {
            return;
        };
        let loc_id = location_id_of(self.table_state.as_ref());
        let Some((file, gain)) = sound_ref(&doc, &loc_id, owner, cue) else {
            return;
        };
        if file.is_empty() {
            return;
        }
        self.play_oneshot(&file, gain);
    }

    pub fn sync_editor_beds(&mut self) {
        let Some(doc) = self.editor_doc.clone() else {
            return;
        };
        let loc_id = location_id_of(self.table_state.as_ref());
        let Some(loc) = location(&doc, &loc_id).cloned() else {
            return;
        };
        let mut beds = Vec::new();
        let ambience = str_of(&loc, "ambience");
        if !ambience.is_empty() {
            let gain = loc
                .get("ambience_gain")
                .and_then(Value::as_f64)
                .unwrap_or(0.82) as f32;
            beds.push((format!("/audio/{ambience}"), gain));
        }
        if let Some(rows) = loc.get("ambience_layers").and_then(Value::as_array) {
            for row in rows {
                let (file, gain) = layer_of(row);
                if !file.is_empty() {
                    beds.push((format!("/audio/{file}"), gain));
                }
            }
        }
        let music = str_of(&loc, "music");
        if !music.is_empty() {
            let gain = loc
                .get("music_gain")
                .and_then(Value::as_f64)
                .unwrap_or(0.55) as f32;
            beds.push((format!("/audio/{music}"), gain));
        }
        let mark = beds
            .iter()
            .map(|(url, gain)| format!("{url}:{gain:.3}"))
            .collect::<Vec<_>>()
            .join("|");
        self.set_scene_beds(format!("editor:{mark}"), beds);
    }
}

fn location_id_of(state: Option<&Value>) -> String {
    state
        .and_then(|state| state.get("location"))
        .and_then(|loc| loc.get("id"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn bed_key(key: &str) -> bool {
    key == "place.ambience"
        || key == "place.music"
        || key == "place.ambience_gain"
        || key == "place.music_gain"
        || key.starts_with("layer.")
}

fn sound_ref(doc: &Value, loc_id: &str, owner: &str, cue: &str) -> Option<(String, f32)> {
    let mut parts = owner.split('.');
    let kind = parts.next()?;
    let index: usize = parts.next()?.parse().ok()?;
    let row = match kind {
        "feat" => location(doc, loc_id)?
            .get("features")?
            .as_array()?
            .get(index)?,
        "item" => doc.get("items")?.as_array()?.get(index)?,
        "npc" => doc.get("npcs")?.as_array()?.get(index)?,
        _ => return None,
    };
    Some(sound_of(row, cue))
}

fn text_fields(doc: &Value, loc_id: &str) -> Vec<(String, String)> {
    let mut rows = vec![
        ("scenario.title".into(), str_of(doc, "title")),
        ("scenario.description".into(), str_of(doc, "description")),
        ("scenario.setup".into(), str_of(doc, "setup")),
    ];
    if let Some(loc) = location(doc, loc_id) {
        rows.push(("place.name".into(), str_of(loc, "name")));
        rows.push(("place.description".into(), str_of(loc, "description")));
        rows.push(("place.environment".into(), str_of(loc, "environment")));
        rows.push(("place.draws".into(), str_of(loc, "draws")));
        let exits = loc
            .get("exits")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        rows.push(("place.exits".into(), exits));
        if let Some(beats) = loc.get("clock").and_then(Value::as_array) {
            for (index, beat) in beats.iter().enumerate() {
                rows.push((
                    format!("clock.{index}.after_round"),
                    number_str(beat, "after_round"),
                ));
                rows.push((
                    format!("clock.{index}.encounter"),
                    str_of(beat, "encounter"),
                ));
                rows.push((format!("clock.{index}.text"), str_of(beat, "text")));
            }
        }
        if let Some(feats) = loc.get("features").and_then(Value::as_array) {
            for (index, feat) in feats.iter().enumerate() {
                rows.push((format!("feat.{index}.name"), str_of(feat, "name")));
                rows.push((format!("feat.{index}.text"), str_of(feat, "text")));
                let words = feat
                    .get("words")
                    .and_then(Value::as_array)
                    .map(|words| {
                        words
                            .iter()
                            .filter_map(Value::as_str)
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                rows.push((format!("feat.{index}.words"), words));
                let check = feat.get("check").cloned().unwrap_or(Value::Null);
                rows.push((
                    format!("feat.{index}.check.ability"),
                    str_of(&check, "ability"),
                ));
                rows.push((format!("feat.{index}.check.dc"), number_str(&check, "dc")));
                rows.push((
                    format!("feat.{index}.check.partial"),
                    number_str(&check, "partial"),
                ));
                let prose = feat.get("prose").cloned().unwrap_or(Value::Null);
                for key in ["fail", "partial", "open"] {
                    rows.push((format!("feat.{index}.prose.{key}"), str_of(&prose, key)));
                }
            }
        }
    }
    if let Some(items) = doc.get("items").and_then(Value::as_array) {
        for (index, item) in items.iter().enumerate() {
            for key in ["name", "found", "text", "journal", "feature"] {
                rows.push((format!("item.{index}.{key}"), str_of(item, key)));
            }
        }
    }
    if let Some(npcs) = doc.get("npcs").and_then(Value::as_array) {
        for (index, npc) in npcs.iter().enumerate() {
            rows.push((
                format!("npc.{index}.personality"),
                str_of(npc, "personality"),
            ));
            rows.push((
                format!("npc.{index}.motivations"),
                str_of(npc, "motivations"),
            ));
            let knowledge = npc
                .get("knowledge")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join("\n")
                })
                .unwrap_or_default();
            rows.push((format!("npc.{index}.knowledge"), knowledge));
            for key in npc_line_keys(npc) {
                let line = npc
                    .get("lines")
                    .and_then(|lines| lines.get(&key))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                rows.push((format!("npc.{index}.line.{key}"), line.to_string()));
            }
        }
    }
    if let Some(aims) = doc.get("objectives").and_then(Value::as_array) {
        for (index, aim) in aims.iter().enumerate() {
            rows.push((format!("aim.{index}.name"), str_of(aim, "name")));
            rows.push((
                format!("aim.{index}.description"),
                str_of(aim, "description"),
            ));
            rows.push((
                format!("aim.{index}.requires_fact"),
                str_of(aim, "requires_fact"),
            ));
        }
    }
    if let Some(entries) = doc.get("journal").and_then(Value::as_array) {
        for (index, entry) in entries.iter().enumerate() {
            rows.push((format!("journal.{index}.id"), str_of(entry, "id")));
            rows.push((format!("journal.{index}.expands"), str_of(entry, "expands")));
            rows.push((format!("journal.{index}.title"), str_of(entry, "title")));
            rows.push((format!("journal.{index}.text"), str_of(entry, "text")));
            let unlock = entry.get("unlock").cloned().unwrap_or(Value::Null);
            for key in ["item", "fact", "feature", "npc"] {
                rows.push((
                    format!("journal.{index}.unlock.{key}"),
                    str_of(&unlock, key),
                ));
            }
        }
    }
    rows
}

fn number_str(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

pub fn apply(doc: &mut Value, loc_id: &str, key: &str, raw: &str) {
    if let Some(field) = key.strip_prefix("scenario.") {
        set_kept(doc, field, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("aim.") {
        apply_aim(doc, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("journal.") {
        apply_journal(doc, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("item.") {
        apply_item(doc, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("npc.") {
        apply_npc(doc, rest, raw);
        return;
    }
    let Some(index) = loc_index(doc, loc_id) else {
        return;
    };
    if let Some(rest) = key.strip_prefix("feat.") {
        apply_feat(doc, index, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("clock.") {
        apply_clock(doc, index, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("layer.") {
        apply_layer(doc, index, rest, raw);
        return;
    }
    if let Some(rest) = key.strip_prefix("sound.") {
        apply_sound_key(doc, loc_id, rest, Some(raw), None);
        return;
    }
    if let Some(rest) = key.strip_prefix("soundgain.") {
        let gain = raw.parse::<f64>().unwrap_or(0.7);
        apply_sound_key(doc, loc_id, rest, None, Some(gain));
        return;
    }
    let Some(loc) = doc
        .get_mut("locations")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    match key {
        "place.name" | "place.description" | "place.environment" | "place.draws"
        | "place.surface" | "place.ambience" | "place.music" => {
            let field = key.trim_start_matches("place.");
            set_kept(loc, field, raw);
        }
        "place.exits" => {
            let ids = split_commas(raw);
            loc["exits"] = json!(ids);
        }
        "place.ambience_gain" | "place.music_gain" => {
            let field = key.trim_start_matches("place.");
            loc[field] = json!(raw.parse::<f64>().unwrap_or(0.0));
        }
        _ => {}
    }
}

pub fn apply_bool(doc: &mut Value, loc_id: &str, key: &str) {
    if let Some(rest) = key.strip_prefix("feat.") {
        let Some((index, field)) = split_index(rest) else {
            return;
        };
        if field != "hidden" {
            return;
        }
        let Some(loc_at) = loc_index(doc, loc_id) else {
            return;
        };
        let Some(feat) = doc
            .get_mut("locations")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.get_mut(loc_at))
            .and_then(|loc| loc.get_mut("features"))
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index))
        else {
            return;
        };
        let on = !feat.get("hidden").and_then(Value::as_bool).unwrap_or(false);
        if on {
            feat["hidden"] = json!(true);
        } else if let Some(map) = feat.as_object_mut() {
            map.remove("hidden");
        }
        return;
    }
    if let Some(rest) = key.strip_prefix("item.") {
        let Some((index, field)) = split_index(rest) else {
            return;
        };
        if field != "tucked" {
            return;
        }
        let Some(item) = doc
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index))
        else {
            return;
        };
        let on = !item.get("tucked").and_then(Value::as_bool).unwrap_or(false);
        if on {
            item["tucked"] = json!(true);
        } else if let Some(map) = item.as_object_mut() {
            map.remove("tucked");
        }
    }
}

pub fn add_clock(doc: &mut Value, loc_id: &str) {
    let Some(loc) = loc_mut(doc, loc_id) else {
        return;
    };
    let clock = loc.entry("clock").or_insert_with(|| json!([]));
    let Some(rows) = clock.as_array_mut() else {
        return;
    };
    let after = rows.len() as i64 + 1;
    rows.push(json!({ "after_round": after, "do": "note" }));
}

pub fn remove_clock(doc: &mut Value, loc_id: &str, index: usize) {
    let Some(loc) = loc_mut(doc, loc_id) else {
        return;
    };
    let Some(rows) = loc.get_mut("clock").and_then(Value::as_array_mut) else {
        return;
    };
    if index < rows.len() {
        rows.remove(index);
    }
    if rows.is_empty() {
        loc.remove("clock");
    }
}

pub fn add_layer(doc: &mut Value, loc_id: &str) {
    let Some(loc) = loc_mut(doc, loc_id) else {
        return;
    };
    let layers = loc.entry("ambience_layers").or_insert_with(|| json!([]));
    if let Some(rows) = layers.as_array_mut() {
        rows.push(json!({ "file": "", "gain": 0.32 }));
    }
}

pub fn remove_layer(doc: &mut Value, loc_id: &str, index: usize) {
    let Some(loc) = loc_mut(doc, loc_id) else {
        return;
    };
    if let Some(rows) = loc.get_mut("ambience_layers").and_then(Value::as_array_mut) {
        if index < rows.len() {
            rows.remove(index);
        }
    }
}

pub fn add_aim(doc: &mut Value) {
    ensure_array(doc, "objectives");
    if let Some(rows) = doc["objectives"].as_array_mut() {
        rows.push(json!({ "name": "New aim", "description": "", "when": "start" }));
    }
}

pub fn remove_aim(doc: &mut Value, index: usize) {
    if let Some(rows) = doc.get_mut("objectives").and_then(Value::as_array_mut) {
        if index < rows.len() {
            rows.remove(index);
        }
    }
}

pub fn add_journal(doc: &mut Value) {
    ensure_array(doc, "journal");
    if let Some(rows) = doc["journal"].as_array_mut() {
        let n = rows.len() + 1;
        rows.push(json!({
            "id": format!("entry-{n}"),
            "title": "New entry",
            "text": "",
            "unlock": { "on": "start" }
        }));
    }
}

pub fn remove_journal(doc: &mut Value, index: usize) {
    if let Some(rows) = doc.get_mut("journal").and_then(Value::as_array_mut) {
        if index < rows.len() {
            rows.remove(index);
        }
    }
}

fn loc_mut<'a>(doc: &'a mut Value, loc_id: &str) -> Option<&'a mut serde_json::Map<String, Value>> {
    let index = loc_index(doc, loc_id)?;
    doc.get_mut("locations")?
        .as_array_mut()?
        .get_mut(index)?
        .as_object_mut()
}

fn apply_aim(doc: &mut Value, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(row) = doc
        .get_mut("objectives")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    let trimmed = raw.trim();
    if field == "requires_fact" {
        if trimmed.is_empty() {
            row.as_object_mut().map(|map| map.remove("requires_fact"));
        } else {
            row["requires_fact"] = json!(trimmed);
        }
    } else if field == "when" {
        row["when"] = json!(if trimmed.is_empty() { "start" } else { trimmed });
    } else {
        row[field] = json!(raw);
    }
}

fn apply_journal(doc: &mut Value, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(row) = doc
        .get_mut("journal")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    let trimmed = raw.trim();
    if let Some(key) = field.strip_prefix("unlock.") {
        if key == "on" {
            ensure_object(row, "unlock");
            row["unlock"]["on"] = json!(if trimmed.is_empty() { "start" } else { trimmed });
            return;
        }
        if trimmed.is_empty() {
            if let Some(unlock) = row.get_mut("unlock").and_then(Value::as_object_mut) {
                unlock.remove(key);
                if unlock.is_empty() {
                    row.as_object_mut().map(|map| map.remove("unlock"));
                }
            }
        } else {
            ensure_object(row, "unlock");
            row["unlock"][key] = json!(trimmed);
        }
        return;
    }
    if field == "expands" || field == "id" || field == "title" {
        if trimmed.is_empty() {
            row.as_object_mut().map(|map| map.remove(field.as_str()));
        } else {
            row[field] = json!(trimmed);
        }
    } else {
        row[field] = json!(raw);
    }
}

fn apply_item(doc: &mut Value, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(item) = doc
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    item[field] = json!(raw);
}

fn apply_npc(doc: &mut Value, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(npc) = doc
        .get_mut("npcs")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    if field == "knowledge" {
        npc["knowledge"] = json!(split_lines(raw));
        return;
    }
    if let Some(key) = field.strip_prefix("line.") {
        ensure_object(npc, "lines");
        if raw.is_empty() {
            npc["lines"].as_object_mut().map(|map| map.remove(key));
        } else {
            npc["lines"][key] = json!(raw);
        }
        return;
    }
    npc[field] = json!(raw);
}

fn apply_feat(doc: &mut Value, loc_at: usize, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(feat) = doc
        .get_mut("locations")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(loc_at))
        .and_then(|loc| loc.get_mut("features"))
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    if field == "words" {
        feat["words"] = json!(split_commas(raw));
        return;
    }
    if let Some(key) = field.strip_prefix("check.") {
        if raw.trim().is_empty() {
            if let Some(check) = feat.get_mut("check").and_then(Value::as_object_mut) {
                check.remove(key);
                if check.is_empty() {
                    feat.as_object_mut().map(|map| map.remove("check"));
                }
            }
        } else if key == "ability" {
            ensure_object(feat, "check");
            feat["check"][key] = json!(raw);
        } else {
            ensure_object(feat, "check");
            feat["check"][key] = json!(raw.trim().parse::<f64>().unwrap_or(0.0));
        }
        return;
    }
    if let Some(key) = field.strip_prefix("prose.") {
        if raw.is_empty() {
            if let Some(prose) = feat.get_mut("prose").and_then(Value::as_object_mut) {
                prose.remove(key);
                if prose.is_empty() {
                    feat.as_object_mut().map(|map| map.remove("prose"));
                }
            }
        } else {
            ensure_object(feat, "prose");
            feat["prose"][key] = json!(raw);
        }
        return;
    }
    feat[field] = json!(raw);
}

fn apply_clock(doc: &mut Value, loc_at: usize, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(beat) = doc
        .get_mut("locations")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(loc_at))
        .and_then(|loc| loc.get_mut("clock"))
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    let trimmed = raw.trim();
    match field.as_str() {
        "after_round" => beat["after_round"] = json!(trimmed.parse::<f64>().unwrap_or(0.0)),
        "do" => beat["do"] = json!(if trimmed.is_empty() { "note" } else { trimmed }),
        "encounter" | "text" => {
            if trimmed.is_empty() {
                beat.as_object_mut().map(|map| map.remove(field.as_str()));
            } else if field == "text" {
                beat[field] = json!(raw);
            } else {
                beat[field] = json!(trimmed);
            }
        }
        _ => {}
    }
}

fn apply_layer(doc: &mut Value, loc_at: usize, rest: &str, raw: &str) {
    let Some((index, field)) = split_index(rest) else {
        return;
    };
    let Some(row) = doc
        .get_mut("locations")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(loc_at))
        .and_then(|loc| loc.get_mut("ambience_layers"))
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.get_mut(index))
    else {
        return;
    };
    let (file, gain) = layer_of(row);
    if field == "file" {
        *row = json!({ "file": raw, "gain": gain });
    } else if field == "gain" {
        *row = json!({ "file": file, "gain": raw.parse::<f64>().unwrap_or(0.32) });
    }
}

fn apply_sound_key(
    doc: &mut Value,
    loc_id: &str,
    rest: &str,
    file: Option<&str>,
    gain: Option<f64>,
) {
    let mut parts = rest.splitn(3, '.');
    let kind = parts.next().unwrap_or("");
    let index: usize = parts
        .next()
        .and_then(|text| text.parse().ok())
        .unwrap_or(usize::MAX);
    let cue = parts.next().unwrap_or("");
    if cue.is_empty() || index == usize::MAX {
        return;
    }
    let target = match kind {
        "feat" => {
            let loc_at = match loc_index(doc, loc_id) {
                Some(index) => index,
                None => return,
            };
            doc.get_mut("locations")
                .and_then(Value::as_array_mut)
                .and_then(|rows| rows.get_mut(loc_at))
                .and_then(|loc| loc.get_mut("features"))
                .and_then(Value::as_array_mut)
                .and_then(|rows| rows.get_mut(index))
        }
        "item" => doc
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index)),
        "npc" => doc
            .get_mut("npcs")
            .and_then(Value::as_array_mut)
            .and_then(|rows| rows.get_mut(index)),
        _ => None,
    };
    let Some(target) = target else { return };
    write_sound(target, cue, file, gain);
}

fn write_sound(target: &mut Value, cue: &str, file: Option<&str>, gain: Option<f64>) {
    let current = target
        .get("sounds")
        .and_then(|sounds| sounds.get(cue))
        .cloned()
        .unwrap_or(Value::Null);
    let (have_file, have_gain) = match &current {
        Value::String(text) => (text.clone(), 0.7),
        Value::Object(_) => (
            {
                let name = str_of(&current, "file");
                if name.is_empty() {
                    str_of(&current, "name")
                } else {
                    name
                }
            },
            current.get("gain").and_then(Value::as_f64).unwrap_or(0.7),
        ),
        _ => (String::new(), 0.7),
    };
    let file = file.unwrap_or(have_file.as_str()).trim().to_string();
    let gain = gain.unwrap_or(have_gain);
    ensure_object(target, "sounds");
    if file.is_empty() {
        target["sounds"].as_object_mut().map(|map| map.remove(cue));
    } else {
        target["sounds"][cue] = json!({ "file": file, "gain": gain });
    }
    let empty = target["sounds"]
        .as_object()
        .map(|map| map.is_empty())
        .unwrap_or(true);
    if empty {
        target.as_object_mut().map(|map| map.remove("sounds"));
    }
}

fn ensure_object(value: &mut Value, key: &str) {
    if !value.get(key).map(Value::is_object).unwrap_or(false) {
        value[key] = json!({});
    }
}

fn ensure_array(value: &mut Value, key: &str) {
    if !value.get(key).map(Value::is_array).unwrap_or(false) {
        value[key] = json!([]);
    }
}

fn set_kept(value: &mut Value, field: &str, raw: &str) {
    if let Some(map) = value.as_object_mut() {
        map.insert(field.to_string(), json!(raw));
    }
}

fn split_commas(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_lines(raw: &str) -> Vec<String> {
    raw.split('\n')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn split_index(rest: &str) -> Option<(usize, String)> {
    let (index, field) = rest.split_once('.')?;
    Some((index.parse().ok()?, field.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_editor_keeps_every_field_and_drops_empty_ones() {
        let mut doc = json!({
            "title": "Old",
            "description": "A town.",
            "setup": "You arrive.",
            "locations": [{
                "id": "dock",
                "name": "Dock",
                "exits": ["inn"],
                "clock": [{"after_round": 1, "do": "note", "text": "Fog", "encounter": "watch"}],
                "features": [{
                    "id": "barrel",
                    "name": "Barrel",
                    "hidden": true,
                    "words": ["red"],
                    "check": {"ability": "Vision", "dc": 12, "partial": 2},
                    "prose": {"fail": "No"},
                    "sounds": {"fail": {"file": "a.mp3", "gain": 0.7}}
                }],
                "ambience_layers": [{"file": "fog.mp3", "gain": 0.32}]
            }],
            "items": [{"id": "letter", "at": "dock", "name": "Letter", "tucked": true}],
            "npcs": [{"id": "skiff", "location": "dock", "lines": {"ask": "Hello"}}],
            "objectives": [{"name": "Find", "requires_fact": "lodging", "when": "start"}],
            "journal": [{"id": "e", "expands": "parent", "title": "Note", "text": "Ink", "unlock": {"on": "read", "item": "letter"}}]
        });
        apply(&mut doc, "dock", "place.exits", "inn, square");
        assert_eq!(doc["locations"][0]["exits"], json!(["inn", "square"]));
        apply(&mut doc, "dock", "place.ambience_gain", "0.4");
        apply(&mut doc, "dock", "place.music_gain", "0.2");
        apply(&mut doc, "dock", "layer.0.gain", "0.15");
        apply(&mut doc, "dock", "soundgain.feat.0.fail", "0.3");
        apply(&mut doc, "dock", "soundgain.feat.0.open", "0.9");
        assert_eq!(doc["locations"][0]["ambience_gain"], json!(0.4));
        assert_eq!(doc["locations"][0]["music_gain"], json!(0.2));
        assert_eq!(
            doc["locations"][0]["ambience_layers"][0]["gain"],
            json!(0.15)
        );
        assert_eq!(
            doc["locations"][0]["features"][0]["sounds"]["fail"]["gain"],
            json!(0.3)
        );
        assert_eq!(
            doc["locations"][0]["features"][0]["sounds"]["fail"]["file"],
            json!("a.mp3")
        );
        assert!(
            doc["locations"][0]["features"][0]["sounds"]
                .get("open")
                .is_none()
        );
        apply(&mut doc, "dock", "clock.0.encounter", "  ");
        assert!(doc["locations"][0]["clock"][0].get("encounter").is_none());
        apply(&mut doc, "dock", "clock.0.text", "");
        assert!(doc["locations"][0]["clock"][0].get("text").is_none());
        remove_clock(&mut doc, "dock", 0);
        assert!(doc["locations"][0].get("clock").is_none());
        apply(&mut doc, "dock", "feat.0.words", "red, wax");
        assert_eq!(
            doc["locations"][0]["features"][0]["words"],
            json!(["red", "wax"])
        );
        apply_bool(&mut doc, "dock", "feat.0.hidden");
        assert!(doc["locations"][0]["features"][0].get("hidden").is_none());
        apply(&mut doc, "dock", "feat.0.check.ability", "");
        apply(&mut doc, "dock", "feat.0.check.dc", "");
        apply(&mut doc, "dock", "feat.0.check.partial", "");
        assert!(doc["locations"][0]["features"][0].get("check").is_none());
        apply(&mut doc, "dock", "feat.0.prose.fail", "");
        assert!(doc["locations"][0]["features"][0].get("prose").is_none());
        apply(&mut doc, "dock", "sound.feat.0.fail", "");
        assert!(doc["locations"][0]["features"][0].get("sounds").is_none());
        apply_bool(&mut doc, "dock", "item.0.tucked");
        assert!(doc["items"][0].get("tucked").is_none());
        apply(&mut doc, "dock", "npc.0.knowledge", "one\ntwo");
        assert_eq!(doc["npcs"][0]["knowledge"], json!(["one", "two"]));
        apply(&mut doc, "dock", "npc.0.line.ask", "");
        assert!(doc["npcs"][0]["lines"].get("ask").is_none());
        apply(&mut doc, "dock", "aim.0.requires_fact", "");
        assert!(doc["objectives"][0].get("requires_fact").is_none());
        apply(&mut doc, "dock", "journal.0.expands", "");
        assert!(doc["journal"][0].get("expands").is_none());
        apply(&mut doc, "dock", "journal.0.unlock.item", "");
        assert!(doc["journal"][0]["unlock"].get("item").is_none());
        assert_eq!(doc["journal"][0]["unlock"]["on"], "read");
        let body = save_body(&doc, "loaded-revision");
        assert_eq!(body["document"]["title"], "Old");
        assert_eq!(body["revision"], "loaded-revision");
        add_aim(&mut doc);
        assert_eq!(doc["objectives"][1]["when"], "start");
        add_journal(&mut doc);
        assert_eq!(doc["journal"][1]["unlock"]["on"], "start");
    }
}
