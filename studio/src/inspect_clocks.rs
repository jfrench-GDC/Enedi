//! Bound clock editors — catalog selects, asset pickers, conditional params.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Select, SelectAppearance};

use crate::icons;
use crate::model::Studio;
use crate::shell;

use super::{TAB, area_owned, draft_select, keep_tab, line_owned};

pub(super) fn place_clocks(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let count = s
        .open_scenario()
        .and_then(|scene| match &s.selection {
            crate::model::Selection::Place(id) => scene.places.iter().find(|place| place.id == *id),
            _ => None,
        })
        .map(|place| place.clock.len())
        .unwrap_or(0);
    let mut column = col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(shell::kicker_inline(k, "Place schedule").grow(1.0).min_w(0.0))
                .child(shell::icon_action(
                    k,
                    shell::plus_mark(),
                    "Add beat",
                    "add-clock",
                    |s: &mut Studio| keep_tab(s, |s| s.add_clock()),
                )),
        )
        .child(shell::prose(
            k,
            "Ticks on place rounds while the party lingers. Ops, climates, encounters, and stingers are chosen from the bound ruleset and this scenario's library.",
        ));
    for index in 0..count {
        let verb = s
            .drafts
            .get(&format!("clock.{index}.verb"))
            .map(|d| d.text.as_str())
            .unwrap_or("note")
            .to_string();
        let prefix = format!("clock.{index}");
        column = column.child(beat_editor(s, k, layer, &prefix, &verb, true).child(
            row().w_full().justify_end().child(shell::icon_action_ghost(
                k,
                &icons::TRASH,
                "Remove beat",
                format!("remove-clock-{index}"),
                move |s: &mut Studio| keep_tab(s, |s| s.remove_clock(index)),
            )),
        ));
    }
    column
}

pub(super) fn item_clocks(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let count = s
        .open_scenario()
        .and_then(|scene| match &s.selection {
            crate::model::Selection::Item(id) => scene.items.iter().find(|item| item.id == *id),
            _ => None,
        })
        .map(|item| item.clocks.len())
        .unwrap_or(0);
    let mut column = col()
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(shell::kicker_inline(k, "Item clocks").grow(1.0).min_w(0.0))
                .child(shell::icon_action(
                    k,
                    shell::plus_mark(),
                    "Add clock",
                    "add-entity-clock",
                    |s: &mut Studio| keep_tab(s, |s| s.add_item_clock()),
                )),
        )
        .child(shell::prose(
            k,
            "When, type, shape, and fill ops come from the ruleset World catalog. Stingers pick from scenario audio.",
        ));
    for index in 0..count {
        let prefix = format!("eclock.{index}");
        let shape = draft(s, &format!("{prefix}.shape"), "progress");
        let when_kind = draft(s, &format!("{prefix}.when_kind"), "item_use");
        let fill_op = draft(s, &format!("{prefix}.on_fill_op"), "break_item");
        let mut card = col()
            .w_full()
            .gap(8.0)
            .padding(10.0)
            .radius(4.0)
            .border(1.0, shell::cream().alpha(0.12))
            .child(line_owned(k, s, "Id", format!("{prefix}.id")))
            .child(line_owned(k, s, "Label", format!("{prefix}.label")))
            .child(draft_select(
                k,
                s,
                layer,
                "Type",
                &format!("{prefix}.type"),
                s.world_clock_types_for("item"),
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "Shape",
                &format!("{prefix}.shape"),
                Studio::shape_choices(),
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "Visibility",
                &format!("{prefix}.visibility"),
                Studio::visibility_choices(),
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "When",
                &format!("{prefix}.when_kind"),
                s.world_trigger_kinds(),
            ))
            .child(when_params(s, k, layer, &prefix, &when_kind));
        if shape == "progress" {
            card = card.child(line_owned(
                k,
                s,
                "Maximum segments",
                format!("{prefix}.maximum"),
            ));
        }
        card = card
            .child(shell::kicker(k, "On fill"))
            .child(draft_select(
                k,
                s,
                layer,
                "Op",
                &format!("{prefix}.on_fill_op"),
                s.world_clock_ops(),
            ))
            .child(op_param_fields(
                s,
                k,
                layer,
                &fill_op,
                ParamKeys {
                    climate: format!("{prefix}.on_fill_climate"),
                    encounter: format!("{prefix}.on_fill_encounter"),
                    status: format!("{prefix}.on_fill_status"),
                    rounds: format!("{prefix}.on_fill_rounds"),
                    event: format!("{prefix}.on_fill_event"),
                    ability: format!("{prefix}.on_fill_ability"),
                },
            ))
            .child(stinger_picker(
                k,
                s,
                layer,
                "Stinger",
                &format!("{prefix}.on_fill_stinger"),
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "Chance",
                &format!("{prefix}.chance"),
                Studio::chance_choices(),
            ))
            .child(area_owned(
                k,
                s,
                "Fill text",
                format!("{prefix}.on_fill_text"),
            ))
            .child(area_owned(k, s, "Miss text", format!("{prefix}.miss_text")))
            .child(row().w_full().justify_end().child(shell::icon_action_ghost(
                k,
                &icons::TRASH,
                "Remove clock",
                format!("remove-eclock-{index}"),
                move |s: &mut Studio| keep_tab(s, |s| s.remove_item_clock(index)),
            )));
        column = column.child(card);
    }
    column
}

struct ParamKeys {
    climate: String,
    encounter: String,
    status: String,
    rounds: String,
    event: String,
    ability: String,
}

fn beat_editor(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    prefix: &str,
    verb: &str,
    show_after: bool,
) -> El {
    let mut card = col()
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(4.0)
        .border(1.0, shell::cream().alpha(0.12));
    if show_after {
        card = card.child(line_owned(k, s, "After round", format!("{prefix}.after")));
    }
    card = card.child(draft_select(
        k,
        s,
        layer,
        "Do",
        &format!("{prefix}.verb"),
        s.world_clock_ops(),
    ));
    card = card.child(op_param_fields(
        s,
        k,
        layer,
        verb,
        ParamKeys {
            climate: format!("{prefix}.climate"),
            encounter: format!("{prefix}.encounter"),
            status: format!("{prefix}.status"),
            rounds: format!("{prefix}.rounds"),
            event: format!("{prefix}.event"),
            ability: format!("{prefix}.ability"),
        },
    ));
    card.child(stinger_picker(
        k,
        s,
        layer,
        "Stinger",
        &format!("{prefix}.stinger"),
    ))
    .child(draft_select(
        k,
        s,
        layer,
        "Chance",
        &format!("{prefix}.chance"),
        Studio::chance_choices(),
    ))
    .child(area_owned(k, s, "Miss text", format!("{prefix}.miss_text")))
    .child(area_owned(k, s, "Text", format!("{prefix}.text")))
}

fn op_param_fields(s: &Studio, k: &Kit, layer: &mut Vec<El>, verb: &str, keys: ParamKeys) -> El {
    let mut needed = s.world_clock_op_params(verb);
    if needed.is_empty() {
        needed = match verb {
            "climate" => vec!["climate".into()],
            "draw" => vec!["encounter".into()],
            "status" => vec!["status".into(), "rounds".into()],
            "emit_event" => vec!["event".into()],
            "unlock_ability" => vec!["ability".into()],
            _ => Vec::new(),
        };
    }
    let mut column = col().w_full().gap(8.0);
    for param in needed {
        column = match param.as_str() {
            "climate" => column.child(draft_select(
                k,
                s,
                layer,
                "Climate",
                &keys.climate,
                s.world_climate_choices(),
            )),
            "encounter" => column.child(draft_select(
                k,
                s,
                layer,
                "Encounter",
                &keys.encounter,
                s.encounter_choices(),
            )),
            "status" => column.child(draft_select(
                k,
                s,
                layer,
                "Status",
                &keys.status,
                s.status_choices(),
            )),
            "rounds" => column.child(line_owned(k, s, "Rounds", keys.rounds.clone())),
            "event" => column.child(line_owned(k, s, "Event id", keys.event.clone())),
            "ability" => column.child(line_owned(k, s, "Ability", keys.ability.clone())),
            "text" | "effect" => column,
            _ => column,
        };
    }
    column
}

fn when_params(s: &Studio, k: &Kit, layer: &mut Vec<El>, prefix: &str, kind: &str) -> El {
    let params = s.world_trigger_params(kind);
    if params.is_empty() {
        return col();
    }
    let mut column = col().w_full().gap(8.0);
    for param in params {
        let key = format!("{prefix}.when_{param}");
        column = match param.as_str() {
            "status" => column.child(draft_select(
                k,
                s,
                layer,
                "Status",
                &key,
                s.status_choices(),
            )),
            "from" | "leave" => column.child(draft_select(
                k,
                s,
                layer,
                "From place",
                &key,
                s.place_id_choices(),
            )),
            "to" | "arrive" => column.child(draft_select(
                k,
                s,
                layer,
                "To place",
                &key,
                s.place_id_choices(),
            )),
            "stat" => column.child(draft_select(
                k,
                s,
                layer,
                "Stat",
                &key,
                Studio::stat_choices(),
            )),
            "who" => column.child(draft_select(
                k,
                s,
                layer,
                "Watch",
                &key,
                Studio::who_choices(),
            )),
            "role" => column.child(draft_select(
                k,
                s,
                layer,
                "Role",
                &key,
                Studio::role_choices(),
            )),
            "compare" => column.child(draft_select(
                k,
                s,
                layer,
                "Compare",
                &key,
                Studio::compare_choices(),
            )),
            "value" => column.child(line_owned(k, s, "Threshold", key)),
            "n" => column.child(line_owned(k, s, "Count", key)),
            "ability" => column.child(line_owned(k, s, "Ability name", key)),
            "event" => column.child(line_owned(k, s, "Event id", key)),
            other => column.child(line_owned(k, s, &other.replace('_', " "), key)),
        };
    }
    column
}

fn draft(s: &Studio, key: &str, fallback: &str) -> String {
    s.drafts
        .get(key)
        .map(|d| d.text.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| fallback.into())
}

pub(super) fn stinger_picker(
    k: &Kit,
    s: &Studio,
    layer: &mut Vec<El>,
    label: &str,
    file_key: &str,
) -> El {
    let current = s
        .drafts
        .get(file_key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let open_file = s
        .open_scenario()
        .map(|scene| scene.file.clone())
        .unwrap_or_default();
    let mut picks: Vec<(String, String)> = vec![("".into(), "None".into())];
    let mut seen = std::collections::HashSet::new();
    for name in s.audio_names() {
        if name == "Silence" || !seen.insert(name.clone()) {
            continue;
        }
        picks.push((name.clone(), name));
    }
    for file in crate::assets::on_machine(&s.scenarios) {
        if !crate::assets::is_sound(&file) || file.file == open_file {
            continue;
        }
        if file.file != crate::assets::LIBRARY {
            continue;
        }
        if !seen.insert(file.name.clone()) {
            continue;
        }
        picks.push((
            format!("{}|{}", file.file, file.name),
            format!("{} · Library", file.name),
        ));
    }
    if !current.is_empty()
        && !picks
            .iter()
            .any(|(id, _)| id == &current || id.ends_with(&format!("|{current}")))
    {
        picks.push((current.clone(), format!("{current} (authored)")));
    }
    let shown = if current.is_empty() {
        "None".to_string()
    } else {
        picks
            .iter()
            .find(|(id, _)| id == &current || id.ends_with(&format!("|{current}")))
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| current.clone())
    };
    let menu = format!("stinger-{file_key}");
    let open = s.audio_menu == menu;
    let choose_key = file_key.to_string();
    let toggle_key = menu.clone();
    let close_key = menu.clone();
    let pick_map = picks.clone();
    let labels: Vec<String> = picks.iter().map(|(_, label)| label.clone()).collect();
    col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, label))
        .child(
            Select::new(&menu, &labels)
                .appearance(SelectAppearance::Field)
                .fill()
                .label(label)
                .placeholder("None")
                .current(Some(shown.as_str()))
                .open(open)
                .on_toggle(move |s: &mut Studio| {
                    if s.audio_menu == toggle_key {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = toggle_key.clone();
                    }
                })
                .on_close(move |s: &mut Studio| {
                    if s.audio_menu == close_key {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    if value == "None" {
                        s.set_draft(&choose_key, "");
                        return;
                    }
                    let Some((token, _)) = pick_map.iter().find(|(_, label)| label == value) else {
                        return;
                    };
                    if let Some((owner, name)) = token.split_once('|') {
                        if let Some(local) = s.adopt_into_open(owner, name, "audio") {
                            s.set_draft(&choose_key, &local);
                        }
                    } else {
                        s.set_draft(&choose_key, token);
                    }
                })
                .build(k, layer),
        )
}

pub(super) fn enemy_clock_editor(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    root: &str,
    enemy_index: usize,
) -> El {
    let raw = s.drafts.get(root).map(|d| d.text.as_str()).unwrap_or("[]");
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(raw) else {
        return col();
    };
    let clocks = doc
        .pointer(&format!("/{enemy_index}/clocks"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Clocks"))
        .child(shell::prose(
            k,
            "Attach battle clocks to this foe. Stat below HP → Set climate clears fog when they fall.",
        ));
    for (ci, clock) in clocks.iter().enumerate() {
        let label = clock
            .get("label")
            .or_else(|| clock.get("id"))
            .and_then(|v| v.as_str())
            .unwrap_or("Clock");
        let prefix = format!("@enemy.{enemy_index}.clock.{ci}");
        let when_kind = draft(s, &format!("{prefix}.when_kind"), "stat_below");
        let op = draft(s, &format!("{prefix}.op"), "climate");
        let card = col()
            .w_full()
            .gap(6.0)
            .padding(8.0)
            .radius(4.0)
            .border(1.0, shell::cream().alpha(0.10))
            .child(
                text(label.to_string())
                    .font(k.ty.small)
                    .color(shell::cream()),
            )
            .child(draft_select(
                k,
                s,
                layer,
                "When",
                &format!("{prefix}.when_kind"),
                s.world_trigger_kinds(),
            ))
            .child(when_params(s, k, layer, &prefix, &when_kind))
            .child(draft_select(
                k,
                s,
                layer,
                "Shape",
                &format!("{prefix}.shape"),
                Studio::shape_choices(),
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "On fire · Op",
                &format!("{prefix}.op"),
                s.world_clock_ops(),
            ))
            .child(op_param_fields(
                s,
                k,
                layer,
                &op,
                ParamKeys {
                    climate: format!("{prefix}.climate"),
                    encounter: format!("{prefix}.encounter"),
                    status: format!("{prefix}.status"),
                    rounds: format!("{prefix}.rounds"),
                    event: format!("{prefix}.event"),
                    ability: format!("{prefix}.ability"),
                },
            ))
            .child(stinger_picker(
                k,
                s,
                layer,
                "Stinger",
                &format!("{prefix}.stinger"),
            ))
            .child(area_owned(k, s, "Text", format!("{prefix}.text")))
            .child(apply_enemy_clock_button(
                k,
                root,
                enemy_index,
                ci,
                prefix.clone(),
            ))
            .child(remove_enemy_clock_button(k, root, enemy_index, ci));
        column = column.child(card);
    }
    column.child(add_enemy_clock_button(k, root, enemy_index))
}

fn add_enemy_clock_button(k: &Kit, root: &str, enemy_index: usize) -> El {
    let root = root.to_string();
    Button::new("Add fog-lifts clock")
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| {
            let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(
                s.drafts.get(&root).map(|d| d.text.as_str()).unwrap_or("[]"),
            ) else {
                return;
            };
            let clock = serde_json::json!({
                "id": "fog-lifts",
                "type": "battle",
                "shape": "schedule",
                "label": "Fog lifts",
                "when": { "kind": "stat_below", "stat": "hp", "value": 1, "who": "self" },
                "beats": [{
                    "after": 1,
                    "op": "climate",
                    "climate": "lit",
                    "text": "The red fog thins. The lamp finds the planks again."
                }]
            });
            let ci = {
                let Some(enemy) = doc.get_mut(enemy_index).and_then(|v| v.as_object_mut()) else {
                    return;
                };
                let clocks = enemy
                    .entry("clocks".to_string())
                    .or_insert_with(|| serde_json::json!([]));
                let Some(rows) = clocks.as_array_mut() else {
                    return;
                };
                let n = rows.len();
                rows.push(clock.clone());
                n
            };
            s.set_draft(&root, &doc.to_string());
            s.seed_enemy_clock_draft(enemy_index, ci, &clock);
            s.dirty = true;
            s.draft_mut(TAB).text = "Enemies".into();
        })
        .build(k)
}

fn remove_enemy_clock_button(k: &Kit, root: &str, enemy_index: usize, clock_index: usize) -> El {
    let root = root.to_string();
    Button::new("Remove clock")
        .variant(ButtonVariant::Ghost)
        .on_press(move |s: &mut Studio| {
            let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(
                s.drafts.get(&root).map(|d| d.text.as_str()).unwrap_or("[]"),
            ) else {
                return;
            };
            if let Some(rows) = doc
                .pointer_mut(&format!("/{enemy_index}/clocks"))
                .and_then(|v| v.as_array_mut())
            {
                if clock_index < rows.len() {
                    rows.remove(clock_index);
                }
            }
            s.set_draft(&root, &doc.to_string());
            s.dirty = true;
        })
        .build(k)
}
fn apply_enemy_clock_button(
    k: &Kit,
    root: &str,
    enemy_index: usize,
    clock_index: usize,
    prefix: String,
) -> El {
    let root = root.to_string();
    Button::new("Apply clock fields")
        .variant(ButtonVariant::Submit)
        .on_press(move |s: &mut Studio| {
            let get = |key: &str| {
                s.drafts
                    .get(&format!("{prefix}.{key}"))
                    .map(|d| d.text.clone())
                    .unwrap_or_default()
            };
            let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(
                s.drafts.get(&root).map(|d| d.text.as_str()).unwrap_or("[]"),
            ) else {
                return;
            };
            let Some(clock) = doc
                .pointer_mut(&format!("/{enemy_index}/clocks/{clock_index}"))
                .and_then(|v| v.as_object_mut())
            else {
                return;
            };
            let when_kind = get("when_kind");
            let mut when = serde_json::Map::new();
            when.insert("kind".into(), serde_json::Value::String(when_kind.clone()));
            for param in s.world_trigger_params(&when_kind) {
                let value = get(&format!("when_{param}"));
                if value.is_empty() {
                    continue;
                }
                if matches!(param.as_str(), "value" | "n") {
                    if let Ok(n) = value.parse::<i64>() {
                        when.insert(param, serde_json::json!(n));
                        continue;
                    }
                }
                when.insert(param, serde_json::Value::String(value));
            }
            clock.insert("when".into(), serde_json::Value::Object(when));
            let shape = get("shape");
            if !shape.is_empty() {
                clock.insert("shape".into(), serde_json::Value::String(shape.clone()));
            }
            let op = get("op");
            let mut beat = serde_json::Map::new();
            beat.insert("after".into(), serde_json::json!(1));
            beat.insert("op".into(), serde_json::Value::String(op));
            for key in [
                "climate",
                "encounter",
                "status",
                "event",
                "ability",
                "text",
                "stinger",
            ] {
                let value = get(key);
                if !value.is_empty() {
                    beat.insert(key.into(), serde_json::Value::String(value));
                }
            }
            let rounds = get("rounds");
            if let Ok(n) = rounds.parse::<i64>() {
                beat.insert("rounds".into(), serde_json::json!(n));
            }
            if shape == "progress" {
                clock.insert("on_fill".into(), serde_json::Value::Object(beat));
                clock.remove("beats");
            } else {
                clock.insert(
                    "beats".into(),
                    serde_json::json!([serde_json::Value::Object(beat)]),
                );
                clock.remove("on_fill");
            }
            s.set_draft(&root, &doc.to_string());
            s.dirty = true;
        })
        .build(k)
}
