//! Ruleset Kit templates for Items, NPCs, Enemies, Puzzles, and Tokens.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{
    Button, ButtonVariant, Field, Kit, Select, SelectAppearance, TextArea, TextInput,
};

use crate::icons;
use crate::model::{RulesKit, Selection, Studio};
use crate::shell;

pub fn workspace(s: &Studio, k: &Kit) -> El {
    let kind = s.kit_kind.as_str();
    let title = RulesKit::KINDS
        .iter()
        .find(|(id, _)| *id == kind)
        .map(|(_, title)| *title)
        .unwrap_or("Kit");
    let mut list = col().w_full().gap(4.0).padding(12.0).child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(shell::stack_title(k, title).grow(1.0).min_w(0.0))
            .child(shell::icon_action(
                k,
                shell::plus_mark(),
                format!("Add {title} template"),
                "kit-add",
                |s: &mut Studio| s.add_kit_entry(),
            )),
    );
    let Some(book) = s.open_book_doc() else {
        return list.child(shell::prose(k, "Open a ruleset."));
    };
    let table = book.kit.table(kind);
    if table.is_empty() {
        list = list.child(shell::prose(k, "Empty. Add one, or use Add to kit on a scenario."));
    }
    for (id, row) in table {
        let name = row
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id.as_str());
        let selected = matches!(
            &s.selection,
            Selection::KitEntry { kind: k, id: i } if k == kind && i == id
        );
        let kind_owned = kind.to_string();
        let id_owned = id.clone();
        list = list.child(
            SidebarRow::new(name)
                .selected(selected)
                .on_select(move |s: &mut Studio, _| {
                    s.select_kit_entry(&kind_owned, &id_owned);
                })
                .build(k)
                .key(format!("kit-row-{kind}-{id}")),
        );
    }
    list
}

pub fn inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Selection::KitEntry { kind, id } = &s.selection else {
        return col()
            .w(300.0)
            .padding(16.0)
            .child(shell::prose(k, "Select a template."));
    };
    let kind = kind.clone();
    let id = id.clone();
    let remove_kind = kind.clone();
    let remove_id = id.clone();
    let mut column = col()
        .w(300.0)
        .gap(10.0)
        .padding(16.0)
        .child(shell::stack_title(k, &id))
        .child(line(k, s, "Name", "name"))
        .child(kit_art(s, k, layer))
        .child(area(k, s, "Notes", "notes"));
    column = match kind.as_str() {
        "items" => column
            .child(line(k, s, "Kind", "kind"))
            .child(area(k, s, "Effect", "effect"))
            .child(area(k, s, "Abilities", "abilities"))
            .child(area(k, s, "Text", "text")),
        "npcs" => column
            .child(area(k, s, "Personality", "personality"))
            .child(area(k, s, "Motivations", "motivations"))
            .child(area(k, s, "Knowledge", "knowledge")),
        "enemies" => column
            .child(line(k, s, "HP", "hp"))
            .child(line(k, s, "AC", "ac"))
            .child(line(k, s, "To hit", "to_hit"))
            .child(line(k, s, "Damage", "damage")),
        "puzzles" => column
            .child(line(k, s, "Opens with", "opens_with"))
            .child(line(k, s, "Force", "force"))
            .child(line(k, s, "Force ability", "force_ability"))
            .child(line(k, s, "Force DC", "force_dc"))
            .child(area(k, s, "Hint", "hint"))
            .child(puzzle_elements(s, k, layer)),
        "tokens" => column
            .child(line(k, s, "Type", "type"))
            .child(area(k, s, "Effect", "effect"))
            .child(area(k, s, "Plays (JSON)", "plays")),
        _ => column,
    };
    shell::scrolling(
        column.child(shell::icon_action(
            k,
            &icons::TRASH,
            "Remove template",
            "kit-remove",
            move |s: &mut Studio| s.remove_kit_entry(&remove_kind, &remove_id),
        )),
    )
    .w(300.0)
    .h_full()
    .min_h(0.0)
}

pub fn kinds_rail(s: &Studio, k: &Kit) -> El {
    let mut column = col().w_full().gap(2.0).pt(8.0);
    for (id, title) in RulesKit::KINDS {
        let selected = s.kit && s.kit_kind == *id;
        let kind = (*id).to_string();
        column = column.child(
            SidebarRow::new(*title)
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.open_kit_kind(&kind))
                .build(k)
                .key(format!("kit-kind-{id}")),
        );
    }
    column
}

fn kit_art(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let choices = library_picture_choices(s);
    let current = s
        .drafts
        .get("art")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let shown = if current.is_empty() {
        "No art".to_string()
    } else {
        choices
            .iter()
            .find(|(_, stored)| stored == &current)
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| current.clone())
    };
    let options: Vec<String> = std::iter::once("No art".to_string())
        .chain(choices.iter().map(|(label, _)| label.clone()))
        .collect();
    let pick = choices.clone();
    let open = s.audio_menu == "pick-kit-art";
    let pixels = crate::pictures::open_scenario_art(&current);
    let mut plate = rune::el()
        .key("kit-art-plate")
        .w(120.0)
        .h(120.0)
        .radius(4.0)
        .fill(shell::color("#1a1816"))
        .border(1.0, shell::color("#3a342c"))
        .clip_soft(0.0);
    if let Some(pixels) = pixels.as_ref() {
        plate = plate.child(
            rune::el()
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(pixels, rune::SurfaceFit::Fill),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Art"))
        .child(shell::prose(k, "Pick from Assets art, portraits, or icons."))
        .child(
            Select::new("pick-kit-art", &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Art")
                .placeholder("No art")
                .current(Some(shown.as_str()))
                .open(open)
                .on_toggle(|s: &mut Studio| {
                    if s.audio_menu == "pick-kit-art" {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = "pick-kit-art".into();
                    }
                })
                .on_close(|s: &mut Studio| {
                    if s.audio_menu == "pick-kit-art" {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    if value == "No art" {
                        s.set_draft("art", "");
                        s.commit_selection();
                        return;
                    }
                    let Some((_, stored)) = pick.iter().find(|(label, _)| label == value) else {
                        return;
                    };
                    s.set_draft("art", stored);
                    s.commit_selection();
                })
                .build(k, layer),
        )
        .child(plate)
}

fn puzzle_elements(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let elements = match serde_json::from_str::<serde_json::Value>(
        s.drafts
            .get("elements")
            .map(|edit| edit.text.as_str())
            .unwrap_or("[]"),
    ) {
        Ok(serde_json::Value::Array(rows)) => rows,
        _ => Vec::new(),
    };
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Interactive steps"))
        .child(shell::prose(
            k,
            "Steps the table can offer: action, check, item, speak, or examine.",
        ));
    if elements.is_empty() {
        panel = panel.child(shell::prose(k, "No steps yet."));
    }
    for (index, row) in elements.iter().enumerate() {
        let kind = row
            .as_object()
            .and_then(|m| m.get("kind"))
            .and_then(|v| v.as_str())
            .unwrap_or("action");
        let kinds = ["action", "check", "item", "speak", "examine"];
        let kind_index = kinds.iter().position(|k| *k == kind).unwrap_or(0);
        let menu = format!("pick-puzzle-kind-{index}");
        let open = s.audio_menu == menu;
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Step {}", index + 1)))
                .child(puzzle_line(s, k, index, "Label", "label"))
                .child(
                    Select::new(&menu, &kinds)
                        .appearance(SelectAppearance::Field)
                        .fill()
                        .label("Kind")
                        .current(Some(kinds[kind_index]))
                        .open(open)
                        .on_toggle({
                            let menu = menu.clone();
                            move |s: &mut Studio| {
                                if s.audio_menu == menu {
                                    s.audio_menu.clear();
                                } else {
                                    s.audio_menu = menu.clone();
                                }
                            }
                        })
                        .on_close(|s: &mut Studio| {
                            if s.audio_menu.starts_with("pick-puzzle-kind-") {
                                s.audio_menu.clear();
                            }
                        })
                        .on_choose(move |s: &mut Studio, value: &str, _| {
                            s.audio_menu.clear();
                            s.set_kit_puzzle_element_field(index, "kind", value);
                        })
                        .build(k, layer)
                        .key(format!("puzzle-kind-{index}")),
                )
                .child(puzzle_line(
                    s,
                    k,
                    index,
                    match kind {
                        "check" => "Ability / DC",
                        "item" => "Item id",
                        "speak" => "Phrase",
                        "examine" => "What to find",
                        _ => "Detail",
                    },
                    "detail",
                ))
                .child(puzzle_line(s, k, index, "On success", "on_success"))
                .child(puzzle_line(s, k, index, "On fail", "on_fail"))
                .child(
                    Button::new("Remove step")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_kit_puzzle_element(index))
                        .build(k)
                        .key(format!("puzzle-remove-{index}")),
                ),
        );
    }
    panel.child(
        Button::new("Add step")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_kit_puzzle_element())
            .build(k)
            .w_full()
            .key("puzzle-add-step"),
    )
}

fn puzzle_line(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    let key = format!("pe.{index}.{field}");
    let Some(edit) = s.drafts.get(&key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit({
                    let key = key.clone();
                    move |s: &mut Studio| s.draft_mut(&key)
                })
                .on_change({
                    let key = key.clone();
                    move |s: &mut Studio, _| {
                        let text = s
                            .drafts
                            .get(&key)
                            .map(|edit| edit.text.clone())
                            .unwrap_or_default();
                        s.set_kit_puzzle_element_field(index, field, &text);
                    }
                })
                .build(k)
                .key(key),
        )
        .build(k)
}

fn library_picture_choices(s: &Studio) -> Vec<(String, String)> {
    let mut choices = Vec::new();
    let mut labels = Vec::new();
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.art && !file.portrait && !file.icon {
            continue;
        }
        let stored = format!("{}|{}", file.file, file.name);
        let mut label = format!("{} · {}", file.name, file.scenario);
        if labels.iter().any(|row| row == &label) {
            label = format!("{label} · {}", file.file);
        }
        labels.push(label.clone());
        choices.push((label, stored));
    }
    choices
}

fn line(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    let Some(edit) = s.drafts.get(key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .on_edit(move |s: &mut Studio| s.draft_mut(key))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k)
                .key(format!("kit-field-{key}")),
        )
        .build(k)
}

fn area(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    let Some(edit) = s.drafts.get(key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(4)
                .on_edit(move |s: &mut Studio| s.draft_mut(key))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k)
                .key(format!("kit-area-{key}")),
        )
        .build(k)
}
