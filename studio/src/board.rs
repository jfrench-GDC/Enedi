//! The scenario board. Location cards are joined by direct links. Double-press a
//! place on the map to open what is inside it.

use std::collections::{BTreeMap, HashMap};

use rune::{
    Drag, El, LineCap, MagnifyEvent, Phase, PointerPress, Shape, Spring, Tx, WheelEvent, col, el,
    row, text,
};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, Menu, MenuItem, SidebarRow, SidebarSection, TextInput,
    context_menu,
};

use crate::model::{BoardMenuKind, Place, Scenario, Section, Selection, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    (col().w(0.0), main(s, layer), inspector(s, k, layer))
}

/// The scenario's pages, in the order of the menu beside the bar.
pub const PAGES: &[(Section, &str)] = &[
    (Section::Locations, "Places"),
    (Section::People, "People"),
    (Section::Items, "Items"),
    (Section::Weapons, "Gear"),
    (Section::Flow, "Facts and aims"),
    (Section::Sheets, "Sheets"),
    (Section::Rules, "Rules"),
    (Section::Stats, "Playtests"),
];

/// The scenario itself is open, rather than something in it.
pub fn about(s: &Studio) -> bool {
    matches!(s.selection, Selection::Scenario(_))
}

pub fn page_name(s: &Studio) -> &'static str {
    if about(s) {
        return "About";
    }
    PAGES
        .iter()
        .find(|(section, _)| *section == s.section)
        .map_or("Scenario", |(_, name)| *name)
}

/// The questions a scenario asks before it does something.
pub fn question(s: &Studio, window: (f32, f32)) -> Option<El> {
    let k = &shell::paper_kit();
    if s.ask_replay {
        let title = s.open_scenario()?.title.clone();
        // A page cannot see what its host has saved, so it says so.
        let (heading, says) = if cfg!(target_arch = "wasm32") {
            (
                "Continue or start again?",
                format!(
                    "If you have played {title} before, Continue picks up that game with the scenario as it was then. To play your latest changes, start again. An earlier game stays saved."
                ),
            )
        } else {
            (
                "You have a game going",
                format!(
                    "{title} already has a saved game. It keeps the scenario as it was when that game began. To play your latest changes, start again. The saved game is backed up first."
                ),
            )
        };
        return Some(shell::dialog(
            "replay-dialog",
            heading,
            window,
            crate::paper::support(k, &says),
            row()
                .gap(8.0)
                .child(crate::paper::command(
                    k,
                    "Continue the game",
                    "replay-continue",
                    false,
                    false,
                    |s| s.replay_board(false),
                ))
                .child(crate::paper::command(
                    k,
                    "Start again",
                    "replay-fresh",
                    true,
                    false,
                    |s| s.replay_board(true),
                )),
            |s| s.ask_replay = false,
        ));
    }
    let chosen = s.new_scenario.as_ref()?;
    let mut books = col().gap(6.0).w_full().min_w(0.0).key("scenario-runs-on");
    let mut offered = s.scenario_books();
    offered.sort_by_key(|(id, _, _)| *id != s.scenario_start);
    for (id, name, says) in offered {
        let on = *chosen == id;
        let key = format!("runs-on-{id}");
        books = books.child(crate::paper::choice(
            k,
            key,
            &name,
            &says,
            on,
            move |s: &mut Studio| s.new_scenario = Some(id.clone()),
        ));
    }
    let mut body = col().w_full().min_w(0.0).gap(14.0).child(
        Field::new()
            .label("Name")
            .control(
                TextInput::new(&s.draft_name)
                    .label("Name")
                    .placeholder("e.g. The Drowned Chapel")
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.draft_name)
                    .on_submit(|s: &mut Studio, _| s.write_scenario())
                    .build(k)
                    .autofocus(),
            )
            .build(k),
    );
    if !s.status.is_empty() {
        body = body.child(crate::paper::support(k, &s.status).key("new-scenario-problem"));
    }
    body = body
        .child(crate::paper::label(k, "Ruleset it runs on"))
        .child(books);
    Some(shell::dialog(
        "new-scenario-dialog",
        "New scenario",
        window,
        body,
        row()
            .gap(8.0)
            .child(crate::paper::command(
                k,
                "Cancel",
                "new-scenario-cancel",
                false,
                false,
                |s| s.new_scenario = None,
            ))
            .child(crate::paper::command(
                k,
                "Create",
                "write-scenario",
                true,
                false,
                |s| s.write_scenario(),
            )),
        |s| s.new_scenario = None,
    ))
}

/// What is on the open page, listed under the scenario's menu.
pub fn outline(s: &Studio, k: &Kit) -> Vec<El> {
    let Some(scene) = s.open_scenario() else {
        return Vec::new();
    };
    let lists = match s.section {
        Section::Locations => vec![place_section(s, k, scene)],
        Section::People => {
            let mut lists = vec![people_section(s, k, scene)];
            lists.extend(crate::inspect::character::outline(s, k));
            lists.push(threat_section(s, k, scene));
            lists
        }
        Section::Items => vec![item_section(s, k, scene, false)],
        Section::Weapons => vec![item_section(s, k, scene, true)],
        Section::Flow => vec![fact_section(s, k, scene), aim_section(s, k, scene)],
        Section::Sheets if s.scenario_has_reactions() => {
            vec![sheet_section(s, k, scene), reaction_section(s, k, scene)]
        }
        Section::Sheets => vec![sheet_section(s, k, scene)],
        Section::Stats => Vec::new(),
        Section::Rules => vec![people_section(s, k, scene), threat_section(s, k, scene)],
    };
    lists.into_iter().map(|list| list.build(k)).collect()
}

fn place_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Places")
        .count(scene.places.len())
        .action(add_button(
            k,
            "Add",
            "add-place",
            // Same stamp draft as the board Place button — name before commit.
            |s: &mut Studio| s.stamp_place_at_center(),
        ));
    for place in &scene.places {
        let id = place.id.clone();
        let selected = s.selection == Selection::Place(place.id.clone());
        let subtitle = location_mark(scene, &place.id)
            .map(str::to_string)
            .unwrap_or_else(|| brief(&place.description));
        section = section.row(
            SidebarRow::new(place.name.clone())
                .subtitle(subtitle)
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_place(&id))
                .build(k)
                .key(format!("place-{}", place.id)),
        );
    }
    section
}

/// A place or person named by id, as the author wrote it. Never shows the id itself.
fn where_named(scene: &crate::model::Scenario, id: &str) -> String {
    if id.is_empty() {
        return "Anywhere".into();
    }
    scene
        .places
        .iter()
        .find(|place| place.id == id)
        .map(|place| place.name.clone())
        .or_else(|| {
            scene
                .people
                .iter()
                .find(|person| person.id == id)
                .map(|person| format!("Carried by {}", person.name))
        })
        .unwrap_or_else(|| "Unplaced".into())
}

fn people_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("People")
        .count(scene.people.len())
        .action(add_button(k, "Add", "add-person", |s: &mut Studio| {
            s.add_person()
        }));
    for person in &scene.people {
        let id = person.id.clone();
        let selected = s.selection == Selection::Person(person.id.clone());
        section = section.row(
            SidebarRow::new(person.name.clone())
                .subtitle(where_named(scene, &person.place))
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_person(&id))
                .build(k)
                .key(format!("person-{}", person.id)),
        );
    }
    section
}

fn item_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario, gear: bool) -> SidebarSection {
    let rows: Vec<_> = scene
        .items
        .iter()
        .filter(|item| item.is_gear() == gear)
        .collect();
    let (title, add) = if gear {
        (
            "Gear",
            add_button(k, "Add", "add-weapon", |s: &mut Studio| s.add_weapon()),
        )
    } else {
        (
            "Key items",
            add_button(k, "Add", "add-item", |s: &mut Studio| s.add_item()),
        )
    };
    let mut section = SidebarSection::new(title).count(rows.len()).action(add);
    for item in rows {
        let id = item.id.clone();
        let selected = s.selection == Selection::Item(item.id.clone());
        let at = if item.at.is_empty() {
            item.kind.clone()
        } else {
            where_named(scene, &item.at)
        };
        section = section.row(
            SidebarRow::new(item.name.clone())
                .subtitle(at)
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_item(&id))
                .build(k)
                .key(format!("item-{}", item.id)),
        );
    }
    section
}

fn threat_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Threats")
        .count(scene.threats.len())
        .action(add_button(k, "Add", "add-threat", |s: &mut Studio| {
            s.add_threat()
        }));
    for threat in &scene.threats {
        let id = threat.id.clone();
        let selected = s.selection == Selection::Threat(threat.id.clone());
        section = section.row(
            SidebarRow::new(threat.name.clone())
                .subtitle(where_named(scene, &threat.place))
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_threat(&id))
                .build(k)
                .key(format!("threat-{}", threat.id)),
        );
    }
    section
}

fn sheet_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Sheets")
        .count(scene.sheets.len())
        .action(add_button(k, "Add", "add-sheet", |s: &mut Studio| {
            s.add_sheet()
        }));
    for sheet in &scene.sheets {
        let id = sheet.id.clone();
        let selected = s.selection == Selection::Sheet(sheet.id.clone());
        section = section.row(
            SidebarRow::new(sheet.name.clone())
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_sheet(&id))
                .build(k)
                .key(format!("sheet-{}", sheet.id)),
        );
    }
    section
}

fn reaction_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Reactions")
        .count(scene.reactions.len())
        .action(add_button(k, "Add", "add-reaction", |s: &mut Studio| {
            s.add_reaction()
        }));
    for reaction in &scene.reactions {
        let id = reaction.id.clone();
        section = section.row(
            SidebarRow::new(reaction.name.clone())
                .selected(s.selection == Selection::Reaction(reaction.id.clone()))
                .on_select(move |s: &mut Studio, _| s.select_reaction(&id))
                .build(k)
                .key(format!("reaction-{}", reaction.id)),
        );
    }
    section
}

fn fact_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Facts")
        .count(scene.facts.len())
        .action(add_button(k, "Add", "add-fact", |s: &mut Studio| {
            s.add_fact()
        }));
    for fact in &scene.facts {
        let id = fact.id.clone();
        let selected = s.selection == Selection::Fact(fact.id.clone());
        let mark = if fact.gm_only { "GM only" } else { "Known" };
        section = section.row(
            SidebarRow::new(if fact.text.trim().is_empty() {
                fact.id.clone()
            } else {
                brief(&fact.text)
            })
            .subtitle(mark)
            .selected(selected)
            .on_select(move |s: &mut Studio, _| s.select_fact(&id))
            .build(k)
            .key(format!("fact-{}", fact.id)),
        );
    }
    section
}

fn aim_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Aims")
        .count(scene.aims.len())
        .action(add_button(k, "Add", "add-aim", |s: &mut Studio| {
            s.add_aim()
        }));
    for (index, aim) in scene.aims.iter().enumerate() {
        let selected = s.selection == Selection::Aim(index);
        section = section.row(
            SidebarRow::new(aim.name.clone())
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_aim(index))
                .build(k)
                .key(format!("aim-{index}")),
        );
    }
    section
}

fn main(s: &Studio, layer: &mut Vec<El>) -> El {
    let k = &shell::paper_kit();
    let Some(scene) = s.open_scenario() else {
        return col()
            .w_full()
            .h_full()
            .min_w(0.0)
            .padding(24.0)
            .child(shell::prose(k, "Open a scenario first."));
    };
    let mut head = col().w_full().min_w(0.0).gap(8.0);
    let mut noted = false;
    if scene.built_in && !s.catalog_owner() {
        let copy_id = scene.id.clone();
        noted = true;
        head = head.child(shell::ownership_lock_banner(
            k,
            "scenario",
            &scene.id,
            move |s: &mut Studio| s.duplicate_scenario(&copy_id),
        ));
    }
    if !s.focus.is_empty() {
        let name = scene
            .places
            .iter()
            .find(|place| place.id == s.focus)
            .map(|place| place.name.clone())
            .unwrap_or_else(|| s.focus.clone());
        noted = true;
        head = head.child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("All places")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.show_map())
                        .build(k)
                        .key("graph-overview"),
                )
                .child(shell::kicker(k, &name)),
        );
    }
    if noted {
        head = head.padding(12.0);
    }
    let body = if about(s) {
        return crate::inspect::about(s, k, layer);
    } else if s.section == Section::Rules {
        col()
            .key("board")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(head)
            .child(
                crate::procedure_ui::journeys_page::adventure(s)
                    .grow(1.0)
                    .min_h(0.0)
                    .min_w(0.0),
            )
    } else if let Some(page) = crate::inspect::character::page(s, layer) {
        col()
            .key("board")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(head)
            .child(page.grow(1.0).min_h(0.0).min_w(0.0))
    } else if s.section == Section::Stats {
        col()
            .key("board")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(head)
            .child(
                row()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .min_w(0.0)
                    .child(crate::stats::sidebar(s, k))
                    .child(crate::stats::canvas(s, k).grow(1.0).min_h(0.0).min_w(0.0)),
            )
    } else if let Some(notes) = listed(s, scene) {
        col()
            .key("board")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(head)
            .child(plain_list(s, k, scene, notes).grow(1.0).min_h(0.0))
    } else {
        col()
            .key("board")
            .w_full()
            .h_full()
            .min_w(0.0)
            .min_h(0.0)
            .child(head)
            .child(camera_bar(s, k, layer))
            .child({
                let (world, bounds) = graph(s, k, scene);
                camera(s, world, bounds).grow(1.0).min_h(0.0).min_w(0.0)
            })
    };
    mount_board_context_menu(s, k, layer, body.fill(crate::paper::paper()))
}

fn camera_bar(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let zoom = format!("{:.0}%", s.graph_zoom * 100.0);
    let mut strip = row()
        .key("camera-zoom-row")
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .w_full()
        .min_w(0.0)
        .child(shell::icon_action_ghost(
            k,
            shell::minus_mark(),
            "Zoom out",
            "zoom-out",
            |s: &mut Studio| s.zoom_board(-0.15),
        ))
        .child(shell::kicker_inline(k, &zoom).key("camera-zoom-label"))
        .child(shell::icon_action_ghost(
            k,
            shell::plus_mark(),
            "Zoom in",
            "zoom-in",
            |s: &mut Studio| s.zoom_board(0.15),
        ))
        .child(
            Button::new("Fit")
                .variant(ButtonVariant::Outline)
                .help("Fit the map in view")
                .on_press(|s: &mut Studio| s.fit_board())
                .build(k)
                .key("zoom-fit"),
        )
        .child(
            Button::new("Tidy")
                .variant(ButtonVariant::Outline)
                .help("Snap places into a clean layout")
                .on_press(|s: &mut Studio| s.tidy_board())
                .build(k)
                .key("board-tidy"),
        );

    if s.section == Section::Locations {
        strip = strip.child(
            Button::new("Add place")
                .variant(ButtonVariant::Submit)
                .help("Add a place, joined to the one selected")
                .on_press(|s: &mut Studio| s.stamp_place_at_center())
                .build(k)
                .key("board-stamp-place"),
        );
        let can_restore = s.board_views.contains_key(&s.board_view_key());
        let view_open = s.board_view_menu;
        let view_trigger = Button::new("View")
            .variant(ButtonVariant::Ghost)
            .expanded(view_open)
            .help("Saved camera views")
            .on_press(|s: &mut Studio| {
                s.board_menu = None;
                s.board_view_menu = !s.board_view_menu;
            })
            .build(k)
            .key("board-view-menu");
        let view =
            Menu::new("board-view-menu")
                .standard()
                .surface_fill(shell::plate(k))
                .inner_border(1.0)
                .min_width(168.0)
                .trigger(view_trigger)
                .open(view_open)
                .item(
                    MenuItem::new(if s.board_filter_locked {
                        "Show all places"
                    } else {
                        "Locked exits only"
                    })
                    .key("board-filter-locked")
                    .checked(s.board_filter_locked)
                    .on_select(|s: &mut Studio| {
                        s.toggle_board_filter_locked();
                        s.board_view_menu = false;
                    }),
                )
                .separator()
                .item(MenuItem::new("Save view").key("board-save-view").on_select(
                    |s: &mut Studio| {
                        s.save_board_view();
                        s.board_view_menu = false;
                    },
                ))
                .item(
                    MenuItem::new("Restore view")
                        .key("board-restore-view")
                        .disabled(!can_restore)
                        .on_select(|s: &mut Studio| {
                            s.restore_board_view();
                            s.board_view_menu = false;
                        }),
                )
                .on_close(|s: &mut Studio| s.board_view_menu = false);
        strip = strip.child(view.build(k, layer));
    }

    if s.section == Section::Locations && s.board_reverse.is_some() {
        strip = strip.child(
            Button::new("Add the way back")
                .variant(ButtonVariant::Outline)
                .help("The new link goes one way. Press to let players come back too.")
                .on_press(|s: &mut Studio| s.board_accept_reverse())
                .build(k)
                .key("board-link-back"),
        );
    }
    if !s.focus.is_empty()
        && matches!(
            s.selection,
            Selection::Person(_) | Selection::Item(_) | Selection::Threat(_)
        )
    {
        strip = strip.child(
            Button::new("Place here")
                .variant(ButtonVariant::Outline)
                .help("Put the selection in this place")
                .on_press(|s: &mut Studio| s.place_selection_on_focus())
                .build(k)
                .key("board-place-here"),
        );
    }

    let mut bar = col()
        .key("camera-bar")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(strip);

    if let Some((from, to)) = s.graph_edge.clone() {
        let locked = s.graph_edge_locked();
        bar = bar.child(
            row()
                .key("camera-edge-row")
                .px(12.0)
                .gap(8.0)
                .center_y()
                .w_full()
                .min_w(0.0)
                .child(shell::kicker_inline(k, &format!("{from} → {to}")))
                .child(
                    Button::new(if locked { "Unlock" } else { "Lock" })
                        .variant(ButtonVariant::Outline)
                        .help(if locked {
                            "Allow dragging this link"
                        } else {
                            "Keep this link from drifting"
                        })
                        .on_press(|s: &mut Studio| s.toggle_graph_edge_lock())
                        .build(k)
                        .key("board-edge-lock"),
                )
                .child(
                    Button::new("Disconnect")
                        .variant(ButtonVariant::Ghost)
                        .help("Remove this link")
                        .on_press(|s: &mut Studio| s.disconnect_graph_edge())
                        .build(k)
                        .key("board-edge-disconnect"),
                ),
        );
    }
    bar
}

fn camera(s: &Studio, world: El, bounds: [f32; 4]) -> El {
    let zoom = s.graph_zoom;
    let (px, py) = s.graph_pan;
    let grid = board_grid(s);
    el().key("graph-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .clip_soft(0.0)
        .fill(crate::paper::paper())
        .shape(grid)
        .on_layout_tx(move |s: &mut Studio, rect: [f32; 4], tx: &mut Tx| {
            let view = [0.0, 0.0, rect[2], rect[3]];
            if s.consider_fit(view, bounds) {
                tx.instant();
            }
        })
        .on_wheel(|s: &mut Studio, e: WheelEvent, tx: &mut Tx| {
            s.wheel_board(e.dx, e.dy, e.precise || e.touch, (e.x, e.y));
            tx.instant();
            true
        })
        .on_magnify(|s: &mut Studio, e: MagnifyEvent, tx: &mut Tx| {
            if e.delta != 0.0 {
                s.zoom_board_at(1.0 + e.delta, (e.x, e.y));
            }
            tx.instant();
            true
        })
        .on_drag(|s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
            if s.grabbing_card() {
                return;
            }
            s.drag_board(d);
            tx.instant();
        })
        .on_secondary_press_local(|s: &mut Studio, press, _| {
            let world = s.board_world_from_view((press.x, press.y));
            s.open_board_menu(BoardMenuKind::Canvas { world }, press.window());
        })
        .child(
            world
                .absolute(0.0, 0.0)
                .offset(px, py)
                .offset_motion(Spring::NONE)
                .scale(zoom)
                .scale_motion(Spring::NONE)
                .origin(0.0, 0.0)
                .on_drag(|s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                    if s.grabbing_card() {
                        return;
                    }
                    s.drag_board(d);
                    tx.instant();
                }),
        )
}

fn board_grid(s: &Studio) -> Shape {
    let w = if s.graph_view[2] > 1.0 {
        s.graph_view[2]
    } else {
        1600.0
    };
    let h = if s.graph_view[3] > 1.0 {
        s.graph_view[3]
    } else {
        1000.0
    };
    let step = 48.0 * s.graph_zoom;
    let mut grid = Shape::new();
    if step < 12.0 {
        return grid;
    }
    let ink = crate::paper::ink().alpha(0.07);
    let mut x = s.graph_pan.0.rem_euclid(step);
    while x < w {
        grid = grid.line([x, 0.0], [x, h], 1.0, LineCap::Round, ink);
        x += step;
    }
    let mut y = s.graph_pan.1.rem_euclid(step);
    while y < h {
        grid = grid.line([0.0, y], [w, y], 1.0, LineCap::Round, ink);
        y += step;
    }
    grid
}

fn inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    if !s.shows_board_inspector() {
        // Playtest owns the full main pane; RHSP is omitted via shows_board_inspector.
        return col().key("stats-no-inspector").w(0.0).h_full();
    }
    // The inspector owns its rail + scrolling page, like the desk RHSP.
    crate::inspect::column(s, k, layer)
}

fn graph(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> (El, [f32; 4]) {
    if s.section == Section::Stats {
        let page = crate::stats::canvas(s, k);
        return (page, [0.0, 0.0, 960.0, 640.0]);
    }
    let laid = match s.section {
        Section::Locations => {
            if s.focus.is_empty() || scene.places.iter().all(|place| place.id != s.focus) {
                lay_map(s, scene)
            } else {
                lay_inside(s, scene, &s.focus)
            }
        }
        Section::People => lay_notes(s, people_nodes(s, scene)),
        Section::Items => lay_notes(s, item_nodes(s, scene, false)),
        Section::Weapons => lay_notes(s, item_nodes(s, scene, true)),
        Section::Flow => lay_notes(s, flow_nodes(s, scene)),
        Section::Sheets => lay_notes(s, sheet_nodes(s, scene)),
        Section::Stats | Section::Rules => lay_notes(s, Vec::new()),
    };
    let bounds = card_bounds(&laid.cards);
    let mut wires = paint_wires(&laid);
    if let Some(connect) = &s.board_connect {
        if let Some(card) = laid.cards.iter().find(
            |card| matches!(&card.press, Press::Place(id) | Press::Keep(id) if id == &connect.from),
        ) {
            let start = [card.x + card.w, card.y + card.h * 0.5];
            let end = [connect.tip.0, connect.tip.1];
            wires = wires.line(start, end, 2.0, LineCap::Round, shell::color("#C6A15A"));
        }
    }
    let z = s.graph_zoom.max(0.05);
    let cover_x = ((s.graph_view[2] - s.graph_pan.0) / z).max(bounds[2]);
    let cover_y = ((s.graph_view[3] - s.graph_pan.1) / z).max(bounds[3]);
    let mut world = el()
        .key("graph-world")
        .size(cover_x.max(640.0), cover_y.max(480.0))
        .shape(wires);
    let place_ids: Vec<(String, f32, f32, f32, f32)> = laid
        .cards
        .iter()
        .filter_map(|card| match &card.press {
            Press::Place(id) | Press::Keep(id) | Press::Enter(id) => {
                Some((id.clone(), card.x, card.y, card.w, card.h))
            }
            _ => None,
        })
        .collect();
    for (index, wire) in laid.wires.iter().enumerate() {
        let Some(a) = laid.cards.get(wire.from) else {
            continue;
        };
        let Some(b) = laid.cards.get(wire.to) else {
            continue;
        };
        let (Some(from_id), Some(to_id)) = (place_id_of(&a.press), place_id_of(&b.press)) else {
            continue;
        };
        // Prefer the directed exit that exists on `from`.
        let (edge_from, edge_to) = if scene
            .places
            .iter()
            .find(|place| place.id == from_id)
            .is_some_and(|place| place.exits.iter().any(|exit| exit == &to_id))
        {
            (from_id, to_id)
        } else {
            (to_id, from_id)
        };
        let mx = (a.x + a.w * 0.5 + b.x + b.w * 0.5) * 0.5 - 12.0;
        let my = (a.y + a.h * 0.5 + b.y + b.h * 0.5) * 0.5 - 12.0;
        let selected = s
            .graph_edge
            .as_ref()
            .is_some_and(|(f, t)| f == &edge_from && t == &edge_to);
        let label = format!("Exit {edge_from} to {edge_to}");
        let press_from = edge_from.clone();
        let press_to = edge_to.clone();
        let menu_from = edge_from.clone();
        let menu_to = edge_to.clone();
        world = world.child(
            Button::new(if selected { "•" } else { "·" })
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut Studio| s.select_graph_edge(&press_from, &press_to))
                .build(k)
                .on_secondary_press(move |s: &mut Studio, press: PointerPress, _| {
                    s.select_graph_edge(&menu_from, &menu_to);
                    s.open_board_menu(
                        BoardMenuKind::Edge {
                            from: menu_from.clone(),
                            to: menu_to.clone(),
                        },
                        press,
                    );
                })
                .absolute(mx, my)
                .size(24.0, 24.0)
                .label(label)
                .key(format!("graph-edge-{index}")),
        );
    }
    for card in laid.cards {
        world = world.child(paint_card(s, k, card, &place_ids));
    }
    if let Some(draft) = &s.board_draft {
        world = world.child(paint_draft(s, k, draft.x, draft.y));
    }
    (world, bounds)
}

fn place_id_of(press: &Press) -> Option<String> {
    match press {
        Press::Place(id) | Press::Keep(id) | Press::Enter(id) => Some(id.clone()),
        _ => None,
    }
}

fn paint_draft(s: &Studio, k: &Kit, x: f32, y: f32) -> El {
    let edit = s
        .board_draft
        .as_ref()
        .map(|draft| &draft.name)
        .expect("draft");
    col()
        .absolute(x, y)
        .w(248.0)
        .min_h(92.0)
        .padding(8.0)
        .gap(6.0)
        .radius(2.0)
        .fill(shell::bone_2())
        .border(2.0, shell::color("#C6A15A"))
        .child(shell::kicker(k, "New place"))
        .child(
            Field::new()
                .label("Name")
                .control(
                    TextInput::new(edit)
                        .label("Name")
                        .placeholder("Name the place")
                        .width(None)
                        .on_edit(|s: &mut Studio| s.board_draft_mut().expect("draft"))
                        .on_submit(|s: &mut Studio, _| s.commit_place_draft())
                        .build(k),
                )
                .build(k),
        )
        .child(
            Button::new("Create")
                .variant(ButtonVariant::Submit)
                .on_press(|s: &mut Studio| s.commit_place_draft())
                .build(k)
                .key("board-draft-commit"),
        )
        .key("board-draft-card")
}

fn card_bounds(cards: &[Card]) -> [f32; 4] {
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = 0.0_f32;
    let mut max_y = 0.0_f32;
    for card in cards {
        min_x = min_x.min(card.x);
        min_y = min_y.min(card.y);
        max_x = max_x.max(card.x + card.w);
        max_y = max_y.max(card.y + card.h);
    }
    if !min_x.is_finite() {
        return [0.0, 0.0, 480.0, 320.0];
    }
    [min_x - 32.0, min_y - 32.0, max_x + 32.0, max_y + 32.0]
}

struct Laid {
    cards: Vec<Card>,
    wires: Vec<Wire>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Lock {
    #[default]
    None,
    Forward,
    Reverse,
    Both,
}

#[derive(Debug, PartialEq, Eq)]
struct Wire {
    from: usize,
    to: usize,
    lock: Lock,
}

impl Wire {
    fn between(self, from: usize, to: usize) -> Self {
        Self { from, to, ..self }
    }
}

fn location_wires(s: &Studio, scene: &Scenario) -> Vec<Wire> {
    let indices: HashMap<_, _> = scene
        .places
        .iter()
        .enumerate()
        .map(|(index, place)| (place.id.as_str(), index))
        .collect();
    let mut links = BTreeMap::<_, [bool; 2]>::new();
    for (from, place) in scene.places.iter().enumerate() {
        let selected = matches!(&s.selection, Selection::Place(id) if id == &place.id);
        for exit in &place.exits {
            let Some(&to) = indices.get(exit.as_str()) else {
                continue;
            };
            if from == to {
                continue;
            }
            let draft = selected
                .then(|| s.drafts.get(&format!("door.{exit}.locked")))
                .flatten();
            let locked = draft.map_or_else(
                || {
                    place
                        .doors
                        .iter()
                        .find(|door| door.to == *exit)
                        .is_some_and(|door| door.locked)
                },
                |edit| edit.text == "true",
            );
            // Merge reciprocal exits into one wire without discarding the lock direction.
            links.entry((from.min(to), from.max(to))).or_default()[usize::from(from > to)] |=
                locked;
        }
    }
    links
        .into_iter()
        .map(|((from, to), locked)| Wire {
            from,
            to,
            lock: match locked {
                [false, false] => Lock::None,
                [true, false] => Lock::Forward,
                [false, true] => Lock::Reverse,
                [true, true] => Lock::Both,
            },
        })
        .collect()
}

fn wire_endpoints(from: &Card, to: &Card) -> Option<([f32; 2], [f32; 2])> {
    let a = [from.x + from.w / 2.0, from.y + from.h / 2.0];
    let b = [to.x + to.w / 2.0, to.y + to.h / 2.0];
    let d = [b[0] - a[0], b[1] - a[1]];
    if d[0] == 0.0 && d[1] == 0.0 {
        return None;
    }
    let inset = |card: &Card| {
        let x = if d[0] == 0.0 {
            f32::INFINITY
        } else {
            card.w / d[0].abs()
        };
        let y = if d[1] == 0.0 {
            f32::INFINITY
        } else {
            card.h / d[1].abs()
        };
        x.min(y) / 2.0
    };
    let start = inset(from);
    let end = inset(to);
    (start + end < 1.0).then(|| {
        (
            [a[0] + d[0] * start, a[1] + d[1] * start],
            [b[0] - d[0] * end, b[1] - d[1] * end],
        )
    })
}

// A direct wire can pass behind another card. Keep its lock in the largest exposed span.
fn lock_span(wire: &Wire, cards: &[Card], a: [f32; 2], b: [f32; 2]) -> (f32, f32) {
    let d = [b[0] - a[0], b[1] - a[1]];
    let mut blocked = Vec::new();
    for (index, card) in cards.iter().enumerate() {
        if index == wire.from || index == wire.to {
            continue;
        }
        let min = [card.x - 4.0, card.y - 4.0];
        let max = [card.x + card.w + 4.0, card.y + card.h + 4.0];
        let (mut start, mut end) = (0.0_f32, 1.0_f32);
        for axis in 0..2 {
            if d[axis] == 0.0 {
                if a[axis] < min[axis] || a[axis] > max[axis] {
                    end = 0.0;
                    break;
                }
                continue;
            }
            let near = (min[axis] - a[axis]) / d[axis];
            let far = (max[axis] - a[axis]) / d[axis];
            start = start.max(near.min(far));
            end = end.min(near.max(far));
        }
        if start < end {
            blocked.push((start, end));
        }
    }
    blocked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut best = (0.0, 0.0);
    let mut cursor = 0.0_f32;
    for (start, end) in blocked.into_iter().chain([(1.0, 1.0)]) {
        if start - cursor > best.1 - best.0 {
            best = (cursor, start);
        }
        cursor = cursor.max(end);
    }
    best
}

/// A way between two places, on paper.
const WIRE: &str = "#6b4a1e";

fn paint_wires(laid: &Laid) -> Shape {
    let plain = shell::color(WIRE);
    let locked_ink = shell::brass();
    let mut shape = Shape::new();
    let mut locks = Vec::new();
    for wire in &laid.wires {
        let (Some(from), Some(to)) = (laid.cards.get(wire.from), laid.cards.get(wire.to)) else {
            continue;
        };
        let Some((a, b)) = wire_endpoints(from, to) else {
            continue;
        };
        shape = if wire.lock == Lock::None {
            shape.line(a, b, 1.5, LineCap::Round, plain)
        } else {
            locks.push((wire, a, b));
            shape.line(a, b, 2.0, LineCap::Round, locked_ink)
        };
    }
    // Draw the inline markers above every wire, but still below the cards.
    for (wire, a, b) in locks {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx.hypot(dy);
        let (start, end) = lock_span(wire, &laid.cards, a, b);
        let scale = ((end - start) * length / 34.0).min(1.0);
        if scale <= 0.0 {
            continue;
        }
        let t = (start + end) / 2.0;
        let (x, y) = (a[0] + dx * t, a[1] + dy * t);
        let point = |ox: f32, oy: f32| [x + ox * scale, y + oy * scale];
        let width = 1.7 * scale;
        shape = shape
            .rect(
                [x - 7.0 * scale, y - 8.0 * scale, 14.0 * scale, 16.0 * scale],
                crate::paper::paper(),
            )
            .stroke(
                [
                    point(-3.0, -1.0),
                    point(-3.0, -6.0),
                    point(3.0, -6.0),
                    point(3.0, -1.0),
                ],
                width,
                locked_ink,
            )
            .rect(
                [x - 5.0 * scale, y - scale, 10.0 * scale, 7.0 * scale],
                locked_ink,
            );
        if wire.lock != Lock::Both {
            let sign = if wire.lock == Lock::Forward {
                1.0
            } else {
                -1.0
            };
            let (ux, uy) = (sign * dx / length, sign * dy / length);
            shape = shape.stroke(
                [
                    point(10.0 * ux - 4.0 * uy, 10.0 * uy + 4.0 * ux),
                    point(15.0 * ux, 15.0 * uy),
                    point(10.0 * ux + 4.0 * uy, 10.0 * uy - 4.0 * ux),
                ],
                width,
                locked_ink,
            );
        }
    }
    shape
}

struct Card {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: &'static str,
    /// Start / End badge for location nodes.
    mark: Option<&'static str>,
    title: String,
    detail: String,
    selected: bool,
    key: String,
    press: Press,
    enter: Option<String>,
    /// Show a connect port on location cards.
    port: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Press {
    Place(String),
    Keep(String),
    Enter(String),
    Feature { place: String, id: String },
    Person(String),
    Item(String),
    Threat(String),
    Fact(String),
    Aim(usize),
    Sheet(String),
    GhostFeature { place: String },
    GhostReturn { place: String, from: String },
}

fn location_mark(scene: &Scenario, place_id: &str) -> Option<&'static str> {
    let start = !scene.starting.is_empty() && scene.starting == place_id;
    let end = !scene.ending.is_empty() && scene.ending == place_id;
    match (start, end) {
        (true, true) => Some("Start · End"),
        (true, false) => Some("Start"),
        (false, true) => Some("End"),
        _ => None,
    }
}

fn location_card(
    s: &Studio,
    scene: &Scenario,
    place: &Place,
    press: Press,
    enter: Option<String>,
    port: bool,
) -> Card {
    Card {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        kind: "Location",
        mark: location_mark(scene, &place.id),
        title: place.name.clone(),
        detail: brief(&place.description),
        selected: matches!(&s.selection, Selection::Place(id) if id == &place.id),
        key: format!("graph-place-{}", place.id),
        press,
        enter,
        port: port.then(|| place.id.clone()),
    }
}

/// Who and what is at a place, counted for its card: "2 people · 1 item".
pub(crate) fn here_line(scene: &Scenario, place: &str) -> String {
    let count = |n: usize, one: &str, many: &str| match n {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{n} {many}")),
    };
    [
        count(
            scene.people.iter().filter(|row| row.place == place).count(),
            "person",
            "people",
        ),
        count(
            scene
                .threats
                .iter()
                .filter(|row| row.place == place)
                .count(),
            "threat",
            "threats",
        ),
        count(
            scene.items.iter().filter(|row| row.at == place).count(),
            "item",
            "items",
        ),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

fn place_has_lock(place: &Place) -> bool {
    place.doors.iter().any(|door| door.locked)
}

fn lay_map(s: &Studio, scene: &Scenario) -> Laid {
    let cols = (scene.places.len() as f32).sqrt().ceil().max(1.0) as usize;
    const COL_W: f32 = 248.0;
    const GAP_X: f32 = 48.0;
    const GAP_Y: f32 = 36.0;
    const PAD: f32 = 20.0;
    const CARD_H: f32 = 92.0;
    let locked_ids: std::collections::HashSet<&str> = if s.board_filter_locked {
        scene
            .places
            .iter()
            .flat_map(|place| {
                place
                    .doors
                    .iter()
                    .filter(|door| door.locked)
                    .flat_map(|door| [place.id.as_str(), door.to.as_str()])
            })
            .collect()
    } else {
        Default::default()
    };
    let mut cards = Vec::new();
    let mut index = 0usize;
    for place in &scene.places {
        if s.board_filter_locked
            && !locked_ids.contains(place.id.as_str())
            && !place_has_lock(place)
        {
            continue;
        }
        let laid_x = PAD + (index % cols) as f32 * (COL_W + GAP_X);
        let laid_y = PAD + (index / cols) as f32 * (CARD_H + GAP_Y);
        let (x, y) = s
            .node_at(&format!("place:{}", place.id))
            .unwrap_or((laid_x, laid_y));
        cards.push(Card {
            x,
            y,
            w: COL_W,
            h: CARD_H,
            ..location_card(
                s,
                scene,
                place,
                Press::Place(place.id.clone()),
                Some(place.id.clone()),
                true,
            )
        });
        index += 1;
    }
    // `location_wires` indexes the full place list; remap onto the (possibly filtered) cards.
    let wires = wires_for_cards(s, scene, &cards);
    Laid { cards, wires }
}

fn wires_for_cards(s: &Studio, scene: &Scenario, cards: &[Card]) -> Vec<Wire> {
    let card_index = |id: &str| -> Option<usize> {
        cards.iter().position(|card| {
            matches!(
                &card.press,
                Press::Place(place) | Press::Keep(place) | Press::Enter(place) if place == id
            )
        })
    };
    location_wires(s, scene)
        .into_iter()
        .filter_map(|wire| {
            let from_id = scene.places.get(wire.from)?.id.as_str();
            let to_id = scene.places.get(wire.to)?.id.as_str();
            Some(Wire {
                from: card_index(from_id)?,
                to: card_index(to_id)?,
                lock: wire.lock,
            })
        })
        .collect()
}

fn lay_inside(s: &Studio, scene: &Scenario, focus: &str) -> Laid {
    let Some(focus_index) = scene.places.iter().position(|place| place.id == focus) else {
        return lay_map(s, scene);
    };
    let place = &scene.places[focus_index];
    let mut cards = Vec::new();
    let (lx, ly) = s
        .node_at(&format!("keep:{}", place.id))
        .unwrap_or((24.0, 24.0));
    cards.push(Card {
        x: lx,
        y: ly,
        w: 260.0,
        h: 110.0,
        ..location_card(s, scene, place, Press::Keep(place.id.clone()), None, true)
    });
    let mut extras: Vec<Card> = Vec::new();
    let mut wires = Vec::new();
    let mut missing_returns: Vec<Card> = Vec::new();
    for wire in location_wires(s, scene) {
        let neighbor = if wire.from == focus_index {
            wire.to
        } else if wire.to == focus_index {
            wire.from
        } else {
            continue;
        };
        let other = &scene.places[neighbor];
        let card_index = extras.len() + 1;
        let (from, to) = if wire.from == focus_index {
            (0, card_index)
        } else {
            (card_index, 0)
        };
        wires.push(wire.between(from, to));
        extras.push(Card {
            w: 220.0,
            h: 84.0,
            ..location_card(s, scene, other, Press::Enter(other.id.clone()), None, true)
        });
        // Neighbor already walks here; offer an exit back from this place.
        let walks_out = place.exits.iter().any(|exit| exit == &other.id);
        if !walks_out {
            missing_returns.push(Card {
                x: 0.0,
                y: 0.0,
                w: 220.0,
                h: 64.0,
                kind: "Ghost",
                mark: None,
                title: format!("Add return to {}", other.name),
                detail: String::new(),
                selected: false,
                key: format!("graph-ghost-return-{}-{}", place.id, other.id),
                press: Press::GhostReturn {
                    place: place.id.clone(),
                    from: other.id.clone(),
                },
                enter: None,
                port: None,
            });
        }
    }
    let neighbor_count = extras.len();
    extras.extend(missing_returns);
    if place.features.is_empty() {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 64.0,
            kind: "Ghost",
            mark: None,
            title: "Add feature".into(),
            detail: String::new(),
            selected: false,
            key: format!("graph-ghost-feature-{}", place.id),
            press: Press::GhostFeature {
                place: place.id.clone(),
            },
            enter: None,
            port: None,
        });
    }
    for feature in &place.features {
        let on = s.selection
            == Selection::Feature {
                place: place.id.clone(),
                id: feature.id.clone(),
            };
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: "In the place",
            mark: None,
            title: feature.name.clone(),
            detail: brief(&feature.text),
            selected: on,
            key: format!("graph-feat-{}-{}", place.id, feature.id),
            press: Press::Feature {
                place: place.id.clone(),
                id: feature.id.clone(),
            },
            enter: None,
            port: None,
        });
    }
    for person in scene
        .people
        .iter()
        .filter(|person| person.place == place.id)
    {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: "Person",
            mark: None,
            title: person.name.clone(),
            detail: brief(&person.personality),
            selected: s.selection == Selection::Person(person.id.clone()),
            key: format!("graph-person-{}", person.id),
            press: Press::Person(person.id.clone()),
            enter: None,
            port: None,
        });
    }
    for item in scene.items.iter().filter(|item| item.at == place.id) {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: item.card_kind(),
            mark: None,
            title: item.name.clone(),
            detail: brief(&item.note),
            selected: s.selection == Selection::Item(item.id.clone()),
            key: format!("graph-item-{}", item.id),
            press: Press::Item(item.id.clone()),
            enter: None,
            port: None,
        });
    }
    for threat in scene
        .threats
        .iter()
        .filter(|threat| threat.place == place.id)
    {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: "Threat",
            mark: None,
            title: threat.name.clone(),
            detail: brief(&threat.note),
            selected: s.selection == Selection::Threat(threat.id.clone()),
            key: format!("graph-threat-{}", threat.id),
            press: Press::Threat(threat.id.clone()),
            enter: None,
            port: None,
        });
    }
    for (index, card) in extras.iter_mut().enumerate() {
        let column = index % 3;
        let row_index = index / 3;
        let fallback = (
            lx + column as f32 * 244.0,
            ly + 150.0 + row_index as f32 * 100.0,
        );
        let at = node_key(&card.press)
            .and_then(|key| s.node_at(&key))
            .unwrap_or(fallback);
        card.x = at.0;
        card.y = at.1;
        if index >= neighbor_count
            && !matches!(
                card.press,
                Press::GhostFeature { .. } | Press::GhostReturn { .. }
            )
        {
            wires.push(Wire {
                from: 0,
                to: index + 1,
                lock: Lock::None,
            });
        }
    }
    cards.extend(extras);
    Laid { cards, wires }
}

struct Note {
    kind: &'static str,
    title: String,
    detail: String,
    selected: bool,
    key: String,
    press: Press,
}

/// The pages that are lists. Only places have positions worth a map.
fn listed(s: &Studio, scene: &crate::model::Scenario) -> Option<Vec<Note>> {
    match s.section {
        Section::People => Some(people_nodes(s, scene)),
        Section::Items => Some(item_nodes(s, scene, false)),
        Section::Weapons => Some(item_nodes(s, scene, true)),
        Section::Flow => Some(flow_nodes(s, scene)),
        Section::Sheets => Some(sheet_nodes(s, scene)),
        Section::Locations | Section::Stats | Section::Rules => None,
    }
}

/// What one row says: its name, a line about it, and its kind at the end.
fn row_words(scene: &crate::model::Scenario, note: &Note) -> (String, String, String) {
    let kind = note.kind.to_owned();
    match &note.press {
        Press::Person(id) => {
            let at = scene
                .people
                .iter()
                .find(|person| &person.id == id)
                .map(|person| where_named(scene, &person.place))
                .unwrap_or_default();
            (note.title.clone(), join_words(&at, &note.detail), kind)
        }
        Press::Threat(id) => {
            let at = scene
                .threats
                .iter()
                .find(|threat| &threat.id == id)
                .map(|threat| where_named(scene, &threat.place))
                .unwrap_or_default();
            (note.title.clone(), join_words(&at, &note.detail), kind)
        }
        Press::Item(id) => {
            let item = scene.items.iter().find(|item| &item.id == id);
            let at = match item {
                Some(item) if item.at.is_empty() => "Not placed".to_owned(),
                Some(item) => where_named(scene, &item.at),
                None => String::new(),
            };
            let about = item.map(|item| brief(&item.note)).unwrap_or_default();
            (note.title.clone(), join_words(&at, &about), kind)
        }
        // A fact has no name of its own, so its text leads.
        Press::Fact(_) if !note.detail.is_empty() => (note.detail.clone(), String::new(), kind),
        _ => (note.title.clone(), note.detail.clone(), kind),
    }
}

fn join_words(first: &str, second: &str) -> String {
    match (first.is_empty(), second.is_empty()) {
        (true, _) => second.to_owned(),
        (_, true) => first.to_owned(),
        _ => format!("{first}. {second}"),
    }
}

/// A page of the scenario as a plain list: one row each, pressed to open it
/// in the panel beside.
fn plain_list(s: &Studio, k: &Kit, scene: &crate::model::Scenario, notes: Vec<Note>) -> El {
    let name = page_name(s);
    let mut list = col()
        .w_full()
        .max_w(860.0)
        .min_w(0.0)
        .role("list")
        .label(name.to_owned())
        .key("board-list");
    if notes.is_empty() {
        list = list.child(crate::parts::empty(
            k,
            "board-list-empty",
            &format!("No {} yet", name.to_lowercase()),
            "Add the first one from the menu on the left.",
            None,
        ));
    }
    for note in notes {
        let (title, about, kind) = row_words(scene, &note);
        let press = note.press.clone();
        let line = crate::parts::list_row(
            k,
            note.key.clone(),
            &title,
            &about,
            &kind,
            note.selected,
            move |s: &mut Studio| match &press {
                Press::Person(id) => s.select_person(id),
                Press::Item(id) => s.select_item(id),
                Press::Threat(id) => s.select_threat(id),
                Press::Fact(id) => s.select_fact(id),
                Press::Aim(index) => s.select_aim(*index),
                Press::Sheet(id) => s.select_sheet(id),
                _ => {}
            },
        );
        let menu = match note.press {
            Press::Person(id) => Some(BoardMenuKind::Person(id)),
            Press::Item(id) => Some(BoardMenuKind::Item(id)),
            Press::Threat(id) => Some(BoardMenuKind::Threat(id)),
            Press::Fact(id) => Some(BoardMenuKind::Fact(id)),
            Press::Sheet(id) => Some(BoardMenuKind::Sheet(id)),
            _ => None,
        };
        list = list.child(match menu {
            Some(menu) => line.on_secondary_press(move |s: &mut Studio, press: PointerPress, _| {
                match &menu {
                    BoardMenuKind::Person(id) => s.select_person(id),
                    BoardMenuKind::Item(id) => s.select_item(id),
                    BoardMenuKind::Threat(id) => s.select_threat(id),
                    BoardMenuKind::Fact(id) => s.select_fact(id),
                    BoardMenuKind::Sheet(id) => s.select_sheet(id),
                    _ => {}
                }
                s.open_board_menu(menu.clone(), press);
            }),
            None => line,
        });
    }
    shell::scrolling(
        col()
            .w_full()
            .min_w(0.0)
            .px(34.0)
            .pt(23.0)
            .pb(65.0)
            .gap(12.0)
            .child(crate::paper::section_title(k, name))
            .child(list),
    )
}

fn lay_notes(s: &Studio, notes: Vec<Note>) -> Laid {
    let cols = (notes.len() as f32).sqrt().ceil().max(1.0) as usize;
    let mut cards = Vec::new();
    for (index, note) in notes.into_iter().enumerate() {
        let column = index % cols;
        let row_index = index / cols;
        let fallback = (
            36.0 + column as f32 * 250.0,
            36.0 + row_index as f32 * 120.0,
        );
        let at = node_key(&note.press)
            .and_then(|key| s.node_at(&key))
            .unwrap_or(fallback);
        cards.push(Card {
            x: at.0,
            y: at.1,
            w: 230.0,
            h: 96.0,
            kind: note.kind,
            mark: None,
            title: note.title,
            detail: note.detail,
            selected: note.selected,
            key: note.key,
            press: note.press,
            enter: None,
            port: None,
        });
    }
    Laid {
        cards,
        wires: Vec::new(),
    }
}

fn node_key(press: &Press) -> Option<String> {
    match press {
        Press::Place(id) => Some(format!("place:{id}")),
        Press::Keep(id) => Some(format!("keep:{id}")),
        Press::Feature { place, id } => Some(format!("feat:{place}:{id}")),
        Press::Person(id) => Some(format!("person:{id}")),
        Press::Item(id) => Some(format!("item:{id}")),
        Press::Threat(id) => Some(format!("threat:{id}")),
        Press::Fact(id) => Some(format!("fact:{id}")),
        Press::Aim(index) => Some(format!("aim:{index}")),
        Press::Sheet(id) => Some(format!("sheet:{id}")),
        Press::Enter(_) | Press::GhostFeature { .. } | Press::GhostReturn { .. } => None,
    }
}

fn people_nodes(s: &Studio, scene: &crate::model::Scenario) -> Vec<Note> {
    let mut notes = Vec::new();
    for person in &scene.people {
        notes.push(Note {
            kind: "Person",
            title: person.name.clone(),
            detail: brief(&person.personality),
            selected: s.selection == Selection::Person(person.id.clone()),
            key: format!("graph-person-{}", person.id),
            press: Press::Person(person.id.clone()),
        });
    }
    for threat in &scene.threats {
        notes.push(Note {
            kind: "Threat",
            title: threat.name.clone(),
            detail: brief(&threat.note),
            selected: s.selection == Selection::Threat(threat.id.clone()),
            key: format!("graph-threat-{}", threat.id),
            press: Press::Threat(threat.id.clone()),
        });
    }
    notes
}

fn item_nodes(s: &Studio, scene: &crate::model::Scenario, gear: bool) -> Vec<Note> {
    scene
        .items
        .iter()
        .filter(|item| item.is_gear() == gear)
        .map(|item| Note {
            kind: item.card_kind(),
            title: item.name.clone(),
            detail: if item.at.is_empty() {
                brief(&item.note)
            } else {
                format!("At {}", item.at)
            },
            selected: s.selection == Selection::Item(item.id.clone()),
            key: format!("graph-item-{}", item.id),
            press: Press::Item(item.id.clone()),
        })
        .collect()
}

fn flow_nodes(s: &Studio, scene: &crate::model::Scenario) -> Vec<Note> {
    let mut notes = Vec::new();
    for fact in &scene.facts {
        notes.push(Note {
            kind: if fact.gm_only { "GM only" } else { "Known" },
            title: fact.id.clone(),
            detail: brief(&fact.text),
            selected: s.selection == Selection::Fact(fact.id.clone()),
            key: format!("graph-fact-{}", fact.id),
            press: Press::Fact(fact.id.clone()),
        });
    }
    for (index, aim) in scene.aims.iter().enumerate() {
        notes.push(Note {
            kind: "Aim",
            title: aim.name.clone(),
            detail: brief(&aim.description),
            selected: s.selection == Selection::Aim(index),
            key: format!("graph-aim-{index}"),
            press: Press::Aim(index),
        });
    }
    notes
}

fn sheet_nodes(s: &Studio, scene: &crate::model::Scenario) -> Vec<Note> {
    scene
        .sheets
        .iter()
        .map(|sheet| Note {
            kind: "Sheet",
            title: sheet.name.clone(),
            detail: brief(&sheet.note),
            selected: s.selection == Selection::Sheet(sheet.id.clone()),
            key: format!("graph-sheet-{}", sheet.id),
            press: Press::Sheet(sheet.id.clone()),
        })
        .collect()
}

fn paint_card(s: &Studio, k: &Kit, card: Card, place_hits: &[(String, f32, f32, f32, f32)]) -> El {
    let ghost = matches!(
        card.press,
        Press::GhostFeature { .. } | Press::GhostReturn { .. }
    );
    let border = if card.selected {
        "#C6A15A"
    } else if ghost {
        "#8a7a60"
    } else {
        "#c4a574"
    };
    let width = if card.selected { 2.0 } else { 1.0 };
    let mut head = row().w_full().gap(6.0).items_center().child(
        // The menu and the panel call them places.
        text(
            if card.kind == "Location" {
                "Place"
            } else {
                card.kind
            }
            .to_owned(),
        )
        .font(k.ty.small)
        .color(shell::color("#6b4a1e")),
    );
    if let Some(mark) = card.mark {
        head = head.child(
            text(mark.to_owned())
                .font(k.ty.small)
                .color(shell::color("#C6A15A")),
        );
    }
    let connecting = s
        .board_connect
        .as_ref()
        .is_some_and(|c| card.port.as_ref() == Some(&c.from));
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(2.0)
        .grow(1.0)
        .child(head)
        .child(
            text(card.title.clone())
                .font(shell_title(k))
                .color(shell::ink())
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    if !card.detail.is_empty() {
        body = body.child(
            text(card.detail)
                .font(k.ty.small)
                .color(shell::color("#5c5146"))
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    let here = match &card.press {
        Press::Place(id) | Press::Keep(id) | Press::Enter(id) => s
            .open_scenario()
            .map(|scene| (id.clone(), here_line(scene, id)))
            .filter(|(_, line)| !line.is_empty()),
        _ => None,
    };
    // Keep the occupancy line on the card. Title and description may clip; the count may not.
    let body = if let Some((id, line)) = here {
        col()
            .w_full()
            .min_w(0.0)
            .min_h(0.0)
            .grow(1.0)
            .gap(2.0)
            .child(body.grow(1.0).min_h(0.0).clip_soft(0.0))
            .child(
                text(line)
                    .font(k.ty.small)
                    .color(shell::color("#6B4A1E"))
                    .w_full()
                    .min_w(0.0)
                    .key(format!("place-count-{id}")),
            )
    } else {
        body
    };
    let mut node = col()
        .absolute(card.x, card.y)
        .size(card.w, card.h)
        .padding(8.0)
        .gap(4.0)
        .radius(2.0)
        .fill(if ghost {
            shell::bone_2().alpha(0.55)
        } else {
            shell::bone_2()
        })
        .border(
            width,
            if connecting {
                shell::color("#C6A15A")
            } else {
                shell::color(border)
            },
        )
        .clip_soft(0.0)
        .child(body);
    if let Some(from) = card.port.clone() {
        let port_origin = (card.x + card.w, card.y + card.h * 0.5);
        let hits = place_hits.to_vec();
        let from_press = from.clone();
        let from_drag = from.clone();
        let from_key = from.clone();
        node = node.child(
            Button::new("→")
                .variant(ButtonVariant::Ghost)
                .help("Link to another place. Press the place it leads to, or drag there.")
                .on_press(move |s: &mut Studio| {
                    s.board_begin_connect(&from_press, port_origin);
                })
                .build(k)
                .on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
                    let z = s.graph_zoom.max(0.05);
                    match d.phase {
                        Phase::Down => s.board_begin_connect(&from_drag, port_origin),
                        Phase::Move => {
                            s.board_connect_tip((
                                port_origin.0 + d.dx / z,
                                port_origin.1 + d.dy / z,
                            ));
                        }
                        Phase::Up => {
                            if d.cancelled() || d.escaped() {
                                s.board_cancel_connect();
                            } else {
                                let tip = (port_origin.0 + d.dx / z, port_origin.1 + d.dy / z);
                                if let Some(to) = s.board_hit_place(tip, &hits) {
                                    s.board_try_complete_connect(&to);
                                } else {
                                    s.board_cancel_connect();
                                }
                            }
                        }
                    }
                    tx.instant();
                })
                .pin(None, None, Some(2.0), Some(2.0))
                .key(format!("graph-port-{from_key}")),
        );
    }
    let enter = card.enter.clone();
    let enter_neighbor = matches!(card.press, Press::Enter(_)).then(|| match &card.press {
        Press::Enter(id) => id.clone(),
        _ => unreachable!(),
    });
    let shown = (card.x, card.y);
    let drag_node = node_key(&card.press);
    node = match card.press.clone() {
        Press::Place(id) => node.on_press(move |s: &mut Studio| s.select_place(&id)),
        Press::Keep(id) => node.on_press(move |s: &mut Studio| s.select_place_here(&id)),
        Press::Enter(id) => node.on_press(move |s: &mut Studio| s.enter_place(&id)),
        Press::Feature { place, id } => {
            node.on_press(move |s: &mut Studio| s.select_feature(&place, &id))
        }
        Press::Person(id) => node.on_press(move |s: &mut Studio| s.select_person(&id)),
        Press::Item(id) => node.on_press(move |s: &mut Studio| s.select_item(&id)),
        Press::Threat(id) => node.on_press(move |s: &mut Studio| s.select_threat(&id)),
        Press::Fact(id) => node.on_press(move |s: &mut Studio| s.select_fact(&id)),
        Press::Aim(index) => node.on_press(move |s: &mut Studio| s.select_aim(index)),
        Press::Sheet(id) => node.on_press(move |s: &mut Studio| s.select_sheet(&id)),
        Press::GhostFeature { .. } => node.on_press(|s: &mut Studio| s.add_feature_here()),
        Press::GhostReturn { place, from } => node.on_press(move |s: &mut Studio| {
            // `place` is the focused room; `from` is the neighbor to walk back to.
            s.connect(&place, &from);
            s.status = format!("Linked {place} → {from}.");
        }),
    };
    if let Some(id) = drag_node {
        node = node.on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
            if s.board_connect.is_some() {
                return;
            }
            if d.phase == Phase::Down {
                s.select_node(&id);
            }
            s.drag_node(&id, shown, d);
            tx.instant();
        });
    }
    if let Some(id) = enter.or(enter_neighbor) {
        node = node.on_double_press(move |s: &mut Studio| s.enter_place(&id));
    }
    node = match card.press {
        Press::Place(id) | Press::Keep(id) | Press::Enter(id) => {
            node.on_secondary_press(move |s: &mut Studio, press: PointerPress, _| {
                s.select_place(&id);
                s.open_board_menu(BoardMenuKind::Place { id: id.clone() }, press);
            })
        }
        Press::Person(id) => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_person(&id);
            s.open_board_menu(BoardMenuKind::Person(id.clone()), press);
        }),
        Press::Item(id) => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_item(&id);
            s.open_board_menu(BoardMenuKind::Item(id.clone()), press);
        }),
        Press::Threat(id) => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_threat(&id);
            s.open_board_menu(BoardMenuKind::Threat(id.clone()), press);
        }),
        Press::Feature { place, id } => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_feature(&place, &id);
            s.open_board_menu(
                BoardMenuKind::Feature {
                    place: place.clone(),
                    id: id.clone(),
                },
                press,
            );
        }),
        Press::Fact(id) => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_fact(&id);
            s.open_board_menu(BoardMenuKind::Fact(id.clone()), press);
        }),
        Press::Sheet(id) => node.on_secondary_press(move |s: &mut Studio, press, _| {
            s.select_sheet(&id);
            s.open_board_menu(BoardMenuKind::Sheet(id.clone()), press);
        }),
        _ => node,
    };
    node.key(card.key)
}

fn mount_board_context_menu(s: &Studio, k: &Kit, layer: &mut Vec<El>, trigger: El) -> El {
    let point = s.board_menu.as_ref().map(|menu| menu.at);
    let kind = s.board_menu.as_ref().map(|menu| menu.kind.clone());
    let mut menu = context_menu("board-ctx", trigger, point)
        .standard()
        .surface_fill(shell::plate(k))
        .inner_border(1.0)
        .min_width(180.0)
        .on_close(|s: &mut Studio| s.board_menu = None);

    match kind {
        Some(BoardMenuKind::Canvas { world }) => {
            if s.section == Section::Locations && s.focus.is_empty() {
                menu = menu.item(
                    MenuItem::new("New place here")
                        .key("board-ctx-place-new")
                        .on_select(move |s: &mut Studio| {
                            s.start_place_draft(Some(world));
                            s.board_menu = None;
                        }),
                );
            }
            menu =
                menu.item(MenuItem::new("Tidy up").key("board-ctx-tidy").on_select(
                    |s: &mut Studio| {
                        s.tidy_board();
                        s.board_menu = None;
                    },
                ))
                .item(
                    MenuItem::new("Fit all")
                        .key("board-ctx-fit")
                        .on_select(|s: &mut Studio| {
                            s.fit_board();
                            s.board_menu = None;
                        }),
                )
                .separator()
                .item(
                    MenuItem::new("Save view")
                        .key("board-ctx-save-view")
                        .on_select(|s: &mut Studio| {
                            s.save_board_view();
                            s.board_menu = None;
                        }),
                )
                .item({
                    let can = s.board_views.contains_key(&s.board_view_key());
                    MenuItem::new("Restore view")
                        .key("board-ctx-restore-view")
                        .disabled(!can)
                        .on_select(|s: &mut Studio| {
                            s.restore_board_view();
                            s.board_menu = None;
                        })
                });
        }
        Some(BoardMenuKind::Place { id }) => {
            let is_start = s.open_scenario().is_some_and(|scene| scene.starting == id);
            let is_end = s.open_scenario().is_some_and(|scene| scene.ending == id);
            let can_remove = s
                .open_scenario()
                .is_some_and(|scene| scene.places.len() > 1 && scene.starting != id);
            let enter_label = if s.focus.is_empty() {
                "Enter place"
            } else {
                "Focus this place"
            };
            let place = id.clone();
            let place_connect = id.clone();
            let place_start = id.clone();
            let place_end = id.clone();
            let place_doors = id.clone();
            let place_remove = id.clone();
            menu = menu
                .item(MenuItem::new(enter_label).key("board-ctx-enter").on_select(
                    move |s: &mut Studio| {
                        s.enter_place(&place);
                        s.board_menu = None;
                    },
                ))
                .item(
                    MenuItem::new("Connect from here")
                        .key("board-ctx-connect")
                        .on_select(move |s: &mut Studio| {
                            let tip = s
                                .node_pos
                                .get(&s.pos_key(&format!("place:{place_connect}")))
                                .copied()
                                .unwrap_or((0.0, 0.0));
                            s.board_begin_connect(&place_connect, (tip.0 + 140.0, tip.1 + 40.0));
                            s.board_menu = None;
                        }),
                )
                .separator()
                .item(
                    MenuItem::new("Set as start")
                        .key("board-ctx-start")
                        .checked(is_start)
                        .on_select(move |s: &mut Studio| {
                            s.mark_place_as_start(&place_start);
                            s.board_menu = None;
                        }),
                )
                .item(
                    MenuItem::new("Set as ending")
                        .key("board-ctx-end")
                        .checked(is_end)
                        .on_select(move |s: &mut Studio| {
                            s.mark_place_as_end(&place_end);
                            s.board_menu = None;
                        }),
                )
                .separator()
                .item(
                    MenuItem::new("Edit doors…")
                        .key("board-ctx-doors")
                        .on_select(move |s: &mut Studio| {
                            s.open_place_doors(&place_doors);
                            s.board_menu = None;
                        }),
                )
                .item(
                    MenuItem::new("Remove place")
                        .key("board-ctx-remove")
                        .danger(true)
                        .disabled(!can_remove)
                        .on_select(move |s: &mut Studio| {
                            s.board_remove_place(&place_remove);
                            s.board_menu = None;
                        }),
                );
        }
        Some(BoardMenuKind::Edge { from, to }) => {
            let locked = s
                .open_scenario()
                .and_then(|scene| scene.places.iter().find(|place| place.id == from))
                .and_then(|place| place.doors.iter().find(|door| door.to == to))
                .is_some_and(|door| door.locked);
            let lock_from = from.clone();
            let lock_to = to.clone();
            let doors_from = from.clone();
            let doors_to = to.clone();
            let cut_from = from.clone();
            let cut_to = to.clone();
            menu = menu
                .item(
                    MenuItem::new(if locked { "Unlock exit" } else { "Lock exit" })
                        .key("board-ctx-edge-lock")
                        .on_select(move |s: &mut Studio| {
                            s.graph_edge = Some((lock_from.clone(), lock_to.clone()));
                            s.toggle_graph_edge_lock();
                            s.board_menu = None;
                        }),
                )
                .item(
                    MenuItem::new("Edit door…")
                        .key("board-ctx-edge-doors")
                        .on_select(move |s: &mut Studio| {
                            s.select_graph_edge(&doors_from, &doors_to);
                            s.board_menu = None;
                        }),
                )
                .separator()
                .item(
                    MenuItem::new("Disconnect")
                        .key("board-ctx-edge-cut")
                        .danger(true)
                        .on_select(move |s: &mut Studio| {
                            s.graph_edge = Some((cut_from.clone(), cut_to.clone()));
                            s.disconnect_graph_edge();
                            s.board_menu = None;
                        }),
                );
        }
        Some(
            BoardMenuKind::Person(_)
            | BoardMenuKind::Item(_)
            | BoardMenuKind::Threat(_)
            | BoardMenuKind::Feature { .. }
            | BoardMenuKind::Fact(_)
            | BoardMenuKind::Sheet(_),
        ) => {
            let can_place = !s.focus.is_empty()
                && matches!(
                    kind,
                    Some(
                        BoardMenuKind::Person(_)
                            | BoardMenuKind::Item(_)
                            | BoardMenuKind::Threat(_)
                    )
                );
            menu = menu.item(
                MenuItem::new("Inspect")
                    .key("board-ctx-inspect")
                    .on_select(|s: &mut Studio| s.board_menu = None),
            );
            if can_place {
                menu = menu.item(
                    MenuItem::new("Place in this room")
                        .key("board-ctx-at-focus")
                        .on_select(|s: &mut Studio| {
                            s.place_selection_on_focus();
                            s.board_menu = None;
                        }),
                );
            }
            menu = menu.separator().item(
                MenuItem::new("Remove")
                    .key("board-ctx-entity-remove")
                    .danger(true)
                    .on_select(|s: &mut Studio| {
                        s.edit_entity_order(None);
                        s.board_menu = None;
                    }),
            );
        }
        None => {}
    }

    menu.build(k, layer)
}

fn shell_title(k: &Kit) -> rune::TextStyle {
    rune::TextStyle {
        family: rune::Family::Named("IM FELL English"),
        size: 15.0,
        weight: 400.0,
        ..k.ty.body_medium
    }
}

fn brief(text: &str) -> String {
    let line = text.lines().next().unwrap_or("").trim();
    let mut count = 0;
    for (index, _) in line.char_indices() {
        if count == 72 {
            return format!("{}…", &line[..index]);
        }
        count += 1;
    }
    line.to_string()
}

fn add_button(k: &Kit, label: &str, key: &str, on_press: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .on_press(on_press)
        .build(k)
        .key(key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Door, Feature};

    fn place(id: &str, exits: &[&str], locked: &[&str]) -> Place {
        Place {
            id: id.into(),
            name: id.into(),
            exits: exits.iter().map(|to| (*to).into()).collect(),
            doors: locked
                .iter()
                .map(|to| Door {
                    to: (*to).into(),
                    locked: true,
                    ..Door::default()
                })
                .collect(),
            ..Place::default()
        }
    }

    fn scene(places: Vec<Place>) -> Scenario {
        Scenario {
            id: "wire-test".into(),
            title: "Wire test".into(),
            ruleset: String::new(),
            file: String::new(),
            source_yaml: String::new(),
            source_journal: None,
            play: Default::default(),
            reactions: Vec::new(),
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            credit: Default::default(),
            built_in: false,
            art: String::new(),
            starting: "a".into(),
            ending: "d".into(),
            places,
            people: vec![],
            items: vec![],
            facts: vec![],
            aims: vec![],
            threats: vec![],
            sheets: vec![],
        }
    }

    #[test]
    fn map_marks_start_and_end_locations() {
        let s = Studio::sample();
        let scene = scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a"], &[]),
            place("d", &[], &[]),
        ]);
        let laid = lay_map(&s, &scene);
        assert_eq!(laid.cards[0].mark, Some("Start"));
        assert_eq!(laid.cards[1].mark, None);
        assert_eq!(laid.cards[2].mark, Some("End"));
    }

    #[test]
    fn map_draws_one_link_per_pair_and_only_location_cards() {
        let s = Studio::sample();
        let scene = scene(vec![
            place("a", &["b", "b", "c", "missing"], &["c"]),
            place("b", &["a", "c", "d"], &["c"]),
            place("c", &["a", "b"], &["b"]),
            place("d", &[], &["a"]), // Orphaned door metadata is not an exit.
        ]);
        let laid = lay_map(&s, &scene);
        assert_eq!(laid.cards.len(), scene.places.len());
        assert!(laid.cards.iter().all(|card| card.kind == "Location"));
        let connections: Vec<_> = laid.wires.iter().map(|w| (w.from, w.to, w.lock)).collect();
        assert_eq!(
            connections,
            [
                (0, 1, Lock::None),
                (0, 2, Lock::Forward),
                (1, 2, Lock::Both),
                (1, 3, Lock::None)
            ]
        );
    }

    #[test]
    fn current_lock_draft_only_overrides_the_selected_ends_saved_state() {
        let mut s = Studio::sample();
        let scene = scene(vec![place("a", &["b"], &["b"]), place("b", &["a"], &[])]);
        s.scenario = Some(scene.id.clone());
        s.scenarios.push(scene.clone());
        s.select_place("a");
        s.draft_mut("door.b.locked").text = "false".into();
        s.draft_mut("door.a.locked").text = "true".into();
        assert_eq!(location_wires(&s, &scene)[0].lock, Lock::None);
        s.select_place("b");
        s.draft_mut("door.a.locked").text = "true".into();
        assert_eq!(location_wires(&s, &scene)[0].lock, Lock::Both);
        assert!(scene.places[0].doors[0].locked);
        assert!(scene.places[1].doors.is_empty());
    }

    #[test]
    fn focused_view_retains_an_incoming_lock_and_plain_content_links() {
        let s = Studio::sample();
        let mut a = place("a", &[], &[]);
        a.features.push(Feature {
            id: "desk".into(),
            name: "Desk".into(),
            ..Feature::default()
        });
        let scene = scene(vec![a, place("b", &["a"], &["a"]), place("c", &[], &[])]);
        let laid = lay_inside(&s, &scene, "a");
        // keep + neighbor b + return ghost + feature desk
        assert_eq!(laid.cards.len(), 4);
        assert!(matches!(&laid.cards[1].press, Press::Enter(id) if id == "b"));
        assert_eq!(laid.cards[1].kind, "Location");
        assert!(matches!(
            &laid.cards[2].press,
            Press::GhostReturn { place, from } if place == "a" && from == "b"
        ));
        assert_eq!(
            laid.wires,
            [
                Wire {
                    from: 0,
                    to: 1,
                    lock: Lock::Reverse
                },
                Wire {
                    from: 0,
                    to: 3,
                    lock: Lock::None
                },
            ]
        );
        let laid = lay_inside(&s, &scene, "b");
        assert_eq!(
            laid.wires,
            [Wire {
                from: 1,
                to: 0,
                lock: Lock::Reverse
            }]
        );
    }

    #[test]
    fn wire_reaches_card_boundaries_and_places_lock_outside_intervening_card() {
        let mut s = Studio::sample();
        let scene = scene(vec![
            place("a", &["c"], &["c"]),
            place("b", &[], &[]),
            place("c", &[], &[]),
        ]);
        s.scenario = Some(scene.id.clone());
        s.node_pos.insert("wire-test|place:c".into(), (700.0, 20.0));
        let laid = lay_map(&s, &scene);
        let wire = &laid.wires[0];
        let (a, b) = wire_endpoints(&laid.cards[wire.from], &laid.cards[wire.to]).unwrap();
        assert_eq!(a, [268.0, 66.0]);
        assert_eq!(b, [700.0, 66.0]);
        let (start, end) = lock_span(wire, &laid.cards, a, b);
        assert_eq!(start, (568.0 - 268.0) / (700.0 - 268.0));
        assert_eq!(end, 1.0);
    }

    #[test]
    fn unlocked_edge_is_plain_and_only_asymmetric_lock_adds_a_chevron() {
        let s = Studio::sample();
        let scene = scene(vec![place("a", &["b"], &[]), place("b", &["a"], &[])]);
        let mut laid = lay_map(&s, &scene);
        assert_eq!(
            paint_wires(&laid),
            Shape::new().line(
                [268.0, 66.0],
                [316.0, 66.0],
                1.5,
                LineCap::Round,
                shell::color(WIRE)
            )
        );
        laid.wires[0].lock = Lock::Both;
        let both = paint_wires(&laid);
        laid.wires[0].lock = Lock::Forward;
        let forward = paint_wires(&laid);
        laid.wires[0].lock = Lock::Reverse;
        let reverse = paint_wires(&laid);
        assert_eq!(both.ops.len(), 4); // One edge and the three lock glyph operations.
        assert_eq!(&forward.ops[..both.ops.len()], &both.ops);
        assert_eq!(&reverse.ops[..both.ops.len()], &both.ops);
        assert_eq!(forward.ops.len(), both.ops.len() + 1);
        assert_eq!(reverse.ops.len(), both.ops.len() + 1);
        assert_ne!(forward.ops.last(), reverse.ops.last());
    }

    #[test]
    fn the_way_back_is_offered_on_the_places_tab_only() {
        use rune::{Env, Runtime};

        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![place("a", &[], &[]), place("b", &[], &[])])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.section = Section::Locations;
        s.select_place("a");
        s.board_begin_connect("a", (0.0, 0.0));
        s.board_try_complete_connect("b");
        let mut rt = Runtime::new(
            s,
            |s, _| {
                let k = Kit::neutral(true);
                let (_, main, _) = panes(s, &k, &mut vec![]);
                main
            },
            (1100.0, 640.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("board-link-back").is_some());
        rt.state.section = Section::Items;
        rt.frame(0.0);
        assert!(rt.find("board-link-back").is_none());
    }

    #[test]
    fn camera_bar_keeps_zoom_and_fit_controls() {
        use rune::{Env, Runtime};

        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a"], &[]),
        ])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.section = Section::Locations;
        s.select_place("a");
        // Narrow board width used to clip + / Fit when they shared a row with tools.
        let width = 360.0;
        let mut rt = Runtime::new(
            s,
            |s, _| {
                let k = Kit::neutral(true);
                let mut layer = vec![];
                let (_, main, _) = panes(s, &k, &mut layer);
                main
            },
            (width, 640.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        for key in [
            "zoom-out",
            "zoom-in",
            "zoom-fit",
            "board-tidy",
            "board-stamp-place",
            "board-view-menu",
        ] {
            assert!(rt.find(key).is_some(), "missing {key}");
        }
        for key in [
            "zoom-out",
            "zoom-in",
            "zoom-fit",
            "board-tidy",
            "board-view-menu",
        ] {
            let (x, _) = rt.find(key).unwrap();
            assert!(
                (0.0..width).contains(&x),
                "{key} at x={x} is outside the {width}pt board pane"
            );
        }
    }

    #[test]
    fn board_menu_escape_clears_context_menu() {
        use rune::PointerPress;

        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![place("a", &[], &[])])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.open_board_menu(
            BoardMenuKind::Canvas {
                world: (10.0, 20.0),
            },
            PointerPress { x: 40.0, y: 50.0 },
        );
        assert!(s.board_menu.is_some());
        assert!(s.board_escape());
        assert!(s.board_menu.is_none());
    }

    #[test]
    fn locked_filter_remaps_wires_onto_visible_cards() {
        let mut s = Studio::sample();
        s.board_filter_locked = true;
        let scene = scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a", "c"], &["c"]),
            place("c", &["b"], &["b"]),
            place("d", &[], &[]),
        ]);
        let laid = lay_map(&s, &scene);
        assert!(laid.cards.len() < scene.places.len());
        assert!(
            laid.wires
                .iter()
                .all(|wire| { wire.from < laid.cards.len() && wire.to < laid.cards.len() })
        );
        let _ = paint_wires(&laid);
    }

    #[test]
    fn paint_wires_skips_stale_indices_instead_of_panicking() {
        let s = Studio::sample();
        let scene = scene(vec![place("a", &["b"], &[]), place("b", &["a"], &[])]);
        let mut laid = lay_map(&s, &scene);
        // Simulate a stale wire that still points at the unfiltered place list.
        laid.wires.push(Wire {
            from: 13,
            to: 0,
            lock: Lock::Both,
        });
        laid.wires.push(Wire {
            from: 0,
            to: 99,
            lock: Lock::None,
        });
        let _ = paint_wires(&laid);
    }

    #[test]
    fn open_scenario_board_paints_with_and_without_locked_filter() {
        let mut s = Studio::sample();
        let Some(scene) = s.open_scenario().cloned() else {
            return;
        };
        for locked in [false, true] {
            s.board_filter_locked = locked;
            let laid = lay_map(&s, &scene);
            assert!(
                laid.wires
                    .iter()
                    .all(|wire| wire.from < laid.cards.len() && wire.to < laid.cards.len()),
                "locked={locked}"
            );
            let _ = paint_wires(&laid);
        }
    }

    #[test]
    fn locked_filter_toggle_cancels_connect_and_notes_empty() {
        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a"], &[]),
        ])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.board_begin_connect("a", (0.0, 0.0));
        s.toggle_board_filter_locked();
        assert!(s.board_filter_locked);
        assert!(s.board_connect.is_none());
        assert!(s.status.contains("none on this board"));
        // Refit key was cleared so the next layout pass can re-center remapped cards.
        assert!(s.consider_fit([0.0, 0.0, 800.0, 600.0], [0.0, 0.0, 400.0, 300.0]));
        s.toggle_board_filter_locked();
        assert!(!s.board_filter_locked);
        assert!(s.status.is_empty());
    }

    #[test]
    fn sidebar_add_place_opens_stamp_draft() {
        use rune::{Env, Runtime};

        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![place("a", &[], &[])])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.section = Section::Locations;
        let before = s.open_scenario().unwrap().places.len();
        let mut rt = Runtime::new(
            s,
            |s, _| {
                let k = Kit::neutral(true);
                col().w_full().children(outline(s, &k))
            },
            (360.0, 640.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let (x, y) = rt.find("add-place").expect("add-place");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.board_draft.is_some());
        assert_eq!(rt.state.open_scenario().unwrap().places.len(), before);
    }

    #[test]
    fn port_connect_links_places_and_offers_reverse() {
        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![place("a", &[], &[]), place("b", &[], &[])])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.board_begin_connect("a", (0.0, 0.0));
        assert!(s.board_try_complete_connect("b"));
        assert_eq!(s.open_scenario().unwrap().places[0].exits, ["b"]);
        assert_eq!(s.board_reverse, Some(("b".into(), "a".into())));
        s.board_accept_reverse();
        assert_eq!(s.open_scenario().unwrap().places[1].exits, ["a"]);
        assert!(s.board_reverse.is_none());
    }

    #[test]
    fn focus_stack_escape_pops_then_returns_to_map() {
        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a"], &[]),
        ])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.enter_place("a");
        s.enter_place("b");
        assert_eq!(s.focus, "b");
        assert!(s.board_escape());
        assert_eq!(s.focus, "a");
        assert!(s.board_escape());
        assert!(s.focus.is_empty());
    }

    #[test]
    fn place_draft_commits_at_point() {
        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![place("a", &[], &[])])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.start_place_draft(Some((120.0, 80.0)));
        s.board_draft_mut().unwrap().text = "Dock".into();
        s.commit_place_draft();
        let scene = s.open_scenario().unwrap();
        assert_eq!(scene.places.len(), 2);
        assert_eq!(scene.places[1].name, "Dock");
        assert_eq!(
            s.node_at(&format!("place:{}", scene.places[1].id)),
            Some((120.0, 80.0))
        );
    }

    #[test]
    fn inside_view_shows_feature_and_return_ghosts() {
        let s = Studio::sample();
        let scene = scene(vec![place("a", &[], &[]), place("b", &["a"], &[])]);
        let laid = lay_inside(&s, &scene, "a");
        assert!(
            laid.cards
                .iter()
                .any(|card| matches!(card.press, Press::GhostFeature { .. }))
        );
        assert!(
            laid.cards
                .iter()
                .any(|card| matches!(card.press, Press::GhostReturn { .. }))
        );
    }

    #[test]
    fn mark_start_and_end_from_context_actions() {
        let mut s = Studio::sample();
        s.scenarios = vec![scene(vec![
            place("a", &["b"], &[]),
            place("b", &["a"], &[]),
        ])];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.mark_place_as_end("a");
        s.mark_place_as_start("b");
        let scene = s.open_scenario().unwrap();
        assert_eq!(scene.starting, "b");
        assert_eq!(scene.ending, "a");
    }

    #[test]
    fn board_world_from_view_respects_pan_and_zoom() {
        let mut s = Studio::sample();
        s.graph_pan = (40.0, 20.0);
        s.graph_zoom = 2.0;
        assert_eq!(s.board_world_from_view((140.0, 120.0)), (50.0, 50.0));
    }

    #[test]
    fn stats_section_opens_aggregate_selection() {
        let mut s = Studio::sample();
        assert_eq!(Section::Stats.index(), 6);
        assert_eq!(Section::from_index(6), Section::Stats);
        s.surface = crate::model::Surface::Board;
        s.set_section(6);
        assert_eq!(s.section, Section::Stats);
        assert_eq!(s.selection, Selection::StatsOverview);
        assert!(!s.shows_board_inspector());
        // Empty dashboard shell is acceptable when there is no save file.
        assert!(matches!(
            s.selection,
            Selection::StatsOverview | Selection::Playthrough(_)
        ));
        let k = crate::shell::theme();
        let _ = crate::stats::sidebar(&s, &k);
        let _ = crate::stats::canvas(&s, &k);
    }

    #[test]
    fn a_place_card_keeps_its_occupancy_count_inside_the_card() {
        use rune::{Env, Runtime};

        let mut neighbour = place("the-causeway", &["the-dock"], &[]);
        neighbour.name = "The Causeway".into();
        neighbour.description =
            "Stone stairs up from the water, still in the red mist. A ruined kiosk stands at the end."
                .into();
        let mut dock = place("the-dock", &["the-causeway"], &[]);
        dock.name = "The Slipway".into();
        dock.description =
            "Weathered planks under a dock lamp, the hull knocking the pilings.".into();
        let mut s = Studio::sample();
        s.scenarios = vec![Scenario {
            items: vec![
                crate::model::Item {
                    id: "receipt".into(),
                    name: "Lodging Receipt".into(),
                    at: "the-causeway".into(),
                    ..Default::default()
                },
                crate::model::Item {
                    id: "key".into(),
                    name: "Kiosk Door Key".into(),
                    at: "the-causeway".into(),
                    ..Default::default()
                },
            ],
            people: vec![crate::model::Person {
                id: "hale".into(),
                name: "Hale".into(),
                place: "the-dock".into(),
                ..Default::default()
            }],
            starting: "the-dock".into(),
            ending: "the-causeway".into(),
            ..scene(vec![dock, neighbour])
        }];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.enter_place("the-dock");
        let mut rt = Runtime::new(
            s,
            |s, _| {
                let k = Kit::neutral(false);
                let mut layer = vec![];
                panes(s, &k, &mut layer).1
            },
            (1100.0, 800.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let (card, _) = rt
            .presented("graph-place-the-causeway")
            .expect("the neighbour place card is drawn");
        let (count, _) = rt
            .presented("place-count-the-causeway")
            .expect("the neighbour card shows who and what is there");
        let card_bottom = card[1] + card[3];
        let count_bottom = count[1] + count[3];
        assert!(
            count[1] >= card[1] && count_bottom <= card_bottom + 0.5,
            "occupancy {count:?} stays inside card {card:?}"
        );
        assert!(
            count[3] > 8.0,
            "the occupancy line is fully drawn, height {}",
            count[3]
        );
    }
}
