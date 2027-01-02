//! A board drawn from above, for the Boards page and for the table.
//!
//! It draws what it is given and decides nothing. Each place is a button that
//! the Tab key can reach, and says in words what the picture shows.
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, el, row, text};
use rune_kit::Kit;
use serde_json::{Value, json};

use crate::model::Studio;
use crate::shell;

/// The most places one drawing shows. A larger board is still played from its list.
const MOST: usize = 2_500;

type Press = Rc<dyn Fn(&mut Studio)>;

/// A place a press can be made on, and what it does.
pub struct Spot {
    pub says: String,
    pub press: Press,
    /// Drawn as a place to choose. Without it, a place is only open to look at.
    pub offered: bool,
    pub chosen: bool,
}

pub struct Drawn<'a> {
    /// Starts every key, so two boards on one page stay apart.
    pub key: &'a str,
    /// The layouts, pieces and crossings, as the rules show them to a seat.
    pub board: &'a Value,
    pub width: f32,
    pub spots: BTreeMap<String, Spot>,
}

struct Cell {
    place: String,
    spot: Value,
    /// The middle, in cells.
    at: (f32, f32),
}

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

/// Where each place of a layout is, in cells, and how wide and high it all is.
fn cells(layout: &Value) -> (Vec<Cell>, f32, f32) {
    let id = layout["id"].as_str().unwrap_or("");
    let shape = &layout["shape"];
    let size = |key: &str| shape[key].as_u64().unwrap_or(0).min(MOST as u64) as usize;
    let cell = |spot: &str, at: (f32, f32)| Cell {
        place: format!("{id}/{spot}"),
        spot: rows(layout, "spots")
            .find(|row| row["id"] == spot)
            .cloned()
            .unwrap_or_default(),
        at,
    };
    let kind = shape["kind"].as_str().unwrap_or("");
    if kind == "points" {
        let all: Vec<&Value> = rows(layout, "spots")
            .filter(|row| row["id"].is_string())
            .take(MOST)
            .collect();
        let put = |row: &Value| {
            let part = |n: usize| row["drawn"][n].as_u64().map(|n| n.clamp(1, 40) as f32);
            Some((part(0)?, part(1)?))
        };
        if all.iter().any(|row| put(row).is_some()) {
            // Those without a spot of their own wait in a row underneath.
            let placed = all.iter().filter_map(|row| put(row));
            let (wide, high) = placed.fold((1.0_f32, 1.0_f32), |most, at| {
                (most.0.max(at.0), most.1.max(at.1))
            });
            let mut waiting = 0.0;
            let mut low = high;
            let mut found = Vec::new();
            for row in &all {
                let at = put(row).unwrap_or_else(|| {
                    let at = (waiting % wide + 1.0, high + 1.0 + (waiting / wide).floor());
                    waiting += 1.0;
                    at
                });
                low = low.max(at.1);
                let spot = row["id"].as_str().unwrap_or("");
                found.push(cell(spot, (at.0, at.1 - 0.4)));
            }
            // Room for the names beside the outer places and under the lowest.
            return (found, wide + 1.0, low + 0.6);
        }
        let spots: Vec<&str> = all.iter().filter_map(|row| row["id"].as_str()).collect();
        let count = spots.len().max(1);
        // Nobody has said where they are, so they stand in a ring.
        let round = (count as f32 * 1.6 / std::f32::consts::TAU).max(1.0);
        let middle = round + 0.5;
        let place = |n: usize| {
            let turn = n as f32 / count as f32 * std::f32::consts::TAU;
            (middle + round * turn.sin(), middle - round * turn.cos())
        };
        let found = spots.iter().enumerate().take(MOST);
        let found = found.map(|(n, spot)| cell(spot, place(n))).collect();
        return (found, middle * 2.0, middle * 2.0);
    }
    let (columns, down) = (size("columns"), size("rows"));
    if columns == 0 || down == 0 || columns * down > MOST {
        return (vec![], 0.0, 0.0);
    }
    let hexes = kind == "hexes" || shape["grid"] == "hexes";
    let across = shape["stagger"] == "columns";
    let mut found = Vec::new();
    for y in 0..down {
        for x in 0..columns {
            let pushed = |line: usize| if line % 2 == 1 { 0.5 } else { 0.0 };
            let (left, top) = match (hexes, across) {
                (false, _) => (x as f32, y as f32),
                (true, false) => (x as f32 + pushed(y), y as f32 * 0.87),
                (true, true) => (x as f32 * 0.87, y as f32 + pushed(x)),
            };
            let spot = format!("{},{}", x + 1, y + 1);
            found.push(cell(&spot, (left + 0.5, top + 0.5)));
        }
    }
    let (wide, high) = match (hexes, across) {
        (false, _) => (columns as f32, down as f32),
        (true, false) => (columns as f32 + 0.5, down as f32 * 0.87 + 0.13),
        (true, true) => (columns as f32 * 0.87 + 0.13, down as f32 + 0.5),
    };
    (found, wide, high)
}

fn letter(name: &str) -> String {
    let first = name.trim().chars().next();
    first.map_or_else(|| "?".into(), |c| c.to_uppercase().collect())
}

/// Who or what stands on a place.
fn standing<'a>(board: &'a Value, place: &str) -> Vec<&'a Value> {
    rows(board, "pieces")
        .filter(|piece| piece["at"] == place)
        .collect()
}

fn called(piece: &Value) -> String {
    let name = piece["name"].as_str().unwrap_or("");
    match piece["whose"].as_str().filter(|who| !who.is_empty()) {
        Some(who) => format!("{who}'s {name}"),
        None => name.to_string(),
    }
}

/// What a crossing says of itself, when an author named it.
fn bars(board: &Value, found: &[Cell], size: f32, k: &Kit, apart_all: bool) -> Shape {
    let shut = match k.dark {
        true => shell::dark_kicker(),
        false => shell::brass(),
    };
    let where_is = |place: &Value| {
        let cell = found.iter().find(|cell| *place == cell.place.as_str())?;
        Some([cell.at.0 * size, cell.at.1 * size])
    };
    let mut shape = Shape::new();
    for link in rows(board, "crossings") {
        let (Some(a), Some(b)) = (where_is(&link["from"]), where_is(&link["to"])) else {
            continue;
        };
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let apart = dx.hypot(dy).max(0.1);
        let middle = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        if apart_all || apart > size * 1.5 {
            // A way between places that do not touch is drawn from one to the other,
            // and faintly, with a bar across it, while it is shut.
            let open = link["open"] == true;
            let color = shut.alpha(if open { 0.6 } else { 0.25 });
            shape = shape.line(a, b, 2.0, LineCap::Round, color);
            if !open {
                let side = [-dy / apart * size * 0.16, dx / apart * size * 0.16];
                let end = |part: f32| [middle[0] + side[0] * part, middle[1] + side[1] * part];
                shape = shape.line(end(-1.0), end(1.0), 4.0, LineCap::Butt, shut);
            }
            continue;
        }
        // A bar across the way, whole when it is shut and two ends when it is open.
        let side = [-dy / apart * size / 2.0, dx / apart * size / 2.0];
        let end = |part: f32| [middle[0] + side[0] * part, middle[1] + side[1] * part];
        if link["open"] == true {
            for (from, to) in [(-1.0, -0.6), (0.6, 1.0)] {
                shape = shape.line(end(from), end(to), 3.0, LineCap::Butt, shut);
            }
        } else {
            shape = shape.line(end(-1.0), end(1.0), 5.0, LineCap::Butt, shut);
        }
    }
    shape
}

/// Lanes between points, which touch nothing and so need a line.
fn lanes(layout: &Value, found: &[Cell], size: f32, color: Color) -> Shape {
    let mut shape = Shape::new();
    let id = layout["id"].as_str().unwrap_or("");
    for lane in rows(&layout["shape"], "lanes") {
        let mut spots: Vec<[f32; 2]> = rows(lane, "spots")
            .filter_map(|spot| {
                let place = format!("{id}/{}", spot.as_str()?);
                let cell = found.iter().find(|cell| cell.place == place)?;
                Some([cell.at.0 * size, cell.at.1 * size])
            })
            .collect();
        if lane["loops"] == true {
            spots.extend(spots.first().copied());
        }
        shape = shape.stroke(spots, 2.0, color);
    }
    shape
}

/// Every layout of a board, one under the other.
pub fn draw(k: &Kit, drawn: &Drawn) -> El {
    let mut page = rune::col().gap(10.0).key(drawn.key.to_string());
    let layouts: Vec<&Value> = rows(drawn.board, "layouts").collect();
    for layout in &layouts {
        let (found, wide, high) = cells(layout);
        if found.is_empty() {
            page = page.child(shell::prose(k, "This board is too large to draw here."));
            continue;
        }
        if layouts.len() > 1 {
            let name = layout["name"].as_str().filter(|name| !name.is_empty());
            page = page.child(shell::kicker(
                k,
                name.or(layout["id"].as_str()).unwrap_or(""),
            ));
        }
        page = page.child(one(k, drawn, layout, &found, wide, high));
    }
    let kinds = kinds(drawn.board);
    if kinds.len() > 1 {
        let mut key = row().gap(12.0).flex_wrap();
        for (n, kind) in kinds.iter().enumerate() {
            let mark = counter(k, n, 14.0, String::new()).a11y_hidden();
            let name = text(kind.to_string())
                .font(shell::sans(k, 12.0))
                .color(shell::quiet(k));
            key = key.child(row().gap(5.0).items_center().child(mark).child(name));
        }
        page = page.child(key);
    }
    page
}

/// The tiles of one layout: what they cover, and the ways off their sides. Their
/// places are returned to be drawn on top.
fn tiles(
    k: &Kit,
    drawn: &Drawn,
    layout: &Value,
    found: &[Cell],
    size: f32,
) -> (Vec<El>, Vec<Cell>) {
    let hexes = layout["shape"]["grid"] == "hexes";
    let (mut under, mut spots) = (Vec::new(), Vec::new());
    let middle = |cell: &Value| {
        let at = format!("{}/{},{}", layout["id"].as_str()?, cell[0], cell[1]);
        Some(found.iter().find(|row| row.place == at)?.at)
    };
    for tile in rows(drawn.board, "tiles").filter(|row| row["layout"] == layout["id"]) {
        let down = tile["face_down"] == true;
        let name = tile["name"]
            .as_str()
            .unwrap_or("A tile that lies face down");
        let mut cells = Vec::new();
        for cell in rows(tile, "cells") {
            let Some(at) = middle(cell) else { continue };
            cells.push(at);
            let side = size * if hexes { 0.9 } else { 0.96 };
            let fill = if down {
                shell::quiet(k).alpha(0.5)
            } else {
                shell::brass().alpha(0.16)
            };
            under.push(
                el().absolute(at.0 * size - side / 2.0, at.1 * size - side / 2.0)
                    .size(side, side)
                    .radius(if hexes { side * 0.32 } else { 2.0 })
                    .border(1.0, shell::quiet(k))
                    .fill(fill)
                    .label(name.to_string()),
            );
        }
        let mut ways = Shape::new();
        for port in rows(tile, "ports") {
            let Some(at) = middle(&port["cell"]) else {
                continue;
            };
            // Squares have a side above and go on clockwise. Hexes begin half a side before.
            let side = port["side"].as_f64().unwrap_or(0.0) as f32;
            let turn = match hexes {
                true => (side - 0.5) / 6.0,
                false => side / 4.0,
            } * std::f32::consts::TAU;
            let end = [
                (at.0 + turn.sin() * 0.47) * size,
                (at.1 - turn.cos() * 0.47) * size,
            ];
            let start = [at.0 * size, at.1 * size];
            ways = ways.line(
                start,
                end,
                (size * 0.14).max(2.0),
                LineCap::Round,
                shell::quiet(k),
            );
        }
        under.push(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .shape(ways)
                .a11y_hidden(),
        );
        let places: Vec<&Value> = rows(tile, "spots").collect();
        let Some(first) = cells.first().copied() else {
            continue;
        };
        for (n, spot) in places.iter().enumerate() {
            // One place stands in the middle, and more stand in a row.
            let count = places.len() as f32;
            let across = (n as f32 + 0.5) / count - 0.5;
            spots.push(Cell {
                place: spot["place"].as_str().unwrap_or("").into(),
                spot: json!({"name": spot["name"], "part": 1.0 / count.max(2.0)}),
                at: (first.0 + across * 0.8, first.1),
            });
        }
    }
    (under, spots)
}

fn one(k: &Kit, drawn: &Drawn, layout: &Value, found: &[Cell], wide: f32, high: f32) -> El {
    let size = (drawn.width / wide).clamp(14.0, 54.0).floor();
    let touching = layout["shape"]["kind"] != "points";
    let square = layout["shape"]["kind"] == "squares" || layout["shape"]["grid"] == "squares";
    let fills = match (touching, square) {
        (false, _) => (30.0 / size).min(0.9),
        (true, true) => 1.0,
        (true, false) => 0.9,
    };
    let mut ground = el().size(wide * size, high * size).directional_focus();
    let ways = || {
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .shape(bars(drawn.board, found, size, k, !touching))
            .a11y_hidden()
    };
    if !touching {
        let under = lanes(layout, found, size, shell::quiet(k));
        ground = ground.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .shape(under)
                .a11y_hidden(),
        );
        ground = ground.child(ways());
    }
    for cell in found {
        if cell.spot["gone"] == true && !drawn.spots.contains_key(&cell.place) {
            continue;
        }
        ground = ground.child(place(k, drawn, cell, size, (fills, touching)));
    }
    let (under, on_tiles) = tiles(k, drawn, layout, found, size);
    let covered = !under.is_empty();
    for tile in under {
        ground = ground.child(tile);
    }
    for cell in &on_tiles {
        let part = cell.spot["part"].as_f64().unwrap_or(0.5) as f32;
        ground = ground.child(place(k, drawn, cell, size, (part, true)));
    }
    // A cell that can be chosen stays within reach when a tile lies on it.
    for cell in found.iter().filter(|_| covered) {
        let offered = drawn.spots.get(&cell.place).filter(|spot| spot.offered);
        if let Some(spot) = offered {
            let press = spot.press.clone();
            let accent = if k.dark {
                shell::dark_kicker()
            } else {
                shell::brass()
            };
            ground = ground.child(
                el().absolute((cell.at.0 - 0.5) * size, (cell.at.1 - 0.5) * size)
                    .size(size, size)
                    .border(2.0, accent)
                    .label(spot.says.clone())
                    .on_press(move |s: &mut Studio| press(s)),
            );
        }
    }
    if touching {
        return ground.child(ways());
    }
    // The names stand under the places, over the ways between them.
    for cell in found {
        let name = cell.spot["name"].as_str().unwrap_or("");
        if !name.is_empty() {
            let wide = (size * 1.9).max(62.0);
            ground = ground.child(
                row()
                    .absolute(cell.at.0 * size - wide / 2.0, cell.at.1 * size + 16.0)
                    .w(wide)
                    .justify_center()
                    .a11y_hidden()
                    .child(
                        text(name.to_string())
                            .font(shell::sans(k, 10.5))
                            .color(shell::quiet(k))
                            .align(rune::Align::Center),
                    ),
            );
        }
    }
    ground
}

/// The kinds of piece on a board, which each have a shape of their own.
fn kinds(board: &Value) -> Vec<&str> {
    let mut kinds: Vec<&str> = rows(board, "pieces")
        .filter(|piece| piece["at"].is_string())
        .filter_map(|piece| piece["name"].as_str())
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

/// One piece, with a letter for whose it is.
fn counter(k: &Kit, kind: usize, size: f32, letter: String) -> El {
    let (round, full) = (kind.is_multiple_of(2), kind % 4 < 2);
    let fill = if full { shell::brass() } else { shell::bone() };
    let ink = if full { shell::bone() } else { shell::brass() };
    el().size(size, size)
        .center()
        .radius(if round { size / 2.0 } else { 1.0 })
        .border(1.5, shell::brass())
        .fill(fill)
        .child(text(letter).font(shell::sans(k, size * 0.62)).color(ink))
}

fn place(k: &Kit, drawn: &Drawn, cell: &Cell, size: f32, (fills, named): (f32, bool)) -> El {
    let accent = match k.dark {
        true => shell::dark_kicker(),
        false => shell::brass(),
    };
    let spot = drawn.spots.get(&cell.place);
    let gone = cell.spot["gone"] == true;
    let name = cell.spot["name"].as_str().unwrap_or("");
    let here = standing(drawn.board, &cell.place);
    let among = |list: &str| rows(drawn.board, list).any(|row| *row == *cell.place);
    let (unknown, unseen) = (among("unknown"), among("unseen"));
    let ghosts: Vec<&Value> = rows(drawn.board, "last_seen")
        .filter(|piece| piece["at"] == *cell.place)
        .collect();
    let side = size * fills;
    let mut plate = el()
        .absolute(cell.at.0 * size - side / 2.0, cell.at.1 * size - side / 2.0)
        .size(side, side)
        .center()
        .border(1.0, shell::line(k))
        .fill(if gone {
            Color::TRANSPARENT
        } else if unknown {
            shell::quiet(k).alpha(0.55)
        } else if unseen {
            shell::quiet(k).alpha(0.22)
        } else {
            shell::plate(k)
        })
        .radius(if fills < 1.0 { side * 0.32 } else { 0.0 })
        .key(format!("{}-at-{}", drawn.key, cell.place));
    if spot.is_some_and(|spot| spot.offered) {
        plate = plate.fill(accent.alpha(0.24)).border(2.0, accent);
    }
    if spot.is_some_and(|spot| spot.chosen) {
        plate = plate.border(3.0, accent);
    }
    if !here.is_empty() {
        let kinds = kinds(drawn.board);
        let token = (side * if named { 0.56 } else { 0.8 } / (here.len() as f32).sqrt()).max(9.0);
        let mut stand = row().gap(1.0).center().flex_wrap();
        for piece in here.iter().take(4) {
            let who = piece["whose"].as_str().filter(|who| !who.is_empty());
            let name = piece["name"].as_str().unwrap_or("");
            let kind = kinds.iter().position(|kind| *kind == name).unwrap_or(0);
            let shown = letter(who.or(piece["name"].as_str()).unwrap_or(""));
            // A tick on the rim shows which way it faces.
            let hexes = drawn.board["layouts"].as_array().is_some_and(|rows| {
                let of = cell.place.split('/').next().unwrap_or("");
                rows.iter()
                    .any(|row| row["id"] == of && row["shape"]["kind"] == "hexes")
            });
            let tick = piece["facing"].as_f64().map(|side| {
                let turn = match hexes {
                    true => (side as f32 - 0.5) / 6.0,
                    false => side as f32 / 4.0,
                } * std::f32::consts::TAU;
                let end = |far: f32| {
                    let (x, y) = (turn.sin() * far, -turn.cos() * far);
                    [token * (0.5 + x), token * (0.5 + y)]
                };
                let wide = (token * 0.16).max(2.0);
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .shape(Shape::new().line(end(0.34), end(0.62), wide, LineCap::Round, accent))
                    .a11y_hidden()
            });
            stand = stand.child(counter(k, kind, token, shown).children(tick));
        }
        plate = plate.child(stand);
    } else if let Some(piece) = ghosts.first() {
        // Only a ring, because it may have gone on since.
        let token = (size * 0.5).max(9.0);
        plate = plate.child(
            el().size(token, token)
                .center()
                .radius(token / 2.0)
                .border(1.5, shell::quiet(k))
                .child(
                    text(letter(piece["whose"].as_str().unwrap_or("")))
                        .font(shell::sans(k, token * 0.6))
                        .color(shell::quiet(k)),
                ),
        );
    } else if !name.is_empty() && size >= 34.0 && named {
        plate = plate.child(
            text(name.chars().take(3).collect::<String>())
                .font(shell::sans(k, 11.0))
                .color(shell::quiet(k)),
        );
    }
    let mut says = spot.map_or_else(|| name.to_string(), |spot| spot.says.clone());
    for piece in &here {
        says += &format!(", {}", called(piece));
        if piece["hidden"] == true {
            says += ", hidden from the others";
        }
    }
    for piece in &ghosts {
        says += &format!(", {} was last seen here", called(piece));
    }
    if unknown {
        says += ", unknown";
    } else if unseen {
        says += ", out of sight";
    }
    if says.is_empty() {
        return plate;
    }
    plate = plate.label(says.clone()).help(says);
    match spot {
        Some(spot) => {
            let press = spot.press.clone();
            plate
                .role("button")
                .focusable(true)
                .press_on_return()
                .on_press(move |s: &mut Studio| press(s))
        }
        None => plate,
    }
}

/// Where the player pressed a place that has more than one way to it.
const SEVERAL: &str = "@table.board.several";

/// A board at the table. The answers that are on it are also in the list of
/// actions, and pressing either gives the same one.
pub fn table(
    s: &Studio,
    k: &Kit,
    board: &Value,
    panel: &Value,
    waits: bool,
    pick: impl Fn(&mut Studio, &str, &str) + Clone + 'static,
) -> El {
    let id = board["id"].as_str().unwrap_or("");
    let mut answers: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    for row in rows(panel, "actions") {
        let open = row["blocked"].as_str().unwrap_or("").is_empty();
        if let Some(to) = row["to"].as_str().filter(|_| open && row["board"] == id) {
            let words = |key: &str| row[key].as_str().unwrap_or("").to_string();
            let held = answers.entry(to.to_string()).or_default();
            held.push((words("id"), words("label")));
        }
    }
    let several = s.drafts.get(SEVERAL).map(|line| line.text.clone());
    let mut choices = None;
    let mut spots = BTreeMap::new();
    for (place, ways) in &answers {
        let chosen = ways.len() > 1 && several.as_ref() == Some(place);
        if chosen {
            choices = Some(ways.clone());
        }
        let says: Vec<&str> = ways.iter().map(|(_, label)| label.as_str()).collect();
        let (ways, at, pick) = (ways.clone(), place.clone(), pick.clone());
        let press: Press = Rc::new(move |s: &mut Studio| match ways.as_slice() {
            _ if waits => {}
            [(action, label)] => pick(s, action, label),
            _ => *s.draft_mut(SEVERAL) = rune::TextEdit::new(at.as_str()),
        });
        spots.insert(
            place.clone(),
            Spot {
                says: says.join(", or "),
                press,
                offered: true,
                chosen,
            },
        );
    }
    let key = format!("table-board-{id}");
    let mut body = rune::col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, board["name"].as_str().unwrap_or(id)))
        .child(draw(
            k,
            &Drawn {
                key: &key,
                board,
                width: 320.0,
                spots,
            },
        ));
    if let Some(ways) = choices {
        body = body.child(shell::prose(k, "There is more than one way there."));
        for (action, label) in ways {
            let (pick, said) = (pick.clone(), label.clone());
            let way = format!("{key}-way-{action}");
            body = body.child(
                rune_kit::Button::new(label)
                    .variant(rune_kit::ButtonVariant::Outline)
                    .disabled(waits)
                    .on_press(move |s: &mut Studio| pick(s, &action, &said))
                    .build(k)
                    .key(way),
            );
        }
    }
    let shut: Vec<&str> = rows(board, "crossings")
        .filter(|link| link["open"] != true)
        .filter_map(|link| link["name"].as_str())
        .collect();
    if !shut.is_empty() {
        body = body.child(shell::prose(k, &format!("Closed: {}", shut.join(", "))));
    }
    body
}
