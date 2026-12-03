//! The scenario board. Locations are a map: a card for each place, a chip for each
//! door, and a gold wire between them. Double-press a place to open what is inside it.

use rune::{
    Drag, El, LineCap, MagnifyEvent, Phase, Shape, Spring, Tx, WheelEvent, col, el, row, text,
};
use rune_kit::shell::Sidebar;
use rune_kit::{Button, ButtonVariant, Kit, SidebarRow, SidebarSection};

use crate::model::{Section, Selection, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    (sidebar(s, k), main(s, k), inspector(s, k, layer))
}

fn sidebar(s: &Studio, k: &Kit) -> El {
    let mut side = Sidebar::new().label("Scenario outline");
    let Some(scene) = s.open_scenario() else {
        return side.build(k).w(240.0);
    };
    side = match s.section {
        Section::Locations => side.section(place_section(s, k, scene)),
        Section::People => side
            .section(people_section(s, k, scene))
            .section(threat_section(s, k, scene)),
        Section::Items => side.section(item_section(s, k, scene, false)),
        Section::Weapons => side.section(item_section(s, k, scene, true)),
        Section::Flow => side
            .section(fact_section(s, k, scene))
            .section(aim_section(s, k, scene)),
        Section::Sheets => side.section(sheet_section(s, k, scene)),
    };
    side.build(k).w(240.0)
}

fn place_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("Locations")
        .count(scene.places.len())
        .action(add_button(
            k,
            "Add a place",
            "add-place",
            |s: &mut Studio| s.add_place(),
        ))
        .row(
            SidebarRow::new("This scenario")
                .selected(matches!(s.selection, Selection::Scenario(_)))
                .on_select(|s: &mut Studio, _| s.edit_scenario())
                .build(k)
                .key("edit-scenario"),
        );
    for place in &scene.places {
        let id = place.id.clone();
        let selected = s.selection == Selection::Place(place.id.clone());
        section = section.row(
            SidebarRow::new(place.name.clone())
                .subtitle(place.id.clone())
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_place(&id))
                .build(k)
                .key(format!("place-{}", place.id)),
        );
    }
    section
}

fn people_section(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> SidebarSection {
    let mut section = SidebarSection::new("NPCs")
        .count(scene.people.len())
        .action(add_button(k, "Add", "add-person", |s: &mut Studio| {
            s.add_person()
        }));
    for person in &scene.people {
        let id = person.id.clone();
        let selected = s.selection == Selection::Person(person.id.clone());
        section = section.row(
            SidebarRow::new(person.name.clone())
                .subtitle(person.id.clone())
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
            "Weapons",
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
            item.at.clone()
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
                .subtitle(if threat.place.is_empty() {
                    threat.id.clone()
                } else {
                    threat.place.clone()
                })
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
                .subtitle(sheet.id.clone())
                .selected(selected)
                .on_select(move |s: &mut Studio, _| s.select_sheet(&id))
                .build(k)
                .key(format!("sheet-{}", sheet.id)),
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
            SidebarRow::new(fact.id.clone())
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

fn main(s: &Studio, k: &Kit) -> El {
    let Some(scene) = s.open_scenario() else {
        return col()
            .w_full()
            .h_full()
            .min_w(0.0)
            .padding(24.0)
            .child(shell::prose(
                k,
                "Open a scenario from Custom Scenarios.",
            ));
    };
    let mut head = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .padding(12.0)
        .child(section_bar(s, k));
    if !s.focus.is_empty() {
        let name = scene
            .places
            .iter()
            .find(|place| place.id == s.focus)
            .map(|place| place.name.clone())
            .unwrap_or_else(|| s.focus.clone());
        head = head.child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    Button::new("All locations")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.show_map())
                        .build(k)
                        .key("graph-overview"),
                )
                .child(shell::kicker(k, &name)),
        );
    }
    col()
        .key("board")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(head)
        .child(camera_bar(s, k))
        .child({
            let (world, bounds) = graph(s, k, scene);
            camera(s, world, bounds).grow(1.0).min_h(0.0).min_w(0.0)
        })
}

fn camera_bar(s: &Studio, k: &Kit) -> El {
    let zoom = format!("{:.0}%", s.graph_zoom * 100.0);
    row()
        .w_full()
        .px(12.0)
        .gap(8.0)
        .center_y()
        .child(
            Button::new("−")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Studio| s.zoom_board(-0.15))
                .build(k)
                .key("zoom-out"),
        )
        .child(shell::kicker(k, &zoom))
        .child(
            Button::new("+")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Studio| s.zoom_board(0.15))
                .build(k)
                .key("zoom-in"),
        )
        .child(
            Button::new("Fit")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.fit_board())
                .build(k)
                .key("zoom-fit"),
        )
        .child(shell::prose(
            k,
            "Drag a card to move it. Drag empty space to pan. Scroll to zoom.",
        ))
}

fn camera(s: &Studio, world: El, bounds: [f32; 4]) -> El {
    let zoom = s.graph_zoom;
    let (px, py) = s.graph_pan;
    let grid = board_grid(s);
    el()
        .key("graph-view")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .clip_soft(0.0)
        .fill(shell::color("#141210"))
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
    let ink = shell::color("#2a261f");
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

fn section_bar(s: &Studio, k: &Kit) -> El {
    let mut bar = row().key("sections").gap(6.0);
    for (index, label) in ["Places", "NPCs", "Items", "Gear", "Flow", "Sheets"]
        .iter()
        .enumerate()
    {
        let on = s.section.index() == index;
        bar = bar.child(
            Button::new(*label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut Studio| s.set_section(index))
                .build(k)
                .key(format!("section-{index}")),
        );
    }
    bar
}

fn inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    shell::scrolling(crate::inspect::column(s, k, layer))
}

fn graph(s: &Studio, k: &Kit, scene: &crate::model::Scenario) -> (El, [f32; 4]) {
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
    };
    let bounds = card_bounds(&laid.cards);
    let gold = shell::color("#e2b657");
    let mut wires = Shape::new();
    for (a, b) in &laid.wires {
        wires = wires.line(*a, *b, 1.5, LineCap::Round, gold);
    }
    let z = s.graph_zoom.max(0.05);
    let cover_x = ((s.graph_view[2] - s.graph_pan.0) / z).max(bounds[2]);
    let cover_y = ((s.graph_view[3] - s.graph_pan.1) / z).max(bounds[3]);
    let mut world = el()
        .key("graph-world")
        .size(cover_x.max(640.0), cover_y.max(480.0))
        .shape(wires);
    for card in laid.cards {
        world = world.child(paint_card(k, card));
    }
    (world, bounds)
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
    wires: Vec<([f32; 2], [f32; 2])>,
}

struct Card {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    kind: &'static str,
    title: String,
    detail: String,
    selected: bool,
    key: String,
    press: Press,
    enter: Option<String>,
}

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
}

fn lay_map(s: &Studio, scene: &crate::model::Scenario) -> Laid {
    let cols = (scene.places.len() as f32).sqrt().ceil().max(1.0) as usize;
    const COL_W: f32 = 248.0;
    const GAP_X: f32 = 48.0;
    const GAP_Y: f32 = 36.0;
    const PAD: f32 = 20.0;
    const CARD_H: f32 = 92.0;
    const CHIP_H: f32 = 28.0;
    let mut col_y = vec![PAD; cols];
    let mut cards = Vec::new();
    let mut anchor: Vec<(String, [f32; 2], Vec<(String, [f32; 2])>)> = Vec::new();
    for (index, place) in scene.places.iter().enumerate() {
        let column = index % cols;
        let laid_x = PAD + column as f32 * (COL_W + GAP_X);
        let laid_y = col_y[column];
        let (x, y) = s
            .node_at(&format!("place:{}", place.id))
            .unwrap_or((laid_x, laid_y));
        let selected = s.selection == Selection::Place(place.id.clone());
        cards.push(Card {
            x,
            y,
            w: COL_W,
            h: CARD_H,
            kind: "Location",
            title: place.name.clone(),
            detail: brief(&place.description),
            selected,
            key: format!("graph-place-{}", place.id),
            press: Press::Place(place.id.clone()),
            enter: Some(place.id.clone()),
        });
        let mut doors = Vec::new();
        for (door_index, exit) in place.exits.iter().enumerate() {
            let name = scene
                .places
                .iter()
                .find(|other| other.id == *exit)
                .map(|other| other.name.clone())
                .unwrap_or_else(|| exit.clone());
            let dx = x;
            let dy = y + CARD_H + 8.0 + door_index as f32 * (CHIP_H + 4.0);
            cards.push(Card {
                x: dx,
                y: dy,
                w: COL_W,
                h: CHIP_H,
                kind: "Door",
                title: name,
                detail: String::new(),
                selected: false,
                key: format!("graph-door-{}-{exit}", place.id),
                press: Press::Place(exit.clone()),
                enter: Some(exit.clone()),
            });
            doors.push((exit.clone(), [dx + COL_W / 2.0, dy + CHIP_H / 2.0]));
        }
        let band = if place.exits.is_empty() {
            0.0
        } else {
            8.0 + place.exits.len() as f32 * (CHIP_H + 4.0)
        };
        col_y[column] = laid_y + CARD_H + band + GAP_Y;
        anchor.push((place.id.clone(), [x + COL_W / 2.0, y + CARD_H / 2.0], doors));
    }
    let mut wires = Vec::new();
    for (_, origin, doors) in &anchor {
        for (exit, door_at) in doors {
            wires.push((*origin, *door_at));
            if let Some((_, dest, _)) = anchor.iter().find(|(id, _, _)| id == exit) {
                wires.push((*door_at, *dest));
            }
        }
    }
    Laid { cards, wires }
}

fn lay_inside(s: &Studio, scene: &crate::model::Scenario, focus: &str) -> Laid {
    let Some(place) = scene.places.iter().find(|place| place.id == focus) else {
        return lay_map(s, scene);
    };
    let mut cards = Vec::new();
    let (lx, ly) = s
        .node_at(&format!("keep:{}", place.id))
        .unwrap_or((24.0, 24.0));
    cards.push(Card {
        x: lx,
        y: ly,
        w: 260.0,
        h: 110.0,
        kind: "Location",
        title: place.name.clone(),
        detail: brief(&place.description),
        selected: s.selection == Selection::Place(place.id.clone()),
        key: format!("graph-place-{}", place.id),
        press: Press::Keep(place.id.clone()),
        enter: None,
    });
    let origin = [lx + 130.0, ly + 55.0];
    let mut extras: Vec<Card> = Vec::new();
    for exit in &place.exits {
        let name = scene
            .places
            .iter()
            .find(|other| other.id == *exit)
            .map(|other| other.name.clone())
            .unwrap_or_else(|| exit.clone());
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 200.0,
            h: 36.0,
            kind: "Door",
            title: name,
            detail: String::new(),
            selected: false,
            key: format!("graph-door-{}-{exit}", place.id),
            press: Press::Enter(exit.clone()),
            enter: None,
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
            title: feature.name.clone(),
            detail: brief(&feature.text),
            selected: on,
            key: format!("graph-feat-{}-{}", place.id, feature.id),
            press: Press::Feature {
                place: place.id.clone(),
                id: feature.id.clone(),
            },
            enter: None,
        });
    }
    for person in scene.people.iter().filter(|person| person.place == place.id) {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: "Person",
            title: person.name.clone(),
            detail: brief(&person.personality),
            selected: s.selection == Selection::Person(person.id.clone()),
            key: format!("graph-person-{}", person.id),
            press: Press::Person(person.id.clone()),
            enter: None,
        });
    }
    for item in scene.items.iter().filter(|item| item.at == place.id) {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: if item.is_gear() { "Weapon" } else { "Item" },
            title: item.name.clone(),
            detail: brief(&item.note),
            selected: s.selection == Selection::Item(item.id.clone()),
            key: format!("graph-item-{}", item.id),
            press: Press::Item(item.id.clone()),
            enter: None,
        });
    }
    for threat in scene.threats.iter().filter(|threat| threat.place == place.id) {
        extras.push(Card {
            x: 0.0,
            y: 0.0,
            w: 220.0,
            h: 84.0,
            kind: "Threat",
            title: threat.name.clone(),
            detail: brief(&threat.note),
            selected: s.selection == Selection::Threat(threat.id.clone()),
            key: format!("graph-threat-{}", threat.id),
            press: Press::Threat(threat.id.clone()),
            enter: None,
        });
    }
    let mut wires = Vec::new();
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
        wires.push((origin, [card.x + card.w / 2.0, card.y + card.h / 2.0]));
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
            title: note.title,
            detail: note.detail,
            selected: note.selected,
            key: note.key,
            press: note.press,
            enter: None,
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
        Press::Enter(_) => None,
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
            kind: if gear { "Weapon" } else { "Item" },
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

fn paint_card(k: &Kit, card: Card) -> El {
    let border = if card.selected { "#ff5c00" } else { "#c4a574" };
    let width = if card.selected { 2.0 } else { 1.0 };
    let door = card.kind == "Door";
    let mut node = col()
        .absolute(card.x, card.y)
        .size(card.w, card.h)
        .padding(if door { 4.0 } else { 8.0 })
        .gap(2.0)
        .radius(2.0)
        .fill(shell::cream())
        .border(width, shell::color(border))
        .clip_soft(0.0);
    if door {
        node = node.child(
            text(format!("Door · {}", card.title))
                .font(k.ty.small)
                .color(shell::ink()),
        );
    } else {
        node = node
            .child(
                text(card.kind.to_owned())
                    .font(k.ty.small)
                    .color(shell::color("#7a5a20")),
            )
            .child(
                text(card.title)
                    .font(shell_title(k))
                    .color(shell::ink())
                    .wrap(),
            );
    }
    if !card.detail.is_empty() {
        node = node.child(
            text(card.detail)
                .font(k.ty.small)
                .color(shell::color("#5c5146"))
                .wrap(),
        );
    }
    let enter = card.enter.clone();
    let shown = (card.x, card.y);
    let drag_node = if card.kind == "Door" {
        None
    } else {
        node_key(&card.press)
    };
    node = match card.press {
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
    };
    if let Some(id) = drag_node {
        node = node.on_drag(move |s: &mut Studio, d: &mut Drag, tx: &mut Tx| {
            if d.phase == Phase::Down {
                s.select_node(&id);
            }
            s.drag_node(&id, shown, d);
            tx.instant();
        });
    }
    if let Some(id) = enter {
        node = node.on_double_press(move |s: &mut Studio| s.enter_place(&id));
    }
    node.key(card.key)
}

fn shell_title(k: &Kit) -> rune::TextStyle {
    rune::TextStyle {
        family: rune::Family::Named("Georgia"),
        size: 15.0,
        weight: 650.0,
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
