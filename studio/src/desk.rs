//! The live player desk and the live GM desk.
//!
//! The pages and the blocks on them come from the ruleset's screens. Play, You,
//! Pack, Journal, and Hands are the player rail. The scene and the table are the
//! GM desk. Each block reads the table and sends the same actions as the desk client.

use rune::{Align, El, Family, ScrollSpec, Shape, SurfaceFit, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, Slider, TextInput};
use serde_json::Value;

use std::cell::Cell;

use crate::cards;
use crate::dice;
use crate::icons;
use crate::model::{Book, DeskFace, ScreenBlock, Studio};
use crate::pickers;
use crate::shell;
use enedi_core::story_beat::is_told;

thread_local! {
    /// The instant this paint started. One frame is one moment on the desk.
    static REVEAL_AT: Cell<Option<web_time::Instant>> = const { Cell::new(None) };
}

/// Sample the typewriter clock once, before the desk is drawn.
///
/// A slow paint must not spend the narration budget while the line is still
/// being built, or the spoken line appears in the same frame as the prose.
pub fn begin_reveal_clock() {
    REVEAL_AT.with(|cell| cell.set(Some(web_time::Instant::now())));
}

fn reveal_instant() -> web_time::Instant {
    REVEAL_AT
        .with(|cell| cell.get())
        .unwrap_or_else(web_time::Instant::now)
}

fn typing_elapsed(at: Option<web_time::Instant>) -> u128 {
    at.and_then(|start| reveal_instant().checked_duration_since(start))
        .map(|duration| duration.as_millis())
        .unwrap_or(0)
}

pub fn panes(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    if s.desk_face == DeskFace::Gm && !s.editor_open {
        return crate::gm::panes(s, k, layer);
    }
    if let Some(cover) = crate::handover::cover(s, k) {
        return (col().w(0.0), cover, col().key("desk-cover-rail"));
    }
    if let Some(state) = desk_state(s).filter(|_| s.desk_face == DeskFace::Player) {
        if crate::chargen::open(state) {
            return (
                col().w(0.0),
                crate::chargen::screen(s, k, layer, state),
                create_case_panel(s, k, state),
            );
        }
        if creation_open(state) {
            return (
                col().w(0.0),
                create_screen(s, k, state),
                create_case_panel(s, k, state),
            );
        }
    }
    let story = story(s, k);
    let main = crate::design::sheet(s, k, story);
    (col().w(0.0), main, rail(s, k))
}

pub fn creating(s: &Studio) -> bool {
    s.surface == crate::model::Surface::Desk
        && s.desk_face == DeskFace::Player
        && desk_state(s).is_some_and(|state| crate::chargen::open(state) || creation_open(state))
}

fn desk_state(s: &Studio) -> Option<&Value> {
    s.table_state.as_ref().filter(|state| {
        // The last GM response can still be cached while a Player refresh is
        // pending. /api/state includes party_sheets only for the GM response.
        s.desk_face == DeskFace::Gm || state.get("party_sheets").is_none()
    })
}

fn creation_open(state: &Value) -> bool {
    if authored_panel(state).is_some() {
        return false;
    }
    let pool = state
        .get("system")
        .and_then(|system| system.get("pool"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !pool {
        return false;
    }
    let Some(pc) = state.get("pc") else {
        return false;
    };
    pc.get("vitals_chosen") == Some(&Value::Bool(false))
        || pc.get("dice_chosen") == Some(&Value::Bool(false))
}

fn create_screen(s: &Studio, k: &Kit, state: &Value) -> El {
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let labels = system.get("labels").cloned().unwrap_or(Value::Null);
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let budget = state
        .get("pc")
        .and_then(|pc| pc.get("vitals_budget"))
        .and_then(Value::as_i64)
        .unwrap_or(25)
        .max(2) as i32;
    let points = s.forge_points();
    let vital_sum = s.forge_hp + s.forge_sanity;
    let (_, _, _, point_budget) = s.forge_shape();
    let ready = points == point_budget && vital_sum == budget;
    let page = col()
        .key("create-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::color("#1B2838"))
        .child(create_identity(s, k, &pc, &labels))
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(
                    col()
                        .w_full()
                        .gap(18.0)
                        .padding(20.0)
                        .pt(12.0)
                        .pl(shell::PAGE_INSET)
                        .pr(20.0)
                        .child(create_vitals(s, k, &labels, budget))
                        .child(create_forge(s, k)),
                ),
        )
        .child(create_actions(
            k,
            &labels,
            ready,
            point_budget,
            points,
            vital_sum,
            budget,
        ));
    if s.status.is_empty() || s.status.ends_with("is on the table.") {
        page
    } else {
        page.child(
            text(s.status.clone())
                .font(k.ty.small)
                .color(shell::color("#e7a29b"))
                .wrap()
                .w_full()
                .min_w(0.0)
                .padding(12.0),
        )
    }
}

/// Compact recognition strip — portrait thumb + name + Bind kicker. Not a hero image.
fn create_identity(s: &Studio, k: &Kit, pc: &Value, labels: &Value) -> El {
    let name = {
        let named = string(pc, "name");
        if named.is_empty() {
            "You".into()
        } else {
            named
        }
    };
    let thumb = create_portrait_thumb(s, k, pc, &name);
    row()
        .key("create-identity")
        .w_full()
        .center_y()
        .gap(14.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(20.0)
        .pb(10.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::color("#E8DCC8").alpha(0.12))
        .child(thumb)
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(kicker_line(
                    k,
                    &labeled(labels, "create_title", "Bind your Dice").to_uppercase(),
                ))
                .child(display(k, &name, 24.0)),
        )
}

fn create_portrait_thumb(s: &Studio, k: &Kit, pc: &Value, name: &str) -> El {
    let plate = el()
        .key("create-portrait")
        .size(64.0, 64.0)
        .fill(shell::color("#1f1c19"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.22))
        .radius(5.0)
        .clip_soft(0.0);
    if let Some(pixels) = portrait_art(s, &string(pc, "portrait")) {
        plate.pixels_fit(&pixels, SurfaceFit::Fill)
    } else {
        plate.child(
            col()
                .w_full()
                .h_full()
                .center()
                .child(display(k, &initials(name), 18.0).color(shell::color("#C6A15A"))),
        )
    }
}

pub(crate) fn create_case_panel(s: &Studio, k: &Kit, state: &Value) -> El {
    let _ = s;
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let name = {
        let named = string(&pc, "name");
        if named.is_empty() {
            "You".into()
        } else {
            named
        }
    };
    let title = case_title(&string(state, "scenario"));
    let (story, background) = case_panel_copy(state, &pc);
    // Chargen already presents who you play; the case panel is the premise only.
    let show_investigator = !crate::chargen::open(state);
    let mut body = col().w_full().min_w(0.0).gap(16.0).key("create-case");
    if !title.is_empty() {
        body = body.child(display(k, &title, 20.0));
    }
    for (i, para) in story.iter().enumerate() {
        let block = quote(k, para);
        body = body.child(if i == 0 {
            block.key("create-case-synopsis")
        } else {
            block
        });
    }
    if show_investigator && !name.is_empty() {
        let mut inv = col()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .pt(4.0)
            .child(kicker_line(k, "INVESTIGATOR"))
            .child(display(k, &name, 17.0));
        for (i, para) in background.iter().enumerate() {
            let block = lead(k, para);
            inv = inv.child(if i == 0 {
                block.key("create-case-investigator")
            } else {
                block
            });
        }
        body = body.child(inv);
    }
    col()
        .key("create-case-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::color("#121A24"))
        .child(
            shell::scrolling(body.padding(16.0).pt(20.0))
                .grow(1.0)
                .min_w(0.0)
                .min_h(0.0),
        )
}

/// Full scenario synopsis and investigator background for the join/chargen case panel.
/// Prefer the longer authored briefing between description and intro so a short
/// teaser description does not hide a full intro (and vice versa). No word clamps.
fn case_panel_copy(state: &Value, pc: &Value) -> (Vec<String>, Vec<String>) {
    let briefing = paras(&string(state, "scenario_description"));
    let prologue = paras(&string(state, "intro"));
    let story = match (briefing.is_empty(), prologue.is_empty()) {
        (true, _) => prologue,
        (_, true) => briefing,
        (false, false) => {
            let brief_len: usize = briefing.iter().map(|p| p.chars().count()).sum();
            let prologue_len: usize = prologue.iter().map(|p| p.chars().count()).sum();
            if prologue_len > brief_len {
                prologue
            } else {
                briefing
            }
        }
    };
    (story, paras(&string(pc, "background")))
}

fn create_vitals(s: &Studio, k: &Kit, labels: &Value, budget: i32) -> El {
    let vital_sum = s.forge_hp + s.forge_sanity;
    col()
        .key("create-vitals")
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    kicker_line(
                        k,
                        &labeled(labels, "create_body", "Body and Sanity").to_uppercase(),
                    )
                    .grow(1.0),
                )
                .child(budget_line(k, vital_sum, budget, vital_sum == budget)),
        )
        .child(vital_row(k, "HP", "vital-hp", s.forge_hp, budget, true))
        .child(vital_row(
            k,
            &labeled(labels, "sanity", "Sanity"),
            "vital-sanity",
            s.forge_sanity,
            budget,
            false,
        ))
}

fn create_forge(s: &Studio, k: &Kit) -> El {
    let points = s.forge_points();
    let (dies, sides, _slots, point_budget) = s.forge_shape();
    let shape = format!("{dies} × d{sides} · {point_budget} points");
    col()
        .key("create-forge")
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(kicker_line(k, "DICE").grow(1.0))
                .child(budget_line(k, points, point_budget, points == point_budget)),
        )
        .child(
            text(shape)
                .font(TextStyle {
                    weight: 650.0,
                    size: 12.0,
                    ..k.ty.small
                })
                .color(shell::color("#C4B7A4")),
        )
        .child(forge_grid(s, k))
        .child(face_editor(s, k))
}

fn vital_row(k: &Kit, label: &str, key: &str, value: i32, budget: i32, hp: bool) -> El {
    row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            text(label.to_owned())
                .font(TextStyle {
                    weight: 700.0,
                    size: 13.0,
                    ..k.ty.body
                })
                .color(shell::cream())
                .w(56.0),
        )
        .child(
            Slider::new(key, value as f32)
                .label(label)
                .hide_label()
                .range(1.0..=(budget - 1) as f32)
                .step(1.0)
                .width(220.0)
                .on_change(move |s: &mut Studio, next, _done| {
                    if hp {
                        s.set_vital_hp(next);
                    } else {
                        s.set_vital_sanity(next);
                    }
                })
                .build(k)
                .grow(1.0),
        )
        .child(
            text(value.to_string())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(shell::color("#C6A15A"))
                .w(32.0),
        )
}

fn forge_grid(s: &Studio, k: &Kit) -> El {
    let (dies, sides, slots, _) = s.forge_shape();
    let names = [
        "iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel",
    ];
    // Two columns when there are several dice so 4×d4 stays above the fold.
    let columns = if dies >= 4 { 2 } else { 1 };
    let mut rows = col().w_full().gap(10.0);
    let mut index = 0usize;
    while index < dies {
        let mut pair = row().w_full().gap(12.0).equal_columns(columns);
        for _ in 0..columns {
            if index >= dies {
                pair = pair.child(col().grow(1.0));
                break;
            }
            let name = names
                .get(index)
                .copied()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("die{}", index + 1));
            let die = index;
            index += 1;
            let mut faces = row().w_full().gap(4.0);
            for face in 0..sides {
                faces = faces.child(
                    face_chip(s, die, face, sides, slots, &name)
                        .grow(1.0)
                        .min_w(0.0),
                );
            }
            pair = pair.child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(6.0)
                    .padding(10.0)
                    .radius(6.0)
                    .fill(shell::color("#E8DCC8").alpha(0.04))
                    .border(1.0, shell::color("#E8DCC8").alpha(0.12))
                    .child(die_row_label(k, &format!("Die {}", die + 1), sides))
                    .child(faces),
            );
        }
        rows = rows.child(pair);
    }
    rows
}

fn face_editor(s: &Studio, k: &Kit) -> El {
    let (_dies, _sides, cap, _) = s.forge_shape();
    let names = [
        "iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel",
    ];
    let die_name = names
        .get(s.forge_die)
        .copied()
        .map(str::to_owned)
        .unwrap_or_else(|| format!("die{}", s.forge_die + 1));
    let sum = s.forge_face_sum();
    let mut body = col()
        .key("forge-face-editor")
        .w_full()
        .gap(8.0)
        .padding(10.0)
        .radius(6.0)
        .border(1.0, shell::edge(k))
        .child(shell::kicker(
            k,
            &format!("{} · face {}", die_name, s.forge_face + 1),
        ))
        .child(shell::prose(
            k,
            &if s.status.is_empty() {
                format!("This face holds {sum} of {cap}.")
            } else {
                format!("This face holds {sum} of {cap}. {}", s.status)
            },
        ));
    for attribute in s.forge_attrs() {
        let count = s.forge_face_count(&attribute);
        let attr = attribute.clone();
        body = body.child(
            row()
                .w_full()
                .gap(8.0)
                .items_end()
                .child(
                    shell::prose(k, &attribute)
                        .grow(1.0)
                        .key(format!("forge-face-attr-{attribute}")),
                )
                .child(pickers::number_opt(
                    k,
                    s,
                    &format!("forge-face-count-{attribute}"),
                    &attribute,
                    Some(count),
                    0..=(cap as i64),
                    false,
                    move |s, picked| {
                        if let Some(n) = picked {
                            s.set_forge_face_count(&attr, n);
                        }
                    },
                )),
        );
    }
    body
}

fn die_row_label(k: &Kit, name: &str, sides: usize) -> El {
    row()
        .w_full()
        .center_y()
        .gap(8.0)
        .child(el().size(16.0, 16.0).shape(die_face_shape_dressed(
            sides,
            shell::color("#E8DCC8").alpha(0.12),
            shell::color("#C6A15A").alpha(0.9),
            1.0,
            1.75,
            &dice::Dressing::small(),
        )))
        .child(
            text(format!("{} · d{sides}", name.to_uppercase()))
                .font(TextStyle {
                    weight: 750.0,
                    size: 10.0,
                    ..k.ty.small
                })
                .color(shell::color("#C4B7A4")),
        )
}

/// One face of a die — compact chip, not a tall empty card.
fn face_chip(s: &Studio, die: usize, face: usize, sides: usize, slots: usize, name: &str) -> El {
    let stride = sides * slots;
    let mut attrs = Vec::new();
    for slot in 0..slots {
        let index = die * stride + face * slots + slot;
        let attr = s.forge_slots.get(index).cloned().unwrap_or_default();
        if !attr.is_empty() {
            attrs.push(attr);
        }
    }
    let set = !attrs.is_empty();
    let mut marks = row().gap(2.0).justify_center();
    if attrs.is_empty() {
        let (mark, tint) = face_mark("");
        marks = marks.child(icon(mark, 14.0).color(tint));
    } else {
        for attr in &attrs {
            let (mark, tint) = face_mark(attr);
            marks = marks.child(icon(mark, 14.0).color(tint));
        }
    }
    el().h(36.0)
        .center()
        .fill(if set {
            shell::color("#243447")
        } else {
            shell::color("#1f1c19")
        })
        .border(
            1.0,
            if set {
                shell::color("#C6A15A")
            } else {
                shell::color("#E8DCC8").alpha(0.20)
            },
        )
        .radius(4.0)
        .child(marks)
        .on_press(move |s: &mut Studio| s.select_forge_face(die, face))
        .key(format!("forge-chip-{name}-{face}"))
        .help(if set {
            attrs.join(" · ")
        } else {
            "Blank face — click to mark".into()
        })
}

fn create_actions(
    k: &Kit,
    labels: &Value,
    ready: bool,
    point_budget: i32,
    points: i32,
    vital_sum: i32,
    vital_budget: i32,
) -> El {
    let need = if !ready {
        format!("Face marks {points}/{point_budget} · vitals {vital_sum}/{vital_budget}")
    } else {
        String::new()
    };
    let mut bar = col()
        .w_full()
        .gap(8.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(24.0)
        .fill(shell::color("#12100e"))
        .border_sides([1.0, 0.0, 0.0, 0.0], shell::color("#E8DCC8").alpha(0.14));
    if !need.is_empty() {
        bar = bar.child(
            text(need)
                .font(TextStyle {
                    weight: 650.0,
                    size: 11.0,
                    ..k.ty.small
                })
                .color(shell::color("#e7a29b"))
                .align(Align::Center)
                .w_full(),
        );
    }
    bar.child(
        row()
            .w_full()
            .gap(12.0)
            .child(
                Button::new(labeled(labels, "create_skip", "Take the example dice"))
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.bind_dice(true))
                    .build(k)
                    .grow(1.0)
                    .h(48.0)
                    .key("forge-skip"),
            )
            .child(
                Button::new(labeled(labels, "create_commit", "Bind"))
                    .variant(ButtonVariant::Submit)
                    .disabled(!ready)
                    .help(if ready {
                        "Commit these dice and vitals".to_string()
                    } else {
                        "Spend the full face and vitals budgets".into()
                    })
                    .on_press(|s: &mut Studio| s.bind_dice(false))
                    .build(k)
                    .grow(1.0)
                    .h(48.0)
                    .key("forge-go"),
            ),
    )
}

fn display(k: &Kit, value: &str, size: f32) -> El {
    text(value.to_owned())
        .font(TextStyle {
            family: Family::Named("IM FELL English"),
            size,
            weight: 400.0,
            ..k.ty.body_medium
        })
        .color(shell::cream())
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn kicker_line(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            weight: 650.0,
            size: 13.0,
            ..k.ty.small
        })
        .color(shell::dark_kicker())
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn lead(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            size: 13.0,
            ..k.ty.small
        })
        .color(shell::color("#C4B7A4"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn quote(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            family: Family::Named("IM FELL English"),
            size: 16.0,
            weight: 400.0,
            ..k.ty.body
        })
        .color(shell::color("#C4B7A4"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn budget_line(k: &Kit, have: i32, need: i32, ok: bool) -> El {
    text(format!("{have} / {need}"))
        .font(TextStyle {
            weight: 750.0,
            size: 16.0,
            ..k.ty.body
        })
        .color(if ok {
            shell::color("#b7d7b4")
        } else {
            shell::color("#e7a29b")
        })
}

fn portrait_art(s: &Studio, url: &str) -> Option<rune::Pixels> {
    let raw = url.trim();
    if raw.is_empty() {
        return None;
    }
    if let Some((owner, name)) = raw.split_once('|') {
        let path = crate::audio::picture_path(owner, name)?;
        return crate::pictures::open(&path);
    }
    let name = raw.rsplit('/').next().filter(|name| !name.is_empty())?;
    let file = s.desk.as_ref().and_then(|desk| {
        s.scenarios
            .iter()
            .find(|scene| scene.id == desk.scenario_id)
            .map(|scene| scene.file.clone())
    })?;
    let path = crate::audio::picture_path(&file, name)?;
    crate::pictures::open(&path)
}

fn initials(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect();
    if letters.is_empty() {
        "·".into()
    } else {
        letters.to_uppercase()
    }
}

fn case_title(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(open) = trimmed.rfind(" (") {
        if trimmed.ends_with(')') {
            return trimmed[..open].trim().to_string();
        }
    }
    trimmed.to_string()
}

fn paras(raw: &str) -> Vec<String> {
    raw.split("\n\n")
        .map(|part| part.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|part| !part.is_empty())
        .collect()
}

fn labeled(labels: &Value, key: &str, fallback: &str) -> String {
    labels
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

/// The latest table line; when the table has gone away, a way to ask again.
fn table_status(s: &Studio, k: &Kit) -> El {
    if s.status != crate::net::UNREACHABLE {
        return shell::prose(k, &s.status);
    }
    col()
        .gap(8.0)
        .items_center()
        .key("desk-unreachable")
        .child(shell::prose(k, &s.status))
        .child(
            Button::new("Try again")
                .variant(ButtonVariant::Outline)
                .disabled(crate::table::busy())
                .on_press(|s: &mut Studio| {
                    s.status.clear();
                    s.refresh_desk();
                })
                .build(k)
                .key("desk-retry"),
        )
}

pub(crate) fn story_page(s: &Studio, k: &Kit) -> El {
    story(s, k)
}

fn story(s: &Studio, k: &Kit) -> El {
    let state = desk_state(s);
    let mut page = col()
        .key("desk-main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .pt(8.0)
        .px(16.0)
        .pb(12.0)
        .gap(12.0)
        .items_center();
    if state.is_none() {
        let mut opening = col()
            .key("desk-opening")
            .w_full()
            .max_w(608.0)
            .grow(1.0)
            .min_h(0.0)
            .gap(12.0)
            .child(shell::prose(k, "Opening the table."));
        if !s.status.is_empty() {
            opening = opening.child(table_status(s, k));
        }
        return page
            .child(opening)
            .child(composer(s, k).w_full().max_w(608.0));
    }
    // The person running the table has no seat to choose.
    if s.desk_face == DeskFace::Player
        && state.is_some_and(|state| state.get("seated") == Some(&Value::Bool(false)))
    {
        let state = state.unwrap();
        let mut seats = col().w_full().max_w(440.0).gap(8.0).key("desk-seat-picker");
        let solo_host = s.desk.as_ref().is_some_and(|desk| !desk.is_guest())
            && s.table.company == Some(crate::model::Company::Solo);
        for seat in array(state, "seats") {
            let id = string(&seat, "id");
            let name = string(&seat, "name");
            if id.is_empty() || name.is_empty() {
                continue;
            }
            let open = truth(&seat, "open");
            let resume = !open && solo_host;
            let label = if open {
                format!("Play as {name}")
            } else if resume {
                format!("Resume as {name}")
            } else {
                format!("{name} · occupied")
            };
            let sent = id.clone();
            seats = seats.child(
                Button::new(label)
                    .variant(if resume {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .disabled(!(open || resume) || crate::table::busy())
                    .on_press(move |s: &mut Studio| {
                        s.desk_act(
                            "/api/seats/claim",
                            serde_json::json!({"seat": sent, "resume": resume}),
                        )
                    })
                    .build(k)
                    .key(format!("desk-claim-{id}")),
            );
        }
        return page
            .child(shell::stack_title(k, &string(state, "scenario")))
            .child(shell::prose(k, "Choose a seat."))
            .child(seats)
            .child(table_status(s, k));
    }
    let log = s.desk_story == "log";
    page = page.child(story_switch(k, log));
    if s.desk_face == DeskFace::Player {
        let shown = state
            .and_then(|state| state.get("shown"))
            .cloned()
            .unwrap_or(Value::Null);
        let system = state
            .and_then(|state| state.get("system"))
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(screen) = crate::gm::player_screen(s, k, &shown, &system) {
            page = page.child(screen);
        }
    }
    page = page.child(
        col()
            .w_full()
            .max_w(608.0)
            .grow(1.0)
            .min_h(0.0)
            .clip_soft(0.0)
            .justify_end()
            .scroll(ScrollSpec { stick_bottom: true })
            .child(transcript(s, k)),
    );
    let state = state.unwrap();
    // The roll that ended the case still plays. The ending follows Continue.
    if let Some((result, key, stage)) = pending_theater(s) {
        let kinds = die_kinds_wire(s.table_state.as_ref());
        return page.child(theater(s, k, result, key, stage, &kinds));
    }
    if let Some(ending) = campaign_ending(state) {
        return if s.desk_terminal_dismissed {
            page.child(reset_controls(s, k, state))
        } else {
            page.child(terminal_controls(s, k, state, ending))
        };
    }
    if let Some(line) = wait_pill_text(s) {
        page = page.child(think_pill(k, &line, stops_turn(s)));
    }
    if s.desk_face == DeskFace::Player
        && authored_panel(state).is_some()
        && !s.status.is_empty()
        && !s.status.ends_with("is on the table.")
        && s.status != "Connected as a guest."
    {
        page = page.child(shell::prose(k, &s.status).key("desk-action-status"));
    }
    if let Some(foes) = foe_cards(s, k, state) {
        page = page.child(foes);
    }
    page.child(composer(s, k).w_full().max_w(608.0))
}

/// The foes in the fight, face up above the line the player types on.
fn foe_cards(s: &Studio, k: &Kit, state: &Value) -> Option<El> {
    let foes = array(state, "enemies");
    if foes.is_empty() {
        return None;
    }
    // A card drawn small enough to fit here had text about 7 points tall. The line shows
    // who is in the fight and how hurt they are; the full card opens in the journal.
    let mut line = row().gap(8.0).justify_center().flex_wrap().w_full();
    for foe in foes {
        let id = string(&foe, "id");
        let template = string(&foe, "template");
        let entry = format!(
            "enemy:{}",
            if template.is_empty() { &id } else { &template }
        );
        // Health is shown only when the table gives both numbers: a foe without them
        // is not a foe at nought.
        let health = foe
            .get("hp")
            .and_then(Value::as_i64)
            .zip(foe.get("max_hp").and_then(Value::as_i64))
            .filter(|(_, max)| *max > 0);
        let tier = string(&foe, "tier");
        let mut chip = col()
            .w(200.0)
            .gap(5.0)
            .px(12.0)
            .py(9.0)
            .radius(8.0)
            .fill(shell::ink_raise())
            .border(1.0, shell::bone().alpha(0.16));
        if !tier.is_empty() {
            chip = chip.child(
                text(tier.to_uppercase())
                    .font(TextStyle {
                        size: 11.0,
                        weight: 650.0,
                        tracking: 0.8,
                        ..k.ty.small
                    })
                    .color(shell::dark_kicker()),
            );
        }
        chip = chip.child(
            text(string(&foe, "name"))
                .font(TextStyle {
                    size: 15.0,
                    weight: 650.0,
                    ..k.ty.body
                })
                .color(shell::bone())
                .wrap()
                .w_full(),
        );
        let mut said = string(&foe, "name");
        if let Some((hp, max)) = health {
            let part = (hp.max(0) as f32 / max as f32).clamp(0.0, 1.0);
            said = format!("{said}, {hp} of {max} health");
            chip = chip.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        // The filled share and the empty share split the track between them.
                        row()
                            .grow(1.0)
                            .min_w(0.0)
                            .h(6.0)
                            .fill(shell::ink_deep())
                            .child(
                                el().grow(part.max(0.0001))
                                    .h(6.0)
                                    .fill(shell::color("#7DDBA0")),
                            )
                            .child(el().grow((1.0 - part).max(0.0001)).h(6.0)),
                    )
                    .child(
                        text(format!("{hp} / {max}"))
                            .font(TextStyle {
                                size: 13.0,
                                weight: 600.0,
                                ..k.ty.small
                            })
                            .color(shell::muted()),
                    ),
            );
        }
        line = line.child(
            chip.on_press(move |s: &mut Studio| s.open_journal_entry("enemies", &entry))
                .help("Open this foe's card in the journal")
                .label(said)
                .key(format!("foe-card-{id}")),
        );
    }
    let _ = s;
    Some(
        col()
            .w_full()
            .max_w(720.0)
            .gap(6.0)
            .child(line)
            .key("desk-foe-cards"),
    )
}

pub(crate) fn campaign_ending(state: &Value) -> Option<&'static str> {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    if truth(pc, "dead")
        || array(pc, "conditions").iter().any(|v| {
            v.as_str() == Some("dead") || string(v, "id") == "dead" || string(v, "name") == "dead"
        })
    {
        return Some("You died");
    }
    match string(state, "status").as_str() {
        "won" => Some("Case closed"),
        "lost" | "ended" => Some("The game is over"),
        _ => None,
    }
}

fn reset_controls(s: &Studio, k: &Kit, state: &Value) -> El {
    let multi = array(state, "party").len() > 1;
    if s.desk.as_ref().is_some_and(|desk| desk.is_guest())
        || (multi && s.desk_face == DeskFace::Player)
    {
        return shell::prose(k, "The host can start the next campaign.");
    }
    let label = if s.desk_reset_confirm {
        "Confirm new game"
    } else {
        "New game"
    };
    let mut bar = row().gap(8.0).child(
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .disabled(crate::table::busy())
            .on_press(|s: &mut Studio| s.reset_desk_campaign())
            .build(k)
            .key("desk-new-campaign"),
    );
    if s.desk_reset_confirm {
        bar = bar.child(
            Button::new("Cancel")
                .on_press(|s: &mut Studio| s.desk_reset_confirm = false)
                .build(k),
        );
    }
    bar
}

fn ending_line(state: &Value, title: &str) -> String {
    let written = |line: &Value| {
        let meta = line.get("meta");
        let from_meta = meta.map(|meta| string(meta, "line")).unwrap_or_default();
        if from_meta.is_empty() {
            string(line, "text")
        } else {
            from_meta
        }
    };
    if title == "You died" {
        return array(state, "transcript")
            .iter()
            .rev()
            .find_map(|line| {
                let meta = line.get("meta")?;
                (string(meta, "kind") == "death")
                    .then(|| written(line))
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or_else(|| "Your campaign has ended.".into());
    }
    array(state, "transcript")
        .iter()
        .rev()
        .find_map(|line| {
            let meta = line.get("meta")?;
            let kind = string(meta, "kind");
            let plea = kind == "talk"
                && string(meta, "topic") == "plea"
                && string(meta, "captain") == "escaped";
            (kind == "victory" || plea)
                .then(|| written(line))
                .filter(|text| !text.is_empty())
        })
        .unwrap_or_else(|| "The case is resolved.".into())
}

fn terminal_controls(s: &Studio, k: &Kit, state: &Value, title: &str) -> El {
    let detail = ending_line(state, title);
    // A score says how the game ended, so it stands in for the usual line.
    let score =
        authored_panel(state).and_then(|panel| crate::score_sheet::panel(k, &panel["score"]));
    col()
        .w_full()
        .max_w(608.0)
        .min_w(0.0)
        .gap(16.0)
        .key("desk-terminal")
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .child(shell::stack_title(k, title).align(Align::Center))
                .children(score.is_none().then(|| narrative_block(k, &detail, false))),
        )
        .children(score)
        .children(crate::linked_panel::panel(
            s,
            k,
            state,
            s.desk_face == DeskFace::Gm,
        ))
        .child(terminal_actions(s, k, state))
}

fn terminal_actions(s: &Studio, k: &Kit, state: &Value) -> El {
    let multi = array(state, "party").len() > 1;
    let hosted = s.desk.as_ref().is_some_and(|desk| desk.is_guest())
        || (multi && s.desk_face == DeskFace::Player);
    let mut actions = col().w_full().gap(8.0);
    if hosted {
        actions = actions
            .child(shell::prose(k, "The host can start the next campaign.").align(Align::Center));
    } else {
        let label = if s.desk_reset_confirm {
            "Confirm new game"
        } else {
            "New game"
        };
        actions = actions.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(crate::table::busy())
                .on_press(|s: &mut Studio| s.reset_desk_campaign())
                .build(k)
                .w_full()
                .key("desk-new-campaign"),
        );
        if s.desk_reset_confirm {
            actions = actions.child(
                Button::new("Cancel")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.desk_reset_confirm = false)
                    .build(k)
                    .w_full(),
            );
        }
    }
    actions.child(
        Button::new("Keep reading")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.desk_terminal_dismissed = true)
            .build(k)
            .w_full()
            .key("desk-keep-reading"),
    )
}

fn pending_theater(s: &Studio) -> Option<(&Value, String, usize)> {
    if s.desk_face != DeskFace::Player {
        return None;
    }
    let state = s.table_state.as_ref()?;
    if authored_panel(state).is_some() {
        return None;
    }
    let theater = state.get("last_theater").filter(|value| value.is_object());
    let gate = state.get("last_gate").filter(|value| value.is_object());
    let result = match (theater, gate) {
        (Some(t), Some(g)) => {
            if t.get("event_id").is_some() {
                t
            } else {
                let same = [
                    "d20", "natural", "outcome", "action", "mode", "total", "note",
                ]
                .into_iter()
                .all(|field| {
                    t.get(field).unwrap_or(&Value::Null) == g.get(field).unwrap_or(&Value::Null)
                });
                if same { t } else { g }
            }
        }
        (Some(t), None) => t,
        (None, Some(g)) => g,
        (None, None) => return pending_incoming(s, state),
    };
    // Hits pools tumble in the Play rail well — never story theater.
    if string(result, "mode") == "hits" {
        return pending_incoming(s, state);
    }
    let key = result
        .get("event_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| result.to_string());
    if s.desk_theater_seen[0].as_deref() != Some(&key) {
        return Some((result, key, 0));
    }
    pending_incoming(s, state)
}

/// Storyteller / authored pool: unread hits envelope for the Play rail well.
pub fn pending_hits_well(s: &Studio) -> Option<(&Value, String)> {
    if s.desk_face != DeskFace::Player {
        return None;
    }
    let state = s.table_state.as_ref()?;
    if campaign_ending(state).is_some() {
        return None;
    }
    let theater = state.get("last_theater").filter(|value| value.is_object());
    let gate = state.get("last_gate").filter(|value| value.is_object());
    let result = match (theater, gate) {
        (Some(t), _) if string(t, "mode") == "hits" => t,
        (_, Some(g)) if string(g, "mode") == "hits" => g,
        _ => return None,
    };
    let key = result
        .get("event_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| result.to_string());
    (s.desk_theater_seen[0].as_deref() != Some(&key)).then_some((result, key))
}

fn open_theater_band(s: &Studio) -> String {
    let Some((result, _, _)) = pending_theater(s) else {
        return String::new();
    };
    let outcome = string(result, "outcome");
    result
        .get("bands")
        .and_then(|bands| bands.get(outcome.as_str()))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn pending_incoming<'a>(s: &Studio, state: &'a Value) -> Option<(&'a Value, String, usize)> {
    if !reaction_waiting(state) {
        return None;
    }
    let result = state
        .get("last_incoming")
        .filter(|value| value.is_object())?;
    let key = result
        .get("event_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| result.to_string());
    (s.desk_theater_seen[1].as_deref() != Some(&key)).then_some((result, key, 1))
}

fn theater_math(result: &Value) -> Option<String> {
    let field = |key| result.get(key).filter(|value| !value.is_null());
    let mode = string(result, "mode");
    if mode == "hits" {
        let successes = field("successes")
            .or_else(|| field("total"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let threshold = field("success_on")
            .or_else(|| field("difficulty"))
            .or_else(|| field("target"))
            .map(value_text)
            .unwrap_or_else(|| "6".into());
        let sides = field("sides").and_then(Value::as_u64).unwrap_or(10).max(2);
        let n = {
            let faces = array(result, "dice").len();
            if faces > 0 {
                faces
            } else {
                field("pool").and_then(Value::as_u64).unwrap_or(0) as usize
            }
        };
        let label = if successes == 1 {
            "success"
        } else {
            "successes"
        };
        return Some(format!(
            "{successes} {label} · difficulty {threshold} · {n}d{sides}"
        ));
    }
    let total = value_text(field("total").or_else(|| field("natural"))?);
    let label = match (mode.as_str(), string(result, "family").as_str()) {
        ("percentile", _) => "Rating",
        ("fudge", _) => "Opposition",
        ("d6", "quorum") => "Opacity",
        _ => "Target",
    };
    let mut parts = vec![format!("Total {total}")];
    if let Some(target) = field("target")
        .or_else(|| field("effective_dc"))
        .or_else(|| field("value"))
    {
        parts.push(format!("{label} {}", value_text(target)));
    }
    if mode == "percentile" {
        let difficulty = string(result, "difficulty");
        if !difficulty.is_empty() {
            parts.push(difficulty);
        }
    }
    if let Some(n) = field("proficiency").and_then(Value::as_i64) {
        parts.push(format!("Proficiency {}", signed_num(n)));
    } else if let Some(n) = field("modifier")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
    {
        parts.push(format!("Modifier {}", signed_num(n)));
    }
    if let Some(n) = field("excess").and_then(Value::as_i64).filter(|n| *n != 0) {
        parts.push(format!("Extra spend {}", signed_num(n)));
    }
    if let Some(n) = field("omen").and_then(Value::as_i64).filter(|n| *n > 0) {
        parts.push(format!("Omen {}", signed_num(-n)));
    }
    if let Some(n) = field("shifts").and_then(Value::as_i64) {
        parts.push(format!("{} shifts", signed_num(n)));
    }
    Some(parts.join(" · "))
}

#[cfg(test)]
#[test]
fn each_dice_family_gets_its_own_theater_dice() {
    let shown = |result: Value| {
        theater_dice(&result).map(|dice| {
            dice.iter()
                .map(|die| (die.sides, die.shown.clone()))
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(
        shown(
            serde_json::json!({"mode": "percentile", "natural": 47, "tens": 40, "units": 7, "outcome": "success"})
        ),
        Some(vec![(10, "40".into()), (10, "7".into())])
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "percentile", "natural": 100})),
        Some(vec![(10, "00".into()), (10, "0".into())])
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "fudge", "dice": [1, -1, 0, 1]})),
        Some(vec![
            (6, "+".into()),
            (6, "−".into()),
            (6, " ".into()),
            (6, "+".into())
        ])
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "d6", "natural": 5, "family": "quorum"})),
        Some(vec![(6, "5".into())])
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "protocol", "action": "Retrieve"})),
        Some(vec![(8, "R".into())])
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "d20", "natural": 12})),
        None
    );
    assert_eq!(
        shown(serde_json::json!({"mode": "hits", "dice": [3, 8]})),
        None
    );
}

#[cfg(test)]
#[test]
fn the_roll_tray_rests_on_each_systems_dice_and_shows_the_last_roll() {
    let resting = |system: Value| {
        let (dice, name) = resting_dice(&system);
        (dice.iter().map(|die| die.sides).collect::<Vec<_>>(), name)
    };
    assert_eq!(
        resting(serde_json::json!({"id": "ember-lite", "family": "d20"})),
        (vec![20], "d20")
    );
    assert_eq!(
        resting(serde_json::json!({"id": "contextbound"})),
        (vec![6, 6, 6, 6], "4dF")
    );
    assert_eq!(
        resting(serde_json::json!({"id": "coc7", "sheet": "percentile"})),
        (vec![10, 10], "d100")
    );
    assert_eq!(
        resting(serde_json::json!({"id": "quorum"})),
        (vec![6], "d6")
    );

    let rolled = |result: Value| {
        roll_dice(&result)
            .iter()
            .map(|die| (die.sides, die.shown.clone(), die.tone))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        rolled(serde_json::json!({"mode": "d20", "natural": 17, "outcome": "success"})),
        vec![(20, "17".into(), DieTone::Good)]
    );
    assert_eq!(
        rolled(serde_json::json!({"mode": "hits", "sides": 10, "success_on": 6, "dice": [3, 8]})),
        vec![
            (10, "3".into(), DieTone::Plain),
            (10, "8".into(), DieTone::Good)
        ]
    );
}

#[cfg(test)]
#[test]
fn hard_wrapped_prose_flows_but_keeps_paragraphs_and_lists() {
    let raw = "The bell has not\nrung in years.\n\nYou may:\n- climb\n- wait";
    let flowed = shell::reflow(raw);
    assert_eq!(
        flowed,
        "The bell has not rung in years.\n\nYou may:\n- climb\n- wait"
    );
    assert_eq!(flowed.chars().count(), raw.chars().count());
}

#[cfg(test)]
#[test]
fn the_case_panel_keeps_the_full_synopsis_and_investigator_background() {
    let description = "1920, Boston. A landlord named Mr. Knott has hired a small team of professional and amateur investigators to examine the Corbitt House in central Boston — an old, unsaleable house with a terrible reputation, where the Macario family met their end. The owner wants the mystery cleared and the house's name restored. The investigators must learn the house's history and face whatever haunts it.";
    let background = "I stand as a man haunted, yet driven—a seeker of truths that most would flee from. I wear the weight of London's shadows upon me, an ever-growing burden of memories better left buried.\n\nIt began under the city—bodies twisted by a red, hungry ichor.";
    let state = serde_json::json!({
        "scenario": "The Haunting",
        "scenario_description": description,
        "intro": "Rain on the window.",
        "pc": {"name": "Graduate Student", "background": background}
    });
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let (story, inv) = case_panel_copy(&state, &pc);
    assert_eq!(story.len(), 1);
    assert_eq!(story[0], description);
    assert!(
        !story[0].contains('…'),
        "synopsis must not be ellipsis-trimmed"
    );
    assert!(story[0].contains("face whatever haunts it."));
    assert_eq!(inv.len(), 2);
    assert!(inv[0].contains("seeker of truths"));
    assert!(inv[1].contains("red, hungry ichor"));
    assert!(inv.iter().all(|para| !para.contains('…')));

    let intro_only = serde_json::json!({
        "scenario_description": "",
        "intro": "You wake with the dice still warm.\n\nThe letter waits.",
        "pc": {"background": ""}
    });
    let (fallback, empty_inv) = case_panel_copy(&intro_only, &intro_only["pc"]);
    assert_eq!(
        fallback,
        vec!["You wake with the dice still warm.", "The letter waits."]
    );
    assert!(empty_inv.is_empty());

    let teaser = serde_json::json!({
        "scenario_description": "Fog over Minster.",
        "intro": "Fog parts on the slipway. Salt and rot cling to the air. Through it all, a bell tolls—faint, mournful.",
        "pc": {"background": ""}
    });
    let (longer, _) = case_panel_copy(&teaser, &teaser["pc"]);
    assert_eq!(longer.len(), 1);
    assert!(
        longer[0].contains("a bell tolls"),
        "prefer the longer authored briefing"
    );
}

#[cfg(test)]
#[test]
fn the_case_panel_hides_investigator_while_chargen_shows_the_pc() {
    use rune::{Env, Runtime};

    let description = "Fog clings to the alleys of Minster-on-Sea like a shroud, masking its secrets beneath a pall of silence. Charles Mayhew, ever the seeker of truth, steps into this forsaken town, summoned by a letter inked with dread. Inspector Jamerson, a man not easily shaken, has written with words that quiver as if drawn from the depths of some nameless terror. There is something in Minster, he warns—a dark tendril rooted in the same crimson blight that Charles encountered in the forgotten recesses of London. There, beneath the city, the red ichor twisted men into ghastly shapes, horrors that lurked just beyond the lantern's light. Now, it seems, that corruption has found new soil to fester in.";
    let background = "I stand as a man haunted, yet driven—a seeker of truths that most would flee from. I wear the weight of London's shadows upon me, an ever-growing burden of memories better left buried.\n\nIt began under the city—bodies twisted by a red, hungry ichor.";
    let mut studio = Studio::sample();
    studio.surface = crate::model::Surface::Desk;
    studio.desk_face = DeskFace::Player;
    studio.table_state = Some(serde_json::json!({
        "scenario": "The Bell's Red Requiem",
        "scenario_description": description,
        "intro": "Fog parts on the slipway.",
        "system": {"pool": true, "name": "Dicebound", "sheet": "dice"},
        "pc": {
            "name": "Charles Mayhew",
            "background": background,
            "sheet_chosen": false
        },
        "character_choice": {
            "ruleset": "dicebound",
            "ruleset_name": "Dicebound",
            "template": "dicebound",
            "schema": {"title": "Bound character", "sections": []},
            "premades": [],
            "written": {"name": "Charles Mayhew", "concept": ""}
        }
    }));
    crate::chargen::sync(&mut studio);
    let mut rt = Runtime::new(
        studio,
        crate::view,
        (1200.0, 900.0),
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.invalidate();
    rt.frame(0.0);
    assert!(rt.find("create-case").is_some());
    assert!(rt.find("create-case-synopsis").is_some());
    let (story, _) = case_panel_copy(
        rt.state.table_state.as_ref().unwrap(),
        &rt.state.table_state.as_ref().unwrap()["pc"],
    );
    assert!(
        story
            .iter()
            .any(|para| para.contains("corruption has found new soil"))
    );
    assert!(
        story.iter().all(|para| !para.contains('…')),
        "no mid-sentence ellipsis trim"
    );
    assert!(
        rt.find("create-case-investigator").is_none(),
        "chargen already shows the investigator"
    );
    assert!(rt.find("chargen-card-written").is_some());
}

#[cfg(test)]
#[test]
fn a_face_reads_as_its_attribute() {
    assert_eq!(face_summary(&serde_json::json!({"Brawn": 1})), "Brawn");
    assert_eq!(face_summary(&serde_json::json!({"Vision": 2})), "Vision 2");
    assert_eq!(face_summary(&serde_json::json!({})), "Blank");
    assert_eq!(face_summary(&serde_json::json!({"Resolve": 1})), "Insight");
}

#[cfg(test)]
#[test]
fn omen_sheet_names_the_effect_and_the_spend() {
    let pc = serde_json::json!({
        "stats": {"Brawn": 4, "Insight": 2},
        "pool": {"Insight": 1, "Brawn": 2},
    });
    let card = serde_json::json!({
        "id": "omen_1",
        "name": "Tunnel Vision",
        "tier": "Jinx",
        "effect": "A Vision or Resolve face goes dull and will not show.",
        "cost": {"Resolve": 2},
    });
    assert_eq!(omen_heading(&card), "Jinx · Tunnel Vision");
    assert_eq!(
        omen_effect(&card),
        "A Vision or Resolve face goes dull and will not show."
    );
    assert_eq!(omen_cost_line(&card, &pc), "Needs 2 Insight");
    assert!(!omen_affordable(&pc, &card));
    let cheap = serde_json::json!({
        "name": "Queasy",
        "effect": "Later throws are short by 1.",
        "cost": {"Brawn": 1},
    });
    assert_eq!(omen_cost_line(&cheap, &pc), "1 Brawn");
    assert!(omen_affordable(&pc, &cheap));
}

#[cfg(test)]
#[test]
fn pack_filters_keep_a_kind_and_a_name() {
    let items = vec![
        serde_json::json!({"name": "Lantern", "kind": "tool"}),
        serde_json::json!({"name": "Lodging receipt", "kind": "document", "unread": true}),
        serde_json::json!({"name": "Chapel key", "kind": "Key"}),
        serde_json::json!({"name": "Fisher's Knife", "kind": "weapon"}),
    ];
    assert_eq!(
        pack_kinds(&items),
        vec![
            "weapon".to_string(),
            "tool".to_string(),
            "key".to_string(),
            "document".to_string()
        ]
    );
    assert_eq!(
        pack_filter("document", &pack_kinds(&items), true),
        "document"
    );
    assert_eq!(pack_filter("gone", &pack_kinds(&items), true), "all");
    assert!(pack_matches(&items[1], "document", "receipt"));
    assert!(!pack_matches(&items[1], "document", "lantern"));
    assert!(pack_matches(&items[1], "unread", ""));
    assert!(!pack_matches(&items[0], "unread", ""));
    assert!(pack_matches(&items[2], "all", "key"));
}

#[cfg(test)]
#[test]
fn a_new_journal_row_is_marked() {
    assert_eq!(journal_status_mark("new"), "New");
    assert_eq!(journal_status_mark("updated"), "Updated");
    assert_eq!(journal_status_mark("reviewed"), "");
    let codex = serde_json::json!({
        "evidence": [
            {"status": "new"},
            {"status": "reviewed"},
            {"status": "updated"}
        ]
    });
    assert_eq!(journal_fresh(&codex, "evidence"), 2);
    assert_eq!(journal_fresh(&codex, "help"), 0);
}

#[cfg(test)]
#[test]
fn unfound_tool_chip_does_not_name_the_tool() {
    assert_eq!(
        closer_face_hint("Iron Wedge · Brawn 1", false, "crowbar", false),
        "Needs a tool you haven't found"
    );
    assert_eq!(
        closer_face_hint("Fisher's Knife · Finesse 1", false, "knife", false),
        "Needs a tool you haven't found"
    );
    assert_eq!(
        closer_face_hint("Iron Wedge · Brawn 1", false, "crowbar", true),
        "Needs Iron Wedge · Brawn 1"
    );
    assert_eq!(
        closer_face_hint("Fisher's Knife · Finesse 1", false, "knife", true),
        "Needs Fisher's Knife · Finesse 1"
    );
    assert_eq!(
        closer_face_hint("Vision 1", false, "", false),
        "Needs Vision 1"
    );
}

#[cfg(test)]
#[test]
fn theater_uses_authoritative_dicebound_gate_math() {
    let gate = serde_json::json!({
        "mode": "d20", "family": "dicebound", "natural": 12, "total": 14,
        "target": null, "effective_dc": 15, "proficiency": 2, "excess": 1, "omen": 1
    });
    assert_eq!(
        theater_math(&gate).as_deref(),
        Some("Total 14 · Target 15 · Proficiency +2 · Extra spend +1 · Omen -1")
    );
}

#[cfg(test)]
#[test]
fn theater_hits_math_is_successes_not_proficiency() {
    let hits = serde_json::json!({
        "mode": "hits",
        "family": "storyteller",
        "dice": [6, 10, 4],
        "sides": 10,
        "difficulty": 6,
        "successes": 2,
        "total": 2,
        "target": 6,
        "proficiency": 3
    });
    let math = theater_math(&hits).expect("hits math");
    assert_eq!(math, "2 successes · difficulty 6 · 3d10");
    assert!(!math.to_lowercase().contains("proficiency"));
    assert!(!math.to_lowercase().contains("total"));
    assert_eq!(hits_faces(&hits), vec![6, 10, 4]);
}

#[cfg(test)]
#[test]
fn hits_envelope_is_rail_well_not_story_theater() {
    let mut studio = Studio::sample();
    studio.desk_face = DeskFace::Player;
    studio.table_state = Some(serde_json::json!({
        "pc": {"name": "Alex"},
        "system": {"family": "storyteller", "sheet": "storyteller"},
        "authored": {
            "resources": [],
            "actions": [{"id": "str", "label": "Strength"}]
        },
        "last_theater": {
            "mode": "hits",
            "family": "storyteller",
            "dice": [6, 10, 4],
            "sides": 10,
            "successes": 2,
            "difficulty": 6,
            "event_id": "hits-1"
        }
    }));
    assert!(pending_theater(&studio).is_none());
    let (result, key) = pending_hits_well(&studio).expect("hits well");
    assert_eq!(string(result, "mode"), "hits");
    assert_eq!(key, "hits-1");
    let (roll_key, count) = pending_theater_roll(&studio).expect("hits tumble");
    assert_eq!(roll_key, "hits-1");
    assert_eq!(count, 3);
    assert_eq!(pending_theater_sfx_kind(&studio), DiceSfxKind::Hits);
}

#[cfg(test)]
#[test]
fn settled_enemy_blow_does_not_tumble_again() {
    let mut studio = Studio::sample();
    studio.desk_face = DeskFace::Player;
    studio.table_state = Some(serde_json::json!({
        "pc": {"name": "Alex"},
        "last_theater": {
            "mode": "d20",
            "action": "Red Townsman strikes",
            "natural": 14,
            "d20": 14,
            "outcome": "fail",
            "enemy": true,
            "die": "enemy",
            "tumble": false,
            "event_id": "resolve-1"
        }
    }));
    assert!(pending_theater(&studio).is_some());
    assert!(pending_theater_roll(&studio).is_none());
}

fn theater(s: &Studio, k: &Kit, result: &Value, key: String, stage: usize, kinds: &Value) -> El {
    let mode = string(result, "mode");
    let face = result
        .get("natural")
        .filter(|value| !value.is_null())
        .or_else(|| result.get("d20").filter(|value| !value.is_null()))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let tumbling = s
        .theater_dice_until
        .is_some_and(|until| web_time::Instant::now() < until);
    let face_mark = match mode.as_str() {
        _ if theater_dice(result).is_some() => theater_dice_plates(
            k,
            &theater_dice(result).unwrap_or_default(),
            s.theater_dice_until,
        ),
        // Hits pools mount in the Play rail well — not story theater.
        // Gates and incoming attacks: real d20 plate; own clock, not the pool well.
        _ if face > 0 || mode == "d20" || result.get("d20").is_some() => {
            let chrome = die_chrome_of(result);
            let faces = theater_d20_faces(result, face);
            d20_plates(k, &faces, chrome, kinds, s.theater_dice_until)
        }
        _ => plain_face(
            k,
            &result
                .get("natural")
                .filter(|value| !value.is_null())
                .or_else(|| result.get("d20").filter(|value| !value.is_null()))
                .map(value_text)
                .unwrap_or_else(|| "·".into()),
        ),
    };
    let outcome = string(result, "outcome");
    let action = string(result, "action");
    let band = result
        .get("bands")
        .and_then(|bands| bands.get(&outcome))
        .and_then(Value::as_str)
        .unwrap_or("");
    let note = string(result, "note");
    let mut detail = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .child(shell::kicker(
            k,
            if action.is_empty() { "Result" } else { &action },
        ));
    if !outcome.is_empty() {
        detail = detail.child(shell::stack_title(k, &capitalized(&outcome)));
    }
    if !band.is_empty() {
        detail = detail.child(shell::prose(k, band));
    }
    // Outcome band prose is enough on the gate card; the long engine note stays in the log.
    if !note.is_empty() && band.is_empty() {
        detail = detail.child(shell::prose(k, &note));
    }
    if let Some(math) = theater_math(result) {
        detail = detail.child(shell::prose(k, &math));
    }
    // Die, then the line under it, on an opaque card. A transparent row let the
    // face hang off the story and the prose show through the border.
    center_across(
        col()
            .w_full()
            .max_w(420.0)
            .min_w(0.0)
            .items_center()
            .gap(10.0)
            .padding(16.0)
            .fill(shell::color("#1a1208"))
            .border(1.0, shell::color("#C6A15A").alpha(0.65))
            .radius(8.0)
            .child(face_mark)
            .child(detail)
            .child(
                Button::new("Continue")
                    .variant(ButtonVariant::Submit)
                    .disabled(tumbling)
                    .on_press(move |s: &mut Studio| {
                        s.desk_theater_seen[stage] = Some(key.clone());
                        if s.table_state.as_ref().is_some_and(reaction_waiting) {
                            s.desk_tab = "play".into();
                        }
                    })
                    .build(k)
                    .key("theater-continue"),
            )
            .key("result-theater"),
    )
}

fn plain_face(k: &Kit, shown: &str) -> El {
    col()
        .size(64.0, 64.0)
        .center()
        .fill(shell::cream())
        .radius(12.0)
        .child(
            text(shown.to_owned())
                .font(k.ty.body_medium)
                .color(shell::ink()),
        )
}

fn story_switch(k: &Kit, log: bool) -> El {
    row()
        .w_full()
        .max_w(608.0)
        .gap(24.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k))
        .role("tablist")
        .focus_group()
        .child(story_mode(k, "Story", !log, "narrative"))
        .child(story_mode(k, "Log", log, "log"))
}

/// One of the two views of the story: plain words, a red line under the open one.
fn story_mode(k: &Kit, label: &str, on: bool, mode: &'static str) -> El {
    col()
        .h(crate::parts::CONTROL_H)
        .justify_between()
        .role("tab")
        .label(label.to_owned())
        .checked(on)
        .focusable(true)
        .focus_selected(on)
        .press_on_return()
        .child(el().h(3.0))
        .child(
            text(label.to_owned())
                .font(crate::parts::Type::Label.style(k))
                .color(if on { shell::bone() } else { shell::muted() }),
        )
        .child(el().h(3.0).w_full().fill(if on {
            shell::brass()
        } else {
            shell::bone().alpha(0.0)
        }))
        .on_press(move |s: &mut Studio| s.set_desk_story(mode))
        .key(if mode == "log" {
            "log-view"
        } else {
            "narrative-view"
        })
}

fn think_pill(k: &Kit, line: &str, stop: bool) -> El {
    let pill = row()
        .items_center()
        .gap(8.0)
        .px(16.0)
        .py(8.0)
        .radius(999.0)
        .fill(shell::color("#121A24"))
        .border(1.0, shell::color("#C6A15A").alpha(0.55))
        .child(
            col()
                .size(7.0, 7.0)
                .radius(999.0)
                .fill(shell::color("#C6A15A")),
        )
        .child(
            text(line.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 11.0,
                    tracking: 1.0,
                    ..k.ty.small
                })
                .color(shell::color("#e7dcc8")),
        );
    let pill = if stop {
        pill.child(
            Button::new("Stop the GM")
                .on_press(|s: &mut Studio| s.stop_turn())
                .build(k)
                .key("stop-turn"),
        )
    } else {
        pill
    };
    pill.key("think-pill")
}

/// Whether the desk waits for a reply from the model that this seat may stop.
fn stops_turn(s: &Studio) -> bool {
    let Some(state) = s.table_state.as_ref() else {
        return false;
    };
    let said = crate::table::pending_action().is_some_and(|(path, _)| path == "/api/turn");
    truth(state, "can_stop_turn")
        && (truth(state, "turn_pending") || (said && s.desk_face == DeskFace::Player))
}

fn composer(s: &Studio, k: &Kit) -> El {
    let manual = desk_state(s)
        .and_then(|state| state.get("gm_mode"))
        .and_then(Value::as_str)
        == Some("human");
    let label = match (manual, s.desk_face) {
        (true, DeskFace::Gm) => "Narrate or enter an @command",
        (true, DeskFace::Player) => "Message the GM",
        _ => "Talk, look, act…",
    };
    let listening = s.desk_recording.is_some();
    let busy = s.desk_transcription.is_some();
    let mic_ready = s.desk.is_some() && !busy;
    let mic_ink = if listening {
        shell::color("#C6A15A")
    } else if mic_ready {
        shell::color("#C4B7A4")
    } else {
        shell::color("#5c5146")
    };
    let mic_help = if listening {
        "Stop dictation (⇧⌘D)"
    } else if busy {
        "Transcribing…"
    } else {
        "Dictate (⇧⌘D)"
    };
    let bar = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .padding(8.0)
        .radius(12.0)
        .fill(shell::color("#141210"))
        .border(
            1.0,
            if listening {
                shell::color("#C6A15A").alpha(0.55)
            } else {
                shell::color("#E8DCC8").alpha(0.14)
            },
        )
        .child(
            Field::new()
                .control(
                    TextInput::new(&s.desk_line)
                        .label(label)
                        .placeholder(label)
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.desk_line)
                        .on_change(|_s: &mut Studio, _| {})
                        .on_submit(|s: &mut Studio, _| s.say_line())
                        // Esc would only leave the box, which has the focus while words come.
                        .on_key(|s: &mut Studio, ev, _| {
                            let cancels = matches!(&ev.key, rune::Key::Escape)
                                && (s.desk_recording.is_some() || s.desk_transcription.is_some());
                            if cancels {
                                s.cancel_recording();
                            }
                            cancels
                        })
                        .build(k),
                )
                .build(k)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            col()
                .size(36.0, 36.0)
                .radius(18.0)
                .items_center()
                .justify_center()
                .fill(if listening {
                    shell::color("#C6A15A").alpha(0.18)
                } else {
                    shell::color("#121A24").alpha(0.0)
                })
                .child(icon(&icons::MIC, 20.0).color(mic_ink).a11y_hidden())
                .on_press(|s: &mut Studio| {
                    if s.desk.is_none() || s.desk_transcription.is_some() {
                        return;
                    }
                    s.toggle_recording();
                })
                .key("desk-dictate")
                .label(if listening {
                    "Stop dictation"
                } else {
                    "Dictate"
                })
                .help(mic_help),
        )
        .child(
            Button::new("Send")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut Studio| s.say_line())
                .build(k)
                .key("desk-say"),
        );
    let mut composer = col().w_full().gap(4.0).child(bar);
    if !s.desk_voice_note.is_empty() {
        composer = composer.child(shell::prose(k, &s.desk_voice_note).key("desk-voice-note"));
    }
    composer
}

/// The ruleset's own GM rail (advance, party sheets, readouts, combatants).
pub(crate) fn table_rail(s: &Studio, k: &Kit) -> El {
    rail(s, k)
}

/// What a short window leaves of the scene above the pinned controls.
const SCENE_MIN_H: f32 = 120.0;

fn rail(s: &Studio, k: &Kit) -> El {
    let tabs = if s.desk_face == DeskFace::Gm {
        gm_tabs(s)
            .into_iter()
            .map(|(id, label)| (id, label, String::new()))
            .collect()
    } else {
        player_tabs(s)
    };
    let state = desk_state(s);
    let authored = state.and_then(authored_panel);
    let current = open_tab(s, &tabs);
    let play_page = s.desk_face == DeskFace::Player && current == "play";
    // The inspector is the window's right edge. A symmetric inset left the
    // sheet's trailing numbers under the scrollbar.
    let inset_r = if play_page { 20.0 } else { 28.0 };
    let mut body = col()
        .key("table-panel")
        .w_full()
        .min_w(0.0)
        .gap(if play_page { 8.0 } else { 12.0 })
        .pt(if play_page { 8.0 } else { 6.0 })
        .pl(if play_page { 12.0 } else { 16.0 })
        .pr(inset_r)
        .pb(if play_page { 12.0 } else { 16.0 });
    // With no GM desk to switch to, a lone "Player" chip says nothing: the sound
    // button moves up beside the panel's tabs and the row goes.
    let lone_player = lone_player(s);
    if (s.desk_face == DeskFace::Player || s.editor_open) && !lone_player {
        body = body.child(faces(s, k));
    }
    if s.desk_face == DeskFace::Player {
        if let Some(cue) = state.and_then(|state| quorum_protocol_cue(k, state)) {
            body = body.child(cue);
        }
        if let Some(wait) = state.and_then(|state| roll_wait(k, state)) {
            body = body.child(wait);
        }
        if let Some(pass) = state.and_then(|state| crate::handover::panel(s, k, state)) {
            body = body.child(pass);
        }
    }
    let linked = state
        .and_then(|state| crate::linked_panel::panel(s, k, state, s.desk_face == DeskFace::Gm));
    if let Some(linked) = linked {
        body = body.child(linked);
    }
    let zone = if current == "you" {
        "hero"
    } else {
        current.as_str()
    };
    let blocks = zone_blocks(s, s.desk_face, zone);
    // Ways out and what is on the ground stay pinned under the play strip.
    // The location itself is the first block on Play, as the table designer shows it.
    let reach = play_reach(s, &blocks);
    // Ways out stay pinned. A scrolling body under the dice well collapsed to
    // nothing once Look harder and the pool filled the rail.
    let mut pinned_notes: Option<El> = None;
    // Tables that play from a rulebook offer everything in one page: pinned, the ways
    // out would leave no room for the actions.
    let mut notes_after: Option<El> = None;
    if play_page {
        if let Some(state) = state {
            let notes = play_notes(k, state, reach);
            if authored.is_some() {
                notes_after = notes;
            } else {
                pinned_notes = notes;
            }
        }
    }
    if blocks.is_empty() {
        body = body.child(shell::prose(k, "Nothing on this page."));
    }
    // Look harder lives in the actions strip. Leave it in the scrolling body
    // and the pinned dice well covers the last chip.
    let mut pinned_actions: Option<El> = None;
    for block in &blocks {
        if play_page && block.id == "seen" {
            continue;
        }
        if play_page && block.id == "actions" {
            pinned_actions = block_view(s, k, block);
            continue;
        }
        if let Some(view) = block_view(s, k, block) {
            body = body.child(view);
        }
    }
    if play_page {
        if let Some(state) = state {
            if offer_standard_answer(s, state) {
                body = body.child(standard_answer(s, k, state));
            }
            // A layout from before the check can lack the control that a question needs.
            if let Some(authored) = authored.filter(|authored| asks_without_control(s, authored)) {
                body = body.child(authored_actions(s, k, state, authored, false));
            }
        }
    }
    if let Some(notes) = notes_after {
        body = body.child(notes);
    }
    let pool = authored.is_none()
        && state.is_some_and(|state| truth(state.get("system").unwrap_or(&Value::Null), "pool"));
    let can_roll =
        state.is_some_and(|state| !reaction_waiting(state) && campaign_ending(state).is_none());
    let pin_dice = play_page && pool && can_roll;
    let pin_tray = play_page && !pool && authored.is_none() && can_roll;
    let hits = play_page.then(|| pending_hits_well(s)).flatten();
    // Exits, actions and the dice sit under the scene. On a short window they scroll
    // as one, and the button that moves the round on stays below them, always in view.
    let mut foot = col().w_full();
    let mut last: Option<El> = None;
    let split_play = pinned_notes.is_some() && pinned_actions.is_some();
    let mut has_foot = pinned_notes.is_some() || pinned_actions.is_some();
    if let Some(notes) = pinned_notes {
        foot = foot.child(notes.px(12.0).pt(10.0));
    }
    if split_play {
        foot = foot.child(pinned_split("play-split"));
    }
    if let Some(actions) = pinned_actions {
        foot = foot.child(actions.px(12.0).pt(if split_play { 10.0 } else { 8.0 }));
    }
    if let Some((result, key)) = hits {
        let (well, on) = hits_well(s, k, result, key);
        has_foot = true;
        foot = foot
            .child(pinned_split("hits-well-split"))
            .child(well.px(12.0).pt(10.0));
        last = Some(on);
    } else if pin_dice {
        if let Some(state) = state {
            let pc = state.get("pc").cloned().unwrap_or(Value::Null);
            let (well, on) = dice_well(s, k, state, &pc);
            has_foot = true;
            foot = foot
                .child(pinned_split("dice-well-split"))
                .child(well.px(12.0).pt(10.0));
            last = Some(on);
        }
    } else if let Some(rolled) = authored
        .filter(|_| play_page)
        .and_then(|authored| authored_rolls(s, k, authored))
    {
        last = Some(rolled);
    } else if pin_tray {
        if let Some(state) = state {
            let seated = state
                .get("pc")
                .and_then(Value::as_object)
                .is_some_and(|pc| !pc.is_empty())
                && state.get("system").is_some_and(Value::is_object);
            if seated {
                has_foot = true;
                foot = foot
                    .child(pinned_split("roll-tray-split"))
                    .child(roll_tray(s, k, state).px(12.0).pt(10.0).pb(12.0));
            }
        }
    }
    let mut page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::ink_deep())
        .child(
            col()
                .w_full()
                .h(0.0)
                .grow(1.0)
                .min_h(if has_foot { SCENE_MIN_H } else { 0.0 })
                .min_w(0.0)
                .child(shell::scrolling(body)),
        );
    if has_foot {
        page = page.child(
            col()
                .key("play-foot")
                .w_full()
                .shrink()
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(foot),
        );
    }
    if let Some(on) = last {
        page = page.child(
            col()
                .w_full()
                .items_center()
                .px(12.0)
                .pt(8.0)
                .pb(12.0)
                .child(on),
        );
    }
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .fill(shell::ink_deep())
        .child(icon_rail(s, k, &tabs, &current, lone_player))
        .child(page.grow(1.0).min_h(0.0).min_w(0.0))
}

/// A seated host whose table has no GM desk to look at.
fn lone_player(s: &Studio) -> bool {
    s.desk_face == DeskFace::Player
        && s.gm_screen_hidden()
        && !s.desk.as_ref().is_some_and(|desk| desk.is_guest())
}

fn pinned_split(key: &str) -> El {
    el().h(1.0)
        .mx(12.0)
        .mt(12.0)
        .fill(shell::color("#E8DCC8").alpha(0.14))
        .key(key)
}

fn player_tabs(s: &Studio) -> Vec<(String, String, String)> {
    if let Some(book) = rules_book_for(s) {
        if !book.screens.rail.is_empty() {
            let tabs: Vec<_> = book
                .screens
                .rail
                .iter()
                .map(|tab| (tab.id.clone(), tab.label.clone(), tab.icon.clone()))
                .collect();
            if let Some(state) = desk_state(s) {
                if let Some(live) = live_rail(state) {
                    // Prefer live labels/order when the table is up; keep Studio icons.
                    let icons: std::collections::HashMap<&str, &str> = tabs
                        .iter()
                        .map(|(id, _, icon)| (id.as_str(), icon.as_str()))
                        .collect();
                    return live
                        .into_iter()
                        .map(|(id, label)| {
                            let icon = icons.get(id.as_str()).unwrap_or(&"").to_string();
                            (id, label, icon)
                        })
                        .collect();
                }
            }
            return tabs;
        }
    }
    if let Some(state) = desk_state(s) {
        if let Some(tabs) = live_rail(state) {
            return tabs
                .into_iter()
                .map(|(id, label)| (id, label, String::new()))
                .collect();
        }
    }
    vec![
        ("play".into(), "Play".into(), String::new()),
        ("you".into(), "You".into(), String::new()),
        ("pack".into(), "Pack".into(), String::new()),
        ("journal".into(), "Journal".into(), String::new()),
    ]
}

fn gm_tabs(s: &Studio) -> Vec<(String, String)> {
    if let Some(book) = rules_book_for(s) {
        let tabs: Vec<_> = book
            .screens
            .gm
            .iter()
            .filter(|zone| zone.id != "off")
            .map(|zone| (zone.id.clone(), zone.title.clone()))
            .collect();
        if !tabs.is_empty() {
            return tabs;
        }
    }
    vec![
        ("scene".into(), "The scene".into()),
        ("table".into(), "The table".into()),
    ]
}

fn open_tab(s: &Studio, tabs: &[(String, String, String)]) -> String {
    if tabs.iter().any(|(id, _, _)| id == &s.desk_tab) {
        return s.desk_tab.clone();
    }
    tabs.first()
        .map(|(id, _, _)| id.clone())
        .unwrap_or_default()
}

pub(crate) fn rules_book_for(s: &Studio) -> Option<&Book> {
    let mut id = String::new();
    if let Some(state) = &s.table_state {
        id = string(state, "ruleset");
        if id.is_empty() {
            id = state
                .get("system")
                .map(|system| string(system, "id"))
                .unwrap_or_default();
        }
    }
    if id.is_empty() {
        id = s
            .table
            .scenario
            .as_deref()
            .and_then(|scenario| s.scenarios.iter().find(|scene| scene.id == scenario))
            .map(|scene| scene.ruleset.clone())
            .unwrap_or_default();
    }
    s.books.iter().find(|book| book.id == id)
}

fn zone_blocks(s: &Studio, face: DeskFace, zone: &str) -> Vec<ScreenBlock> {
    // Both clients use the deployed layout. The book remains a fallback for
    // older fixtures and a separate draft preview in the Screens editor.
    if zone == "off" {
        return Vec::new();
    }
    let state = desk_state(s);
    if let Some(state) = state {
        if let Some(blocks) = layout_zone(state, face, zone) {
            return blocks;
        }
    }
    let book = rules_book_for(s);
    if let Some(zones) = book
        .map(|book| {
            if face == DeskFace::Gm {
                &book.screens.gm
            } else {
                &book.screens.player
            }
        })
        .filter(|zones| !zones.is_empty())
    {
        if let Some(item) = zones.iter().find(|item| item.id == zone) {
            let off = zones.iter().find(|item| item.id == "off");
            return item
                .blocks
                .iter()
                .filter(|block| {
                    off.is_none_or(|off| !off.blocks.iter().any(|hidden| hidden.id == block.id))
                })
                .cloned()
                .collect();
        }
        return Vec::new();
    }
    if face == DeskFace::Player && zone == "play" && state.and_then(authored_panel).is_some() {
        return ["scene", "authored_resources", "authored_actions"]
            .into_iter()
            .map(screen_block)
            .collect();
    }
    fallback_blocks(face, zone)
}

fn fallback_blocks(face: DeskFace, zone: &str) -> Vec<ScreenBlock> {
    let ids: &[&str] = match (face, zone) {
        (DeskFace::Player, "play") => &["scene", "seen", "actions", "reactions"],
        (DeskFace::Player, "hero") => &["sheet", "conditions"],
        (DeskFace::Player, "pack") => &["pack"],
        (DeskFace::Player, "journal") => &["journal"],
        (DeskFace::Player, "hands") => &["hands"],
        (DeskFace::Gm, "scene") => &["advance"],
        (DeskFace::Gm, "table") => &["sheet", "readouts", "combatants"],
        _ => &[],
    };
    ids.iter().map(|id| screen_block(id)).collect()
}

fn screen_block(id: &str) -> ScreenBlock {
    ScreenBlock {
        id: id.into(),
        title: block_title(id).into(),
    }
}

fn block_title(id: &str) -> &str {
    match id {
        "scene" => "Scene",
        "seen" => "What you can see",
        "improvised" => "Improvised",
        "actions" => "Actions",
        "reactions" => "Reactions",
        "sheet" => "Character sheet",
        "portrait" => "Portrait",
        "character_name" => "Character name",
        "authored_resources" => "Resources",
        "authored_actions" => "Actions",
        "dice_pool" => "Dice pool",
        "quorum_frame" => "Frame",
        "conditions" => "Conditions",
        "pack" => "Pack",
        "journal" => "Journal",
        "hands" => "Hands",
        "narration" => "Narration",
        "advance" => "Advance",
        "readouts" => "Readouts",
        "combatants" => "Combatants",
        _ => id,
    }
}

fn live_rail(state: &Value) -> Option<Vec<(String, String)>> {
    let rail = state.get("system")?.get("rail")?.as_object()?;
    let mut tabs = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for key in ["play", "you", "pack", "journal", "hands"] {
        if let Some(Value::String(label)) = rail.get(key) {
            if !label.is_empty() {
                tabs.push((key.to_string(), label.clone()));
                seen.insert(key.to_string());
            }
        }
    }
    for (key, value) in rail {
        if seen.contains(key) {
            continue;
        }
        if let Value::String(label) = value {
            if !label.is_empty() {
                tabs.push((key.clone(), label.clone()));
            }
        }
    }
    if tabs.is_empty() { None } else { Some(tabs) }
}

fn layout_side(state: &Value, face: DeskFace) -> Option<&serde_json::Map<String, Value>> {
    let side = if face == DeskFace::Gm { "gm" } else { "player" };
    state.get("system")?.get("layout")?.get(side)?.as_object()
}

fn layout_zone(state: &Value, face: DeskFace, zone: &str) -> Option<Vec<ScreenBlock>> {
    let zones = layout_side(state, face)?;
    if zone == "off" {
        return Some(Vec::new());
    }
    let off = array_strings(zones.get("off"));
    let ids = match zones.get(zone) {
        Some(Value::Array(ids)) => ids,
        _ => return Some(Vec::new()),
    };
    Some(
        ids.iter()
            .filter_map(Value::as_str)
            .filter(|id| !off.iter().any(|gone| gone == id))
            .map(screen_block)
            .collect(),
    )
}

fn placed_on_player_rail(s: &Studio, state: &Value, id: &str) -> bool {
    // Default Off keeps the historic composite views intact. Only an active
    // standalone placement takes the component out of those views.
    if let Some(zones) = layout_side(state, DeskFace::Player) {
        if array_strings(zones.get("off"))
            .iter()
            .any(|hidden| hidden == id)
        {
            return false;
        }
        return zones.iter().any(|(zone, items)| {
            zone != "off"
                && items
                    .as_array()
                    .is_some_and(|ids| ids.iter().any(|item| item.as_str() == Some(id)))
        });
    }
    rules_book_for(s).is_some_and(|book| {
        let zones = &book.screens.player;
        let contains =
            |zone: &crate::model::ScreenZone| zone.blocks.iter().any(|block| block.id == id);
        !zones.iter().any(|zone| zone.id == "off" && contains(zone))
            && zones.iter().any(|zone| zone.id != "off" && contains(zone))
    })
}

/// Known ways and ground stay on the play rail unless the ruleset shelved
/// that block. The original mounts it even when the column never listed it.
fn play_reach(s: &Studio, _blocks: &[ScreenBlock]) -> bool {
    let Some(off) = desk_state(s).and_then(|state| {
        state
            .get("system")
            .and_then(|system| system.get("layout"))
            .and_then(|layout| layout.get("player"))
            .and_then(|player| player.get("off"))
    }) else {
        return true;
    };
    !array_strings(Some(off)).iter().any(|id| id == "improvised")
}

fn play_notes(k: &Kit, state: &Value, reach: bool) -> Option<El> {
    if !reach {
        return None;
    }
    let place = state.get("location").cloned().unwrap_or(Value::Null);
    let mut column = col().w_full().gap(8.0);
    let mut any = false;
    let laid_out = state
        .get("system")
        .and_then(|system| system.get("layout"))
        .is_some();
    // A pool is the round's dice, not a lock on the door. Hide a way only
    // when a noticed foe is actually barring it.
    if !exit_locked(state) {
        let exits = shown_exits(&place, false);
        if !exits.is_empty() {
            any = true;
            let owner = rows_object("exits", exits);
            column = column.child(exits_list(k, &owner));
        }
        // A table with no layout still offers the features it listed,
        // once the player has looked around.
        if !laid_out && !awaiting_glance(state) && !array(state, "places").is_empty() {
            any = true;
            column = column.child(action_list(
                k,
                "Look closer",
                "places",
                state,
                "/api/examine",
                "feature",
                "examine",
            ));
        }
    }
    if !array(state, "ground").is_empty() {
        any = true;
        column = column.child(action_list(
            k,
            "Here",
            "ground",
            state,
            "/api/take",
            "item",
            "take",
        ));
    }
    if any { Some(column) } else { None }
}

/// The place's air, in words. `light` is a candle (1) or a lantern (2), not a score.
fn scene_air(env: &str) -> String {
    match env.trim().to_ascii_lowercase().as_str() {
        "pitch" => "Pitch black".to_string(),
        "darkness" => "Pitch dark".to_string(),
        "fog" => "Thick fog".to_string(),
        "dim" => "Dim".to_string(),
        "lit" => "Well lit".to_string(),
        "" => String::new(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => String::new(),
            }
        }
    }
}

fn scene_light(env: &str, light: i64) -> String {
    if env.trim().eq_ignore_ascii_case("lit") {
        return String::new();
    }
    match light {
        1 => "Candle".to_string(),
        n if n >= 2 => "Lantern".to_string(),
        _ => String::new(),
    }
}

/// The place's additive Light (D-018): "Pitch black · -3 (darkness -2, fog -1)".
/// Each part the engine summed is listed; put-out and outshone sources add 0.
fn scene_light_reading(reading: &Value) -> String {
    let Some(total) = reading.get("light").and_then(Value::as_i64) else {
        return String::new();
    };
    let level = string(reading, "level");
    let mut name = match level.as_str() {
        "pitch" => "Pitch black".to_string(),
        "darkness" => "Darkness".to_string(),
        "fog" => "Fog".to_string(),
        "dim" => "Dim".to_string(),
        "lit" => "Lit".to_string(),
        other => scene_air(other),
    };
    if name.is_empty() {
        name = "Light".to_string();
    }
    let parts: Vec<String> = reading
        .get("parts")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|part| {
                    let label = string(part, "label");
                    match string(part, "note").as_str() {
                        "unlit" => format!("{label} unlit"),
                        "outshone" => format!("{label} outshone"),
                        "smothered" => format!("{label}, smothered"),
                        _ => format!(
                            "{label} {:+}",
                            part.get("light").and_then(Value::as_i64).unwrap_or(0)
                        ),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    let total = if total == 0 {
        "0".to_string()
    } else {
        format!("{total:+}")
    };
    if parts.len() < 2 {
        format!("{name} · {total}")
    } else {
        format!("{name} · {total} ({})", parts.join(", "))
    }
}

fn exit_locked(state: &Value) -> bool {
    state
        .get("scene")
        .and_then(|scene| scene.get("exit_locked"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

fn shown_exits(place: &Value, gm: bool) -> Vec<Value> {
    // An unnamed door is still a door. The payload already prints it as
    // "Unknown"; hiding it left the slipway with no way out until someone
    // guessed the causeway's name.
    let _ = (gm, exit_known);
    array(place, "exits")
}

fn exit_known(exit: &Value) -> bool {
    match exit.get("known") {
        Some(Value::Bool(on)) => *on,
        _ => true,
    }
}

fn rows_object(key: &str, rows: Vec<Value>) -> Value {
    let mut map = serde_json::Map::new();
    map.insert(key.to_string(), Value::Array(rows));
    Value::Object(map)
}

fn block_view(s: &Studio, k: &Kit, block: &ScreenBlock) -> Option<El> {
    let state = desk_state(s)?;
    let system = state.get("system").unwrap_or(&Value::Null);
    if !component_allowed(s.desk_face, &block.id) {
        return None;
    }
    if s.desk_face == DeskFace::Player
        && campaign_ending(state).is_some()
        && matches!(block.id.as_str(), "actions" | "reactions" | "improvised")
    {
        return None;
    }
    if s.desk_face == DeskFace::Player
        && authored_panel(state).is_some()
        && matches!(
            block.id.as_str(),
            "actions" | "reactions" | "improvised" | "hands"
        )
    {
        return None;
    }
    if matches!(
        block.id.as_str(),
        "portrait"
            | "character_name"
            | "authored_resources"
            | "authored_actions"
            | "dice_pool"
            | "quorum_frame"
    ) {
        return placed_component(s, k, s.desk_face, &block.id, state, false);
    }
    let body = match block.id.as_str() {
        "scene" => scene_block(s, k, state),
        "seen" => seen_block(k, state, false)?,
        "improvised" => {
            if truth_false(system, "improvised") || reaction_waiting(state) {
                return None;
            }
            improvised_block(k, state)?
        }
        "actions" if reaction_waiting(state) => {
            if truth_false(system, "reactions") && pending_theater(s).is_none() {
                reactions_block(s, k, state)
            } else {
                return None;
            }
        }
        "actions" => actions_block(s, k, state)?,
        "reactions" => {
            if truth_false(system, "reactions")
                || !reaction_waiting(state)
                || pending_theater(s).is_some()
            {
                return None;
            }
            reactions_block(s, k, state)
        }
        "sheet" => {
            if s.desk_face == DeskFace::Gm {
                gm_sheet(s, k, state)
            } else {
                sheet_block(s, k, state)
            }
        }
        "conditions" => {
            if truth_false(system, "conditions") || !has_conditions(state) {
                return None;
            }
            conditions_block(k, state)
        }
        "pack" => {
            if let Some(q) = state.get("quorum").filter(|value| value.is_object()) {
                quorum_ledger(k, q).child(pack_block(s, k, state))
            } else {
                pack_block(s, k, state)
            }
        }
        "journal" => journal_block(s, k, state),
        "hands" => {
            if truth_false(system, "hands") {
                return None;
            }
            if let Some(q) = state.get("quorum").filter(|value| value.is_object()) {
                quorum_pulse(k, state, q)
            } else if string(system, "family") == "fate" {
                fate_actions(k, state.get("pc").unwrap_or(&Value::Null), true)
            } else if string(system, "family") == "gumshoe" {
                gumshoe_hands(k, state)
            } else if string(system, "family") == "fourth" {
                fourth_hands(k, state)
            } else if state.pointer("/system/rules/hand_slots").is_some()
                || string(system, "id") == "dicebound"
                || truth(system, "pool")
            {
                hands_block(k, state)
            } else {
                shell::prose(
                    k,
                    &format!(
                        "No {} on the sheet yet.",
                        label_of(system, "hands", "hands")
                    ),
                )
            }
        }
        "advance" => {
            let body = advance_block(k, state);
            if campaign_ending(state).is_none() {
                body.child(reset_controls(s, k, state))
            } else {
                body
            }
        }
        "readouts" => readouts_block(k, state),
        "combatants" => combatants_block(k, state),
        "narration" => return None,
        _ => return None,
    };
    let mut column = col().w_full().gap(8.0).key(format!("block-{}", block.id));
    // Pack prints its own family heading (Pack, Gear, Kit).
    // Actions keeps its heading so the strip does not read as more ways out.
    if block.id != "pack" {
        column = column.child(shell::kicker(k, &block.title));
    }
    Some(column.child(body))
}

fn component_allowed(face: DeskFace, id: &str) -> bool {
    match face {
        DeskFace::Player => matches!(
            id,
            "scene"
                | "seen"
                | "improvised"
                | "actions"
                | "reactions"
                | "sheet"
                | "conditions"
                | "pack"
                | "journal"
                | "hands"
                | "portrait"
                | "character_name"
                | "authored_resources"
                | "authored_actions"
                | "dice_pool"
                | "quorum_frame"
        ),
        DeskFace::Gm => matches!(
            id,
            "narration"
                | "advance"
                | "sheet"
                | "readouts"
                | "combatants"
                | "portrait"
                | "character_name"
                | "authored_resources"
                | "quorum_frame"
        ),
    }
}

/// Render a catalog component with caller-supplied sample data. Never reads the
/// live table state or attaches a live action handler.
pub(crate) fn preview_component(
    s: &Studio,
    k: &Kit,
    face: DeskFace,
    id: &str,
    sample: &Value,
) -> Option<El> {
    placed_component(s, k, face, id, sample, true)
}

fn placed_component(
    s: &Studio,
    k: &Kit,
    face: DeskFace,
    id: &str,
    state: &Value,
    preview: bool,
) -> Option<El> {
    let player = face == DeskFace::Player;
    if !component_allowed(face, id)
        || player
            && (state.get("seated") == Some(&Value::Bool(false))
                || state.get("party_sheets").is_some())
        || !player && !preview && state.get("party_sheets").is_none()
    {
        return None;
    }
    let pc = state.get("pc").filter(|pc| pc.is_object());
    let body = match id {
        "portrait" | "character_name" => {
            let identity = |actor: &Value| {
                let name = character_name(actor);
                if id == "portrait" {
                    portrait_tile(s, k, &string(actor, "portrait"), &name, !preview)
                } else {
                    shell::stack_title(k, &name)
                }
            };
            if player {
                identity(pc?)
            } else if let Some(party) = state.get("party_sheets").and_then(Value::as_array) {
                party
                    .iter()
                    .filter(|actor| actor.is_object())
                    .fold(col().w_full().gap(8.0), |column, actor| {
                        column.child(identity(actor))
                    })
            } else {
                identity(pc?)
            }
        }
        "authored_resources" => {
            let resources = authored_resources(k, authored_panel(state)?);
            if player {
                resources
            } else {
                col()
                    .w_full()
                    .gap(8.0)
                    .child(shell::stack_title(k, &character_name(pc?)))
                    .child(resources)
            }
        }
        "authored_actions" if campaign_ending(state).is_none() => {
            authored_actions(s, k, state, authored_panel(state)?, preview)
        }
        "dice_pool"
            if state.pointer("/system/id").and_then(Value::as_str) == Some("dicebound")
                && state.pointer("/system/pool") == Some(&Value::Bool(true))
                && authored_panel(state).is_none() =>
        {
            let pool = pc?.get("pool").unwrap_or(&Value::Null);
            let ratings = ["Brawn", "Finesse", "Vision", "Insight"]
                .into_iter()
                .map(|attr| (attr.to_string(), int_of(pool, attr).to_string()));
            col()
                .w_full()
                .gap(8.0)
                .child(shell::kicker(k, "Dice pool"))
                .child(stat_rows(k, ratings.collect()))
        }
        "quorum_frame"
            if state.pointer("/system/id").and_then(Value::as_str) == Some("quorum")
                && authored_panel(state).is_none() =>
        {
            let quorum = state.get("quorum").filter(|quorum| quorum.is_object())?;
            let digest = string(quorum, "digest");
            let frame_label = quorum_desk_label(quorum, "frame_label", "Frame");
            let mut frame = col()
                .w_full()
                .gap(6.0)
                .child(shell::kicker(k, &frame_label))
                .child(shell::prose(
                    k,
                    &if truth(quorum, "locked") {
                        "Frame locked".into()
                    } else {
                        format!("Digest {}", if digest.is_empty() { "—" } else { &digest })
                    },
                ));
            for warrant in array(quorum, "frame") {
                frame = frame.child(shell::prose(k, &authored_label(&warrant, "text")));
            }
            frame
        }
        _ => return None,
    };
    Some(col().w_full().key(format!("block-{id}")).child(body))
}

#[cfg(test)]
mod placement_tests {
    use super::*;
    use rune::{Env, Runtime};
    use serde_json::json;

    fn desk(state: Value) -> Runtime<Studio> {
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.table_state = Some(state);
        let mut rt = Runtime::new(
            studio,
            crate::view,
            (1200.0, 900.0),
            Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    fn sample() -> Value {
        json!({
            "seated": true,
            "system": {
                "rail": {"play": "Play", "you": "You"},
                "layout": {
                    "player": {
                        "play": ["character_name", "authored_actions", "authored_resources", "advance", "readouts"],
                        "hero": ["portrait", "sheet"],
                        "off": ["authored_resources"]
                    },
                    "gm": {"scene": ["advance", "character_name", "authored_resources", "authored_actions"]}
                }
            },
            "pc": {"name": "Mara"},
            "authored": {
                "resources": [{"id": "spark", "label": "Spark", "current": 3, "maximum": 5}],
                "tracks": [
                    {"id": "resolve", "label": "Resolve", "kind": "track", "current": 2, "maximum": 3},
                    {"id": "alarm", "label": "Alarm", "kind": "clock", "current": 4, "maximum": 4, "filled": true}
                ],
                "icons": ["scroll", "elder_sign"],
                "hand": [{"id": "notes", "label": "Notes", "icons": {"scroll": 2}, "plays": ["interpret"]}],
                "actions": [
                    {"id": "focus", "label": "Focus", "target": "self",
                     "roll": {"sides": 6, "outcomes": [
                        {"id": "setback", "label": "Setback", "min": 1, "max": 5},
                        {"id": "clear", "label": "Clear", "min": 6, "max": 6}
                     ]}},
                    {"id": "interpret", "label": "Interpret", "target": "actor",
                     "card": "notes", "icon": "scroll", "icon_cost": 1,
                     "targets": [{"id": "foe", "name": "Guard", "kind": "enemy"}]}
                ]
            }
        })
    }

    #[test]
    fn native_components_follow_placement_order_and_shelf() {
        let mut rt = desk(sample());
        assert!(
            rt.find("block-character_name").unwrap().1
                < rt.find("block-authored_actions").unwrap().1
        );
        assert!(rt.find("authored-send-focus-").is_some());
        assert!(rt.find("authored-icons").is_some());
        assert!(rt.find("authored-card-notes").is_some());
        assert!(rt.find("authored-send-interpret-foe").is_some());
        assert!(rt.find("block-advance").is_none());
        assert!(rt.find("block-readouts").is_none());
        assert!(rt.find("block-authored_resources").is_none());
        assert!(rt.find("authored-track-alarm").is_none());
        assert!(rt.find("block-portrait").is_none());

        rt.state.desk_tab = "you".into();
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("block-portrait").is_some());
        assert!(rt.find("block-sheet").is_some());
        assert!(rt.find("authored-resources").is_none());
        assert!(rt.find("block-authored_actions").is_none());

        rt.state.table_state.as_mut().unwrap()["system"]["layout"]["player"]["hero"] = json!([
            "authored_resources",
            "portrait",
            "character_name",
            "authored_actions"
        ]);
        rt.state.table_state.as_mut().unwrap()["system"]["layout"]["player"]["off"] = json!([]);
        rt.invalidate();
        rt.frame(0.0);
        let ids = [
            "authored_resources",
            "portrait",
            "character_name",
            "authored_actions",
        ];
        assert_eq!(
            zone_blocks(&rt.state, DeskFace::Player, "hero")
                .iter()
                .map(|block| block.id.as_str())
                .collect::<Vec<_>>(),
            ids,
        );
        for id in ids {
            assert!(rt.find(&format!("block-{id}")).is_some(), "missing {id}");
        }
        assert!(
            rt.find("authored-track-resolve").unwrap().1
                < rt.find("authored-track-alarm").unwrap().1
        );
        assert!(rt.find("authored-card-notes").is_some());
    }

    #[test]
    fn the_typing_box_stays_at_the_bottom_while_a_table_opens() {
        let mut rt = desk(sample());
        rt.state.table_state = None;
        rt.invalidate();
        for frame in 0..40 {
            rt.frame(frame as f64 * 0.05);
        }
        // The window here is 900 points tall.
        let (_, y) = rt.find("desk-say").unwrap();
        assert!(y > 800.0, "{y}");
    }

    #[test]
    fn native_components_do_not_cross_desk_roles() {
        let mut gm = sample();
        gm["party_sheets"] = json!([{"id": "private", "name": "Private sheet"}]);
        let mut rt = desk(gm);
        assert!(rt.find("block-character_name").is_none());
        assert!(rt.find("block-authored_actions").is_none());
        assert!(rt.find("authored-track-alarm").is_none());
        assert!(rt.find("authored-card-notes").is_none());
        rt.state.desk_face = DeskFace::Gm;
        rt.state.gm_stage("table");
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("block-advance").is_some());
        assert!(rt.find("block-character_name").is_some());
        assert!(rt.find("block-authored_resources").is_some());
        assert!(rt.find("authored-track-alarm").is_some());
        assert!(rt.find("block-authored_actions").is_none());
        assert!(rt.find("authored-card-notes").is_none());
    }

    #[test]
    fn authored_roll_faces_follow_the_published_bands() {
        let state = sample();
        let focus = state.pointer("/authored/actions/0").unwrap();
        assert_eq!(
            authored_roll(focus).as_deref(),
            Some("d6 · 1–5 Setback · 6 Clear")
        );
        assert_eq!(
            authored_roll(state.pointer("/authored/actions/1").unwrap()),
            None
        );
    }

    #[test]
    fn dicebound_readout_does_not_replace_the_round_controls() {
        let mut rt = desk(json!({
            "system": {
                "id": "dicebound",
                "pool": true,
                "layout": {"player": {"play": ["actions"], "hero": ["dice_pool", "sheet"]}}
            },
            "pc": {"name": "Mara", "vitals_chosen": true, "dice_chosen": true, "pool": {"Brawn": 2}}
        }));
        assert!(rt.find("roll-pool").is_some());
        assert!(rt.find("block-dice_pool").is_none());
        rt.state.desk_tab = "you".into();
        rt.invalidate();
        rt.frame(0.0);
        assert!(rt.find("block-dice_pool").is_some());
        assert!(rt.find("roll-pool").is_none());
    }

    #[test]
    fn rail_pulses_when_pack_or_journal_gains_a_row() {
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.desk_face = DeskFace::Player;
        studio.desk_tab = "play".into();
        studio.table_state = Some(json!({
            "hand": [{"id": "knife", "name": "Knife"}],
            "journal": [{"id": "j1", "text": "Fog"}],
            "journal_codex": {"scenario": [{"id": "j1", "text": "Fog"}]},
            "objectives": [],
            "pc": {"hp": 10, "sanity": 10, "conditions": [], "hands": [], "ailments": [], "pool": {}},
            "system": {"id": "dicebound", "pool": true, "help": {}},
            "last_shown": []
        }));
        sync_rail_notices(&mut studio);
        assert!(studio.rail_pulse.get("pack").copied().unwrap_or(0) == 0);

        studio.table_state = Some(json!({
            "hand": [
                {"id": "knife", "name": "Knife"},
                {"id": "letter", "name": "Letter", "unread": true, "readable": true}
            ],
            "journal": [
                {"id": "j1", "text": "Fog"},
                {"id": "j2", "text": "Bell"}
            ],
            "journal_codex": {
                "scenario": [
                    {"id": "j1", "text": "Fog"},
                    {"id": "j2", "text": "Bell"}
                ]
            },
            "objectives": [],
            "pc": {"hp": 10, "sanity": 10, "conditions": [], "hands": [], "ailments": [], "pool": {}},
            "system": {"id": "dicebound", "pool": true, "help": {}},
            "last_shown": []
        }));
        sync_rail_notices(&mut studio);
        assert_eq!(studio.rail_pulse.get("pack").copied().unwrap_or(0), 1);
        assert_eq!(studio.rail_pulse.get("journal").copied().unwrap_or(0), 1);
        assert_eq!(pack_unread_count(studio.table_state.as_ref().unwrap()), 1);

        studio.set_desk_tab("pack");
        assert_eq!(studio.rail_pulse.get("pack").copied().unwrap_or(0), 0);
    }
}

fn has_conditions(state: &Value) -> bool {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    !array_strings(pc.get("ailments")).is_empty() || !array_strings(pc.get("conditions")).is_empty()
}

fn reaction_waiting(state: &Value) -> bool {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let pending = pc.get("pending_attack").cloned().unwrap_or(Value::Null);
    pending.is_object()
}

/// The seated person is the one the blow is waiting on. A different seat, and the GM, are not.
fn seated_can_answer(state: &Value) -> bool {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    if !pc.get("pending_attack").is_some_and(Value::is_object) {
        return false;
    }
    let seat = string(state, "seat");
    let id = string(pc, "id");
    seat.is_empty() || id.is_empty() || seat == id
}

fn reactions_placed(s: &Studio) -> bool {
    ["play", "hero", "pack", "journal", "hands"]
        .iter()
        .any(|zone| {
            zone_blocks(s, DeskFace::Player, zone)
                .iter()
                .any(|block| block.id == "reactions")
        })
}

/// Whether the rules wait for this player and no page has the control to answer.
fn asks_without_control(s: &Studio, authored: &Value) -> bool {
    let asked = array(authored, "actions");
    asked
        .iter()
        .any(|row| string(row, "id").starts_with("answer-"))
        && !enedi_core::seat_controls::ANSWERS.iter().any(|id| {
            player_tabs(s).iter().any(|(zone, _, _)| {
                zone_blocks(s, DeskFace::Player, zone)
                    .iter()
                    .any(|block| block.id == *id)
            })
        })
}

/// The layout has no reaction control. The person the blow belongs to still gets one answer.
fn offer_standard_answer(s: &Studio, state: &Value) -> bool {
    if s.desk_face != DeskFace::Player || !seated_can_answer(state) {
        return false;
    }
    let system = state.get("system").unwrap_or(&Value::Null);
    if truth_false(system, "reactions")
        || pending_theater(s).is_some()
        || campaign_ending(state).is_some()
        || authored_panel(state).is_some()
        || reactions_placed(s)
    {
        return false;
    }
    true
}

fn standard_answer(s: &Studio, k: &Kit, state: &Value) -> El {
    col()
        .key("standard-answer")
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Answer"))
        .child(shell::prose(
            k,
            "This layout has no reaction control. The person the blow belongs to can still answer.",
        ))
        .child(reactions_block(s, k, state))
}

fn scene_block(s: &Studio, k: &Kit, state: &Value) -> El {
    let place = state.get("location").cloned().unwrap_or(Value::Null);
    let mut column = col().w_full().gap(8.0);
    let name = string(&place, "name");
    if !name.is_empty() {
        column = column.child(shell::stack_title(k, &name));
    }
    let description = string(&place, "description");
    if !description.is_empty() {
        column = column.child(shell::prose(k, &description));
    }
    let reading = place.get("light_reading").filter(|r| r.is_object());
    let env = {
        let effective = string(&place, "effective_environment");
        if effective.is_empty() || reading.is_some() {
            string(&place, "environment")
        } else {
            effective
        }
    };
    let lamp = match reading {
        Some(reading) => scene_light_reading(reading),
        None => scene_light(
            &env,
            place.get("light").and_then(Value::as_i64).unwrap_or(0),
        ),
    };
    if let Some(facts) = scene_facts(s, k, &env, &lamp, state.get("present")) {
        column = column.child(facts);
    }
    column
}

fn scene_facts(s: &Studio, k: &Kit, env: &str, lamp: &str, present: Option<&Value>) -> Option<El> {
    // One fact to a line. Side by side in a narrow panel, three tiles cut their words off.
    let mut row = col().w_full().gap(6.0).key("scene-facts");
    let mut any = false;
    let air = scene_air(env);
    if !air.is_empty() {
        any = true;
        row = row.child(scene_fact(k, "Air", &air));
    }
    if !lamp.is_empty() {
        any = true;
        row = row.child(scene_fact(k, "Light", lamp));
    }
    let people = present
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let names: Vec<String> = people
        .iter()
        .map(|person| string(person, "name"))
        .filter(|name| !name.is_empty())
        .collect();
    if !names.is_empty() {
        any = true;
        row = row.child(company_fact(s, k, &people, &names));
    }
    any.then_some(row)
}

fn scene_fact(k: &Kit, label: &str, value: &str) -> El {
    row()
        .w_full()
        .gap(8.0)
        .child(
            text(label.to_owned())
                .font(TextStyle {
                    weight: 650.0,
                    size: 13.0,
                    ..k.ty.small
                })
                .color(shell::dark_kicker())
                .w(44.0),
        )
        .child(
            text(value.to_owned())
                .font(TextStyle {
                    size: 14.0,
                    weight: 600.0,
                    ..k.ty.body
                })
                .color(shell::cream())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn company_fact(s: &Studio, k: &Kit, people: &[Value], names: &[String]) -> El {
    let mut body = row().w_full().gap(8.0).items_center();
    if people.len() == 1 {
        body = body.child(person_mark(s, k, &people[0]));
    }
    body = body.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(kicker_line(k, "With you"))
            .child(
                text(names.join(", "))
                    .font(TextStyle {
                        size: 14.0,
                        weight: 650.0,
                        ..k.ty.body
                    })
                    .color(shell::cream())
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            ),
    );
    body.padding(8.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.12))
}

fn person_mark(s: &Studio, k: &Kit, person: &Value) -> El {
    let name = string(person, "name");
    let mark = el().size(32.0, 32.0).radius(6.0).clip_soft(0.0);
    if let Some(pixels) = portrait_art(s, &string(person, "portrait")) {
        return mark.pixels_fit(&pixels, SurfaceFit::Fill);
    }
    mark.center().fill(shell::color("#1f1c19")).child(
        text(initials(&name))
            .font(TextStyle {
                size: 13.0,
                weight: 700.0,
                ..k.ty.small
            })
            .color(shell::dark_kicker()),
    )
}

fn seen_block(k: &Kit, state: &Value, gm: bool) -> Option<El> {
    let place = state.get("location").cloned().unwrap_or(Value::Null);
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let pool = truth(&system, "pool");
    let exits = if exit_locked(state) {
        Vec::new()
    } else {
        shown_exits(&place, gm)
    };
    let places = array(state, "places");
    let ground = array(state, "ground");
    // Examine chips wait until Look around. The GM face can still see them.
    let show_places = !places.is_empty() && (!pool || gm) && (gm || !awaiting_glance(state));
    if exits.is_empty() && !show_places && ground.is_empty() {
        return None;
    }
    let mut column = col().w_full().gap(8.0);
    if !exits.is_empty() {
        let owner = rows_object("exits", exits);
        column = column.child(exits_list(k, &owner));
    }
    if show_places {
        column = column.child(action_list(
            k,
            "Look closer",
            "places",
            state,
            "/api/examine",
            "feature",
            "examine",
        ));
    }
    if !ground.is_empty() {
        column = column.child(action_list(
            k,
            "Here",
            "ground",
            state,
            "/api/take",
            "item",
            "take",
        ));
    }
    Some(column)
}

fn improvised_block(k: &Kit, state: &Value) -> Option<El> {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    if !truth(&pc, "in_combat") {
        return None;
    }
    let rows = array(state, "improvised");
    if rows.is_empty() {
        return None;
    }
    let mut column = col().w_full().gap(6.0);
    for row in rows {
        let id = string(&row, "id");
        let name = string(&row, "name");
        column = column.child(shell::prose(k, &name));
        for ability in array(&row, "abilities") {
            let ability_name = string(&ability, "name");
            if ability_name.is_empty() || id.is_empty() {
                continue;
            }
            let targets = if truth(&ability, "needs_target") {
                array(state, "enemies")
                    .into_iter()
                    .map(|enemy| (string(&enemy, "id"), string(&enemy, "name")))
                    .filter(|(id, _)| !id.is_empty())
                    .map(Some)
                    .collect::<Vec<_>>()
            } else {
                vec![None]
            };
            for target in targets {
                let item = id.clone();
                let ability_id = ability_name.clone();
                let (label, key) = if let Some((id, name)) = &target {
                    (
                        format!("{ability_name} · {name}"),
                        format!("improvise-{item}-{}-{id}", slug(&ability_id)),
                    )
                } else {
                    (
                        ability_name.clone(),
                        format!("improvise-{item}-{}", slug(&ability_id)),
                    )
                };
                let target = target.map(|(id, _)| id);
                column = column.child(
                    Button::new(label)
                        .variant(ButtonVariant::Outline)
                        .disabled(!truth(&ability, "affordable"))
                        .on_press(move |s: &mut Studio| {
                            s.desk_act(
                                "/api/improvise",
                                serde_json::json!({ "item": item, "ability": ability_id, "target": target }),
                            );
                        })
                        .build(k)
                        .key(key),
                );
            }
        }
    }
    Some(column)
}

fn authored_panel(state: &Value) -> Option<&Value> {
    state.get("authored").filter(|panel| panel.is_object())
}

fn authored_label(row: &Value, key: &str) -> String {
    let label = string(row, key);
    if label.is_empty() {
        string(row, "id")
    } else {
        label
    }
}

/// A rulebook writes a limit this high for a number that has none, and a bar
/// that is always almost empty says nothing.
const NO_LIMIT: i64 = 99;

fn count(k: &Kit, label: &str, now: i64, most: i64) -> El {
    let shown = if most < NO_LIMIT {
        format!("{now}/{most}")
    } else {
        now.to_string()
    };
    row()
        .gap(8.0)
        .px(10.0)
        .py(6.0)
        .radius(6.0)
        .items_center()
        .fill(shell::color("#2a2622"))
        .child(
            text(label.to_owned())
                .font(k.ty.small)
                .color(shell::muted()),
        )
        .child(
            text(shown)
                .font(TextStyle {
                    weight: 700.0,
                    size: 15.0,
                    ..k.ty.small
                })
                .color(shell::cream()),
        )
}

fn authored_resources(k: &Kit, authored: &Value) -> El {
    let mut column = col()
        .w_full()
        .gap(8.0)
        .key("authored-resources")
        .child(shell::kicker(k, "Resources"));
    // A few numbers with limits are bars. A long sheet of them is a page of bars that
    // hides the actions, so there each number is a small plate.
    let resources = array(authored, "resources");
    let bars = resources.len() <= 4;
    let mut plates = row().w_full().gap(6.0).flex_wrap().key("authored-numbers");
    let mut any = false;
    for resource in &resources {
        let label = authored_label(resource, "label");
        let key = format!("authored-resource-{}", string(resource, "id"));
        let (now, most) = (int_of(resource, "current"), int_of(resource, "maximum"));
        if bars && most < NO_LIMIT {
            column = column.child(meter(k, &label, now, most, "#C6A15A").key(key));
        } else {
            any = true;
            plates = plates.child(count(k, &label, now, most).key(key));
        }
    }
    if any {
        column = column.child(plates);
    }
    for worked in array(authored, "derived") {
        let now = match &worked["current"] {
            Value::Bool(true) => "Yes".to_string(),
            Value::Bool(false) => "No".to_string(),
            now => now.to_string(),
        };
        let line = format!("{}: {now}", authored_label(&worked, "label"));
        let why = string(&worked, "why");
        let mut lines = col()
            .w_full()
            .gap(2.0)
            .key(format!("authored-derived-{}", string(&worked, "id")))
            .child(shell::prose(k, &line));
        // One that nothing changes needs no account of itself.
        if why.contains(',') {
            lines = lines.child(shell::prose(k, &why));
        }
        column = column.child(lines);
    }
    for pot in array(authored, "pots") {
        let held = array(&pot, "rows");
        let held = held.iter().map(|row| {
            let (who, what) = (string(row, "who"), string(row, "what"));
            format!("{who} {} {what}", int_of(row, "amount"))
        });
        let held = held.collect::<Vec<_>>().join(", ");
        let locked = if truth(&pot, "locked") {
            " · Locked"
        } else {
            ""
        };
        let line = format!("{}{locked}: {held}", authored_label(&pot, "label"));
        let key = format!("authored-pot-{}", string(&pot, "id"));
        column = column.child(shell::prose(k, &line).key(key));
    }
    let asked = array(authored, "actions");
    for canvas in array(authored, "drawings") {
        if asked.iter().any(|row| row["sketch"]["id"] == canvas["id"]) {
            continue;
        }
        column = column.child(crate::drawing::standing(k, &canvas));
    }
    for board in array(authored, "pushed") {
        // The open question draws the board already.
        if asked.iter().any(|row| row["launch"]["id"] == board["id"]) {
            continue;
        }
        column = column.child(crate::pushing::standing(k, &board));
    }
    let tracks = array(authored, "tracks");
    if !tracks.is_empty() {
        column = column.child(shell::kicker(k, "Tracks & clocks"));
        for track in tracks {
            let id = string(&track, "id");
            let label = authored_label(&track, "label");
            let clock = string(&track, "kind") == "clock";
            let (kind, color) = if clock {
                (
                    if truth(&track, "filled") {
                        "Clock · Filled"
                    } else {
                        "Clock"
                    },
                    "#65a9c5",
                )
            } else {
                ("Track", "#C6A15A")
            };
            column = column.child(
                col()
                    .w_full()
                    .gap(4.0)
                    .key(format!("authored-track-{id}"))
                    .child(shell::prose(k, kind))
                    .child(meter(
                        k,
                        &label,
                        int_of(&track, "current"),
                        int_of(&track, "maximum"),
                        color,
                    )),
            );
        }
    }
    column
}

fn authored_cost(action: &Value, resources: &[Value]) -> String {
    let costs: Vec<_> = action
        .get("cost")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(id, amount)| {
            let label = resources
                .iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
                .map_or_else(|| id.clone(), |row| authored_label(row, "label"));
            format!("{amount} {label}")
        })
        .collect();
    costs.join(" · ")
}

fn authored_request(action: &str, target: Option<&str>) -> Value {
    match target {
        Some(target) => {
            serde_json::json!({"type": "kernel_action", "action": action, "target": target})
        }
        None => serde_json::json!({"type": "kernel_action", "action": action}),
    }
}

fn icon_label(id: &str) -> &str {
    match id {
        "skull" => "Skull",
        "elder_sign" => "Elder Sign",
        "tentacle" => "Tentacle",
        "scroll" => "Scroll",
        _ => id,
    }
}

fn authored_named(rows: &[Value], id: &str) -> String {
    rows.iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
        .map_or_else(|| id.to_string(), |row| authored_label(row, "label"))
}

fn authored_roll(action: &Value) -> Option<String> {
    let roll = action.get("roll")?;
    let bands: Vec<_> = array(roll, "outcomes")
        .iter()
        .map(|band| {
            let min = int_of(band, "min");
            let max = int_of(band, "max");
            let faces = if min == max {
                min.to_string()
            } else {
                format!("{min}–{max}")
            };
            format!("{faces} {}", authored_label(band, "label"))
        })
        .collect();
    (!bands.is_empty()).then(|| format!("d{} · {}", int_of(roll, "sides"), bands.join(" · ")))
}

/// A roll holds the table until its seat continues it. The rest of the table reads so
/// here, above the page, because most panels have no wait line of their own.
fn roll_wait(k: &Kit, state: &Value) -> Option<El> {
    let waiting = string(state, "waiting");
    if waiting.is_empty() || truth(state, "roll_continue") || authored_panel(state).is_some() {
        return None;
    }
    Some(
        col()
            .key("roll-wait")
            .w_full()
            .child(shell::prose(k, &waiting)),
    )
}

/// The player's own waiting roll, over the middle of the window. The card of the roll
/// before it is read first.
pub(crate) fn roll_modal(s: &Studio, k: &Kit, window: (f32, f32)) -> Option<El> {
    let state = s.table_state.as_ref()?;
    if s.surface != crate::model::Surface::Desk
        || s.desk_face != DeskFace::Player
        || s.editor_open
        || s.platform.gated()
        || !truth(state, "roll_continue")
        || truth(state, "turn_pending")
        || creating(s)
        || pending_theater(s).is_some()
    {
        return None;
    }
    let card = col()
        .key("roll-modal")
        .w((window.0 - 32.0).min(420.0))
        .gap(16.0)
        .padding(28.0)
        .radius(8.0)
        .fill(shell::ink())
        .border(1.0, shell::brass().alpha(0.65))
        .child(shell::stack_title(k, "A roll is waiting"))
        .child(shell::prose(k, "Continue to throw your dice."))
        .child(
            Button::new("Continue")
                .variant(ButtonVariant::Submit)
                .disabled(crate::table::pending_action().is_some())
                .on_press(|s: &mut Studio| {
                    s.desk_act("/api/act", serde_json::json!({"type": "continue_roll"}));
                })
                .build(k)
                .w_full()
                .key("roll-continue"),
        );
    Some(
        rune::el()
            .key("roll-scrim")
            .absolute(0.0, 0.0)
            .w(window.0)
            .h(window.1)
            .fill(shell::ink_deep().alpha(0.55))
            .center()
            // The table takes nothing else until the dice are thrown.
            .modal(false, |_: &mut Studio| {})
            .on_press(|_: &mut Studio| {})
            .child(card),
    )
}

/// Each pile this seat may see, by name: its cards where they lie open, else a count.
fn authored_pile(zone: &Value) -> String {
    let cards: Vec<String> = array(zone, "cards")
        .iter()
        .map(|card| {
            let name = authored_label(card, "label");
            let cites = array_strings(card.get("cites"));
            match (cites.is_empty(), truth(card, "gap")) {
                (false, _) => format!("{name} (backed by {})", cites.join(", ")),
                (true, true) => format!("{name} (nothing backs it yet)"),
                _ => match card["by"].as_str() {
                    Some(player) => format!("{name} ({player})"),
                    None => name,
                },
            }
        })
        .collect();
    let held = match (cards.is_empty(), int_of(zone, "count")) {
        (false, _) => enedi_core::card_layouts::line(&zone["cards"], &cards),
        (true, 0) => "empty".into(),
        (true, 1) => "1 card".into(),
        (true, count) => format!("{count} cards"),
    };
    let line = format!("{}: {held}", authored_label(zone, "label"));
    match zone["says"].as_str() {
        Some(says) => format!("{line} · {says}"),
        None => line,
    }
}

/// Where this character stands, what they carry, what is upon them and who is
/// against them.
fn authored_journey(k: &Kit, authored: &Value) -> Option<El> {
    let journey = authored.get("journey").filter(|row| row.is_object())?;
    let name = |row: &Value| {
        let name = string(row, "name");
        if name.is_empty() {
            authored_label(row, "label")
        } else {
            name
        }
    };
    let place: Vec<String> = (["place", "climate"].iter())
        .filter_map(|key| journey.get(*key).filter(|row| row.is_object()))
        .map(name)
        .collect();
    let items: Vec<String> = (array(journey, "items").iter())
        .map(|row| {
            let mut line = name(row);
            if truth(row, "worn") {
                line.push_str(" (equipped)");
            }
            if let Some(left) = row.get("charges").and_then(Value::as_i64) {
                line.push_str(&format!(" · {left} left"));
            }
            line
        })
        .collect();
    let mut upon = array_strings(journey.get("statuses"));
    for row in array(journey, "tokens") {
        upon.push(format!("{} {}", name(&row), int_of(&row, "count")));
    }
    let foes: Vec<String> = (array(journey, "foes").iter())
        .map(|row| {
            let health = &row["health"];
            if truth(row, "down") {
                format!("{} · down", name(row))
            } else if health.is_object() {
                format!("{} · {} {}", name(row), name(health), health["current"])
            } else {
                name(row)
            }
        })
        .collect();
    let mut column = col().w_full().gap(4.0).key("authored-journey");
    for (title, lines) in [
        ("Where you are", place),
        ("Carrying", items),
        ("On you", upon),
        ("Foes here", foes),
    ]
    .into_iter()
    .chain(crate::story_lines::lines(journey))
    {
        if !lines.is_empty() {
            column = column.child(shell::kicker(k, title));
        }
        for line in lines {
            column = column.child(shell::prose(k, &line));
        }
    }
    Some(column)
}

/// The box a player writes an answer in. What they type stays theirs until sent.
fn authored_words(s: &Studio, k: &Kit, action: &Value, key: &str) -> El {
    let blank = rune::TextEdit::new("");
    let line = s.drafts.get(key).unwrap_or(&blank);
    let most = int_of(action, "write");
    let left = most - line.text.trim().chars().count() as i64;
    let limits = &action["number"];
    let help = if limits.is_object() {
        let (from, to) = (int_of(limits, "from"), int_of(limits, "to"));
        format!("A whole number from {from} to {to}")
    } else if left < 0 {
        format!("{} letters too long", -left)
    } else {
        format!("{left} letters left")
    };
    let edit = key.to_string();
    let line = Field::new()
        .label("Your words")
        .control(
            TextInput::new(line)
                .label("Your words")
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&edit))
                .on_change(|_: &mut Studio, _| {})
                .build(k)
                .key(format!("{key}-box")),
        )
        .build(k);
    col()
        .w_full()
        .gap(4.0)
        .child(line)
        .child(shell::prose(k, &help))
}

/// One character's place at the table in words: its team, the role that is
/// known, who plays it, and whether it is out.
pub(crate) fn place_line(row: &Value, name: &dyn Fn(&str) -> String) -> String {
    let id = string(row, "id");
    let mut parts = vec![name(&id)];
    for part in ["team", "role"] {
        parts.extend(row[part].as_str().map(str::to_string));
    }
    if let Some(player) = row["player"].as_str().filter(|player| *player != id) {
        parts.push(format!("played by {}", name(player)));
    }
    if row["out"] == true {
        parts.push("out of the game".into());
    }
    parts.join(" · ")
}

/// Who is at the table, where the book has teams, roles or standing in, and a
/// button for each character this player may play besides the one shown.
fn authored_places(s: &Studio, k: &Kit, state: &Value, authored: &Value) -> Option<El> {
    let rows = array(authored, "table");
    if rows.is_empty() {
        return None;
    }
    let seats = [array(state, "seats"), array(state, "places")].concat();
    let name = |id: &str| {
        let seat = seats.iter().find(|seat| string(seat, "id") == id);
        let known = seat.map(|seat| string(seat, "name")).unwrap_or_default();
        if known.is_empty() {
            id.to_string()
        } else {
            known
        }
    };
    let playing = string(state, "seat");
    let mut places = col()
        .w_full()
        .gap(4.0)
        .key("authored-table")
        .child(shell::kicker(k, "At the table"));
    for place in &rows {
        places = places.child(shell::prose(k, &place_line(place, &name)));
        let id = string(place, "id");
        if s.desk_face == DeskFace::Player && place["mine"] == true && id != playing {
            let sent = id.clone();
            places = places.child(
                Button::new(format!("Play as {}", name(&id)))
                    .variant(ButtonVariant::Outline)
                    .disabled(crate::table::busy())
                    .on_press(move |s: &mut Studio| {
                        s.desk_act("/api/seats/claim", serde_json::json!({"seat": sent}))
                    })
                    .build(k)
                    .key(format!("authored-play-as-{id}")),
            );
        }
    }
    Some(places)
}

fn authored_actions(s: &Studio, k: &Kit, state: &Value, authored: &Value, preview: bool) -> El {
    let mut column = col().w_full().gap(8.0).key("authored-actions");
    let pending = preview || crate::table::busy() || truth(state, "turn_pending");
    if let Some(waiting) = authored["waiting"]
        .as_str()
        .filter(|v| !v.is_empty() && !truth(state, "roll_continue"))
    {
        column = column.child(shell::prose(k, waiting));
    }
    if let Some(turn) = authored["turn"]["says"].as_str() {
        column = column.child(shell::prose(k, turn).key("authored-turn"));
    }
    if let Some(clock) = crate::answer_clock::line(k, authored, preview) {
        column = column.child(clock);
    }
    // The latest messages that only this seat may read.
    let told = authored["signals"]
        .as_array()
        .map_or(&[][..], Vec::as_slice);
    for (n, line) in told.iter().enumerate().skip(told.len().saturating_sub(3)) {
        let line = line.as_str().unwrap_or("");
        column = column.child(shell::prose(k, line).key(format!("authored-signal-{n}")));
    }
    for board in array(authored, "boards") {
        let pick = |s: &mut Studio, action: &str, _: &str| send_authored(s, action, None);
        column = column.child(crate::table_board::table(
            s,
            k,
            &board,
            authored,
            pending || preview,
            pick,
        ));
    }
    if let Some(score) = crate::score_sheet::panel(k, &authored["score"]) {
        column = column.child(score);
    }
    for thing in array(authored, "things") {
        if let Some(line) = thing.as_str() {
            column = column.child(shell::prose(k, line));
        }
    }
    if let Some(log) = crate::written_down::panel(k, &authored["written_down"]) {
        column = column.child(log);
    }
    if let Some(places) = authored_places(s, k, state, authored) {
        column = column.child(places);
    }
    // A player's own dice stay in view below the page.
    if s.desk_face != DeskFace::Player {
        if let Some(rolled) = authored_rolls(s, k, authored) {
            column = column.child(rolled);
        }
    }
    if let Some(journey) = authored_journey(k, authored) {
        column = column.child(journey);
    }
    let zones = array(authored, "zones");
    if !zones.is_empty() {
        column = column.child(shell::kicker(k, "Cards"));
    }
    for zone in zones {
        column = column.child(shell::prose(k, &authored_pile(&zone)));
    }
    let resources = array(authored, "resources");
    let actions = array(authored, "actions");
    let icons = array_strings(authored.get("icons"));
    let hand = array(authored, "hand");
    if !icons.is_empty() {
        let legend = icons
            .iter()
            .map(|icon| icon_label(icon))
            .collect::<Vec<_>>()
            .join(" · ");
        column = column.child(
            col()
                .w_full()
                .gap(4.0)
                .key("authored-icons")
                .child(shell::kicker(k, "Icons"))
                .child(shell::prose(k, &legend)),
        );
    }
    if authored.get("hand").is_some_and(Value::is_array) {
        let mut cards = col()
            .w_full()
            .gap(4.0)
            .key("authored-hand")
            .child(shell::kicker(k, "Hand"));
        if hand.is_empty() {
            cards = cards.child(shell::prose(k, "No cards in hand."));
        }
        for card in &hand {
            let counts = icons
                .iter()
                .filter_map(|icon| {
                    let count = card.get("icons")?.get(icon.as_str())?.as_i64()?;
                    Some(format!("{count} {}", icon_label(icon)))
                })
                .collect::<Vec<_>>();
            let plays = array_strings(card.get("plays"))
                .iter()
                .map(|id| authored_named(&actions, id))
                .collect::<Vec<_>>();
            let mut item = col()
                .w_full()
                .gap(4.0)
                .key(format!("authored-card-{}", string(card, "id")))
                .child(shell::kicker(k, &authored_label(card, "label")));
            if !counts.is_empty() {
                item = item.child(shell::prose(k, &counts.join(" · ")));
            }
            if !plays.is_empty() {
                item = item.child(shell::prose(k, &format!("Plays: {}", plays.join(" · "))));
            }
            cards = cards.child(item);
        }
        column = column.child(cards);
    }
    column = column.child(shell::kicker(k, "Actions"));
    // What needs no more words than its name is one button beside the others.
    let mut short = row().w_full().gap(6.0).flex_wrap().key("authored-short");
    let mut any_short = false;
    let mut long = Vec::new();
    for action in &actions {
        let id = string(action, "id");
        if id.is_empty() {
            continue;
        }
        let label = authored_label(action, "label");
        // An action on someone else names each person it may be aimed at.
        let aimed = action.get("target").and_then(Value::as_str);
        let targeted = matches!(aimed, Some("actor" | "other"));
        let targets = if targeted {
            array(action, "targets")
        } else {
            Vec::new()
        };
        let mut reason = string(action, "blocked");
        if targeted
            && reason.is_empty()
            && targets.iter().all(|target| string(target, "id").is_empty())
        {
            reason = "No available target".into();
        }
        let disabled = pending || !reason.is_empty();
        let bare = action.get("write").is_none()
            && action.get("pick").is_none()
            && action.get("card").is_none()
            && authored_roll(action).is_none()
            && authored_cost(action, &resources).is_empty();
        if aimed == Some("self") && reason.is_empty() && bare {
            any_short = true;
            short = short.child(authored_button(k, label, &id, None, disabled, preview));
            continue;
        }
        let mut card = col().w_full().gap(4.0).key(format!("authored-action-{id}"));
        // The button names an action on yourself.
        if aimed != Some("self") || action.get("write").is_some() {
            card = card.child(shell::kicker(k, &label));
        }
        let cost = authored_cost(action, &resources);
        if !cost.is_empty() {
            card = card.child(shell::prose(k, &cost));
        }
        if let Some(card_id) = action.get("card").and_then(Value::as_str) {
            let icon = string(action, "icon");
            card = card.child(shell::prose(
                k,
                &format!(
                    "Card: {} · {} {}",
                    authored_named(&hand, card_id),
                    int_of(action, "icon_cost"),
                    icon_label(&icon)
                ),
            ));
        }
        if let Some(roll) = authored_roll(action) {
            card = card.child(shell::prose(k, &roll));
        }
        if !reason.is_empty() {
            card = card.child(shell::prose(k, &reason));
        }
        if action.get("write").is_some() {
            let key = format!("@authored-words:{id}");
            card = card.child(authored_words(s, k, action, &key));
            let empty = s
                .drafts
                .get(&key)
                .is_none_or(|line| line.text.trim().is_empty());
            let button = authored_button(k, "Send".into(), &id, None, disabled || empty, preview);
            long.push(card.child(button));
            continue;
        }
        if action["launch"].is_object() {
            let why = crate::pushing::unfinished(s, action);
            let request = with_picked(
                authored_request(&id, None),
                crate::pushing::answer(s, action),
            );
            let off = disabled || why.is_some();
            let button = authored_sender(k, "Push".into(), &id, None, request, off, preview);
            card = card
                .child(shell::kicker(k, &label))
                .child(crate::pushing::panel(s, k, action));
            if let Some(why) = why {
                card = card.child(shell::prose(k, &why));
            }
            long.push(card.child(button));
            continue;
        }
        if action["sketch"].is_object() {
            let why = crate::drawing::unfinished(s, action);
            let request = with_picked(
                authored_request(&id, None),
                crate::drawing::answer(s, action),
            );
            let off = disabled || why.is_some();
            let button =
                authored_sender(k, "Done drawing".into(), &id, None, request, off, preview);
            card = card
                .child(shell::kicker(k, &label))
                .child(crate::drawing::panel(s, k, action));
            if let Some(why) = why {
                card = card.child(shell::prose(k, &why));
            }
            long.push(card.child(button));
            continue;
        }
        if action["pick"].is_object() {
            let why = crate::picking::unfinished(s, action);
            let button = authored_button(
                k,
                "Done".into(),
                &id,
                None,
                disabled || why.is_some(),
                preview,
            );
            card = card
                .child(shell::kicker(k, &label))
                .child(crate::picking::panel(s, k, action));
            if let Some(why) = why {
                card = card.child(shell::prose(k, &why));
            }
            long.push(card.child(button));
            continue;
        }
        match aimed {
            Some("self") => {
                card = card.child(authored_button(k, label, &id, None, disabled, preview))
            }
            Some("actor" | "other") => {
                for target in targets {
                    let target_id = string(&target, "id");
                    if !target_id.is_empty() {
                        let name = authored_label(&target, "name");
                        let kind = string(&target, "kind");
                        let label = if kind.is_empty() {
                            name
                        } else {
                            format!("{name} · {kind}")
                        };
                        card = card.child(authored_button(
                            k,
                            label,
                            &id,
                            Some(&target_id),
                            disabled,
                            preview,
                        ));
                    }
                }
            }
            _ => {}
        }
        long.push(card);
    }
    if any_short {
        column = column.child(short);
    }
    for card in long {
        column = column.child(card);
    }
    column
}

/// The newest dice at a table that plays from a rulebook, and which throw they are.
fn authored_throw(state: &Value) -> Option<(String, &Value)> {
    let rolled = state.get("authored")?.get("rolled")?;
    let number = rolled.get("number").and_then(Value::as_i64)?;
    Some((format!("rolled-{number}"), rolled))
}

fn authored_dice(roll: &Value) -> Vec<TheaterDie> {
    array(roll, "dice")
        .iter()
        .take(12)
        .map(|die| {
            let shown = match die.get("shows").and_then(Value::as_object) {
                Some(symbols) => symbols
                    .iter()
                    .flat_map(|(name, count)| {
                        let first = name.chars().next().unwrap_or('·').to_string();
                        std::iter::repeat_n(first, count.as_i64().unwrap_or(0).clamp(0, 3) as usize)
                    })
                    .collect::<String>(),
                None => value_text(die.get("face").unwrap_or(&Value::Null)),
            };
            TheaterDie {
                sides: int_of(die, "sides").clamp(3, 20) as usize,
                shown: if shown.is_empty() { "·".into() } else { shown },
                tone: DieTone::Plain,
                frames: D6_FRAMES,
            }
        })
        .collect()
}

/// The dice of the last action, whose they were, and what they came to.
fn authored_rolls(s: &Studio, k: &Kit, authored: &Value) -> Option<El> {
    let rolls = array(authored.get("rolled")?, "rolls");
    let mut tray = col().w_full().gap(8.0).key("authored-rolled");
    for (at, roll) in rolls.iter().enumerate() {
        let who = [string(roll, "by"), string(roll, "label")];
        let who: Vec<String> = who.into_iter().filter(|word| !word.is_empty()).collect();
        let dice = authored_dice(roll);
        let thrown = array(roll, "dice");
        let tile = if dice.len() > 4 { 38.0 } else { 48.0 };
        let mut plates = row().gap(8.0).items_center().flex_wrap().w_full();
        for (index, die) in dice.iter().enumerate() {
            let aside = truth(&thrown[index], "aside");
            plates = plates.child(
                theater_die_plate(k, die, s.theater_dice_until, index, tile)
                    .opacity(if aside { 0.45 } else { 1.0 })
                    .key(format!("rolled-die-{at}-{index}")),
            );
        }
        tray = tray.child(
            col()
                .w_full()
                .gap(4.0)
                .child(shell::kicker(k, &who.join(" · ")))
                .child(plates)
                .child(shell::prose(k, &string(roll, "says"))),
        );
    }
    Some(tray)
}

fn with_picked(mut request: Value, picked: Value) -> Value {
    request["picked"] = picked;
    request
}

/// Take an action, or give an answer, as the player at this desk.
fn send_authored(s: &mut Studio, action: &str, target: Option<&str>) {
    send_request(s, authored_request(action, target));
}

fn send_request(s: &mut Studio, mut body: Value) {
    if s.desk_face == DeskFace::Player
        && !crate::table::busy()
        && desk_state(s).is_some_and(|state| {
            !truth(state, "turn_pending")
                && state.get("seated") != Some(&Value::Bool(false))
                && campaign_ending(state).is_none()
        })
    {
        s.status.clear();
        let action = body["action"].as_str().unwrap_or_default().to_owned();
        if let Some(picks) = s.drafts.remove(&crate::picking::draft_key(&action)) {
            // A control that wrote its own answer has read its draft already.
            if body["picked"].is_null() {
                body["picked"] = serde_json::from_str(&picks.text).unwrap_or_default();
            }
        }
        crate::drawing::clear(s, &action);
        // An answer in the player's own words goes with the press, once.
        if let Some(line) = s.drafts.remove(&format!("@authored-words:{action}")) {
            body["text"] = serde_json::json!(line.text.trim());
        }
        s.desk_act("/api/act", body);
    }
}

fn authored_button(
    k: &Kit,
    label: String,
    action: &str,
    target: Option<&str>,
    disabled: bool,
    preview: bool,
) -> El {
    let body = authored_request(action, target);
    authored_sender(k, label, action, target, body, disabled, preview)
}

/// A button that sends this request, with whatever the player picked or wrote since.
fn authored_sender(
    k: &Kit,
    label: String,
    action: &str,
    target: Option<&str>,
    body: Value,
    disabled: bool,
    preview: bool,
) -> El {
    let mut button = Button::new(label)
        .variant(ButtonVariant::Outline)
        .disabled(disabled);
    if !preview {
        button = button.on_press(move |s: &mut Studio| send_request(s, body.clone()));
    }
    button
        .build(k)
        .press_on_return()
        .key(format!("authored-send-{action}-{}", target.unwrap_or("")))
}

fn actions_block(s: &Studio, k: &Kit, state: &Value) -> Option<El> {
    if let Some(q) = state.get("quorum").filter(|value| value.is_object()) {
        return Some(quorum_actions(k, state, q));
    }
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    if string(&system, "family") == "fate" {
        return Some(fate_actions(k, &pc, false));
    }
    if let Some(suggestions) = family_suggestions(k, state, &pc, &system) {
        return Some(suggestions);
    }
    let percentile = string(&system, "sheet") == "percentile";
    let mut column = col().w_full().gap(8.0);
    let mut any = false;
    if state
        .get("scene")
        .and_then(|scene| scene.get("needs_glance"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        any = true;
        column = column.child(
            play_face(k, "Look around", "", Face::Ready)
                .on_press(|s: &mut Studio| s.desk_act("/api/glance", serde_json::json!({})))
                .key("desk-look"),
        );
    }
    match play_strip(&system) {
        PlayStrip::Pool => {
            any = true;
            let vision = pc
                .get("pool")
                .and_then(|pool| pool.get("Vision"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let look_label = label_of(&system, "look", "Look harder");
            let look = if vision < 1 {
                // The server still refuses; the face just stops offering it.
                play_face(k, &look_label, "Needs Vision 1", Face::Short)
                    .help("Needs a Vision die this round")
            } else {
                play_face(k, &look_label, "Vision 1", Face::Ready).on_press(|s: &mut Studio| {
                    s.desk_act("/api/look", serde_json::json!({}));
                })
            };
            column = column.child(look.key("desk-look-harder"));
            if state
                .get("scene")
                .and_then(|scene| scene.get("ask_wait"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                let insight = pc
                    .get("pool")
                    .and_then(|pool| pool.get("Insight"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                let wait_hint = if insight >= 1 {
                    "Insight 1"
                } else {
                    "Needs Insight 1"
                };
                column = column.child(
                    play_face(k, "Ask him to wait", wait_hint, Face::ready(insight >= 1))
                        .on_press(|s: &mut Studio| {
                            s.desk_act("/api/talk", serde_json::json!({ "topic": "wait" }));
                        })
                        .key("desk-ask-wait"),
                );
            }
            let insight = pc
                .get("pool")
                .and_then(|pool| pool.get("Insight"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if state
                .get("scene")
                .and_then(|scene| scene.get("study_mark"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                let study_hint = if vision < 1 {
                    "Needs Vision 1"
                } else {
                    "Vision 1"
                };
                column = column.child(
                    play_face(
                        k,
                        "Examine the barrel",
                        study_hint,
                        Face::ready(vision >= 1),
                    )
                    .on_press(|s: &mut Studio| {
                        s.desk_act("/api/study", serde_json::json!({ "feature": "barrel" }));
                    })
                    .key("desk-study-barrel"),
                );
            }
            if state
                .get("scene")
                .and_then(|scene| scene.get("recall_mark"))
                .and_then(Value::as_bool)
                == Some(true)
            {
                let recall_hint = if insight < 1 {
                    "Needs Insight 1"
                } else {
                    "Insight 1"
                };
                column = column.child(
                    play_face(
                        k,
                        "Remember the mark",
                        recall_hint,
                        Face::ready(insight >= 1),
                    )
                    .on_press(|s: &mut Studio| {
                        s.desk_act("/api/recall", serde_json::json!({ "feature": "barrel" }));
                    })
                    .key("desk-recall-barrel"),
                );
            }
            // Gated place opens (crate / barrel) — costs belong on the chip.
            // They stay off the strip until Look around has been taken.
            let openable: Vec<_> = if awaiting_glance(state) {
                Vec::new()
            } else {
                array(state, "places")
                    .into_iter()
                    .filter(|row| truth(row, "closer"))
                    .collect()
            };
            if !openable.is_empty() {
                column = column.child(action_list(
                    k,
                    "Look closer",
                    "places",
                    state,
                    "/api/examine",
                    "feature",
                    "examine",
                ));
            }
            column = column.child(pool_abilities(s, k, state, &pc, &system));
            let pool = pc.get("pool").unwrap_or(&Value::Null);
            let have = |name: &str| pool.get(name).and_then(Value::as_i64).unwrap_or(0) > 0;
            if truth(&system, "hands") && truth(&pc, "in_combat") {
                let (attribute, hint) = if have("Brawn") {
                    ("Brawn", "Brawn 1".to_string())
                } else if have("Finesse") {
                    ("Finesse", "Finesse 1".to_string())
                } else {
                    ("Brawn", "Needs Brawn 1".to_string())
                };
                for foe in array(state, "enemies") {
                    let id = string(&foe, "id");
                    if id.is_empty() {
                        continue;
                    }
                    let target = id.clone();
                    column = column.child(
                        play_face(
                            k,
                            &format!("Strike {}", string(&foe, "name")),
                            &hint,
                            Face::Ready,
                        )
                        .on_press(move |s: &mut Studio| {
                            s.desk_act(
                                "/api/strike",
                                serde_json::json!({ "target": target, "attribute": attribute }),
                            );
                        })
                        .key(format!("desk-strike-{id}")),
                    );
                    // A mark you have already made out is its own blow. The body
                    // chip stays; this one names the weak point so the strike aims it.
                    for mark in array(&foe, "weak_points") {
                        let mark_id = string(&mark, "id");
                        let mark_name = string(&mark, "name");
                        if mark_id.is_empty() || mark_name.is_empty() {
                            continue;
                        }
                        let aim = mark_id.clone();
                        column = column.child(
                            play_face(k, &format!("Strike {mark_name}"), &hint, Face::Ready)
                                .on_press(move |s: &mut Studio| {
                                    s.desk_act("/api/strike", serde_json::json!({ "target": aim, "attribute": attribute }));
                                })
                                .key(format!("desk-strike-{id}-{mark_id}")),
                        );
                    }
                }
            }
        }
        PlayStrip::Attributes => {
            let mut checks = Vec::new();
            for (name, value) in ember_abilities(&pc, &system).into_iter().take(12) {
                let label = format!("{name} {value}");
                let ability = name.clone();
                checks.push(
                    play_chip(k, &label, "d20", true)
                        .on_press(move |s: &mut Studio| {
                            s.desk_act(
                                "/api/act",
                                serde_json::json!({
                                    "type": "check",
                                    "ability": ability,
                                    "difficulty": "medium",
                                }),
                            );
                        })
                        .key(format!("check-{}", slug(&name))),
                );
            }
            column = column.child(chip_grid(checks, 3));
            any = true;
            let attack = ember_attack_label(&pc);
            let mut moves = Vec::new();
            if let Some(foe) = primary_enemy(state) {
                let target = string(&foe, "id");
                let key_id = target.clone();
                moves.push(
                    play_chip(k, &attack, "Attack roll", true)
                        .on_press(move |s: &mut Studio| {
                            s.desk_act(
                                "/api/act",
                                serde_json::json!({ "type": "attack", "target": target }),
                            );
                        })
                        .key(format!("attack-{key_id}")),
                );
            } else {
                moves.push(prompt_chip(k, &attack, "", "I attack …", "desk-attack"));
            }
            moves.push(prompt_chip(
                k,
                &label_of(&system, "look", "Look"),
                "",
                "I search the area.",
                "desk-search",
            ));
            column = column.child(chip_grid(moves, 2));
        }
        PlayStrip::Sheet => {
            let rows = sheet_checks(&pc, &system);
            let limit = if percentile { usize::MAX } else { 12 };
            let mut checks = Vec::new();
            let rows: Vec<_> = rows.into_iter().take(limit).collect();
            // A long sheet shows what this character is best at, and the rest on request.
            let total = rows.len();
            let sheet_of = string(&pc, "id") + "\u{1f}" + &string(&pc, "name");
            let fold = total > FOLD_OVER && !all_checks_open(&sheet_of);
            // The whole list is long, so it comes with a box that narrows it by name.
            let finding = total > FOLD_OVER && !fold;
            // Each sheet keeps its own search, as it keeps its own open list.
            let find_key = format!("{CHECKS_FIND}:{sheet_of}");
            let named = |name: &str, sought: &str| {
                sought.is_empty() || name.to_lowercase().contains(sought)
            };
            let sought = if finding {
                s.drafts
                    .get(find_key.as_str())
                    .map(|edit| edit.text.trim().to_lowercase())
                    .unwrap_or_default()
            } else {
                String::new()
            };
            let rows = if fold {
                best_checks(rows, FOLD_TO)
            } else {
                rows.into_iter()
                    .filter(|(name, _)| named(name, &sought))
                    .collect()
            };
            let no_find = rune::TextEdit::new("");
            // Luck and Sanity are in the list too, so the search finds them by name.
            let luck = pc.get("luck").filter(|value| !value.is_null());
            let luck_shown = percentile && luck.is_some() && named("Luck", &sought);
            let sanity_shown =
                percentile && (named("Face the unnatural", &sought) || named("Sanity", &sought));
            if finding {
                any = true;
                column = column.child(
                    TextInput::new(s.drafts.get(find_key.as_str()).unwrap_or(&no_find))
                        .label("Find a skill")
                        .placeholder("Find a skill…")
                        .width(None)
                        .on_edit(move |s: &mut Studio| s.draft_mut(&find_key))
                        .build(k)
                        .key("checks-find"),
                );
                if rows.is_empty() && !luck_shown && !sanity_shown {
                    column = column.child(
                        text(format!("No skill is named \u{201c}{sought}\u{201d}."))
                            .font(crate::parts::Type::Label.style(k))
                            .color(shell::muted())
                            .wrap()
                            .key("checks-none"),
                    );
                }
            }
            for (name, value) in rows {
                any = true;
                let hint = if value.is_empty() {
                    String::new()
                } else {
                    format!("{value}{}", if percentile { "%" } else { "" })
                };
                let ability = name.clone();
                checks.push(
                    play_chip(k, &name, &hint, true)
                        .on_press(move |s: &mut Studio| {
                            s.desk_act(
                                "/api/act",
                                serde_json::json!({
                                    "type": "check",
                                    "ability": ability,
                                    "difficulty": if percentile { "regular" } else { "medium" },
                                }),
                            );
                        })
                        .key(format!("check-{}", slug(&name))),
                );
            }
            if luck_shown {
                any = true;
                if let Some(luck) = luck {
                    checks.push(
                    play_chip(k, "Luck", &format!("{}%", value_text(luck)), true)
                        .on_press(|s: &mut Studio| s.desk_act("/api/act",
                            serde_json::json!({"type":"check","ability":"Luck","difficulty":"regular"})))
                        .key("brp-luck"),
                );
                }
            }
            if sanity_shown {
                any = true;
                checks.push(prompt_chip(
                    k,
                    "Face the unnatural",
                    "Sanity",
                    "I steady myself against the unnatural and take the Sanity cost if it comes.",
                    "brp-sanity",
                ));
            }
            column = column.child(chip_grid(checks, 2));
            if total > FOLD_OVER {
                let label = if fold {
                    format!("All {total} skills")
                } else {
                    "Fewer skills".to_string()
                };
                column = column.child(
                    crate::parts::button(
                        k,
                        crate::parts::Rank::Quiet,
                        &label,
                        "checks-more",
                        move |_: &mut Studio| toggle_all_checks(&sheet_of),
                    )
                    .w_full(),
                );
            }
        }
    }
    if play_strip(&system) == PlayStrip::Sheet {
        for foe in array(state, "enemies") {
            let id = string(&foe, "id");
            let name = string(&foe, "name");
            if id.is_empty() {
                continue;
            }
            any = true;
            let target = id.clone();
            column = column.child(
                play_face(k, &format!("Attack {name}"), "Attack roll", Face::Ready)
                    .on_press(move |s: &mut Studio| {
                        s.desk_act(
                            "/api/act",
                            serde_json::json!({ "type": "attack", "target": target }),
                        );
                    })
                    .key(format!("attack-{id}")),
            );
        }
    }
    if any { Some(column) } else { None }
}

fn family_suggestions(k: &Kit, state: &Value, pc: &Value, system: &Value) -> Option<El> {
    let family = string(system, "family");
    let mut rows: Vec<(String, String, String, bool)> = Vec::new();
    let mut push = |label: &str, phrase: &str, hint: &str, disabled| {
        rows.push((label.into(), phrase.into(), hint.into(), disabled));
    };
    match family.as_str() {
        "d20" | "fifth" | "osr" => {
            push("Attack", "Attack …", "", false);
            if family == "fifth" {
                push("Check", "Check …", "Ability or skill", false);
                push("Save", "Save …", "Saving throw", false);
                push(
                    "Perception",
                    "Make a Perception check …",
                    "Look / notice",
                    false,
                );
            } else if family == "osr" {
                for (label, phrase) in [
                    ("Search", "Search the room …"),
                    ("Listen", "Listen at the door …"),
                    ("Force door", "Force the door …"),
                ] {
                    push(label, phrase, "Dungeon chance", false);
                }
            }
            for (name, value) in pairs(pc.get("saves")).into_iter().take(6) {
                push(
                    &format!("Save · {name}"),
                    &format!("Save {name} …"),
                    &value,
                    false,
                );
            }
            let skills = if family == "osr" {
                pc.get("thief_skills")
                    .filter(|value| value.is_object())
                    .or_else(|| pc.get("skills"))
            } else {
                pc.get("skills")
            };
            for (name, value) in pairs(skills).into_iter().take(8) {
                let verb = if family == "osr" { "Use" } else { "Check" };
                push(&name, &format!("{verb} {name} …"), &value, false);
            }
        }
        "fourth" => {
            let empty = pc
                .get("surges")
                .and_then(Value::as_i64)
                .is_some_and(|count| count <= 0);
            push(
                "Spend healing surge",
                "Spend a healing surge to regain hit points.",
                if empty { "No surges left" } else { "" },
                empty,
            );
            let mut powers = array_strings(pc.get("powers"));
            if powers.is_empty() {
                powers = array_strings(pc.get("traits"));
            }
            if powers.is_empty() {
                push("Use encounter power …", "Use encounter power …", "", false);
            }
            for name in powers {
                push(
                    &format!("Use encounter power · {name}"),
                    &format!("Use encounter power {name}."),
                    "",
                    false,
                );
            }
        }
        "fitd" => {
            for (name, value) in pairs(pc.get("actions")) {
                push(&name, &format!("I {name} to …"), &value, false);
            }
            push("Resist", "I resist with …", "", false);
            push("Push", "I push myself to …", "", false);
        }
        "gumshoe" => {
            for (name, value) in pairs(pc.get("investigative").or_else(|| pc.get("skills"))) {
                let empty = value.parse::<i32>().unwrap_or(0) <= 0;
                push(
                    &format!("Spend · {name}"),
                    &format!("Spend 1 {name} to …"),
                    if empty { "No points left" } else { &value },
                    empty,
                );
            }
            for (name, value) in pairs(pc.get("general").or_else(|| pc.get("pools"))) {
                push(
                    &format!("Test · {name}"),
                    &format!("Test {name} difficulty …"),
                    &value,
                    false,
                );
            }
        }
        "ore" => {
            push("Declare set", "I declare a set: …", "Width × height", false);
            push(
                "Strike",
                "I Strike with …",
                "Width damage · height location",
                false,
            );
            for (name, value) in pairs(pc.get("skills").or_else(|| pc.get("abilities"))) {
                push(
                    &format!("Declare · {name}"),
                    &format!("I declare {name} ({value}d) to …"),
                    "Pool",
                    false,
                );
            }
        }
        "tiny" => {
            for (name, phrase, hint) in [
                ("Test", "I make a test", "2d6 — any 5–6 succeeds"),
                ("Attack", "I attack", "Strike with my weapon group"),
                ("Test + Advantage", "I make a test with advantage", "3d6"),
                ("Attack + Advantage", "I attack with advantage", "3d6"),
                ("Focus", "I focus", "Next test succeeds on 4+"),
                ("Evade", "I evade", "Test to avoid each hit"),
            ] {
                push(name, phrase, hint, false);
            }
        }
        "icrpg" => {
            let target = state
                .get("location")
                .map(|place| number(place, "target"))
                .unwrap_or_default();
            let stats = pairs(pc.get("stats").or_else(|| pc.get("modifiers")));
            if stats.is_empty() {
                push("Attempt", "I attempt", "d20 + stat vs room target", false);
            }
            for (name, value) in stats {
                push(
                    &format!("Attempt {name}"),
                    &format!("I attempt with {name}"),
                    &format!("{value} · Target {target}"),
                    false,
                );
            }
            push("Easy attempt", "I attempt easy", "Target − 3", false);
            push("Hard attempt", "I attempt hard", "Target + 3", false);
            push(
                "Roll effort",
                "I roll effort",
                "Effort die vs hearts",
                false,
            );
        }
        "gurps" => {
            for (name, value) in pairs(pc.get("skills")) {
                push(
                    &name,
                    &format!("I use {name}"),
                    &format!("3d6 ≤ {value}"),
                    false,
                );
            }
            for (label, phrase, hint) in [
                ("Attack", "I attack", "One strike"),
                ("All-Out Attack", "I all-out attack", "No active defense"),
                ("All-Out Defense", "I all-out defend", "Better defenses"),
                ("Move", "I move", "Change position"),
                ("Aim", "I aim", "Prepare a shot"),
                ("Ready", "I ready", "Draw or prepare"),
            ] {
                push(label, phrase, hint, false);
            }
            for (label, phrase) in [
                ("Dodge", "I dodge"),
                ("Parry", "I parry"),
                ("Block", "I block"),
            ] {
                if let Some(score) = pc.get("stats").and_then(|stats| stats.get(label)) {
                    push(label, phrase, &value_text(score), false);
                }
            }
        }
        "storyteller" => {
            let attributes = pairs(pc.get("attributes").or_else(|| pc.get("stats")));
            let mut skills = pairs(pc.get("skills").or_else(|| pc.get("abilities")));
            skills.sort_by_key(|(_, value)| std::cmp::Reverse(value.parse::<i32>().unwrap_or(0)));
            let best = skills.first();
            for (attr, dots) in attributes {
                if let Some((skill, rating)) = best {
                    let pool =
                        dots.parse::<i32>().unwrap_or(0) + rating.parse::<i32>().unwrap_or(0);
                    push(
                        &format!("{attr}+{skill}"),
                        &format!("I roll {attr}+{skill} to …"),
                        &format!("{pool} dice"),
                        false,
                    );
                } else {
                    push(&attr, &format!("I roll {attr}+Ability to …"), &dots, false);
                }
            }
            if pc
                .get("fp")
                .and_then(Value::as_i64)
                .or_else(|| {
                    pc.get("pools")
                        .and_then(|pools| pools.get("willpower"))
                        .and_then(Value::as_i64)
                })
                .is_some_and(|points| points > 0)
            {
                push("Spend Willpower", "I spend Willpower to …", "", false);
            }
        }
        "amber" => {
            let attrs = array_strings(system.get("attributes"));
            let attrs = if attrs.is_empty() {
                ["Psyche", "Strength", "Endurance", "Warfare"]
                    .map(str::to_string)
                    .to_vec()
            } else {
                attrs
            };
            for attr in attrs {
                push(
                    &format!("Contest · {attr}"),
                    &format!("I contest {attr} …"),
                    "Rank compare",
                    false,
                );
            }
            for (label, phrase) in [
                (
                    "attribute",
                    "I change the footing — test a different attribute …",
                ),
                ("help", "I change the footing by getting help …"),
                ("cheat", "I change the footing by cheating …"),
                ("leave", "I leave the contest …"),
            ] {
                push(
                    &format!("Footing · {label}"),
                    phrase,
                    "Change the footing",
                    false,
                );
            }
        }
        _ => return None,
    }
    let mut column = col().w_full().gap(6.0).key(format!("moves-{family}"));
    for (index, (label, phrase, hint, disabled)) in rows.into_iter().enumerate() {
        column = column.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(disabled)
                .on_press(move |s: &mut Studio| s.desk_prompt(&phrase))
                .build(k)
                .help(hint)
                .key(format!("move-{family}-{index}")),
        );
    }
    Some(column)
}

fn pool_abilities(s: &Studio, k: &Kit, state: &Value, pc: &Value, system: &Value) -> El {
    let active = array(pc, "hands");
    let enemies = array(state, "enemies");
    let mut list = col().w_full().gap(6.0);
    for card in array(state, "hand") {
        let item = string(&card, "id");
        if item.is_empty()
            || (truth(system, "hands")
                && truth(pc, "in_combat")
                && !active
                    .iter()
                    .any(|hand| string(hand, "id") == item && truth(hand, "ready")))
        {
            continue;
        }
        for ability in array(&card, "abilities") {
            let name = string(&ability, "name");
            let needs_target = truth(&ability, "needs_target");
            if name.is_empty()
                || !truth(&ability, "affordable")
                || (needs_target && enemies.is_empty())
            {
                continue;
            }
            let key = format!("ability-{item}-{}", slug(&name));
            let pick_item = item.clone();
            let pick_name = name.clone();
            let default = (needs_target && enemies.len() == 1)
                .then(|| string(&enemies[0], "id"))
                .filter(|id| !id.is_empty());
            list = list.child(
                play_face(k, &name, &string(&card, "name"), Face::Ready)
                    .on_press(move |s: &mut Studio| {
                        s.desk_ability = Some(crate::model::AbilityDraft {
                            item: pick_item.clone(),
                            ability: pick_name.clone(),
                            target: default.clone(),
                            extra: 0,
                        });
                    })
                    .key(key),
            );
            let Some(draft) = s
                .desk_ability
                .as_ref()
                .filter(|d| d.item == item && d.ability == name)
            else {
                continue;
            };
            let cost = ability
                .get("cost")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let attr = ability
                .pointer("/check/ability")
                .and_then(Value::as_str)
                .unwrap_or("");
            let need = cost.get(attr).and_then(Value::as_i64).unwrap_or(0);
            let have = pc
                .get("pool")
                .and_then(|pool| pool.get(attr))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let max = if attr.is_empty() {
                0
            } else {
                (have - need).clamp(0, 3)
            };
            let extra = draft.extra.clamp(0, max);
            let cost_line = cost
                .iter()
                .map(|(attr, n)| format!("{attr} {n}"))
                .collect::<Vec<_>>()
                .join(" · ");
            let mut confirm = col()
                .w_full()
                .gap(6.0)
                .padding(8.0)
                .child(shell::kicker(k, "Confirm ability"))
                .child(shell::prose(k, &format!("Spends · {cost_line}")));
            if needs_target {
                for enemy in &enemies {
                    let id = string(enemy, "id");
                    if id.is_empty() {
                        continue;
                    }
                    let selected = draft.target.as_deref() == Some(id.as_str());
                    let key = format!("ability-target-{id}");
                    confirm = confirm.child(
                        play_face(
                            k,
                            &string(enemy, "name"),
                            "Target",
                            if selected { Face::Picked } else { Face::Ready },
                        )
                        .on_press(move |s: &mut Studio| {
                            if let Some(d) = s.desk_ability.as_mut() {
                                d.target = Some(id.clone());
                            }
                        })
                        .key(key),
                    );
                }
            }
            if max > 0 {
                let mut options = row().gap(4.0);
                for amount in 0..=max {
                    options = options.child(
                        Button::new(format!("+{amount}"))
                            .variant(if amount == extra {
                                ButtonVariant::Submit
                            } else {
                                ButtonVariant::Outline
                            })
                            .on_press(move |s: &mut Studio| {
                                if let Some(d) = s.desk_ability.as_mut() {
                                    d.extra = amount;
                                }
                            })
                            .build(k)
                            .key(format!("ability-pour-{amount}")),
                    );
                }
                confirm = confirm
                    .child(shell::prose(k, &format!("Pour · {attr}")))
                    .child(options);
            }
            let target = draft
                .target
                .clone()
                .filter(|id| enemies.iter().any(|e| string(e, "id") == *id));
            let mut spend = Value::Null;
            if extra > 0 {
                let mut cost = cost;
                cost.insert(attr.to_string(), (need + extra).into());
                spend = Value::Object(cost);
            }
            let body = serde_json::json!({"item": item, "ability": name, "target": target, "spend": spend});
            list = list.child(
                confirm.child(
                    row()
                        .gap(6.0)
                        .child(
                            Button::new("Cancel")
                                .variant(ButtonVariant::Outline)
                                .on_press(|s: &mut Studio| s.desk_ability = None)
                                .build(k)
                                .key("ability-cancel"),
                        )
                        .child(
                            Button::new(if attr.is_empty() { "Play" } else { "Roll" })
                                .variant(ButtonVariant::Submit)
                                .disabled(needs_target && target.is_none())
                                .on_press(move |s: &mut Studio| {
                                    s.desk_ability = None;
                                    s.desk_act("/api/use", body.clone());
                                })
                                .build(k)
                                .key("ability-commit"),
                        ),
                ),
            );
        }
    }
    list
}

/// Which shared play strip this ruleset mounts. Resolved the same way as the
/// original panels: ruleset id, then family, then sheet. The Screens page
/// decides where the strip sits; this only fills it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlayStrip {
    Pool,
    Attributes,
    Sheet,
}

fn play_strip(system: &Value) -> PlayStrip {
    let id = string(system, "id");
    let family = string(system, "family");
    let sheet = string(system, "sheet");
    for key in [id.as_str(), family.as_str(), sheet.as_str()] {
        match key {
            "dicebound" => return PlayStrip::Pool,
            "dice" => {
                return if truth(system, "pool") {
                    PlayStrip::Pool
                } else {
                    PlayStrip::Sheet
                };
            }
            "ember" | "ember-lite" | "d20" | "fifth" | "fourth" | "osr" => {
                return PlayStrip::Attributes;
            }
            "percentile" | "brp" | "coc7" | "highest" | "spend" | "gumshoe" => {
                return PlayStrip::Sheet;
            }
            _ => {}
        }
    }
    if truth(system, "pool") {
        PlayStrip::Pool
    } else {
        PlayStrip::Sheet
    }
}

fn signed_num(n: i64) -> String {
    if n >= 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

fn ability_score(pc: &Value, name: &str) -> i64 {
    for key in ["abilities", "modifiers", "attributes", "stats"] {
        if let Some(score) = pc
            .get(key)
            .and_then(|map| map.get(name))
            .and_then(Value::as_i64)
        {
            return score;
        }
    }
    0
}

fn ember_abilities(pc: &Value, system: &Value) -> Vec<(String, String)> {
    let named = array_strings(system.get("attributes"));
    let names = if named.is_empty() {
        ["abilities", "modifiers", "attributes", "stats"]
            .iter()
            .find_map(|key| {
                pc.get(*key)
                    .and_then(Value::as_object)
                    .map(|map| map.keys().cloned().collect::<Vec<_>>())
            })
            .unwrap_or_default()
    } else {
        named
    };
    names
        .into_iter()
        .map(|name| {
            let score = signed_num(ability_score(pc, &name));
            (name, score)
        })
        .collect()
}

fn ember_attack_label(pc: &Value) -> String {
    let hit = pc.get("to_hit").and_then(Value::as_i64);
    let damage = match pc.get("damage") {
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    match (hit, damage) {
        (Some(hit), Some(damage)) => format!("Attack ({} / {damage})", signed_num(hit)),
        (Some(hit), None) => format!("Attack ({})", signed_num(hit)),
        (None, Some(damage)) => format!("Attack ({damage})"),
        _ => "Attack".into(),
    }
}

fn primary_enemy(state: &Value) -> Option<Value> {
    let foes = array(state, "enemies");
    foes.iter()
        .find(|foe| {
            if string(foe, "id").is_empty() {
                return false;
            }
            match foe.get("hp").and_then(Value::as_i64) {
                Some(hp) => hp > 0,
                None => true,
            }
        })
        .cloned()
        .or_else(|| foes.into_iter().find(|foe| !string(foe, "id").is_empty()))
}

/// Checks the sheet actually carries. Attribute lists stay on the You page
/// unless this ruleset's play strip is the attribute component.
/// A sheet with more checks than this is folded to its best few.
/// The draft that holds what is typed into the skill list's find box.
const CHECKS_FIND: &str = "desk-checks-find";
const FOLD_OVER: usize = 8;
const FOLD_TO: usize = 6;
/// The character whose whole list the player has opened. It is a view choice, not table
/// state, and it belongs to that one sheet: another character starts folded.
static ALL_CHECKS: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn all_checks_open(sheet: &str) -> bool {
    ALL_CHECKS
        .lock()
        .is_ok_and(|open| !open.is_empty() && *open == sheet)
}

fn toggle_all_checks(sheet: &str) {
    if let Ok(mut open) = ALL_CHECKS.lock() {
        if *open == sheet {
            open.clear();
        } else {
            *open = sheet.to_string();
        }
    }
}

/// The checks with the highest values, in the sheet's own order.
fn best_checks(rows: Vec<(String, String)>, keep: usize) -> Vec<(String, String)> {
    let score = |value: &str| value.trim().parse::<i64>().unwrap_or(0);
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by_key(|&at| std::cmp::Reverse(score(&rows[at].1)));
    order.truncate(keep);
    rows.into_iter()
        .enumerate()
        .filter(|(at, _)| order.contains(at))
        .map(|(_, row)| row)
        .collect()
}

#[test]
fn a_long_sheet_folds_to_its_best_checks_in_sheet_order() {
    let rows: Vec<(String, String)> = [("A", "10"), ("B", "60"), ("C", "5"), ("D", "45")]
        .iter()
        .map(|(name, value)| (name.to_string(), value.to_string()))
        .collect();
    let best: Vec<String> = best_checks(rows, 2).into_iter().map(|row| row.0).collect();
    assert_eq!(best, ["B", "D"]);
}

fn sheet_checks(pc: &Value, system: &Value) -> Vec<(String, String)> {
    let sheet = string(system, "sheet");
    match sheet.as_str() {
        "percentile" | "brp" | "coc7" => {
            let skills = pairs(pc.get("skills"));
            let mut rows = Vec::new();
            for name in [
                "Spot Hidden",
                "Listen",
                "Library Use",
                "Psychology",
                "Persuade",
                "Charm",
                "Intimidate",
                "Fast Talk",
                "Stealth",
                "Fighting",
                "Fighting (Brawl)",
                "Firearms (Handgun)",
                "Firearms (Rifle/Shotgun)",
                "Dodge",
                "First Aid",
                "Medicine",
                "Occult",
                "History",
                "Navigate",
                "Track",
            ] {
                if let Some(skill) = skills
                    .iter()
                    .find(|(skill, _)| skill.eq_ignore_ascii_case(name))
                {
                    if !rows.contains(skill) {
                        rows.push(skill.clone());
                    }
                }
            }
            if rows.len() < 4 {
                let mut other = skills;
                other
                    .sort_by_key(|(_, value)| std::cmp::Reverse(value.parse::<i32>().unwrap_or(0)));
                for skill in other {
                    if rows.len() >= 8 {
                        break;
                    }
                    if !skill.0.eq_ignore_ascii_case("Luck")
                        && skill.1.parse::<i32>().unwrap_or(0) > 0
                        && !rows.contains(&skill)
                    {
                        rows.push(skill);
                    }
                }
            }
            rows
        }
        "highest" => pairs(pc.get("actions")),
        "spend" => pairs(pc.get("general")),
        "d20" | "fifth" | "osr" | "fourth" => {
            let mut rows = pairs(pc.get("saves"));
            rows.extend(pairs(pc.get("skills")));
            rows
        }
        _ => {
            if pc.get("skills").is_some() {
                pairs(pc.get("skills"))
            } else if pc.get("saves").is_some() {
                pairs(pc.get("saves"))
            } else {
                Vec::new()
            }
        }
    }
}

fn prompt_chip(k: &Kit, label: &str, hint: &str, line: &str, key: &str) -> El {
    let line = line.to_string();
    play_chip(k, label, hint, true)
        .on_press(move |s: &mut Studio| s.desk_prompt(&line))
        .key(key)
}

fn prompt_button(k: &Kit, label: &str, line: &str, key: &str) -> El {
    let line = line.to_string();
    play_face(k, label, "", Face::Ready)
        .on_press(move |s: &mut Studio| s.desk_prompt(&line))
        .key(key)
}

/// Full-width play control. Orange is the one primary act; cream is a chip.
/// How a play button stands: the one thing to do next, something you can do, something
/// you can't yet, or the choice already made in a picker.
#[derive(Clone, Copy, PartialEq)]
enum Face {
    Next,
    Ready,
    Short,
    Picked,
}

impl Face {
    fn ready(can: bool) -> Self {
        if can { Face::Ready } else { Face::Short }
    }
}

fn play_face(k: &Kit, title: &str, hint: &str, face: Face) -> El {
    // A hint that begins "Needs" says what is missing, so the button stands back.
    let face = if face == Face::Ready && hint.starts_with("Needs ") {
        Face::Short
    } else {
        face
    };
    let next = face == Face::Next;
    // An action that can't be taken is an outline on the table, with what it needs in
    // the table's own second colour: dimming a cream button left that line unreadable.
    let short = face == Face::Short;
    let (ink, soft) = if next {
        (shell::bone(), shell::bone().alpha(0.86))
    } else if short {
        (shell::muted(), shell::muted())
    } else {
        (crate::paper::ink(), crate::paper::soft())
    };
    let mut el = col()
        .w_full()
        .min_h(if hint.is_empty() { 44.0 } else { 52.0 })
        .radius(8.0)
        .fill(match face {
            Face::Next => shell::brass(),
            Face::Short => shell::bone().alpha(0.0),
            _ => shell::bone(),
        })
        .center()
        .px(12.0)
        .py(6.0)
        .gap(2.0)
        .child(
            text(title.to_owned())
                .font(TextStyle {
                    weight: 700.0,
                    size: if next { 16.0 } else { 15.0 },
                    ..k.ty.body
                })
                .color(ink),
        );
    if face == Face::Picked {
        el = el.border(2.0, shell::brass());
    }
    if short {
        el = el.border(1.0, shell::bone().alpha(0.28));
    }
    if !hint.is_empty() {
        el = el.child(
            text(hint.to_owned())
                .font(TextStyle {
                    weight: 550.0,
                    size: 13.0,
                    ..k.ty.small
                })
                .color(soft),
        );
    }
    el
}

/// Grid play control: a short title and a hint. Cream like `play_face`, sized to sit three across.
fn play_chip(k: &Kit, title: &str, hint: &str, enabled: bool) -> El {
    let ink = shell::color("#1a1206");
    let mut chip = col()
        .w_full()
        .min_w(0.0)
        .min_h(if hint.is_empty() { 38.0 } else { 46.0 })
        .radius(8.0)
        .fill(shell::color("#E8DCC8").alpha(if enabled { 1.0 } else { 0.32 }))
        .items_center()
        .center_y()
        .px(8.0)
        .py(5.0)
        .gap(1.0)
        .child(
            text(title.to_owned())
                .font(TextStyle {
                    weight: 700.0,
                    size: 14.0,
                    ..k.ty.body
                })
                .color(ink)
                .wrap()
                .align(Align::Center)
                .w_full()
                .min_w(0.0),
        );
    if !hint.is_empty() {
        chip = chip.child(
            text(hint.to_owned())
                .font(TextStyle {
                    weight: 550.0,
                    size: 11.0,
                    ..k.ty.small
                })
                .color(shell::color("#5c5146"))
                .wrap()
                .align(Align::Center)
                .w_full()
                .min_w(0.0),
        );
    }
    chip
}

/// Equal-width rows of `cols`; a short last row keeps the same column widths.
fn chip_grid(chips: Vec<El>, cols: usize) -> El {
    let cols = cols.max(1);
    let mut grid = col().w_full().gap(6.0);
    let mut chips = chips.into_iter().peekable();
    while chips.peek().is_some() {
        let mut line = row().w_full().gap(6.0);
        for _ in 0..cols {
            line = match chips.next() {
                Some(chip) => line.child(chip.grow(1.0).min_w(0.0)),
                None => line.child(el().grow(1.0).min_w(0.0).a11y_hidden()),
            };
        }
        grid = grid.child(line);
    }
    grid
}

fn reactions_block(s: &Studio, k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let pending = pc.get("pending_attack").cloned().unwrap_or(Value::Null);
    let mut column = col().w_full().gap(6.0);
    let hit = truth(&pending, "would_hit");
    let defence = int_of(&pending, "defence");
    let face = int_of(&pending, "d20");
    let to_hit = int_of(&pending, "to_hit");
    let ac = int_of(&pending, "effective_ac");
    // D-038: the engine says whether a counter may still be tried this round. A spent
    // round, or a failed counter (the hit lands), offers no reaction buttons at all.
    let counter = pc
        .pointer("/phase/reaction")
        .cloned()
        .unwrap_or(Value::Null);
    let counter_open = counter
        .get("allowed")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let counter_reason = string(&counter, "reason");
    let lands = truth(&pending, "hit_lands");
    if pending.is_object() {
        let who = string(&pending, "attacker_name");
        column = column.child(
            col()
                .w_full()
                .items_center()
                .gap(6.0)
                .child(shell::kicker(
                    k,
                    &if who.is_empty() {
                        "Something strikes".into()
                    } else {
                        format!("{who} strikes")
                    },
                ))
                .child({
                    let chrome = die_chrome_of(&pending);
                    let faces = theater_d20_faces(&pending, face);
                    d20_plates(k, &faces, chrome, &die_kinds_wire(Some(state)), None)
                })
                .child(shell::prose(
                    k,
                    &if lands {
                        // The engine's own line: "You failed to dodge — the blow lands."
                        let told = string(&pending, "hit_text");
                        if told.is_empty() {
                            counter_reason.clone()
                        } else {
                            told
                        }
                    } else if hit {
                        match (defence > 0, counter_open) {
                            (true, true) => "Still hits — spend more or take it".to_string(),
                            (true, false) => "Still hits — take the blow".to_string(),
                            (false, _) => "Would hit".to_string(),
                        }
                    } else if defence > 0 {
                        "You slip it".to_string()
                    } else {
                        "Would miss".to_string()
                    },
                ))
                .child(shell::prose(
                    k,
                    &format!("d20 {face} {} vs AC {ac}", signed_num(to_hit)),
                )),
        );
        if !counter_open && !lands && !counter_reason.is_empty() {
            column = column.child(shell::prose(k, &counter_reason).key("reaction-spent"));
        }
        column = column.child(
            Button::new(if hit { "Take the blow" } else { "Let it miss" })
                .variant(ButtonVariant::Outline)
                .disabled(crate::table::busy())
                .on_press(|s: &mut Studio| {
                    s.desk_reaction = None;
                    s.desk_act("/api/resolve", serde_json::json!({}));
                })
                .build(k)
                .key("resolve-blow"),
        );
    }
    let reactions = if !counter_open {
        Vec::new()
    } else if pending.get("reactions").is_some_and(Value::is_array) {
        array(&pending, "reactions")
    } else {
        array(&pc, "reactions")
    };
    if pending.is_null() {
        return shell::prose(k, "No reaction is waiting.");
    }
    for reaction in reactions {
        let id = string(&reaction, "id");
        let name = {
            let named = string(&reaction, "name");
            if named.is_empty() { id.clone() } else { named }
        };
        if id.is_empty() {
            continue;
        }
        let used = array_strings(pending.get("used")).contains(&id);
        let pool = pc.get("pool").unwrap_or(&Value::Null);
        let costs = reaction.get("cost").and_then(Value::as_object);
        let shortages = costs
            .into_iter()
            .flatten()
            .filter_map(|(name, cost)| {
                let missing = cost.as_i64().unwrap_or(0) - int_of(pool, name);
                (missing > 0).then(|| format!("{name} {missing}"))
            })
            .collect::<Vec<_>>();
        let spend = pairs(reaction.get("cost"))
            .into_iter()
            .map(|(attr, cost)| format!("{attr} {cost}"))
            .collect::<Vec<_>>()
            .join(", ");
        let added = int_of(&reaction, "defence");
        let raised_ac = ac + added;
        let preview = "you roll to hold";
        let affordable = shortages.is_empty() && !used;
        // A reaction the dice cannot pay is not offered. Take the blow stays.
        if !affordable {
            continue;
        }
        let cost = if spend.is_empty() { "Free" } else { &spend };
        let label = format!("{name} · {cost}");
        let sent = id.clone();
        column = column.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(crate::table::busy())
                .on_press(move |s: &mut Studio| {
                    s.desk_reaction = Some(sent.clone());
                })
                .build(k)
                .help(format!("{cost} · {preview}"))
                .key(format!("react-{id}")),
        );
        if s.desk_reaction.as_deref() == Some(id.as_str()) {
            let detail = string(&reaction, "text");
            column = column.child(
                col()
                    .w_full()
                    .gap(6.0)
                    .padding(8.0)
                    .child(shell::kicker(k, &name))
                    .child(shell::prose(k, &detail))
                    .child(shell::prose(
                        k,
                        &format!(
                            "{} · you roll against the blow · AC {ac} → {raised_ac} if it holds",
                            if spend.is_empty() { "Free" } else { &spend }
                        ),
                    ))
                    .child(
                        row()
                            .gap(6.0)
                            .child(
                                Button::new("Cancel")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(|s: &mut Studio| s.desk_reaction = None)
                                    .build(k)
                                    .key("react-cancel"),
                            )
                            .child(
                                Button::new("React")
                                    .variant(ButtonVariant::Submit)
                                    .disabled(crate::table::busy())
                                    .on_press(move |s: &mut Studio| {
                                        s.desk_reaction = None;
                                        s.desk_act(
                                            "/api/react",
                                            serde_json::json!({ "reaction": id }),
                                        );
                                    })
                                    .build(k)
                                    .key("react-confirm"),
                            ),
                    ),
            );
        }
    }
    column
}

fn character_name(pc: &Value) -> String {
    let name = string(pc, "name");
    if name.is_empty() { "You".into() } else { name }
}

const PORTRAIT_W: f32 = 72.0;
const PORTRAIT_H: f32 = 108.0;

fn portrait_plate() -> El {
    el().size(PORTRAIT_W, PORTRAIT_H).radius(4.0).clip_soft(0.0)
}

fn portrait_tile(s: &Studio, k: &Kit, url: &str, name: &str, live: bool) -> El {
    let tile = portrait_plate();
    if let Some(pixels) = live.then(|| portrait_art(s, url)).flatten() {
        return tile.pixels_fit(&pixels, SurfaceFit::Fill);
    }
    col()
        .size(PORTRAIT_W, PORTRAIT_H)
        .radius(4.0)
        .center()
        .fill(shell::color("#1f1c19"))
        .child(display(k, &initials(name), 22.0).color(shell::color("#C6A15A")))
}

fn sheet_block(s: &Studio, k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let kind = string(&system, "sheet");
    let separate_portrait =
        s.desk_face == DeskFace::Player && placed_on_player_rail(s, state, "portrait");
    let separate_name =
        s.desk_face == DeskFace::Player && placed_on_player_rail(s, state, "character_name");
    let mut column = col().w_full().min_w(0.0).gap(10.0);
    let authored = authored_panel(state).is_some();
    let show_body = !authored && !matches!(kind.as_str(), "highest" | "fudge" | "rank" | "quorum");
    let show_sanity = !authored
        && !matches!(kind.as_str(), "highest" | "fudge" | "quorum")
        && !truth_false(&system, "sanity");
    let mut heading = row().w_full().gap(12.0).items_start();
    let pixels = (!separate_portrait)
        .then(|| portrait_art(s, &string(&pc, "portrait")))
        .flatten();
    let has_portrait = pixels.is_some();
    if let Some(pixels) = pixels {
        heading = heading.child(portrait_plate().pixels_fit(&pixels, SurfaceFit::Fill));
    }
    let mut aside = col().grow(1.0).min_w(0.0).gap(6.0);
    let mut aside_used = false;
    if !separate_name {
        aside = aside.child(shell::stack_title(k, &character_name(&pc)));
        aside_used = true;
    }
    if show_body {
        aside = aside.child(meter(
            k,
            "Body",
            int_of(&pc, "hp"),
            int_of(&pc, "max_hp"),
            "#c44a3a",
        ));
        aside_used = true;
    }
    if show_sanity {
        aside = aside.child(meter(
            k,
            &label_of(&system, "sanity", "Sanity"),
            int_of(&pc, "sanity"),
            int_of(&pc, "max_sanity"),
            "#3d7ec9",
        ));
        aside_used = true;
    }
    if aside_used {
        heading = heading.child(aside);
    }
    if has_portrait || aside_used {
        column = column.child(heading);
    }
    if authored {
        // The declarative resources have their own placement, including when
        // shelved. Do not mount them a second time via the legacy sheet.
        return column;
    }
    column = column.child(match kind.as_str() {
        "percentile" => percentile_sheet(k, &pc),
        "dice" => dice_sheet(k, &pc),
        "highest" => highest_sheet(k, &pc),
        "spend" => spend_sheet(k, &pc),
        "fudge" => fudge_sheet(k, &pc),
        "rank" => rank_sheet(k, &pc, &system),
        "hits" => hits_sheet(k, &pc),
        "storyteller" => storyteller_sheet(k, &pc, &system),
        "set" => ore_sheet(k, &pc),
        "icrpg" => icrpg_sheet(k, &pc),
        "under3d6" => under_sheet(k, &pc),
        "quorum" => quorum_sheet(k, &pc),
        _ => d20_sheet(k, &pc, &system),
    });
    if let Some(details) = state
        .get("sheet_schema")
        .and_then(|schema| crate::chargen::details_view(k, schema, &pc))
    {
        column = column.child(details.key("sheet-details"));
    }
    column
}

fn percentile_sheet(k: &Kit, pc: &Value) -> El {
    let mut column = stat_rows(k, pairs(pc.get("characteristics")));
    let mut facts = Vec::new();
    for (label, key) in [
        ("MOV", "mov"),
        ("Build", "build"),
        ("DB", "damage_bonus"),
        ("Luck", "luck"),
    ] {
        let value = number(pc, key);
        if !value.is_empty() {
            facts.push((label.to_string(), value));
        }
    }
    if !facts.is_empty() {
        column = column.child(stat_rows(k, facts));
    }
    if let Some(current) = pc.get("magic_points").and_then(Value::as_i64) {
        let max = pc
            .get("max_magic_points")
            .and_then(Value::as_i64)
            .unwrap_or(current);
        column = column.child(meter(k, "Magic", current, max, "#7a6bb5"));
    }
    let job = string(pc, "occupation");
    if !job.is_empty() {
        column = column.child(shell::kicker(k, &job));
    }
    let occupation = array_strings(pc.get("occupation_skills"));
    if !occupation.is_empty() {
        column = column
            .child(shell::kicker(k, "Occupation skills"))
            .child(stat_rows(
                k,
                occupation
                    .into_iter()
                    .map(|name| {
                        let score = pc
                            .get("skills")
                            .map(|skills| number(skills, &name))
                            .unwrap_or_default();
                        (
                            name,
                            if score.is_empty() {
                                "—".into()
                            } else {
                                score
                            },
                        )
                    })
                    .collect(),
            ));
    }
    let weapons = array(pc, "weapons");
    if !weapons.is_empty() {
        let notes: Vec<String> = weapons
            .iter()
            .filter_map(|weapon| {
                let line = if let Some(text) = weapon.as_str() {
                    text.to_string()
                } else {
                    ["name", "skill", "damage", "range", "ammo"]
                        .into_iter()
                        .map(|field| {
                            weapon
                                .get(field)
                                .filter(|v| !v.is_null())
                                .map(value_text)
                                .unwrap_or_default()
                        })
                        .filter(|text| !text.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                };
                (!line.is_empty()).then_some(line)
            })
            .collect();
        if !notes.is_empty() {
            column = column
                .child(shell::kicker(k, "Weapons"))
                .child(sheet_notes(k, &notes));
        }
    }
    let backstory = pairs(pc.get("backstory"));
    if !backstory.is_empty() {
        column = column
            .child(shell::kicker(k, "Background"))
            .child(stat_rows(k, backstory));
    }
    column.child(stat_rows(k, pairs(pc.get("skills"))))
}

const DICE_FACE_ATTRS: &[&str] = &["Brawn", "Finesse", "Vision", "Insight"];
const DICE_FACE_CAP: i64 = 3;

fn dice_sheet(k: &Kit, pc: &Value) -> El {
    let tiles = pairs(pc.get("stats"));
    let mut column = stat_grid(k, tiles);
    let points = pc.get("face_points").and_then(Value::as_i64).unwrap_or(0);
    let unlocked = pc.get("dice_unlocked").and_then(Value::as_u64).unwrap_or(2);
    let dice = array(pc, "dice");
    if points > 0 {
        column = column.child(face_spend_panel(k, &dice, points, unlocked));
    } else if !dice.is_empty() {
        column = column.child(die_map_panel(k, &dice, unlocked));
    }
    column
}

fn face_used(face: &Value) -> i64 {
    DICE_FACE_ATTRS
        .iter()
        .chain(std::iter::once(&"Resolve"))
        .map(|attribute| {
            face.get(*attribute)
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0)
        })
        .sum::<i64>()
        .min(DICE_FACE_CAP)
}

/// Dice are told apart by position — "Die 1", "Die 2" — not by their stored id.
/// The ids (iron, glass, …) are only keys the engine matches rolls and omens against.
fn die_label(index: usize) -> String {
    format!("Die {}", index + 1)
}

fn face_marks(face: &Value) -> Vec<(&'static str, i64)> {
    let mut marks = Vec::new();
    for attribute in DICE_FACE_ATTRS {
        let mut n = face
            .get(*attribute)
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0);
        if *attribute == "Insight" {
            n += face
                .get("Resolve")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                .max(0);
        }
        if n > 0 {
            marks.push((*attribute, n));
        }
    }
    marks
}

fn face_summary(face: &Value) -> String {
    let marks = face_marks(face);
    if marks.is_empty() {
        return "Blank".into();
    }
    marks
        .into_iter()
        .map(|(attr, n)| {
            if n > 1 {
                format!("{attr} {n}")
            } else {
                attr.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

fn sheet_face(k: &Kit, face: &Value, locked: bool) -> El {
    let marks = face_marks(face);
    let mut tile = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .padding(8.0)
        .radius(6.0)
        .fill(shell::color("#1c1916"))
        .border(
            1.0,
            shell::color("#E8DCC8").alpha(if locked { 0.06 } else { 0.14 }),
        );
    if marks.is_empty() {
        let (mark, tint) = face_mark("");
        return tile.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(icon(mark, 14.0).color(tint.alpha(0.7)))
                .child(
                    text("Blank")
                        .font(TextStyle {
                            size: 12.0,
                            ..k.ty.small
                        })
                        .color(shell::color("#8a8074")),
                ),
        );
    }
    for (attr, n) in marks {
        let (mark, tint) = face_mark(attr);
        let label = if n > 1 {
            format!("{attr} {n}")
        } else {
            attr.to_string()
        };
        tile = tile.child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .items_center()
                .child(icon(mark, 14.0).color(if locked { tint.alpha(0.4) } else { tint }))
                .child(
                    text(label)
                        .font(TextStyle {
                            size: 12.0,
                            weight: 650.0,
                            ..k.ty.small
                        })
                        .color(if locked {
                            shell::color("#8a8074")
                        } else {
                            shell::cream()
                        })
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                ),
        );
    }
    tile
}

fn face_grid(k: &Kit, faces: &[Value], locked: bool) -> El {
    let mut grid = col().w_full().gap(6.0);
    for chunk in faces.chunks(2) {
        let mut line = row().w_full().gap(6.0);
        for face in chunk {
            line = line.child(sheet_face(k, face, locked));
        }
        if chunk.len() == 1 {
            line = line.child(el().grow(1.0));
        }
        grid = grid.child(line);
    }
    grid
}

fn die_shell(k: &Kit, title: &str, locked: bool) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(10.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(
            1.0,
            shell::color("#E8DCC8").alpha(if locked { 0.06 } else { 0.12 }),
        )
        .child(kicker_line(
            k,
            &if locked {
                format!("{title} · locked")
            } else {
                title.to_string()
            },
        ))
}

fn die_map_panel(k: &Kit, dice: &[Value], unlocked: u64) -> El {
    let mut column = col().w_full().gap(8.0).child(shell::kicker(k, "Dice"));
    for (di, die) in dice.iter().enumerate() {
        let locked = di as u64 >= unlocked;
        let faces = array(die, "faces");
        let title = die_label(di).to_uppercase();
        column = column.child(die_shell(k, &title, locked).child(face_grid(k, &faces, locked)));
    }
    column
}

fn place_mark(k: &Kit, die_index: usize, face_index: usize, die_name: &str, attribute: &str) -> El {
    let (mark, tint) = face_mark(attribute);
    let sent_die = die_index;
    let sent_face = face_index;
    let sent_attr = attribute.to_string();
    row()
        .grow(1.0)
        .min_w(0.0)
        .gap(4.0)
        .items_center()
        .padding(6.0)
        .radius(6.0)
        .fill(tint.alpha(0.14))
        .border(1.0, tint.alpha(0.45))
        .child(icon(mark, 12.0).color(tint))
        .child(
            text(attribute.to_string())
                .font(TextStyle {
                    size: 11.0,
                    weight: 650.0,
                    ..k.ty.small
                })
                .color(shell::cream())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .on_press(move |s: &mut Studio| {
            s.desk_act(
                "/api/upgrade",
                serde_json::json!({
                    "die": sent_die, "face": sent_face, "attribute": sent_attr,
                }),
            );
        })
        .key(format!(
            "upgrade-{die_index}-{face_index}-{}",
            slug(attribute)
        ))
        .help(format!(
            "Put 1 {attribute} on {die_name} face {}",
            face_index + 1
        ))
}

fn face_spend_panel(k: &Kit, dice: &[Value], points: i64, unlocked: u64) -> El {
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(
            k,
            &format!(
                "{} to place",
                if points == 1 {
                    "1 point".into()
                } else {
                    format!("{points} points")
                }
            ),
        ))
        .child(lead(k, "Put 1 on an open face. A face holds 3."));

    let mut open = 0usize;
    for (di, die) in dice.iter().enumerate() {
        let locked = di as u64 >= unlocked;
        let id = die_label(di);
        let title = id.to_uppercase();
        if locked {
            column = column.child(die_shell(k, &title, true).child(lead(k, "Locked.")));
            continue;
        }
        let mut card = die_shell(k, &title, false);
        let mut face_open = 0usize;
        for (fi, face) in array(die, "faces").into_iter().enumerate() {
            let used = face_used(&face);
            let left = (DICE_FACE_CAP - used).max(0);
            let open_face = left > 0;
            if open_face {
                face_open += 1;
                open += 1;
            }
            let mut block = col().w_full().min_w(0.0).gap(6.0).child(
                row()
                    .w_full()
                    .min_w(0.0)
                    .items_center()
                    .gap(8.0)
                    .child(
                        text(format!("{}", fi + 1))
                            .font(TextStyle {
                                weight: 700.0,
                                size: 12.0,
                                ..k.ty.small
                            })
                            .color(shell::color("#8a8074")),
                    )
                    .child(
                        text(face_summary(&face))
                            .font(TextStyle {
                                size: 13.0,
                                weight: 650.0,
                                ..k.ty.small
                            })
                            .color(shell::cream())
                            .wrap()
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        text(if open_face {
                            format!("{left} left")
                        } else {
                            "Full".into()
                        })
                        .font(TextStyle {
                            size: 11.0,
                            weight: 650.0,
                            ..k.ty.small
                        })
                        .color(if open_face {
                            shell::color("#C6A15A")
                        } else {
                            shell::color("#8a8074")
                        }),
                    ),
            );
            if open_face {
                for pair in DICE_FACE_ATTRS.chunks(2) {
                    let mut line = row().w_full().gap(4.0);
                    for attribute in pair {
                        line = line.child(place_mark(k, di, fi, &id, attribute));
                    }
                    block = block.child(line);
                }
            }
            card = card.child(block);
        }
        if face_open > 0 {
            column = column.child(card);
        }
    }
    if open == 0 {
        column = column.child(lead(k, "Every unlocked face is full."));
    }
    column
}

fn stat_grid(k: &Kit, tiles: Vec<(String, String)>) -> El {
    let mut grid = col().w_full().gap(8.0);
    for pair in tiles.chunks(2) {
        let mut line = row().w_full().gap(8.0);
        for (name, score) in pair {
            line = line.child(stat_tile(k, name, score).grow(1.0).min_w(0.0));
        }
        if pair.len() == 1 {
            line = line.child(el().grow(1.0));
        }
        grid = grid.child(line);
    }
    grid
}

fn stat_tile(k: &Kit, name: &str, score: &str) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .padding(10.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.12))
        .child(kicker_line(k, &name.to_uppercase()))
        .child(
            text(score.to_owned())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 22.0,
                    weight: 400.0,
                    ..k.ty.body_medium
                })
                .color(shell::cream()),
        )
}

fn meter(k: &Kit, label: &str, current: i64, max: i64, color: &str) -> El {
    let span = max.max(1) as f32;
    let fill = (current as f32 / span).clamp(0.0, 1.0).max(0.02);
    let rest = (1.0 - fill).max(0.02);
    col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .child(
            text(format!("{}  {current}/{max}", label.to_uppercase()))
                .font(TextStyle {
                    weight: 700.0,
                    size: 12.0,
                    ..k.ty.small
                })
                .color(shell::cream()),
        )
        .child(
            row()
                .w_full()
                .h(8.0)
                .radius(4.0)
                .clip_soft(0.0)
                .fill(shell::color("#2a2622"))
                .child(el().h_full().grow(fill).fill(shell::color(color)))
                .child(el().h_full().grow(rest)),
        )
}

fn highest_sheet(k: &Kit, pc: &Value) -> El {
    let mut column = stat_rows(k, pairs(pc.get("actions")));
    let mut facts = vec![(
        "Stress".into(),
        format!("{}/{}", number(pc, "stress"), number(pc, "max_stress")),
    )];
    if pc.get("trauma").is_some_and(|value| !value.is_null()) {
        facts.push(("Trauma".into(), number(pc, "trauma")));
    }
    column = column.child(stat_rows(k, facts));
    if let Some(harm) = pc.get("harm").filter(|value| !value.is_null()) {
        column = column.child(shell::kicker(k, "Harm"));
        if harm.is_object() {
            column = column.child(stat_rows(k, pairs(Some(harm))));
        } else if harm.is_array() {
            column = column.child(sheet_notes(k, &array_strings(Some(harm))));
        } else {
            column = column.child(shell::prose(k, &value_text(harm)));
        }
    }
    let traits = array_strings(pc.get("traits"));
    if !traits.is_empty() {
        column = column
            .child(shell::kicker(k, "Specials"))
            .child(sheet_notes(k, &traits));
    }
    column
}

fn spend_sheet(k: &Kit, pc: &Value) -> El {
    stat_rows(k, pairs(pc.get("general")))
        .child(shell::kicker(k, "Investigative"))
        .child(stat_rows(
            k,
            pairs(pc.get("investigative"))
                .into_iter()
                .take(12)
                .collect(),
        ))
}

fn fudge_sheet(k: &Kit, pc: &Value) -> El {
    let mut column = stat_rows(k, pairs(pc.get("skills")));
    for aspect in array(pc, "aspects") {
        let line = match &aspect {
            Value::String(text) => text.clone(),
            Value::Object(map) => map
                .iter()
                .map(|(key, value)| format!("{key}: {}", value_text(value)))
                .collect::<Vec<_>>()
                .join(" · "),
            _ => String::new(),
        };
        if !line.is_empty() {
            column = column.child(note_card(k, "", &line));
        }
    }
    let mut tracks = Vec::new();
    for (name, field) in [
        ("Physical stress", "physical_stress"),
        ("Mental stress", "mental_stress"),
    ] {
        let boxes = array(pc, field)
            .iter()
            .map(|value| format!("[{}]", value_text(value)))
            .collect::<Vec<_>>();
        if !boxes.is_empty() {
            tracks.push(format!("{name} · {}", boxes.join(" ")));
        }
    }
    if !tracks.is_empty() {
        column = column.child(sheet_notes(k, &tracks));
    }
    let consequences = pc.get("consequences").unwrap_or(&Value::Null);
    for (label, key, absorb) in [
        ("Mild", "mild", 2),
        ("Moderate", "moderate", 4),
        ("Severe", "severe", 6),
    ] {
        let text = string(consequences, key);
        column = column.child(note_card(
            k,
            label,
            &format!(
                "−{absorb} · {}",
                if text.is_empty() { "free" } else { &text }
            ),
        ));
    }
    column.child(stat_rows(
        k,
        vec![(
            "Fate points".into(),
            format!("{}/{}", number(pc, "fate_points"), number(pc, "refresh")),
        )],
    ))
}

fn fate_actions(k: &Kit, pc: &Value, hands: bool) -> El {
    let (skill, bonus) = pc
        .get("skills")
        .and_then(Value::as_object)
        .and_then(|skills| {
            skills
                .iter()
                .filter_map(|(name, value)| value.as_i64().map(|n| (name.as_str(), n)))
                .max_by_key(|(_, n)| *n)
        })
        .unwrap_or(("Athletics", 0));
    let points = pc
        .get("fate_points")
        .and_then(Value::as_i64)
        .or_else(|| pc.get("pool").and_then(Value::as_i64))
        .unwrap_or(0);
    let skill = skill.to_string();
    let mut column = col().w_full().gap(6.0);
    if hands {
        column = column
            .child(stat_rows(
                k,
                vec![(
                    "Fate points".into(),
                    format!("{points}/{}", number(pc, "refresh")),
                )],
            ))
            .child(shell::prose(
                k,
                "Spend to invoke; gain one when you accept a compel.",
            ));
    } else {
        for (label, purpose) in [
            ("Create advantage", "create"),
            ("Overcome", "overcome"),
            ("Attack", "attack"),
            ("Defend", "defend"),
        ] {
            let ability = skill.clone();
            column = column.child(
                play_face(
                    k,
                    label,
                    &format!("{skill} {}", signed_num(bonus)),
                    Face::Ready,
                )
                .on_press(move |s: &mut Studio| {
                    s.desk_act("/api/act",
                    serde_json::json!({"type":"check","ability":ability,"purpose":purpose,"dc":0}))
                })
                .key(format!("fate-{purpose}")),
            );
        }
    }
    let mut aspects: Vec<String> = array(pc, "aspects")
        .iter()
        .map(|aspect| {
            if let Some(map) = aspect.as_object() {
                map.iter()
                    .map(|(key, value)| format!("{key}: {}", value_text(value)))
                    .collect::<Vec<_>>()
                    .join(" · ")
            } else {
                aspect.as_str().unwrap_or("").trim().to_string()
            }
        })
        .filter(|text| !text.is_empty())
        .collect();
    if hands && aspects.is_empty() {
        aspects.push("an aspect".into());
    }
    for (index, aspect) in aspects.iter().enumerate() {
        let ability = skill.clone();
        column = column.child(Button::new(format!("Invoke {aspect}"))
            .variant(ButtonVariant::Outline).disabled(points <= 0)
            .on_press(move |s: &mut Studio| s.desk_act("/api/act",
                serde_json::json!({"type":"check","ability":ability,"invokes":1,"purpose":"invoke","dc":0})))
            .build(k).key(format!("fate-invoke-{index}")));
        if hands {
            column = column.child(prompt_button(
                k,
                &format!("Compel: {aspect}"),
                &format!("Accept a compel on {aspect}"),
                &format!("fate-compel-{index}"),
            ));
        }
    }
    column
}

fn rank_sheet(k: &Kit, pc: &Value, system: &Value) -> El {
    let ranks = pc.get("ranks").or_else(|| pc.get("attributes"));
    let named = array_strings(system.get("attributes"));
    let rows = if named.is_empty() {
        pairs(ranks)
    } else {
        named
            .into_iter()
            .map(|name| {
                let value = ranks
                    .and_then(|map| map.get(&name))
                    .map(value_text)
                    .unwrap_or_else(|| "—".into());
                (name, value)
            })
            .collect()
    };
    let mut column = stat_rows(k, rows);
    let stuff = number(pc, "stuff");
    if !stuff.is_empty() {
        column = column.child(stat_rows(k, vec![("Stuff".into(), stuff)]));
    }
    column
}

fn hits_sheet(k: &Kit, pc: &Value) -> El {
    let mut notes = Vec::new();
    let heritage = string(pc, "heritage");
    if !heritage.is_empty() {
        notes.push(format!("Heritage · {heritage}"));
    }
    let weapons = string(pc, "weapon_group");
    if !weapons.is_empty() {
        notes.push(format!("Weapons · {weapons}"));
    }
    notes.extend(array_strings(pc.get("traits")));
    sheet_notes(k, &notes)
}

fn storyteller_sheet(k: &Kit, pc: &Value, system: &Value) -> El {
    let attrs = pc.get("attributes").or_else(|| pc.get("stats"));
    let named = array_strings(system.get("attributes"));
    let rows = if named.is_empty() {
        pairs(attrs)
    } else {
        named
            .into_iter()
            .map(|name| {
                let value = attrs
                    .and_then(|map| map.get(&name))
                    .map(value_text)
                    .unwrap_or_else(|| "0".into());
                (name, value)
            })
            .collect()
    };
    let mut column = stat_rows(k, rows).child(stat_rows(k, pairs(pc.get("skills"))));
    let mut pools = Vec::new();
    for (label, key) in [
        ("Willpower", "willpower"),
        ("Blood", "blood"),
        ("Humanity", "humanity"),
    ] {
        let value = pc
            .get("pools")
            .and_then(|pools| pools.get(key))
            .or_else(|| pc.get(key))
            .filter(|value| !value.is_null());
        if let Some(value) = value {
            pools.push((label.to_string(), value_text(value)));
        }
    }
    if !pools.is_empty() {
        column = column.child(stat_rows(k, pools));
    }
    column
}

fn ore_sheet(k: &Kit, pc: &Value) -> El {
    let mut column = stat_rows(k, pairs(pc.get("skills")));
    if let Some(zones) = pc
        .get("locations")
        .and_then(Value::as_object)
        .filter(|zones| !zones.is_empty())
    {
        column = column.child(shell::kicker(k, "Wound zones"));
        for (name, zone) in zones {
            let fields = pairs(Some(zone))
                .into_iter()
                .filter(|(_, value)| !value.is_empty())
                .map(|(key, value)| format!("{key} {value}"))
                .collect::<Vec<_>>()
                .join(" · ");
            let detail = if fields.is_empty() {
                value_text(zone)
            } else {
                fields
            };
            column = column.child(note_card(k, name, &detail));
        }
    }
    column
}

fn icrpg_sheet(k: &Kit, pc: &Value) -> El {
    let hp = int_of(pc, "max_hp");
    stat_rows(
        k,
        pairs(
            pc.get("stats")
                .filter(|stats| stats.as_object().is_some_and(|rows| !rows.is_empty()))
                .or_else(|| pc.get("modifiers")),
        ),
    )
    .child(stat_rows(
        k,
        vec![(
            "Hearts".into(),
            (hp.div_euclid(10) + i64::from(hp.rem_euclid(10) > 0))
                .max(1)
                .to_string(),
        )],
    ))
    .child(stat_rows(k, pairs(pc.get("effort"))))
    .child(sheet_notes(k, &array_strings(pc.get("loot"))))
}

fn under_sheet(k: &Kit, pc: &Value) -> El {
    let mut column = stat_rows(k, pairs(pc.get("attributes")))
        .child(stat_rows(k, pairs(pc.get("stats"))))
        .child(stat_rows(k, pairs(pc.get("skills"))));
    let fp = number(pc, "fp");
    if !fp.is_empty() {
        column = column.child(stat_rows(k, vec![("Fatigue".into(), fp)]));
    }
    column
}

fn quorum_sheet(k: &Kit, pc: &Value) -> El {
    let mut facts = Vec::new();
    let role = string(pc, "role");
    if !role.is_empty() {
        facts.push(("Role".into(), role));
    }
    if pc.get("attention").is_some() {
        facts.push((
            "Attention".into(),
            format!(
                "{}/{}",
                number(pc, "attention"),
                number(pc, "refresh_attention")
            ),
        ));
    }
    let mut column = stat_rows(k, facts);
    let stance = array_strings(pc.get("stance"));
    if !stance.is_empty() {
        column = column.child(sheet_notes(k, &stance));
    }
    column
}

fn quorum_desk(q: &Value) -> Option<&Value> {
    q.get("desk").filter(|desk| desk.is_object())
}

fn quorum_move_id(q: &Value, op: &str, fallback: &str) -> String {
    q.get("offers")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter().find_map(|row| {
                (row.get("op").and_then(Value::as_str) == Some(op))
                    .then(|| row.get("id").and_then(Value::as_str))
                    .flatten()
                    .filter(|id| !id.is_empty())
                    .map(str::to_string)
            })
        })
        .unwrap_or_else(|| fallback.to_string())
}

fn quorum_move_label(id: &str) -> String {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn quorum_desk_label(q: &Value, key: &str, fallback: &str) -> String {
    quorum_desk(q)
        .map(|desk| string(desk, key))
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| fallback.to_string())
}

/// U3 mid-pulse findability: sticky Frame/Ledger summaries from `quorum.desk`.
fn quorum_protocol_cue(k: &Kit, state: &Value) -> Option<El> {
    let system = state.get("system").unwrap_or(&Value::Null);
    let quorum = state.get("quorum").filter(|value| value.is_object())?;
    let is_quorum = string(system, "id") == "quorum"
        || string(system, "family") == "quorum"
        || truth(system, "quorum");
    if !is_quorum {
        return None;
    }
    let desk = quorum_desk(quorum)?;
    if !truth(desk, "visible") {
        return None;
    }
    let frame_summary = {
        let summary = string(desk, "frame_summary");
        if summary.is_empty() {
            "Frame: 0 warrants".into()
        } else {
            summary
        }
    };
    let ledger_summary = {
        let summary = string(desk, "ledger_summary");
        if summary.is_empty() {
            "Ledger: 0 facts".into()
        } else {
            summary
        }
    };
    let tile = |summary: String, fallback: &str| {
        let (label, value) = summary
            .split_once(':')
            .map(|(label, value)| (label.trim().to_string(), value.trim().to_string()))
            .unwrap_or_else(|| (fallback.to_string(), summary.clone()));
        scene_fact(k, &label, &value)
    };
    Some(
        col()
            .w_full()
            .gap(6.0)
            .key("quorum-protocol-cue")
            .child(kicker_line(k, "Mid-pulse"))
            .child(
                row()
                    .w_full()
                    .gap(6.0)
                    .child(
                        tile(frame_summary, "Frame")
                            .on_press(|s: &mut Studio| s.set_desk_tab("play"))
                            .grow(1.0)
                            .min_w(0.0)
                            .key("quorum-cue-frame"),
                    )
                    .child(
                        tile(ledger_summary, "Ledger")
                            .on_press(|s: &mut Studio| s.set_desk_tab("pack"))
                            .grow(1.0)
                            .min_w(0.0)
                            .key("quorum-cue-ledger"),
                    ),
            ),
    )
}

fn quorum_ledger(k: &Kit, q: &Value) -> El {
    let rows = array(q, "ledger");
    let ledger_label = quorum_desk_label(q, "ledger_label", "Ledger");
    let retrieve = quorum_move_id(q, "reveal_fact", "retrieve");
    let mut column = col()
        .w_full()
        .gap(4.0)
        .key("quorum-ledger")
        .child(shell::kicker(k, &ledger_label));
    if rows.is_empty() {
        return column.child(shell::prose(
            k,
            &format!("No citable facts yet. {retrieve} from the cache."),
        ));
    }
    for fact in rows {
        let source = string(&fact, "source");
        let suffix = if source.is_empty() {
            String::new()
        } else {
            format!(" ({source})")
        };
        column = column.child(shell::prose(
            k,
            &format!("{}: {}{suffix}", string(&fact, "id"), string(&fact, "text")),
        ));
    }
    column
}

fn quorum_pulse(k: &Kit, state: &Value, q: &Value) -> El {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    col()
        .w_full()
        .gap(4.0)
        .key("quorum-pulse")
        .child(shell::prose(
            k,
            &format!(
                "Attention {}/{}",
                number(pc, "attention"),
                number(pc, "refresh_attention")
            ),
        ))
        .child(shell::prose(
            k,
            &format!(
                "Pulse {} · Ticks left {}",
                number(q, "pulse"),
                number(q, "ticks")
            ),
        ))
        .child(shell::prose(
            k,
            &format!(
                "Drift {}/{} · Cache left {}",
                number(q, "drift"),
                number(q, "max_drift"),
                number(q, "cache_remaining")
            ),
        ))
        .child(shell::prose(k, &format!("Digest {}", string(q, "digest"))))
}

/// Why the rules refuse this move now, for a table that sends offers.
fn quorum_refusal(q: &Value, op: &str) -> Option<String> {
    let offer = array(q, "offers")
        .into_iter()
        .find(|row| string(row, "op") == op && truth(row, "blocked"))?;
    let reason = string(&offer, "reason");
    Some(if reason.is_empty() {
        "Not available now".into()
    } else {
        reason
    })
}

fn quorum_actions(k: &Kit, state: &Value, q: &Value) -> El {
    let frame = array(q, "frame");
    let frame_label = quorum_desk_label(q, "frame_label", "Frame");
    let mut column = col()
        .w_full()
        .gap(6.0)
        .key("quorum-frame")
        .child(shell::kicker(k, &frame_label));
    if frame.is_empty() {
        let insert = quorum_move_id(q, "insert_warrant", "propose");
        column = column.child(shell::prose(
            k,
            &format!("Frame blank — {insert} a warrant."),
        ));
    }
    for warrant in &frame {
        let cites = array_strings(warrant.get("cites")).join(", ");
        let text = string(warrant, "text");
        let id = string(warrant, "id");
        let cites = if cites.is_empty() {
            if truth(warrant, "gap") { "GAP" } else { "—" }
        } else {
            &cites
        };
        column = column.child(shell::prose(
            k,
            &format!("{} [{cites}]", if text.is_empty() { id } else { text }),
        ));
    }
    column = column.child(shell::kicker(k, "Seals"));
    if let Some(seals) = q
        .get("seals")
        .and_then(Value::as_object)
        .filter(|seals| !seals.is_empty())
    {
        for (seat, digest) in seals {
            column = column.child(shell::prose(
                k,
                &format!("{seat} → {}", digest.as_str().unwrap_or("—")),
            ));
        }
    } else {
        column = column.child(shell::prose(k, "No Seals yet"));
    }
    let challenges = array(q, "challenges");
    if !challenges.is_empty() {
        column = column.child(shell::kicker(k, "Open challenges"));
        for challenge in challenges {
            column = column.child(shell::prose(
                k,
                &format!(
                    "{} (by {}, due pulse {})",
                    string(&challenge, "warrant"),
                    string(&challenge, "by"),
                    number(&challenge, "due_pulse")
                ),
            ));
        }
    }
    if truth(q, "locked") || truth(q, "failed") || campaign_ending(state).is_some() {
        return column.child(shell::prose(
            k,
            &if truth(q, "failed") {
                string(q, "fail_reason")
            } else {
                "Frame locked.".to_string()
            },
        ));
    }
    let write = |op: &str, label: &str, hint: &str, line: &str, key: &str| {
        let key = format!("quorum-{key}");
        match quorum_refusal(q, op) {
            Some(reason) => play_chip(k, label, &reason, false).key(key),
            None => prompt_chip(k, label, hint, line, &key),
        }
    };
    let direct = |op: &str, label: &str, hint: &str, key: &str, body: Value, enabled: bool| {
        let refusal = quorum_refusal(q, op);
        let enabled = enabled && refusal.is_none();
        let hint = refusal.unwrap_or_else(|| hint.to_string());
        let chip = play_chip(k, label, &hint, enabled).key(format!("quorum-{key}"));
        if enabled {
            chip.on_press(move |s: &mut Studio| s.desk_act("/api/act", body.clone()))
        } else {
            chip
        }
    };
    let insert = quorum_move_id(q, "insert_warrant", "propose");
    let cite = quorum_move_id(q, "add_cites", "cite");
    let challenge = quorum_move_id(q, "open_challenge", "challenge");
    let revise = quorum_move_id(q, "amend_warrant", "revise");
    let retrieve = quorum_move_id(q, "reveal_fact", "retrieve");
    let seal = quorum_move_id(q, "seal_frame", "seal");
    let wait = quorum_move_id(q, "wait", "pass");
    let mut moves = vec![
        write(
            "insert_warrant",
            &quorum_move_label(&insert),
            "Warrant",
            &format!("I {insert} a warrant: "),
            &insert,
        ),
        write(
            "add_cites",
            &quorum_move_label(&cite),
            "Ledger fact",
            &format!("I {cite} Ledger facts onto a warrant"),
            &cite,
        ),
    ];
    if frame.is_empty() {
        moves.push(write(
            "open_challenge",
            &quorum_move_label(&challenge),
            "A warrant",
            &format!("I {challenge} a warrant on the Frame"),
            &challenge,
        ));
        moves.push(write(
            "amend_warrant",
            &quorum_move_label(&revise),
            "New text",
            &format!("I {revise} a warrant on the Frame"),
            &revise,
        ));
    } else {
        let open = array(q, "offers")
            .iter()
            .find(|row| string(row, "op") == "open_challenge")
            .map(|row| array_strings(row.get("targets")));
        for warrant in frame
            .iter()
            .map(|w| string(w, "id"))
            .filter(|id| !id.is_empty())
        {
            moves.push(direct(
                "open_challenge",
                &format!("{} {warrant}", quorum_move_label(&challenge)),
                "Warrant",
                &format!("{challenge}-{warrant}"),
                serde_json::json!({"type": challenge, "warrant": warrant}),
                open.as_ref().is_none_or(|open| open.contains(&warrant)),
            ));
            moves.push(write(
                "amend_warrant",
                &format!("{} {warrant}", quorum_move_label(&revise)),
                "New text",
                &format!("I {revise} warrant {warrant}"),
                &format!("{revise}-{warrant}"),
            ));
        }
    }
    let cache_empty = q
        .get("cache_remaining")
        .and_then(Value::as_i64)
        .is_some_and(|count| count <= 0);
    moves.push(direct(
        "reveal_fact",
        &quorum_move_label(&retrieve),
        "d6 vs opacity",
        &retrieve,
        serde_json::json!({"type": retrieve}),
        !cache_empty,
    ));
    moves.push(direct(
        "seal_frame",
        &quorum_move_label(&seal),
        "Lock the Frame",
        &seal,
        serde_json::json!({"type": seal}),
        !frame.is_empty(),
    ));
    moves.push(direct(
        "wait",
        &quorum_move_label(&wait),
        "End your turn",
        &wait,
        serde_json::json!({"type": wait}),
        true,
    ));
    column
        .child(shell::kicker(k, "Protocol moves"))
        .child(chip_grid(moves, 3))
}

fn d20_sheet(k: &Kit, pc: &Value, system: &Value) -> El {
    let mods = pc
        .get("modifiers")
        .or_else(|| pc.get("abilities"))
        .or_else(|| pc.get("attributes"));
    let named = array_strings(system.get("attributes"));
    let rows = if named.is_empty() {
        pairs(mods)
    } else {
        named
            .into_iter()
            .map(|name| {
                let value = mods
                    .and_then(|map| map.get(&name))
                    .map(value_text)
                    .unwrap_or_else(|| "0".into());
                (name, value)
            })
            .collect()
    };
    let mut column = stat_rows(k, rows);
    let stats = pc.get("stats");
    let mut defenses = Vec::new();
    for (key, label) in [
        ("AC", "AC"),
        ("Armor Class", "AC"),
        ("Fortitude", "Fortitude"),
        ("Fort", "Fortitude"),
        ("Reflex", "Reflex"),
        ("Ref", "Reflex"),
        ("Will", "Will"),
    ] {
        if let Some(value) = stats
            .and_then(|map| map.get(key))
            .filter(|value| !value.is_null())
        {
            let label = label.to_string();
            if defenses.iter().all(|(have, _)| have != &label) {
                defenses.push((label, value_text(value)));
            }
        }
    }
    if !defenses.is_empty() {
        column = column
            .child(shell::kicker(k, "Defenses"))
            .child(stat_rows(k, defenses));
    } else if pc.get("ac").is_some() {
        column = column.child(stat_rows(k, vec![("AC".into(), number(pc, "ac"))]));
    }
    let class = string(pc, "class");
    let background = if class.is_empty() {
        string(pc, "background")
    } else {
        class
    };
    if !background.is_empty() {
        column = column.child(shell::kicker(k, &background));
    }
    let mut facts = Vec::new();
    for (label, field) in [("Species", "species"), ("BAB", "bab"), ("Surges", "surges")] {
        if let Some(value) = pc.get(field).filter(|value| !value.is_null()) {
            let detail = if field == "surges" {
                format!("{}/{}", value_text(value), number(pc, "max_surges"))
            } else {
                value_text(value)
            };
            if !detail.is_empty() {
                facts.push((label.to_string(), detail));
            }
        }
    }
    if !facts.is_empty() {
        column = column.child(stat_rows(k, facts));
    }
    for (label, field) in [
        ("Saves", "saves"),
        ("Thief skills", "thief_skills"),
        ("Skills", "skills"),
    ] {
        let entries = pairs(pc.get(field));
        if !entries.is_empty() {
            column = column
                .child(shell::kicker(k, label))
                .child(stat_rows(k, entries));
        }
    }
    let powers = array_strings(pc.get("powers"));
    if !powers.is_empty() {
        column = column
            .child(shell::kicker(k, "Powers"))
            .child(sheet_notes(k, &powers));
    }
    column
}

fn sheet_has_attribute(pc: &Value, name: &str) -> bool {
    ["stats", "pool", "pool_at_roll", "proficiency"]
        .iter()
        .any(|key| pc.get(*key).and_then(|map| map.get(name)).is_some())
}

/// Older omen cards price the fourth face as Resolve. The live pool spends Insight.
fn live_spend_name(attr: &str, pc: &Value) -> String {
    if sheet_has_attribute(pc, attr) {
        return attr.to_string();
    }
    if attr.eq_ignore_ascii_case("Resolve") && sheet_has_attribute(pc, "Insight") {
        return "Insight".into();
    }
    attr.to_string()
}

fn omen_heading(card: &Value) -> String {
    let name = {
        let named = string(card, "name");
        if named.is_empty() {
            "Omen".into()
        } else {
            named
        }
    };
    let tier = string(card, "tier");
    if tier.is_empty() {
        name
    } else {
        format!("{tier} · {name}")
    }
}

fn omen_effect(card: &Value) -> String {
    let effect = string(card, "effect");
    if effect.is_empty() {
        string(card, "cure")
    } else {
        effect
    }
}

fn omen_spend(card: &Value, pc: &Value) -> String {
    let Some(cost) = card.get("cost").and_then(Value::as_object) else {
        return String::new();
    };
    cost.iter()
        .filter_map(|(attr, amount)| {
            let n = amount.as_i64().unwrap_or(0);
            if n <= 0 {
                None
            } else {
                Some(format!("{n} {}", live_spend_name(attr, pc)))
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn omen_affordable(pc: &Value, card: &Value) -> bool {
    let Some(cost) = card.get("cost").and_then(Value::as_object) else {
        return false;
    };
    if cost.is_empty() {
        return false;
    }
    let pool = pc.get("pool");
    cost.iter().all(|(attr, amount)| {
        let need = amount.as_i64().unwrap_or(0);
        if need <= 0 {
            return true;
        }
        let live = live_spend_name(attr, pc);
        let have = pool
            .and_then(|map| map.get(&live))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        have >= need
    })
}

fn omen_cost_line(card: &Value, pc: &Value) -> String {
    let spend = omen_spend(card, pc);
    if spend.is_empty() {
        String::new()
    } else if omen_affordable(pc, card) {
        spend
    } else {
        format!("Needs {spend}")
    }
}

fn omen_card(k: &Kit, card: &Value, pc: &Value) -> El {
    let name = {
        let named = string(card, "name");
        if named.is_empty() {
            "Omen".into()
        } else {
            named
        }
    };
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .padding(10.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.12));
    let tier = string(card, "tier");
    if !tier.is_empty() {
        body = body.child(kicker_line(k, &tier.to_uppercase()));
    }
    body = body.child(
        text(name)
            .font(TextStyle {
                family: Family::Named("IM FELL English"),
                size: 16.0,
                weight: 400.0,
                ..k.ty.body
            })
            .color(shell::cream())
            .wrap()
            .w_full()
            .min_w(0.0),
    );
    let effect = omen_effect(card);
    if !effect.is_empty() {
        body = body.child(lead(k, &effect));
    }
    let cost = omen_cost_line(card, pc);
    if cost.is_empty() {
        return body;
    }
    let affordable = omen_affordable(pc, card);
    let mut foot = row()
        .w_full()
        .min_w(0.0)
        .pt(4.0)
        .gap(8.0)
        .items_center()
        .child(
            text(cost)
                .font(TextStyle {
                    weight: 650.0,
                    size: 12.0,
                    ..k.ty.small
                })
                .color(if affordable {
                    shell::color("#C6A15A")
                } else {
                    shell::color("#8a8074")
                })
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        );
    if affordable {
        let id = string(card, "id");
        if !id.is_empty() {
            let sent = id.clone();
            foot = foot.child(
                Button::new("Clear")
                    .variant(ButtonVariant::Outline)
                    .disabled(crate::table::busy())
                    .on_press(move |s: &mut Studio| {
                        s.desk_act("/api/cure", serde_json::json!({ "id": sent }));
                    })
                    .build(k)
                    .grow(0.0)
                    .key(format!("cure-{}", slug(&id))),
            );
        }
    }
    body.child(foot)
}

fn conditions_block(k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let ailments = array(&pc, "ailments");
    let conditions = array_strings(pc.get("conditions"));
    if ailments.is_empty() && conditions.is_empty() {
        return shell::prose(k, "No conditions.");
    }
    let mut column = col().w_full().gap(8.0);
    for card in &ailments {
        if let Value::String(name) = card {
            column = column.child(shell::prose(k, name));
            continue;
        }
        if card.is_object() {
            column = column.child(omen_card(k, card, &pc));
        }
    }
    for name in &conditions {
        column = column.child(shell::prose(k, name));
    }
    column
}

/// Kinds a pack is likely to hold, in the order the filter chips should offer them.
const PACK_KIND_ORDER: &[&str] = &[
    "weapon",
    "tool",
    "key",
    "clue",
    "document",
    "improvised",
    "generic",
    "item",
];

fn pack_kind(item: &Value) -> String {
    let named = string(item, "kind");
    if named.is_empty() {
        "item".into()
    } else {
        named.to_lowercase()
    }
}

fn pack_kind_label(kind: &str) -> String {
    let mut chars = kind.chars();
    match chars.next() {
        None => String::new(),
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

fn pack_kinds(items: &[Value]) -> Vec<String> {
    let mut seen = Vec::new();
    for item in items {
        let kind = pack_kind(item);
        if !seen.contains(&kind) {
            seen.push(kind);
        }
    }
    seen.sort_by_key(|kind| {
        PACK_KIND_ORDER
            .iter()
            .position(|name| *name == kind)
            .unwrap_or(PACK_KIND_ORDER.len())
    });
    seen
}

fn pack_filter<'a>(stored: &'a str, kinds: &[String], any_unread: bool) -> &'a str {
    if stored.is_empty() || stored == "all" {
        return "all";
    }
    if stored == "unread" && any_unread {
        return "unread";
    }
    if kinds.iter().any(|kind| kind == stored) {
        return stored;
    }
    "all"
}

fn pack_matches(item: &Value, filter: &str, query: &str) -> bool {
    let kind = pack_kind(item);
    let kind_ok = match filter {
        "" | "all" => true,
        "unread" => truth(item, "unread"),
        other => kind == other,
    };
    if !kind_ok {
        return false;
    }
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    string(item, "name").to_lowercase().contains(&query) || kind.contains(&query)
}

fn pack_filters(k: &Kit, kinds: &[String], any_unread: bool, filter: &str) -> El {
    let mut chips = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .items_center()
        .child(pack_chip(k, "All", "all", filter == "all"));
    if any_unread {
        chips = chips.child(pack_chip(k, "Unread", "unread", filter == "unread"));
    }
    for kind in kinds {
        let label = pack_kind_label(kind);
        chips = chips.child(pack_chip(k, &label, kind, filter == kind));
    }
    chips.key("pack-filters")
}

fn pack_chip(k: &Kit, label: &str, kind: &str, on: bool) -> El {
    let stored = kind.to_string();
    let key_name = stored.clone();
    let name = label.to_string();
    col()
        .px(10.0)
        .py(6.0)
        .radius(999.0)
        .border(
            1.0,
            if on {
                shell::color("#C6A15A").alpha(0.55)
            } else {
                shell::color("#E8DCC8").alpha(0.16)
            },
        )
        .child(
            text(label.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 10.0,
                    tracking: 0.6,
                    ..k.ty.small
                })
                .color(if on {
                    shell::cream()
                } else {
                    shell::color("#7a6f62")
                }),
        )
        .on_press(move |s: &mut Studio| s.desk_pack = stored.clone())
        .key(format!("pack-filter-{key_name}"))
        .label(name.clone())
        .help(name)
}

fn pack_find(s: &Studio, k: &Kit) -> El {
    Field::new()
        .control(
            TextInput::new(&s.desk_pack_find)
                .placeholder("Find in the pack")
                .label("Find in the pack")
                .width(None)
                .on_edit(|s: &mut Studio| &mut s.desk_pack_find)
                .on_change(|_: &mut Studio, _| {})
                .build(k),
        )
        .build(k)
        .w_full()
        .min_w(0.0)
        .key("pack-find")
}

fn pack_block(s: &Studio, k: &Kit, state: &Value) -> El {
    let system = state.get("system").unwrap_or(&Value::Null);
    let family = string(system, "family");
    let (title, empty) = match family.as_str() {
        "gumshoe" => ("Gear", "Nothing packed for the case."),
        "fourth" => ("Gear", "Arms, implements, and kit will show here."),
        "fate" => ("Pack", "No gear yet — aspects do the heavy lifting."),
        "brp" => ("Kit", "Nothing packed yet."),
        _ => ("Pack", "Empty. You stepped off with nothing."),
    };
    let hand = array(state, "hand");
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let stunts = if family == "fate" {
        array_strings(pc.get("stunts"))
    } else {
        Vec::new()
    };
    let mut column = col().w_full().gap(8.0).child(shell::kicker(k, title));
    if !stunts.is_empty() {
        column = column
            .child(shell::kicker(k, "Stunts"))
            .child(lines(k, &stunts));
    }
    if hand.is_empty() {
        return column.child(shell::prose(k, empty));
    }
    let kinds = pack_kinds(&hand);
    let any_unread = hand.iter().any(|item| truth(item, "unread"));
    let filtering = hand.len() >= 4;
    let filter = if filtering {
        pack_filter(&s.desk_pack, &kinds, any_unread)
    } else {
        "all"
    };
    let query = if filtering {
        s.desk_pack_find.text.as_str()
    } else {
        ""
    };
    if filtering {
        column = column.child(pack_filters(k, &kinds, any_unread, filter));
        column = column.child(pack_find(s, k));
    }
    let shown: Vec<&Value> = hand
        .iter()
        .filter(|item| pack_matches(item, filter, query))
        .collect();
    if shown.is_empty() {
        return column.child(shell::prose(k, "Nothing in the pack matches."));
    }
    for item in shown {
        let id = string(&item, "id");
        let name = string(&item, "name");
        let kind = {
            let named = string(&item, "kind");
            if named.is_empty() {
                "Item".into()
            } else {
                named
            }
        };
        let unread = truth(&item, "unread");
        let readable = truth(&item, "readable") && !id.is_empty();
        let mut body = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(kicker_line(k, &kind.to_uppercase()).color(shell::color("#8a5a12")))
            .child(
                text(name.clone())
                    .font(TextStyle {
                        family: Family::Named("IM FELL English"),
                        size: 16.0,
                        weight: 400.0,
                        ..k.ty.body
                    })
                    .color(shell::color("#1a1206"))
                    .wrap(),
            );
        if let Some(toggle) = light_toggle(k, item) {
            body = body
                .child(
                    kicker_line(k, &light_status(item).to_uppercase())
                        .color(shell::color("#8a5a12")),
                )
                .child(toggle);
        }
        if readable {
            body = body.child(
                text(if unread {
                    "UNREAD — TAP TO READ"
                } else {
                    "TAP TO READ"
                })
                .font(TextStyle {
                    weight: 700.0,
                    size: 10.0,
                    tracking: 0.8,
                    ..k.ty.small
                })
                .color(shell::color("#8a5a12")),
            );
        }
        let mut card = row()
            .w_full()
            .items_start()
            .gap(8.0)
            .padding(12.0)
            .radius(8.0)
            .fill(shell::color("#E8DCC8"))
            .border(
                1.0,
                if unread {
                    shell::color("#c44a3a").alpha(0.55)
                } else if readable {
                    shell::color("#8a5a12").alpha(0.35)
                } else {
                    shell::color("#E8DCC8").alpha(0.0)
                },
            )
            .child(body);
        if unread {
            card = card.child(
                text("?")
                    .font(TextStyle {
                        family: Family::Named("UnifrakturMaguntia"),
                        size: 26.0,
                        weight: 400.0,
                        ..k.ty.body
                    })
                    .color(shell::color("#c44a3a"))
                    .label("Not yet looked at"),
            );
        }
        if readable {
            let sent = id.clone();
            card = card
                .on_press(move |s: &mut Studio| {
                    s.desk_act("/api/read", serde_json::json!({ "item": sent }));
                })
                .key(format!("read-{id}"));
        }
        column = column.child(card);
    }
    column
}

fn journal_block(s: &Studio, k: &Kit, state: &Value) -> El {
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let pages = journal_pages(&system);
    let current = if pages.iter().any(|(id, _)| id == &s.desk_journal) {
        s.desk_journal.clone()
    } else {
        pages
            .first()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| "scenario".into())
    };
    let codex = state.get("journal_codex").cloned().unwrap_or(Value::Null);
    let mut column = col()
        .w_full()
        .gap(12.0)
        .pt(6.0)
        .child(journal_tabs(k, &pages, &current, state, &codex));
    column = match current.as_str() {
        "scenario" => column.child(scenario_journal(s, k, state, &codex)),
        "gear" => column.child(gear_journal(s, k, codex.get("gear"))),
        "help" => column.child(help_journal(k, &system)),
        "enemies" => column.child(enemy_journal(s, k, state, codex.get("enemies"))),
        "locations" | "evidence" => column.child(entry_list(s, k, codex.get(&current), &current)),
        _ => column.child(shell::prose(k, "Nothing filed here.")),
    };
    column.key(format!("journal-{current}"))
}

fn journal_pages(system: &Value) -> Vec<(String, String)> {
    const CATALOG: &[(&str, &str)] = &[
        ("scenario", "Scenario"),
        ("locations", "Locations"),
        ("evidence", "Evidence"),
        ("enemies", "Enemies"),
        ("gear", "Gear"),
        ("help", "Help"),
    ];
    let allowed = array_strings(system.get("journal"));
    let ids: Vec<&str> = if allowed.is_empty() {
        CATALOG.iter().map(|(id, _)| *id).collect()
    } else {
        allowed.iter().map(String::as_str).collect()
    };
    let mut pages: Vec<(String, String)> = CATALOG
        .iter()
        .filter(|(id, _)| ids.iter().any(|have| have == id))
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    if pages.is_empty() {
        pages.push(("scenario".into(), "Scenario".into()));
        pages.push(("help".into(), "Help".into()));
    }
    pages
}

fn gumshoe_hands(k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let system = state.get("system").unwrap_or(&Value::Null);
    let mut column = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, &label_of(system, "hands", "Pools")));
    let mut any = false;
    for (name, value) in pairs(pc.get("investigative").or_else(|| pc.get("skills"))) {
        any = true;
        let empty = value.parse::<i32>().unwrap_or(0) <= 0;
        let label = if empty {
            name.clone()
        } else {
            format!("{name} ({value})")
        };
        let phrase = format!("Spend 1 {name} to …");
        column = column.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .disabled(empty)
                .on_press(move |s: &mut Studio| s.desk_prompt(&phrase))
                .build(k)
                .help(if empty {
                    "Pool empty"
                } else {
                    "Investigative spend"
                })
                .key(format!("gumshoe-spend-{}", slug(&name))),
        );
    }
    for (name, value) in pairs(pc.get("general").or_else(|| pc.get("pools"))) {
        any = true;
        let phrase = format!("Test {name} difficulty …");
        let track = matches!(name.as_str(), "Health" | "Stability");
        column = column.child(
            Button::new(format!("{name} ({value})"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.desk_prompt(&phrase))
                .build(k)
                .help(if track {
                    "General / track"
                } else {
                    "General test (0 spend ok)"
                })
                .key(format!("gumshoe-test-{}", slug(&name))),
        );
    }
    if !any {
        column = column.child(shell::prose(
            k,
            "No investigative or general pools on the sheet yet.",
        ));
    }
    column.key("gumshoe-hands")
}

fn fourth_hands(k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let system = state.get("system").unwrap_or(&Value::Null);
    let max_hp = int_of(pc, "max_hp").max(int_of(pc, "hp"));
    let fallback = if max_hp > 0 { (max_hp / 6).max(1) } else { 6 };
    let max_surges = pc
        .get("max_surges")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
        .unwrap_or(fallback);
    let surges = pc
        .get("surges")
        .and_then(Value::as_i64)
        .unwrap_or(max_surges)
        .max(0);
    let mut column = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, &label_of(system, "hands", "Surges")))
        .child(meter(k, "Healing surges", surges, max_surges, "#3d7ec9"));
    column = column.child(
        Button::new("Spend healing surge")
            .variant(ButtonVariant::Outline)
            .disabled(surges <= 0)
            .on_press(|s: &mut Studio| s.desk_prompt("Spend a healing surge to regain hit points."))
            .build(k)
            .help(if surges <= 0 { "No surges left" } else { "" })
            .key("fourth-surge"),
    );
    let mut powers = array_strings(pc.get("powers"));
    if powers.is_empty() {
        powers = array_strings(pc.get("traits"));
    }
    if powers.is_empty() {
        column = column.child(prompt_button(
            k,
            "Use encounter power …",
            "Use encounter power …",
            "fourth-power",
        ));
    } else {
        for (index, name) in powers.into_iter().enumerate() {
            let phrase = format!("Use encounter power {name}.");
            column = column.child(
                Button::new(format!("Use encounter power · {name}"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| s.desk_prompt(&phrase))
                    .build(k)
                    .key(format!("fourth-power-{index}")),
            );
        }
    }
    column.key("fourth-hands")
}

/// "Lit · Light +2" or "Put out" for a light source; empty for anything else.
fn light_status(item: &Value) -> String {
    let light = item.get("light").and_then(Value::as_i64).unwrap_or(0);
    if light <= 0 {
        String::new()
    } else if item.get("lit").and_then(Value::as_bool).unwrap_or(true) {
        format!("Lit · Light +{light}")
    } else {
        "Put out".to_string()
    }
}

/// Put out / Light for a carried light source.
/// Whether the light button is blocked, and its tooltip. Lighting needs matches,
/// tinder, or another flame burning in hand or in the room.
fn light_toggle_help(item: &Value) -> (bool, &'static str) {
    if item.get("lit").and_then(Value::as_bool).unwrap_or(true) {
        (false, "Put the flame out; it adds no Light")
    } else if truth(item, "can_light") {
        (false, "Light it again")
    } else {
        (
            true,
            "You have nothing to light it with: carry matches or tinder, or bring another flame",
        )
    }
}

fn light_toggle(k: &Kit, item: &Value) -> Option<El> {
    let id = string(item, "id");
    if id.is_empty() || item.get("light").and_then(Value::as_i64).unwrap_or(0) <= 0 {
        return None;
    }
    let lit = item.get("lit").and_then(Value::as_bool).unwrap_or(true);
    let (label, act) = if lit {
        ("Put out", "extinguish")
    } else {
        ("Light", "relight")
    };
    let (blocked, help) = light_toggle_help(item);
    let key = format!("{act}-{id}");
    Some(
        Button::new(label)
            .variant(ButtonVariant::Outline)
            .disabled(blocked)
            .help(help)
            .on_press(move |s: &mut Studio| {
                s.desk_act("/api/act", serde_json::json!({"type": act, "item": id}));
            })
            .build(k)
            .key(key),
    )
}

fn hands_block(k: &Kit, state: &Value) -> El {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let hands = array(&pc, "hands");
    let slot_count = state
        .pointer("/system/rules/hand_slots")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .clamp(1, 16) as usize;
    let mut line = row().w_full().gap(8.0).items_start();
    for index in 0..slot_count.max(hands.len()) {
        let hand = hands.get(index).unwrap_or(&Value::Null);
        let id = string(hand, "id");
        let name = string(hand, "name");
        let empty = id.is_empty();
        let mut slot = col()
            .grow(1.0)
            .min_w(0.0)
            .max_w(320.0)
            .padding(10.0)
            .radius(8.0)
            .border(1.5, shell::color("#C6A15A").alpha(0.75))
            .fill(shell::color("#E8DCC8").alpha(0.04))
            .items_center()
            .gap(6.0)
            .child(icon(&icons::RAIL_HANDS, 28.0).color(shell::color("#C6A15A")));
        if empty {
            slot = slot.child(
                text("Empty".to_owned())
                    .font(TextStyle {
                        weight: 650.0,
                        size: 11.0,
                        tracking: 0.8,
                        ..k.ty.small
                    })
                    .color(shell::color("#C6A15A").alpha(0.75))
                    .align(Align::Center),
            );
        } else {
            slot = slot.child(
                text(name.clone())
                    .font(TextStyle {
                        weight: 700.0,
                        size: 12.0,
                        ..k.ty.body
                    })
                    .color(shell::color("#E8DCC8"))
                    .align(Align::Center)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
            let ready = if truth(hand, "ready") {
                "In hand"
            } else {
                "Next round"
            };
            let item = id.clone();
            slot = slot.child(
                text(ready.to_owned())
                    .font(k.ty.small)
                    .color(shell::muted())
                    .align(Align::Center),
            );
            if let Some(toggle) = light_toggle(k, hand) {
                slot = slot
                    .child(
                        text(light_status(hand))
                            .font(k.ty.small)
                            .color(shell::color("#C6A15A"))
                            .align(Align::Center),
                    )
                    .child(toggle.w_full());
            }
            slot = slot.child(
                Button::new("Stow")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        s.desk_act("/api/unequip", serde_json::json!({"item": item}));
                    })
                    .build(k)
                    .w_full()
                    .key(format!("stow-{id}")),
            );
        }
        line = line.child(slot);
    }
    let mut column = col().w_full().gap(8.0).child(line);
    for card in array(state, "hand") {
        let id = string(&card, "id");
        if id.is_empty() || hands.iter().any(|hand| string(hand, "id") == id) {
            continue;
        }
        let kind = string(&card, "kind");
        let wieldable = !array(&card, "abilities").is_empty() || kind == "weapon" || kind == "tool";
        if !wieldable {
            continue;
        }
        let replace = (hands.len() >= slot_count)
            .then(|| hands.first())
            .flatten()
            .map(|hand| string(hand, "id"))
            .filter(|id| !id.is_empty());
        let verb = if replace.is_some() {
            "Swap into a hand"
        } else {
            "Slot into a hand"
        };
        let item = id.clone();
        column = column.child(
            play_face(
                k,
                &format!("{verb} · {}", string(&card, "name")),
                "",
                Face::Ready,
            )
            .on_press(move |s: &mut Studio| {
                let mut body = serde_json::json!({"item": item});
                if let Some(replace) = &replace {
                    body["replace"] = serde_json::json!(replace);
                }
                s.desk_act("/api/equip", body);
            })
            .key(format!("ready-{id}")),
        );
    }
    column
}

fn advance_block(k: &Kit, state: &Value) -> El {
    let place = state.get("location").cloned().unwrap_or(Value::Null);
    let shut = exit_locked(state);
    let exits = if shut {
        String::new()
    } else {
        array(&place, "exits")
            .into_iter()
            .map(|exit| string(&exit, "name"))
            .filter(|name| !name.is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let ways = if shut {
        "The way out is shut.".to_string()
    } else {
        format!(
            "Ways out  {}",
            if exits.is_empty() {
                "None".to_string()
            } else {
                exits
            }
        )
    };
    let here = array(state, "places")
        .into_iter()
        .map(|row| string(&row, "name"))
        .chain(
            array(state, "ground")
                .into_iter()
                .map(|row| string(&row, "name")),
        )
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let people = array(state, "present")
        .into_iter()
        .map(|row| string(&row, "name"))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let facing = array(state, "enemies")
        .into_iter()
        .map(|row| {
            format!(
                "{} {}/{}",
                string(&row, "name"),
                number(&row, "hp"),
                number(&row, "max_hp")
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    col()
        .w_full()
        .gap(4.0)
        .child(shell::prose(k, &ways))
        .child(shell::prose(
            k,
            &format!(
                "Here  {}",
                if here.is_empty() {
                    "Nothing else in reach.".into()
                } else {
                    here
                }
            ),
        ))
        .child(shell::prose(
            k,
            &format!(
                "With you  {}",
                if people.is_empty() {
                    "No one.".into()
                } else {
                    people
                }
            ),
        ))
        .child(shell::prose(
            k,
            &format!(
                "Facing  {}",
                if facing.is_empty() {
                    "No one hostile.".into()
                } else {
                    facing
                }
            ),
        ))
        .child(shell::prose(k, "The line under the story sends the turn."))
}

fn readouts_block(k: &Kit, state: &Value) -> El {
    let mut column = col().w_full().gap(6.0);
    let mut any = false;
    if let Some(check) = state.get("last_check").filter(|value| !value.is_null()) {
        any = true;
        column = column.child(shell::prose(k, &check_line(check)));
    }
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    if let Some(gate) = state.get("last_gate").filter(|value| value.is_object()) {
        any = true;
        column = column.child(
            shell::prose(
                k,
                &format!(
                    "Last gate · {} · d20 {} → total {} vs DC {} · {}",
                    string(gate, "action"),
                    number(gate, "d20"),
                    number(gate, "total"),
                    number(gate, "effective_dc"),
                    string(gate, "outcome"),
                ),
            )
            .key("gm-last-gate"),
        );
    }
    if let Some(attack) = state.get("last_attack").filter(|value| value.is_object()) {
        any = true;
        let detail = if attack.get("d20").is_some() {
            format!(
                "d20 {} {} vs AC {}",
                number(attack, "d20"),
                signed_num(attack.get("to_hit").and_then(Value::as_i64).unwrap_or(0)),
                number(attack, "ac")
            )
        } else {
            attack.get("check").map(check_line).unwrap_or_default()
        };
        column = column.child(
            shell::prose(
                k,
                &format!(
                    "Last attack · {} · {} · {} · {} damage",
                    string(attack, "attacker_name"),
                    detail,
                    if truth(attack, "hit") { "hit" } else { "miss" },
                    number(attack, "damage"),
                ),
            )
            .key("gm-last-attack"),
        );
    }
    if let Some(attack) = pc.get("pending_attack").filter(|value| value.is_object()) {
        any = true;
        column = column.child(
            shell::prose(
                k,
                &format!(
                    "Incoming · {} · d20 {} vs AC {} · {}. Awaiting a reaction.",
                    string(attack, "attacker_name"),
                    number(attack, "d20"),
                    number(attack, "effective_ac"),
                    if truth(attack, "would_hit") {
                        "would hit"
                    } else {
                        "would miss"
                    },
                ),
            )
            .key("gm-incoming"),
        );
    }
    let owned: Vec<String> = array(&pc, "dice")
        .iter()
        .map(|die| string(die, "id"))
        .collect();
    let rolled = array(state, "last_shown")
        .iter()
        .map(|die| {
            let face = pairs(die.get("face"))
                .into_iter()
                .map(|(name, value)| format!("{name} {value}"))
                .collect::<Vec<_>>()
                .join(" + ");
            let id = string(die, "die");
            let name = owned
                .iter()
                .position(|own| *own == id)
                .map(die_label)
                .unwrap_or(id);
            format!("{name} → {}", if face.is_empty() { "blank" } else { &face })
        })
        .collect::<Vec<_>>();
    if !rolled.is_empty() {
        any = true;
        column = column.child(
            shell::prose(k, &format!("Last rolled · {}", rolled.join(" · "))).key("gm-last-roll"),
        );
    }
    let pool = pairs(pc.get("pool"));
    if !pool.is_empty() {
        any = true;
        let line = pool
            .into_iter()
            .map(|(name, value)| format!("{name} {value}"))
            .collect::<Vec<_>>()
            .join("  ");
        column = column.child(shell::prose(k, &format!("Pool  {line}")));
    }
    if let Some(callout) = state.get("callout").filter(|value| !value.is_null()) {
        let text = string(callout, "text");
        if !text.is_empty() {
            any = true;
            column = column.child(shell::prose(k, &text));
        }
    }
    if !any {
        return shell::prose(k, "No readout yet.");
    }
    column
}

fn combatants_block(k: &Kit, state: &Value) -> El {
    let enemies = array(state, "enemies");
    if enemies.is_empty() {
        return shell::prose(k, "No combatants in the room.");
    }
    let mut column = col().w_full().gap(4.0);
    for foe in enemies {
        column = column.child(shell::prose(
            k,
            &format!(
                "{}  {}/{}  AC {}",
                string(&foe, "name"),
                number(&foe, "hp"),
                number(&foe, "max_hp"),
                number(&foe, "ac")
            ),
        ));
    }
    column
}

fn gm_sheet(s: &Studio, k: &Kit, state: &Value) -> El {
    let party = array(state, "party_sheets");
    if party.is_empty() {
        return sheet_block(s, k, state);
    }
    let mut column = col().w_full().gap(8.0);
    let provider = string(state, "provider");
    let campaign = string(state, "campaign_id");
    if !provider.is_empty() || !campaign.is_empty() {
        let mode = if provider.is_empty() {
            "table".into()
        } else if provider == "manual" {
            "Human GM".into()
        } else {
            format!("AI · {provider}")
        };
        let badge = if campaign.is_empty() {
            mode
        } else {
            format!("{mode} · {campaign}")
        };
        column = column
            .child(shell::kicker(k, "Table"))
            .child(shell::prose(k, &badge).key("gm-provider"));
    }
    let roster = array(state, "party");
    for sheet in party {
        let id = string(&sheet, "id");
        let name = string(&sheet, "name");
        let status = roster.iter().find(|row| string(row, "id") == id);
        let mut header = row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(shell::stack_title(k, &name).grow(1.0));
        if status.is_some_and(|row| truth(row, "filled")) && !id.is_empty() && roster.len() > 1 {
            let sent = id.clone();
            header = header.child(
                Button::new("Release seat")
                    .variant(ButtonVariant::Outline)
                    .disabled(crate::table::busy())
                    .on_press(move |s: &mut Studio| {
                        s.desk_act("/api/seats/release", serde_json::json!({"seat":sent}))
                    })
                    .build(k)
                    .key(format!("desk-release-{id}")),
            );
        } else if status.is_some_and(|row| truth(row, "open")) {
            header = header.child(shell::prose(k, "Open seat"));
        }
        column = column.child(header);
        column = column.child(shell::prose(
            k,
            &format!(
                "Body  {}/{}",
                number(&sheet, "hp"),
                number(&sheet, "max_hp")
            ),
        ));
    }
    let join = string(state, "join_url");
    if !join.is_empty() {
        column = column.child(shell::kicker(k, "Guest invite · phones on this Wi‑Fi"));
        if let Some(qr) = crate::invite_qr::pixels(&join) {
            column = column.child(
                el().w(168.0)
                    .h(168.0)
                    .radius(2.0)
                    .fill(shell::color("#ffffff"))
                    .padding(6.0)
                    .child(
                        el().w_full()
                            .h_full()
                            .pixels_fit(&qr, SurfaceFit::Fit)
                            .key("gm-invite-qr"),
                    ),
            );
        }
        column = column
            .child(
                text(join)
                    .font(k.ty.small)
                    .w_full()
                    .selectable(true)
                    .key("gm-invite"),
            )
            .child(shell::prose(k, "Scan or open on a phone."));
    }
    column
}

pub(crate) fn face_switch(s: &Studio, k: &Kit) -> El {
    faces(s, k)
}

fn faces(s: &Studio, k: &Kit) -> El {
    if s.desk.as_ref().is_some_and(|desk| desk.is_guest()) {
        let mut controls = col().w_full().gap(6.0).child(
            row()
                .w_full()
                .items_center()
                .child(shell::kicker(k, "Guest · Player").grow(1.0))
                .child(table_mute(s, k)),
        );
        let seat = s
            .table_state
            .as_ref()
            .and_then(|state| state.pointer("/pc/id"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if let Some(seat) = seat {
            controls = controls.child(
                Button::new("Release my seat")
                    .variant(ButtonVariant::Outline)
                    .disabled(crate::table::busy())
                    .on_press(move |s: &mut Studio| {
                        s.desk_act("/api/seats/release", serde_json::json!({"seat":seat}))
                    })
                    .build(k)
                    .key("guest-release-seat"),
            );
        } else {
            controls = controls.child(
                Button::new("Disconnect")
                    .variant(ButtonVariant::Outline)
                    .disabled(crate::table::busy())
                    .on_press(|s: &mut Studio| s.disconnect_guest())
                    .build(k)
                    .key("guest-disconnect"),
            );
        }
        return controls;
    }
    let mut faces = row().w_full().gap(6.0).items_center().child(face_button(
        k,
        "Player",
        "desk-player",
        s.desk_face == DeskFace::Player,
        DeskFace::Player,
    ));
    if !s.gm_screen_hidden() || s.desk_face == DeskFace::Gm {
        faces = faces.child(face_button(
            k,
            "GM",
            "desk-gm",
            s.desk_face == DeskFace::Gm,
            DeskFace::Gm,
        ));
    }
    faces.child(el().grow(1.0)).child(table_mute(s, k))
}

fn table_mute(s: &Studio, k: &Kit) -> El {
    let muted = s.scene_muted;
    shell::icon_action(
        k,
        if muted {
            &icons::SPEAKER_OFF
        } else {
            &icons::SPEAKER
        },
        if muted { "Unmute table" } else { "Mute table" },
        "table-sound",
        |s: &mut Studio| s.toggle_scene_mute(),
    )
}

fn face_button(k: &Kit, label: &str, key: &str, on: bool, face: DeskFace) -> El {
    Button::new(label)
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| match face {
            DeskFace::Player => s.open_player_desk(),
            DeskFace::Gm => s.open_gm_desk(),
        })
        .build(k)
        .key(key)
}

fn icon_rail(
    s: &Studio,
    k: &Kit,
    tabs: &[(String, String, String)],
    current: &str,
    sound: bool,
) -> El {
    let pack_unread = s.table_state.as_ref().map(pack_unread_count).unwrap_or(0);
    // The panel's pages, across its top, each with its name under its mark.
    // The tabs are one group for the arrow keys. The sound button sits beside the group,
    // not in it.
    let mut line = row()
        .grow(1.0)
        .min_w(0.0)
        .items_stretch()
        .role("tablist")
        .focus_group()
        .key("rail-tabs");
    for (id, label, icon_ref) in tabs {
        let tab = id.clone();
        let on = id == current;
        let ink = if on { shell::bone() } else { shell::muted() };
        let custom = crate::pictures::open_scenario_art(icon_ref);
        let mark = if let Some(pixels) = custom.as_ref() {
            rune::el()
                .size(20.0, 20.0)
                .clip_soft(0.0)
                .pixels_fit(pixels, rune::SurfaceFit::Fill)
                .a11y_hidden()
        } else {
            icon(rail_mark(id), 20.0).color(ink).a11y_hidden()
        };
        let pulse = *s.rail_pulse.get(id).unwrap_or(&0);
        let badge = rail_badge(id, pulse, pack_unread);
        let mut slot = col()
            .grow(1.0)
            .min_w(0.0)
            .min_h(56.0)
            .pt(8.0)
            .gap(4.0)
            .items_center()
            .justify_between()
            .child(mark)
            .child(
                text(label.clone())
                    .font(crate::parts::Type::Fine.style(k))
                    .color(ink),
            )
            .child(el().h(3.0).w_full().fill(if on {
                shell::brass()
            } else {
                shell::bone().alpha(0.0)
            }));
        if let Some(chip) = badge {
            slot = slot.child(chip.pin(None, Some(4.0), Some(8.0), None));
        }
        line = line.child(
            slot.on_press(move |s: &mut Studio| s.set_desk_tab(&tab))
                .key(format!("rail-{id}"))
                .role("tab")
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .label(label.clone()),
        );
    }
    let mut bar = row()
        .w_full()
        .items_stretch()
        .px(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k))
        .child(line);
    if sound {
        bar = bar.child(col().justify_center().pl(8.0).child(table_mute(s, k)));
    }
    bar
}

/// Snapshot of table attention used to pulse RHSP badges (HTML `railSnap`).
#[derive(Clone, Debug, Default)]
pub struct RailSnap {
    pack_ids: Vec<String>,
    hands_key: String,
    ailment_ids: Vec<String>,
    you_key: String,
    journal_key: String,
    play_key: String,
    play_hot: bool,
}

const RAIL_TABS: &[&str] = &["play", "you", "pack", "journal", "hands"];

/// Compare the new table to the last snap and bump RHSP badges.
pub fn sync_rail_notices(s: &mut Studio) {
    if s.desk_face != DeskFace::Player {
        return;
    }
    let Some(state) = s.table_state.clone() else {
        return;
    };
    let next = rail_snap_of(&state);
    let current = if s.desk_tab.is_empty() {
        "play".to_string()
    } else {
        s.desk_tab.clone()
    };
    let Some(prev) = s.rail_snap.clone() else {
        s.rail_snap = Some(next);
        for name in RAIL_TABS {
            s.rail_ack
                .insert((*name).to_string(), rail_attention(name, &state));
        }
        s.rail_pulse.insert(current, 0);
        return;
    };

    let was_pack: std::collections::HashSet<_> = prev.pack_ids.iter().cloned().collect();
    let mut pack_add = 0u32;
    for id in &next.pack_ids {
        if !was_pack.contains(id) {
            pack_add += 1;
        }
    }
    if pack_add > 0 && current != "pack" {
        *s.rail_pulse.entry("pack".into()).or_insert(0) += pack_add;
    }

    let was_ail: std::collections::HashSet<_> = prev.ailment_ids.iter().cloned().collect();
    let mut hand_hits = 0u32;
    for id in &next.ailment_ids {
        if !was_ail.contains(id) {
            hand_hits += 1;
        }
    }
    if hand_hits == 0 && prev.hands_key != next.hands_key {
        hand_hits = 1;
    }
    if hand_hits > 0 && current != "hands" {
        *s.rail_pulse.entry("hands".into()).or_insert(0) += hand_hits;
    }

    if prev.you_key != next.you_key && current != "you" {
        *s.rail_pulse.entry("you".into()).or_insert(0) += 1;
    }
    if prev.journal_key != next.journal_key && current != "journal" {
        *s.rail_pulse.entry("journal".into()).or_insert(0) += 1;
    }
    if next.play_hot && prev.play_key != next.play_key && current != "play" {
        *s.rail_pulse.entry("play".into()).or_insert(0) += 1;
    }

    for name in RAIL_TABS {
        let attn = rail_attention(name, &state);
        if *name == current {
            s.rail_pulse.insert((*name).to_string(), 0);
            s.rail_ack.insert((*name).to_string(), attn);
            continue;
        }
        // Sticky attention (cure ready, unread pack, pending blow) without re-firing.
        let ack = s.rail_ack.get(*name).cloned().unwrap_or_default();
        let pulse = *s.rail_pulse.get(*name).unwrap_or(&0);
        if !attn.is_empty() && attn != ack && pulse == 0 {
            s.rail_pulse.insert((*name).to_string(), 1);
        }
    }
    s.rail_snap = Some(next);
}

/// Fingerprint of what deserves attention on a rail tab.
pub fn rail_attention(name: &str, state: &Value) -> String {
    match name {
        "you" => you_key(state),
        "pack" => {
            let ids = pack_ids(state);
            let mut sorted = ids.clone();
            sorted.sort();
            format!("{}|u:{}", sorted.join(","), pack_unread_key(state))
        }
        "journal" => journal_key(state),
        "hands" => {
            let pc = state.get("pc").unwrap_or(&Value::Null);
            let pool = pc.get("pool").cloned().unwrap_or(Value::Null);
            let cures: Vec<String> = array(pc, "ailments")
                .into_iter()
                .filter_map(|a| {
                    let id = string(&a, "id");
                    if id.is_empty() {
                        return None;
                    }
                    let cost = a.get("cost")?.as_object()?;
                    for (k, v) in cost {
                        let need = v.as_i64().unwrap_or(0);
                        let have = pool.get(k).and_then(Value::as_i64).unwrap_or(0);
                        if have < need {
                            return None;
                        }
                    }
                    Some(id)
                })
                .collect();
            let held: std::collections::HashSet<_> = array(pc, "hands")
                .into_iter()
                .map(|h| string(&h, "id"))
                .filter(|id| !id.is_empty())
                .collect();
            let offers: Vec<_> = array(state, "hand")
                .into_iter()
                .filter(|c| {
                    let id = string(c, "id");
                    if id.is_empty() || held.contains(&id) {
                        return false;
                    }
                    !array(c, "abilities").is_empty() || string(c, "kind") == "weapon"
                })
                .map(|c| string(&c, "id"))
                .collect();
            format!(
                "{}|cure:{}|offer:{}",
                hands_key(state),
                cures.join(","),
                offers.join(",")
            )
        }
        "play" => {
            if play_hot(state) {
                play_key(state)
            } else {
                String::new()
            }
        }
        _ => String::new(),
    }
}

fn rail_snap_of(state: &Value) -> RailSnap {
    RailSnap {
        pack_ids: pack_ids(state),
        hands_key: hands_key(state),
        ailment_ids: ailment_ids(state),
        you_key: you_key(state),
        journal_key: journal_key(state),
        play_key: play_key(state),
        play_hot: play_hot(state),
    }
}

fn pack_ids(state: &Value) -> Vec<String> {
    array(state, "hand")
        .into_iter()
        .map(|c| string(&c, "id"))
        .filter(|id| !id.is_empty())
        .collect()
}

fn pack_unread_count(state: &Value) -> usize {
    array(state, "hand")
        .into_iter()
        .filter(|c| truth(c, "unread"))
        .count()
}

fn pack_unread_key(state: &Value) -> String {
    let mut ids: Vec<_> = array(state, "hand")
        .into_iter()
        .filter(|c| truth(c, "unread"))
        .map(|c| string(&c, "id"))
        .filter(|id| !id.is_empty())
        .collect();
    ids.sort();
    ids.join(",")
}

fn ailment_ids(state: &Value) -> Vec<String> {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    array(pc, "ailments")
        .into_iter()
        .map(|a| string(&a, "id"))
        .filter(|id| !id.is_empty())
        .collect()
}

fn hands_key(state: &Value) -> String {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let hands = array(pc, "hands")
        .into_iter()
        .map(|h| {
            format!(
                "{}:{}",
                string(&h, "id"),
                if truth(&h, "ready") { 1 } else { 0 }
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!("{hands}|{}", ailment_ids(state).join(","))
}

fn you_key(state: &Value) -> String {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let cond = array(pc, "conditions")
        .into_iter()
        .map(|c| {
            if let Some(name) = c.as_str() {
                name.to_string()
            } else {
                let id = string(&c, "id");
                if id.is_empty() {
                    string(&c, "name")
                } else {
                    id
                }
            }
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        "{}:{}|{cond}",
        pc.get("hp").map(value_text).unwrap_or_default(),
        pc.get("sanity").map(value_text).unwrap_or_default()
    )
}

fn journal_key(state: &Value) -> String {
    let aims = array(state, "objectives")
        .into_iter()
        .map(|o| format!("{}:{}", string(&o, "name"), string(&o, "status")))
        .collect::<Vec<_>>()
        .join("|");
    let codex = state.get("journal_codex").cloned().unwrap_or(Value::Null);
    let parts: Vec<String> = ["scenario", "locations", "evidence", "enemies", "gear"]
        .into_iter()
        .map(|sec| {
            let rows = codex
                .get(sec)
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_else(|| {
                    if sec == "scenario" {
                        array(state, "journal")
                    } else {
                        Vec::new()
                    }
                });
            rows.into_iter()
                .map(|e| {
                    let text = string(&e, "text");
                    let page = string(&e, "page");
                    format!(
                        "{}:{}:{}:{}:{}",
                        string(&e, "id"),
                        string(&e, "status"),
                        array(&e, "expansions").len(),
                        text.chars().take(24).collect::<String>(),
                        page.chars().take(16).collect::<String>()
                    )
                })
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect();
    let system = state.get("system").unwrap_or(&Value::Null);
    let help = system.get("help").cloned().unwrap_or(Value::Null);
    let help_n = array(&help, "play").len() + array(&help, "run").len();
    format!(
        "{aims}::{}::{}:{help_n}",
        parts.join("||"),
        string(system, "id")
    )
}

fn awaiting_glance(state: &Value) -> bool {
    state
        .get("scene")
        .and_then(|scene| scene.get("needs_glance"))
        .and_then(Value::as_bool)
        == Some(true)
}

fn play_hot(state: &Value) -> bool {
    if authored_panel(state).is_some() {
        return state
            .get("scene")
            .and_then(|scene| scene.get("needs_glance"))
            .and_then(Value::as_bool)
            == Some(true);
    }
    let pc = state.get("pc").unwrap_or(&Value::Null);
    if pc.get("pending_attack").is_some_and(|v| !v.is_null()) {
        return true;
    }
    if state
        .get("scene")
        .and_then(|scene| scene.get("needs_glance"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        return true;
    }
    let system = state.get("system").unwrap_or(&Value::Null);
    if !truth(system, "pool") {
        return false;
    }
    // Next beat is hot when something is playable or a roll is waiting.
    true
}

fn play_key(state: &Value) -> String {
    let pc = state.get("pc").unwrap_or(&Value::Null);
    let pool = pc.get("pool").cloned().unwrap_or(Value::Null);
    let pool_fp = [
        "Brawn", "Finesse", "Instinct", "Resolve", "Vision", "Insight",
    ]
    .into_iter()
    .map(|a| format!("{a}:{}", pool.get(a).and_then(Value::as_i64).unwrap_or(0)))
    .collect::<Vec<_>>()
    .join(",");
    let shown = array(state, "last_shown")
        .into_iter()
        .map(|d| format!("{}:{}", string(&d, "die"), string(&d, "value")))
        .collect::<Vec<_>>()
        .join(",");
    let pending = pc
        .get("pending_attack")
        .filter(|v| !v.is_null())
        .map(|p| format!("{}:{}", string(p, "attacker_name"), string(p, "d20")))
        .unwrap_or_default();
    let glance = if state
        .get("scene")
        .and_then(|scene| scene.get("needs_glance"))
        .and_then(Value::as_bool)
        == Some(true)
    {
        "1"
    } else {
        "0"
    };
    let hot = if play_hot(state) { "1" } else { "0" };
    let combat = if truth(pc, "in_combat") { 1 } else { 0 };
    format!("{pending}|{glance}|{shown}|{pool_fp}|{hot}|{combat}")
}

fn rail_badge(id: &str, pulse: u32, pack_unread: usize) -> Option<El> {
    if id == "pack" && pack_unread > 0 {
        return Some(count_badge(
            pack_unread,
            format!("{pack_unread} unread in pack"),
        ));
    }
    if pulse == 0 {
        return None;
    }
    if pulse == 1 {
        return Some(
            el().size(8.0, 8.0)
                .radius(4.0)
                .fill(shell::color("#C6A15A"))
                .label("New on this page"),
        );
    }
    Some(count_badge(
        pulse as usize,
        format!("{pulse} new on this page"),
    ))
}

fn count_badge(n: usize, label: String) -> El {
    let shown = if n > 9 {
        "9+".to_string()
    } else {
        n.to_string()
    };
    col()
        .min_w(15.0)
        .h(15.0)
        .px(4.0)
        .radius(8.0)
        .fill(shell::color("#C6A15A"))
        .center()
        .child(
            text(shown)
                .font(TextStyle {
                    weight: 800.0,
                    size: 9.0,
                    ..TextStyle::new(9.0, 800.0)
                })
                .color(shell::color("#1a1206")),
        )
        .label(label)
}

fn rail_mark(id: &str) -> &'static rune::Icon {
    match id {
        "play" => &icons::RAIL_PLAY,
        "you" | "hero" => &icons::RAIL_YOU,
        "pack" => &icons::RAIL_PACK,
        "journal" => &icons::RAIL_JOURNAL,
        "hands" => &icons::RAIL_HANDS,
        "scene" => &icons::JOURNAL_LOCATIONS,
        "table" => &icons::RAIL_JOURNAL,
        _ => &icons::RAIL_PLAY,
    }
}

fn journal_mark(id: &str) -> &'static rune::Icon {
    match id {
        "scenario" => &icons::JOURNAL_SCENARIO,
        "locations" => &icons::JOURNAL_LOCATIONS,
        "evidence" => &icons::JOURNAL_EVIDENCE,
        "enemies" => &icons::JOURNAL_ENEMIES,
        "gear" => &icons::RAIL_PACK,
        _ => &icons::JOURNAL_HELP,
    }
}

fn journal_tabs(
    k: &Kit,
    pages: &[(String, String)],
    current: &str,
    state: &Value,
    codex: &Value,
) -> El {
    let mut line = row().w_full().gap(6.0).items_center();
    for (id, label) in pages {
        let page = id.clone();
        let on = id == current;
        let ink = if on {
            shell::color("#1a0a00")
        } else {
            shell::color("#7a6f62")
        };
        let count = journal_count(state, codex, id);
        let fresh = journal_fresh(codex, id);
        let mut tab = row()
            .h(44.0)
            .min_w(0.0)
            .grow(if on { 2.4 } else { 1.0 })
            .items_center()
            .justify_center()
            .gap(if on { 6.0 } else { 0.0 })
            .px(if on { 10.0 } else { 0.0 })
            .radius(4.0)
            .fill(if on {
                shell::color("#C6A15A")
            } else {
                shell::color("#243447")
            })
            .border(
                1.0,
                if on {
                    shell::color("#C6A15A")
                } else {
                    shell::color("#E8DCC8").alpha(0.10)
                },
            )
            .child(icon(journal_mark(id), 18.0).color(ink))
            .on_press(move |s: &mut Studio| s.set_desk_journal(&page))
            .key(format!("journal-tab-{id}"))
            .label(if fresh > 0 {
                format!("{label}, {fresh} new")
            } else {
                label.clone()
            })
            .help(if fresh > 0 {
                format!("{label} · {fresh} new")
            } else {
                label.clone()
            });
        if fresh > 0 {
            tab = tab.child(
                el().size(7.0, 7.0)
                    .radius(4.0)
                    .fill(if on {
                        shell::color("#1a0a00")
                    } else {
                        shell::color("#C6A15A")
                    })
                    .label(format!("{fresh} new")),
            );
        }
        if on {
            tab = tab.child(
                text(label.to_uppercase())
                    .font(TextStyle {
                        weight: 650.0,
                        size: 11.0,
                        tracking: 1.0,
                        ..k.ty.small
                    })
                    .color(ink),
            );
            if count > 0 {
                tab = tab.child(
                    text(count.to_string())
                        .font(TextStyle {
                            weight: 650.0,
                            size: 11.0,
                            ..k.ty.small
                        })
                        .color(shell::color("#1a0a00").alpha(0.75)),
                );
            }
        }
        line = line.child(tab);
    }
    line
}

fn journal_status_mark(status: &str) -> &'static str {
    match status {
        "new" => "New",
        "updated" => "Updated",
        _ => "",
    }
}

fn journal_fresh(codex: &Value, id: &str) -> usize {
    let key = match id {
        "scenario" | "locations" | "evidence" | "enemies" | "gear" => id,
        _ => return 0,
    };
    codex
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| !journal_status_mark(&string(row, "status")).is_empty())
                .count()
        })
        .unwrap_or(0)
}

fn journal_count(state: &Value, codex: &Value, id: &str) -> usize {
    match id {
        "scenario" => {
            let notes = codex
                .get("scenario")
                .and_then(Value::as_array)
                .map(|rows| rows.len())
                .unwrap_or_else(|| array(state, "journal").len());
            notes + array(state, "objectives").len()
        }
        "help" => {
            let help = state
                .get("system")
                .and_then(|system| system.get("help"))
                .cloned()
                .unwrap_or(Value::Null);
            array(&help, "play").len() + array(&help, "run").len()
        }
        _ => codex
            .get(id)
            .and_then(Value::as_array)
            .map(|rows| rows.len())
            .unwrap_or(0),
    }
}

fn page_text(row: &Value) -> String {
    let page = string(row, "page");
    if !page.is_empty() {
        return page;
    }
    row.get("meta")
        .map(|meta| {
            let text = string(meta, "text");
            if text.is_empty() {
                string(meta, "note")
            } else {
                text
            }
        })
        .unwrap_or_default()
}

fn shown_text(s: &Studio, row: &Value, full: &str) -> String {
    if s.desk_story == "log" || !s.desk_typed_primed {
        return full.to_string();
    }
    let key = entry_key(row);
    if s.desk_seen.iter().any(|seen| seen == &key) {
        return full.to_string();
    }
    if s.desk_type_key != key {
        return String::new();
    }
    let elapsed = typing_elapsed(s.desk_type_at);
    let (count, _) = typed_prefix(full, elapsed);
    full.chars().take(count).collect()
}

pub fn advance_typewriter(s: &mut Studio) -> bool {
    // The following paint uses this instant, so a slow frame cannot write the
    // spoken line before the narration has been on screen.
    begin_reveal_clock();
    if s.surface != crate::model::Surface::Desk || s.desk_story == "log" {
        return false;
    }
    let Some(state) = s.table_state.clone() else {
        return false;
    };
    let gm = s.desk_face == DeskFace::Gm;
    let all = visible_rows(&state, gm);
    let rows = narrative_beat(&state, &all);
    if !s.desk_typed_primed {
        s.desk_seen = rows.iter().map(entry_key).collect();
        s.desk_typed_primed = true;
        s.desk_type_key.clear();
        return false;
    }
    let next = rows.iter().find(|row| {
        let key = entry_key(row);
        let role = string(row, "role");
        !s.desk_seen.iter().any(|seen| seen == &key) && role != "player" && role != "user"
    });
    let Some(row) = next else {
        if !s.desk_type_key.is_empty() {
            s.desk_type_key.clear();
            return true;
        }
        return false;
    };
    let key = entry_key(row);
    if s.desk_type_key != key {
        s.desk_type_key = key;
        s.desk_type_at = Some(reveal_instant());
        return true;
    }
    let elapsed = typing_elapsed(s.desk_type_at);
    let total: u128 = reveal_texts(row).iter().map(|part| typed_ms(part)).sum();
    if elapsed >= total {
        s.desk_seen.push(s.desk_type_key.clone());
        s.desk_type_key.clear();
    }
    true
}

fn typed_ms(full: &str) -> u128 {
    typed_walk(full, u128::MAX).2
}

fn typed_prefix(full: &str, elapsed_ms: u128) -> (usize, bool) {
    let (count, done, _) = typed_walk(full, elapsed_ms);
    (count, done)
}

/// Characters written within `elapsed_ms`, whether that is all of them, and the time spent.
fn typed_walk(full: &str, elapsed_ms: u128) -> (usize, bool, u128) {
    if full.is_empty() {
        return (0, true, 0);
    }
    let chars: Vec<char> = full.chars().collect();
    let mut index = 0;
    let mut spent = 0u128;
    while index < chars.len() {
        let mut step = 1;
        if index + 1 < chars.len()
            && !chars[index].is_whitespace()
            && !chars[index + 1].is_whitespace()
            && !is_stop(chars[index])
        {
            step = 2;
        }
        let last = chars[(index + step - 1).min(chars.len() - 1)];
        index = (index + step).min(chars.len());
        let pause = if is_stop(last) {
            17 * 7
        } else if matches!(last, ',' | ';' | ':') {
            17 * 3
        } else {
            17
        };
        spent += pause;
        if spent > elapsed_ms {
            return (index, false, spent);
        }
    }
    (chars.len(), true, spent)
}

fn is_stop(ch: char) -> bool {
    matches!(ch, '.' | '!' | '?' | '…')
}

fn entry_key(row: &Value) -> String {
    format!(
        "{}:{}:{}:{}",
        string(row, "role"),
        string(row, "text").chars().take(64).collect::<String>(),
        page_text(row).chars().take(48).collect::<String>(),
        row.get("meta")
            .map(|meta| string(meta, "kind"))
            .unwrap_or_default()
    )
}

fn visible_rows(state: &Value, gm: bool) -> Vec<Value> {
    array(state, "transcript")
        .into_iter()
        .filter(|row| {
            let role = string(row, "role");
            let body = string(row, "text");
            shown_line(&role, body.trim(), gm) || !page_text(row).is_empty()
        })
        .collect()
}

fn narrative_beat(state: &Value, entries: &[Value]) -> Vec<Value> {
    enedi_core::story_beat::beat(case_closed(state), entries)
}

/// Whether the last omen has its own line in the story. An omen is one blow, and
/// a second card for it reads as a second one.
fn omen_in_story(state: &Value, entries: &[Value]) -> bool {
    let last = &state["last_omen"];
    let told = entries
        .iter()
        .rev()
        .find(|row| row["meta"]["kind"] == "omen");
    told.is_some_and(|row| {
        ["d20", "name"]
            .iter()
            .all(|key| row["meta"][*key] == last[*key])
    })
}

fn case_closed(state: &Value) -> bool {
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    if truth(&pc, "dead") || string(state, "status") == "lost" {
        return true;
    }
    let quorum = state.get("quorum").cloned().unwrap_or(Value::Null);
    truth(&quorum, "locked") || truth(&quorum, "failed")
}

fn letter_plate(k: &Kit, title: &str, body: &str) -> El {
    let mut plate = col()
        .w_full()
        .gap(8.0)
        .padding(16.0)
        .radius(4.0)
        .fill(shell::color("#2a241c"))
        .border_sides([1.0, 1.0, 1.0, 3.0], shell::color("#C6A15A").alpha(0.7))
        .child(
            text(title.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 11.0,
                    tracking: 1.4,
                    ..k.ty.small
                })
                .color(shell::color("#C6A15A")),
        );
    for para in paras(body) {
        plate = plate.child(
            text(para)
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(shell::color("#e8dcc6"))
                .wrap(),
        );
    }
    plate
}

fn wait_pill_text(s: &Studio) -> Option<String> {
    let state = s.table_state.as_ref()?;
    let Some((path, body)) = crate::table::pending_action() else {
        return truth(state, "turn_pending").then(|| "The table is resolving a turn…".to_string());
    };
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let line = wait_line(&system, state, &path, &body);
    if !line.is_empty() {
        return Some(line);
    }
    // A table with a model and no words of its own still says why it waits.
    stops_turn(s).then(|| "The GM is answering…".to_string())
}

pub fn wait_line(system: &Value, state: &Value, path: &str, body: &str) -> String {
    let key = wait_key(state, path, body);
    let pack = system.get("wait");
    if let Some(text) = pack.and_then(|pack| pack.get(&key)).and_then(Value::as_str) {
        let text = text.trim();
        if !text.is_empty() {
            return text.to_string();
        }
    }
    if key == "action" {
        return "Resolving action…".into();
    }
    if key != "idle" {
        if let Some(text) = pack
            .and_then(|pack| pack.get("idle"))
            .and_then(Value::as_str)
        {
            let text = text.trim();
            if !text.is_empty() {
                return text.to_string();
            }
        }
    }
    String::new()
}

fn wait_key(state: &Value, path: &str, body: &str) -> String {
    let parsed: Value = serde_json::from_str(body).unwrap_or(Value::Null);
    match path {
        "/api/look" | "/api/glance" | "/api/study" => "look".into(),
        "/api/recall" => "examine".into(),
        "/api/move" => "move".into(),
        "/api/take" => "take".into(),
        "/api/examine" | "/api/read" => "examine".into(),
        "/api/react" => "react".into(),
        "/api/resolve" => "resolve".into(),
        "/api/cure" => "cure".into(),
        "/api/use" => "use".into(),
        "/api/round" => {
            let prior = last_player_text(state);
            let key = wait_key_from_text(&prior);
            if key.is_empty() { "scene".into() } else { key }
        }
        "/api/turn" => {
            let said = string(&parsed, "text");
            let key = wait_key_from_text(&said);
            if key.is_empty() { "idle".into() } else { key }
        }
        "/api/act" => {
            let kind = string(&parsed, "type");
            match kind.as_str() {
                "attack" | "strike" => "strike".into(),
                "check" => "scene".into(),
                "kernel_action" => "action".into(),
                _ => "idle".into(),
            }
        }
        _ => "idle".into(),
    }
}

#[test]
fn authored_desk_uses_kernel_ids_and_optional_target() {
    let state = serde_json::json!({
        "system": {"pool": true, "rail": {"play": "Play", "hands": "Hands"},
                   "layout": {"player": {
                       "play": ["improvised", "reactions", "authored_resources", "authored_actions"],
                       "off": ["actions"]
                   }}},
        "pc": {"dice_chosen": false},
        "scene": {"needs_glance": true},
        "authored": {
            "resources": [{"id": "stamina", "label": "Stamina", "current": 3, "maximum": 5}],
            "actions": [
                {"id": "rest", "label": "Rest", "cost": {}, "target": "self",
                 "targets": [], "blocked": ""},
                {"id": "push", "label": "Push", "cost": {"stamina": 2}, "target": "actor",
                 "targets": [{"id": "foe-1", "name": "Guard", "kind": "enemy"}], "blocked": ""},
                {"id": "taunt", "label": "Taunt", "cost": {}, "target": "actor",
                 "targets": [], "blocked": "No available target"}
            ]
        }
    });
    let panel = authored_panel(&state).unwrap();
    let resources = array(panel, "resources");
    let actions = array(panel, "actions");
    assert!(!creation_open(&state));
    assert!(authored_panel(&serde_json::json!({"authored": null})).is_none());
    assert_eq!(authored_cost(&actions[0], &resources), "");
    assert_eq!(authored_cost(&actions[1], &resources), "2 Stamina");
    let rest = authored_request(&string(&actions[0], "id"), None);
    assert_eq!(
        rest,
        serde_json::json!({"type": "kernel_action", "action": "rest"})
    );
    let push = authored_request(
        &string(&actions[1], "id"),
        actions[1].pointer("/targets/0/id").and_then(Value::as_str),
    );
    assert_eq!(
        push,
        serde_json::json!({"type": "kernel_action", "action": "push", "target": "foe-1"})
    );
    assert_eq!(
        wait_line(&Value::Null, &state, "/api/act", &rest.to_string()),
        "Resolving action…"
    );

    let mut studio = Studio::sample();
    studio.surface = crate::model::Surface::Desk;
    studio.desk_face = DeskFace::Player;
    studio.table_state = Some(state);
    let mut rt = rune::Runtime::new(studio, crate::view, (1200.0, 760.0), rune::Env::default());
    rt.frame(0.0);
    for key in [
        "authored-resource-stamina",
        "authored-send-rest-",
        "authored-send-push-foe-1",
        "authored-action-taunt",
    ] {
        assert!(rt.find(key).is_some(), "missing {key}");
    }
    for key in [
        "authored-send-taunt-",
        "block-actions",
        "block-reactions",
        "block-improvised",
        "desk-look",
    ] {
        assert!(rt.find(key).is_none(), "unexpected {key}");
    }
}

#[test]
fn a_player_writes_an_answer_reads_the_piles_and_aims_at_someone() {
    let state = serde_json::json!({
        "seated": true,
        "system": {"rail": {"play": "Play"}, "layout": {"player": {"play": ["authored_actions"]}}},
        "pc": {"id": "ada", "name": "Ada"},
        "authored": {
            "journey": {"place": {"id": "quay", "name": "The quay"}, "statuses": ["Soaked"],
                        "items": [{"id": "1", "label": "Boat hook", "worn": true}],
                        "foes": [{"id": "eel", "name": "Eel", "down": true, "health": null}]},
            "zones": [{"id": "wall", "label": "The wall", "count": 1,
                       "cards": [{"id": "made-1", "label": "It turns", "cites": ["A torn map"]}]}],
            "actions": [
                {"id": "answer-9-write", "label": "What do you say?", "target": "self",
                 "targets": [], "blocked": "", "cost": {}, "write": 12},
                {"id": "shove", "label": "Shove", "target": "other", "cost": {}, "blocked": "",
                 "targets": [{"id": "bo", "name": "Bo"}]}
            ]
        }
    });
    assert_eq!(
        authored_pile(&state["authored"]["zones"][0]),
        "The wall: It turns (backed by A torn map)"
    );
    let mut studio = Studio::sample();
    studio.surface = crate::model::Surface::Desk;
    studio.desk_face = DeskFace::Player;
    studio.table_state = Some(state);
    let mut rt = rune::Runtime::new(studio, crate::view, (1200.0, 760.0), rune::Env::default());
    rt.frame(0.0);
    let words = "@authored-words:answer-9-write";
    for key in [
        "authored-journey",
        "authored-send-shove-bo",
        &format!("{words}-box"),
    ] {
        assert!(rt.find(key).is_some(), "missing {key}");
    }
    let (x, y) = rt.find(&format!("{words}-box")).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    for ch in "It holds".chars() {
        rt.key(rune::KeyEvent {
            key: rune::Key::Text(ch.to_string()),
            mods: rune::Mods::default(),
        });
    }
    rt.frame(0.1);
    assert_eq!(rt.state.drafts[words].text, "It holds");
}

#[test]
fn a_refused_frame_move_is_disabled_with_the_reason_from_the_rules() {
    let desk = |blocked: bool| {
        let offer = |id: &str, op: &str| {
            serde_json::json!({"id": id, "op": op, "blocked": blocked, "targets": ["w1"],
                               "reason": blocked.then_some("Ada already acted this Pulse")})
        };
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.desk_face = DeskFace::Player;
        studio.table_state = Some(serde_json::json!({
            "seated": true,
            "system": {"id": "quorum", "family": "quorum", "quorum": true},
            "pc": {"id": "ada", "name": "Ada"},
            "present": [],
            "quorum": {
                "frame": [{"id": "w1", "text": "Carrier holds", "cites": ["L1"]}],
                "cache_remaining": 2,
                "offers": [offer("finish", "seal_frame"), offer("dig", "reveal_fact"),
                           offer("hold", "wait"), offer("doubt", "open_challenge")]
            }
        }));
        studio
    };
    let words = |blocked| {
        let studio = desk(blocked);
        let k = crate::shell::theme();
        let state = studio.table_state.clone().unwrap();
        let shown = quorum_refusal(&state["quorum"], "seal_frame");
        let _ = quorum_actions(&k, &state, &state["quorum"]);
        shown
    };
    assert_eq!(words(true).as_deref(), Some("Ada already acted this Pulse"));
    assert_eq!(words(false), None);
}

#[test]
fn a_waiting_roll_offers_continue_to_the_rolling_seat_only() {
    let desk = |mine: bool| {
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.desk_face = DeskFace::Player;
        studio.table_state = Some(serde_json::json!({
            "seated": true,
            "pc": {"id": "pc", "name": "Elspeth"},
            "present": [],
            "waiting": "Waiting for the roll",
            "roll_continue": mine,
        }));
        let mut rt = rune::Runtime::new(studio, crate::view, (1200.0, 760.0), rune::Env::default());
        rt.frame(0.0);
        rt
    };
    let rolling = desk(true);
    let (x, y) = rolling.find("roll-continue").unwrap();
    assert!((x - 600.0).abs() < 1.0, "{x}");
    assert!((y - 380.0).abs() < 100.0, "{y}");
    assert!(rolling.find("roll-wait").is_none(), "not on the panel too");
    let watching = desk(false);
    assert!(watching.find("roll-wait").is_some());
    assert!(watching.find("roll-continue").is_none());
}

#[test]
fn only_a_seat_that_may_stop_the_gm_is_offered_the_button() {
    let desk = |may: bool, pending: bool| {
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.desk_face = DeskFace::Player;
        studio.table_state = Some(serde_json::json!({
            "seated": true,
            "pc": {"id": "pc", "name": "Elspeth"},
            "present": [],
            "turn_pending": pending,
            "can_stop_turn": may,
        }));
        let mut rt = rune::Runtime::new(studio, crate::view, (1200.0, 760.0), rune::Env::default());
        rt.frame(0.0);
        rt.find("stop-turn").is_some()
    };
    assert!(desk(true, true));
    assert!(!desk(false, true), "another player's line");
    assert!(!desk(true, false), "nothing to stop");
}

#[test]
fn board_can_bind_a_runnable_authored_ruleset_in_the_draft() {
    let mut studio = Studio::sample();
    studio.open_scenario_board("ember-hollow");
    studio.edit_scenario();
    let mut runnable = studio.books[0].clone();
    runnable.id = "authored-trial".into();
    runnable.name = "Authored trial".into();
    runnable.built_in = false;
    runnable.runs = true;
    runnable.runtime_status = "declarative".into();
    let mut reference = runnable.clone();
    reference.id = "reference-trial".into();
    reference.runs = false;
    reference.runtime_status = "book_only".into();
    studio.books.clear();
    studio.books.extend([reference, runnable]);
    let mut rt = rune::Runtime::new(studio, crate::view, (1200.0, 1000.0), rune::Env::default());
    rt.frame(0.0);
    for key in ["pick-scenario-ruleset-trigger", "option0"] {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(rt.state.open_scenario().unwrap().ruleset, "authored-trial");
    assert!(rt.state.dirty);
}

fn last_player_text(state: &Value) -> String {
    for row in array(state, "transcript").into_iter().rev() {
        if string(&row, "role") == "player" {
            let text = string(&row, "text");
            if !text.trim().is_empty() {
                return text;
            }
        }
    }
    String::new()
}

fn wait_key_from_text(text: &str) -> String {
    let t = text.to_lowercase();
    let has = |words: &[&str]| {
        words.iter().any(|word| {
            t.split(|c: char| !c.is_alphanumeric())
                .any(|part| part == *word)
        })
    };
    if has(&["snatch", "steal", "filch", "swipe"]) {
        return "steal".into();
    }
    if has(&["glance", "search", "inspect", "peer", "scan", "look"]) || t.contains("look around") {
        return "look".into();
    }
    if has(&["read", "letter", "chart", "open", "pry", "examine"]) {
        return "examine".into();
    }
    if has(&[
        "ask", "talk", "speak", "tell", "convince", "persuade", "please", "say",
    ]) {
        return "talk".into();
    }
    if has(&[
        "attack", "hit", "strike", "slash", "stab", "punch", "fight", "swing", "fist",
    ]) {
        return "strike".into();
    }
    if has(&["ready", "equip", "draw", "stow", "grip"]) {
        return "equip".into();
    }
    if has(&["cure", "omen", "heal", "mend"]) {
        return "cure".into();
    }
    if has(&["wait", "listen", "hear"]) {
        return "listen".into();
    }
    if has(&["take", "grab", "get", "loot"]) || t.contains("pick up") {
        return "take".into();
    }
    if has(&[
        "move", "go", "walk", "head", "leave", "enter", "approach", "toward", "towards",
        "causeway", "square", "inn", "dock", "street", "alley",
    ]) || t.contains("to the")
    {
        return "move".into();
    }
    String::new()
}

fn shown_line(role: &str, body: &str, gm_face: bool) -> bool {
    match role {
        "player" | "user" | "gm" | "npc" => true,
        "system" => {
            !(body.starts_with("Campaign ")
                || body.starts_with("Kept the example")
                || body.starts_with("A new game begins")
                || body.starts_with("Launched "))
        }
        _ => gm_face,
    }
}

fn transcript(s: &Studio, k: &Kit) -> El {
    let Some(state) = s.table_state.as_ref() else {
        return shell::prose(k, "Opening the table.");
    };
    let gm = s.desk_face == DeskFace::Gm;
    let log = s.desk_story == "log";
    let present = array(state, "present")
        .into_iter()
        .map(|person| string(&person, "name"))
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>();
    let all = visible_rows(state, gm);
    let rows = if log {
        all.clone()
    } else {
        narrative_beat(state, &all)
    };
    let started = all.iter().any(|row| {
        let role = string(row, "role");
        role == "player" || is_told(row)
    });
    let mut lines = col().w_full().max_w(608.0).gap(18.0);
    let mut shown = false;
    if log || !started {
        let intro = string(state, "intro");
        if !intro.is_empty() {
            shown = true;
            lines = lines.child(narrative_block(k, &intro, true));
        }
    }
    if !log {
        if let Some(call) = state.get("callout").filter(|value| !value.is_null()) {
            let item = string(call, "item");
            if !item.is_empty() {
                shown = true;
                lines = lines.child(effect_card(k, call));
            }
        }
        // A closed case is the ending, not another blow. The last omen stays in
        // the log; it does not keep sitting on the victory screen. One that is
        // written in the story is shown there, with the line that told it.
        if campaign_ending(state).is_none()
            && !omen_in_story(state, &all)
            && let Some(omen) = state.get("last_omen").filter(|value| value.is_object())
        {
            let face = omen.get("d20").and_then(Value::as_i64).unwrap_or(0);
            if face > 0 {
                shown = true;
                let name = string(omen, "name");
                let tier = string(omen, "tier");
                let title = if name.is_empty() {
                    "Omen".into()
                } else if tier.is_empty() {
                    name
                } else {
                    format!("{name} · {tier}")
                };
                let line = {
                    let written = string(omen, "line");
                    if written.is_empty() {
                        string(omen, "does")
                    } else {
                        written
                    }
                };
                let label = die_kind_label(&die_kinds_wire(Some(state)), DieChrome::Omen);
                lines = lines.child(center_across(result_card(
                    k,
                    &title,
                    &label,
                    &line,
                    face,
                    DieChrome::Omen,
                    &die_kinds_wire(Some(state)),
                )));
            }
        }
    }
    for (index, row) in rows.iter().enumerate() {
        let body = shell::reflow(string(row, "text").trim());
        let body = body.as_str();
        if body.is_empty() && page_text(row).is_empty() {
            continue;
        }
        if !log && body == open_theater_band(s) {
            continue;
        }
        if log {
            shown = true;
            lines = lines.child(log_line(k, row, body));
            continue;
        }
        let reveal = reveal_of(s, row);
        if reveal == Reveal::Pending {
            continue;
        }
        shown = true;
        let turn = story_turn(s, k, row, body, &present, reveal);
        lines = lines.child(if matches!(reveal, Reveal::Left(_)) {
            turn.on_press(finish_typing)
                .help("Show the whole line")
                .key("desk-typing")
        } else {
            turn.key(format!("desk-turn-{index}"))
        });
    }
    if !shown {
        return col().w_full();
    }
    lines
}

fn log_line(k: &Kit, row: &Value, body: &str) -> El {
    let role = string(row, "role").to_uppercase();
    let mut block = col().w_full().gap(4.0).child(kicker_line(k, &role));
    if !body.is_empty() {
        block = block.child(shell::prose(k, body));
    }
    let page = page_text(row);
    // meta.text is the same sentence already shown. Printing it again doubled
    // the skiffman's answer in the log.
    if !page.is_empty() && page.trim() != body.trim() {
        block = block.child(shell::prose(k, &page));
    }
    block
}

fn story_turn(
    s: &Studio,
    k: &Kit,
    row: &Value,
    body: &str,
    present: &[String],
    mut reveal: Reveal,
) -> El {
    let role = string(row, "role");
    let kind = row
        .get("meta")
        .and_then(|meta| meta.get("kind"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let d20 = row
        .get("meta")
        .and_then(|meta| meta.get("d20"))
        .and_then(Value::as_i64);
    let mut turn = col().w_full().gap(10.0);
    if let Some(face) = d20 {
        let meta = row.get("meta").cloned().unwrap_or(Value::Null);
        let chrome = if kind == "omen" {
            DieChrome::Omen
        } else {
            die_chrome_of(&meta)
        };
        let outcome = string(&meta, "outcome");
        let title = {
            let action = string(&meta, "name");
            let tier = string(&meta, "tier");
            if !action.is_empty() && kind == "omen" && !tier.is_empty() {
                format!("{action} · {tier}")
            } else if !action.is_empty() {
                action
            } else if chrome == DieChrome::Omen {
                "Red Die".into()
            } else if kind == "strike" {
                "Bare fist".into()
            } else if kind == "enemy_attack" && !string(&meta, "attacker_name").is_empty() {
                string(&meta, "attacker_name")
            } else if outcome.is_empty() {
                "Check".into()
            } else {
                outcome.clone()
            }
        };
        let kinds = die_kinds_wire(s.table_state.as_ref());
        let label = match chrome {
            DieChrome::Player if !outcome.is_empty() => outcome,
            _ => die_kind_label(&kinds, chrome),
        };
        let effect = if kind == "omen" {
            shown_text(s, row, body)
        } else {
            String::new()
        };
        let card = result_card(k, &title, &label, &effect, face, chrome, &kinds);
        turn = turn.child(center_across(card));
    }
    if role == "player" || role == "user" {
        let (who, art) = player_identity(s, row);
        return turn.child(speech_bubble(k, &who, body, true, art));
    }
    // A quote was peeled into role=npc. Narration stored the same way
    // (a plea, a knife grab) is prose, not the NPC speaking.
    if role == "npc" {
        let quoted = body.contains('"') || body.contains('“');
        let Some(spoken) = reveal.take(body) else {
            return turn;
        };
        if !quoted {
            return turn.child(narrative_block(k, &spoken, false));
        }
        let who = string(row, "who");
        let who = if who.is_empty() {
            present.first().cloned().unwrap_or_else(|| "Someone".into())
        } else {
            who
        };
        return turn.child(speech_bubble(k, &who, &spoken, false, None));
    }
    let page = page_text(row);
    if role == "gm" && (kind == "read" || kind == "clock") {
        if kind == "read" && !page.is_empty() {
            let title = {
                let named = string(row, "page_name");
                if !named.is_empty() {
                    named
                } else {
                    row.get("meta")
                        .map(|meta| string(meta, "name"))
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| "Document".into())
                }
            };
            turn = turn.child(letter_plate(k, &title, &page).key("letter-plate"));
        }
        if let Some(shown) = reveal.take(body).filter(|shown| !shown.is_empty()) {
            turn = turn.child(narrative_block(k, &shown, false));
        }
        return turn;
    }
    if kind == "omen" {
        return turn;
    }
    if role == "system" {
        return match reveal.take(body) {
            Some(shown) => turn.child(engine_line(k, &shown)),
            None => turn,
        };
    }
    // Each piece starts once the one above it has finished writing.
    let mut said = 0;
    for (voice, line) in turn_parts(row, body, present) {
        let Some(shown) = reveal.take(&line) else {
            break;
        };
        if shown.is_empty() {
            continue;
        }
        turn = match voice {
            Voice::Engine => turn.child(engine_line(k, &shown)),
            Voice::Narrator => turn.child(narrative_block(k, &shown, false)),
            Voice::Speaker(who) => {
                said += 1;
                turn.child(
                    speech_bubble(k, &who, &shown, false, None).key(format!("said-{}", said - 1)),
                )
            }
        };
    }
    turn
}

/// Who writes one piece of a GM turn.
enum Voice {
    Engine,
    Narrator,
    Speaker(String),
}

/// The authored engine line shown above a turn, when it says something the body does not.
fn engine_beat(row: &Value, body: &str) -> Option<String> {
    let beat = row
        .get("meta")
        .and_then(|meta| meta.get("line"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    (!beat.is_empty() && beat != body).then_some(beat)
}

/// A GM turn in writing order: engine beat, narration, quotes lifted from it, then the
/// server's dialogue bubbles.
fn turn_parts(row: &Value, body: &str, present: &[String]) -> Vec<(Voice, String)> {
    let mut parts = Vec::new();
    if let Some(beat) = engine_beat(row, body) {
        parts.push((Voice::Engine, beat));
    }
    let (prose, said) = lift_speech(body, present);
    parts.push((Voice::Narrator, prose));
    parts.extend(
        said.into_iter()
            .map(|(who, line)| (Voice::Speaker(who), line)),
    );
    for bubble in row
        .get("bubbles")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let line = string(bubble, "text");
        if line.is_empty() {
            continue;
        }
        let who = string(bubble, "who");
        let who = if who.is_empty() {
            present.first().cloned().unwrap_or_else(|| "Someone".into())
        } else {
            who
        };
        parts.push((Voice::Speaker(who), line));
    }
    parts
}

/// Every text the typewriter writes for one entry, in order.
fn reveal_texts(row: &Value) -> Vec<String> {
    let body = shell::reflow(string(row, "text").trim());
    let role = string(row, "role");
    let kind = row
        .get("meta")
        .map(|meta| string(meta, "kind"))
        .unwrap_or_default();
    if role == "player" || role == "user" {
        return Vec::new();
    }
    if role == "npc"
        || role == "system"
        || kind == "omen"
        || (role == "gm" && (kind == "read" || kind == "clock"))
    {
        return vec![body];
    }
    turn_parts(row, &body, &[])
        .into_iter()
        .map(|(_, line)| line)
        .collect()
}

/// How much of one entry the typewriter has written.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reveal {
    /// Written in full: seen, the log, or the player's own line.
    All,
    /// Waits for an earlier entry to finish.
    Pending,
    /// Writing now, with this many milliseconds still to spend down the entry.
    Left(u128),
}

impl Reveal {
    /// The next piece as far as it is written; `None` while it has not started.
    fn take(&mut self, full: &str) -> Option<String> {
        match *self {
            Reveal::All => Some(full.to_string()),
            Reveal::Pending => None,
            Reveal::Left(left) => {
                let (count, done) = typed_prefix(full, left);
                if done {
                    *self = Reveal::Left(left.saturating_sub(typed_ms(full)));
                    return Some(full.to_string());
                }
                *self = Reveal::Pending;
                (count > 0).then(|| full.chars().take(count).collect())
            }
        }
    }
}

fn reveal_of(s: &Studio, row: &Value) -> Reveal {
    let role = string(row, "role");
    if s.desk_story == "log" || !s.desk_typed_primed || role == "player" || role == "user" {
        return Reveal::All;
    }
    let key = entry_key(row);
    if s.desk_seen.iter().any(|seen| seen == &key) {
        return Reveal::All;
    }
    if s.desk_type_key != key {
        return Reveal::Pending;
    }
    Reveal::Left(typing_elapsed(s.desk_type_at))
}

/// A press on the entry being written shows all of it.
fn finish_typing(s: &mut Studio) {
    if !s.desk_type_key.is_empty() {
        let key = std::mem::take(&mut s.desk_type_key);
        s.desk_seen.push(key);
    }
}

/// The seated character speaking a player line, and their portrait if there is one.
fn player_identity(s: &Studio, row: &Value) -> (String, Option<rune::Pixels>) {
    let state = s.table_state.as_ref().cloned().unwrap_or(Value::Null);
    let seat = string(row, "seat");
    let pc = state.get("pc").cloned().unwrap_or(Value::Null);
    let person = array(&state, "party")
        .into_iter()
        .find(|member| !seat.is_empty() && string(member, "id") == seat)
        .or_else(|| {
            (seat.is_empty() || string(&pc, "id") == seat || string(&pc, "id").is_empty())
                .then_some(pc)
        })
        .unwrap_or(Value::Null);
    let mut who = string(row, "who");
    if who.is_empty() {
        who = string(&person, "name");
    }
    if who.is_empty() {
        who = "You".into();
    }
    (who, portrait_art(s, &string(&person, "portrait")))
}

fn lift_speech(text: &str, present: &[String]) -> (String, Vec<(String, String)>) {
    let mut prose = String::new();
    let mut said = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(['"', '“']) {
        prose.push_str(&rest[..start]);
        let after = &rest[start
            + rest[start..]
                .chars()
                .next()
                .map(|c| c.len_utf8())
                .unwrap_or(1)..];
        let end = after.find(['"', '”']).unwrap_or(after.len());
        let line = after[..end].trim();
        if !line.is_empty() {
            let who = speaker_before(&prose, present);
            said.push((who, line.to_string()));
        }
        let step = after[end..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(0);
        rest = &after[end + step..];
    }
    prose.push_str(rest);
    let prose = prose.split_whitespace().collect::<Vec<_>>().join(" ");
    (prose, said)
}

fn speaker_before(before: &str, present: &[String]) -> String {
    let lower = before.to_lowercase();
    for name in present {
        if lower.contains(&name.to_lowercase()) {
            return name.clone();
        }
    }
    let mut name = Vec::new();
    for word in before.split_whitespace().rev() {
        let clean = word.trim_matches(|c: char| !c.is_alphabetic());
        if clean.len() < 2 {
            continue;
        }
        let head = clean.chars().next().unwrap_or(' ');
        let skip = matches!(
            clean,
            "The" | "He" | "She" | "It" | "His" | "Her" | "And" | "But" | "You"
        );
        if head.is_uppercase() && !skip {
            name.insert(0, clean.to_string());
            if name.len() == 2 {
                break;
            }
        } else if !name.is_empty() {
            break;
        }
    }
    if name.is_empty() {
        "Someone".into()
    } else {
        name.join(" ")
    }
}

fn narrative_block(k: &Kit, body: &str, intro: bool) -> El {
    let mut block = col().w_full().gap(10.0);
    let body = shell::reflow(body);
    for para in body
        .split("\n\n")
        .map(str::trim)
        .filter(|para| !para.is_empty())
    {
        block = block.child(
            text(para.to_owned())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 17.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(if intro {
                    shell::color("#C4B7A4")
                } else {
                    shell::cream()
                })
                .wrap(),
        );
    }
    block
}

fn speech_bubble(k: &Kit, who: &str, line: &str, mine: bool, art: Option<rune::Pixels>) -> El {
    let mark = col()
        .size(40.0, 52.0)
        .radius(6.0)
        .clip_soft(0.0)
        .fill(shell::color("#2c2116"))
        .border(
            1.0,
            if mine {
                shell::color("#E8DCC8").alpha(0.32)
            } else {
                shell::color("#C6A15A")
            },
        );
    let mark = if let Some(pixels) = art {
        mark.pixels_fit(&pixels, SurfaceFit::Fill)
    } else {
        mark.center().child(
            text(initials(who))
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(if mine {
                    shell::color("#C4B7A4")
                } else {
                    shell::color("#C6A15A")
                }),
        )
    };
    let copy = col()
        .gap(2.0)
        .child(
            text(who.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 11.0,
                    ..k.ty.small
                })
                .color(if mine {
                    shell::color("#C4B7A4")
                } else {
                    shell::color("#C6A15A")
                }),
        )
        .child(
            text(line.to_owned())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(shell::cream())
                .wrap()
                .w_full()
                .min_w(0.0)
                .align(if mine { Align::End } else { Align::Start }),
        );
    // The player's line mirrors an NPC's: same tile and label, on the right.
    if mine {
        return row()
            .w_full()
            .min_w(0.0)
            .gap(10.0)
            .items_start()
            .child(copy.grow(1.0).min_w(0.0).items_end().key("speech-copy"))
            .child(mark.key("speech-mark"));
    }
    row()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .items_start()
        .child(mark.key("speech-mark"))
        .child(copy.grow(1.0).min_w(0.0).key("speech-copy"))
}

fn engine_line(k: &Kit, body: &str) -> El {
    text(body.to_owned())
        .font(TextStyle {
            family: Family::Named("IM FELL English"),
            size: 16.0,
            weight: 400.0,
            ..k.ty.body
        })
        .color(shell::color("#e7d3b0"))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn omen_type(k: &Kit, size: f32) -> TextStyle {
    // Match the phone's blackletter omens (Unifraktur), not a fat peach serif.
    TextStyle {
        family: Family::Named("UnifrakturMaguntia"),
        size,
        weight: 400.0,
        ..k.ty.body
    }
}

fn effect_card(k: &Kit, call: &Value) -> El {
    let lost = string(call, "kind") == "lost";
    let item = string(call, "item");
    let by = string(call, "by");
    let verb = if lost {
        if by.is_empty() { "Lost" } else { "Given" }
    } else if by.is_empty() {
        "Found"
    } else {
        "Received"
    };
    let mut card = col()
        .items_center()
        .gap(2.0)
        .padding(12.0)
        .radius(8.0)
        .fill(if lost {
            shell::color("#8d342c").alpha(0.18)
        } else {
            shell::color("#C6A15A").alpha(0.12)
        })
        .border(
            1.0,
            if lost {
                shell::color("#e7a29b").alpha(0.4)
            } else {
                shell::color("#C6A15A").alpha(0.4)
            },
        )
        .child(kicker_line(k, &verb.to_uppercase()))
        .child(display(k, &item, 18.0));
    if !by.is_empty() {
        card = card.child(shell::prose(
            k,
            &format!("{} {by}", if lost { "to" } else { "from" }),
        ));
    }
    card
}

fn center_across(child: El) -> El {
    col().w_full().items_center().child(child)
}

fn result_card(
    k: &Kit,
    title: &str,
    label: &str,
    body: &str,
    face: i64,
    chrome: DieChrome,
    kinds: &Value,
) -> El {
    let look = die_look(kinds, chrome);
    let omen = chrome == DieChrome::Omen;
    // Die-face ink is for the plate (dark on red). Card titles sit on a dark field —
    // omens need pale ink + blackletter; player checks need cream, not die-face black.
    let title_ink = if omen {
        shell::color("#f0c8c4")
    } else if chrome == DieChrome::Player {
        shell::cream()
    } else {
        look.ink
    };
    let title_font = if omen {
        omen_type(k, 20.0)
    } else {
        TextStyle {
            family: Family::Named("IM FELL English"),
            size: 18.0,
            weight: 400.0,
            ..k.ty.body
        }
    };
    let effect = if body.is_empty() {
        None
    } else {
        let mut line = text(body.to_owned())
            .font(if omen {
                omen_type(k, 16.0)
            } else {
                TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 16.0,
                    weight: 400.0,
                    ..k.ty.body
                }
            })
            .color(if omen {
                shell::color("#e7a29b")
            } else {
                shell::cream()
            })
            .align(Align::Center)
            .wrap();
        // Omen copy is a centered block under the die. A full-width line sits
        // on the left of a wider column; capping it lets the card center it.
        line = if omen {
            line.max_w(360.0)
        } else {
            line.w_full().max_w(440.0)
        };
        Some(line)
    };
    let mut card = col().gap(10.0).w(420.0).max_w(420.0);
    card = card
        .padding(16.0)
        .radius(10.0)
        .fill(if omen {
            shell::color("#2a1410")
        } else {
            shell::color("#1a1208")
        })
        .border(
            1.0,
            if omen {
                shell::color("#c44a3a").alpha(0.75)
            } else {
                look.rim
            },
        )
        .items_center()
        .child(
            text(title.to_owned())
                .font(title_font)
                .color(title_ink)
                .align(Align::Center)
                .wrap()
                .w_full(),
        )
        .child(
            text(label.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 11.0,
                    tracking: 1.2,
                    ..k.ty.small
                })
                .color(shell::color("#C6A15A"))
                .align(Align::Center)
                .w_full(),
        );
    // The die and the effect share one center. The effect sits under the face,
    // inside the card, instead of a full-width line hanging off the left.
    card = card.child(d20_plate(k, face, chrome, kinds, None, 0));
    if let Some(effect) = effect {
        card = card.child(effect);
    }
    card
}

/// Desk chrome for the reading face — player gold, enemy black/red, boss black/gold, omen red.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DieChrome {
    Player,
    Enemy,
    Boss,
    Omen,
}

fn die_chrome_key(chrome: DieChrome) -> &'static str {
    match chrome {
        DieChrome::Player => "player",
        DieChrome::Enemy => "enemy",
        DieChrome::Boss => "boss",
        DieChrome::Omen => "omen",
    }
}

fn die_chrome_of(result: &Value) -> DieChrome {
    let die = string(result, "die").to_lowercase();
    let tier = string(result, "tier").to_lowercase();
    if die == "red" || die == "omen" {
        return DieChrome::Omen;
    }
    if die == "boss" || tier == "boss" {
        return DieChrome::Boss;
    }
    if die == "enemy"
        || truth(result, "enemy")
        || truth(result, "incoming")
        || string(result, "kind") == "enemy_attack"
    {
        return DieChrome::Enemy;
    }
    DieChrome::Player
}

fn die_kinds_wire(state: Option<&Value>) -> Value {
    state
        .and_then(|value| value.pointer("/system/rules/die_kinds"))
        .cloned()
        .unwrap_or(Value::Null)
}

fn die_kind_label(kinds: &Value, chrome: DieChrome) -> String {
    let key = die_chrome_key(chrome);
    kinds
        .get(key)
        .and_then(|row| row.get("label"))
        .and_then(Value::as_str)
        .filter(|label| !label.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| match chrome {
            DieChrome::Player => "Action Die".into(),
            DieChrome::Enemy => "Enemy Die".into(),
            DieChrome::Boss => "Boss Die".into(),
            DieChrome::Omen => "Red Die".into(),
        })
}

struct DieLook {
    fill: rune::Color,
    rim: rune::Color,
    ink: rune::Color,
    rim_width: f32,
    sides: usize,
    pattern: dice::Pattern,
}

fn die_look(kinds: &Value, chrome: DieChrome) -> DieLook {
    let defaults = match chrome {
        DieChrome::Player => ("#c4922e", "#6d4c14", "#1a1206", 2.0_f32, 20usize),
        DieChrome::Enemy => ("#121218", "#a0121c", "#f0c8c4", 3.0, 20),
        DieChrome::Boss => ("#0c0c10", "#C6A15A", "#f6e2a8", 4.0, 20),
        DieChrome::Omen => ("#c23a2e", "#5a1210", "#2a0c0a", 2.0, 20),
    };
    let row = kinds.get(die_chrome_key(chrome)).unwrap_or(&Value::Null);
    let color_of = |key: &str, fallback: &'static str| -> rune::Color {
        let hex = row
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| value.starts_with('#') && value.len() >= 7)
            .unwrap_or(fallback);
        shell::color(hex)
    };
    let rim_width = row
        .get("rim_width")
        .and_then(Value::as_f64)
        .map(|n| n as f32)
        .filter(|n| *n > 0.0)
        .unwrap_or(defaults.3);
    let sides = row
        .get("sides")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .filter(|n| *n >= 3)
        .unwrap_or(defaults.4);
    DieLook {
        fill: color_of("fill", defaults.0),
        rim: color_of("rim", defaults.1),
        ink: color_of("ink", defaults.2),
        rim_width,
        sides,
        pattern: die_kind_pattern(kinds, die_chrome_key(chrome)),
    }
}

fn theater_d20_faces(result: &Value, fallback: i64) -> Vec<i64> {
    let mut faces = array(result, "dice")
        .iter()
        .filter_map(|die| die.as_i64().or_else(|| die.as_f64().map(|n| n as i64)))
        .filter(|n| *n > 0)
        .collect::<Vec<_>>();
    if faces.is_empty() && fallback > 0 {
        faces.push(fallback);
    }
    if die_chrome_of(result) == DieChrome::Boss {
        // Boss attacks are always 2× d20 on the desk.
        match faces.len() {
            0 if fallback > 0 => faces = vec![fallback, fallback],
            1 => faces.push(faces[0]),
            n if n > 2 => faces.truncate(2),
            _ => {}
        }
    }
    faces
}

fn d20_plates(
    k: &Kit,
    faces: &[i64],
    chrome: DieChrome,
    kinds: &Value,
    until: Option<web_time::Instant>,
) -> El {
    if faces.len() <= 1 {
        return d20_plate(
            k,
            faces.first().copied().unwrap_or(0),
            chrome,
            kinds,
            until,
            0,
        );
    }
    let mut row_el = row().gap(10.0).items_center();
    for (i, face) in faces.iter().enumerate() {
        row_el = row_el
            .child(d20_plate(k, *face, chrome, kinds, until, i).key(format!("d20-plate-{i}")));
    }
    row_el
}

fn hits_faces(result: &Value) -> Vec<i64> {
    array(result, "dice")
        .iter()
        .filter_map(|die| die.as_i64().or_else(|| die.as_f64().map(|n| n as i64)))
        .filter(|n| *n > 0)
        .collect()
}

fn hits_plates(k: &Kit, result: &Value, until: Option<web_time::Instant>) -> El {
    let faces = hits_faces(result);
    let sides = result
        .get("sides")
        .and_then(Value::as_u64)
        .map(|n| n as usize)
        .unwrap_or(10)
        .clamp(3, 20);
    let threshold = result
        .get("success_on")
        .or_else(|| result.get("difficulty"))
        .or_else(|| result.get("target"))
        .and_then(Value::as_i64)
        .unwrap_or(if sides == 10 { 6 } else { sides as i64 });
    if faces.is_empty() {
        return plain_face(k, &format!("d{sides}"));
    }
    let count = faces.len();
    let (tile, gap, per_row) = if count >= 5 {
        (56.0_f32, 6.0_f32, 4usize)
    } else if count == 4 {
        (64.0, 8.0, 4)
    } else if count == 3 {
        (72.0, 8.0, 3)
    } else {
        (84.0, 10.0, count.max(1))
    };
    let mut grid = col().gap(gap).items_center();
    for (row_index, chunk) in faces.chunks(per_row).enumerate() {
        let mut dice = row().gap(gap).justify_center();
        for (col_index, face) in chunk.iter().enumerate() {
            let index = row_index * per_row + col_index;
            let hit = *face >= threshold;
            dice = dice.child(
                hits_die_plate(k, *face, sides, hit, until, index, tile)
                    .key(format!("hits-plate-{index}")),
            );
        }
        grid = grid.child(dice);
    }
    grid
}

fn hits_die_plate(
    k: &Kit,
    face: i64,
    sides: usize,
    hit: bool,
    until: Option<web_time::Instant>,
    index: usize,
    tile: f32,
) -> El {
    let (energy, elapsed) = die_roll_energy(until, index);
    let spinning = energy > 0.14;
    let plant = (1.0 - energy.min(1.0)).powi(2);
    let direction = if index % 2 == 0 { -1.0 } else { 1.0 };
    let wobble = (elapsed * 26.0 + index as f32 * 1.9).sin();
    let tumble = (elapsed * 19.0 + index as f32 * 2.4).cos();
    let lift = energy * 92.0;
    let slide = direction * energy * (28.0 + 18.0 * wobble) * (1.0 - plant);
    let spin = direction * energy * (8.6 + tumble * 1.8) * (1.0 - plant);
    let zoom = 1.0 + energy * 0.34 * (1.0 - plant);
    let shown = if spinning {
        let frames: &[&str] = if sides <= 6 {
            &["·", "2", "5", "1", "6", "3", "4"]
        } else if sides <= 10 {
            &["·", "3", "8", "1", "10", "5", "2", "9", "4", "7", "6"]
        } else {
            &[
                "·", "17", "4", "20", "11", "8", "15", "2", "19", "6", "13", "9", "16", "3", "18",
                "7", "14", "1", "12", "5",
            ]
        };
        frames[((elapsed * 14.0) as usize + index * 5) % frames.len()].to_string()
    } else if face > 0 {
        face.to_string()
    } else {
        "·".into()
    };
    let fill = if spinning {
        shell::color("#E8DCC8").alpha(0.78 + energy.min(1.0) * 0.22)
    } else if hit {
        shell::color("#E4C878")
    } else {
        shell::color("#E8DCC8")
    };
    let rim = if hit && !spinning {
        shell::color("#C6A15A").alpha(0.95)
    } else if spinning {
        shell::color("#C6A15A").alpha(0.25 + energy.min(1.0) * 0.45)
    } else {
        shell::color("#1B2838").alpha(0.55)
    };
    let ink = if hit && !spinning {
        shell::color("#5A4010")
    } else {
        shell::ink()
    };
    let face_size = if tile < 64.0 {
        18.0
    } else if tile < 80.0 {
        22.0
    } else {
        26.0
    };
    el().size(tile, tile)
        .shape(die_face_shape_rim(
            sides.max(3),
            fill,
            rim,
            plant,
            if hit { 3.0 } else { 2.0 },
        ))
        .offset(slide, -lift)
        .rotate(spin)
        .scale(zoom)
        .center()
        .child(dice::on_reading_face(
            text(shown)
                .font(TextStyle {
                    weight: 750.0,
                    size: (face_size * dice::reading_scale(sides)).round(),
                    ..k.ty.body
                })
                .color(ink),
            sides,
            plant,
            tile,
        ))
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum DieTone {
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Debug, PartialEq)]
struct TheaterDie {
    sides: usize,
    shown: String,
    tone: DieTone,
    frames: &'static [&'static str],
}

const D6_FRAMES: &[&str] = &["2", "5", "1", "6", "3", "4"];
const D10_FRAMES: &[&str] = &["3", "8", "1", "0", "5", "2", "9", "4", "7", "6"];
const TENS_FRAMES: &[&str] = &["30", "80", "10", "00", "50", "20", "90", "40", "70", "60"];
const FUDGE_FRAMES: &[&str] = &["+", "−", " ", "+", " ", "−"];

fn outcome_tone(result: &Value) -> DieTone {
    match string(result, "outcome").to_ascii_lowercase().as_str() {
        "" => DieTone::Plain,
        o if o.contains("fail") || o.contains("fumble") || o.contains("miss") => DieTone::Bad,
        _ => DieTone::Good,
    }
}

fn int_field(result: &Value, key: &str) -> Option<i64> {
    result
        .get(key)
        .and_then(|value| value.as_i64().or_else(|| value.as_f64().map(|n| n as i64)))
}

/// Dice a non-d20 theater result shows. `None` keeps the d20 plate (or the hits well).
fn theater_dice(result: &Value) -> Option<Vec<TheaterDie>> {
    let tone = outcome_tone(result);
    let faces: Vec<i64> = array(result, "dice")
        .iter()
        .filter_map(|die| die.as_i64().or_else(|| die.as_f64().map(|n| n as i64)))
        .collect();
    match string(result, "mode").as_str() {
        "percentile" => {
            let roll = int_field(result, "natural").or_else(|| int_field(result, "total"))?;
            let tens = int_field(result, "tens").unwrap_or((roll / 10) % 10 * 10);
            let units = int_field(result, "units").unwrap_or(roll % 10);
            let tens = if tens >= 10 { tens } else { tens * 10 };
            Some(vec![
                TheaterDie {
                    sides: 10,
                    shown: format!("{:02}", tens % 100),
                    tone,
                    frames: TENS_FRAMES,
                },
                TheaterDie {
                    sides: 10,
                    shown: (units % 10).to_string(),
                    tone,
                    frames: D10_FRAMES,
                },
            ])
        }
        "fudge" => {
            let faces = if faces.is_empty() { vec![0; 4] } else { faces };
            Some(
                faces
                    .iter()
                    .map(|face| TheaterDie {
                        sides: 6,
                        shown: match face.signum() {
                            1 => "+",
                            -1 => "−",
                            _ => " ",
                        }
                        .into(),
                        tone: match face.signum() {
                            1 => DieTone::Good,
                            -1 => DieTone::Bad,
                            _ => DieTone::Plain,
                        },
                        frames: FUDGE_FRAMES,
                    })
                    .collect(),
            )
        }
        "d6" => {
            let faces = if faces.is_empty() {
                vec![int_field(result, "natural")?]
            } else {
                faces
            };
            let sides = int_field(result, "die_sides").unwrap_or(6).clamp(4, 12) as usize;
            Some(
                faces
                    .iter()
                    .map(|face| TheaterDie {
                        sides,
                        shown: face.to_string(),
                        tone,
                        frames: D6_FRAMES,
                    })
                    .collect(),
            )
        }
        "protocol" => {
            let action = string(result, "action");
            let initial = action.chars().next().map(|c| c.to_uppercase().to_string());
            Some(vec![TheaterDie {
                sides: 8,
                shown: initial.unwrap_or_else(|| "◇".into()),
                tone,
                frames: &[],
            }])
        }
        _ => None,
    }
}

const D20_FRAMES: &[&str] = &[
    "17", "4", "20", "11", "8", "15", "2", "19", "6", "13", "9", "16", "3", "18", "7", "14", "1",
    "12", "5",
];

/// Dice a past result shows in the tray: the family's own dice, a hits pool, or the d20.
fn roll_dice(result: &Value) -> Vec<TheaterDie> {
    if let Some(dice) = theater_dice(result) {
        return dice;
    }
    if string(result, "mode") == "hits" {
        let sides = int_field(result, "sides").unwrap_or(10).clamp(3, 20) as usize;
        let threshold = int_field(result, "success_on")
            .or_else(|| int_field(result, "difficulty"))
            .or_else(|| int_field(result, "target"))
            .unwrap_or(if sides == 10 { 6 } else { sides as i64 });
        return hits_faces(result)
            .into_iter()
            .take(10)
            .map(|face| TheaterDie {
                sides,
                shown: face.to_string(),
                tone: if face >= threshold {
                    DieTone::Good
                } else {
                    DieTone::Plain
                },
                frames: D10_FRAMES,
            })
            .collect();
    }
    let face = int_field(result, "natural")
        .or_else(|| int_field(result, "d20"))
        .unwrap_or(0);
    vec![TheaterDie {
        sides: 20,
        shown: if face > 0 {
            face.to_string()
        } else {
            "·".into()
        },
        tone: outcome_tone(result),
        frames: D20_FRAMES,
    }]
}

/// The dice a ruleset rolls per check, at rest, with the name players know them by.
fn resting_dice(system: &Value) -> (Vec<TheaterDie>, &'static str) {
    let blank = |sides: usize, shown: &str, count: usize| {
        vec![
            TheaterDie {
                sides,
                shown: shown.into(),
                tone: DieTone::Plain,
                frames: &[]
            };
            count
        ]
    };
    for key in [
        string(system, "id"),
        string(system, "family"),
        string(system, "sheet"),
    ] {
        match key.as_str() {
            "fate" | "contextbound" | "fudge" => return (blank(6, " ", 4), "4dF"),
            "brp" | "coc7" | "percentile" => {
                return (
                    vec![
                        TheaterDie {
                            sides: 10,
                            shown: "00".into(),
                            tone: DieTone::Plain,
                            frames: &[],
                        },
                        TheaterDie {
                            sides: 10,
                            shown: "0".into(),
                            tone: DieTone::Plain,
                            frames: &[],
                        },
                    ],
                    "d100",
                );
            }
            "quorum" => return (blank(6, "6", 1), "d6"),
            "gurps" => return (blank(6, "6", 3), "3d6"),
            "storyteller" | "vampire-masquerade" | "world-of-darkness" | "ore" => {
                return (blank(10, "10", 3), "d10 pool");
            }
            "year-zero" | "yearzero" => return (blank(6, "6", 3), "d6 pool"),
            "fitd" | "highest" | "tiny" | "gumshoe" | "spend" => return (blank(6, "6", 2), "d6"),
            _ => {}
        }
    }
    (blank(20, "20", 1), "d20")
}

fn last_roll(state: &Value) -> Option<&Value> {
    state
        .get("last_theater")
        .filter(|value| value.is_object())
        .or_else(|| state.get("last_gate").filter(|value| value.is_object()))
}

/// Pinned under the actions for rulesets that roll per check: the dice at rest,
/// then the last roll with its outcome. The pool well plays this part in Dicebound.
fn roll_tray(s: &Studio, k: &Kit, state: &Value) -> El {
    let system = state.get("system").unwrap_or(&Value::Null);
    let rolling = pending_theater(s).is_some();
    let muted = shell::color("#C4B7A4");
    let (resting, dice_name) = resting_dice(system);
    let (dice, mut words) = match last_roll(state).filter(|_| !rolling) {
        Some(result) => {
            let action = string(result, "action");
            let mut words = col().gap(2.0).min_w(0.0).child(kicker_line(
                k,
                if action.is_empty() {
                    "Last roll"
                } else {
                    &action
                },
            ));
            let outcome = string(result, "outcome");
            if !outcome.is_empty() {
                words = words.child(
                    text(capitalized(&outcome))
                        .font(TextStyle {
                            family: Family::Named("IM FELL English"),
                            size: 17.0,
                            weight: 400.0,
                            ..k.ty.body
                        })
                        .color(match outcome_tone(result) {
                            DieTone::Bad => shell::color("#D98B7A"),
                            _ => shell::color("#E4C878"),
                        })
                        .key("roll-tray-outcome"),
                );
            }
            if let Some(math) = theater_math(result) {
                words = words.child(
                    text(math)
                        .font(k.ty.small)
                        .color(muted)
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                );
            }
            (roll_dice(result), words)
        }
        None => (
            resting,
            col()
                .gap(2.0)
                .min_w(0.0)
                .child(kicker_line(k, &format!("Dice · {dice_name}"))),
        ),
    };
    if dice.is_empty() || last_roll(state).is_none() || rolling {
        words = words.child(
            text(if rolling {
                "Rolling…"
            } else {
                "Your rolls land here."
            })
            .font(k.ty.small)
            .color(muted),
        );
    }
    row()
        .w_full()
        .gap(14.0)
        .items_center()
        .key("roll-tray")
        .child(tray_plates(k, &dice))
        .child(words.grow(1.0).min_w(0.0))
}

fn capitalized(value: &str) -> String {
    let mut chars = value.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn tray_plates(k: &Kit, dice: &[TheaterDie]) -> El {
    let tile = match dice.len() {
        0..=2 => 46.0,
        3..=4 => 38.0,
        _ => 30.0,
    };
    let mut set = row().gap(6.0).items_center().flex_wrap().max_w(200.0);
    for (index, die) in dice.iter().enumerate() {
        set = set
            .child(theater_die_plate(k, die, None, index, tile).key(format!("tray-die-{index}")));
    }
    set
}

fn theater_dice_plates(k: &Kit, dice: &[TheaterDie], until: Option<web_time::Instant>) -> El {
    let tile = if dice.len() >= 4 { 72.0 } else { 88.0 };
    let mut set = row().gap(12.0).items_center().justify_center();
    for (index, die) in dice.iter().enumerate() {
        set = set.child(
            theater_die_plate(k, die, until, index, tile).key(format!("theater-die-{index}")),
        );
    }
    set
}

fn theater_die_plate(
    k: &Kit,
    die: &TheaterDie,
    until: Option<web_time::Instant>,
    index: usize,
    tile: f32,
) -> El {
    let (energy, elapsed) = if die.frames.is_empty() {
        (0.0, 1.0)
    } else {
        die_roll_energy(until, index)
    };
    let spinning = energy > 0.14;
    let plant = (1.0 - energy.min(1.0)).powi(2);
    let direction = if index % 2 == 0 { -1.0 } else { 1.0 };
    let wobble = (elapsed * 26.0 + index as f32 * 1.9).sin();
    let tumble = (elapsed * 19.0 + index as f32 * 2.4).cos();
    let lift = energy * 92.0;
    let slide = direction * energy * (28.0 + 18.0 * wobble) * (1.0 - plant);
    let spin = direction * energy * (8.6 + tumble * 1.8) * (1.0 - plant);
    let zoom = 1.0 + energy * 0.34 * (1.0 - plant);
    let shown = if spinning {
        die.frames[((elapsed * 14.0) as usize + index * 5) % die.frames.len()].to_string()
    } else {
        die.shown.clone()
    };
    let settled = !spinning;
    let (fill, rim, ink) = match (settled, die.tone) {
        (true, DieTone::Good) => (
            shell::color("#E4C878"),
            shell::color("#C6A15A").alpha(0.95),
            shell::color("#5A4010"),
        ),
        (true, DieTone::Bad) => (
            shell::color("#D9C3B8"),
            shell::color("#9E3B2E").alpha(0.9),
            shell::color("#6E1F16"),
        ),
        (true, DieTone::Plain) => (
            shell::color("#E8DCC8"),
            shell::color("#1B2838").alpha(0.55),
            shell::ink(),
        ),
        (false, _) => (
            shell::color("#E8DCC8").alpha(0.78 + energy.min(1.0) * 0.22),
            shell::color("#C6A15A").alpha(0.25 + energy.min(1.0) * 0.45),
            shell::ink(),
        ),
    };
    let size = match shown.chars().count() {
        0 | 1 => tile * 0.36,
        2 => tile * 0.30,
        _ => tile * 0.24,
    };
    el().size(tile, tile)
        .shape(die_face_shape_rim(
            die.sides.max(3),
            fill,
            rim,
            plant,
            if settled && die.tone != DieTone::Plain {
                3.0
            } else {
                2.0
            },
        ))
        .offset(slide, -lift)
        .rotate(spin)
        .scale(zoom)
        .center()
        .child(dice::on_reading_face(
            text(shown)
                .font(TextStyle {
                    weight: 750.0,
                    size: (size * dice::reading_scale(die.sides)).round(),
                    ..k.ty.body
                })
                .color(ink),
            die.sides,
            plant,
            tile,
        ))
}

pub(crate) fn d20_plate(
    k: &Kit,
    face: i64,
    chrome: DieChrome,
    kinds: &Value,
    until: Option<web_time::Instant>,
    index: usize,
) -> El {
    let look = die_look(kinds, chrome);
    let (energy, elapsed) = die_roll_energy(until, index);
    let spinning = energy > 0.14;
    let plant = (1.0 - energy.min(1.0)).powi(2);
    let direction = if index % 2 == 0 { -1.0 } else { 1.0 };
    let wobble = (elapsed * 26.0 + index as f32 * 1.9).sin();
    let tumble = (elapsed * 19.0 + index as f32 * 2.4).cos();
    let lift = energy * 92.0;
    let slide = direction * energy * (28.0 + 18.0 * wobble) * (1.0 - plant);
    let spin = direction * energy * (8.6 + tumble * 1.8) * (1.0 - plant);
    let zoom = 1.0 + energy * 0.34 * (1.0 - plant);
    let shown = if spinning {
        const FRAMES: &[&str] = &[
            "·", "17", "4", "20", "11", "8", "15", "2", "19", "6", "13", "9", "16", "3", "18", "7",
            "14", "1", "12", "5",
        ];
        FRAMES[((elapsed * 14.0) as usize + index * 5) % FRAMES.len()].to_string()
    } else if face > 0 {
        face.to_string()
    } else {
        "·".into()
    };
    let fill = if spinning {
        look.fill.alpha(0.78 + energy.min(1.0) * 0.22)
    } else {
        look.fill
    };
    let rim = if spinning {
        look.rim.alpha(0.55 + energy.min(1.0) * 0.45)
    } else {
        look.rim
    };
    // Same silhouette + tumble motion as the pool dice.
    el().size(88.0, 88.0)
        .shape(die_face_shape_dressed(
            look.sides.max(3),
            fill,
            rim,
            plant,
            look.rim_width,
            &dice::Dressing {
                pattern: look.pattern,
                ..Default::default()
            },
        ))
        .offset(slide, -lift)
        .rotate(spin)
        .scale(zoom)
        .center()
        .child(dice::on_reading_face(
            text(shown)
                .font(TextStyle {
                    weight: 750.0,
                    size: (28.0 * dice::reading_scale(look.sides)).round(),
                    ..k.ty.body
                })
                .color(look.ink),
            look.sides,
            plant,
            88.0,
        ))
}

/// Length of the pool tumble. SFX schedule is derived from the same curve.
pub const DICE_ROLL_MS: u64 = 2000;
const DICE_ROLL_SECS: f32 = DICE_ROLL_MS as f32 / 1000.0;
/// Per-die start delay inside the tumble (matches `die_roll_energy`).
const DICE_STAGGER_SECS: f32 = 0.13;
/// Fraction of each die's local span before the slam (matches `die_roll_energy`).
const DICE_IMPACT_LOCAL: f32 = 0.22;
/// Bounce window start (matches `die_roll_energy`).
const DICE_BOUNCE_LOCAL: f32 = 0.72;
/// Fire the transient a hair early so the hit lands on visual contact.
const DICE_SFX_LEAD_SECS: f32 = 0.05;

/// Pool tumble kind vs theater d20 — same motion clock, different hit voice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiceSfxKind {
    /// Pool: several small dice, rattly cascade.
    Pool,
    /// Action / enemy / omen / boss d20: one (or two) heavier hits.
    D20,
    /// Storyteller / authored pool theater: N dice on the theater clock, pool voice.
    Hits,
}

/// Hit schedule for die `index`: `(delay_ms from tumble start, gain scale)`.
/// Pool: slam + bounce ticks. D20: one solid impact and a soft settle.
pub fn dice_hit_schedule(index: usize, kind: DiceSfxKind) -> Vec<(u64, f32)> {
    let stagger = index as f32 * DICE_STAGGER_SECS;
    let span = (DICE_ROLL_SECS - stagger).max(0.6);
    let impact = stagger + DICE_IMPACT_LOCAL * span;
    let lead = DICE_SFX_LEAD_SECS;
    let hits = match kind {
        DiceSfxKind::Pool | DiceSfxKind::Hits => {
            let bounce_a = stagger + (DICE_BOUNCE_LOCAL + 0.06) * span;
            let bounce_b = stagger + (DICE_BOUNCE_LOCAL + 0.16) * span;
            vec![
                ((impact - lead).max(0.0), 1.0),
                ((bounce_a - lead * 0.4).max(0.0), 0.42),
                ((bounce_b - lead * 0.4).max(0.0), 0.26),
            ]
        }
        // Single heavy die — no rattly multi-tick. One table hit, one quiet settle.
        DiceSfxKind::D20 => {
            let settle = stagger + (DICE_BOUNCE_LOCAL + 0.10) * span;
            vec![
                ((impact - lead).max(0.0), 1.0),
                ((settle - lead * 0.3).max(0.0), 0.38),
            ]
        }
    };
    hits.into_iter()
        .map(|(secs, gain)| ((secs * 1000.0).round() as u64, gain))
        .collect()
}

/// Hits well or story theater roll waiting on the player desk.
pub fn pending_theater_roll(s: &Studio) -> Option<(String, usize)> {
    if let Some((key, rolled)) = s.table_state.as_ref().and_then(authored_throw) {
        let rolls = array(rolled, "rolls");
        let dice = rolls.iter().map(|roll| array(roll, "dice").len());
        return (s.desk_face == DeskFace::Player)
            .then(|| (key, dice.max().unwrap_or(1).clamp(1, 12)));
    }
    if let Some((result, key)) = pending_hits_well(s) {
        let n = array(result, "dice")
            .iter()
            .filter_map(|die| die.as_i64().or_else(|| die.as_f64().map(|n| n as i64)))
            .filter(|n| *n > 0)
            .count()
            .max(1)
            .min(12);
        return Some((key, n));
    }
    let (result, key, _) = pending_theater(s)?;
    // A resolved blow reuses the attack die already on the table.
    if truth_false(result, "tumble") {
        return None;
    }
    let mode = string(result, "mode");
    if mode == "protocol" || mode == "hits" {
        return None;
    }
    if let Some(dice) = theater_dice(result) {
        return Some((key, dice.len().clamp(1, 4)));
    }
    let face = result
        .get("natural")
        .filter(|value| !value.is_null())
        .or_else(|| result.get("d20").filter(|value| !value.is_null()))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    if face <= 0 && result.get("d20").is_none() && mode != "d20" {
        return None;
    }
    let count = if die_chrome_of(result) == DieChrome::Boss {
        2
    } else {
        theater_d20_faces(result, face).len().max(1).min(2)
    };
    Some((key, count))
}

pub fn pending_theater_sfx_kind(s: &Studio) -> DiceSfxKind {
    let authored = s.table_state.as_ref().and_then(authored_throw);
    if authored.is_some() || pending_hits_well(s).is_some() {
        DiceSfxKind::Hits
    } else {
        DiceSfxKind::D20
    }
}

/// A rolled pool's hits, and the button that puts them away.
fn hits_well(s: &Studio, k: &Kit, result: &Value, key: String) -> (El, El) {
    let tumbling = s
        .theater_dice_until
        .is_some_and(|until| web_time::Instant::now() < until);
    let action = string(result, "action");
    let outcome = string(result, "outcome");
    let mut well = col()
        .w_full()
        .items_center()
        .gap(10.0)
        .child(kicker_line(
            k,
            if action.is_empty() { "Pool" } else { &action },
        ))
        .child(hits_plates(k, result, s.theater_dice_until));
    if !outcome.is_empty() {
        well = well.child(shell::stack_title(k, &outcome));
    }
    if let Some(math) = theater_math(result) {
        well = well.child(shell::prose(k, &math));
    }
    let on = Button::new("Continue")
        .variant(ButtonVariant::Submit)
        .disabled(tumbling)
        .on_press(move |s: &mut Studio| {
            s.desk_theater_seen[0] = Some(key.clone());
        })
        .build(k)
        .key("hits-well-continue");
    (well.key("hits-well"), on)
}

/// How a rolled die sits against the points still in the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DieUse {
    /// Its face is still fully available.
    Open,
    /// Some of its points have already paid for an action.
    Partial,
    /// Every point on the face has been used.
    Spent,
    /// A staged action is about to spend this die.
    Spending,
}

struct DieSpend {
    state: DieUse,
    /// The face contributed at least one point when the round opened.
    pays: bool,
}

fn face_attr_points(face: Option<&Value>) -> Vec<(String, i64)> {
    let Some(map) = face.and_then(Value::as_object) else {
        return Vec::new();
    };
    map.iter()
        .filter_map(|(attr, value)| {
            if attr == "raw" {
                return None;
            }
            let points = value.as_i64().unwrap_or(0);
            if points <= 0 {
                None
            } else {
                Some((attr.clone(), points))
            }
        })
        .collect()
}

fn int_map(value: Option<&Value>) -> std::collections::HashMap<String, i64> {
    let mut out = std::collections::HashMap::new();
    let Some(map) = value.and_then(Value::as_object) else {
        return out;
    };
    for (attr, value) in map {
        let points = value.as_i64().unwrap_or(0);
        if points > 0 {
            out.insert(attr.clone(), points);
        }
    }
    out
}

fn opened_pool(pc: &Value, shown: &[Value]) -> std::collections::HashMap<String, i64> {
    let stored = int_map(pc.get("pool_at_roll"));
    if stored.values().any(|points| *points > 0) {
        return stored;
    }
    let mut summed = std::collections::HashMap::new();
    for die in shown {
        for (attr, points) in face_attr_points(die.get("face")) {
            *summed.entry(attr).or_insert(0) += points;
        }
    }
    summed
}

/// Cost of the ability sitting on the confirm step, including poured extra.
fn pending_die_spend(s: &Studio, state: &Value) -> std::collections::HashMap<String, i64> {
    let Some(draft) = s.desk_ability.as_ref() else {
        return std::collections::HashMap::new();
    };
    for card in array(state, "hand") {
        if string(&card, "id") != draft.item {
            continue;
        }
        for ability in array(&card, "abilities") {
            if string(&ability, "name") != draft.ability {
                continue;
            }
            let mut cost = int_map(ability.get("cost"));
            let attr = ability
                .pointer("/check/ability")
                .and_then(Value::as_str)
                .unwrap_or("");
            if draft.extra > 0 && !attr.is_empty() {
                let need = cost.get(attr).copied().unwrap_or(0);
                cost.insert(attr.to_string(), need + draft.extra);
            }
            return cost;
        }
    }
    std::collections::HashMap::new()
}

fn consume_faces(
    shown: &[Value],
    mut budget: std::collections::HashMap<String, i64>,
) -> Vec<(i64, i64)> {
    shown
        .iter()
        .map(|die| {
            let parts = face_attr_points(die.get("face"));
            let total: i64 = parts.iter().map(|(_, points)| *points).sum();
            let mut consumed = 0;
            for (attr, points) in parts {
                let have = budget.get(&attr).copied().unwrap_or(0);
                let take = points.min(have);
                if take > 0 {
                    budget.insert(attr, have - take);
                    consumed += take;
                }
            }
            (consumed, total)
        })
        .collect()
}

/// Assign spent pool points back onto the dice that rolled them.
///
/// The pool is a sum, so the first rolled die that still holds an attribute
/// pays for it. A staged confirm spends on top of what is already used, and
/// those dice read as spending until the action commits.
fn die_uses(
    shown: &[Value],
    pool: &std::collections::HashMap<String, i64>,
    opened: &std::collections::HashMap<String, i64>,
    pending: &std::collections::HashMap<String, i64>,
) -> Vec<DieSpend> {
    let mut attrs: Vec<String> = opened
        .keys()
        .chain(pool.keys())
        .chain(pending.keys())
        .cloned()
        .collect();
    attrs.sort();
    attrs.dedup();
    let mut spent_now = std::collections::HashMap::new();
    let mut spent_preview = std::collections::HashMap::new();
    for attr in attrs {
        let was = opened.get(&attr).copied().unwrap_or(0);
        let now = pool.get(&attr).copied().unwrap_or(0);
        let spent = (was - now).max(0);
        let extra = pending.get(&attr).copied().unwrap_or(0);
        spent_now.insert(attr.clone(), spent);
        spent_preview.insert(attr, (spent + extra).min(was.max(spent)));
    }
    let committed = consume_faces(shown, spent_now);
    let preview = consume_faces(shown, spent_preview);
    committed
        .into_iter()
        .zip(preview)
        .map(|((consumed, total), (preview_consumed, _))| {
            let rank = |used: i64| {
                if total <= 0 || used <= 0 {
                    0
                } else if used >= total {
                    2
                } else {
                    1
                }
            };
            let now_rank = rank(consumed);
            let preview_rank = rank(preview_consumed);
            let state = if preview_rank > now_rank {
                DieUse::Spending
            } else if now_rank == 2 {
                DieUse::Spent
            } else if now_rank == 1 {
                DieUse::Partial
            } else {
                DieUse::Open
            };
            DieSpend {
                state,
                pays: total > 0,
            }
        })
        .collect()
}

fn pool_is_spent(uses: &[DieSpend]) -> bool {
    let paying: Vec<_> = uses.iter().filter(|die| die.pays).collect();
    !paying.is_empty() && paying.iter().all(|die| die.state == DieUse::Spent)
}

fn die_use_key(state: DieUse) -> &'static str {
    match state {
        DieUse::Open => "open",
        DieUse::Partial => "partial",
        DieUse::Spent => "spent",
        DieUse::Spending => "spending",
    }
}

/// The round's dice, and the button that rolls the next pool.
fn dice_well(s: &Studio, k: &Kit, state: &Value, pc: &Value) -> (El, El) {
    let shown = array(state, "last_shown");
    let (_, book_sides, _, _) = s.forge_shape();
    let round = pc.get("round").and_then(Value::as_i64).unwrap_or(0);
    let opened = opened_pool(pc, &shown);
    let pool = int_map(pc.get("pool"));
    let pending = pending_die_spend(s, state);
    let uses = die_uses(&shown, &pool, &opened, &pending);
    let spent_out = pool_is_spent(&uses);
    let damaged = face_damage(pc);
    let any_used = uses.iter().any(|die| die.state != DieUse::Open);
    let label = if shown.is_empty() {
        "No round yet".into()
    } else if round > 0 {
        format!("Round {round}")
    } else {
        "Round 1".into()
    };
    let roll = if shown.is_empty() {
        format!("Roll d{book_sides} for round 1")
    } else if spent_out {
        format!("Roll round {}", round.max(1) + 1)
    } else {
        format!("Next round ({})", round + 1)
    };
    let mut well = col()
        .w_full()
        .items_center()
        .gap(8.0)
        .clip_soft(0.0)
        .child(kicker_line(k, &label));
    if !shown.is_empty() {
        // Four d4s at 104px overflow the inspector; shrink and wrap so every
        // rolled die stays on-screen instead of clipping off the sides.
        let count = shown.len();
        // Smaller tiles leave room for the pinned exits above this well.
        let (tile, gap, per_row) = if count >= 4 {
            (52.0_f32, 6.0_f32, 2usize)
        } else if count == 3 {
            (64.0, 8.0, 3)
        } else {
            (80.0, 12.0, count.max(1))
        };
        let mut grid = col().gap(gap).items_center().w_full();
        for (row_index, chunk) in shown.chunks(per_row).enumerate() {
            let mut dice = row().gap(gap).justify_center();
            for (col_index, die) in chunk.iter().enumerate() {
                let index = row_index * per_row + col_index;
                let sides = pool_die_sides(pc, die, book_sides);
                let spend = uses.get(index).map(|die| die.state).unwrap_or(DieUse::Open);
                let damage = face_at(&damaged, die);
                dice = dice.child(pool_die(
                    k,
                    die,
                    index,
                    s.dice_until,
                    sides,
                    tile,
                    spend,
                    damage,
                ));
            }
            grid = grid.child(dice);
        }
        well = well.child(grid);
    }
    // The face list belongs under the dice that just landed, not at the top of Play.
    well = well.child(die_chart(pc, &shown, &uses).w_full());
    if !shown.is_empty() {
        let hint = if spent_out {
            "Pool spent. Roll to open the next round."
        } else if any_used {
            "Used dice stay down. Roll early to skip ahead."
        } else {
            "Pool is still open this round. Roll early to skip ahead."
        };
        well = well.child(shell::prose(k, hint));
    }
    let next = play_face(k, &roll, "", Face::Next)
        .on_press(|s: &mut Studio| s.begin_dice_roll())
        .key("roll-pool");
    (well, next)
}

fn pool_die_sides(pc: &Value, shown: &Value, fallback: usize) -> usize {
    let id = string(shown, "die");
    array(pc, "dice")
        .into_iter()
        .find(|die| string(die, "id") == id)
        .map(|die| array(&die, "faces").len().max(1))
        .unwrap_or(fallback.max(1))
}

/// Per-die energy: 1 mid-air, 0 settled. Staggered so the pool cascades.
fn die_roll_energy(until: Option<web_time::Instant>, index: usize) -> (f32, f32) {
    let Some(until) = until else {
        return (0.0, 1.0);
    };
    let left = until
        .saturating_duration_since(web_time::Instant::now())
        .as_secs_f32();
    let elapsed = (DICE_ROLL_SECS - left).max(0.0);
    let stagger = index as f32 * DICE_STAGGER_SECS;
    let span = (DICE_ROLL_SECS - stagger).max(0.6);
    let local = ((elapsed - stagger) / span).clamp(0.0, 1.0);
    // Hold the throw, snap hard onto the table (matches SFX primary), then bounce.
    let settled = if local < DICE_IMPACT_LOCAL {
        0.0
    } else {
        let u = ((local - DICE_IMPACT_LOCAL) / (1.0 - DICE_IMPACT_LOCAL)).clamp(0.0, 1.0);
        // Fast slam through the first ~12% after contact, then ease the rest down.
        if u < 0.12 {
            (u / 0.12).powf(1.6) * 0.78
        } else {
            0.78 + 0.22 * (1.0 - (1.0 - ((u - 0.12) / 0.88)).powi(2))
        }
    };
    let bounce = if local > DICE_BOUNCE_LOCAL {
        let u = ((local - DICE_BOUNCE_LOCAL) / (1.0 - DICE_BOUNCE_LOCAL)).clamp(0.0, 1.0);
        (1.0 - u) * (u * std::f32::consts::PI * 3.4).sin().abs() * 0.55
    } else {
        0.0
    };
    let energy = ((1.0 - settled) + bounce).clamp(0.0, 1.35);
    (energy, elapsed)
}

fn pool_face_mark(face: Option<&Value>) -> &'static str {
    let Some(map) = face.and_then(Value::as_object) else {
        return "empty";
    };
    for (key, mark) in [
        ("Brawn", "brawn"),
        ("Finesse", "finesse"),
        ("Vision", "vision"),
        ("Insight", "insight"),
        ("Resolve", "insight"),
    ] {
        if map.get(key).and_then(Value::as_i64).unwrap_or(0) > 0 {
            return mark;
        }
    }
    "empty"
}

fn pool_face_state(spend: DieUse, wear: Option<dice::Wear>) -> &'static str {
    match wear {
        Some(dice::Wear::Cracked) => "cracked",
        Some(dice::Wear::Dulled) => "dulled",
        Some(dice::Wear::Cursed) => "cursed",
        _ => match spend {
            DieUse::Spent => "used",
            DieUse::Partial => "part-used",
            DieUse::Spending => "spending",
            DieUse::Open => "open",
        },
    }
}

fn pool_die(
    k: &Kit,
    die: &Value,
    index: usize,
    until: Option<web_time::Instant>,
    sides: usize,
    tile: f32,
    spend: DieUse,
    damage: Option<&FaceDamage>,
) -> El {
    let id = {
        let name = string(die, "die");
        if name.is_empty() { "die".into() } else { name }
    };
    // A cracked or dulled face is emptied in the state; show the face it lost.
    let ghost = damage
        .filter(|damage| damage.wear != dice::Wear::Cursed && face_is_blank(die.get("face")))
        .and_then(|damage| damage.restored.as_ref());
    let face = ghost.or_else(|| die.get("face"));
    let (energy, elapsed) = die_roll_energy(until, index);
    let spinning = energy > 0.14;
    let plant = (1.0 - energy.min(1.0)).powi(2);
    let direction = if index % 2 == 0 { -1.0 } else { 1.0 };
    let wobble = (elapsed * 26.0 + index as f32 * 1.9).sin();
    let tumble = (elapsed * 19.0 + index as f32 * 2.4).cos();
    let compact = tile < 90.0;
    let mark = if spinning {
        const CYCLE: [&str; 4] = ["brawn", "finesse", "vision", "insight"];
        CYCLE[((elapsed * 12.0) as usize + index * 3) % CYCLE.len()]
    } else {
        pool_face_mark(face)
    };
    let state = if spinning {
        "open"
    } else {
        pool_face_state(spend, damage.map(|damage| damage.wear))
    };
    let art = dice::dicebound_face(mark, state);
    let face_n = die.get("value").and_then(Value::as_i64).unwrap_or(1).max(1);
    let rest_angle = if sides == 4 {
        match face_n % 3 {
            1 => -0.12,
            2 => 0.12,
            _ => 0.0,
        }
    } else {
        0.0
    };
    // Hop, slide, and spin. The picture is the supplied d4; the motion is the tumble.
    let lift = energy * if compact { 18.0 } else { 36.0 };
    let slide =
        direction * energy * (if compact { 10.0 } else { 18.0 } + 8.0 * wobble) * (1.0 - plant);
    let spin = direction * energy * (8.6 + tumble * 1.8) * (1.0 - plant) + rest_angle * plant;
    let zoom = 1.0 + energy * 0.34 * (1.0 - plant);
    let (caption, caption_color) = if spinning {
        ("", shell::cream())
    } else {
        let paint = spend.spend().paint();
        (paint.caption, paint.caption_tint.color())
    };
    let mut tile_el = col()
        .gap(4.0)
        .items_center()
        .key(format!(
            "pool-die-{id}-{}",
            die_use_key(if spinning { DieUse::Open } else { spend })
        ))
        .child(
            el().size(tile, tile)
                .offset(slide, -lift)
                .rotate(spin)
                .scale(zoom)
                .child(icon(art, tile)),
        );
    if !caption.is_empty() {
        tile_el = tile_el.child(
            text(caption.to_owned())
                .font(TextStyle {
                    weight: 700.0,
                    size: 9.0,
                    tracking: 1.1,
                    ..k.ty.small
                })
                .color(caption_color)
                .align(Align::Center),
        );
    }
    tile_el
}

fn die_chart(pc: &Value, shown: &[Value], uses: &[DieSpend]) -> El {
    let dice = array(pc, "dice");
    if dice.is_empty() {
        return col();
    }
    let wrap = dice.len() >= 4;
    let per_row = if wrap { 2usize } else { dice.len().max(1) };
    let mut chart = col().w_full().gap(8.0);
    let damaged = face_damage(pc);
    for chunk in dice.chunks(per_row) {
        let mut row_el = row().w_full().gap(8.0);
        for die in chunk {
            let id = {
                let name = string(die, "id");
                if name.is_empty() { "die".into() } else { name }
            };
            let faces = array(die, "faces");
            let up = shown.iter().enumerate().find_map(|(index, row)| {
                if string(row, "die") == id {
                    let value = row.get("value").and_then(Value::as_i64);
                    let spend = uses.get(index).map(|die| die.state).unwrap_or(DieUse::Open);
                    Some((value, spend))
                } else {
                    None
                }
            });
            let (up_value, die_spend) = up.unwrap_or((None, DieUse::Open));
            let mut face_row = row().gap(4.0).justify_center().flex_wrap();
            for (index, face) in faces.into_iter().enumerate() {
                let live = up_value == Some(index as i64 + 1);
                let hurt = damaged.get(&(id.clone(), index));
                let lost = hurt
                    .filter(|hurt| hurt.wear != dice::Wear::Cursed && face_is_blank(Some(&face)))
                    .and_then(|hurt| hurt.restored.clone());
                let shown_face = lost.as_ref().unwrap_or(&face);
                let spend = if live { die_spend } else { DieUse::Open };
                let art = dice::dicebound_face(
                    pool_face_mark(Some(shown_face)),
                    pool_face_state(spend, hurt.map(|hurt| hurt.wear)),
                );
                face_row = face_row.child(el().size(32.0, 32.0).child(icon(art, 32.0)));
            }
            row_el = row_el.child(
                row()
                    .grow(1.0)
                    .min_w(0.0)
                    .justify_center()
                    .padding(6.0)
                    .radius(8.0)
                    .fill(shell::color("#E8DCC8").alpha(0.05))
                    .border(1.0, shell::color("#E8DCC8").alpha(0.16))
                    .key(format!("die-card-{id}-{}", die_use_key(die_spend)))
                    .child(face_row),
            );
        }
        chart = chart.child(row_el);
    }
    chart
}

/// Rules Settings preview helper — same body as the live desk.
pub(crate) fn die_face_shape_for_rules(
    sides: usize,
    fill: rune::Color,
    stroke: rune::Color,
    pattern: dice::Pattern,
) -> Shape {
    die_face_shape_dressed(
        sides,
        fill,
        stroke,
        1.0,
        1.75,
        &dice::Dressing {
            pattern,
            ..Default::default()
        },
    )
}

/// The engraving a die kind asks for (`pattern`), `Solid` when it names none.
pub(crate) fn die_kind_pattern(kinds: &Value, key: &str) -> dice::Pattern {
    kinds
        .get(key)
        .and_then(|row| row.get("pattern"))
        .and_then(Value::as_str)
        .map(dice::Pattern::parse)
        .unwrap_or_default()
}

/// `plant` 0 = airborne (vertex toward camera); 1 = resting on a face (tip up, base flat).
/// Every die the desk rolls — d4 through d20, a coin, odd sizes borrowing the nearest solid.
/// The bodies live in `dice`.
fn die_face_shape_rim(
    sides: usize,
    fill: rune::Color,
    stroke: rune::Color,
    plant: f32,
    rim: f32,
) -> Shape {
    dice::shape(sides, fill, stroke, plant, rim)
}

fn die_face_shape_dressed(
    sides: usize,
    fill: rune::Color,
    stroke: rune::Color,
    plant: f32,
    rim: f32,
    dressing: &dice::Dressing,
) -> Shape {
    dice::shape_dressed(sides, fill, stroke, plant, rim, dressing)
}

impl DieUse {
    fn spend(self) -> dice::Spend {
        match self {
            DieUse::Open => dice::Spend::Open,
            DieUse::Partial => dice::Spend::Partial,
            DieUse::Spent => dice::Spend::Spent,
            DieUse::Spending => dice::Spend::Spending,
        }
    }
}

/// What an omen has done to one face of a die.
#[derive(Clone, Debug)]
struct FaceDamage {
    wear: dice::Wear,
    /// The face as it was, for a cracked or dulled face the engine has emptied.
    restored: Option<Value>,
}

/// Faces an omen has cracked, dulled or cursed, keyed by (die id, face index).
fn face_damage(pc: &Value) -> std::collections::HashMap<(String, usize), FaceDamage> {
    let mut out = std::collections::HashMap::new();
    for ailment in array(pc, "ailments") {
        let does = string(&ailment, "does");
        let Some(undo) = ailment.get("undo").filter(|undo| undo.is_object()) else {
            continue;
        };
        let (Some(die), Some(index)) = (
            undo.get("die").and_then(Value::as_str),
            undo.get("index").and_then(Value::as_u64),
        ) else {
            continue;
        };
        let key = (die.to_string(), index as usize);
        if does == "curse-blank" {
            out.insert(
                key,
                FaceDamage {
                    wear: dice::Wear::Cursed,
                    restored: None,
                },
            );
        } else if let Some(attrs) = does.strip_prefix("damage-face:") {
            let dulled = ["Vision", "Resolve", "Insight"]
                .iter()
                .any(|name| attrs.contains(name));
            out.insert(
                key,
                FaceDamage {
                    wear: if dulled {
                        dice::Wear::Dulled
                    } else {
                        dice::Wear::Cracked
                    },
                    restored: undo.get("face").filter(|face| face.is_object()).cloned(),
                },
            );
        }
    }
    out
}

/// The damage on the face a rolled die landed on, if any.
fn face_at<'a>(
    damaged: &'a std::collections::HashMap<(String, usize), FaceDamage>,
    shown: &Value,
) -> Option<&'a FaceDamage> {
    let id = string(shown, "die");
    let value = shown.get("value").and_then(Value::as_i64)?;
    if value < 1 {
        return None;
    }
    damaged.get(&(id, value as usize - 1))
}

/// A face with nothing on it.
fn face_is_blank(face: Option<&Value>) -> bool {
    face.map(|face| dice::FaceContent::from_value(face).is_blank())
        .unwrap_or(true)
}

fn face_mark(attr: &str) -> (&'static rune::Icon, rune::Color) {
    match attr {
        "Brawn" => (&icons::FACE_BRAWN, shell::color("#c44a3a")),
        "Finesse" => (&icons::FACE_FINESSE, shell::color("#8a9a7a")),
        "Vision" => (&icons::FACE_VISION, shell::color("#6a8aaa")),
        // Dicebound's fourth face is Insight; Resolve is the older name for the same mark.
        "Insight" | "Resolve" => (&icons::FACE_INSIGHT, shell::color("#C6A15A")),
        _ => (&icons::FACE_EMPTY, shell::color("#5c5146")),
    }
}

fn exits_list(k: &Kit, owner: &Value) -> El {
    let rows = array(owner, "exits");
    if rows.is_empty() {
        return col();
    }
    let mut tiles = Vec::new();
    for row in rows {
        let id = string(&row, "id");
        if id.is_empty() {
            continue;
        }
        let locked = truth(&row, "locked");
        let known = row.get("known").and_then(Value::as_bool).unwrap_or(true);
        let force = row.get("force").cloned().unwrap_or(Value::Null);
        let force_label = string(&force, "label");
        let named = string(&row, "name");
        let name = if !known || named.is_empty() || named == "Unknown" {
            "Unexplored".to_string()
        } else {
            named
        };
        let force_it = locked && force.is_object();
        let affordable = !force_it
            || force
                .get("affordable")
                .and_then(Value::as_bool)
                .unwrap_or(true);
        let hint = if force_it {
            if force_label.is_empty() {
                "Locked · force it".to_string()
            } else {
                force_label
            }
        } else if locked {
            "Locked".to_string()
        } else if known {
            "Go".to_string()
        } else {
            "Go and see".to_string()
        };
        let enabled = !locked || (force_it && affordable);
        let sent = id.clone();
        let mut tile = exit_tile(k, &name, &hint, enabled, known).key(format!("exit-{id}"));
        if enabled {
            tile = tile.on_press(move |s: &mut Studio| {
                let path = if force_it {
                    "/api/force-exit"
                } else {
                    "/api/move"
                };
                s.desk_act(path, serde_json::json!({ "location": sent }));
            });
        }
        tiles.push(tile);
    }
    col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Ways out"))
        .child(chip_grid(tiles, 2))
}

fn exit_tile(k: &Kit, name: &str, hint: &str, enabled: bool, known: bool) -> El {
    let cream = shell::color("#E8DCC8");
    col()
        .w_full()
        .min_w(0.0)
        .min_h(42.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(1.0, cream.alpha(if known { 0.22 } else { 0.12 }))
        .px(10.0)
        .py(5.0)
        .gap(1.0)
        .center_y()
        .opacity(if enabled { 1.0 } else { 0.45 })
        .child(
            text(name.to_owned())
                .font(TextStyle {
                    weight: 650.0,
                    size: 14.0,
                    ..k.ty.body
                })
                .color(if known { cream } else { cream.alpha(0.72) })
                .wrap()
                .w_full()
                .min_w(0.0),
        )
        .child(
            text(hint.to_owned())
                .font(TextStyle {
                    size: 11.0,
                    ..k.ty.small
                })
                .color(shell::color("#B8A994"))
                .wrap()
                .w_full()
                .min_w(0.0),
        )
}

fn player_carries(state: &Value, id: &str) -> bool {
    if id.is_empty() {
        return false;
    }
    let held = |rows: &[Value]| rows.iter().any(|row| string(row, "id") == id);
    held(&array(state, "hand"))
        || state
            .get("pc")
            .and_then(|pc| pc.get("hands"))
            .and_then(Value::as_array)
            .is_some_and(|hands| held(hands))
}

/// Until the required tool is in the pack or a hand, the chip must not name it.
fn closer_face_hint(hint: &str, affordable: bool, requires_item: &str, carried: bool) -> String {
    if !requires_item.is_empty() && !carried {
        return "Needs a tool you haven't found".into();
    }
    if hint.is_empty() {
        return if affordable {
            "Open".into()
        } else {
            "Needs tools or pool".into()
        };
    }
    if affordable {
        hint.to_string()
    } else {
        format!("Needs {hint}")
    }
}

fn action_list(
    k: &Kit,
    label: &str,
    key: &str,
    owner: &Value,
    path: &'static str,
    field: &'static str,
    prefix: &str,
) -> El {
    let rows = array(owner, key);
    if rows.is_empty() {
        return col();
    }
    let mut block = col().w_full().gap(6.0).child(shell::kicker(k, label));
    for row in rows {
        let id = string(&row, "id");
        if id.is_empty() {
            continue;
        }
        // Examine gates that are already open stay as scenery labels, not buttons.
        if field == "feature" && !truth(&row, "closer") && row.get("closer").is_some() {
            continue;
        }
        let name = {
            let named = string(&row, "name");
            if named.is_empty() { id.clone() } else { named }
        };
        let hint = string(&row, "hint");
        let affordable = row
            .get("affordable")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let requires_item = string(&row, "requires_item");
        let gated = field == "feature"
            && (!hint.is_empty() || row.get("cost").is_some() || !requires_item.is_empty());
        let sent = id.clone();
        let path = path.to_string();
        let field = field.to_string();
        if gated {
            let face_hint = closer_face_hint(
                &hint,
                affordable,
                &requires_item,
                player_carries(owner, &requires_item),
            );
            block = block.child(
                play_face(k, &name, &face_hint, Face::ready(affordable))
                    .on_press(move |s: &mut Studio| {
                        let mut body = serde_json::Map::new();
                        body.insert(field.clone(), Value::String(sent.clone()));
                        s.desk_act(&path, Value::Object(body));
                    })
                    .key(format!("{prefix}-{id}")),
            );
            continue;
        }
        block = block.child(
            Button::new(name)
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    let mut body = serde_json::Map::new();
                    body.insert(field.clone(), Value::String(sent.clone()));
                    s.desk_act(&path, Value::Object(body));
                })
                .build(k)
                .key(format!("{prefix}-{id}")),
        );
    }
    block
}

fn scenario_journal(s: &Studio, k: &Kit, state: &Value, codex: &Value) -> El {
    let aims = array(state, "objectives");
    let notes = codex
        .get("scenario")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_else(|| array(state, "journal"));
    if aims.is_empty() && notes.is_empty() {
        return shell::prose(k, "Nothing written for this port yet.");
    }
    let mut column = col().w_full().gap(12.0);
    if !aims.is_empty() {
        column = column.child(journal_heading(k, "Aims"));
        for aim in aims {
            let name = string(&aim, "name");
            if name.is_empty() {
                continue;
            }
            let id = format!("aim:{name}");
            let status = {
                let status = string(&aim, "status");
                if status.is_empty() {
                    "open".into()
                } else {
                    status
                }
            };
            column = column.child(journal_row(
                s,
                k,
                &id,
                &name.to_uppercase(),
                &status.to_uppercase(),
                journal_prose(k, &string(&aim, "description")),
                "",
            ));
        }
    }
    if !notes.is_empty() {
        column = column
            .child(journal_heading(k, "Entries"))
            .child(entry_rows(s, k, &notes));
    }
    column
}

fn gear_journal(s: &Studio, k: &Kit, rows: Option<&Value>) -> El {
    let rows = rows.and_then(Value::as_array).cloned().unwrap_or_default();
    if rows.is_empty() {
        return shell::prose(k, "Nothing written for this port yet.");
    }
    let mut kinds = Vec::new();
    for row in &rows {
        let kind = string(row, "kind");
        let kind = if kind.is_empty() { "item".into() } else { kind };
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    let filter = if s.desk_gear.is_empty() {
        "all"
    } else {
        s.desk_gear.as_str()
    };
    let mut chips = row()
        .w_full()
        .gap(6.0)
        .child(gear_chip(k, "All", "all", filter == "all"));
    for kind in &kinds {
        let on = filter == kind;
        chips = chips.child(gear_chip(k, kind, kind, on));
    }
    let shown: Vec<Value> = rows
        .into_iter()
        .filter(|row| {
            filter == "all"
                || string(row, "kind") == filter
                || (string(row, "kind").is_empty() && filter == "item")
        })
        .collect();
    col()
        .w_full()
        .gap(8.0)
        .child(chips)
        .child(entry_rows(s, k, &shown))
}

fn gear_chip(k: &Kit, label: &str, kind: &str, on: bool) -> El {
    let stored = kind.to_string();
    let key_name = stored.clone();
    col()
        .px(10.0)
        .py(6.0)
        .radius(999.0)
        .border(
            1.0,
            if on {
                shell::color("#C6A15A").alpha(0.55)
            } else {
                shell::color("#E8DCC8").alpha(0.16)
            },
        )
        .child(
            text(label.to_uppercase())
                .font(TextStyle {
                    weight: 650.0,
                    size: 10.0,
                    tracking: 0.6,
                    ..k.ty.small
                })
                .color(if on {
                    shell::cream()
                } else {
                    shell::color("#7a6f62")
                }),
        )
        .on_press(move |s: &mut Studio| s.desk_gear = stored.clone())
        .key(format!("journal-gear-{key_name}"))
}

fn help_journal(k: &Kit, system: &Value) -> El {
    let help = system.get("help").cloned().unwrap_or(Value::Null);
    let play = array(&help, "play");
    let run = array(&help, "run");
    if play.is_empty() && run.is_empty() {
        return shell::prose(k, "No play/run guide for this ruleset yet.");
    }
    let name = {
        let named = string(system, "name");
        if named.is_empty() {
            string(system, "id")
        } else {
            named
        }
    };
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(journal_heading(k, &name))
        .child(shell::prose(
            k,
            "How to play and run these procedures at this table.",
        ));
    if !play.is_empty() {
        column = column
            .child(journal_heading(k, "How to play"))
            .child(help_rows(k, &play));
    }
    if !run.is_empty() {
        column = column
            .child(journal_heading(k, "How to run"))
            .child(help_rows(k, &run));
    }
    column
}

fn help_rows(k: &Kit, rows: &[Value]) -> El {
    let mut column = col().w_full().gap(8.0);
    for row in rows {
        column = column.child(
            col()
                .w_full()
                .gap(4.0)
                .padding(12.0)
                .radius(4.0)
                .fill(shell::color("#243447"))
                .child(kicker_line(k, &string(row, "title").to_uppercase()))
                .child(shell::prose(k, &string(row, "text"))),
        );
    }
    column
}

fn entry_list(s: &Studio, k: &Kit, rows: Option<&Value>, label: &str) -> El {
    let rows = rows.and_then(Value::as_array).cloned().unwrap_or_default();
    if rows.is_empty() {
        return shell::prose(k, "Nothing written for this port yet.");
    }
    let _ = label;
    entry_rows(s, k, &rows)
}

pub(crate) fn kit_card_for(
    s: &Studio,
    k: &Kit,
    system: &Value,
    kind: &str,
    row: &Value,
    scale: f32,
    health: Option<(i64, i64)>,
) -> El {
    kit_card(s, k, system, kind, row, scale, health)
}

fn kit_card(
    s: &Studio,
    k: &Kit,
    system: &Value,
    kind: &str,
    row: &Value,
    scale: f32,
    health: Option<(i64, i64)>,
) -> El {
    let face = cards::face_from(system, kind);
    let raw = string(row, "art");
    let art = crate::pictures::open_scenario_art_at(&raw, face.w * scale)
        .or_else(|| portrait_art(s, &raw));
    let look = cards::Look {
        scale,
        design: false,
        selected: None,
        art: art.as_ref(),
        health,
    };
    cards::card(k, &face, Some(row), &look)
}

/// Every foe the player has met, as its ruleset's enemy card with what they have learned.
fn enemy_journal(s: &Studio, k: &Kit, state: &Value, rows: Option<&Value>) -> El {
    let rows = rows.and_then(Value::as_array).cloned().unwrap_or_default();
    if rows.is_empty() {
        return shell::prose(k, "No foes met yet. Anything you face is filed here.");
    }
    let system = state.get("system").cloned().unwrap_or(Value::Null);
    let mut column = col().w_full().gap(16.0);
    for foe in rows {
        let id = string(&foe, "id");
        let title = string(&foe, "title");
        let mark = journal_status_mark(&string(&foe, "status"));
        let mut head = row()
            .w_full()
            .items_center()
            .gap(8.0)
            .child(journal_heading(k, &title).grow(1.0).min_w(0.0));
        if !mark.is_empty() {
            head = head.child(
                text(mark.to_uppercase())
                    .font(TextStyle {
                        weight: 750.0,
                        size: 10.0,
                        tracking: 0.8,
                        ..k.ty.small
                    })
                    .color(shell::color("#C6A15A")),
            );
        }
        let sent = id.clone();
        let review = !mark.is_empty();
        let mut entry = col().w_full().gap(10.0).items_center().child(head).child(
            kit_card(s, k, &system, "enemies", &foe, 0.9, None)
                .on_press(move |s: &mut Studio| {
                    if review {
                        s.desk_act("/api/journal/review", serde_json::json!({ "id": sent }));
                    }
                })
                .help(if review { "Mark as read" } else { "" }),
        );
        let text_body = string(&foe, "text");
        if !text_body.is_empty() {
            entry = entry.child(journal_prose(k, &text_body));
        }
        for extra in array(&foe, "expansions") {
            let line = string(&extra, "text");
            if !line.is_empty() {
                entry = entry.child(journal_prose(k, &line));
            }
        }
        column = column.child(entry.key(format!("journal-enemy-{id}")));
    }
    column
}

fn entry_rows(s: &Studio, k: &Kit, rows: &[Value]) -> El {
    let system = desk_state(s)
        .and_then(|state| state.get("system"))
        .cloned()
        .unwrap_or(Value::Null);
    let mut column = col().w_full().gap(8.0);
    for row in rows {
        let title = {
            let named = string(row, "title");
            if named.is_empty() {
                string(row, "name")
            } else {
                named
            }
        };
        let text = string(row, "text");
        if title.is_empty() && text.is_empty() {
            continue;
        }
        let id = {
            let id = string(row, "id");
            if id.is_empty() { title.clone() } else { id }
        };
        let kind = string(row, "kind");
        let page = string(row, "page");
        let mut body = col().w_full().gap(8.0);
        let carded = string(row, "section") == "gear";
        if carded {
            body = body
                .items_center()
                .child(kit_card(s, k, &system, "items", row, 0.85, None));
        }
        if !page.is_empty() {
            let plate_title = {
                let named = string(row, "page_name");
                if named.is_empty() {
                    title.clone()
                } else {
                    named
                }
            };
            body = body.child(letter_plate(k, &plate_title, &page));
        }
        if !text.is_empty() && !carded {
            body = body.child(journal_prose(k, &text));
        }
        for extra in array(row, "expansions") {
            let line = string(&extra, "text");
            if !line.is_empty() {
                body = body.child(journal_prose(k, &line));
            }
        }
        column = column.child(journal_row(
            s,
            k,
            &id,
            &title.to_uppercase(),
            &kind.to_uppercase(),
            body,
            &string(row, "status"),
        ));
    }
    column
}

fn journal_heading(k: &Kit, label: &str) -> El {
    text(label.to_uppercase())
        .font(TextStyle {
            weight: 650.0,
            size: 11.0,
            tracking: 1.4,
            ..k.ty.small
        })
        .color(shell::color("#C6A15A"))
}

fn journal_prose(k: &Kit, body: &str) -> El {
    let mut block = col().w_full().gap(8.0);
    let parts = paras(body);
    if parts.is_empty() && !body.trim().is_empty() {
        block = block.child(shell::prose(k, body.trim()));
    }
    for para in parts {
        block = block.child(
            text(para)
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 15.0,
                    weight: 400.0,
                    ..k.ty.body
                })
                .color(shell::color("#C4B7A4"))
                .wrap(),
        );
    }
    block
}

fn journal_row(
    s: &Studio,
    k: &Kit,
    id: &str,
    title: &str,
    kind: &str,
    body: El,
    status: &str,
) -> El {
    let open = s.journal_open(id);
    let sent = id.to_string();
    let mark = journal_status_mark(status);
    let review = !mark.is_empty();
    let mut head = row()
        .w_full()
        .items_center()
        .gap(8.0)
        .min_h(44.0)
        .px(12.0)
        .py(8.0);
    head = head.child(
        col().grow(1.0).min_w(0.0).child(
            text(title.to_owned())
                .font(TextStyle {
                    weight: 750.0,
                    size: 12.0,
                    tracking: 0.8,
                    ..k.ty.small
                })
                .color(if open || review {
                    shell::cream()
                } else {
                    shell::color("#C4B7A4")
                })
                .wrap(),
        ),
    );
    if review {
        head = head.child(
            text(mark.to_uppercase())
                .font(TextStyle {
                    weight: 750.0,
                    size: 10.0,
                    tracking: 0.8,
                    ..k.ty.small
                })
                .color(shell::color("#C6A15A"))
                .label(mark),
        );
    }
    if !kind.is_empty() {
        head = head.child(
            text(kind.to_owned())
                .font(TextStyle {
                    weight: 650.0,
                    size: 10.0,
                    tracking: 0.6,
                    ..k.ty.small
                })
                .color(shell::color("#7a6f62")),
        );
    }
    head = head.child(
        text(if open { "▴" } else { "▾" })
            .font(TextStyle {
                size: 12.0,
                ..k.ty.small
            })
            .color(shell::color("#7a6f62")),
    );
    let mut card = col()
        .w_full()
        .radius(4.0)
        .fill(shell::color("#243447"))
        .border(
            1.0,
            if review {
                shell::color("#C6A15A").alpha(0.55)
            } else {
                shell::color("#E8DCC8").alpha(0.10)
            },
        )
        .child(head)
        .on_press(move |studio: &mut Studio| {
            let opening = !studio.journal_open(&sent);
            studio.toggle_journal_row(&sent);
            if opening && review && !sent.starts_with("aim:") {
                studio.desk_act("/api/journal/review", serde_json::json!({ "id": sent }));
            }
        })
        .key(format!("journal-row-{id}"));
    if open {
        card = card.child(col().w_full().px(12.0).py(12.0).child(body));
    }
    card
}

fn scored_value(value: &str) -> bool {
    let text = value.trim();
    !text.is_empty() && text.chars().count() <= 8 && !text.contains(' ')
}

/// Short score sets use the Dicebound attribute tiles. Longer lists and
/// sentences use the same card chrome at a reading size.
fn stat_rows(k: &Kit, rows: Vec<(String, String)>) -> El {
    if rows.is_empty() {
        return col();
    }
    let scored = rows.iter().all(|(_, value)| scored_value(value));
    if scored && rows.len() <= 8 {
        return stat_grid(k, rows);
    }
    let mut column = col().w_full().gap(6.0);
    for (name, value) in rows {
        column = column.child(if scored {
            score_card(k, &name, &value)
        } else {
            note_card(k, &name, &value)
        });
    }
    column
}

fn score_card(k: &Kit, name: &str, score: &str) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(10.0)
        .radius(8.0)
        .items_center()
        .fill(shell::color("#2a2622"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.12))
        .child(
            text(name.to_uppercase())
                .font(TextStyle {
                    weight: 700.0,
                    size: 11.0,
                    tracking: 0.6,
                    ..k.ty.small
                })
                .color(shell::color("#C6A15A"))
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(score.to_owned())
                .font(TextStyle {
                    family: Family::Named("IM FELL English"),
                    size: 18.0,
                    weight: 400.0,
                    ..k.ty.body_medium
                })
                .color(shell::cream()),
        )
}

fn note_card(k: &Kit, title: &str, body: &str) -> El {
    let mut card = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .padding(10.0)
        .radius(8.0)
        .fill(shell::color("#2a2622"))
        .border(1.0, shell::color("#E8DCC8").alpha(0.12));
    if !title.is_empty() {
        card = card.child(kicker_line(k, &title.to_uppercase()));
    }
    if !body.is_empty() {
        card = card.child(shell::prose(k, body));
    }
    card
}

fn sheet_notes(k: &Kit, rows: &[String]) -> El {
    let mut column = col().w_full().gap(6.0);
    for row in rows {
        if !row.is_empty() {
            column = column.child(note_card(k, "", row));
        }
    }
    column
}

fn lines(k: &Kit, rows: &[String]) -> El {
    let mut column = col().w_full().gap(2.0);
    for row in rows {
        if !row.is_empty() {
            column = column.child(shell::prose(k, row));
        }
    }
    column
}

fn check_line(check: &Value) -> String {
    let ability = string(check, "ability");
    let roll = number(check, "roll");
    let total = number(check, "total");
    let outcome = string(check, "outcome");
    let shown = if roll.is_empty() { total } else { roll };
    format!(
        "{}  {}  {}",
        if ability.is_empty() {
            "Check".into()
        } else {
            ability
        },
        shown,
        outcome
    )
}

fn label_of(system: &Value, key: &str, fallback: &str) -> String {
    system
        .get("labels")
        .and_then(|labels| labels.get(key))
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(fallback)
        .to_string()
}

fn string(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn number(value: &Value, key: &str) -> String {
    value.get(key).map(value_text).unwrap_or_default()
}

fn int_of(value: &Value, key: &str) -> i64 {
    value.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn value_text(value: &Value) -> String {
    match value {
        Value::Number(n) => n.to_string(),
        Value::String(text) => text.clone(),
        Value::Bool(on) => on.to_string(),
        _ => String::new(),
    }
}

fn truth(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn truth_false(value: &Value, key: &str) -> bool {
    value.get(key) == Some(&Value::Bool(false))
}

fn array(value: &Value, key: &str) -> Vec<Value> {
    value
        .get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn array_strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(|row| match row {
                    Value::String(text) => Some(text.clone()),
                    Value::Object(_) => {
                        let name = string(row, "name");
                        if name.is_empty() { None } else { Some(name) }
                    }
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

fn pairs(value: Option<&Value>) -> Vec<(String, String)> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut rows: Vec<_> = map
        .iter()
        .map(|(key, item)| (key.clone(), value_text(item)))
        .filter(|(_, text)| !text.is_empty())
        .collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    rows
}

fn slug(value: &str) -> String {
    value
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

#[cfg(test)]
mod die_spend_tests {
    use super::*;
    use serde_json::json;

    fn shown() -> Vec<Value> {
        vec![
            json!({"die": "iron", "value": 1, "face": {"Brawn": 1}}),
            json!({"die": "glass", "value": 2, "face": {"Vision": 1}}),
            json!({"die": "bone", "value": 1, "face": {"Brawn": 2}}),
            json!({"die": "ash", "value": 3, "face": {}}),
        ]
    }

    fn pools(
        now: Value,
    ) -> (
        std::collections::HashMap<String, i64>,
        std::collections::HashMap<String, i64>,
    ) {
        let opened = int_map(Some(&json!({"Brawn": 3, "Vision": 1})));
        (int_map(Some(&now)), opened)
    }

    #[test]
    fn an_omen_the_story_tells_has_one_card() {
        let bells = json!({"kind": "omen", "d20": 9, "name": "Sudden Bells", "tier": "Jinx"});
        let state = json!({"last_omen": bells});
        let told = json!({"role": "gm", "text": "Bells crash in the skull.", "meta": bells});
        let look = json!({"role": "gm", "text": "Fog.", "meta": {"kind": "glance"}});
        assert!(super::omen_in_story(&state, &[told.clone(), look.clone()]));
        // One with no line of its own keeps the card above the story.
        assert!(!super::omen_in_story(&state, &[look]));
        let older = json!({"role": "gm", "text": "Cold.", "meta": {"kind": "omen", "d20": 4, "name": "Chill"}});
        assert!(!super::omen_in_story(&state, &[told, older]));
    }

    #[test]
    fn omens_mark_the_faces_they_hurt() {
        let pc = json!({"ailments": [
            {"does": "damage-face:Brawn", "undo": {"die": "iron", "index": 2, "face": {"Brawn": 1}}},
            {"does": "damage-face:Vision", "undo": {"die": "glass", "index": 0, "face": {"Vision": 1}}},
            {"does": "curse-blank", "undo": {"die": "bone", "index": 3}},
            {"does": "d20-1"},
        ]});
        let hurt = face_damage(&pc);
        assert_eq!(hurt.len(), 3);
        let iron = &hurt[&("iron".to_string(), 2)];
        assert_eq!(iron.wear, dice::Wear::Cracked);
        assert_eq!(iron.restored, Some(json!({"Brawn": 1})));
        assert_eq!(hurt[&("glass".to_string(), 0)].wear, dice::Wear::Dulled);
        let bone = &hurt[&("bone".to_string(), 3)];
        assert_eq!(bone.wear, dice::Wear::Cursed);
        assert!(bone.restored.is_none());
        let landed = json!({"die": "iron", "value": 3});
        assert!(face_at(&hurt, &landed).is_some(), "value 3 is face index 2");
        assert!(face_at(&hurt, &json!({"die": "iron", "value": 1})).is_none());
    }

    #[test]
    fn blank_faces_are_recognised() {
        assert!(face_is_blank(None));
        assert!(face_is_blank(Some(&json!({}))));
        assert!(face_is_blank(Some(&json!({"Brawn": 0}))));
        assert!(!face_is_blank(Some(&json!({"Brawn": 1}))));
    }

    #[test]
    fn unspent_dice_stay_open() {
        let shown = shown();
        let (pool, opened) = pools(json!({"Brawn": 3, "Vision": 1}));
        let uses = die_uses(&shown, &pool, &opened, &std::collections::HashMap::new());
        assert!(uses.iter().all(|die| die.state == DieUse::Open));
        assert!(!uses[3].pays);
    }

    #[test]
    fn one_spent_brawn_marks_the_first_die_used() {
        let shown = shown();
        let (pool, opened) = pools(json!({"Brawn": 2, "Vision": 1}));
        let uses = die_uses(&shown, &pool, &opened, &std::collections::HashMap::new());
        assert_eq!(uses[0].state, DieUse::Spent);
        assert_eq!(uses[1].state, DieUse::Open);
        assert_eq!(uses[2].state, DieUse::Open);
    }

    #[test]
    fn a_face_with_points_left_reads_as_part_used() {
        let shown = shown();
        let (pool, opened) = pools(json!({"Brawn": 1, "Vision": 1}));
        let uses = die_uses(&shown, &pool, &opened, &std::collections::HashMap::new());
        assert_eq!(uses[0].state, DieUse::Spent);
        assert_eq!(uses[2].state, DieUse::Partial);
    }

    #[test]
    fn a_staged_cost_marks_the_die_that_will_pay() {
        let shown = shown();
        let (pool, opened) = pools(json!({"Brawn": 3, "Vision": 1}));
        let mut pending = std::collections::HashMap::new();
        pending.insert("Vision".into(), 1);
        let uses = die_uses(&shown, &pool, &opened, &pending);
        assert_eq!(uses[1].state, DieUse::Spending);
        assert_eq!(uses[0].state, DieUse::Open);
        assert!(!pool_is_spent(&uses));
    }

    #[test]
    fn the_pool_is_spent_only_when_every_paying_die_is_used() {
        let shown = shown();
        let (pool, opened) = pools(json!({}));
        let uses = die_uses(&shown, &pool, &opened, &std::collections::HashMap::new());
        assert!(pool_is_spent(&uses));
        assert_eq!(uses[3].state, DieUse::Open);
    }
}

#[cfg(test)]
mod scene_feel_tests {
    use super::{scene_air, scene_light};

    #[test]
    fn the_place_says_how_it_looks_and_what_is_lighting_it() {
        assert_eq!(scene_air("dim"), "Dim");
        assert_eq!(scene_light("dim", 2), "Lantern");
        assert_eq!(scene_air("darkness"), "Pitch dark");
        assert_eq!(scene_light("darkness", 1), "Candle");
        assert_eq!(scene_air("fog"), "Thick fog");
        assert_eq!(scene_light("fog", 0), "");
        assert_eq!(scene_air("lit"), "Well lit");
        assert_eq!(scene_light("lit", 2), "");
        assert_eq!(scene_air(""), "");
    }

    #[test]
    fn the_light_button_needs_a_means_to_light() {
        use super::light_toggle_help;
        use serde_json::json;
        assert!(!light_toggle_help(&json!({"light": 2, "lit": true})).0);
        assert!(!light_toggle_help(&json!({"light": 2, "lit": false, "can_light": true})).0);
        let (blocked, help) =
            light_toggle_help(&json!({"light": 2, "lit": false, "can_light": false}));
        assert!(blocked);
        assert!(help.starts_with("You have nothing to light it with"));
    }

    #[test]
    fn the_light_row_shows_the_sum_and_its_parts() {
        use super::scene_light_reading;
        use serde_json::json;
        let part = |label: &str, light: i64| json!({"label": label, "light": light});
        let fog_lantern = json!({"light": 1, "level": "dim",
                                 "parts": [part("fog", -1), part("Dock Lantern", 2)]});
        assert_eq!(
            scene_light_reading(&fog_lantern),
            "Dim · +1 (fog -1, Dock Lantern +2)"
        );
        let dark = json!({"light": -2, "level": "darkness", "parts": [part("darkness", -2)]});
        assert_eq!(scene_light_reading(&dark), "Darkness · -2");
        let pitch = json!({"light": -3, "level": "pitch",
                           "parts": [part("darkness", -2), part("fog", -1)]});
        assert_eq!(
            scene_light_reading(&pitch),
            "Pitch black · -3 (darkness -2, fog -1)"
        );
        let stacked = json!({"light": 0, "level": "dim", "parts": [
            part("darkness", -2), part("fog", -1), part("Dock Lantern", 2), part("Candle", 1)]});
        assert_eq!(
            scene_light_reading(&stacked),
            "Dim · 0 (darkness -2, fog -1, Dock Lantern +2, Candle +1)"
        );
        let put_out = json!({"light": -1, "level": "fog", "parts": [
            {"label": "lit", "light": 0, "note": "smothered"}, part("fog", -1),
            {"label": "Dock Lantern", "light": 0, "note": "unlit"}]});
        assert_eq!(
            scene_light_reading(&put_out),
            "Fog · -1 (lit, smothered, fog -1, Dock Lantern unlit)"
        );
        assert_eq!(scene_light_reading(&json!({"light": null})), "");
    }
}

#[cfg(test)]
mod reveal_tests {
    use super::*;
    use rune::{Env, Runtime};
    use serde_json::json;

    fn desk() -> Runtime<Studio> {
        let mut studio = Studio::sample();
        studio.surface = crate::model::Surface::Desk;
        studio.desk_face = DeskFace::Player;
        studio.table_state = Some(json!({
            "seated": true,
            "scenario": "The Bell's Red Requiem",
            "system": {"rail": {"play": "Play", "you": "You"}, "layout": {"player": {"play": []}}},
            "pc": {"id": "pc", "name": "Charles Mayhew"},
            "present": [{"name": "The Skiffman"}],
            "transcript": [
                {"role": "player", "who": "Charles Mayhew", "seat": "pc", "text": "Anything to help me?"},
                {"role": "gm", "text": "The Skiffman's hand tightens on the blade at his hip.",
                 "bubbles": [{"who": "The Skiffman", "text": "Only this knife, and it stays with me."}]},
                {"role": "npc", "who": "The Skiffman", "text": "\"Get back in the skiff.\""}
            ]
        }));
        studio.desk_typed_primed = true;
        let mut rt = Runtime::new(
            studio,
            crate::view,
            (1200.0, 900.0),
            Env {
                system_dark: true,
                scale: 2.0,
            },
        );
        advance_typewriter(&mut rt.state);
        rt.invalidate();
        rt.frame(0.0);
        rt
    }

    fn typed_for(rt: &mut Runtime<Studio>, ms: u128) {
        let ago = std::time::Duration::from_millis(ms as u64);
        rt.state.desk_type_at = web_time::Instant::now().checked_sub(ago);
        begin_reveal_clock();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn a_turn_writes_its_narration_before_its_dialogue_and_the_next_entry_waits() {
        let mut rt = desk();
        assert!(
            rt.find("desk-typing").is_some(),
            "the narration is being written"
        );
        assert!(
            rt.find("desk-typing/said-0").is_none(),
            "his line waits for the narration"
        );
        assert!(
            rt.find("desk-turn-2").is_none(),
            "the next entry waits for this one"
        );

        let prose = typed_ms("The Skiffman's hand tightens on the blade at his hip.");
        typed_for(&mut rt, prose + 40);
        assert!(
            rt.find("desk-typing/said-0").is_some(),
            "his line starts once the narration is done"
        );
        assert!(rt.find("desk-turn-2").is_none());
        assert!(
            !rt.state.desk_type_key.is_empty(),
            "the turn is still writing his line"
        );

        let (x, y) = rt.find("desk-typing").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.find("desk-turn-1/said-0").is_some(),
            "a press finishes the turn"
        );
        assert!(
            rt.find("desk-turn-2").is_none(),
            "the next entry still writes in its turn"
        );

        advance_typewriter(&mut rt.state);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(
            rt.find("desk-typing").is_some(),
            "then the next entry writes"
        );
    }

    #[test]
    fn a_fight_played_with_buttons_reaches_the_narrative() {
        let mut rt = desk();
        let said = |kind: &str, text: &str, d20: Value| {
            json!({"role": "system", "text": text,
                   "meta": {"kind": kind, "d20": d20, "attacker_name": "Red Townsman"}})
        };
        let state = rt.state.table_state.as_mut().unwrap();
        state["transcript"].as_array_mut().unwrap().extend([
            said(
                "enemy_attack",
                "Red Townsman strikes: d20 14 vs AC 10 → hit, 2 damage.",
                json!(14),
            ),
            said("roll_round", "Rolled iron → Brawn 1.", Value::Null),
            said("strike", "Bare fist: d20 6 vs AC 8 → miss.", json!(6)),
            said("death", "Your mind gives out. You die.", Value::Null),
        ]);
        rt.state.desk_typed_primed = false;
        rt.invalidate();
        rt.frame(0.0);
        // Three lines were there. The blow, the punch and the death follow; the pool does not.
        assert!(
            rt.find("desk-turn-5").is_some(),
            "every blow and the death are told"
        );
        assert!(
            rt.find("desk-turn-6").is_none(),
            "the pool roll stays in the log"
        );
    }

    #[test]
    fn the_players_line_mirrors_an_npc_with_their_tile_on_the_right() {
        let mut rt = desk();
        rt.state.desk_story = "narrative".into();
        rt.state.desk_typed_primed = false;
        rt.invalidate();
        rt.frame(0.0);
        let mark = rt.find("desk-turn-0/speech-mark").expect("player tile");
        let copy = rt.find("desk-turn-0/speech-copy").expect("player line");
        assert!(
            mark.0 > copy.0,
            "the player's tile sits right of their line"
        );
        let npc_mark = rt.find("desk-turn-1/said-0/speech-mark").expect("npc tile");
        let npc_copy = rt.find("desk-turn-1/said-0/speech-copy").expect("npc line");
        assert!(npc_mark.0 < npc_copy.0, "an NPC's tile sits left of theirs");
        let row = rt.state.table_state.as_ref().unwrap()["transcript"][0].clone();
        let (who, art) = player_identity(&rt.state, &row);
        assert_eq!(who, "Charles Mayhew");
        assert!(art.is_none(), "no picture falls back to initials");
        assert_eq!(initials(&who), initials("Charles Mayhew"));
    }
}
