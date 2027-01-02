//! Ruleset Kit templates for Items, NPCs, Enemies, Puzzles, and Tokens.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{
    Button, ButtonVariant, Field, Kit, SegmentedControl, Select, SelectAppearance, TextArea,
    TextInput,
};

use crate::enemy_attacks;
use crate::icons;
use crate::kit_controls as kc;
use crate::model::{RulesKit, Selection, Studio};
use crate::pickers;
use crate::shell;

fn kit_records(s: &Studio, k: &Kit, kind: Option<&str>, id: Option<&str>) -> El {
    let Some(book) = s.open_book_doc() else {
        return col()
            .padding(16.0)
            .child(shell::prose(k, "Open a ruleset."));
    };
    let heading = kind.unwrap_or("Items and cards");
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(shell::kicker(k, "Records"))
        .child(crate::paper::side_title(k, heading));
    if let (Some(kind), Some(id)) = (kind, id) {
        if let Some(row) = book.kit.table(kind).get(id) {
            let name = row
                .get("name")
                .and_then(|value| value.as_str())
                .unwrap_or(id);
            panel = panel.child(shell::prose(k, name));
            if let Some(notes) = row
                .get("notes")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
            {
                panel = panel.child(shell::prose(k, notes));
            }
        }
        let test_kind = kind.to_string();
        panel = panel.child(crate::paper::command(
            k,
            "Create test action",
            "kit-test-procedure",
            true,
            true,
            move |studio| {
                studio.show_engine_procedures();
                crate::procedure_ui::add_procedure(studio);
                if test_kind == "cards" {
                    crate::procedure_ui::add_draw(studio);
                } else if test_kind == "tokens" {
                    crate::procedure_ui::add_token(studio);
                }
            },
        ));
    }
    for (kind_id, label) in RulesKit::KINDS {
        let table = book.kit.table(kind_id);
        if table.is_empty() {
            continue;
        }
        panel = panel.child(shell::kicker(k, label));
        for (entry_id, row) in table {
            let name = row
                .get("name")
                .and_then(|value| value.as_str())
                .filter(|text| !text.is_empty())
                .unwrap_or(entry_id);
            let on = kind == Some(*kind_id) && id == Some(entry_id.as_str());
            let pick_kind = (*kind_id).to_string();
            let pick_id = entry_id.clone();
            panel = panel.child(crate::paper::side_button(
                k,
                name,
                format!("kit-side-{kind_id}-{entry_id}"),
                on,
                move |studio| {
                    studio.select_kit_entry(&pick_kind, &pick_id);
                    studio.inspector.set_open(true);
                },
            ));
        }
    }
    if kind.is_none() {
        panel = panel.padding(16.0);
    }
    panel
}

pub fn inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Selection::KitEntry { kind, id } = &s.selection else {
        return kit_records(s, k, None, None);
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
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .padding(16.0)
        .child(kit_records(s, k, Some(kind.as_str()), Some(id.as_str())))
        .child(shell::stack_title(k, &id))
        .child(kit_entry_id_controls(k, s))
        .child(line(k, s, "Name", "name"))
        .child(kit_art(s, k, layer))
        .child(area(k, s, "Notes", "notes"));
    let tags = s.damage_tag_choices();
    column = match editor.as_str() {
        "items" if storyteller_book(s) => column
            .child(kc::choice(k, layer, s, "Kind", "kind", &with_none(ITEM_KINDS), kc::top("kind")))
            .child(shell::kicker(k, "When picked up"))
            .child(effect_fields(s, k, layer))
            .child(storyteller_item_abilities(s, k))
            .child(area(k, s, "Text", "text")),
        "items" => column
            .child(kc::choice(k, layer, s, "Kind", "kind", &with_none(ITEM_KINDS), kc::top("kind")))
            .child(kc::num(k, s, "Light", "light", 0..=2, kc::top("light")))
            .child(crate::inspect::starts_lit(k, s))
            .child(crate::inspect::kindles_toggle(k, s))
            .child(shell::kicker(k, "When picked up"))
            .child(effect_fields(s, k, layer))
            .child(item_abilities(s, k, layer))
            .child(area(k, s, "Text", "text")),
        "npcs" => column
            .child(area(k, s, "Personality", "personality"))
            .child(area(k, s, "Motivations", "motivations"))
            .child(kc::list(k, layer, s, "Knowledge", "knowledge", None, "\n", kc::top("knowledge")))
            .child(kc::list(
                k, layer, s, "Relationships", "relationships", None, "\n", kc::top("relationships"),
            ))
            .child(kc::list(
                k, layer, s, "Reacts to (fact ids)", "reacts_to", None, "\n", kc::top("reacts_to"),
            )),
        "enemies" if storyteller_book(s) => column
            .child(enemy_enum_pick(k, s, "Tier", "tier", &["—", "minion", "elite", "boss"]))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(kc::num(k, s, "HP", "hp", 1..=999, kc::top("hp")))
                    .child(kc::num(k, s, "Pool", "pool", 0..=30, kc::top("pool")))
                    .child(kc::num(k, s, "Soak", "soak", 0..=15, kc::top("soak"))),
            )
            .child(shell::prose(
                k,
                "A blow rolls the pool as d10s against the engine difficulty. Soak dice cancel successes. What remains is damage.",
            ))
            .child(area(k, s, "Journal", "journal")),
        "enemies" => column
            .child(enemy_enum_pick(k, s, "Tier", "tier", &["—", "minion", "elite", "boss"]))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(kc::num(k, s, "HP", "hp", 1..=999, kc::top("hp")))
                    .child(kc::num(k, s, "AC", "ac", 0..=30, kc::top("ac")))
                    .child(kc::num(k, s, "To hit", "to_hit", -10..=20, kc::top("to_hit"))),
            )
            .child(kc::dice(k, layer, s, "Damage", "damage", kc::top("damage")))
            .child(enemy_attacks::editor(
                s,
                k,
                layer,
                "kit",
                &enemy_attacks::kit_enemy(s),
                enemy_attacks::kit_edit(),
            ))
            .child(enemy_enum_pick(
                k,
                s,
                "Body shot",
                "body_shot",
                &["—", "glance", "full"],
            ))
            .child(area(k, s, "Journal", "journal"))
            .child(kc::pairs(
                k, layer, s, "Resists (raises the DC)", "er.resist", &tags, false, 1..=9,
                kc::set_fn(|s, t| s.set_kit_tag_map_field("resist", t)),
            ))
            .child(kc::pairs(
                k, layer, s, "Weak to (lowers the DC)", "er.vuln", &tags, false, 1..=9,
                kc::set_fn(|s, t| s.set_kit_tag_map_field("vuln", t)),
            ))
            .child(enemy_attack_table(s, k, layer))
            .child(enemy_weak_points(s, k, layer)),
        "puzzles" => puzzle_fields(column, s, k, layer, &tags),
        "tokens" => column
            .child(line(k, s, "Card label", "type"))
            .child(area(k, s, "Effect", "effect"))
            .child(token_plays(s, k)),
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
        column.child(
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
        .child(col().h(8.0))
        .child(kit_filter_field(k, s, "kit-filter-kinds"))
        .child(col().h(6.0));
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
    column = column.child(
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
        .child(shell::prose(
            k,
            "Pick from Assets art, portraits, or icons.",
        ))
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

fn storyteller_book(s: &Studio) -> bool {
    s.open_book_doc()
        .is_some_and(|book| book.older_family() == "storyteller")
}

fn storyteller_item_abilities(s: &Studio, k: &Kit) -> El {
    let abilities = s
        .drafts
        .get("abilities")
        .and_then(|edit| serde_json::from_str::<serde_json::Value>(&edit.text).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let diff = s
        .open_book_doc()
        .and_then(|book| book.mechanics.get("difficulty"))
        .and_then(|v| v.as_i64())
        .unwrap_or(6);
    let mut panel = col().w_full().gap(8.0).child(shell::kicker(k, "Abilities")).child(shell::prose(
        k,
        &format!(
            "Each play is an attribute plus an ability. The engine's difficulty is {diff}. Ones, botches, and the health penalty apply."
        ),
    ));
    let attrs = s.design_attrs();
    let abilities_named = s.design_abilities();
    for (index, row) in abilities.iter().enumerate() {
        let written = row
            .get("check")
            .and_then(|v| v.get("ability"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let (attr, ability) = written.split_once('+').unwrap_or((written, ""));
        let attr_options: Vec<(String, String)> =
            attrs.iter().map(|a| (a.clone(), a.clone())).collect();
        let ability_options: Vec<(String, String)> = abilities_named
            .iter()
            .map(|a| (a.clone(), a.clone()))
            .collect();
        let attr_now = attr.to_string();
        let ability_now = ability.to_string();
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Ability {}", index + 1)))
                .child(ability_line(s, k, index, "Label", "label"))
                .child(ability_line(s, k, index, "Id", "name"))
                .child(pickers::choice_chips(
                    k,
                    "Attribute",
                    &format!("ab-attr-{index}"),
                    &attr_options,
                    &[attr_now.clone()],
                    move |s, picked| {
                        let ability = s
                            .kit_abilities()
                            .get(index)
                            .and_then(|row| row.get("check"))
                            .and_then(|v| v.get("ability"))
                            .and_then(|v| v.as_str())
                            .and_then(|text| text.split_once('+'))
                            .map(|(_, ability)| ability.to_string())
                            .unwrap_or_default();
                        s.set_kit_ability_field(
                            index,
                            "check_ability",
                            &format!("{picked}+{ability}"),
                        );
                    },
                ))
                .child(pickers::choice_chips(
                    k,
                    "Ability",
                    &format!("ab-skill-{index}"),
                    &ability_options,
                    &[ability_now],
                    move |s, picked| {
                        let attr = s
                            .kit_abilities()
                            .get(index)
                            .and_then(|row| row.get("check"))
                            .and_then(|v| v.get("ability"))
                            .and_then(|v| v.as_str())
                            .and_then(|text| text.split_once('+'))
                            .map(|(attr, _)| attr.to_string())
                            .unwrap_or_else(|| attr_now.clone());
                        s.set_kit_ability_field(
                            index,
                            "check_ability",
                            &format!("{attr}+{picked}"),
                        );
                    },
                ))
                .child(kc::num(
                    k,
                    s,
                    "Difficulty override",
                    &format!("ab.{index}.check_dc"),
                    2..=10,
                    kc::set_fn(move |s, t| s.set_kit_ability_field(index, "check_dc", t)),
                ))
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
    let attr_options: Vec<(String, String)> = s
        .design_attrs()
        .into_iter()
        .map(|a| (a.clone(), a))
        .collect();
    let tag_options = with_none_pairs(s.damage_tag_choices());
    let status_options = s.status_choices();
    let item_options = s.kit_item_choices();
    for (index, _) in abilities.iter().enumerate() {
        let af =
            |field: &'static str| kc::set_fn(move |s, t| s.set_kit_ability_field(index, field, t));
        let key = |field: &str| format!("ab.{index}.{field}");
        let numbers = |a: El, b: El| row().w_full().gap(8.0).flex_wrap().child(a).child(b);
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Ability {}", index + 1)))
                .child(ability_line(s, k, index, "Label", "label"))
                .child(ability_line(s, k, index, "Id", "name"))
                .child(kc::pairs(
                    k,
                    layer,
                    s,
                    "Cost (dice spent)",
                    &key("cost"),
                    &attr_options,
                    true,
                    0..=6,
                    af("cost"),
                ))
                .child(ability_check_select(s, k, layer, index))
                .child(numbers(
                    kc::num(k, s, "DC", &key("check_dc"), 1..=40, af("check_dc")),
                    kc::num(
                        k,
                        s,
                        "Partial",
                        &key("check_partial"),
                        1..=40,
                        af("check_partial"),
                    ),
                ))
                .child(kc::choice(
                    k,
                    layer,
                    s,
                    "Check tag",
                    &key("check_tag"),
                    &tag_options,
                    af("check_tag"),
                ))
                .child(kc::dice(
                    k,
                    layer,
                    s,
                    "Damage",
                    &key("damage"),
                    af("damage"),
                ))
                .child(kc::choice(
                    k,
                    layer,
                    s,
                    "Status",
                    &key("status"),
                    &status_options,
                    af("status"),
                ))
                .child(numbers(
                    kc::num(
                        k,
                        s,
                        "Status rounds",
                        &key("status_rounds"),
                        1..=9,
                        af("status_rounds"),
                    ),
                    kc::num(k, s, "Sanity", &key("sanity"), -9..=9, af("sanity")),
                ))
                .child(kc::num(k, s, "Heal", &key("heal"), 0..=99, af("heal")))
                .child(ability_line(s, k, index, "Condition", "condition"))
                .child(ability_line(s, k, index, "Journal", "journal"))
                .child(kc::list(
                    k,
                    layer,
                    s,
                    "Grants items",
                    &key("grant"),
                    Some(&item_options[..]),
                    ",",
                    af("grant"),
                ))
                .child(kc::list(
                    k,
                    layer,
                    s,
                    "Teaches facts (ids)",
                    &key("learn"),
                    None,
                    ",",
                    af("learn"),
                ))
                .child(shell::kicker(k, "On partial"))
                .child(kc::dice(
                    k,
                    layer,
                    s,
                    "Damage",
                    &key("partial_damage"),
                    af("partial_damage"),
                ))
                .child(kc::choice(
                    k,
                    layer,
                    s,
                    "Status",
                    &key("partial_status"),
                    &status_options,
                    af("partial_status"),
                ))
                .child(ability_line(s, k, index, "Journal", "partial_journal"))
                .child(shell::kicker(k, "On fail"))
                .child(kc::dice(
                    k,
                    layer,
                    s,
                    "Damage",
                    &key("fail_damage"),
                    af("fail_damage"),
                ))
                .child(numbers(
                    kc::choice(
                        k,
                        layer,
                        s,
                        "Status",
                        &key("fail_status"),
                        &status_options,
                        af("fail_status"),
                    ),
                    kc::num(
                        k,
                        s,
                        "Sanity",
                        &key("fail_sanity"),
                        -9..=9,
                        af("fail_sanity"),
                    ),
                ))
                .child(ability_line(s, k, index, "Journal", "fail_journal"))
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

fn ability_check_select(s: &Studio, k: &Kit, layer: &mut Vec<El>, index: usize) -> El {
    let mut options = vec!["—".to_string()];
    options.extend(s.design_attrs());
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
        .control(crate::pickers::keyed(
            format!("ab-check-{index}"),
            Select::new(&menu, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Check ability")
                .current(Some(if shown == "—" {
                    "—"
                } else {
                    shown.as_str()
                }))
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
                .build(k, layer),
        ))
        .build(k)
}

fn enemy_enum_pick(k: &Kit, s: &Studio, label: &str, key: &str, options: &[&str]) -> El {
    let current = s.drafts.get(key).map(|edit| edit.text.trim()).unwrap_or("");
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

fn enemy_attack_table(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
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
                .child(attack_band(s, k, index))
                .child(attack_line(s, k, index, "Name", "name"))
                .child(kc::dice(
                    k,
                    layer,
                    s,
                    "Damage",
                    &format!("at.{index}.damage"),
                    kc::set_fn(move |s, t| s.set_kit_attack_field(index, "damage", t)),
                ))
                .child(kc::num(
                    k,
                    s,
                    "Sanity",
                    &format!("at.{index}.sanity"),
                    -9..=9,
                    kc::set_fn(move |s, t| s.set_kit_attack_field(index, "sanity", t)),
                ))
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

/// An attack band is a roll or a span of rolls on two d20 faces added together: "7", "10-12".
fn attack_band(s: &Studio, k: &Kit, index: usize) -> El {
    let key = format!("at.{index}.band");
    let Some(raw) = s.drafts.get(&key).map(|edit| edit.text.clone()) else {
        return text("Band is missing").font(k.ty.small);
    };
    let (low, high) = match raw.trim().split_once('-') {
        Some((a, b)) => (a.trim().parse::<i64>().ok(), b.trim().parse::<i64>().ok()),
        None => {
            let one = raw.trim().parse::<i64>().ok();
            (one, one)
        }
    };
    let compose = |low: i64, high: i64| {
        if low == high {
            low.to_string()
        } else {
            format!("{low}-{high}")
        }
    };
    let (key_low, key_high) = (key.clone(), key.clone());
    let write_band = move |s: &mut Studio, key: &str, text: String| {
        s.drafts.insert(key.to_string(), rune::TextEdit::new(&text));
        s.set_kit_attack_field(index, "band", &text);
    };
    let write_low = write_band.clone();
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(pickers::number_opt(
            k,
            s,
            &format!("kit:{key}.low"),
            "Band from",
            low,
            2..=12,
            false,
            move |s, picked| {
                let from = picked.unwrap_or(2);
                write_low(s, &key_low, compose(from, high.unwrap_or(from).max(from)));
            },
        ))
        .child(pickers::number_opt(
            k,
            s,
            &format!("kit:{key}.high"),
            "to",
            high,
            2..=12,
            false,
            move |s, picked| {
                let to = picked.unwrap_or(12);
                write_band(s, &key_high, compose(low.unwrap_or(to).min(to), to));
            },
        ))
}

fn attack_line(s: &Studio, k: &Kit, index: usize, label: &str, field: &'static str) -> El {
    nested_line(s, k, "at", index, label, field, |s, i, f, text| {
        s.set_kit_attack_field(i, f, text);
    })
}

fn enemy_weak_points(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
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
                .child(kc::num(
                    k,
                    s,
                    "AC change",
                    &format!("wp.{index}.ac_mod"),
                    -10..=10,
                    kc::set_fn(move |s, t| s.set_kit_weak_point_field(index, "ac_mod", t)),
                ))
                .child(kc::pairs(
                    k,
                    layer,
                    s,
                    "Weak to",
                    &format!("wp.{index}.vuln"),
                    &s.damage_tag_choices(),
                    false,
                    1..=9,
                    kc::set_fn(move |s, t| s.set_kit_weak_point_field(index, "vuln", t)),
                ))
                .child(kc::choice(
                    k,
                    layer,
                    s,
                    "Status on hit",
                    &format!("wp.{index}.on_hit_status"),
                    &s.status_choices(),
                    kc::set_fn(move |s, t| s.set_kit_weak_point_field(index, "on_hit_status", t)),
                ))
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
                .child(crate::pickers::keyed(
                    format!("puzzle-kind-{index}"),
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
                        .build(k, layer),
                ))
                .child(puzzle_detail(s, k, layer, index, kind))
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

const ITEM_KINDS: &[&str] = &[
    "weapon",
    "tool",
    "key",
    "clue",
    "document",
    "armor",
    "consumable",
    "light",
    "improvised",
    "generic",
];

fn with_none(values: &[&str]) -> Vec<(String, String)> {
    std::iter::once((String::new(), "None".to_string()))
        .chain(values.iter().map(|v| {
            let mut chars = v.chars();
            let label = chars
                .next()
                .map(|c| c.to_uppercase().collect::<String>() + chars.as_str())
                .unwrap_or_default();
            ((*v).to_string(), label)
        }))
        .collect()
}

fn with_none_pairs(rows: Vec<(String, String)>) -> Vec<(String, String)> {
    std::iter::once((String::new(), "None".to_string()))
        .chain(rows)
        .collect()
}

/// An item's pickup effect: what happens to whoever picks it up.
fn effect_fields(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let fx = |field: &'static str| kc::set_fn(move |s, t| s.set_kit_effect_field(field, t));
    let status = s.status_choices();
    let items = s.kit_item_choices();
    col()
        .w_full()
        .gap(6.0)
        .child(kc::dice(k, layer, s, "Damage", "fx.damage", fx("damage")))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(kc::num(k, s, "Heal", "fx.heal", 0..=99, fx("heal")))
                .child(kc::num(k, s, "Sanity", "fx.sanity", -9..=9, fx("sanity"))),
        )
        .child(kc::choice(
            k,
            layer,
            s,
            "Status",
            "fx.status",
            &status,
            fx("status"),
        ))
        .child(kc::num(
            k,
            s,
            "Status rounds",
            "fx.status_rounds",
            1..=9,
            fx("status_rounds"),
        ))
        .child(line_with(k, s, "Journal line", "fx.journal", fx("journal")))
        .child(kc::list(
            k,
            layer,
            s,
            "Grants items",
            "fx.grant",
            Some(&items[..]),
            ",",
            fx("grant"),
        ))
        .child(kc::list(
            k,
            layer,
            s,
            "Teaches facts (ids)",
            "fx.learn",
            None,
            ",",
            fx("learn"),
        ))
}

/// A one-line text box over a draft, committed through `set`.
fn line_with(k: &Kit, s: &Studio, label: &str, key: &str, set: kc::Set) -> El {
    let Some(edit) = s.drafts.get(key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    let key_edit = key.to_string();
    let key_read = key.to_string();
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&key_edit))
                .on_change(move |s: &mut Studio, _| {
                    let value = s
                        .drafts
                        .get(&key_read)
                        .map(|edit| edit.text.clone())
                        .unwrap_or_default();
                    set(s, &value);
                })
                .build(k)
                .key(format!("kit-field-{key}")),
        )
        .build(k)
}

fn puzzle_fields(
    column: El,
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    tags: &[(String, String)],
) -> El {
    let attrs: Vec<(String, String)> = s
        .design_attrs()
        .into_iter()
        .map(|a| (a.clone(), a))
        .collect();
    let attrs = with_none_pairs(attrs);
    let tags = with_none_pairs(tags.to_vec());
    let items = with_none_pairs(s.kit_item_choices());
    let forced = s
        .drafts
        .get("force")
        .is_some_and(|edit| matches!(edit.text.trim(), "true" | "1" | "yes" | "on"));
    let mut column = column
        .child(kc::choice(
            k,
            layer,
            s,
            "Opens with item",
            "opens_with",
            &items,
            kc::top("opens_with"),
        ))
        .child(line(
            k,
            s,
            "Opens with feature (scenario feature id)",
            "opens_with_feature",
        ))
        .child(line(
            k,
            s,
            "Requires fact (scenario fact id)",
            "requires_fact",
        ))
        .child(area(k, s, "Hint", "hint"))
        .child(kc::flag(k, s, "Can be forced", "force", kc::top("force")));
    if forced {
        column = column
            .child(line(k, s, "Force label", "force_label"))
            .child(kc::choice(
                k,
                layer,
                s,
                "Force ability",
                "force_ability",
                &attrs,
                kc::top("force_ability"),
            ))
            .child(kc::choice(
                k,
                layer,
                s,
                "Force tag",
                "force_tag",
                &tags,
                kc::top("force_tag"),
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(kc::num(
                        k,
                        s,
                        "Force DC",
                        "force_dc",
                        1..=40,
                        kc::top("force_dc"),
                    ))
                    .child(kc::num(
                        k,
                        s,
                        "Partial at",
                        "force_partial",
                        1..=40,
                        kc::top("force_partial"),
                    )),
            )
            .child(area(k, s, "On success", "force_success"))
            .child(area(k, s, "On fail", "force_fail"))
            .child(kc::dice(
                k,
                layer,
                s,
                "Partial damage",
                "force_partial_damage",
                kc::top("force_partial_damage"),
            ))
            .child(kc::dice(
                k,
                layer,
                s,
                "Fail damage",
                "force_fail_damage",
                kc::top("force_fail_damage"),
            ));
    }
    column.child(puzzle_elements(s, k, layer))
}

/// What a puzzle step asks for, by kind: an ability and a DC, an item, or plain words.
fn puzzle_detail(s: &Studio, k: &Kit, layer: &mut Vec<El>, index: usize, kind: &str) -> El {
    let key = format!("pe.{index}.detail");
    let set = kc::set_fn(move |s, t| s.set_kit_puzzle_element_field(index, "detail", t));
    match kind {
        "item" => {
            let items = with_none_pairs(s.kit_item_choices());
            kc::choice(k, layer, s, "Item", &key, &items, set)
        }
        "check" => {
            let raw = s
                .drafts
                .get(&key)
                .map(|edit| edit.text.clone())
                .unwrap_or_default();
            let (ability, dc) = match raw.split_once(" DC ") {
                Some((a, d)) => (a.trim().to_string(), d.trim().parse::<i64>().ok()),
                None => (raw.trim().to_string(), None),
            };
            let attrs = with_none_pairs(
                s.design_attrs()
                    .into_iter()
                    .map(|a| (a.clone(), a))
                    .collect(),
            );
            let compose = |ability: &str, dc: Option<i64>| match (ability.is_empty(), dc) {
                (true, _) => String::new(),
                (false, Some(n)) => format!("{ability} DC {n}"),
                (false, None) => ability.to_string(),
            };
            let (key_a, key_d) = (key.clone(), key.clone());
            let (set_a, set_d) = (set.clone(), set);
            let (ability_pick, ability_num) = (ability.clone(), ability.clone());
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(pickers::select(
                    k,
                    layer,
                    s,
                    &format!("kit-pick-pe-{index}-ability"),
                    "Ability",
                    &attrs,
                    &ability_pick,
                    move |s, value| {
                        let text = compose(value, dc);
                        s.drafts.insert(key_a.clone(), rune::TextEdit::new(&text));
                        set_a(s, &text);
                    },
                ))
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("kit:{key}.dc"),
                    "DC",
                    dc,
                    1..=40,
                    true,
                    move |s, picked| {
                        let text = compose(&ability_num, picked);
                        s.drafts.insert(key_d.clone(), rune::TextEdit::new(&text));
                        set_d(s, &text);
                    },
                ))
        }
        _ => {
            let label = match kind {
                "speak" => "Phrase",
                "examine" => "What to find",
                _ => "Detail",
            };
            line_with(k, s, label, &key, set)
        }
    }
}

fn blank_kit_play(s: &Studio, k: &Kit, index: usize) -> El {
    let resources = crate::procedure_ui::resource_choices(s);
    let row = s
        .kit_plays()
        .get(index)
        .cloned()
        .unwrap_or(serde_json::json!({}));
    let chosen = row
        .pointer("/cost/resource")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let amount = row
        .pointer("/cost/amount")
        .and_then(|value| value.as_i64())
        .unwrap_or(0);
    let operation = row
        .pointer("/effect/operation")
        .and_then(|value| value.as_str())
        .unwrap_or("")
        .to_string();
    let mut cost = col()
        .w_full()
        .gap(6.0)
        .key(format!("kit-play-{index}-cost"));
    cost = cost.child(shell::kicker(k, "Cost"));
    if resources.is_empty() {
        cost = cost.child(
            shell::prose(
                k,
                "Add a resource in Numbers before this play can spend one.",
            )
            .key(format!("kit-play-{index}-cost-needs-resource")),
        );
    } else {
        let mut choices = row_wrap();
        for (id, label) in &resources {
            let on = chosen == *id;
            let pick = id.clone();
            let keep = amount.max(1);
            choices = choices.child(
                Button::new(label.clone())
                    .variant(if on {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |studio: &mut Studio| {
                        studio.set_kit_play_spend(index, &pick, keep)
                    })
                    .build(k)
                    .key(format!("kit-play-{index}-cost-{id}")),
            );
        }
        cost = cost.child(choices);
        let mut amounts = row_wrap();
        for n in 1i64..=6 {
            let on = amount == n;
            let resource = chosen.clone();
            amounts = amounts.child(
                Button::new(n.to_string())
                    .variant(if on {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |studio: &mut Studio| {
                        if resource.is_empty() {
                            studio.status = "Choose the resource this costs.".into();
                            return;
                        }
                        studio.set_kit_play_spend(index, &resource, n);
                    })
                    .build(k)
                    .key(format!("kit-play-{index}-amount-{n}")),
            );
        }
        cost = cost.child(amounts);
    }
    let mut effects = row_wrap();
    for op in crate::procedure_ui::catalogued_operations() {
        let on = operation == *op;
        let pick = (*op).to_string();
        effects = effects.child(
            Button::new(*op)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| studio.set_kit_play_operation(index, &pick))
                .build(k)
                .key(format!("kit-play-{index}-effect-{op}")),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(cost)
        .child(shell::kicker(k, "Effect"))
        .child(effects)
}

fn row_wrap() -> El {
    row().w_full().gap(6.0).flex_wrap()
}

fn token_plays(s: &Studio, k: &Kit) -> El {
    let mut count = 0;
    while s.drafts.contains_key(&format!("pl.{count}.name")) {
        count += 1;
    }
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Plays"))
        .child(shell::prose(
            k,
            "What the holder can do with this token: a name, what it costs, what it does.",
        ));
    if count == 0 {
        panel = panel.child(shell::prose(k, "No plays yet."));
    }
    for index in 0..count {
        let play =
            |field: &'static str| kc::set_fn(move |s, t| s.set_kit_play_field(index, field, t));
        panel = panel.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .radius(4.0)
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, &format!("Play {}", index + 1)))
                .child(line_with(
                    k,
                    s,
                    "Name",
                    &format!("pl.{index}.name"),
                    play("name"),
                ))
                .child(if s.blank_authoring() {
                    blank_kit_play(s, k, index)
                } else if s.kit_play_is_versioned(index) {
                    line_with(
                        k,
                        s,
                        "Target",
                        &format!("pl.{index}.target"),
                        play("target"),
                    )
                } else {
                    col()
                        .w_full()
                        .gap(6.0)
                        .child(line_with(
                            k,
                            s,
                            "Cost",
                            &format!("pl.{index}.cost"),
                            play("cost"),
                        ))
                        .child(line_with(
                            k,
                            s,
                            "Effect",
                            &format!("pl.{index}.effect"),
                            play("effect"),
                        ))
                })
                .child(
                    Button::new("Remove play")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.remove_kit_play(index))
                        .build(k)
                        .key(format!("play-remove-{index}")),
                ),
        );
    }
    panel.child(
        Button::new("Add play")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.add_kit_play())
            .build(k)
            .w_full()
            .key("play-add"),
    )
}
