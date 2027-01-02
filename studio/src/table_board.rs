//! A board drawn from above, for the Boards page and for the table.
//!
//! It draws what it is given and decides nothing. Each place is a button that
//! the Tab key can reach, and says in words what the picture shows.
use std::collections::BTreeMap;
use std::rc::Rc;

use rune::{Color, El, LineCap, Shape, el, row, text};
use rune_kit::Kit;
use serde_json::Value;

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
        let spots: Vec<&str> = rows(layout, "spots")
            .filter_map(|row| row["id"].as_str())
            .collect();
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
    let hexes = kind == "hexes";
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
fn bars(board: &Value, found: &[Cell], size: f32, k: &Kit) -> Shape {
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
        if apart > size * 1.5 {
            // A way between places that do not touch is drawn from one to the other.
            let width = if link["open"] == true { 2.0 } else { 0.0 };
            shape = shape.line(a, b, width, LineCap::Round, shut.alpha(0.6));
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
    page
}

fn one(k: &Kit, drawn: &Drawn, layout: &Value, found: &[Cell], wide: f32, high: f32) -> El {
    let size = (drawn.width / wide).clamp(14.0, 54.0).floor();
    let touching = layout["shape"]["kind"] != "points";
    let round = layout["shape"]["kind"] == "squares";
    let mut ground = el().size(wide * size, high * size).directional_focus();
    if !touching {
        let under = lanes(layout, found, size, shell::quiet(k));
        ground = ground.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .shape(under)
                .a11y_hidden(),
        );
    }
    for cell in found {
        if cell.spot["gone"] == true && !drawn.spots.contains_key(&cell.place) {
            continue;
        }
        ground = ground.child(place(k, drawn, cell, size, if round { 1.0 } else { 0.9 }));
    }
    ground.child(
        el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
            .shape(bars(drawn.board, found, size, k))
            .a11y_hidden(),
    )
}

fn place(k: &Kit, drawn: &Drawn, cell: &Cell, size: f32, fills: f32) -> El {
    let accent = match k.dark {
        true => shell::dark_kicker(),
        false => shell::brass(),
    };
    let spot = drawn.spots.get(&cell.place);
    let gone = cell.spot["gone"] == true;
    let name = cell.spot["name"].as_str().unwrap_or("");
    let here = standing(drawn.board, &cell.place);
    let side = size * fills;
    let mut plate = el()
        .absolute(cell.at.0 * size - side / 2.0, cell.at.1 * size - side / 2.0)
        .size(side, side)
        .center()
        .border(1.0, shell::line(k))
        .fill(if gone {
            Color::TRANSPARENT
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
        let token = (size * 0.56 / (here.len() as f32).sqrt()).max(9.0);
        let mut stand = row().gap(1.0).center().flex_wrap();
        for piece in here.iter().take(4) {
            let who = piece["whose"].as_str().filter(|who| !who.is_empty());
            let shown = letter(who.or(piece["name"].as_str()).unwrap_or(""));
            stand = stand.child(
                el().size(token, token)
                    .center()
                    .radius(token / 2.0)
                    .fill(shell::brass())
                    .child(
                        text(shown)
                            .font(shell::sans(k, token * 0.62))
                            .color(shell::bone()),
                    ),
            );
        }
        plate = plate.child(stand);
    } else if !name.is_empty() && size >= 34.0 {
        plate = plate.child(
            text(name.chars().take(3).collect::<String>())
                .font(shell::sans(k, 11.0))
                .color(shell::quiet(k)),
        );
    }
    let mut says = spot.map_or_else(|| name.to_string(), |spot| spot.says.clone());
    for piece in &here {
        says += &format!(", {}", called(piece));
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
