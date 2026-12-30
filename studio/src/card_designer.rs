//! Kit card face designer — layout slots on a physical-looking card for items,
//! enemies, abilities, and other kit kinds.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, Select, SelectAppearance, TextInput};

use crate::cards::{self, Look};
use crate::model::{
    CardFace, CardSlot, Selection, Studio, card_slot_bind_options, card_slot_catalog,
};
use crate::pickers;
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
    let editable = s.book_editable();

    let mut head = row()
        .w_full()
        .gap(12.0)
        .items_center()
        .child(
            Button::new("Template")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| {
                    s.draft_mut("@kit.face").text.clear();
                })
                .build(k)
                .key("kit-face-back"),
        )
        .child(
            shell::stack_title(k, &format!("{title} card"))
                .grow(1.0)
                .min_w(0.0),
        );
    if editable {
        head = head.child(
            Button::new("Reset layout")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.reset_card_face())
                .build(k)
                .key("card-face-reset"),
        );
    }
    let art = sample
        .and_then(|row| row.get("art"))
        .and_then(|v| v.as_str())
        .and_then(|art| crate::pictures::open_scenario_art_at(art, face.w * CARD_SCALE));
    let look = Look {
        scale: CARD_SCALE,
        design: editable,
        selected: s.card_slot.as_deref(),
        art: art.as_ref(),
        health: None,
    };
    let canvas = cards::card(k, &face, sample, &look).key(format!("card-canvas-{}", face.id));
    let mut stage = row()
        .w_full()
        .gap(20.0)
        .flex_wrap()
        .items_start()
        .child(canvas);
    if editable {
        stage = stage.child(slot_tools(s, k, layer, &face).w(230.0));
    }
    let page = col()
        .key(format!("card-face-{}-{}", book.id, kind))
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(head)
        .child(shell::prose(
            k,
            if editable {
                "Design how this ruleset’s cards look at the table. Pick a slot on the card, bind it to a template field, and nudge it into place. The preview shows the chosen template."
            } else {
                "How this ruleset’s cards look at the table, in play and in the journal. Make a copy to change the layout."
            },
        ))
        .child(template_strip(s, k, kind))
        .child(stage);
    shell::scrolling(page)
}

pub(crate) fn template_strip(s: &Studio, k: &Kit, kind: &str) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
    let title = book.kit.kind_label(kind);
    let mut head = row()
        .w_full()
        .gap(8.0)
        .items_end()
        .child(kit_template_filter(k, s).grow(1.0).min_w(0.0));
    if s.book_editable() {
        head = head.child(shell::icon_action(
            k,
            shell::plus_mark(),
            format!("Add {title}"),
            "kit-add-card",
            |s: &mut Studio| s.add_kit_entry(),
        ));
    }
    let table = book.kit.table(kind);
    let mut chips = row().w_full().gap(6.0).flex_wrap();
    let mut shown = 0usize;
    let name_of = |id: &String, row: &serde_json::Value| -> String {
        row.get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(id.as_str())
            .to_string()
    };
    for (id, row) in table {
        let name = name_of(id, row);
        if !s.kit_filter_matches(id, &name) {
            continue;
        }
        // Two templates can share a name; the id tells them apart.
        let twins = table
            .iter()
            .filter(|(other, r)| *other != id && name_of(other, r) == name)
            .count();
        let name = if twins > 0 {
            format!("{name} · {id}")
        } else {
            name
        };
        shown += 1;
        let selected = matches!(
            &s.selection,
            Selection::KitEntry { kind: sk, id: i } if sk == kind && i == id
        );
        let kind_owned = kind.to_string();
        let id_owned = id.clone();
        chips = chips.child(
            Button::new(name)
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.select_kit_entry(&kind_owned, &id_owned))
                .build(k)
                .key(format!("card-tpl-{kind}-{id}")),
        );
    }
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, &format!("{title} · {}", table.len())))
        .child(head);
    if table.is_empty() {
        column = column
            .child(shell::prose(
                k,
                &format!(
                    "No {} yet. The card below shows the layout with placeholder text; add one to see real data on it.",
                    title.to_lowercase()
                ),
            ))
            .child(
                Button::new(format!("Add {}", title.trim_end_matches('s').to_lowercase()))
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.add_kit_entry())
                    .build(k)
                    .key("kit-add-first"),
            );
    } else if shown == 0 {
        column = column.child(shell::prose(k, "No templates match this filter."));
    } else {
        column = column.child(chips.key(format!("card-templates-{kind}")));
    }
    column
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
    let mut col_ = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Card size (points)"))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(pickers::number(
                    k,
                    s,
                    "card-face-w",
                    "Width",
                    face.w.round() as i64,
                    120..=800,
                    |s, w| s.set_card_face_size(Some(w), None),
                ))
                .child(pickers::number(
                    k,
                    s,
                    "card-face-h",
                    "Height",
                    face.h.round() as i64,
                    120..=1000,
                    |s, h| s.set_card_face_size(None, Some(h)),
                )),
        )
        .child(shell::kicker(k, "Slots"));
    let placed: Vec<&str> = face.slots.iter().map(|slot| slot.id.as_str()).collect();
    let available: Vec<(&'static str, String)> = card_slot_catalog()
        .into_iter()
        .filter(|(id, _, _, _, _)| !placed.contains(id))
        .map(|(id, label, _, _, _)| (id, label.to_string()))
        .collect();
    if !available.is_empty() {
        col_ = col_.child(add_slot_picker(s, k, layer, available));
    }
    let mut list = row().w_full().gap(6.0).flex_wrap();
    for slot in &face.slots {
        let on = s.card_slot.as_deref() == Some(slot.id.as_str());
        let id = slot.id.clone();
        list = list.child(
            Button::new(slot.label.clone())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.select_card_slot(&id))
                .build(k)
                .help(format!("Bound to {}", slot.bind))
                .key(format!("card-slot-pick-{}", slot.id)),
        );
    }
    col_ = col_.child(list);
    if let Some(slot_id) = s.card_slot.as_ref() {
        if let Some(slot) = face.slots.iter().find(|slot| slot.id == *slot_id) {
            col_ = col_
                .child(shell::kicker(k, &format!("{} slot", slot.label)))
                .child(
                    pickers::text_line(k, s, "card-slot-label", "Label", |studio, value| {
                        studio.set_card_slot_label(&value);
                    })
                    .key(format!("card-slot-label-{}", slot_token(&slot.label))),
                )
                .child(bind_picker(s, k, layer, &kind_fields, slot))
                .child(shell::kicker(k, "Position and size (% of the card)"))
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .flex_wrap()
                        .child(geom(s, k, slot, "x", "Left", slot.x))
                        .child(geom(s, k, slot, "y", "Top", slot.y))
                        .child(geom(s, k, slot, "w", "Width", slot.w))
                        .child(geom(s, k, slot, "h", "Height", slot.h)),
                )
                .child(shell::kicker(k, "Nudge"))
                .child(
                    row()
                        .gap(6.0)
                        .child(nudge(k, "←", "Move left", -0.02, 0.0, 0.0, 0.0))
                        .child(nudge(k, "→", "Move right", 0.02, 0.0, 0.0, 0.0))
                        .child(nudge(k, "↑", "Move up", 0.0, -0.02, 0.0, 0.0))
                        .child(nudge(k, "↓", "Move down", 0.0, 0.02, 0.0, 0.0)),
                )
                .child(
                    row()
                        .gap(6.0)
                        .child(nudge(k, "W+", "Wider", 0.0, 0.0, 0.04, 0.0))
                        .child(nudge(k, "W−", "Narrower", 0.0, 0.0, -0.04, 0.0))
                        .child(nudge(k, "H+", "Taller", 0.0, 0.0, 0.0, 0.03))
                        .child(nudge(k, "H−", "Shorter", 0.0, 0.0, 0.0, -0.03)),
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
        col_ = col_.child(shell::prose(k, "Pick a slot on the card or in the list."));
    }
    col_
}

fn add_slot_picker(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    available: Vec<(&'static str, String)>,
) -> El {
    let menu = "card-add-slot".to_string();
    let labels: Vec<String> = available.iter().map(|(_, label)| label.clone()).collect();
    let ids: Vec<&'static str> = available.iter().map(|(id, _)| *id).collect();
    let pick_labels = labels.clone();
    let select = Select::new(&menu, &labels)
        .appearance(SelectAppearance::Field)
        .fill()
        .label("Add slot")
        .placeholder("Add a slot…")
        .current(None)
        .open(s.audio_menu == menu)
        .on_toggle(|s: &mut Studio| {
            if s.audio_menu == "card-add-slot" {
                s.audio_menu.clear();
            } else {
                s.audio_menu = "card-add-slot".into();
            }
        })
        .on_close(|s: &mut Studio| {
            if s.audio_menu == "card-add-slot" {
                s.audio_menu.clear();
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            s.audio_menu.clear();
            if let Some(id) = pick_labels
                .iter()
                .position(|label| label == value)
                .and_then(|i| ids.get(i))
            {
                s.add_card_slot(id);
            }
        })
        .build(k, layer);
    pickers::keyed("card-add-slot", select)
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
        .label("Shows")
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

fn geom(s: &Studio, k: &Kit, slot: &CardSlot, field: &'static str, label: &str, value: f32) -> El {
    pickers::number(
        k,
        s,
        &format!("card-slot-{}-{field}", slot.id),
        label,
        (value * 100.0).round() as i64,
        0..=100,
        move |s, percent| s.set_card_slot_geom(field, percent),
    )
}

fn slot_token(label: &str) -> String {
    let mut out = String::new();
    for ch in label.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn nudge(k: &Kit, label: &str, help: &str, dx: f32, dy: f32, dw: f32, dh: f32) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| s.nudge_card_slot(dx, dy, dw, dh))
        .build(k)
        .help(help)
        .key(format!("card-nudge-{label}"))
}
