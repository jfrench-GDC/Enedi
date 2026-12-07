//! Ruleset Kit templates for Items, NPCs, Enemies, Puzzles, and Tokens.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{
    Button, ButtonVariant, Field, Kit, SegmentedControl, Select, SelectAppearance, TextArea,
    TextInput,
};

use crate::icons;
use crate::model::{RulesKit, Selection, Studio};
use crate::shell;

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
    let editor = s
        .open_book_doc()
        .map(|book| book.kit.kind_editor(&kind))
        .unwrap_or_else(|| kind.clone());
    let fields = s
        .open_book_doc()
        .map(|book| book.kit.kind_fields(&kind))
        .unwrap_or_default();
    let mut column = col()
        .w(340.0)
        .gap(10.0)
        .padding(16.0)
        .child(shell::stack_title(k, &id))
        .child(kit_entry_id_controls(k, s))
        .child(line(k, s, "Name", "name"))
        .child(kit_art(s, k, layer))
        .child(area(k, s, "Notes", "notes"));
    column = match editor.as_str() {
        "items" => column
            .child(line(k, s, "Kind", "kind"))
            .child(line(k, s, "Light (0–2)", "light"))
            .child(area(k, s, "Pickup effect (JSON)", "effect"))
            .child(item_abilities(s, k, layer))
            .child(area(k, s, "Text", "text")),
        "npcs" => column
            .child(area(k, s, "Personality", "personality"))
            .child(area(k, s, "Motivations", "motivations"))
            .child(area(k, s, "Knowledge", "knowledge"))
            .child(area(
                k,
                s,
                "Relationships (one per line or JSON)",
                "relationships",
            ))
            .child(area(
                k,
                s,
                "Reacts to (fact ids, lines or JSON)",
                "reacts_to",
            )),
        "enemies" => column
            .child(enemy_enum_pick(k, s, "Tier", "tier", &["—", "minion", "elite", "boss"]))
            .child(line(k, s, "HP", "hp"))
            .child(line(k, s, "AC", "ac"))
            .child(line(k, s, "To hit", "to_hit"))
            .child(line(k, s, "Damage", "damage"))
            .child(enemy_enum_pick(
                k,
                s,
                "Body shot",
                "body_shot",
                &["—", "glance", "full"],
            ))
            .child(area(k, s, "Journal", "journal"))
            .child(enemy_tag_map(s, k, "Resist (+DC)", "resist"))
            .child(enemy_tag_map(s, k, "Vuln (−DC)", "vuln"))
            .child(enemy_attack_table(s, k))
            .child(enemy_weak_points(s, k)),
        "puzzles" => column
            .child(line(k, s, "Opens with", "opens_with"))
            .child(line(k, s, "Opens with feature", "opens_with_feature"))
            .child(line(k, s, "Requires fact", "requires_fact"))
            .child(area(k, s, "Hint", "hint"))
            .child(line(k, s, "Force", "force"))
            .child(line(k, s, "Force label", "force_label"))
            .child(line(k, s, "Force ability", "force_ability"))
            .child(line(k, s, "Force tag", "force_tag"))
            .child(line(k, s, "Force DC", "force_dc"))
            .child(line(k, s, "Force partial", "force_partial"))
            .child(line(k, s, "Force success", "force_success"))
            .child(line(k, s, "Force fail", "force_fail"))
            .child(line(k, s, "Partial damage", "force_partial_damage"))
            .child(line(k, s, "Fail damage", "force_fail_damage"))
            .child(puzzle_elements(s, k, layer)),
        "tokens" => column
            .child(line(k, s, "Type", "type"))
            .child(area(k, s, "Effect", "effect"))
            .child(area(k, s, "Plays (JSON)", "plays")),
        _ => {
            let skip = ["name", "notes", "art", "id"];
            let mut col = column;
            for field in fields {
                if skip.iter().any(|k| *k == field.as_str()) {
                    continue;
                }
                let label = field.replace('_', " ");
                col = if matches!(
                    field.as_str(),
                    "text" | "summary" | "description" | "effect" | "traits" | "plays"
                ) {
                    col.child(area(k, s, &label, &field))
                } else {
                    col.child(line(k, s, &label, &field))
                };
            }
            col
        }
    };
    shell::scrolling(
        column
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        Button::new("Duplicate")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut Studio| s.duplicate_kit_entry())
                            .build(k)
                            .grow(1.0),
                    )
                    .child(shell::icon_action(
                        k,
                        &icons::TRASH,
                        "Remove template",
                        "kit-remove",
                        move |s: &mut Studio| s.remove_kit_entry(&remove_kind, &remove_id),
                    )),
            ),
    )
    .w(340.0)
    .h_full()
    .min_h(0.0)
}

pub fn kinds_rail(s: &Studio, k: &Kit, _layer: &mut Vec<El>) -> El {
    let specs = s
        .open_book_doc()
        .map(|book| book.kit.kind_specs())
        .unwrap_or_else(|| {
            RulesKit::KINDS
                .iter()
                .map(|(id, label)| crate::model::KitKindSpec {
                    id: (*id).into(),
                    label: (*label).into(),
                    editor: (*id).into(),
                    fields: Vec::new(),
                    builtin: true,
                })
                .collect()
        });
    let mut column = col()
        .w_full()
        .gap(2.0)
        .pt(8.0)
        .child(shell::prose(
            k,
            "Libraries on this ruleset. Add Spells, Species, or anything the system needs.",
        ))
        .child(kit_filter_field(k, s, "kit-filter-kinds"));
    for spec in &specs {
        if !s.kit_filter_matches(&spec.id, &spec.label) {
            continue;
        }
        let selected = s.kit && s.kit_kind == spec.id;
        let kind = spec.id.clone();
        column = column.child(
            SidebarRow::new(spec.label.as_str())
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.open_kit_kind(&kind))
                .build(k)
                .key(format!("kit-kind-{}", spec.id)),
        );
    }
    column = column
        .child(
            Button::new("Add library")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| {
                    let n = s
                        .open_book_doc()
                        .map(|book| book.kit.kind_specs().len())
                        .unwrap_or(0)
                        + 1;
                    s.add_kit_kind(&format!("library-{n}"), &format!("Library {n}"));
                })
                .build(k)
                .w_full()
                .key("kit-add-kind"),
        );
    let current = s.kit_kind.clone();
    let can_remove = s
        .open_book_doc()
        .map(|book| {
            book.kit
                .kind_specs()
                .into_iter()
                .find(|spec| spec.id == current)
                .is_some_and(|spec| !spec.builtin)
        })
        .unwrap_or(false);
    if can_remove {
        column = column
            .child(shell::kicker(k, "Custom library"))
            .child(kind_spec_label(k, s))
            .child(kind_spec_fields(k, s));
        let kind = current.clone();
        column = column.child(
            Button::new("Remove library")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.remove_kit_kind(&kind))
                .build(k)
                .w_full()
                .key("kit-remove-kind"),
        );
    }
    column
}

fn kind_spec_label(k: &Kit, s: &Studio) -> El {
    let Some(edit) = s.drafts.get("_kind.label") else {
        return shell::prose(k, "Select a custom library.");
    };
    let key = "_kind.label".to_string();
    let key_edit = key.clone();
    Field::new()
        .label("Display name")
        .control(
            TextInput::new(edit)
                .label("Display name")
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&key_edit))
                .on_change(move |s: &mut Studio, _| s.commit_kit_kind_spec())
                .build(k)
                .key("kit-kind-label"),
        )
        .build(k)
}

fn kind_spec_fields(k: &Kit, s: &Studio) -> El {
    let Some(edit) = s.drafts.get("_kind.fields") else {
        return shell::prose(k, "");
    };
    let key = "_kind.fields".to_string();
    let key_edit = key.clone();
    col()
        .w_full()
        .gap(4.0)
        .child(shell::prose(
            k,
            "Template fields (comma or newline). Used in the inspector and card binds.",
        ))
        .child(
            Field::new()
                .label("Fields")
                .control(
                    TextArea::new(edit)
                        .label("Fields")
                        .width(None)
                        .rows(4)
                        .on_edit(move |s: &mut Studio| s.draft_mut(&key_edit))
                        .on_change(move |s: &mut Studio, _| s.commit_kit_kind_spec())
                        .build(k)
                        .key("kit-kind-fields"),
                )
                .build(k),
        )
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
        .fill(shell::color("#121A24"))
        .border(1.0, shell::color("#243447"))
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

fn item_abilities(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let abilities = s
        .drafts
        .get("abilities")
        .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Abilities"))
        .child(shell::prose(
            k,
            "Each play spends dice (cost), may gate a check, and can deal damage, status, sanity, heal, journal, or extras.",
        ));
    if abilities.is_empty() {
        panel = panel.child(shell::prose(k, "No abilities yet."));
    }
    for (index, _) in abilities.iter().enumerate() {
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Ability {}", index + 1)))
                .child(ability_line(s, k, index, "Name", "name"))
                .child(ability_cost_controls(s, k, index))
                .child(ability_check_select(s, k, layer, index))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .child(ability_line(s, k, index, "DC", "check_dc").grow(1.0))
                        .child(ability_line(s, k, index, "Partial", "check_partial").grow(1.0)),
                )
                .child(ability_line(s, k, index, "Check tag", "check_tag"))
                .child(ability_line(s, k, index, "Damage", "damage"))
                .child(ability_line(s, k, index, "Status", "status"))
                .child(ability_line(s, k, index, "Status rounds", "status_rounds"))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .child(ability_line(s, k, index, "Sanity", "sanity").grow(1.0))
                        .child(ability_line(s, k, index, "Heal", "heal").grow(1.0)),
                )
                .child(ability_line(s, k, index, "Journal", "journal"))
                .child(ability_line(s, k, index, "Grant (ids)", "grant"))
                .child(ability_line(s, k, index, "Learn (fact ids)", "learn"))
                .child(shell::kicker(k, "On partial"))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .child(ability_line(s, k, index, "Damage", "partial_damage").grow(1.0))
                        .child(ability_line(s, k, index, "Status", "partial_status").grow(1.0)),
                )
                .child(ability_line(s, k, index, "Journal", "partial_journal"))
                .child(shell::kicker(k, "On fail"))
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .child(ability_line(s, k, index, "Damage", "fail_damage").grow(1.0))
                        .child(ability_line(s, k, index, "Status", "fail_status").grow(1.0)),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .child(ability_line(s, k, index, "Sanity", "fail_sanity").grow(1.0))
                        .child(ability_line(s, k, index, "Journal", "fail_journal").grow(1.0)),
                )
                .child(ability_area(s, k, index, "Extra effect (JSON)", "extra_effect"))
                .child(
                    Button::new("Remove ability")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_kit_ability(index))
                        .build(k)
                        .key(format!("ability-remove-{index}")),
                ),
        );
    }
    panel.child(
        Button::new("Add ability")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_kit_ability())
            .build(k)
            .w_full()
            .key("ability-add"),
    )
}

fn ability_line(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    nested_line(s, k, "ab", index, label, field, |s, i, f, text| {
        s.set_kit_ability_field(i, f, text);
    })
}

fn ability_cost_controls(s: &Studio, k: &Kit, index: usize) -> El {
    let attrs = s.forge_attrs();
    let current = s
        .drafts
        .get(&format!("ab.{index}.cost"))
        .map(|edit| edit.text.trim())
        .unwrap_or("");
    let picked = attrs.iter().position(|attr| current == format!("{attr}: 1"));
    let attrs_pick = attrs.clone();
    col()
        .w_full()
        .gap(6.0)
        .child(
            Field::new()
                .label("Cost die")
                .control(
                    SegmentedControl::new(&attrs, picked)
                        .label("Cost die")
                        .width(None)
                        .on_pick(move |s: &mut Studio, i, _| {
                            let Some(attr) = attrs_pick.get(i) else {
                                return;
                            };
                            let text = format!("{attr}: 1");
                            let key = format!("ab.{index}.cost");
                            s.draft_mut(&key).text = text.clone();
                            s.set_kit_ability_field(index, "cost", &text);
                        })
                        .build(k)
                        .key(format!("ab-cost-quick-{index}")),
                )
                .build(k),
        )
        .child(ability_line(
            s,
            k,
            index,
            "Cost map (Finesse:1 Brawn:1)",
            "cost",
        ))
}

fn ability_check_select(s: &Studio, k: &Kit, layer: &mut Vec<El>, index: usize) -> El {
    let mut options = vec!["—".to_string()];
    options.extend(s.forge_attrs());
    let menu = format!("pick-ab-check-{index}");
    let open = s.audio_menu == menu;
    let current = s
        .drafts
        .get(&format!("ab.{index}.check_ability"))
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let shown = if current.trim().is_empty() {
        "—".to_string()
    } else {
        current.clone()
    };
    Field::new()
        .label("Check ability")
        .control(
            Select::new(&menu, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Check ability")
                .current(Some(if shown == "—" { "—" } else { shown.as_str() }))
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
                    if s.audio_menu.starts_with("pick-ab-check-") {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    let ability = if value == "—" { "" } else { value };
                    let key = format!("ab.{index}.check_ability");
                    s.draft_mut(&key).text = ability.into();
                    s.set_kit_ability_field(index, "check_ability", ability);
                })
                .build(k, layer)
                .key(format!("ab-check-{index}")),
        )
        .build(k)
}

fn enemy_enum_pick(k: &Kit, s: &Studio, label: &str, key: &str, options: &[&str]) -> El {
    let current = s
        .drafts
        .get(key)
        .map(|edit| edit.text.trim())
        .unwrap_or("");
    let picked = options.iter().position(|opt| {
        if *opt == "—" {
            current.is_empty()
        } else {
            current == *opt
        }
    });
    let key_owned = key.to_string();
    let key_pick = key_owned.clone();
    let values: Vec<String> = options
        .iter()
        .map(|opt| {
            if *opt == "—" {
                String::new()
            } else {
                (*opt).to_string()
            }
        })
        .collect();
    let labels: Vec<&str> = options.to_vec();
    Field::new()
        .label(label)
        .control(
            SegmentedControl::new(&labels, picked)
                .label(label)
                .width(None)
                .on_pick(move |s: &mut Studio, i, _| {
                    let value = values.get(i).cloned().unwrap_or_default();
                    s.set_draft(&key_pick, &value);
                })
                .build(k)
                .key(format!("kit-enum-{key_owned}")),
        )
        .build(k)
}

fn ability_area(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    let key = format!("ab.{index}.{field}");
    let Some(edit) = s.drafts.get(&key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(3)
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
                        s.set_kit_ability_field(index, field, &text);
                    }
                })
                .build(k)
                .key(key),
        )
        .build(k)
}

fn enemy_tag_map(s: &Studio, k: &Kit, label: &str, field: &'static str) -> El {
    let key = format!("er.{field}");
    let Some(edit) = s.drafts.get(&key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(3)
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
                        s.set_kit_tag_map_field(field, &text);
                    }
                })
                .build(k)
                .key(key),
        )
        .build(k)
}

fn enemy_attack_table(s: &Studio, k: &Kit) -> El {
    let rows = s
        .drafts
        .get("attack_table")
        .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Attack table"))
        .child(shell::prose(
            k,
            "Boss bands match the sum of two d20 faces. Fill these for tier: boss.",
        ));
    if rows.is_empty() {
        panel = panel.child(shell::prose(k, "No bands — enemy uses flat damage."));
    }
    for (index, _) in rows.iter().enumerate() {
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Band {}", index + 1)))
                .child(attack_line(s, k, index, "Band (2-12)", "band"))
                .child(attack_line(s, k, index, "Name", "name"))
                .child(attack_line(s, k, index, "Damage", "damage"))
                .child(attack_line(s, k, index, "Sanity", "sanity"))
                .child(attack_line(s, k, index, "Line", "line"))
                .child(
                    Button::new("Remove band")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_kit_attack_row(index))
                        .build(k)
                        .key(format!("attack-remove-{index}")),
                ),
        );
    }
    panel.child(
        Button::new("Add attack band")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_kit_attack_row())
            .build(k)
            .w_full()
            .key("attack-add"),
    )
}

fn attack_line(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    nested_line(s, k, "at", index, label, field, |s, i, f, text| {
        s.set_kit_attack_field(i, f, text);
    })
}

fn enemy_weak_points(s: &Studio, k: &Kit) -> El {
    let rows = s
        .drafts
        .get("weak_points")
        .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Weak points"))
        .child(shell::prose(
            k,
            "Aimed marks: AC mod, extra vuln tags, optional status on hit.",
        ));
    if rows.is_empty() {
        panel = panel.child(shell::prose(k, "No marks."));
    }
    for (index, _) in rows.iter().enumerate() {
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Mark {}", index + 1)))
                .child(weak_line(s, k, index, "Id", "id"))
                .child(weak_line(s, k, index, "Name", "name"))
                .child(weak_line(s, k, index, "Hint", "hint"))
                .child(weak_line(s, k, index, "AC mod", "ac_mod"))
                .child(weak_line(s, k, index, "Vuln (pierce:2)", "vuln"))
                .child(weak_line(s, k, index, "On-hit status", "on_hit_status"))
                .child(
                    Button::new("Remove mark")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_kit_weak_point(index))
                        .build(k)
                        .key(format!("weak-remove-{index}")),
                ),
        );
    }
    panel.child(
        Button::new("Add weak point")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_kit_weak_point())
            .build(k)
            .w_full()
            .key("weak-add"),
    )
}

fn weak_line(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    nested_line(s, k, "wp", index, label, field, |s, i, f, text| {
        s.set_kit_weak_point_field(i, f, text);
    })
}

fn nested_line(
    s: &Studio,
    k: &Kit,
    prefix: &str,
    index: usize,
    label: &str,
    field: &'static str,
    on_change: impl Fn(&mut Studio, usize, &str, &str) + Clone + 'static,
) -> El {
    let key = format!("{prefix}.{index}.{field}");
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
                    let on_change = on_change.clone();
                    move |s: &mut Studio, _| {
                        let text = s
                            .drafts
                            .get(&key)
                            .map(|edit| edit.text.clone())
                            .unwrap_or_default();
                        on_change(s, index, field, &text);
                    }
                })
                .build(k)
                .key(key),
        )
        .build(k)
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

fn kit_filter_field(k: &Kit, s: &Studio, key: &str) -> El {
    Field::new()
        .label("Filter")
        .control(
            TextInput::new(&s.kit_filter)
                .label("Filter")
                .placeholder("Search libraries or templates…")
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.kit_filter)
                .build(k)
                .key(key.to_string()),
        )
        .build(k)
}

fn kit_entry_id_controls(k: &Kit, s: &Studio) -> El {
    let Some(edit) = s.drafts.get("kit-entry-id") else {
        return shell::prose(k, "Template id is missing.");
    };
    col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Template id"))
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(
                    Field::new()
                        .label("Id")
                        .control(
                            TextInput::new(edit)
                                .label("Id")
                                .width(None)
                                .on_edit(|s: &mut Studio| s.draft_mut("kit-entry-id"))
                                .build(k)
                                .key("kit-entry-id-input")
                                .grow(1.0),
                        )
                        .build(k)
                        .grow(1.0),
                )
                .child(
                    Button::new("Rename id")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.rename_kit_entry_id())
                        .build(k)
                        .key("kit-rename-id"),
                ),
        )
}

fn line(k: &Kit, s: &Studio, label: &str, key: &str) -> El {
    let Some(edit) = s.drafts.get(key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    let key_owned = key.to_string();
    let key_edit = key_owned.clone();
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .on_edit(move |s: &mut Studio| s.draft_mut(&key_edit))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k)
                .key(format!("kit-field-{key_owned}")),
        )
        .build(k)
}

fn area(k: &Kit, s: &Studio, label: &str, key: &str) -> El {
    let Some(edit) = s.drafts.get(key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    let key_owned = key.to_string();
    let key_edit = key_owned.clone();
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(4)
                .on_edit(move |s: &mut Studio| s.draft_mut(&key_edit))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k)
                .key(format!("kit-area-{key_owned}")),
        )
        .build(k)
}
