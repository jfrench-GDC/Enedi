//! The scenario board. Location cards are joined by direct links. Double-press a
//! place on the map to open what is inside it.

use std::collections::{BTreeMap, HashMap};

use rune::{
    Drag, El, LineCap, MagnifyEvent, Phase, Shape, Spring, Tx, WheelEvent, col, el, row, text,
};
use rune_kit::shell::Sidebar;
use rune_kit::{Button, ButtonVariant, Kit, SidebarRow, SidebarSection};

use crate::model::{Place, Scenario, Section, Selection, Studio};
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
            .child(shell::prose(k, "Pick a scenario under Scenarios or Custom Scenarios, then open Scenario Editor."));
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
    let controls = row()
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
        ));
    if s.section != Section::Locations {
        return controls;
    }
    col()
        .child(controls)
        .child(el().px(12.0).child(shell::prose(
            k,
            "A padlock marks a locked connection. An arrow shows which way it is locked.",
        )))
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
    // The inspector owns its rail + scrolling page, like the desk RHSP.
    crate::inspect::column(s, k, layer)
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
    let wires = paint_wires(&laid);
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
    let inset = |card: &Card| (card.w / d[0].abs()).min(card.h / d[1].abs()) / 2.0;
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

fn paint_wires(laid: &Laid) -> Shape {
    let gold = shell::color("#e2b657");
    let locked_ink = shell::color("#ffad84");
    let mut shape = Shape::new();
    let mut locks = Vec::new();
    for wire in &laid.wires {
        let Some((a, b)) = wire_endpoints(&laid.cards[wire.from], &laid.cards[wire.to]) else {
            continue;
        };
        shape = if wire.lock == Lock::None {
            shape.line(a, b, 1.5, LineCap::Round, gold)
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
                shell::color("#141210"),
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

fn location_card(s: &Studio, place: &Place, press: Press, enter: Option<String>) -> Card {
    Card {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        kind: "Location",
        title: place.name.clone(),
        detail: brief(&place.description),
        selected: matches!(&s.selection, Selection::Place(id) if id == &place.id),
        key: format!("graph-place-{}", place.id),
        press,
        enter,
    }
}

fn lay_map(s: &Studio, scene: &Scenario) -> Laid {
    let cols = (scene.places.len() as f32).sqrt().ceil().max(1.0) as usize;
    const COL_W: f32 = 248.0;
    const GAP_X: f32 = 48.0;
    const GAP_Y: f32 = 36.0;
    const PAD: f32 = 20.0;
    const CARD_H: f32 = 92.0;
    let mut cards = Vec::new();
    for (index, place) in scene.places.iter().enumerate() {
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
                place,
                Press::Place(place.id.clone()),
                Some(place.id.clone()),
            )
        });
    }
    Laid {
        cards,
        wires: location_wires(s, scene),
    }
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
        ..location_card(s, place, Press::Keep(place.id.clone()), None)
    });
    let mut extras: Vec<Card> = Vec::new();
    let mut wires = Vec::new();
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
            ..location_card(s, other, Press::Enter(other.id.clone()), None)
        });
    }
    let neighbor_count = extras.len();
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
            title: threat.name.clone(),
            detail: brief(&threat.note),
            selected: s.selection == Selection::Threat(threat.id.clone()),
            key: format!("graph-threat-{}", threat.id),
            press: Press::Threat(threat.id.clone()),
            enter: None,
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
        if index >= neighbor_count {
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
    let mut node = col()
        .absolute(card.x, card.y)
        .size(card.w, card.h)
        .padding(8.0)
        .gap(2.0)
        .radius(2.0)
        .fill(shell::cream())
        .border(width, shell::color(border))
        .clip_soft(0.0)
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
    let drag_node = node_key(&card.press);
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
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            art: String::new(),
            starting: "a".into(),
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
        assert_eq!(laid.cards.len(), 3);
        assert!(matches!(&laid.cards[1].press, Press::Enter(id) if id == "b"));
        assert_eq!(laid.cards[1].kind, "Location");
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
                    to: 2,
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
                shell::color("#e2b657")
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
}
