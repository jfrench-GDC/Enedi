//! Native Table Designer. The preview reads the open Rules draft, never the live session.

use rune::{El, Icon, PointerEvent, col, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Value, json};

use crate::icons;
use crate::model::{
    Book, DeskFace, KernelSpec, ScreenBlock, ScreenInsertion, ScreenZone, Selection, Studio,
};
use crate::shell;

const ACCENT: &str = "#C6A15A";
const PANEL: &str = "#121A24";

#[derive(Clone)]
struct ComponentDrag {
    book: String,
    face: DeskFace,
    id: String,
}

#[derive(Clone)]
enum Target {
    Boundary(ScreenInsertion),
    Card(ScreenInsertion),
}

impl Target {
    fn zone(&self) -> &str {
        match self {
            Self::Boundary(at) | Self::Card(at) => &at.zone,
        }
    }

    fn insertion(&self, point: PointerEvent) -> ScreenInsertion {
        match self {
            Self::Boundary(at) => at.clone(),
            Self::Card(at) => ScreenInsertion {
                zone: at.zone.clone(),
                index: at.index + usize::from(point.y >= point.h / 2.0),
            },
        }
    }
}

fn target(el: El, face: DeskFace, target: Target) -> El {
    let hover_target = target.clone();
    let zone = target.zone().to_owned();
    el.accepts_payload(move |s: &Studio, payload| {
        payload
            .downcast_ref::<ComponentDrag>()
            .is_some_and(|source| {
                s.screens
                    && s.designer.face == face
                    && source.face == face
                    && s.book.as_ref() == Some(&source.book)
                    && s.screen_block_can_move(face, &source.id, &zone)
            })
    })
    .on_payload_hover(move |s: &mut Studio, event, _| {
        if let Some(point) = event.point() {
            s.designer.hover = Some(hover_target.insertion(point));
        } else {
            s.designer.hover = None;
        }
    })
    .on_payload_drop_as(move |s: &mut Studio, source: &ComponentDrag, point, _| {
        s.place_screen_block(source.face, &source.id, &target.insertion(point));
        s.designer.hover = None;
    })
}

fn source(el: El, book: &Book, face: DeskFace, block: &ScreenBlock) -> El {
    let title = block.title.clone();
    el.drag_payload(ComponentDrag {
        book: book.id.clone(),
        face,
        id: block.id.clone(),
    })
    .drag_preview_label(block.title.clone())
    .on_payload_drag_start(move |s: &mut Studio, _, _| s.designer.dragging = Some(title.clone()))
    .on_payload_drag_end(|s: &mut Studio, _, _| {
        s.designer.dragging = None;
        s.designer.hover = None;
    })
}

pub(super) fn workspace(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
    let face = s.designer.face;
    let tabs = tabs(book, face);
    let zone = tabs
        .iter()
        .find(|(zone, _)| zone.id == s.designer.tab)
        .or_else(|| tabs.first())
        .map(|(zone, _)| *zone);
    let status = s
        .designer
        .dragging
        .as_ref()
        .map_or_else(|| s.status.clone(), |title| format!("Dragging {title}"));
    let face_button = |label, pick| {
        Button::new(label)
            .variant(if face == pick {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Outline
            })
            .on_press(move |s: &mut Studio| s.select_screen_face(pick))
            .build(k)
            .press_on_return()
    };
    let controls = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .child(face_button("Player", DeskFace::Player).key("designer-player"))
        .child(face_button("GM", DeskFace::Gm).key("designer-gm"))
        .child(
            Button::new("Undo layout")
                .variant(ButtonVariant::Outline)
                .disabled(!s.designer.can_undo(&book.id))
                .on_press(Studio::undo_screen_layout)
                .build(k)
                .press_on_return()
                .key("designer-undo"),
        )
        .child(
            Button::new("Table settings")
                .variant(ButtonVariant::Outline)
                .pressed(s.inspector.is_open())
                .on_press(|s: &mut Studio| {
                    let settings = s.drafts.get("@table.side").map(|edit| edit.text.as_str())
                        != Some("canvas");
                    s.draft_mut("@table.side").text = if settings {
                        "canvas".into()
                    } else {
                        "settings".into()
                    };
                    s.inspector.set_open(true);
                })
                .build(k)
                .press_on_return()
                .key("designer-settings"),
        );
    let view = s
        .drafts
        .get("@screens.view")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let body = if matches!(view.as_str(), "availability" | "dice" | "wording" | "help") {
        reference(s, k, book, &view)
    } else {
        row()
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(12.0)
            .child(preview(s, k, book, face, &tabs, zone).grow(1.0).min_w(0.0))
            .child(
                palette(s, k, book, face, zone)
                    .w(184.0)
                    .min_w(133.0)
                    .shrink(),
            )
    };
    col()
        .key("table-designer")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .fill(crate::paper::paper())
        .padding(16.0)
        .gap(10.0)
        .child(crate::paper::hero(
            &shell::paper_kit(),
            "Presentation / Dicebound",
            "Table Designer",
        ))
        .child(shell::prose(
            &shell::paper_kit(),
            "Preview with sample data. Save to publish the layout to the table.",
        ))
        .child(controls)
        .child(view_row(k, &view))
        .child(hide_row(s, k, book, face))
        .child(body)
        .child(
            text(status)
                .color(shell::paper_kit().c.text_muted)
                .font(k.ty.small)
                .wrap(),
        )
        .on_key(|s: &mut Studio, event, _| {
            if event.is_command('z')
                && !event.mods.shift
                && s.book.as_ref().is_some_and(|id| s.designer.can_undo(id))
            {
                s.undo_screen_layout();
                return true;
            }
            false
        })
}

fn view_row(k: &Kit, current: &str) -> El {
    let pick = |label: &str, id: &str| {
        let id = id.to_string();
        let key = format!("designer-view-{id}");
        Button::new(label)
            .variant(if current == id {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Outline
            })
            .on_press(move |s: &mut Studio| {
                if id == "player" {
                    s.select_screen_face(DeskFace::Player);
                    s.draft_mut("@screens.view").text.clear();
                } else if id == "gm" {
                    s.select_screen_face(DeskFace::Gm);
                    s.draft_mut("@screens.view").text.clear();
                } else {
                    s.draft_mut("@screens.view").text = id.clone();
                }
            })
            .build(k)
            .press_on_return()
            .key(key)
    };
    row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .child(pick("Player", "player"))
        .child(pick("GM", "gm"))
        .child(pick("Availability", "availability"))
        .child(pick("Dice", "dice"))
        .child(pick("Wording", "wording"))
        .child(pick("Help", "help"))
}

/// Hide sits in the page, not the preview's own scroll, so it can be used without a drag.
fn hide_row(s: &Studio, k: &Kit, book: &Book, face: DeskFace) -> El {
    let zones = book.screens.zones(face);
    let zone = zones
        .iter()
        .find(|zone| zone.id == s.designer.tab && zone.id != "off")
        .or_else(|| zones.iter().find(|zone| zone.id != "off"));
    let Some(zone) = zone else {
        return row();
    };
    if zones.iter().all(|zone| zone.id != "off") {
        return row();
    }
    let mut line = row().key("designer-hide").w_full().gap(6.0).flex_wrap();
    for block in &zone.blocks {
        let id = block.id.clone();
        let key = format!("designer-hide-{id}");
        let title = block.title.clone();
        line = line.child(
            Button::new(format!("Hide {title}"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    let len = s
                        .open_book_doc()
                        .and_then(|book| {
                            book.screens
                                .zones(face)
                                .iter()
                                .find(|zone| zone.id == "off")
                        })
                        .map(|zone| zone.blocks.len())
                        .unwrap_or(0);
                    s.place_screen_block(
                        face,
                        &id,
                        &ScreenInsertion {
                            zone: "off".into(),
                            index: len,
                        },
                    );
                })
                .build(k)
                .press_on_return()
                .key(key),
        );
    }
    line
}

fn reference(s: &Studio, k: &Kit, book: &Book, view: &str) -> El {
    match view {
        "dice" => dice_view(k, book),
        "wording" => wording_view(k, book),
        "help" => help_view(k),
        _ => availability(s, k, book),
    }
}

fn procedure_link(k: &Kit, label: &str, id: &'static str) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| {
            crate::find::remember(s);
            s.show_engine_procedures();
            crate::procedure_ui::open_procedure(s, id);
        })
        .build(k)
        .press_on_return()
        .key(format!("designer-open-{id}"))
}

fn availability(s: &Studio, k: &Kit, book: &Book) -> El {
    if s.compiles_from_rules() {
        return plan_availability(s, k, book);
    }
    col()
        .key("designer-availability")
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Availability"))
        .child(shell::prose(
            k,
            "Which verbs a seat can use is the engine's. Hiding a component does not take the reaction away from the person it belongs to.",
        ))
        .child(procedure_link(k, "Check availability", "gate"))
        .child(procedure_link(k, "Open a turn", "open_pool"))
        .child(procedure_link(k, "Spend a reaction", "counter"))
        .child(shell::prose(k, "Settle and resume is the table's resolve, after that reaction.").key("designer-settle-resume"))
}

fn plan_availability(s: &Studio, k: &Kit, book: &Book) -> El {
    let mut column = col()
        .key("designer-availability")
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Availability"))
        .child(shell::prose(
            k,
            "The actions a seat can start are the plan's. A hidden prompt still has a standard answer.",
        ))
        .child(crate::compiler_status::notice(s, k, "designer"));
    // The compiled ruleset still lists the action when this layout shelves the control.
    // Seat offers are separate: a player is not offered an action the layout hides.
    let Some(actions) = crate::compiler_status::authored(s) else {
        return column;
    };
    if actions.is_empty() {
        column =
            column.child(shell::prose(k, "No published action yet.").key("designer-actions-empty"));
    } else {
        let names = actions
            .iter()
            .map(|(_, label)| label.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        column = column
            .child(shell::prose(k, &format!("Actions: {names}")).key("designer-bind-actions"));
        for (id, label) in actions {
            column = column.child(plan_link(k, label, id));
        }
    }
    if prompt_is_hidden(book, s.designer.face) {
        column = column.child(
            shell::prose(
                k,
                "This layout has no control for that prompt. A standard answer stays available.",
            )
            .key("designer-fallback"),
        );
    }
    column
}

fn plan_link(k: &Kit, label: String, id: String) -> El {
    let key = format!("designer-open-{id}");
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .on_press(move |s: &mut Studio| {
            crate::find::remember(s);
            s.show_engine_procedures();
            crate::procedure_ui::open_procedure(s, &id);
        })
        .build(k)
        .press_on_return()
        .key(key)
}

fn book_compiles(book: &Book) -> bool {
    !book.built_in
        && book.kernels.is_none()
        && !matches!(
            book.runtime_status.as_str(),
            "declarative" | "authored" | "builtin" | "invalid"
        )
}

fn procedure_rows(book: &Book) -> Vec<&Value> {
    book.mechanics
        .get("procedures")
        .and_then(|doc| doc.get("procedures"))
        .and_then(|value| value.as_array())
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn prompt_is_hidden(book: &Book, face: DeskFace) -> bool {
    let mut needs_actions = false;
    let mut needs_reactions = false;
    for row in procedure_rows(book) {
        walk_prompts(row.get("steps"), &mut needs_actions, &mut needs_reactions);
    }
    let placed = |id: &str| {
        book.screens
            .zones(face)
            .iter()
            .any(|zone| zone.id != "off" && zone.blocks.iter().any(|block| block.id == id))
    };
    (needs_actions && !placed("actions") && !placed("authored_actions"))
        || (needs_reactions && !placed("reactions"))
}

fn walk_prompts(steps: Option<&Value>, needs_actions: &mut bool, needs_reactions: &mut bool) {
    let Some(steps) = steps.and_then(|value| value.as_array()) else {
        return;
    };
    for step in steps {
        match step.get("op").and_then(|value| value.as_str()) {
            Some("choice") => *needs_actions = true,
            Some("wait")
                if step.get("optional").and_then(|value| value.as_bool()) != Some(true) =>
            {
                if step.get("kind").and_then(|value| value.as_str()) == Some("reaction") {
                    *needs_reactions = true;
                } else {
                    *needs_actions = true;
                }
            }
            _ => {}
        }
        for key in ["steps", "then", "else"] {
            walk_prompts(step.get(key), needs_actions, needs_reactions);
        }
    }
}

fn plan_chips(k: &Kit, actions: &[(String, String)]) -> El {
    row().w_full().gap(5.0).flex_wrap().children(
        actions
            .iter()
            .map(|(id, label)| {
                col()
                    .px(7.0)
                    .py(4.0)
                    .radius(6.0)
                    .fill(k.c.layer_02)
                    .border(1.0, shell::cream().alpha(0.15))
                    .child(
                        text(label.clone())
                            .font(k.ty.body)
                            .color(shell::cream())
                            .wrap(),
                    )
                    .key(format!("designer-action-{id}"))
            })
            .collect::<Vec<_>>(),
    )
}

fn dice_view(k: &Kit, book: &Book) -> El {
    let pool = book.flags.get("pool").copied().unwrap_or(false);
    col()
        .key("designer-dice")
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Dice"))
        .child(shell::prose(
            k,
            &if pool {
                "This ruleset reads a pool. Shape, count and faces stay on the dice the engine rolls.".to_string()
            } else {
                "This ruleset has not put a pool on the table.".to_string()
            },
        ).key(if pool { "designer-dice-pool" } else { "designer-dice-none" }))
}

fn wording_view(k: &Kit, book: &Book) -> El {
    let mut column = col()
        .key("designer-wording")
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Wording"))
        .child(shell::prose(
            k,
            "Labels, waiting lines and voice guidance. They do not decide who may react.",
        ));
    if book.wait_lines.is_empty() {
        column =
            column.child(shell::prose(k, "No waiting lines yet.").key("designer-wording-empty"));
    }
    for (id, line) in &book.wait_lines {
        column = column
            .child(shell::prose(k, &format!("{id}: {line}")).key(format!("designer-wording-{id}")));
    }
    column
}

fn help_view(k: &Kit) -> El {
    row()
        .key("designer-help")
        .w_full()
        .gap(16.0)
        .child(
            col()
                .gap(6.0)
                .child(shell::kicker(k, "Desk"))
                .child(shell::prose(k, "What a seat sees while playing: the layout, the preview and a reaction when one is waiting.").key("designer-help-desk")),
        )
        .child(
            col()
                .gap(6.0)
                .child(shell::kicker(k, "Book"))
                .child(shell::prose(k, "The written rules. They are not the desk, and a layout cannot make a hidden action reappear.").key("designer-help-book")),
        )
}

fn tabs(book: &Book, face: DeskFace) -> Vec<(&ScreenZone, &str)> {
    let zones = book.screens.zones(face);
    if face == DeskFace::Player && !book.screens.rail.is_empty() {
        return book
            .screens
            .rail
            .iter()
            .filter_map(|tab| {
                let id = if tab.id == "you" { "hero" } else { &tab.id };
                if id == "off" {
                    return None;
                }
                zones.iter().find(|zone| zone.id == id).map(|zone| {
                    (
                        zone,
                        if tab.label.trim().is_empty() {
                            zone.title.as_str()
                        } else {
                            tab.label.as_str()
                        },
                    )
                })
            })
            .collect();
    }
    zones
        .iter()
        .filter(|zone| zone.id != "off")
        .map(|zone| (zone, zone.title.as_str()))
        .collect()
}

fn panel_shown(s: &Studio, title: &str) -> bool {
    let lower = title.to_lowercase();
    let key = if lower.contains("trace") || lower.contains("log") {
        "trace"
    } else if lower.contains("action") {
        "actions"
    } else if lower.contains("scene") || lower.contains("scenario") || lower.contains("place") {
        "scene"
    } else if lower.contains("track") || lower.contains("balance") || lower.contains("health") {
        "tracks"
    } else if lower.contains("name") {
        "name"
    } else {
        return true;
    };
    s.drafts
        .get(&format!("@table.show.{key}"))
        .map(|edit| edit.text.as_str())
        != Some("off")
}

fn preview(
    s: &Studio,
    k: &Kit,
    book: &Book,
    face: DeskFace,
    tabs: &[(&ScreenZone, &str)],
    current: Option<&ScreenZone>,
) -> El {
    let mut rail = col()
        .w(48.0)
        .grow(0.0)
        .h_full()
        .items_center()
        .justify_center()
        .gap(4.0)
        .py(12.0)
        .px(6.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], shell::cream().alpha(0.10));
    for (zone, label) in tabs {
        let id = zone.id.clone();
        let on = current.is_some_and(|current| current.id == id);
        let hover = s.designer.hover.as_ref().is_some_and(|at| at.zone == id);
        let accent = shell::color(ACCENT);
        let muted = shell::color("#C4B7A4");
        let node = col()
            .w_full()
            .size(36.0, 36.0)
            .items_center()
            .justify_center()
            .radius(8.0)
            .help(*label)
            .label(*label)
            .role("button")
            .focusable(true)
            .press_on_return()
            .fill(shell::cream().alpha(if hover {
                0.13
            } else if on {
                0.06
            } else {
                0.0
            }))
            .border(
                1.0,
                if on || hover {
                    accent
                } else {
                    accent.alpha(0.0)
                },
            )
            .child(
                icon(rail_mark(&id), 22.0)
                    .color(if on || hover { accent } else { muted })
                    .a11y_hidden(),
            )
            .key(format!("designer-tab-{id}"));
        let pick = id.clone();
        rail = rail.child(target(
            node.on_press(move |s: &mut Studio| s.select_screen_tab(&pick)),
            face,
            Target::Boundary(ScreenInsertion {
                zone: id,
                index: zone.blocks.len(),
            }),
        ));
    }
    let label = current
        .and_then(|shown| tabs.iter().find(|(zone, _)| zone.id == shown.id))
        .map_or("Table preview", |(_, label)| *label);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .min_h(120.0)
        .padding(12.0)
        .child(shell::kicker(k, label));
    if let Some(zone) = current {
        let sample = sample_state(book);
        for (index, block) in zone
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, block)| panel_shown(s, &block.title))
        {
            let at = ScreenInsertion {
                zone: zone.id.clone(),
                index,
            };
            body = body.child(insertion(s, k, face, at.clone()));
            let id = block.id.clone();
            let picked = selected(s, face) == Some(id.as_str());
            let card = col()
                .key(format!("preview-{id}"))
                .w_full()
                .min_w(0.0)
                .gap(6.0)
                .padding(10.0)
                .radius(8.0)
                .focusable(true)
                .press_on_return()
                .role("button")
                .label(format!("Select {}", block.title))
                .fill(k.c.layer_01)
                .border(
                    1.0,
                    if picked {
                        shell::color(ACCENT)
                    } else {
                        shell::cream().alpha(0.12)
                    },
                )
                .child(
                    row()
                        .w_full()
                        .gap(7.0)
                        .items_center()
                        .child(text("⋮⋮").font(k.ty.small).color(k.c.text_muted))
                        .child(shell::kicker(k, &block.title)),
                )
                .child(
                    crate::desk::preview_component(s, k, face, &block.id, &sample)
                        .unwrap_or_else(|| component(s, k, book, &block.id)),
                )
                .on_press(move |s: &mut Studio| s.select_screen_block(face, &id));
            body = body.child(target(
                source(card, book, face, block),
                face,
                Target::Card(at),
            ));
        }
        if zone.blocks.is_empty() {
            body = body.child(shell::prose(k, "Empty. Add a component."));
        }
        let end = ScreenInsertion {
            zone: zone.id.clone(),
            index: zone.blocks.len(),
        };
        body = target(
            body.child(insertion(s, k, face, end.clone())),
            face,
            Target::Boundary(end),
        );
    } else {
        body = body.child(shell::prose(
            k,
            "This rules profile has no projected tabs yet.",
        ));
    }
    row()
        .key(format!("designer-preview-{}", face.screen_id()))
        .h_full()
        .min_h(0.0)
        .fill(shell::color(PANEL))
        .radius(9.0)
        .child(rail)
        .child(shell::scrolling(body).grow(1.0).min_w(0.0))
}

fn insertion(s: &Studio, k: &Kit, face: DeskFace, at: ScreenInsertion) -> El {
    let active = s.designer.hover.as_ref() == Some(&at);
    let key = format!("insert-{}-{}", at.zone, at.index);
    let mut line = col().w_full().h(28.0).justify_center().key(key);
    if active || s.designer.dragging.is_some() {
        line = line.child(
            col()
                .w_full()
                .h(if active { 3.0 } else { 1.0 })
                .fill(shell::color(ACCENT).alpha(if active { 1.0 } else { 0.26 })),
        );
    } else if let Some(id) = selected(s, face).filter(|id| can_insert_here(s, face, id, &at)) {
        let id = id.to_owned();
        let place = at.clone();
        line = line.child(
            Button::new(format!("Place at position {}", at.index + 1))
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut Studio| {
                    s.place_screen_block(face, &id, &place);
                })
                .build(k)
                .press_on_return()
                .key(format!("place-{}-{}", at.zone, at.index)),
        );
    }
    target(line, face, Target::Boundary(at))
}

fn can_insert_here(s: &Studio, face: DeskFace, id: &str, at: &ScreenInsertion) -> bool {
    if !s.screen_block_can_move(face, id, &at.zone) {
        return false;
    }
    let index = s
        .open_book_doc()
        .and_then(|b| b.screens.zones(face).iter().find(|zone| zone.id == at.zone))
        .and_then(|zone| zone.blocks.iter().position(|block| block.id == id));
    index.is_none_or(|index| at.index != index && at.index != index + 1)
}

fn selected(s: &Studio, face: DeskFace) -> Option<&str> {
    match &s.selection {
        Selection::ScreenBlock { face: picked, id } if picked == face.screen_id() => Some(id),
        _ => None,
    }
}

fn palette(s: &Studio, k: &Kit, book: &Book, face: DeskFace, current: Option<&ScreenZone>) -> El {
    let visible_tabs = tabs(book, face);
    let zones = book.screens.zones(face);
    let off = zones.iter().find(|zone| zone.id == "off");
    let picked = selected(s, face);
    let mut sidebar = col()
        .h_full()
        .min_h(0.0)
        .gap(6.0)
        .padding(10.0)
        .radius(8.0)
        .fill(k.c.layer_01)
        .child(shell::stack_title(k, "Components"))
        .child(shell::prose(
            k,
            "Drag into the preview, or select then place.",
        ));
    if let Some(off) = off {
        let at = ScreenInsertion {
            zone: off.id.clone(),
            index: off.blocks.len(),
        };
        let hovered = s.designer.hover.as_ref() == Some(&at);
        let mut removed = col()
            .w_full()
            .padding(8.0)
            .radius(8.0)
            .gap(5.0)
            .border(
                1.0,
                shell::color(ACCENT).alpha(if hovered { 1.0 } else { 0.32 }),
            )
            .child(shell::kicker(k, "Off screen"))
            .child(shell::prose(
                k,
                "Drop here to take a component off the screen.",
            ));
        if let Some(id) = picked.filter(|id| !off.blocks.iter().any(|block| block.id == *id)) {
            let id = id.to_owned();
            let place = at.clone();
            removed = removed.child(
                shell::icon_action(
                    k,
                    &crate::icons::TRASH,
                    "Remove selected",
                    "designer-remove-selected",
                    move |s: &mut Studio| {
                        s.place_screen_block(face, &id, &place);
                    },
                )
                .press_on_return(),
            );
        }
        if let Some(id) = picked.filter(|id| off.blocks.iter().any(|block| block.id == *id))
            && let Some(zone) = current
            && s.screen_block_can_move(face, id, &zone.id)
        {
            let id = id.to_owned();
            let place = ScreenInsertion {
                zone: zone.id.clone(),
                index: zone.blocks.len(),
            };
            removed = removed.child(
                Button::new("Restore to current tab")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        s.place_screen_block(face, &id, &place);
                    })
                    .build(k)
                    .press_on_return()
                    .key("designer-restore-selected"),
            );
        }
        sidebar = sidebar.child(target(
            removed.key("designer-removed"),
            face,
            Target::Boundary(at),
        ));
    }
    let mut body = col().w_full().gap(6.0);
    let mut entries: Vec<_> = zones
        .iter()
        .flat_map(|zone| {
            zone.blocks.iter().cloned().map(move |block| {
                let label = if zone.id == "off" {
                    "Off screen"
                } else {
                    zone.title.as_str()
                };
                (block, Some(zone.id.as_str()), label)
            })
        })
        .collect();
    for spec in &book.component_catalog {
        if spec.faces.contains_key(face.screen_id())
            && !entries.iter().any(|(block, _, _)| block.id == spec.id)
        {
            entries.push((
                ScreenBlock {
                    id: spec.id.clone(),
                    title: spec.title.clone(),
                },
                None,
                "Available",
            ));
        }
    }
    for (specific, heading) in [(false, "Shared"), (true, "Ruleset")] {
        let mut group = entries
            .iter()
            .filter(|(block, _, _)| rules_specific(book, &block.id) == specific)
            .peekable();
        if group.peek().is_some() {
            body = body.child(shell::kicker(k, heading));
        }
        for (block, zone, fallback) in group {
            let label = visible_tabs
                .iter()
                .find(|(tab, _)| Some(tab.id.as_str()) == *zone)
                .map_or(*fallback, |(_, label)| *label);
            body = body.child(palette_row(s, k, book, face, block, label));
        }
    }
    sidebar.child(
        shell::scrolling(body)
            .grow(1.0)
            .key("designer-palette-scroll"),
    )
}

fn palette_row(
    s: &Studio,
    k: &Kit,
    book: &Book,
    face: DeskFace,
    block: &ScreenBlock,
    location: &str,
) -> El {
    let id = block.id.clone();
    source(
        col()
            .key(format!("palette-{id}"))
            .w_full()
            .min_w(0.0)
            .padding(7.0)
            .radius(5.0)
            .gap(2.0)
            .border(
                1.0,
                shell::color(ACCENT).alpha(if selected(s, face) == Some(&id) {
                    1.0
                } else {
                    0.0
                }),
            )
            .fill(k.c.layer_02)
            .role("button")
            .focusable(true)
            .press_on_return()
            .label(format!("Select {} · {location}", block.title))
            .child(
                text(format!("⋮⋮  {}", block.title))
                    .font(k.ty.body)
                    .color(shell::cream())
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            )
            .child(
                text(location.to_owned())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            )
            .on_press(move |s: &mut Studio| s.select_screen_block(face, &id)),
        book,
        face,
        block,
    )
}

fn rules_specific(book: &Book, id: &str) -> bool {
    book.component_catalog
        .iter()
        .find(|entry| entry.id == id)
        .map_or(
            matches!(
                id,
                "authored_resources" | "authored_actions" | "dice_pool" | "quorum_frame"
            ),
            |entry| entry.group != "shared",
        )
}

fn rail_mark(id: &str) -> &'static Icon {
    match id {
        "hero" => &icons::RAIL_YOU,
        "pack" => &icons::RAIL_PACK,
        "journal" | "table" => &icons::RAIL_JOURNAL,
        "hands" => &icons::RAIL_HANDS,
        "scene" => &icons::JOURNAL_LOCATIONS,
        _ => &icons::RAIL_PLAY,
    }
}

fn sample_state(book: &Book) -> Value {
    let spec = book
        .kernels
        .as_ref()
        .and_then(|wire| serde_json::from_value::<KernelSpec>(wire.clone()).ok());
    let authored = spec.map_or_else(|| json!({
        "resources": [{"id": "effort", "label": "Effort", "current": 3, "maximum": 5}],
        "actions": [{"id": "sample", "label": "Sample move", "target": "self", "cost": {"effort": 1}}],
    }), |spec| {
        let resources: Vec<_> = spec.resources.iter().map(|resource| json!({
            "id": resource.id, "label": resource.label,
            "current": resource.initial, "maximum": resource.maximum,
        })).collect();
        let actions: Vec<_> = spec.actions.iter().map(|action| json!({
            "id": action.id, "label": action.label, "target": action.target, "cost": action.cost,
            "targets": [{"id": "sample-foe", "name": "Gatekeeper", "kind": "foe"}],
        })).collect();
        json!({"resources": resources, "actions": actions})
    });
    let mut sample = json!({
        "seated": true,
        "pc": {"name": "Mara Vale", "pool": {"Brawn": 3, "Finesse": 2, "Vision": 1, "Resolve": 2}},
        "system": {"id": book.id, "pool": book.id == "dicebound"},
        "quorum": {"digest": "9ae0", "frame": [{"text": "The west antenna is online."}]},
    });
    if book.runtime_status == "declarative" {
        sample["authored"] = authored;
    }
    sample
}

/// Approximate the desk's presentation with inert sample data. No preview control submits a
/// live action, uses a character's identity, opens a microphone, or advances a scene.
fn component(s: &Studio, k: &Kit, book: &Book, id: &str) -> El {
    let sample = |value| text(value).font(k.ty.body).color(shell::cream()).wrap();
    let details = |value| shell::prose(k, value);
    let chips = |items: &[&str]| {
        row().w_full().gap(5.0).flex_wrap().children(
            items
                .iter()
                .map(|label| {
                    col()
                        .px(7.0)
                        .py(4.0)
                        .radius(6.0)
                        .fill(k.c.layer_02)
                        .border(1.0, shell::cream().alpha(0.15))
                        .child(sample((*label).to_owned()))
                })
                .collect::<Vec<_>>(),
        )
    };
    match id {
        "portrait" => col()
            .w(90.0)
            .h(90.0)
            .radius(10.0)
            .items_center()
            .justify_center()
            .fill(k.c.layer_02)
            .child(icon(&icons::RAIL_YOU, 46.0).color(shell::cream().alpha(0.5))),
        "character_name" => shell::stack_title(k, "Mara Vale"),
        "scene" => col()
            .gap(4.0)
            .child(shell::stack_title(k, "The lantern room"))
            .child(details("Rain taps against a high stained-glass window.")),
        "seen" => chips(&["Locked chest", "Brass lantern", "North arch"]),
        "actions" | "authored_actions" if book_compiles(book) => {
            match crate::compiler_status::authored(s) {
                Some(actions) if actions.is_empty() => details("No published action yet."),
                Some(actions) => plan_chips(k, &actions),
                None => crate::compiler_status::notice(s, k, "designer-preview"),
            }
        }
        "actions" => chips(&["Look", "Speak", "Move"]),
        "authored_actions" => chips(&["Sample move", "Sample check"]),
        "authored_resources" => chips(&["Sample resource  3 / 5", "Sample reserve  2 / 4"]),
        "sheet" => col()
            .gap(4.0)
            .child(details(&book.name))
            .child(chips(&["Health  8 / 10", "Defense  12"])),
        "conditions" => chips(&["Shaken", "Exhausted"]),
        "reactions" => chips(&["Brace", "Dodge"]),
        "improvised" => chips(&["Chair", "Loose stone"]),
        "pack" => col()
            .gap(4.0)
            .child(details("Satchel"))
            .child(chips(&["Rope × 1", "Torch × 2"])),
        "journal" => col()
            .gap(4.0)
            .child(shell::stack_title(k, "The missing key"))
            .child(details("A note points to the north arch.")),
        "hands" => chips(&["Left · Torch", "Right · Free"]),
        "narration" => details("The door opens before anyone touches it."),
        "advance" => chips(&["Advance scene"]),
        "readouts" => chips(&["Round 2", "Mara's turn"]),
        "combatants" => chips(&["Mara  8 / 10", "Gatekeeper  5 / 8"]),
        "dice_pool" => chips(&["Drag a die", "d6", "d6", "d8"]),
        "quorum_frame" => col().gap(4.0).child(details("Beacon Frame")).child(chips(&[
            "Antenna",
            "Signal",
            "Integrity  3 / 5",
        ])),
        _ => details("Shown here when the ruleset provides it."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    fn designer() -> Runtime<Studio> {
        let mut s = Studio::sample();
        let id = s.books[0].id.clone();
        let book = &mut s.books[0];
        book.screens = serde_json::from_value(json!({
            "rail": [{"id": "play", "label": "Play"}, {"id": "pack", "label": "Pack"}],
            "player": [
                {"id": "play", "title": "Play", "blocks": [
                    {"id": "scene", "title": "Scene"}, {"id": "seen", "title": "Seen"},
                ]},
                {"id": "pack", "title": "Pack", "blocks": [{"id": "pack", "title": "Pack"}]},
                {"id": "off", "title": "Off screen", "blocks": []},
            ],
            "gm": [
                {"id": "scene", "title": "Scene", "blocks": [{"id": "advance", "title": "Advance"}]},
                {"id": "table", "title": "Table", "blocks": []},
                {"id": "off", "title": "Off screen", "blocks": []},
            ],
        })).unwrap();
        book.component_catalog = serde_json::from_value(json!([
            {"id": "pack", "title": "Pack", "group": "shared", "faces": {"player": {"zones": ["play", "pack", "off"]}}},
            {"id": "fixture", "title": "New component", "group": "fixture", "faces": {"gm": {"zones": ["scene", "off"]}}},
        ])).unwrap();
        book.built_in = false;
        s.open_rules_book(&id);
        s.show_screens();
        let mut rt = Runtime::new(
            s,
            |s, _| workspace(s, &shell::theme()),
            (1050.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt
    }

    fn ids(s: &Studio, face: DeskFace, zone: &str) -> Vec<String> {
        s.open_book_doc()
            .unwrap()
            .screens
            .zones(face)
            .iter()
            .find(|item| item.id == zone)
            .unwrap()
            .blocks
            .iter()
            .map(|block| block.id.clone())
            .collect()
    }

    fn drag(
        rt: &mut Runtime<Studio>,
        source: &str,
        target: &str,
        y: f32,
        zone: &str,
        index: usize,
    ) {
        let (sx, sy) = rt.find(source).unwrap();
        let hit: Vec<_> = rt
            .elements_at(sx, sy)
            .into_iter()
            .filter_map(|picked| picked.key().map(str::to_owned))
            .collect();
        let ([x, top, w, h], _) = rt.presented(target).unwrap();
        let (tx, ty) = (x + w / 2.0, top + h * y);
        rt.pointer_move(sx, sy);
        rt.frame(0.0);
        rt.pointer_down(sx, sy);
        rt.pointer_move(tx, ty);
        assert!(rt.is_app_dragging(), "drag source: {source}");
        let info = rt.active_app_drag().unwrap();
        let id = info
            .payload()
            .downcast_ref::<ComponentDrag>()
            .unwrap()
            .id
            .as_str();
        assert!(
            source.ends_with(id),
            "source {source} offered {id} at {sx}, {sy}: {hit:?}"
        );
        rt.frame(0.0);
        assert_eq!(
            rt.state.designer.hover,
            Some(ScreenInsertion {
                zone: zone.into(),
                index
            })
        );
        rt.pointer_up(tx, ty);
        rt.frame(0.25);
        rt.frame(0.25);
        assert!(rt.state.designer.hover.is_none());
        assert!(rt.state.designer.dragging.is_none());
    }

    #[test]
    fn native_drag_moves_reorders_removes_and_restores() {
        let mut rt = designer();
        drag(&mut rt, "palette-pack", "preview-seen", 0.25, "play", 1);
        assert_eq!(
            ids(&rt.state, DeskFace::Player, "play"),
            ["scene", "pack", "seen"]
        );

        drag(&mut rt, "preview-scene", "preview-seen", 0.75, "play", 3);
        assert_eq!(
            ids(&rt.state, DeskFace::Player, "play"),
            ["pack", "seen", "scene"]
        );

        drag(&mut rt, "preview-pack", "designer-removed", 0.25, "off", 0);
        assert_eq!(ids(&rt.state, DeskFace::Player, "off"), ["pack"]);
        drag(&mut rt, "palette-pack", "designer-tab-pack", 0.5, "pack", 0);
        assert_eq!(ids(&rt.state, DeskFace::Player, "pack"), ["pack"]);
        assert_eq!(rt.state.designer.tab, "pack");
        rt.state.undo_screen_layout();
        assert_eq!(ids(&rt.state, DeskFace::Player, "off"), ["pack"]);
    }

    #[test]
    fn gm_drag_drop_and_escape_do_not_change_the_player_layout() {
        let mut rt = designer();
        let (x, y) = rt.find("designer-gm").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(0.25);
        let (x, y) = rt.find("palette-advance").unwrap();
        let (tx, ty) = rt.find("designer-tab-table").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(tx, ty);
        rt.frame(0.25);
        assert!(rt.state.designer.dragging.is_some());
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        });
        rt.pointer_up(tx, ty);
        rt.frame(0.25);
        assert!(rt.state.designer.dragging.is_none());
        assert!(rt.state.designer.hover.is_none());
        assert_eq!(ids(&rt.state, DeskFace::Gm, "scene"), ["advance"]);
        assert!(ids(&rt.state, DeskFace::Gm, "table").is_empty());
        drag(
            &mut rt,
            "palette-advance",
            "designer-tab-table",
            0.5,
            "table",
            0,
        );
        assert_eq!(ids(&rt.state, DeskFace::Gm, "table"), ["advance"]);
        assert_eq!(ids(&rt.state, DeskFace::Player, "play"), ["scene", "seen"]);
    }

    #[test]
    fn catalog_only_component_respects_face_and_destination_and_undo_preserves_labels() {
        let mut rt = designer();
        let s = &mut rt.state;
        s.select_screen_face(DeskFace::Gm);
        let at = |zone: &str, index| ScreenInsertion {
            zone: zone.into(),
            index,
        };
        assert!(!s.place_screen_block(DeskFace::Gm, "fixture", &at("table", 0)));
        assert!(!s.place_screen_block(DeskFace::Player, "fixture", &at("play", 0)));
        assert!(!s.place_screen_block(DeskFace::Gm, "advance", &at("missing", 0)));
        assert!(!s.place_screen_block(DeskFace::Gm, "advance", &at("scene", 1)));
        assert!(!s.designer.can_undo(s.book.as_deref().unwrap()));
        assert!(s.place_screen_block(DeskFace::Gm, "fixture", &at("scene", 0)));
        assert_eq!(ids(s, DeskFace::Gm, "scene"), ["fixture", "advance"]);
        s.edit_rules_rail("play").text = "At the table".into();
        s.write_rules_rail("play");
        s.undo_screen_layout();
        assert_eq!(ids(s, DeskFace::Gm, "scene"), ["advance"]);
        assert_eq!(
            s.open_book_doc().unwrap().screens.rail[0].label,
            "At the table"
        );
    }

    #[test]
    fn keyboard_selects_palette_component_and_places_it() {
        let mut rt = designer();
        rt.set_full_keyboard_access(true);
        fn press(rt: &mut Runtime<Studio>, key: Key) {
            rt.key(KeyEvent {
                key,
                mods: Mods::default(),
            });
            rt.frame(0.0);
        }
        fn tab_to(rt: &mut Runtime<Studio>, key: &str) {
            for _ in 0..28 {
                if rt.presented_focus_key() == Some(key) {
                    return;
                }
                press(rt, Key::Tab);
            }
            panic!("keyboard could not reach {key}");
        }
        tab_to(&mut rt, "palette-pack");
        press(&mut rt, Key::Enter);
        assert_eq!(selected(&rt.state, DeskFace::Player), Some("pack"));
        tab_to(&mut rt, "place-play-0");
        press(&mut rt, Key::Enter);
        assert_eq!(
            ids(&rt.state, DeskFace::Player, "play"),
            ["pack", "scene", "seen"]
        );
    }

    #[test]
    fn a_ruleset_lists_its_plan_and_keeps_an_answer_when_the_prompt_is_hidden() {
        use rune::TextEdit;
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_family = "blank".into();
        studio.draft_name = TextEdit::new("Table Book");
        studio.write_ruleset();
        studio.set_mechanic(
            "procedures",
            json!({
                "version": 1,
                "revision": "1",
                "procedures": [{
                    "id": "keep",
                    "label": "Keep",
                    "steps": [{
                        "op": "choice",
                        "as": "kept",
                        "prompt": "Keep it?",
                        "options": [
                            {"id": "yes", "label": "Yes", "value": true},
                            {"id": "no", "label": "No", "value": false}
                        ]
                    }]
                }]
            }),
        );
        let book = studio
            .books
            .iter_mut()
            .find(|book| book.id == "table-book")
            .expect("table book");
        book.screens = serde_json::from_value(json!({
            "player": [
                {"id": "play", "title": "Play", "blocks": [{"id": "actions", "title": "Actions"}]},
                {"id": "off", "title": "Off screen", "blocks": []}
            ],
            "gm": [
                {"id": "scene", "title": "Scene", "blocks": [{"id": "advance", "title": "Advance"}]},
                {"id": "off", "title": "Off screen", "blocks": []}
            ]
        }))
        .unwrap();
        studio.show_table_designer();
        studio.draft_mut("@screens.view").text = "availability".into();
        let mut rt = Runtime::new(
            studio,
            |s, _| workspace(s, &shell::theme()),
            (1050.0, 900.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(
            rt.find("designer-open-keep").is_some(),
            "the compiler's action is listed"
        );
        assert!(
            rt.find("designer-bind-actions").is_some(),
            "actions are bound to the plan"
        );
        assert!(
            rt.find("designer-bind-reactions").is_none(),
            "a follow-up is not invented beside the compiler"
        );
        assert!(
            rt.find("designer-open-gate").is_none(),
            "a new ruleset does not list the dicebound verbs"
        );
        assert!(
            rt.find("designer-fallback").is_none(),
            "the prompt's control is on screen"
        );
        let (x, y) = rt.find("designer-hide-actions").expect("hide the prompt");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.find("designer-fallback").is_some(),
            "a hidden prompt keeps a standard answer"
        );
        assert!(
            rt.find("designer-open-keep").is_some(),
            "hiding the control does not remove the action"
        );
        assert_eq!(ids(&rt.state, DeskFace::Gm, "scene"), ["advance"]);
        assert_eq!(ids(&rt.state, DeskFace::Player, "off"), ["actions"]);
        // The rules wait for that answer, so the book is not published like this. The
        // problem leads to the control, and one press puts it back.
        let told = rt.find("designer-compiler-NO_ANSWER_CONTROL");
        assert!(told.is_some(), "the problem names the question");
        let (x, y) = rt.find("designer-answer-again").expect("the repair");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert_eq!(ids(&rt.state, DeskFace::Player, "play"), ["actions"]);
        assert!(rt.find("designer-answer-again").is_none());
        assert!(rt.find("designer-fallback").is_none());
    }
}
