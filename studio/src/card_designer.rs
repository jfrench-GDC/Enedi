//! Kit card face designer — layout slots on a physical-looking card for items,
//! enemies, abilities, and other kit kinds.

use rune::{El, Family, TextStyle, col, el, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{
    Button, ButtonVariant, Field, Kit, SegmentedControl, Select, SelectAppearance, TextInput,
};

use crate::model::{
    CardFace, CardSlot, Selection, Studio, card_slot_bind_options, card_slot_catalog,
};
use crate::shell;

const CARD_SCALE: f32 = 1.15;

pub fn workspace(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(book) = s.open_book_doc() else {
        return col().child(shell::prose(k, "Open a ruleset."));
    };
    let kind = s.kit_kind.as_str();
    let face = book
        .kit
        .face_for(kind)
        .cloned()
        .unwrap_or_else(|| crate::model::default_card_face(kind));
    let sample = match &s.selection {
        Selection::KitEntry { kind: sk, id } if sk == kind => book.kit.table(kind).get(id),
        _ => None,
    };
    let title = book.kit.kind_label(kind);

    let mut page = col()
        .key(format!("card-face-{}-{}", book.id, kind))
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .items_center()
                .child(shell::stack_title(k, &format!("{title} card")).grow(1.0).min_w(0.0))
                .child(
                    Button::new("Reset layout")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.reset_card_face())
                        .build(k)
                        .key("card-face-reset"),
                ),
        )
        .child(shell::prose(
            k,
            "Design how this ruleset’s cards look. Drag regions with the nudge controls; bind each region to a template field. The preview uses the selected template.",
        ));

    page = page.child(
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(16.0)
            .child(template_strip(s, k, kind).w(180.0))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .min_h(0.0)
                    .center()
                    .child(card_canvas(s, k, &face, sample)),
            )
            .child(slot_tools(s, k, layer, &face).w(220.0)),
    );
    shell::scrolling(page)
}

fn template_strip(s: &Studio, k: &Kit, kind: &str) -> El {
    let title = s
        .open_book_doc()
        .map(|book| book.kit.kind_label(kind))
        .unwrap_or_else(|| "Templates".into());
    let mut list = col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(shell::kicker(k, &title).grow(1.0).min_w(0.0))
                .child(shell::icon_action(
                    k,
                    shell::plus_mark(),
                    format!("Add {title}"),
                    "kit-add-card",
                    |s: &mut Studio| s.add_kit_entry(),
                )),
        )
        .child(kit_template_filter(k, s));
    let Some(book) = s.open_book_doc() else {
        return list;
    };
    let table = book.kit.table(kind);
    let mut shown = 0usize;
    for (id, row) in table {
        let name = row
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id.as_str());
        if !s.kit_filter_matches(id, name) {
            continue;
        }
        shown += 1;
        let selected = matches!(
            &s.selection,
            Selection::KitEntry { kind: sk, id: i } if sk == kind && i == id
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
                .key(format!("card-tpl-{kind}-{id}")),
        );
    }
    if table.is_empty() {
        list = list.child(shell::prose(
            k,
            "No templates yet. Add one to preview real data on the card.",
        ));
    } else if shown == 0 {
        list = list.child(shell::prose(k, "No templates match this filter."));
    }
    list
}

fn kit_template_filter(k: &Kit, s: &Studio) -> El {
    Field::new()
        .label("Filter")
        .control(
            TextInput::new(&s.kit_filter)
                .label("Filter")
                .placeholder("Search templates…")
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.kit_filter)
                .build(k)
                .key("kit-filter-templates"),
        )
        .build(k)
}

fn slot_tools(s: &Studio, k: &Kit, layer: &mut Vec<El>, face: &CardFace) -> El {
    let kind_fields = s
        .open_book_doc()
        .map(|book| book.kit.kind_fields(s.kit_kind.as_str()))
        .unwrap_or_default();
    let mut col_ = col().w_full().gap(8.0).child(shell::kicker(k, "Slots"));
    let placed: Vec<&str> = face.slots.iter().map(|slot| slot.id.as_str()).collect();
    let available: Vec<(&'static str, String)> = card_slot_catalog()
        .into_iter()
        .filter(|(id, _, _, _, _)| !placed.contains(id))
        .map(|(id, label, _, _, _)| (id, label.to_string()))
        .collect();
    if !available.is_empty() {
        let labels: Vec<String> = available.iter().map(|(_, label)| label.clone()).collect();
        let ids: Vec<&'static str> = available.iter().map(|(id, _)| *id).collect();
        col_ = col_.child(
            SegmentedControl::new(&labels, None)
                .label("Add slot")
                .width(None)
                .on_pick(move |s: &mut Studio, i, _| {
                    if let Some(id) = ids.get(i) {
                        s.add_card_slot(id);
                    }
                })
                .build(k)
                .key("card-add-slot"),
        );
    }
    for slot in &face.slots {
        let on = s.card_slot.as_deref() == Some(slot.id.as_str());
        let id = slot.id.clone();
        col_ = col_.child(
            Button::new(format!("{} · {}", slot.label, slot.bind))
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.select_card_slot(&id))
                .build(k)
                .w_full()
                .key(format!("card-slot-pick-{}", slot.id)),
        );
    }
    if let Some(slot_id) = s.card_slot.as_ref() {
        if let Some(slot) = face.slots.iter().find(|slot| slot.id == *slot_id) {
            col_ = col_
                .child(shell::kicker(k, "Selected"))
                .child(shell::prose(k, &format!("{} → {}", slot.label, slot.bind)))
                .child(bind_picker(s, k, layer, &kind_fields, slot))
                .child(
                    row()
                        .gap(6.0)
                        .child(nudge(k, "←", -0.02, 0.0, 0.0, 0.0))
                        .child(nudge(k, "→", 0.02, 0.0, 0.0, 0.0))
                        .child(nudge(k, "↑", 0.0, -0.02, 0.0, 0.0))
                        .child(nudge(k, "↓", 0.0, 0.02, 0.0, 0.0)),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(nudge(k, "W+", 0.0, 0.0, 0.04, 0.0))
                        .child(nudge(k, "W−", 0.0, 0.0, -0.04, 0.0))
                        .child(nudge(k, "H+", 0.0, 0.0, 0.0, 0.03))
                        .child(nudge(k, "H−", 0.0, 0.0, 0.0, -0.03)),
                )
                .child(
                    Button::new("Remove slot")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.remove_card_slot())
                        .build(k)
                        .w_full()
                        .key("card-slot-remove"),
                );
        }
    } else {
        col_ = col_.child(shell::prose(k, "Select a slot on the card or in the list."));
    }
    col_
}

fn bind_picker(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    kind_fields: &[String],
    slot: &CardSlot,
) -> El {
    let pairs = card_slot_bind_options(kind_fields);
    let labels: Vec<String> = pairs
        .iter()
        .map(|(label, bind)| {
            if label == bind {
                bind.clone()
            } else {
                format!("{label} ({bind})")
            }
        })
        .collect();
    let binds: Vec<String> = pairs.into_iter().map(|(_, bind)| bind).collect();
    let menu = format!("card-bind-{}", slot.id);
    let open = s.audio_menu == menu;
    let shown = if slot.bind.is_empty() {
        "Pick bind".to_string()
    } else {
        labels
            .iter()
            .zip(binds.iter())
            .find(|(_, bind)| *bind == &slot.bind)
            .map(|(label, _)| label.clone())
            .unwrap_or_else(|| slot.bind.clone())
    };
    let pick = binds.clone();
    let labels_pick = labels.clone();
    Select::new(&menu, &labels)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("Bind")
        .placeholder("Pick bind")
        .current(Some(shown.as_str()))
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
        .on_close({
            let menu = menu.clone();
            move |s: &mut Studio| {
                if s.audio_menu == menu {
                    s.audio_menu.clear();
                }
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            s.audio_menu.clear();
            let Some(i) = labels_pick.iter().position(|label| label == value) else {
                return;
            };
            if let Some(bind) = pick.get(i) {
                s.set_card_slot_bind(bind);
            }
        })
        .build(k, layer)
}

fn nudge(k: &Kit, label: &str, dx: f32, dy: f32, dw: f32, dh: f32) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| s.nudge_card_slot(dx, dy, dw, dh))
        .build(k)
        .key(format!("card-nudge-{label}"))
}

fn card_canvas(s: &Studio, k: &Kit, face: &CardFace, sample: Option<&serde_json::Value>) -> El {
    let cw = face.w * CARD_SCALE;
    let ch = face.h * CARD_SCALE;
    let mut card = el()
        .key(format!("card-canvas-{}", face.id))
        .size(cw, ch)
        .radius(14.0)
        .fill(shell::bone())
        .border(2.0, shell::brass().alpha(0.55))
        .clip_soft(0.0);
    // subtle inner plate
    card = card.child(
        el()
            .pin(Some(6.0), Some(6.0), Some(6.0), Some(6.0))
            .radius(10.0)
            .fill(shell::bone_2())
            .border(1.0, shell::ink().alpha(0.08))
            .a11y_hidden(),
    );
    for slot in &face.slots {
        let selected = s.card_slot.as_deref() == Some(slot.id.as_str());
        let left = slot.x * cw;
        let top = slot.y * ch;
        let right = (1.0 - slot.x - slot.w).max(0.0) * cw;
        let bottom = (1.0 - slot.y - slot.h).max(0.0) * ch;
        let value = bind_value(sample, &slot.bind);
        let id = slot.id.clone();
        let mut region = col()
            .pin(Some(left), Some(top), Some(right), Some(bottom))
            .gap(2.0)
            .padding(6.0)
            .radius(6.0)
            .fill(if selected {
                shell::brass().alpha(0.18)
            } else {
                shell::ink().alpha(0.04)
            })
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    shell::brass()
                } else {
                    shell::ink().alpha(0.12)
                },
            )
            .label(format!("{}: {}", slot.label, value))
            .on_press(move |s: &mut Studio| s.select_card_slot(&id))
            .key(format!("card-region-{}", slot.id));
        region = region.child(
            text(slot.label.clone())
                .font(TextStyle {
                    family: Family::Named("Outfit"),
                    size: 9.0,
                    weight: 500.0,
                    tracking: 0.08,
                    ..k.ty.small
                })
                .color(shell::brass()),
        );
        if slot.bind == "art" {
            let art = sample
                .and_then(|row| row.get("art"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let pixels = crate::pictures::open_scenario_art(art);
            let mut plate = el()
                .grow(1.0)
                .w_full()
                .min_h(40.0)
                .radius(4.0)
                .fill(shell::ink_deep())
                .clip_soft(0.0);
            if let Some(pixels) = pixels.as_ref() {
                plate = plate.child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .pixels_fit(pixels, rune::SurfaceFit::Fill),
                );
            } else {
                plate = plate.child(
                    text("Art")
                        .font(k.ty.small)
                        .color(shell::muted())
                        .center(),
                );
            }
            region = region.child(plate);
        } else {
            region = region.child(
                text(value)
                    .font(if slot.id == "title" {
                        shell::serif(k, 16.0)
                    } else {
                        TextStyle {
                            family: Family::Named("Outfit"),
                            size: 12.0,
                            weight: 400.0,
                            ..k.ty.body
                        }
                    })
                    .color(shell::ink())
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        }
        card = card.child(region);
    }
    card
}

fn bind_value(sample: Option<&serde_json::Value>, bind: &str) -> String {
    let Some(row) = sample else {
        return placeholder(bind).into();
    };
    if bind == "stats" {
        let parts = ["hp", "ac", "to_hit", "damage"]
            .iter()
            .filter_map(|key| {
                row.get(*key).map(|v| format!("{key} {}", format_json(v)))
            })
            .collect::<Vec<_>>();
        return if parts.is_empty() {
            "HP · AC · To hit · Damage".into()
        } else {
            parts.join("   ")
        };
    }
    if bind == "attack_table" {
        if let Some(rows) = row.get("attack_table").and_then(|v| v.as_array()) {
            let lines: Vec<String> = rows
                .iter()
                .filter_map(|band| {
                    let name = band.get("name")?.as_str().unwrap_or("Strike");
                    let damage = band
                        .get("damage")
                        .map(format_json)
                        .unwrap_or_default();
                    let range = band.get("band").and_then(|v| v.as_str()).unwrap_or("?");
                    Some(format!("{range}  {name}  {damage}"))
                })
                .collect();
            if !lines.is_empty() {
                return lines.join("\n");
            }
        }
        return "2d20 bands · damage".into();
    }
    if bind == "weak_points" {
        if let Some(rows) = row.get("weak_points").and_then(|v| v.as_array()) {
            let lines: Vec<String> = rows
                .iter()
                .filter_map(|mark| {
                    let name = mark.get("name")?.as_str()?;
                    let ac = mark
                        .get("ac_mod")
                        .map(|v| format!("AC{v}"))
                        .unwrap_or_default();
                    Some(format!("{name}  {ac}"))
                })
                .collect();
            if !lines.is_empty() {
                return lines.join("\n");
            }
        }
        return "Aimed marks".into();
    }
    if let Some(value) = read_path(row, bind) {
        return format_json(value);
    }
    placeholder(bind).into()
}

fn read_path<'a>(row: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut cur = row;
    for part in path.split('.') {
        if let Ok(index) = part.parse::<usize>() {
            cur = cur.as_array()?.get(index)?;
        } else {
            cur = cur.get(part)?;
        }
    }
    Some(cur)
}

fn format_json(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => if *flag { "yes" } else { "no" }.into(),
        serde_json::Value::Number(n) => n.to_string(),
        serde_json::Value::Array(rows) => {
            if rows.iter().all(|row| row.get("name").is_some() || row.is_string()) {
                rows.iter()
                    .filter_map(|row| {
                        if let Some(name) = row.as_str() {
                            return Some(name.to_string());
                        }
                        let name = row.get("name")?.as_str()?;
                        let cost = row.get("cost").map(format_json).unwrap_or_default();
                        let check = row
                            .get("check")
                            .and_then(|c| c.get("dc"))
                            .map(|dc| format!("DC {dc}"))
                            .unwrap_or_default();
                        let damage = row
                            .pointer("/effect/damage")
                            .map(format_json)
                            .unwrap_or_default();
                        let status = row
                            .pointer("/effect/status")
                            .and_then(|v| v.as_str())
                            .unwrap_or("");
                        let mut line = name.to_string();
                        if !cost.is_empty() {
                            line.push_str("  ·  ");
                            line.push_str(&cost);
                        }
                        if !check.is_empty() {
                            line.push_str("  ·  ");
                            line.push_str(&check);
                        }
                        if !damage.is_empty() {
                            line.push_str("  ·  ");
                            line.push_str(&damage);
                        }
                        if !status.is_empty() {
                            line.push_str("  ·  ");
                            line.push_str(status);
                        }
                        Some(line)
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                serde_json::to_string(value).unwrap_or_default()
            }
        }
        serde_json::Value::Object(map) => {
            // Ability cost maps: { "Finesse": 1, "Brawn": 1 } → "Finesse 1 · Brawn 1"
            if map.values().all(|v| v.is_number()) {
                map.iter()
                    .map(|(key, value)| format!("{key} {value}"))
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                map.iter()
                    .map(|(key, value)| format!("{key} {}", format_json(value)))
                    .collect::<Vec<_>>()
                    .join(" · ")
            }
        }
    }
}

fn placeholder(bind: &str) -> &'static str {
    match bind {
        "name" => "Card name",
        "kind" | "type" | "tier" => "Kind",
        "art" => "Art",
        "text" | "notes" | "personality" | "hint" | "effect" => "Body copy",
        "abilities" | "plays" => "Ability · cost",
        "abilities.0.cost" => "Brawn 1",
        "abilities.0.check" => "Check DC",
        "stats" => "HP · AC · Hit · Dmg",
        "resist" => "cut: 1",
        "vuln" => "fire: 1",
        "attack_table" => "2d20 bands · damage",
        "weak_points" => "Aimed marks",
        "hp" => "12",
        "ac" => "14",
        "damage" => "1d6",
        "id" => "id",
        _ => "—",
    }
}
