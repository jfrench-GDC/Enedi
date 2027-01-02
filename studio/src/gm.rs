//! The GM workspace: the whole world on the left, the table in the middle, the
//! picked thing on the right. Every name is a link; every button is a GM power
//! sent to `/api/gm/act`. The players see only what `shown` lets through.

use std::collections::HashMap;

use rune::{El, LineCap, Shape, SurfaceFit, TextStyle, col, el, text};
use rune_kit::{Button, ButtonVariant, Kit, Select, SelectAppearance, TextArea, TextInput};
use serde_json::{Value, json};

use crate::model::Studio;
use crate::shell;

const BROWSER_W: f32 = 268.0;
const MAP_W: f32 = 760.0;
const MAP_H: f32 = 470.0;
/// The desk's five tabs, each with the pages it holds. A tab with several pages shows a
/// switch between them under the tabs.
const STAGES: [(&str, &[(&str, &str)]); 5] = [
    ("Story", &[("story", "Story")]),
    ("Fight", &[("combat", "Turns"), ("battle", "Battle map")]),
    ("Map", &[("map", "Map")]),
    ("Notes", &[("notes", "Notes")]),
    (
        "Tools",
        &[
            ("table", "Player's view"),
            ("tables", "Random tables"),
            ("sound", "Sound"),
            ("show", "Show players"),
        ],
    ),
];

/// Every collection in the world, the kind it opens as, and its browser title.
const SECTIONS: [(&str, &str); 13] = [
    ("party", "Party"),
    ("locations", "Places"),
    ("npcs", "People"),
    ("enemies", "Foes"),
    ("encounters", "Encounters"),
    ("items", "Items"),
    ("facts", "Secrets and facts"),
    ("objectives", "Objectives"),
    ("clocks", "Clocks"),
    ("bonds", "Bonds"),
    ("bestiary", "Bestiary"),
    ("library", "NPC library"),
    ("kit_items", "Item catalog"),
];

// --------------------------------------------------------------------------- //
// Reading the world
// --------------------------------------------------------------------------- //

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn st(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn num(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn collection(kind: &str) -> &str {
    match kind {
        "library" => "npc_library",
        other => other,
    }
}

/// The id a row is addressed by. Objectives go by name; clocks by owner and id.
fn row_id(kind: &str, row: &Value) -> String {
    match kind {
        "objectives" => st(row, "name"),
        "clocks" => format!("{}/{}", st(row, "owner"), st(row, "id")),
        "notes" => st(row, "id"),
        _ => st(row, "id"),
    }
}

fn row_name(kind: &str, row: &Value) -> String {
    match kind {
        "facts" => {
            let text = st(row, "text");
            if text.chars().count() > 64 {
                format!("{}…", text.chars().take(63).collect::<String>())
            } else {
                text
            }
        }
        "clocks" => st(row, "label"),
        "notes" => st(row, "title"),
        _ => st(row, "name"),
    }
}

fn find<'a>(world: &'a Value, kind: &str, id: &str) -> Option<&'a Value> {
    if kind == "notes" {
        return world
            .pointer("/desk/notes")
            .and_then(Value::as_array)?
            .iter()
            .find(|note| st(note, "id") == id);
    }
    rows(world, collection(kind))
        .iter()
        .find(|row| row_id(kind, row) == id)
}

/// Which collection holds this live id.
fn kind_of(world: &Value, id: &str) -> Option<&'static str> {
    [
        "party",
        "locations",
        "npcs",
        "enemies",
        "encounters",
        "items",
        "facts",
        "bestiary",
        "library",
        "kit_items",
    ]
    .into_iter()
    .find(|kind| find(world, kind, id).is_some())
}

fn name_of(world: &Value, id: &str) -> String {
    kind_of(world, id)
        .and_then(|kind| find(world, kind, id).map(|row| row_name(kind, row)))
        .unwrap_or_else(|| id.to_string())
}

fn by_name<'a>(world: &'a Value, name: &str) -> Option<(&'static str, &'a Value)> {
    let want = name.trim().to_lowercase();
    [
        "locations",
        "npcs",
        "party",
        "enemies",
        "items",
        "encounters",
        "bestiary",
        "library",
        "kit_items",
    ]
    .into_iter()
    .find_map(|kind| {
        rows(world, collection(kind))
            .iter()
            .find(|row| st(row, "name").to_lowercase() == want)
            .map(|row| (kind, row))
    })
}

/// Whether the table plays by its rulebook's own steps. Its numbers, conditions
/// and climates are then the ones the book lists.
fn by_the_book(world: &Value) -> bool {
    flag(world, "rulebook")
}

/// The climates a place can have.
fn climates(world: &Value) -> Vec<(String, String)> {
    if by_the_book(world) {
        return rows(world, "climates")
            .iter()
            .map(|row| (st(row, "id"), st(row, "label")))
            .collect();
    }
    [
        ("", "Clear"),
        ("lit", "Lit"),
        ("dim", "Dim"),
        ("fog", "Fog"),
        ("darkness", "Dark"),
    ]
    .map(|(id, label)| (id.to_string(), label.to_string()))
    .to_vec()
}

fn here(world: &Value) -> String {
    st(world, "here")
}

// --------------------------------------------------------------------------- //
// Small pieces
// --------------------------------------------------------------------------- //

fn small(k: &Kit, size: f32, weight: f32) -> TextStyle {
    TextStyle {
        size,
        weight,
        line_height: size * 1.3,
        ..k.ty.body
    }
}

fn line(k: &Kit, value: &str) -> El {
    text(value.to_string())
        .font(small(k, 12.5, 420.0))
        .color(shell::bone_2())
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn faint(k: &Kit, value: &str) -> El {
    text(value.to_string())
        .font(small(k, 11.5, 420.0))
        .color(shell::muted())
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn tag(k: &Kit, value: &str, tone: &str) -> El {
    let tone = shell::color(tone);
    rune::row()
        .px(7.0)
        .py(2.0)
        .fill(tone.alpha(0.2))
        .border(1.0, tone.alpha(0.55))
        .child(
            text(value.to_string())
                .font(small(k, 13.0, 650.0))
                .color(tone)
                .nowrap(),
        )
        .shrink()
}

fn act(k: &Kit, label: &str, key: String, body: Value) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .disabled(crate::table::busy())
        .on_press(move |s: &mut Studio| s.gm_act(body.clone()))
        .build(k)
        .key(key)
}

fn act_main(k: &Kit, label: &str, key: String, body: Value) -> El {
    Button::new(label)
        .variant(ButtonVariant::Submit)
        .disabled(crate::table::busy())
        .on_press(move |s: &mut Studio| s.gm_act(body.clone()))
        .build(k)
        .key(key)
}

fn wrap() -> El {
    rune::row().w_full().gap(6.0).flex_wrap().items_center()
}

/// A name that opens its entry in the inspector.
fn link(k: &Kit, world: &Value, id: &str) -> El {
    let Some(kind) = kind_of(world, id) else {
        return faint(k, id);
    };
    let name = name_of(world, id);
    let tone = match kind {
        "enemies" | "bestiary" => "#D27A63",
        "npcs" | "library" => "#8FB3D9",
        "party" => "#E2C27A",
        "items" | "kit_items" => "#B9C98A",
        "locations" => "#C9B79A",
        _ => "#BBB0A0",
    };
    let (kind, id) = (kind.to_string(), id.to_string());
    rune::row()
        .px(8.0)
        .py(3.0)
        .radius(9.0)
        .fill(shell::color(tone).alpha(0.14))
        .border(1.0, shell::color(tone).alpha(0.45))
        .child(
            text(name.clone())
                .font(small(k, 11.5, 560.0))
                .color(shell::color(tone))
                .nowrap(),
        )
        .shrink()
        .on_press({
            let (kind, id) = (kind.clone(), id.clone());
            move |s: &mut Studio| s.gm_pick(&kind, &id)
        })
        .help(format!("Open {name}"))
        .key(format!("gm-link-{kind}-{id}"))
}

fn links(k: &Kit, world: &Value, ids: &[Value]) -> El {
    let mut line = wrap();
    for id in ids.iter().filter_map(Value::as_str) {
        line = line.child(link(k, world, id));
    }
    line
}

fn health_bar(hp: i64, max: i64, w: f32) -> El {
    let share = if max > 0 {
        (hp.max(0) as f32 / max as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let tone = if share > 0.5 {
        "#6f9a5b"
    } else if share > 0.25 {
        "#c69a3a"
    } else {
        "#b8483a"
    };
    el().w(w).h(6.0).radius(3.0).fill(shell::ink_deep()).child(
        el().pin(Some(0.0), Some(0.0), None, Some(0.0))
            .w(w * share)
            .radius(3.0)
            .fill(shell::color(tone)),
    )
}

fn section(k: &Kit, title: &str) -> El {
    shell::kicker(k, title)
}

/// A field-style menu. The open menu is `Studio::audio_menu`, shared with the editors.
fn menu(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    id: &str,
    label: &str,
    placeholder: &str,
    options: Vec<(String, String)>,
    choose: impl Fn(&mut Studio, &str) + 'static,
) -> El {
    let labels: Vec<String> = options.iter().map(|(_, label)| label.clone()).collect();
    let values: Vec<String> = options.into_iter().map(|(value, _)| value).collect();
    let picks = labels.clone();
    let choose = std::rc::Rc::new(choose);
    let open_id = id.to_string();
    let close_id = id.to_string();
    let select = Select::new(id, &labels)
        .appearance(SelectAppearance::Field)
        .fill()
        .label(label)
        .placeholder(placeholder)
        .current(None)
        .open(s.audio_menu == id)
        .on_toggle(move |s: &mut Studio| {
            if s.audio_menu == open_id {
                s.audio_menu.clear();
            } else {
                s.audio_menu = open_id.clone();
            }
        })
        .on_close(move |s: &mut Studio| {
            if s.audio_menu == close_id {
                s.audio_menu.clear();
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            s.audio_menu.clear();
            if let Some(index) = picks.iter().position(|label| label == value) {
                choose(s, &values[index]);
            }
        })
        .build(k, layer);
    crate::pickers::keyed(id, select)
}

fn place_options(world: &Value) -> Vec<(String, String)> {
    rows(world, "locations")
        .iter()
        .map(|row| (st(row, "id"), st(row, "name")))
        .collect()
}

fn art(raw: &str, width: f32) -> Option<rune::Pixels> {
    if raw.is_empty() {
        return None;
    }
    crate::pictures::open_scenario_art_at(raw, width)
}

fn system(s: &Studio) -> Value {
    s.table_state
        .as_ref()
        .and_then(|state| state.get("system"))
        .cloned()
        .unwrap_or(Value::Null)
}

// --------------------------------------------------------------------------- //
// Panes
// --------------------------------------------------------------------------- //

pub fn panes(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    let Some(world) = s.gm_world.as_ref() else {
        let waiting = col()
            .w_full()
            .gap(8.0)
            .px(12.0)
            .pt(12.0)
            .child(section(k, "World"))
            .child(faint(
                k,
                if s.status.is_empty() {
                    "Reading the whole world from the table."
                } else {
                    &s.status
                },
            ))
            .key("gm-waiting");
        let empty = json!({});
        return (
            col()
                .w(BROWSER_W)
                .h_full()
                .fill(shell::color("#101720"))
                .border(1.0, shell::color("#E8DCC8").alpha(0.06))
                .child(waiting),
            stage(s, k, &empty, layer),
            inspector(s, k, &empty, layer),
        );
    };
    (
        browser(s, k, world),
        stage(s, k, world, layer),
        inspector(s, k, world, layer),
    )
}

fn browser(s: &Studio, k: &Kit, world: &Value) -> El {
    let query = s.gm.search.text.trim().to_lowercase();
    let mut list = col().w_full().gap(10.0).px(12.0).pb(16.0);
    if let Some(prompt) = world.get("procedure_prompt").filter(|p| p.is_object()) {
        let token = st(prompt, "decision");
        let key = format!("@gm-answer-{token}");
        let draft = key.clone();
        let low = prompt["min"].as_i64().unwrap_or(-9999);
        let high = prompt["max"].as_i64().unwrap_or(9999);
        if low <= high {
            let number = s
                .drafts
                .get(&key)
                .and_then(|d| d.text.parse::<i64>().ok())
                .unwrap_or(4)
                .clamp(low, high);
            let mut decision = col()
                .w_full()
                .gap(6.0)
                .child(section(k, "Table decision"))
                .child(line(k, &st(prompt, "actor")))
                .child(line(k, &st(prompt, "prompt")));
            if let Some(options) = prompt["allowed"].as_array().filter(|a| !a.is_empty()) {
                for option in options {
                    // An answer can carry a name of its own.
                    let value = option.get("value").unwrap_or(option);
                    let name = option.get("label").unwrap_or(value);
                    let name = name
                        .as_str()
                        .map_or_else(|| name.to_string(), str::to_string);
                    decision = decision.child(act(
                        k,
                        &name,
                        format!("{key}-{value}"),
                        json!({"op":"procedure_answer","decision":token,"value":value}),
                    ));
                }
            } else {
                decision = decision
                    .child(crate::pickers::number(
                        k,
                        s,
                        &format!("{key}-input"),
                        "Value",
                        number,
                        low..=high,
                        move |s, n| s.draft_mut(&draft).text = n.to_string(),
                    ))
                    .child(act_main(
                        k,
                        &format!("Resolve with {number}"),
                        key,
                        json!({"op":"procedure_answer","decision":token,"value":number}),
                    ));
            }
            list = list.child(decision);
        }
    }
    for (kind, title) in SECTIONS {
        let items: Vec<&Value> = rows(world, collection(kind))
            .iter()
            .filter(|row| query.is_empty() || row_name(kind, row).to_lowercase().contains(&query))
            .collect();
        if items.is_empty() && !query.is_empty() {
            continue;
        }
        let closed = s.gm.closed.contains(kind) && query.is_empty();
        let head = rune::row()
            .w_full()
            .items_center()
            .gap(6.0)
            .child(
                text(if closed { "▸" } else { "▾" })
                    .font(small(k, 13.0, 600.0))
                    .color(shell::muted()),
            )
            .child(
                text(title.to_string())
                    .font(shell::small_caps(k, 13.0))
                    .color(shell::dark_kicker())
                    .grow(1.0),
            )
            .child(
                text(items.len().to_string())
                    .font(small(k, 13.0, 600.0))
                    .color(shell::muted()),
            )
            .on_press(move |s: &mut Studio| s.gm_toggle_section(kind))
            .key(format!("gm-section-{kind}"));
        let mut block = col().w_full().gap(2.0).child(head);
        if !closed {
            for item in items {
                block = block.child(browser_row(s, k, world, kind, item));
            }
        }
        list = list.child(block);
    }
    let search = TextInput::new(&s.gm.search)
        .label("Find")
        .placeholder("Find anything…")
        .width(None)
        .on_edit(|s: &mut Studio| &mut s.gm.search)
        .build(k)
        .key("gm-search");
    col()
        .w(BROWSER_W)
        .h_full()
        .min_h(0.0)
        .fill(shell::ink_deep())
        .border_sides([0.0, 1.0, 0.0, 0.0], crate::parts::line(k))
        .child(
            col()
                .w_full()
                .px(12.0)
                .pt(10.0)
                .pb(8.0)
                .gap(6.0)
                .child(section(k, "World"))
                .child(search),
        )
        .child(shell::scrolling(list).grow(1.0).min_h(0.0))
        .key("gm-browser")
}

/// The design system's warning and danger text on ink.
const WARM: &str = "#E6C27A";
const ALARM: &str = "#F0A090";

fn browser_row(s: &Studio, k: &Kit, world: &Value, kind: &'static str, item: &Value) -> El {
    let id = row_id(kind, item);
    let on =
        s.gm.pick
            .as_ref()
            .is_some_and(|(pk, pid)| pk == kind && *pid == id);
    let mut meta = String::new();
    // Most rows carry a plain note. Only what the GM must not miss takes a colour.
    let mut tone = shell::muted();
    match kind {
        "party" | "enemies" | "npcs" => {
            if let (Some(hp), Some(max)) = (num(item, "hp"), num(item, "max_hp")) {
                meta = format!("{hp}/{max}");
            }
            if kind == "enemies" && !flag(item, "alive") {
                meta = "down".into();
            }
        }
        // A place the players have not found is the usual case, so it is left bare.
        "locations" => {
            if flag(item, "here") {
                meta = "party here".into();
                tone = shell::color(WARM);
            } else if flag(item, "known") {
                meta = "seen".into();
            }
        }
        "encounters" => meta = st(item, "state"),
        "facts" => {
            if flag(item, "secret") {
                meta = "secret".into();
                tone = shell::color(ALARM);
            } else if rows(item, "known_by").is_empty() {
                meta = "unrevealed".into();
            }
        }
        "objectives" => meta = st(item, "status").replace('_', " "),
        "clocks" => {
            meta = format!(
                "{}/{}",
                num(item, "current").unwrap_or(0),
                num(item, "maximum").unwrap_or(0)
            )
        }
        "items" => {
            let holder = st(item, "holder");
            if !holder.is_empty() {
                meta = name_of(world, &holder);
            }
        }
        "bonds" => meta = st(item, "amount"),
        "bestiary" => meta = st(item, "tier"),
        _ => {}
    }
    let pick_id = id.clone();
    rune::row()
        .w_full()
        .gap(6.0)
        .items_center()
        .px(8.0)
        .py(6.0)
        .fill(if on {
            shell::bone().alpha(0.08)
        } else {
            shell::ink().alpha(0.0)
        })
        .border_sides(
            [0.0, 0.0, 0.0, 3.0],
            if on {
                shell::brass()
            } else {
                shell::ink().alpha(0.0)
            },
        )
        .child(
            text(row_name(kind, item))
                .font(small(k, 15.0, if on { 620.0 } else { 460.0 }))
                .color(if on { shell::bone() } else { shell::bone_2() })
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(text(meta).font(small(k, 13.0, 560.0)).color(tone).nowrap())
        .on_press(move |s: &mut Studio| s.gm_pick(kind, &pick_id))
        .key(format!("gm-row-{kind}-{id}"))
}

fn stage(s: &Studio, k: &Kit, world: &Value, layer: &mut Vec<El>) -> El {
    let mut tabs = rune::row()
        .w_full()
        .gap(24.0)
        .flex_wrap()
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k))
        .role("tablist")
        .focus_group();
    let mut pages: &[(&str, &str)] = &[];
    for (label, held) in STAGES {
        let on = held.iter().any(|(id, _)| s.gm.stage == *id);
        if on {
            pages = held;
        }
        // A tab opens on its first page, and is named for it in the keys.
        let id = held[0].0;
        tabs = tabs.child(
            col()
                .h(crate::parts::CONTROL_H)
                .justify_between()
                .role("tab")
                .label(label)
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .child(el().h(3.0))
                .child(
                    text(label)
                        .font(crate::parts::Type::Label.style(k))
                        .color(if on { shell::bone() } else { shell::muted() }),
                )
                .child(el().h(3.0).w_full().fill(if on {
                    shell::brass()
                } else {
                    shell::ink().alpha(0.0)
                }))
                .on_press(move |s: &mut Studio| {
                    if !on {
                        s.gm_stage(id)
                    }
                })
                .key(format!("gm-stage-{id}")),
        );
    }
    let body = match s.gm.stage.as_str() {
        "table" => crate::desk::table_rail(s, k),
        "combat" => shell::scrolling(combat(s, k, world, layer)),
        "map" => shell::scrolling(world_map(s, k, world)),
        "battle" => shell::scrolling(battle(s, k, world, layer)),
        "notes" => shell::scrolling(notes(s, k, world)),
        "tables" => shell::scrolling(tables(s, k, world)),
        "sound" => shell::scrolling(sound(s, k, world)),
        "show" => shell::scrolling(show(s, k, world)),
        _ => crate::desk::story_page(s, k),
    };
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(top_bar(s, k, world, layer))
        .child(
            rune::row()
                .w_full()
                .px(16.0)
                .pb(8.0)
                .child(tabs)
                .key("gm-stages"),
        )
        .children((pages.len() > 1).then(|| {
            rune::row()
                .w_full()
                .px(16.0)
                .pb(8.0)
                .child(crate::parts::switch(
                    k,
                    "gm-page",
                    pages,
                    &s.gm.stage,
                    |s: &mut Studio, id: &str| s.gm_stage(id),
                ))
        }))
        .child(body.grow(1.0).min_h(0.0).min_w(0.0))
        .key("gm-stage")
}

fn top_bar(s: &Studio, k: &Kit, world: &Value, layer: &mut Vec<El>) -> El {
    let desk = world.get("desk").cloned().unwrap_or(Value::Null);
    let curtain = desk
        .get("curtain")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let weather = desk
        .pointer("/weather/label")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    // One line says where the table stands: the fight, the date and the weather. Time
    // moves from one menu, not five buttons.
    let mut status = rune::row().gap(12.0).items_center().flex_wrap();
    if flag(world, "threat") {
        status = status.child(tag(
            k,
            &format!("Fight · round {}", num(world, "combat_round").unwrap_or(1)),
            ALARM,
        ));
    }
    status = status.child(
        text(st(world, "calendar_label"))
            .font(small(k, 15.0, 620.0))
            .color(shell::bone())
            .nowrap()
            .key("gm-clock"),
    );
    if !weather.is_empty() {
        status = status.child(
            text(weather)
                .font(small(k, 15.0, 420.0))
                .color(shell::muted())
                .nowrap(),
        );
    }
    let spans = [
        ("10", "10 minutes"),
        ("60", "1 hour"),
        ("480", "8 hours"),
        ("1440", "1 day"),
    ];
    let advance = menu(
        s,
        k,
        layer,
        "gm-time",
        "Advance time",
        "Advance time",
        spans
            .iter()
            .map(|(minutes, label)| (minutes.to_string(), label.to_string()))
            .collect(),
        |s: &mut Studio, minutes: &str| {
            // Like every other table action, time waits its turn.
            if crate::table::busy() {
                return;
            }
            if let Ok(minutes) = minutes.parse::<i64>() {
                s.gm_act(json!({"op": "time", "minutes": minutes}));
            }
        },
    );
    status = status.child(el().w(168.0).child(advance)).child(act(
        k,
        "Roll weather",
        "gm-weather".into(),
        json!({"op": "weather_roll"}),
    ));
    // The curtain is named for what it does, as the action the button will take.
    let seen = text(if curtain {
        "Players see a curtain"
    } else {
        "Players can see the table"
    })
    .font(small(k, 15.0, 420.0))
    .color(if curtain {
        shell::color(WARM)
    } else {
        shell::muted()
    })
    .nowrap()
    .key("gm-curtain-state");
    let curtain_button = crate::parts::button_gated(
        k,
        if curtain {
            crate::parts::Rank::Main
        } else {
            crate::parts::Rank::Normal
        },
        if curtain {
            "Show them the table"
        } else {
            "Hide it"
        },
        "gm-curtain",
        !crate::table::busy(),
        move |s: &mut Studio| s.gm_act(json!({"op": "curtain", "on": !curtain})),
    )
    .help(if curtain {
        "Players see nothing you show. Raise the curtain to reveal the table."
    } else {
        "Lower a curtain over the player screen while you set up."
    });
    let here = rows(world, "locations")
        .into_iter()
        .find(|place| flag(place, "here"))
        .map(|place| st(&place, "name"))
        .unwrap_or_default();
    let party_at = if here.is_empty() {
        "The party is between places".to_string()
    } else {
        format!("The party is at {here}")
    };
    col()
        .w_full()
        .px(16.0)
        .pt(12.0)
        .pb(8.0)
        .gap(8.0)
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(12.0)
                .child(
                    text(party_at)
                        .font(shell::serif(k, 21.0))
                        .color(shell::bone())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate_fade()
                        .key("gm-here"),
                )
                .child(el().shrink().child(crate::desk::face_switch(s, k))),
        )
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(12.0)
                .flex_wrap()
                .child(status.grow(1.0).min_w(0.0))
                .child(seen)
                .child(curtain_button),
        )
        .key("gm-top")
}

// --------------------------------------------------------------------------- //
// Inspector
// --------------------------------------------------------------------------- //

fn inspector(s: &Studio, k: &Kit, world: &Value, layer: &mut Vec<El>) -> El {
    let picked =
        s.gm.pick.as_ref().and_then(|(kind, id)| {
            find(world, kind, id).map(|row| (kind.as_str(), id.as_str(), row))
        });
    let body = match picked {
        None => overview(s, k, world),
        Some((kind, id, row)) => {
            let mut page = col()
                .w_full()
                .gap(12.0)
                .child(section(k, kind_label(kind)))
                .child(shell::stack_title(k, &row_name(kind, row)));
            page = match kind {
                "locations" => page.child(place_inspector(s, k, world, row, layer)),
                "npcs" => page.child(npc_inspector(s, k, world, row, layer)),
                "party" => page.child(pc_inspector(s, k, world, row, layer)),
                "enemies" => page.child(foe_inspector(s, k, world, row, layer)),
                "encounters" => page.child(encounter_inspector(k, world, row)),
                "items" => page.child(item_inspector(s, k, world, row, layer)),
                "facts" => page.child(fact_inspector(k, world, row)),
                "objectives" => page.child(objective_inspector(k, row)),
                "clocks" => page.child(clock_inspector(k, world, row)),
                "bonds" => page.child(bond_inspector(k, row)),
                "bestiary" => page.child(bestiary_inspector(s, k, world, row)),
                "library" => page.child(library_inspector(s, k, world, row)),
                "kit_items" => page.child(catalog_item_inspector(s, k, world, row)),
                _ => page,
            };
            let name = row_name(kind, row);
            page.child(backlinks(k, world, &name))
                .key(format!("gm-inspect-{kind}-{id}"))
        }
    };
    shell::scrolling(
        col()
            .w_full()
            .px(16.0)
            .py(14.0)
            .child(shell::kicker(k, "Rehearsal"))
            .child(body),
    )
    .key("gm-inspector")
}

fn kind_label(kind: &str) -> &'static str {
    match kind {
        "locations" => "Place",
        "npcs" => "Person",
        "party" => "Player character",
        "enemies" => "Foe",
        "encounters" => "Encounter",
        "items" => "Item",
        "facts" => "Fact",
        "objectives" => "Objective",
        "clocks" => "Clock",
        "bonds" => "Bond",
        "bestiary" => "Bestiary",
        "library" => "NPC library",
        "kit_items" => "Item catalog",
        _ => "Entry",
    }
}

fn overview(s: &Studio, k: &Kit, world: &Value) -> El {
    let place = find(world, "locations", &here(world))
        .map(|row| st(row, "name"))
        .unwrap_or_default();
    let mut page = col()
        .w_full()
        .gap(10.0)
        .child(section(k, "At the table"))
        .child(shell::stack_title(
            k,
            if place.is_empty() {
                "Nowhere yet"
            } else {
                &place
            },
        ))
        .child(faint(
            k,
            "Pick anything in the world to open it here. Every name links to the next thing.",
        ));
    let ids: Vec<Value> = rows(world, "party")
        .iter()
        .map(|row| Value::String(st(row, "id")))
        .collect();
    page = page.child(section(k, "Party")).child(links(k, world, &ids));
    if world.get("test_hooks") == Some(&json!(true)) {
        page = page.child(
            Button::new("Fail the next save")
                .variant(ButtonVariant::Submit)
                .disabled(crate::table::busy())
                .on_press(|s: &mut Studio| {
                    s.desk_act("/api/gm/fail-save", json!({}));
                })
                .build(k)
                .key("gm-fail-save"),
        );
    }
    let typed = !s.gm.fact.text.trim().is_empty();
    let note_fact = |label: &str, key: &str, secret: bool, reveal: bool| {
        Button::new(label)
            .variant(if reveal {
                ButtonVariant::Outline
            } else {
                ButtonVariant::Submit
            })
            .disabled(!typed)
            .on_press(move |s: &mut Studio| {
                let text = s.gm.fact.text.trim().to_string();
                if !text.is_empty() {
                    s.gm_act(
                        json!({"op": "add_fact", "text": text, "secret": secret, "reveal": reveal}),
                    );
                    s.gm.fact = rune::TextEdit::new("");
                }
            })
            .build(k)
            .key(key.to_string())
    };
    page = page
        .child(section(k, "New fact"))
        .child(
            TextArea::new(&s.gm.fact)
                .label("Fact")
                .placeholder("The innkeeper is the cult's lookout.")
                .rows(3)
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.gm.fact)
                .build(k)
                .key("gm-fact"),
        )
        .child(
            wrap()
                .child(note_fact("Keep secret", "gm-fact-secret", true, false))
                .child(note_fact("Tell everyone", "gm-fact-tell", false, true)),
        );
    let events = rows(world, "events");
    if !events.is_empty() {
        let mut log = col().w_full().gap(3.0);
        for event in events.iter().rev().take(12) {
            log = log.child(faint(k, &st(event, "text")));
        }
        page = page.child(section(k, "Lately")).child(log);
    }
    page.key("gm-overview")
}

fn backlinks(k: &Kit, world: &Value, name: &str) -> El {
    let needle = format!("[[{}]]", name.to_lowercase());
    let notes: Vec<&Value> = world
        .pointer("/desk/notes")
        .and_then(Value::as_array)
        .map(|notes| {
            notes
                .iter()
                .filter(|note| st(note, "body").to_lowercase().contains(&needle))
                .collect()
        })
        .unwrap_or_default();
    if notes.is_empty() {
        return col();
    }
    let mut line = wrap();
    for note in notes {
        let id = st(note, "id");
        line = line.child(
            Button::new(st(note, "title"))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut Studio| s.gm_open_note(Some(&id)))
                .build(k)
                .key(format!("gm-backlink-{}", st(note, "id"))),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(section(k, "In your notes"))
        .child(line)
}

/// Every number the book gives somebody, moved by the amount above.
fn number_controls(s: &Studio, k: &Kit, row: &Value) -> El {
    let id = st(row, "id");
    let amount = s.gm_amount();
    let health = st(row, "health");
    let numbers: Vec<&Value> = rows(row, "numbers")
        .iter()
        .filter(|number| st(number, "id") != health)
        .collect();
    if numbers.is_empty() {
        return col();
    }
    let mut list = col().w_full().gap(4.0);
    for number in numbers {
        let resource = st(number, "id");
        let step = |by: i64| json!({"op": "number", "target": id, "resource": resource, "by": by});
        list = list.child(
            rune::row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(line(k, &st(number, "label")).grow(1.0))
                .child(
                    text(st(number, "current"))
                        .font(small(k, 13.0, 650.0))
                        .color(shell::bone()),
                )
                .child(act(
                    k,
                    &format!("−{amount}"),
                    format!("gm-less-{id}-{resource}"),
                    step(-amount),
                ))
                .child(act(
                    k,
                    &format!("+{amount}"),
                    format!("gm-more-{id}-{resource}"),
                    step(amount),
                )),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .child(section(k, "Numbers"))
        .child(list)
}

fn hp_controls(s: &Studio, k: &Kit, row: &Value) -> El {
    let id = st(row, "id");
    let hp = num(row, "hp").unwrap_or(0);
    let max = num(row, "max_hp").unwrap_or(hp);
    let known = num(row, "hp").is_some() || rows(row, "numbers").is_empty();
    let amount = s.gm_amount();
    let field = TextInput::new(&s.gm.amount)
        .label("Amount")
        .placeholder("1")
        .width(Some(64.0))
        .on_edit(|s: &mut Studio| &mut s.gm.amount)
        .build(k)
        .key("gm-amount");
    // A book without health still has numbers to move by this amount.
    if !known {
        return wrap().child(field);
    }
    col()
        .w_full()
        .gap(6.0)
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(8.0)
                .child(
                    text(format!("{hp} / {max} HP"))
                        .font(small(k, 14.0, 650.0))
                        .color(shell::bone()),
                )
                .child(health_bar(hp, max, 120.0)),
        )
        .child(
            wrap()
                .child(field)
                .child(act(
                    k,
                    &format!("Hurt {amount}"),
                    format!("gm-hurt-{id}"),
                    json!({"op": "damage", "target": id, "amount": amount}),
                ))
                .child(act(
                    k,
                    &format!("Heal {amount}"),
                    format!("gm-heal-{id}"),
                    json!({"op": "heal", "target": id, "amount": amount}),
                ))
                .child(act(
                    k,
                    "Full",
                    format!("gm-full-{id}"),
                    json!({"op": "set_hp", "target": id, "hp": max}),
                )),
        )
}

fn condition_controls(s: &Studio, k: &Kit, world: &Value, row: &Value) -> El {
    let id = st(row, "id");
    if by_the_book(world) && rows(world, "conditions").is_empty() {
        return col();
    }
    let mut chips = wrap();
    for cond in rows(row, "conditions").iter().filter_map(Value::as_str) {
        let body = json!({"op": "condition", "target": id, "remove": cond});
        chips = chips.child(
            rune::row()
                .gap(4.0)
                .items_center()
                .child(tag(k, cond, "#C6A15A"))
                .child(act(k, "×", format!("gm-uncond-{id}-{cond}"), body)),
        );
    }
    if by_the_book(world) {
        let mut offered = wrap();
        for known in rows(world, "conditions") {
            let label = st(known, "label");
            if !rows(row, "conditions")
                .iter()
                .any(|held| held == label.as_str())
            {
                let body = json!({"op": "condition", "target": id, "add": st(known, "id")});
                let key = format!("gm-cond-{id}-{}", st(known, "id"));
                offered = offered.child(act(k, &label, key, body));
            }
        }
        return col()
            .w_full()
            .gap(6.0)
            .child(section(k, "Conditions"))
            .child(chips)
            .child(faint(k, "Add one"))
            .child(offered);
    }
    let typed = s.gm.condition.text.trim().to_string();
    let add = Button::new("Add")
        .variant(ButtonVariant::Outline)
        .disabled(typed.is_empty())
        .on_press({
            let id = id.clone();
            move |s: &mut Studio| {
                let cond = s.gm.condition.text.trim().to_string();
                if !cond.is_empty() {
                    s.gm_act(json!({"op": "condition", "target": id, "add": cond}));
                    s.gm.condition = rune::TextEdit::new("");
                }
            }
        })
        .build(k)
        .key(format!("gm-cond-add-{id}"));
    col()
        .w_full()
        .gap(6.0)
        .child(section(k, "Conditions"))
        .child(chips)
        .child(
            rune::row()
                .w_full()
                .gap(6.0)
                .items_end()
                .child(
                    TextInput::new(&s.gm.condition)
                        .label("Condition")
                        .placeholder("stunned, prone, frightened…")
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.gm.condition)
                        .build(k)
                        .grow(1.0)
                        .key("gm-condition"),
                )
                .child(add),
        )
}

fn show_card_button(k: &Kit, id: &str) -> El {
    act(
        k,
        "Show to players",
        format!("gm-show-card-{id}"),
        json!({"op": "show", "kind": "card", "ref": id}),
    )
}

fn move_menu(s: &Studio, k: &Kit, layer: &mut Vec<El>, world: &Value, id: &str, label: &str) -> El {
    let target = id.to_string();
    menu(
        s,
        k,
        layer,
        &format!("gm-place-{id}"),
        label,
        "Pick a place…",
        place_options(world),
        move |s, place| {
            s.gm_act(json!({"op": "place", "target": target, "location": place}));
        },
    )
}

fn place_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value, layer: &mut Vec<El>) -> El {
    let id = st(row, "id");
    let mut page = col().w_full().gap(12.0);
    if let Some(pixels) = art(&st(row, "art"), 300.0) {
        page = page.child(
            el().w_full()
                .h(150.0)
                .radius(8.0)
                .clip_soft(0.0)
                .pixels_fit(&pixels, SurfaceFit::Fill),
        );
    }
    let mut marks = wrap();
    if flag(row, "here") {
        marks = marks.child(tag(k, "Party here", "#E2C27A"));
    }
    marks = marks.child(if flag(row, "known") {
        tag(k, "Known to players", "#8FB3D9")
    } else {
        tag(k, "Unknown to players", "#7D756B")
    });
    if flag(row, "visited") {
        marks = marks.child(tag(k, "Visited", "#B9C98A"));
    }
    page = page.child(marks).child(line(k, &st(row, "description")));
    let mut moves = wrap();
    if !flag(row, "here") {
        moves = moves
            .child(act_main(
                k,
                "Travel here",
                format!("gm-travel-{id}"),
                json!({"op": "travel", "location": id}),
            ))
            .child(act(
                k,
                "Move party here",
                format!("gm-teleport-{id}"),
                json!({"op": "teleport", "location": id}),
            ));
    }
    if !flag(row, "known") {
        moves = moves.child(act(
            k,
            "Reveal on the map",
            format!("gm-reveal-place-{id}"),
            json!({"op": "reveal_place", "location": id}),
        ));
    }
    let open_battle = id.clone();
    moves = moves.child(
        Button::new("Battle map")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| {
                s.gm.battle_at = open_battle.clone();
                s.gm_stage("battle");
            })
            .build(k)
            .key(format!("gm-open-battle-{id}")),
    );
    moves = moves.child(act(
        k,
        "Show to players",
        format!("gm-show-place-{id}"),
        json!({"op": "show", "kind": "handout", "title": st(row, "name"), "text": st(row, "description"), "art": st(row, "art")}),
    ));
    page = page.child(moves);
    let env = st(row, "environment");
    let mut climate = wrap();
    for (value, label) in climates(world) {
        let body = json!({"op": "environment", "location": id, "environment": value});
        climate = climate.child(
            Button::new(label.as_str())
                .variant(if env == value {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.gm_act(body.clone()))
                .build(k)
                .key(format!("gm-env-{id}-{label}")),
        );
    }
    if !by_the_book(world) || !rows(world, "climates").is_empty() {
        page = page.child(section(k, "Climate")).child(climate);
    }
    let exits: Vec<Value> = rows(row, "exits")
        .iter()
        .map(|x| Value::String(st(x, "id")))
        .collect();
    if !exits.is_empty() {
        page = page
            .child(section(k, "Ways out"))
            .child(links(k, world, &exits));
    }
    for (key, title) in [
        ("npcs", "People here"),
        ("enemies", "Foes here"),
        ("items", "Lying here"),
        ("encounters", "Encounters staged here"),
    ] {
        let ids = rows(row, key);
        if !ids.is_empty() {
            page = page.child(section(k, title)).child(links(k, world, ids));
        }
    }
    let bestiary: Vec<(String, String)> = rows(world, "bestiary")
        .iter()
        .map(|b| (st(b, "id"), st(b, "name")))
        .collect();
    if !bestiary.is_empty() {
        let at = id.clone();
        page = page.child(menu(
            s,
            k,
            layer,
            &format!("gm-spawn-{id}"),
            "Place a foe",
            "From the bestiary…",
            bestiary,
            move |s, template| {
                s.gm_act(json!({"op": "spawn", "template": template, "location": at}));
            },
        ));
    }
    let features = rows(row, "features");
    if !features.is_empty() {
        let mut list = col().w_full().gap(6.0);
        for feature in features {
            list = list.child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(
                        text(st(feature, "name"))
                            .font(small(k, 12.5, 650.0))
                            .color(shell::bone()),
                    )
                    .child(faint(k, &st(feature, "text"))),
            );
        }
        page = page.child(section(k, "Features")).child(list);
    }
    let clocks = rows(row, "clocks");
    if !clocks.is_empty() {
        page = page.child(section(k, "Clocks"));
        for clock in clocks {
            page = page.child(clock_row(k, world, clock));
        }
    }
    let ambience = st(row, "ambience");
    let music = st(row, "music");
    if !ambience.is_empty() || !music.is_empty() {
        page = page.child(section(k, "Sound")).child(faint(
            k,
            &format!(
                "{}{}",
                if ambience.is_empty() {
                    String::new()
                } else {
                    format!("Ambience: {ambience}. ")
                },
                if music.is_empty() {
                    String::new()
                } else {
                    format!("Music: {music}.")
                },
            ),
        ));
    }
    let pos = rows(row, "pos");
    if pos.len() == 2 {
        let (x, y) = (
            pos[0].as_f64().unwrap_or(0.5),
            pos[1].as_f64().unwrap_or(0.5),
        );
        let mut nudges = wrap();
        for (label, dx, dy) in [
            ("←", -0.04, 0.0),
            ("→", 0.04, 0.0),
            ("↑", 0.0, -0.05),
            ("↓", 0.0, 0.05),
        ] {
            nudges = nudges.child(act(
                k,
                label,
                format!("gm-pos-{id}-{label}"),
                json!({"op": "map_pos", "location": id, "x": x + dx, "y": y + dy}),
            ));
        }
        page = page.child(section(k, "On the map")).child(nudges);
    }
    page
}

fn npc_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value, layer: &mut Vec<El>) -> El {
    let id = st(row, "id");
    let mut page = col().w_full().gap(12.0);
    page = page.child(crate::desk::kit_card_for(
        s,
        k,
        &system(s),
        "npcs",
        row,
        0.72,
        None,
    ));
    for (key, title) in [
        ("personality", "Personality"),
        ("motivations", "Wants"),
        ("notes", "Notes"),
    ] {
        let value = st(row, key);
        if !value.is_empty() {
            page = page.child(section(k, title)).child(line(k, &value));
        }
    }
    for (key, title) in [("knowledge", "Knows"), ("relationships", "Ties")] {
        let items = rows(row, key);
        if !items.is_empty() {
            let mut list = col().w_full().gap(3.0);
            for item in items.iter().filter_map(Value::as_str) {
                list = list.child(line(k, &format!("· {item}")));
            }
            page = page.child(section(k, title)).child(list);
        }
    }
    let at = st(row, "location");
    page = page.child(section(k, "Where")).child(if at.is_empty() {
        faint(k, "Offstage")
    } else {
        link(k, world, &at)
    });
    page = page.child(move_menu(s, k, layer, world, &id, "Move to"));
    if num(row, "max_hp").is_some() {
        page = page.child(hp_controls(s, k, row));
    }
    let mut buttons = wrap().child(show_card_button(k, &id));
    if flag(row, "generated") {
        buttons = buttons.child(act(
            k,
            "Remove",
            format!("gm-remove-{id}"),
            json!({"op": "remove", "target": id}),
        ));
    }
    page.child(buttons)
}

fn pc_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value, layer: &mut Vec<El>) -> El {
    let id = st(row, "id");
    let mut page = col().w_full().gap(12.0).child(hp_controls(s, k, row));
    if let (Some(san), Some(max)) = (num(row, "sanity"), num(row, "max_sanity")) {
        page = page.child(line(k, &format!("Sanity {san} / {max}")));
    }
    page = page.child(condition_controls(s, k, world, row).child(number_controls(s, k, row)));
    let mut pack = col().w_full().gap(4.0);
    for item in rows(row, "inventory") {
        let item_id = st(item, "id");
        pack = pack.child(
            rune::row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(if find(world, "items", &item_id).is_some() {
                    link(k, world, &item_id)
                } else {
                    line(k, &st(item, "name"))
                })
                .child(el().grow(1.0))
                .child(act(
                    k,
                    "Take",
                    format!("gm-take-{id}-{item_id}"),
                    json!({"op": "take_away", "from": id, "item": item_id}),
                )),
        );
    }
    page = page.child(section(k, "Carrying")).child(pack);
    let mut gifts: Vec<(String, String)> = rows(world, "kit_items")
        .iter()
        .map(|r| (st(r, "id"), st(r, "name")))
        .collect();
    gifts.extend(
        rows(world, "items")
            .iter()
            .filter(|r| st(r, "holder") != id)
            .map(|r| (st(r, "id"), format!("{} (scenario)", st(r, "name")))),
    );
    let to = id.clone();
    page = page.child(menu(
        s,
        k,
        layer,
        &format!("gm-give-{id}"),
        "Give an item",
        "Pick an item…",
        gifts,
        move |s, item| {
            s.gm_act(json!({"op": "give", "to": to, "item": item}));
        },
    ));
    let facts: Vec<(String, String)> = rows(world, "facts")
        .iter()
        .filter(|f| {
            !rows(f, "known_by")
                .iter()
                .any(|who| who.as_str() == Some(id.as_str()))
        })
        .map(|f| (st(f, "id"), row_name("facts", f)))
        .collect();
    if !facts.is_empty() {
        let to = id.clone();
        page = page.child(menu(
            s,
            k,
            layer,
            &format!("gm-tell-{id}"),
            "Tell them a fact",
            "Pick a fact…",
            facts,
            move |s, fact| {
                s.gm_act(json!({"op": "reveal_fact", "fact": fact, "to": to}));
            },
        ));
    }
    page.child(faint(
        k,
        &format!("Knows {} places.", rows(row, "known_places").len()),
    ))
}

fn foe_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value, layer: &mut Vec<El>) -> El {
    let id = st(row, "id");
    let hp = num(row, "hp").unwrap_or(0);
    let max = num(row, "max_hp").unwrap_or(hp);
    let alive = flag(row, "alive");
    let mut page = col().w_full().gap(12.0).child(crate::desk::kit_card_for(
        s,
        k,
        &system(s),
        "enemies",
        row,
        0.8,
        Some((hp, max)),
    ));
    let mut marks = wrap();
    if !st(row, "tier").is_empty() {
        marks = marks.child(tag(k, &st(row, "tier"), "#C6A15A"));
    }
    marks = marks.child(if flag(row, "seen") {
        tag(k, "Players have seen it", "#8FB3D9")
    } else {
        tag(k, "Not yet seen", "#7D756B")
    });
    if !alive {
        marks = marks.child(tag(k, "Down", "#B8483A"));
    }
    page = page
        .child(marks)
        .child(hp_controls(s, k, row))
        .child(condition_controls(s, k, world, row).child(number_controls(s, k, row)));
    let mut buttons = wrap();
    buttons = if alive {
        buttons.child(act(
            k,
            "Defeat",
            format!("gm-defeat-{id}"),
            // The book's own rules say what follows when its health runs out.
            if by_the_book(world) && num(row, "hp").is_some() {
                json!({"op": "set_hp", "target": id, "hp": 0})
            } else {
                json!({"op": "defeat", "target": id})
            },
        ))
    } else {
        buttons.child(act(
            k,
            "Revive",
            format!("gm-revive-{id}"),
            json!({"op": "revive", "target": id}),
        ))
    };
    buttons = buttons
        .child(act(
            k,
            "Another like it",
            format!("gm-copy-{id}"),
            json!({"op": "spawn", "copy": id, "location": st(row, "location")}),
        ))
        .child(show_card_button(k, &id))
        .child(act(
            k,
            "Remove",
            format!("gm-remove-{id}"),
            json!({"op": "remove", "target": id}),
        ));
    page = page.child(buttons);
    let at = st(row, "location");
    page = page.child(section(k, "Where")).child(if at.is_empty() {
        faint(k, "Offstage")
    } else {
        link(k, world, &at)
    });
    let encounter = st(row, "encounter");
    if !encounter.is_empty() {
        page = page.child(link(k, world, &encounter));
    }
    page = page.child(move_menu(s, k, layer, world, &id, "Move to"));
    let attacks = rows(row, "attack_table");
    if !attacks.is_empty() {
        let mut list = col().w_full().gap(3.0);
        for attack in attacks {
            list = list.child(line(
                k,
                &format!(
                    "{}  {}  {}",
                    st(attack, "band"),
                    st(attack, "name"),
                    st(attack, "damage")
                ),
            ));
        }
        page = page.child(section(k, "Attacks")).child(list);
    } else if !by_the_book(world) {
        page = page.child(faint(
            k,
            &format!(
                "AC {} · to hit {} · damage {}",
                st(row, "ac"),
                st(row, "to_hit"),
                st(row, "damage")
            ),
        ));
    }
    let marks = rows(row, "weak_points");
    if !marks.is_empty() {
        let mut list = col().w_full().gap(3.0);
        for mark in marks {
            list = list.child(line(
                k,
                &format!("{} — {}", st(mark, "name"), st(mark, "text")),
            ));
        }
        page = page.child(section(k, "Weak points")).child(list);
    }
    let journal = st(row, "journal");
    if !journal.is_empty() {
        page = page.child(section(k, "Notes")).child(line(k, &journal));
    }
    page
}

fn encounter_inspector(k: &Kit, world: &Value, row: &Value) -> El {
    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(tag(k, &st(row, "state"), "#C6A15A"));
    for (key, title) in [("trigger", "Trigger"), ("note", "Note")] {
        let value = st(row, key);
        if !value.is_empty() {
            page = page.child(section(k, title)).child(line(k, &value));
        }
    }
    let at = st(row, "location");
    if !at.is_empty() {
        page = page
            .child(section(k, "Staged at"))
            .child(link(k, world, &at));
        if at != here(world) {
            page = page.child(act_main(
                k,
                "Take the party there",
                format!("gm-enc-go-{}", st(row, "id")),
                json!({"op": "teleport", "location": at}),
            ));
        } else if st(row, "state") == "waiting" && !by_the_book(world) {
            page = page.child(act_main(
                k,
                "Start the fight",
                format!("gm-enc-fight-{}", st(row, "id")),
                json!({"op": "start_fight"}),
            ));
        }
    } else {
        page = page.child(faint(
            k,
            "No place is set. Place its foes from their entries to bring it on.",
        ));
    }
    if by_the_book(world) && at != here(world) {
        page = page.child(act(
            k,
            "Bring it to the party",
            format!("gm-enc-bring-{}", st(row, "id")),
            json!({"op": "start_fight", "encounter": st(row, "id")}),
        ));
    }
    page.child(section(k, "Foes"))
        .child(links(k, world, rows(row, "enemies")))
}

fn item_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value, layer: &mut Vec<El>) -> El {
    let id = st(row, "id");
    let mut page = col().w_full().gap(12.0).child(crate::desk::kit_card_for(
        s,
        k,
        &system(s),
        "items",
        row,
        0.72,
        None,
    ));
    let holder = st(row, "holder");
    let at = st(row, "at");
    page = page
        .child(section(k, "Where"))
        .child(if !holder.is_empty() {
            rune::row()
                .gap(6.0)
                .items_center()
                .child(faint(k, "Carried by"))
                .child(link(k, world, &holder))
        } else if !at.is_empty() {
            rune::row()
                .gap(6.0)
                .items_center()
                .child(faint(k, "Lying at"))
                .child(link(k, world, &at))
                .child(if flag(row, "revealed") {
                    tag(k, "Spotted", "#8FB3D9")
                } else {
                    tag(k, "Hidden", "#7D756B")
                })
        } else {
            faint(k, "Offstage")
        });
    let mut give = wrap();
    for pc in rows(world, "party") {
        let pc_id = st(pc, "id");
        if pc_id != holder {
            give = give.child(act(
                k,
                &format!("Give to {}", st(pc, "name")),
                format!("gm-give-{id}-{pc_id}"),
                json!({"op": "give", "to": pc_id, "item": id}),
            ));
        }
    }
    page = page.child(give.child(show_card_button(k, &id)));
    page = page.child(move_menu(s, k, layer, world, &id, "Put it at"));
    let notes = st(row, "notes");
    if !notes.is_empty() {
        page = page.child(section(k, "Notes")).child(line(k, &notes));
    }
    page
}

fn fact_inspector(k: &Kit, world: &Value, row: &Value) -> El {
    let id = st(row, "id");
    let known = rows(row, "known_by");
    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(if flag(row, "secret") {
            tag(k, "GM secret", "#D27A63")
        } else {
            tag(k, &st(row, "kind"), "#BBB0A0")
        })
        .child(line(k, &st(row, "text")));
    page = page.child(section(k, "Known by"));
    page = page.child(if known.is_empty() {
        faint(k, "Nobody yet.")
    } else {
        links(k, world, known)
    });
    let mut buttons = wrap().child(act_main(
        k,
        "Reveal to everyone",
        format!("gm-reveal-{id}"),
        json!({"op": "reveal_fact", "fact": id, "to": "all"}),
    ));
    for pc in rows(world, "party") {
        let pc_id = st(pc, "id");
        if !known.iter().any(|who| who.as_str() == Some(pc_id.as_str())) {
            buttons = buttons.child(act(
                k,
                &format!("Tell {}", st(pc, "name")),
                format!("gm-reveal-{id}-{pc_id}"),
                json!({"op": "reveal_fact", "fact": id, "to": pc_id}),
            ));
        }
    }
    page.child(buttons)
}

fn objective_inspector(k: &Kit, row: &Value) -> El {
    let name = st(row, "name");
    let status = st(row, "status");
    let mut buttons = wrap();
    for (value, label) in [
        ("open", "Open"),
        ("in_progress", "In progress"),
        ("complete", "Complete"),
        ("failed", "Failed"),
    ] {
        let body = json!({"op": "objective", "name": name, "status": value});
        buttons = buttons.child(
            Button::new(label)
                .variant(if status == value {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.gm_act(body.clone()))
                .build(k)
                .key(format!("gm-objective-{value}")),
        );
    }
    let mut page = col().w_full().gap(12.0);
    let description = st(row, "description");
    if !description.is_empty() {
        page = page.child(line(k, &description));
    }
    page.child(buttons)
}

fn clock_row(k: &Kit, world: &Value, clock: &Value) -> El {
    let owner = st(clock, "owner");
    let id = st(clock, "id");
    let cur = num(clock, "current").unwrap_or(0);
    let max = num(clock, "maximum").unwrap_or(0).max(1);
    let mut segments = rune::row().gap(2.0);
    for i in 0..max.min(16) {
        segments = segments.child(el().w(10.0).h(10.0).radius(2.0).fill(if i < cur {
            shell::brass()
        } else {
            shell::ink_deep()
        }));
    }
    let _ = world;
    col()
        .w_full()
        .gap(4.0)
        .child(
            rune::row()
                .w_full()
                .gap(6.0)
                .items_center()
                .child(
                    text(st(clock, "label"))
                        .font(small(k, 12.5, 620.0))
                        .color(shell::bone())
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    text(format!("{cur}/{max}"))
                        .font(small(k, 11.0, 600.0))
                        .color(shell::muted()),
                ),
        )
        .child(
            wrap()
                .child(segments)
                .child(act(
                    k,
                    "−1",
                    format!("gm-clock-down-{owner}-{id}"),
                    json!({"op": "clock", "owner": owner, "clock": id, "amount": -1}),
                ))
                .child(act(
                    k,
                    "+1",
                    format!("gm-clock-up-{owner}-{id}"),
                    json!({"op": "clock", "owner": owner, "clock": id, "amount": 1}),
                ))
                .child(act(
                    k,
                    "Reset",
                    format!("gm-clock-reset-{owner}-{id}"),
                    json!({"op": "clock_reset", "owner": owner, "clock": id}),
                )),
        )
}

fn clock_inspector(k: &Kit, world: &Value, row: &Value) -> El {
    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(clock_row(k, world, row))
        .child(
            rune::row()
                .gap(6.0)
                .items_center()
                .child(faint(k, "On"))
                .child(link(k, world, &st(row, "owner"))),
        );
    let beats = rows(row, "beats");
    if !beats.is_empty() {
        let mut list = col().w_full().gap(4.0);
        let cur = num(row, "current").unwrap_or(0);
        for beat in beats {
            let after = num(beat, "after").unwrap_or(0);
            let done = after <= cur;
            list = list.child(
                text(format!(
                    "{} {after}: {} {}",
                    if done { "✓" } else { "·" },
                    st(beat, "op"),
                    st(beat, "text")
                ))
                .font(small(k, 11.5, 440.0))
                .color(if done {
                    shell::muted()
                } else {
                    shell::bone_2()
                })
                .wrap()
                .w_full()
                .min_w(0.0),
            );
        }
        page = page.child(section(k, "Beats")).child(list);
    }
    page
}

/// What one character holds over another, which the GM can change or end.
fn bond_inspector(k: &Kit, row: &Value) -> El {
    let amount = num(row, "amount").unwrap_or(0);
    let change = |more: Value| {
        let mut command = json!({"op": "bond", "bond": row["bond"], "target": row["by"],
            "about": row["to"]});
        for (key, value) in more.as_object().into_iter().flatten() {
            command[key] = value.clone();
        }
        command
    };
    let press =
        |label: &str, key: &str, more: Value| act(k, label, format!("gm-bond-{key}"), change(more));
    let mut buttons = wrap().child(press("One more", "more", json!({"amount": 1})));
    if amount > 0 {
        buttons = buttons
            .child(press("One less", "less", json!({"amount": -1})))
            .child(press("End it", "end", json!({"end": true})));
    }
    col()
        .w_full()
        .gap(12.0)
        .child(faint(k, &format!("Worth {amount}")))
        .child(buttons)
}

fn bestiary_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value) -> El {
    let id = st(row, "id");
    let at = here(world);
    let mut buttons = wrap();
    for n in [1, 2, 3] {
        buttons = buttons.child(act(
            k,
            &format!("Place {n} with the party"),
            format!("gm-spawn-{id}-{n}"),
            json!({"op": "spawn", "template": id, "count": n, "location": at}),
        ));
    }
    let live: Vec<Value> = rows(world, "enemies")
        .iter()
        .filter(|e| st(e, "template") == id)
        .map(|e| Value::String(st(e, "id")))
        .collect();
    let mut page = col()
        .w_full()
        .gap(12.0)
        .child(crate::desk::kit_card_for(
            s,
            k,
            &system(s),
            "enemies",
            row,
            0.8,
            None,
        ))
        .child(buttons);
    if !live.is_empty() {
        page = page
            .child(section(k, "In play"))
            .child(links(k, world, &live));
    }
    page
}

fn library_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value) -> El {
    let id = st(row, "id");
    let mut page = col().w_full().gap(12.0).child(crate::desk::kit_card_for(
        s,
        k,
        &system(s),
        "npcs",
        row,
        0.72,
        None,
    ));
    for (key, title) in [
        ("personality", "Personality"),
        ("motivations", "Wants"),
        ("notes", "Notes"),
    ] {
        let value = st(row, key);
        if !value.is_empty() {
            page = page.child(section(k, title)).child(line(k, &value));
        }
    }
    page.child(act_main(
        k,
        "Bring into the scene",
        format!("gm-cast-{id}"),
        json!({"op": "add_npc", "name": st(row, "name"), "template": id, "location": here(world)}),
    ))
}

fn catalog_item_inspector(s: &Studio, k: &Kit, world: &Value, row: &Value) -> El {
    let id = st(row, "id");
    let mut give = wrap();
    for pc in rows(world, "party") {
        let pc_id = st(pc, "id");
        give = give.child(act(
            k,
            &format!("Give to {}", st(pc, "name")),
            format!("gm-gift-{id}-{pc_id}"),
            json!({"op": "give", "to": pc_id, "item": id}),
        ));
    }
    col()
        .w_full()
        .gap(12.0)
        .child(crate::desk::kit_card_for(
            s,
            k,
            &system(s),
            "items",
            row,
            0.72,
            None,
        ))
        .child(give)
}

// --------------------------------------------------------------------------- //
// Stages
// --------------------------------------------------------------------------- //

fn page(key: &str) -> El {
    col()
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(14.0)
        .key(key.to_string())
}

fn combat(s: &Studio, k: &Kit, world: &Value, layer: &mut Vec<El>) -> El {
    let init = world
        .pointer("/desk/initiative")
        .cloned()
        .unwrap_or(Value::Null);
    let order = rows(&init, "order").to_vec();
    let turn = num(&init, "turn").unwrap_or(0) as usize;
    let round = num(&init, "round").unwrap_or(0);
    let at = here(world);
    let foes_here: Vec<&Value> = rows(world, "enemies")
        .iter()
        .filter(|e| st(e, "location") == at && flag(e, "alive"))
        .collect();
    let threat = flag(world, "threat");
    let mut head = wrap();
    if threat {
        head = head.child(act(
            k,
            "End the fight",
            "gm-end-fight".into(),
            json!({"op": "end_fight"}),
        ));
    } else if !foes_here.is_empty() && !by_the_book(world) {
        head = head.child(act_main(
            k,
            "Start the fight",
            "gm-start-fight".into(),
            json!({"op": "start_fight"}),
        ));
    }
    head = head
        .child(act(
            k,
            "Roll initiative",
            "gm-init-roll".into(),
            json!({"op": "init_roll"}),
        ))
        .child(act(
            k,
            "◀ Back",
            "gm-init-prev".into(),
            json!({"op": "init_prev"}),
        ))
        .child(act_main(
            k,
            "Next turn ▶",
            "gm-init-next".into(),
            json!({"op": "init_next"}),
        ))
        .child(act(
            k,
            "Clear",
            "gm-init-clear".into(),
            json!({"op": "init_clear"}),
        ));
    let mut page = page("gm-combat")
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(shell::stack_title(
                    k,
                    if round > 0 { "Initiative" } else { "Combat" },
                ))
                .child(if round > 0 {
                    tag(k, &format!("Round {round}"), "#C6A15A")
                } else {
                    col()
                })
                .child(if threat {
                    tag(
                        k,
                        &format!("Table round {}", num(world, "combat_round").unwrap_or(1)),
                        "#D27A63",
                    )
                } else {
                    col()
                }),
        )
        .child(head);
    let mut fighters: Vec<(String, Option<i64>)> = order
        .iter()
        .map(|r| (st(r, "id"), num(r, "value")))
        .collect();
    for pc in rows(world, "party") {
        if !fighters.iter().any(|(id, _)| *id == st(pc, "id")) {
            fighters.push((st(pc, "id"), None));
        }
    }
    for foe in &foes_here {
        if !fighters.iter().any(|(id, _)| *id == st(foe, "id")) {
            fighters.push((st(foe, "id"), None));
        }
    }
    if fighters.is_empty() {
        page = page.child(shell::prose(k, "Nobody is here to fight."));
    }
    let mut list = col().w_full().gap(6.0);
    for (index, (id, value)) in fighters.iter().enumerate() {
        let Some(kind) = kind_of(world, id) else {
            continue;
        };
        let Some(entry) = find(world, kind, id) else {
            continue;
        };
        let current = round > 0 && index == turn && value.is_some();
        list = list.child(fighter_row(k, world, entry, id, *value, current));
    }
    page = page.child(list);
    let bestiary: Vec<(String, String)> = rows(world, "bestiary")
        .iter()
        .map(|b| (st(b, "id"), st(b, "name")))
        .collect();
    if !bestiary.is_empty() {
        let at = at.clone();
        page = page.child(col().w(320.0).child(menu(
            s,
            k,
            layer,
            "gm-combat-add",
            "Add a foe here",
            "From the bestiary…",
            bestiary,
            move |s, template| {
                s.gm_act(json!({"op": "spawn", "template": template, "location": at}));
            },
        )));
    }
    page
}

fn fighter_row(
    k: &Kit,
    world: &Value,
    entry: &Value,
    id: &str,
    value: Option<i64>,
    current: bool,
) -> El {
    let hp = num(entry, "hp").unwrap_or(0);
    let max = num(entry, "max_hp").unwrap_or(hp);
    let mut init = rune::row().gap(4.0).items_center().w(116.0);
    match value {
        Some(v) => {
            init = init
                .child(act(
                    k,
                    "−",
                    format!("gm-init-down-{id}"),
                    json!({"op": "init_set", "id": id, "value": v - 1}),
                ))
                .child(
                    text(v.to_string())
                        .font(small(k, 14.0, 700.0))
                        .color(shell::bone())
                        .w(24.0),
                )
                .child(act(
                    k,
                    "+",
                    format!("gm-init-up-{id}"),
                    json!({"op": "init_set", "id": id, "value": v + 1}),
                ));
        }
        None => {
            init = init.child(act(
                k,
                "Join",
                format!("gm-init-join-{id}"),
                json!({"op": "init_set", "id": id, "value": 10}),
            ));
        }
    }
    let mut quick = rune::row().gap(4.0).items_center();
    for (label, op, amount) in [
        ("−5", "damage", 5),
        ("−1", "damage", 1),
        ("+1", "heal", 1),
        ("+5", "heal", 5),
    ] {
        quick = quick.child(act(
            k,
            label,
            format!("gm-q-{op}-{amount}-{id}"),
            json!({"op": op, "target": id, "amount": amount}),
        ));
    }
    let mut conds = rune::row().gap(4.0).items_center();
    for cond in rows(entry, "conditions")
        .iter()
        .filter_map(Value::as_str)
        .take(3)
    {
        conds = conds.child(tag(k, cond, "#C6A15A"));
    }
    let down = !flag(entry, "alive") && entry.get("alive").is_some() || flag(entry, "dead");
    rune::row()
        .w_full()
        .gap(10.0)
        .items_center()
        .px(10.0)
        .py(6.0)
        .radius(8.0)
        .fill(if current {
            shell::brass().alpha(0.16)
        } else {
            shell::ink_raise()
        })
        .border(
            1.0,
            if current {
                shell::brass()
            } else {
                shell::color("#E8DCC8").alpha(0.06)
            },
        )
        .child(
            text(if current { "▶" } else { " " })
                .font(small(k, 12.0, 700.0))
                .color(shell::brass())
                .w(12.0),
        )
        .child(init)
        .child(
            col()
                .w(180.0)
                .gap(2.0)
                .child(link(k, world, id))
                .child(conds),
        )
        .child(
            col()
                .w(130.0)
                .gap(3.0)
                .child(
                    text(if down {
                        "Down".to_string()
                    } else {
                        format!("{hp} / {max}")
                    })
                    .font(small(k, 12.0, 620.0))
                    .color(shell::bone_2()),
                )
                .child(health_bar(hp, max, 120.0)),
        )
        .child(quick)
        .child(el().grow(1.0))
        .child(act(
            k,
            "Out",
            format!("gm-init-drop-{id}"),
            json!({"op": "init_drop", "id": id}),
        ))
        .key(format!("gm-fighter-{id}"))
}

fn world_map(s: &Studio, k: &Kit, world: &Value) -> El {
    let places = rows(world, "locations");
    let pos_of = |row: &Value| -> (f32, f32) {
        let pos = rows(row, "pos");
        let x = pos.first().and_then(Value::as_f64).unwrap_or(0.5) as f32;
        let y = pos.get(1).and_then(Value::as_f64).unwrap_or(0.5) as f32;
        (x * MAP_W, y * MAP_H)
    };
    let index: HashMap<String, (f32, f32)> = places
        .iter()
        .map(|row| (st(row, "id"), pos_of(row)))
        .collect();
    let mut shape = Shape::new().view_box(MAP_W, MAP_H);
    let mut drawn = std::collections::HashSet::new();
    for place in places {
        let from = st(place, "id");
        for exit in rows(place, "exits") {
            let to = st(exit, "id");
            let key = if from < to {
                (from.clone(), to.clone())
            } else {
                (to.clone(), from.clone())
            };
            if !drawn.insert(key) {
                continue;
            }
            if let (Some(a), Some(b)) = (index.get(&from), index.get(&to)) {
                let known = flag(place, "known")
                    && find(world, "locations", &to).is_some_and(|row| flag(row, "known"));
                shape = shape.line(
                    [a.0, a.1],
                    [b.0, b.1],
                    if known { 2.2 } else { 1.2 },
                    LineCap::Round,
                    if known {
                        shell::color("#C9B79A").alpha(0.7)
                    } else {
                        shell::color("#C9B79A").alpha(0.22)
                    },
                );
            }
        }
    }
    let mut canvas = el()
        .size(MAP_W, MAP_H)
        .radius(12.0)
        .fill(shell::color("#0E141C"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.1))
        .clip_soft(0.0)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .shape(shape)
                .a11y_hidden(),
        );
    let picked =
        s.gm.pick
            .as_ref()
            .filter(|(kind, _)| kind == "locations")
            .map(|(_, id)| id.clone());
    for place in places {
        let id = st(place, "id");
        let (x, y) = pos_of(place);
        let here = flag(place, "here");
        let known = flag(place, "known");
        let on = picked.as_deref() == Some(id.as_str());
        let tone = if here {
            "#E2C27A"
        } else if known {
            "#C9B79A"
        } else {
            "#6E665C"
        };
        let mut dot = el()
            .size(16.0, 16.0)
            .radius(8.0)
            .fill(shell::color(tone))
            .border(
                if on { 3.0 } else { 1.5 },
                if on { shell::bone() } else { shell::ink_deep() },
            );
        if here {
            dot = dot.child(
                el().pin(Some(-5.0), Some(-5.0), Some(-5.0), Some(-5.0))
                    .radius(13.0)
                    .border(2.0, shell::color(tone).alpha(0.6)),
            );
        }
        let pick = id.clone();
        canvas = canvas.child(
            col()
                .pin(Some(x - 70.0), Some(y - 8.0), None, None)
                .w(140.0)
                .items_center()
                .gap(4.0)
                .child(dot)
                .child(
                    text(st(place, "name"))
                        .font(small(k, 11.0, if here { 700.0 } else { 520.0 }))
                        .color(shell::color(tone))
                        .max_lines(2)
                        .align(rune::Align::Center)
                        .w_full(),
                )
                .on_press(move |s: &mut Studio| s.gm_pick("locations", &pick))
                .help(if known {
                    "Known to the players"
                } else {
                    "The players do not know this place"
                })
                .key(format!("gm-map-{id}")),
        );
    }
    let cal = world
        .pointer("/desk/calendar")
        .cloned()
        .unwrap_or(Value::Null);
    let leg = num(&cal, "travel_minutes").unwrap_or(30);
    page("gm-map")
        .child(
            rune::row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(shell::stack_title(k, "World map").grow(1.0))
                .child(act(k, "Show to players", "gm-show-map".into(), json!({"op": "show", "kind": "map"}))),
        )
        .child(faint(k, "Gold is the party. Faded places are still unknown to the players. Pick a place to travel, reveal it, or move it on the map."))
        .child(canvas.key("gm-map-canvas"))
        .child(
            wrap()
                .child(faint(k, &format!("Each road takes {leg} minutes.")))
                .child(act(k, "Shorter", "gm-leg-down".into(), json!({"op": "calendar", "travel_minutes": (leg - 10).max(5)})))
                .child(act(k, "Longer", "gm-leg-up".into(), json!({"op": "calendar", "travel_minutes": leg + 10}))),
        )
}

fn battle(s: &Studio, k: &Kit, world: &Value, layer: &mut Vec<El>) -> El {
    let at = if s.gm.battle_at.is_empty() {
        here(world)
    } else {
        s.gm.battle_at.clone()
    };
    let Some(board) = world.get("battles").and_then(|b| b.get(&at)).cloned() else {
        return page("gm-battle").child(shell::prose(k, "Pick a place to open its battle map."));
    };
    let cols = num(&board, "cols").unwrap_or(16).max(1);
    let rows_n = num(&board, "rows").unwrap_or(10).max(1);
    let feet = num(&board, "cell_feet").unwrap_or(5);
    let fog = flag(&board, "fog");
    let cell = (MAP_W / cols as f32).min(44.0).floor();
    let revealed: std::collections::HashSet<(i64, i64)> = rows(&board, "revealed")
        .iter()
        .filter_map(|c| Some((c.get(0)?.as_i64()?, c.get(1)?.as_i64()?)))
        .collect();
    let mut at_cell: HashMap<(i64, i64), Vec<&Value>> = HashMap::new();
    for token in rows(&board, "tokens") {
        at_cell
            .entry((num(token, "x").unwrap_or(0), num(token, "y").unwrap_or(0)))
            .or_default()
            .push(token);
    }
    let tool = s.gm.battle_tool.clone();
    let mut grid = col().gap(0.0);
    for y in 0..rows_n {
        let mut line = rune::row().gap(0.0);
        for x in 0..cols {
            let open = revealed.contains(&(x, y));
            let tokens = at_cell.get(&(x, y)).cloned().unwrap_or_default();
            let first = tokens.first().map(|t| st(t, "id"));
            let mut square = el()
                .size(cell, cell)
                .border(0.5, shell::color("#E8DCC8").alpha(0.12))
                .fill(if !fog {
                    shell::color("#3A5068").alpha(0.18)
                } else if open {
                    shell::color("#3A5068").alpha(0.38)
                } else {
                    shell::color("#000000").alpha(0.35)
                });
            if s.gm.measure == Some((x, y)) {
                square = square.fill(shell::brass().alpha(0.35));
            }
            for token in tokens.iter().take(1) {
                square = square.child(token_disc(
                    k,
                    token,
                    cell,
                    s.gm.battle_token.as_deref() == Some(st(token, "id").as_str()),
                ));
            }
            let (loc, tool) = (at.clone(), tool.clone());
            line = line.child(
                square
                    .on_press(move |s: &mut Studio| {
                        cell_press(s, &loc, &tool, x, y, first.clone(), open, feet)
                    })
                    .key(format!("gm-cell-{x}-{y}")),
            );
        }
        grid = grid.child(line);
    }
    let mut board_el = el()
        .radius(8.0)
        .clip_soft(0.0)
        .fill(shell::color("#0E141C"));
    if let Some(pixels) = art(&st(&board, "art"), cell * cols as f32) {
        board_el = board_el.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(&pixels, SurfaceFit::Fill)
                .opacity(0.75),
        );
    }
    board_el = board_el.child(grid).key("gm-battle-grid");
    let mut tools = wrap();
    for (id, label) in [
        ("move", "Move tokens"),
        ("reveal", "Reveal fog"),
        ("measure", "Measure"),
    ] {
        let on = tool == id;
        tools = tools.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| {
                    s.gm.battle_tool = id.into();
                    s.gm.measure = None;
                    s.gm.measured = None;
                    s.gm.battle_token = None;
                })
                .build(k)
                .key(format!("gm-tool-{id}")),
        );
    }
    let fog_body = json!({"op": "battle_fog", "location": at, "enabled": !fog});
    tools = tools
        .child(act(
            k,
            if fog { "Fog off" } else { "Fog on" },
            "gm-fog".into(),
            fog_body,
        ))
        .child(act(
            k,
            "Reveal all",
            "gm-fog-all".into(),
            json!({"op": "battle_fog", "location": at, "reveal_all": true}),
        ))
        .child(act(
            k,
            "Cover all",
            "gm-fog-clear".into(),
            json!({"op": "battle_fog", "location": at, "clear": true}),
        ))
        .child(act(
            k,
            "Grid −",
            "gm-grid-down".into(),
            json!({"op": "battle_grid", "location": at, "cols": cols - 2, "rows": rows_n - 1}),
        ))
        .child(act(
            k,
            "Grid +",
            "gm-grid-up".into(),
            json!({"op": "battle_grid", "location": at, "cols": cols + 2, "rows": rows_n + 1}),
        ))
        .child(act_main(
            k,
            "Show to players",
            "gm-show-battle".into(),
            json!({"op": "show", "kind": "battle", "ref": at}),
        ));
    let mut side = col().w(250.0).gap(10.0);
    let place_pick = menu(
        s,
        k,
        layer,
        "gm-battle-place",
        "Battle map for",
        &name_of(world, &at),
        place_options(world),
        |s, place| {
            s.gm.battle_at = place.to_string();
            s.gm.battle_token = None;
        },
    );
    side = side.child(place_pick);
    if let Some(note) = &s.gm.measured {
        side = side.child(tag(k, note, "#C6A15A"));
    } else if tool == "measure" {
        side = side.child(faint(k, "Pick two squares to measure between them."));
    }
    if let Some(token_id) = &s.gm.battle_token {
        if let Some(token) = rows(&board, "tokens")
            .iter()
            .find(|t| st(t, "id") == *token_id)
        {
            let hidden = flag(token, "hidden");
            let mut block = col()
                .w_full()
                .gap(6.0)
                .child(section(k, "Token"))
                .child(line(k, &st(token, "name")));
            block = block.child(faint(k, "Pick a square to move it."));
            block = block.child(act(
                k,
                if hidden {
                    "Show to players"
                } else {
                    "Hide from players"
                },
                format!("gm-token-hide-{token_id}"),
                json!({"op": "battle_hide", "location": at, "token": token_id, "hidden": !hidden}),
            ));
            if st(token, "kind") == "marker" {
                block = block.child(act(
                    k,
                    "Remove marker",
                    format!("gm-marker-remove-{token_id}"),
                    json!({"op": "battle_marker_remove", "location": at, "token": token_id}),
                ));
            } else {
                block = block.child(link(k, world, token_id));
            }
            side = side.child(block);
        }
    }
    let label = s.gm.marker.text.trim().to_string();
    let marker_loc = at.clone();
    side = side.child(
        col()
            .w_full()
            .gap(6.0)
            .child(section(k, "Markers"))
            .child(
                TextInput::new(&s.gm.marker)
                    .label("Marker")
                    .placeholder("Trap, door, fire…")
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.gm.marker)
                    .build(k)
                    .key("gm-marker"),
            )
            .child(
                Button::new("Place marker (hidden)")
                    .variant(ButtonVariant::Outline)
                    .disabled(label.is_empty())
                    .on_press(move |s: &mut Studio| {
                        let label = s.gm.marker.text.trim().to_string();
                        if !label.is_empty() {
                            s.gm_act(json!({"op": "battle_marker", "location": marker_loc, "label": label, "x": 0, "y": 0, "hidden": true}));
                            s.gm.marker = rune::TextEdit::new("");
                        }
                    })
                    .build(k)
                    .key("gm-marker-add"),
            ),
    );
    page("gm-battle")
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(shell::stack_title(k, &format!("Battle map · {}", name_of(world, &at))).grow(1.0))
                .child(tag(k, &format!("{cols} × {rows_n} · {feet} ft squares"), "#BBB0A0")),
        )
        .child(tools)
        .child(rune::row().w_full().gap(14.0).items_start().flex_wrap().child(board_el).child(side))
        .child(faint(k, "Foes start hidden from the players. Faded tokens are hidden; fogged squares are dark for the players only."))
}

fn token_disc(k: &Kit, token: &Value, cell: f32, picked: bool) -> El {
    let tone = match st(token, "kind").as_str() {
        "pc" => "#E2C27A",
        "enemy" => "#D27A63",
        "npc" => "#8FB3D9",
        _ => "#BBB0A0",
    };
    let hidden = flag(token, "hidden");
    let size = (cell - 6.0).max(12.0);
    let name = st(token, "name");
    let mark = crate::cards::monogram(&name);
    col()
        .pin(Some(3.0), Some(3.0), None, None)
        .size(size, size)
        .radius(size / 2.0)
        .items_center()
        .justify_center()
        .fill(shell::color(tone).alpha(if hidden { 0.35 } else { 0.9 }))
        .border(
            if picked { 2.5 } else { 1.0 },
            if picked {
                shell::bone()
            } else {
                shell::ink_deep()
            },
        )
        .child(
            text(mark)
                .font(small(k, (size * 0.36).clamp(8.0, 14.0), 760.0))
                .color(shell::ink_deep()),
        )
        .help(if hidden {
            format!("{name} (hidden from players)")
        } else {
            name
        })
}

fn cell_press(
    s: &mut Studio,
    loc: &str,
    tool: &str,
    x: i64,
    y: i64,
    token: Option<String>,
    open: bool,
    feet: i64,
) {
    match tool {
        "reveal" => s.gm_act(
            json!({"op": "battle_fog", "location": loc, "cells": [[x, y]], "reveal": !open}),
        ),
        "measure" => match s.gm.measure.take() {
            Some((x0, y0)) => {
                let squares = (x - x0).abs().max((y - y0).abs());
                s.gm.measured = Some(format!("{squares} squares · {} ft", squares * feet));
            }
            None => {
                s.gm.measure = Some((x, y));
                s.gm.measured = None;
            }
        },
        _ => match s.gm.battle_token.take() {
            Some(id) => s.gm_act(
                json!({"op": "battle_token", "location": loc, "token": id, "x": x, "y": y}),
            ),
            None => s.gm.battle_token = token,
        },
    }
}

fn note_body(k: &Kit, world: &Value, body: &str) -> El {
    let mut page = col().w_full().gap(6.0);
    for para in body.split("\n\n") {
        let mut line_el = wrap().gap(4.0);
        let mut rest = para;
        while let Some(start) = rest.find("[[") {
            let (before, after) = rest.split_at(start);
            for word in before.split_whitespace() {
                line_el = line_el.child(
                    text(word.to_string())
                        .font(small(k, 13.0, 420.0))
                        .color(shell::bone_2()),
                );
            }
            let Some(end) = after.find("]]") else {
                rest = after;
                break;
            };
            let name = &after[2..end];
            line_el = line_el.child(match by_name(world, name) {
                Some((kind, row)) => link(k, world, &row_id(kind, row)),
                None => tag(k, name, "#7D756B"),
            });
            rest = &after[end + 2..];
        }
        for word in rest.split_whitespace() {
            line_el = line_el.child(
                text(word.to_string())
                    .font(small(k, 13.0, 420.0))
                    .color(shell::bone_2()),
            );
        }
        page = page.child(line_el);
    }
    page
}

fn notes(s: &Studio, k: &Kit, world: &Value) -> El {
    let notes = world
        .pointer("/desk/notes")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut list = col().w(220.0).gap(4.0).child(
        Button::new("New note")
            .variant(ButtonVariant::Submit)
            .on_press(|s: &mut Studio| s.gm_open_note(None))
            .build(k)
            .key("gm-note-new"),
    );
    for note in &notes {
        let id = st(note, "id");
        let on = s.gm.note.as_deref() == Some(id.as_str());
        let open = id.clone();
        list = list.child(
            col()
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(6.0)
                .fill(if on {
                    shell::brass().alpha(0.18)
                } else {
                    shell::ink_raise()
                })
                .child(
                    text(st(note, "title"))
                        .font(small(k, 12.5, 620.0))
                        .color(shell::bone())
                        .truncate(),
                )
                .child(
                    text(st(note, "updated"))
                        .font(small(k, 10.5, 500.0))
                        .color(shell::muted()),
                )
                .on_press(move |s: &mut Studio| s.gm_open_note(Some(&open)))
                .key(format!("gm-note-{id}")),
        );
    }
    let editor = match &s.gm.note {
        None => col()
            .grow(1.0)
            .min_w(0.0)
            .gap(8.0)
            .child(shell::prose(k, "Pick a note or start a new one. Write [[Name]] to link any place, person, foe, or item.")),
        Some(id) => {
            let id = id.clone();
            let mut editor = col()
                .grow(1.0)
                .min_w(0.0)
                .gap(8.0)
                .child(
                    TextInput::new(&s.gm.note_title)
                        .label("Title")
                        .placeholder("Session 1")
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.gm.note_title)
                        .build(k)
                        .key("gm-note-title"),
                )
                .child(
                    TextArea::new(&s.gm.note_body)
                        .label("Note")
                        .placeholder("What happened, what's next. [[The Captain]] links to the Captain.")
                        .rows(12)
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.gm.note_body)
                        .build(k)
                        .key("gm-note-body"),
                );
            let mut buttons = wrap().child(
                Button::new("Save note")
                    .variant(ButtonVariant::Submit)
                    .disabled(crate::table::busy())
                    .on_press(|s: &mut Studio| s.gm_save_note())
                    .build(k)
                    .key("gm-note-save"),
            );
            if !id.is_empty() {
                buttons = buttons.child(act(k, "Delete", "gm-note-delete".into(), json!({"op": "note_delete", "id": id})));
            }
            editor = editor.child(buttons);
            if s.gm.note_body.text.contains("[[") {
                editor = editor.child(section(k, "Links")).child(note_body(k, world, &s.gm.note_body.text));
            }
            editor
        }
    };
    let stickies = world
        .pointer("/desk/stickies")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut board = wrap().gap(8.0);
    for sticky in &stickies {
        let id = st(sticky, "id");
        board = board.child(
            col()
                .w(170.0)
                .padding(10.0)
                .gap(6.0)
                .radius(6.0)
                .fill(shell::color("#E2C27A").alpha(0.9))
                .child(
                    text(st(sticky, "text"))
                        .font(small(k, 12.5, 560.0))
                        .color(shell::ink_deep())
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                )
                .child(
                    rune::row().w_full().child(el().grow(1.0)).child(
                        text("Remove")
                            .font(small(k, 10.5, 650.0))
                            .color(shell::ink_deep().alpha(0.7))
                            .on_press({
                                let id = id.clone();
                                move |s: &mut Studio| {
                                    s.gm_act(json!({"op": "sticky_delete", "id": id}))
                                }
                            }),
                    ),
                )
                .key(format!("gm-sticky-{id}")),
        );
    }
    let sticky_text = s.gm.sticky.text.trim().to_string();
    let events = rows(world, "events");
    let mut log = col().w_full().gap(3.0);
    for event in events.iter().rev().take(20) {
        log = log.child(faint(k, &st(event, "text")));
    }
    page("gm-notes")
        .child(shell::stack_title(k, "Notes"))
        .child(
            rune::row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(list)
                .child(editor),
        )
        .child(section(k, "Sticky notes"))
        .child(board)
        .child(
            rune::row()
                .w(420.0)
                .gap(6.0)
                .items_end()
                .child(
                    TextInput::new(&s.gm.sticky)
                        .label("Sticky")
                        .placeholder("Bell rings at midnight")
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.gm.sticky)
                        .build(k)
                        .grow(1.0)
                        .key("gm-sticky"),
                )
                .child(
                    Button::new("Stick")
                        .variant(ButtonVariant::Outline)
                        .disabled(sticky_text.is_empty())
                        .on_press(|s: &mut Studio| {
                            let text = s.gm.sticky.text.trim().to_string();
                            if !text.is_empty() {
                                s.gm_act(json!({"op": "sticky_save", "text": text}));
                                s.gm.sticky = rune::TextEdit::new("");
                            }
                        })
                        .build(k)
                        .key("gm-sticky-add"),
                ),
        )
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(section(k, "Session log").grow(1.0))
                .child(act(
                    k,
                    "Save session log",
                    "gm-export".into(),
                    json!({"op": "export_log"}),
                )),
        )
        .child(log)
}

fn tables(s: &Studio, k: &Kit, world: &Value) -> El {
    let mut dice = wrap();
    for sides in [4, 6, 8, 10, 12, 20, 100] {
        let formula = format!("1d{sides}");
        dice = dice.child(
            Button::new(format!("d{sides}"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.gm_roll(&formula))
                .build(k)
                .key(format!("gm-die-{sides}")),
        );
    }
    let public = s.gm.public_roll;
    dice = dice.child(
        Button::new(if public {
            "Rolling in the open"
        } else {
            "Rolling behind the screen"
        })
        .variant(if public {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Ghost
        })
        .on_press(|s: &mut Studio| s.gm.public_roll = !s.gm.public_roll)
        .build(k)
        .key("gm-roll-public"),
    );
    let formula = rune::row()
        .w(420.0)
        .gap(6.0)
        .items_end()
        .child(
            TextInput::new(&s.gm.formula)
                .label("Formula")
                .placeholder("2d6+3")
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.gm.formula)
                .build(k)
                .grow(1.0)
                .key("gm-formula"),
        )
        .child(
            Button::new("Roll")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut Studio| {
                    let formula = s.gm.formula.text.trim().to_string();
                    if !formula.is_empty() {
                        s.gm_roll(&formula);
                    }
                })
                .build(k)
                .key("gm-roll"),
        );
    let mut rolled = col().w_full().gap(3.0);
    for roll in rows(world.get("desk").unwrap_or(&Value::Null), "rolls")
        .iter()
        .take(10)
    {
        rolled = rolled.child(
            rune::row()
                .w_full()
                .gap(8.0)
                .child(
                    text(st(roll, "label"))
                        .font(small(k, 11.5, 650.0))
                        .color(shell::brass())
                        .w(110.0)
                        .truncate(),
                )
                .child(
                    text(st(roll, "text"))
                        .font(small(k, 12.5, 480.0))
                        .color(shell::bone_2())
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    let mut shelf = wrap().gap(8.0).items_start();
    for table in rows(world, "tables") {
        let id = st(table, "id");
        let gm_made = st(table, "source") == "gm";
        let mut card = col()
            .w(200.0)
            .padding(10.0)
            .gap(6.0)
            .radius(8.0)
            .fill(shell::ink_raise())
            .child(
                text(st(table, "name"))
                    .font(small(k, 13.0, 650.0))
                    .color(shell::bone()),
            )
            .child(faint(
                k,
                &format!(
                    "{} rows{}",
                    rows(table, "rows").len(),
                    if gm_made { " · yours" } else { "" }
                ),
            ))
            .child(act_main(
                k,
                "Roll",
                format!("gm-table-{id}"),
                json!({"op": "table_roll", "table": id}),
            ));
        if gm_made {
            let edit = id.clone();
            card = card.child(
                wrap()
                    .child(
                        Button::new("Edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut Studio| s.gm_edit_table(Some(&edit)))
                            .build(k)
                            .key(format!("gm-table-edit-{id}")),
                    )
                    .child(act(
                        k,
                        "Delete",
                        format!("gm-table-delete-{id}"),
                        json!({"op": "table_delete", "table": id}),
                    )),
            );
        }
        shelf = shelf.child(card.key(format!("gm-table-card-{id}")));
    }
    let editor = match &s.gm.table_edit {
        None => Button::new("New table")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.gm_edit_table(None))
            .build(k)
            .key("gm-table-new"),
        Some(_) => col()
            .w(420.0)
            .gap(6.0)
            .child(
                TextInput::new(&s.gm.table_name)
                    .label("Table name")
                    .placeholder("Omens")
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.gm.table_name)
                    .build(k)
                    .key("gm-table-name"),
            )
            .child(
                TextArea::new(&s.gm.table_rows)
                    .label("Rows, one per line")
                    .placeholder("A crow on the sill\nThe bell rings once")
                    .rows(8)
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.gm.table_rows)
                    .build(k)
                    .key("gm-table-rows"),
            )
            .child(
                wrap()
                    .child(
                        Button::new("Save table")
                            .variant(ButtonVariant::Submit)
                            .on_press(|s: &mut Studio| s.gm_save_table())
                            .build(k)
                            .key("gm-table-save"),
                    )
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut Studio| s.gm.table_edit = None)
                            .build(k)
                            .key("gm-table-cancel"),
                    ),
            ),
    };
    page("gm-tables")
        .child(shell::stack_title(k, "Dice"))
        .child(dice)
        .child(formula)
        .child(rolled.key("gm-rolls"))
        .child(shell::stack_title(k, "Roll tables"))
        .child(shelf)
        .child(editor)
        .child(shell::stack_title(k, "Generators"))
        .child(
            rune::row()
                .w_full()
                .gap(14.0)
                .items_start()
                .flex_wrap()
                .child(npc_generator(k, world))
                .child(shop_generator(s, k, world)),
        )
}

fn npc_generator(k: &Kit, world: &Value) -> El {
    let mut card = col()
        .w(320.0)
        .padding(12.0)
        .gap(6.0)
        .radius(8.0)
        .fill(shell::ink_raise())
        .child(section(k, "NPC"))
        .child(act_main(
            k,
            "Generate",
            "gm-gen-npc".into(),
            json!({"op": "generate_npc"}),
        ));
    if let Some(npc) = world
        .pointer("/desk/generated/npc")
        .filter(|v| v.is_object())
    {
        card = card
            .child(
                text(st(npc, "name"))
                    .font(small(k, 15.0, 680.0))
                    .color(shell::bone()),
            )
            .child(faint(k, &st(npc, "role")));
        for key in ["personality", "motivations", "look", "voice"] {
            card = card.child(line(
                k,
                &format!("{}: {}", key[..1].to_uppercase() + &key[1..], st(npc, key)),
            ));
        }
        card = card.child(act(
            k,
            "Bring into the scene",
            "gm-gen-npc-add".into(),
            json!({
                "op": "add_npc", "name": st(npc, "name"), "location": here(world),
                "personality": st(npc, "personality"), "motivations": st(npc, "motivations"),
                "notes": format!("{}. {}. Voice: {}.", st(npc, "role"), st(npc, "look"), st(npc, "voice")),
            }),
        ));
    }
    card.key("gm-npc-generator")
}

fn shop_generator(s: &Studio, k: &Kit, world: &Value) -> El {
    let size = s.gm.shop_size;
    let mut card = col()
        .w(360.0)
        .padding(12.0)
        .gap(6.0)
        .radius(8.0)
        .fill(shell::ink_raise())
        .child(section(k, "Shop"))
        .child(
            wrap()
                .child(act_main(
                    k,
                    "Generate",
                    "gm-gen-shop".into(),
                    json!({"op": "generate_shop", "size": size}),
                ))
                .child(
                    Button::new(format!("{size} items"))
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut Studio| {
                            s.gm.shop_size = if s.gm.shop_size >= 8 {
                                3
                            } else {
                                s.gm.shop_size + 1
                            }
                        })
                        .build(k)
                        .key("gm-shop-size"),
                ),
        );
    if let Some(shop) = world
        .pointer("/desk/generated/shop")
        .filter(|v| v.is_object())
    {
        card = card.child(
            text(st(shop, "name"))
                .font(small(k, 15.0, 680.0))
                .color(shell::bone()),
        );
        let lead = rows(world, "party")
            .first()
            .map(|pc| st(pc, "id"))
            .unwrap_or_default();
        for item in rows(shop, "stock") {
            let id = st(item, "id");
            card = card.child(
                rune::row()
                    .w_full()
                    .gap(6.0)
                    .items_center()
                    .child(line(k, &st(item, "name")).grow(1.0).min_w(0.0))
                    .child(
                        text(format!("{}", num(item, "price").unwrap_or(0)))
                            .font(small(k, 12.0, 650.0))
                            .color(shell::brass()),
                    )
                    .child(act(
                        k,
                        "Sell",
                        format!("gm-shop-sell-{id}"),
                        json!({"op": "give", "to": lead, "item": id}),
                    )),
            );
        }
    }
    card.key("gm-shop-generator")
}

fn sound(s: &Studio, k: &Kit, world: &Value) -> El {
    let desk = world.get("desk").cloned().unwrap_or(Value::Null);
    let now_amb = desk
        .pointer("/sound/ambience")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let now_music = desk
        .pointer("/sound/music")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let place = find(world, "locations", &here(world))
        .cloned()
        .unwrap_or(Value::Null);
    let mut page = page("gm-sound")
        .child(shell::stack_title(k, "Sound board"))
        .child(faint(k, "Every seat at the table hears what you pick. Clear it to return to each place's own sound."))
        .child(
            wrap()
                .child(tag(k, &format!("Ambience: {}", if now_amb.is_empty() { format!("{} (place)", st(&place, "ambience")) } else { now_amb.clone() }), "#8FB3D9"))
                .child(tag(k, &format!("Music: {}", if now_music.is_empty() { format!("{} (place)", st(&place, "music")) } else { now_music.clone() }), "#C6A15A"))
                .child(act(k, "Back to the place's sound", "gm-sound-clear".into(), json!({"op": "sound_clear"})))
                .child(act(k, "Silence ambience", "gm-sound-hush".into(), json!({"op": "sound", "ambience": "silence"}))),
        );
    let files = rows(world, "audio");
    if files.is_empty() {
        return page.child(shell::prose(
            k,
            "This scenario has no sound files yet. Add loops in the scenario editor's Audio panel.",
        ));
    }
    let mut list = col().w_full().gap(4.0);
    for file in files.iter().filter_map(Value::as_str) {
        list = list.child(
            rune::row()
                .w_full()
                .gap(8.0)
                .items_center()
                .px(8.0)
                .py(4.0)
                .radius(6.0)
                .fill(if file == now_amb || file == now_music {
                    shell::brass().alpha(0.16)
                } else {
                    shell::ink_raise()
                })
                .child(
                    text(file.to_string())
                        .font(small(k, 12.5, 480.0))
                        .color(shell::bone_2())
                        .grow(1.0)
                        .min_w(0.0)
                        .truncate(),
                )
                .child(act(
                    k,
                    "Ambience",
                    format!("gm-amb-{file}"),
                    json!({"op": "sound", "ambience": file}),
                ))
                .child(act(
                    k,
                    "Music",
                    format!("gm-music-{file}"),
                    json!({"op": "sound", "music": file}),
                )),
        );
    }
    let _ = s;
    page = page.child(list);
    page
}

fn show(s: &Studio, k: &Kit, world: &Value) -> El {
    let desk = world.get("desk").cloned().unwrap_or(Value::Null);
    let curtain = desk
        .get("curtain")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let share = desk
        .pointer("/calendar/share")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let title = s.gm.show_title.text.trim().to_string();
    let body = s.gm.show_text.text.trim().to_string();
    let quick = wrap()
        .child(act_main(
            k,
            "Title card",
            "gm-show-title".into(),
            json!({"op": "show", "kind": "title", "title": title, "text": body}),
        ))
        .child(act(
            k,
            "Handout",
            "gm-show-handout".into(),
            json!({"op": "show", "kind": "handout", "title": title, "text": body}),
        ))
        .child(act(
            k,
            "World map",
            "gm-show-map-2".into(),
            json!({"op": "show", "kind": "map"}),
        ))
        .child(act(
            k,
            "Battle map here",
            "gm-show-battle-2".into(),
            json!({"op": "show", "kind": "battle", "ref": here(world)}),
        ))
        .child(act(
            k,
            "Clear the screen",
            "gm-show-clear".into(),
            json!({"op": "show_clear"}),
        ));
    let mut sets = col().w_full().gap(4.0);
    for set in rows(&desk, "sets") {
        let id = st(set, "id");
        sets = sets.child(
            rune::row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(line(k, &st(set, "name")).grow(1.0).min_w(0.0))
                .child(act_main(
                    k,
                    "Show",
                    format!("gm-set-{id}"),
                    json!({"op": "set_apply", "id": id}),
                ))
                .child(act(
                    k,
                    "Delete",
                    format!("gm-set-delete-{id}"),
                    json!({"op": "set_delete", "id": id}),
                )),
        );
    }
    let set_name = s.gm.set_name.text.trim().to_string();
    let preview = world.get("public").cloned().unwrap_or(Value::Null);
    page("gm-show")
        .child(
            rune::row()
                .w_full()
                .items_center()
                .gap(10.0)
                .child(shell::stack_title(k, "Player screen").grow(1.0))
                .child(
                    Button::new(if curtain {
                        "Raise the curtain"
                    } else {
                        "Drop the curtain"
                    })
                    .variant(if curtain {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(move |s: &mut Studio| {
                        s.gm_act(json!({"op": "curtain", "on": !curtain}))
                    })
                    .build(k)
                    .key("gm-curtain-2"),
                )
                .child(
                    Button::new(if share {
                        "Sharing time and weather"
                    } else {
                        "Time and weather hidden"
                    })
                    .variant(if share {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Ghost
                    })
                    .on_press(move |s: &mut Studio| {
                        s.gm_act(json!({"op": "calendar", "share": !share}))
                    })
                    .build(k)
                    .key("gm-share-clock"),
                ),
        )
        .child(
            rune::row()
                .w_full()
                .gap(16.0)
                .items_start()
                .flex_wrap()
                .child(
                    col()
                        .w(380.0)
                        .gap(8.0)
                        .child(
                            TextInput::new(&s.gm.show_title)
                                .label("Title")
                                .placeholder("Chapter Two: The Bell")
                                .width(None)
                                .on_edit(|s: &mut Studio| &mut s.gm.show_title)
                                .build(k)
                                .key("gm-show-title-field"),
                        )
                        .child(
                            TextArea::new(&s.gm.show_text)
                                .label("Text")
                                .placeholder("A letter, a sign, a line read aloud.")
                                .rows(5)
                                .width(None)
                                .on_edit(|s: &mut Studio| &mut s.gm.show_text)
                                .build(k)
                                .key("gm-show-text"),
                        )
                        .child(quick)
                        .child(section(k, "Sets"))
                        .child(sets)
                        .child(
                            rune::row()
                                .w_full()
                                .gap(6.0)
                                .items_end()
                                .child(
                                    TextInput::new(&s.gm.set_name)
                                        .label("Save what's showing as")
                                        .placeholder("Exploration view")
                                        .width(None)
                                        .on_edit(|s: &mut Studio| &mut s.gm.set_name)
                                        .build(k)
                                        .grow(1.0)
                                        .key("gm-set-name"),
                                )
                                .child(
                                    Button::new("Save set")
                                        .variant(ButtonVariant::Outline)
                                        .disabled(set_name.is_empty())
                                        .on_press(|s: &mut Studio| {
                                            let name = s.gm.set_name.text.trim().to_string();
                                            if !name.is_empty() {
                                                s.gm_act(json!({"op": "set_save", "name": name}));
                                                s.gm.set_name = rune::TextEdit::new("");
                                            }
                                        })
                                        .build(k)
                                        .key("gm-set-save"),
                                ),
                        ),
                )
                .child(
                    col()
                        .w(420.0)
                        .gap(8.0)
                        .child(section(k, "What the players see"))
                        .child(
                            player_screen(s, k, &preview, &system(s))
                                .unwrap_or_else(|| {
                                    faint(k, "Nothing is showing. The players see the story.")
                                })
                                .key("gm-preview"),
                        ),
                ),
        )
}

// --------------------------------------------------------------------------- //
// The player screen (player desk and the GM preview)
// --------------------------------------------------------------------------- //

/// What the GM is showing, drawn for the players. `None` when nothing is up.
pub fn player_screen(s: &Studio, k: &Kit, shown: &Value, system: &Value) -> Option<El> {
    if !shown.is_object() {
        return None;
    }
    let mut stamp = Vec::new();
    if let Some(clock) = shown.get("clock").and_then(Value::as_str) {
        stamp.push(clock.to_string());
    }
    if let Some(weather) = shown.get("weather").and_then(Value::as_str) {
        stamp.push(weather.to_string());
    }
    let mut panel = col().w_full().max_w(608.0).gap(10.0).key("player-screen");
    if !stamp.is_empty() {
        panel = panel.child(
            text(stamp.join(" · "))
                .font(small(k, 11.5, 600.0))
                .color(shell::muted())
                .key("player-screen-clock"),
        );
    }
    if flag(shown, "curtain") {
        return Some(
            panel.child(
                col()
                    .w_full()
                    .padding(18.0)
                    .radius(10.0)
                    .fill(shell::ink_deep())
                    .items_center()
                    .child(
                        text("The GM is setting the scene.")
                            .font(small(k, 13.0, 560.0))
                            .color(shell::muted()),
                    )
                    .key("player-screen-curtain"),
            ),
        );
    }
    let Some(view) = shown.get("show").filter(|v| v.is_object()) else {
        return (!stamp.is_empty()).then_some(panel);
    };
    let title = st(view, "title");
    let body = st(view, "text");
    let mut frame = col()
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .radius(12.0)
        .fill(shell::color("#151E29"))
        .border(1.0, shell::brass().alpha(0.4))
        .items_center();
    match st(view, "kind").as_str() {
        "title" => {
            frame = frame.child(
                text(title)
                    .font(shell::serif(k, 28.0))
                    .color(shell::bone())
                    .align(rune::Align::Center)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
            if !body.is_empty() {
                frame = frame.child(
                    text(body)
                        .font(small(k, 14.0, 440.0))
                        .color(shell::bone_2())
                        .align(rune::Align::Center)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                );
            }
        }
        "card" => {
            let kind = st(view, "card_kind");
            let row = view.get("row").cloned().unwrap_or(Value::Null);
            frame = frame.child(crate::desk::kit_card_for(
                s,
                k,
                system,
                if kind.is_empty() { "items" } else { &kind },
                &row,
                0.9,
                None,
            ));
        }
        "map" => {
            frame = frame.child(
                text(if title.is_empty() {
                    "Map".to_string()
                } else {
                    title
                })
                .font(shell::serif(k, 20.0))
                .color(shell::bone()),
            );
            frame = frame.child(public_map(k, view.get("map").unwrap_or(&Value::Null)));
        }
        "battle" => {
            let board = view.get("battle").cloned().unwrap_or(Value::Null);
            frame = frame.child(
                text(st(&board, "name"))
                    .font(shell::serif(k, 20.0))
                    .color(shell::bone()),
            );
            frame = frame.child(public_battle(k, &board));
        }
        _ => {
            if !title.is_empty() {
                frame = frame.child(
                    text(title)
                        .font(shell::serif(k, 22.0))
                        .color(shell::bone())
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                );
            }
            if let Some(pixels) = art(&st(view, "art"), 560.0) {
                frame = frame.child(
                    el().w_full()
                        .h(220.0)
                        .radius(8.0)
                        .clip_soft(0.0)
                        .pixels_fit(&pixels, SurfaceFit::Fill),
                );
            }
            if !body.is_empty() {
                frame = frame.child(
                    text(body)
                        .font(small(k, 14.0, 440.0))
                        .color(shell::bone_2())
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                );
            }
        }
    }
    Some(panel.child(frame.key("player-screen-show")))
}

fn public_map(k: &Kit, map: &Value) -> El {
    let (w, h) = (560.0_f32, 340.0_f32);
    let nodes = rows(map, "nodes");
    let index: HashMap<String, (f32, f32)> = nodes
        .iter()
        .map(|n| {
            let pos = rows(n, "pos");
            (
                st(n, "id"),
                (
                    pos.first().and_then(Value::as_f64).unwrap_or(0.5) as f32 * w,
                    pos.get(1).and_then(Value::as_f64).unwrap_or(0.5) as f32 * h,
                ),
            )
        })
        .collect();
    let mut shape = Shape::new().view_box(w, h);
    for edge in rows(map, "edges") {
        let pair = edge.as_array().cloned().unwrap_or_default();
        if let (Some(a), Some(b)) = (
            pair.first()
                .and_then(Value::as_str)
                .and_then(|id| index.get(id)),
            pair.get(1)
                .and_then(Value::as_str)
                .and_then(|id| index.get(id)),
        ) {
            shape = shape.line(
                [a.0, a.1],
                [b.0, b.1],
                2.0,
                LineCap::Round,
                shell::color("#C9B79A").alpha(0.6),
            );
        }
    }
    let mut canvas = el()
        .size(w, h)
        .radius(10.0)
        .fill(shell::color("#0E141C"))
        .clip_soft(0.0)
        .child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .shape(shape)
                .a11y_hidden(),
        );
    for node in nodes {
        let (x, y) = index.get(&st(node, "id")).copied().unwrap_or((0.0, 0.0));
        let here = flag(node, "here");
        let tone = if here { "#E2C27A" } else { "#C9B79A" };
        canvas = canvas.child(
            col()
                .pin(Some(x - 60.0), Some(y - 7.0), None, None)
                .w(120.0)
                .items_center()
                .gap(3.0)
                .child(el().size(14.0, 14.0).radius(7.0).fill(shell::color(tone)))
                .child(
                    text(st(node, "name"))
                        .font(small(k, 10.5, if here { 700.0 } else { 500.0 }))
                        .color(shell::color(tone))
                        .max_lines(2)
                        .align(rune::Align::Center)
                        .w_full(),
                ),
        );
    }
    canvas.key("player-screen-map")
}

fn public_battle(k: &Kit, board: &Value) -> El {
    let cols = num(board, "cols").unwrap_or(16).max(1);
    let rows_n = num(board, "rows").unwrap_or(10).max(1);
    let fog = flag(board, "fog");
    let cell = (560.0 / cols as f32).min(36.0).floor();
    let revealed: std::collections::HashSet<(i64, i64)> = rows(board, "revealed")
        .iter()
        .filter_map(|c| Some((c.get(0)?.as_i64()?, c.get(1)?.as_i64()?)))
        .collect();
    let mut at_cell: HashMap<(i64, i64), &Value> = HashMap::new();
    for token in rows(board, "tokens") {
        at_cell.insert(
            (num(token, "x").unwrap_or(0), num(token, "y").unwrap_or(0)),
            token,
        );
    }
    let mut grid = col();
    for y in 0..rows_n {
        let mut line = rune::row();
        for x in 0..cols {
            let dark = fog && !revealed.contains(&(x, y));
            let mut square = el()
                .size(cell, cell)
                .border(0.5, shell::color("#E8DCC8").alpha(0.1))
                .fill(if dark {
                    shell::color("#05080C")
                } else {
                    shell::ink().alpha(0.0)
                });
            if let Some(token) = at_cell.get(&(x, y)).filter(|_| !dark) {
                square = square.child(token_disc(k, token, cell, false));
            }
            line = line.child(square);
        }
        grid = grid.child(line);
    }
    let mut out = el()
        .radius(8.0)
        .clip_soft(0.0)
        .fill(shell::color("#0E141C"));
    if let Some(pixels) = art(&st(board, "art"), cell * cols as f32) {
        out = out.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(&pixels, SurfaceFit::Fill)
                .opacity(0.75),
        );
    }
    out.child(grid).key("player-screen-battle")
}
