//! The Boards page: draw a board, name its places, shut and price its crossings,
//! and say which pieces begin where.
//!
//! The author presses a place on the drawing and changes it below. The rules read
//! the same rows at the table, and this page decides none of them.
use super::*;
use crate::table_board::{self, Drawn, Spot};
use enedi_core::boards::{self, play};
use std::collections::BTreeMap;
use std::rc::Rc;

#[path = "procedure_board_shapes.rs"]
mod shapes;
#[path = "procedure_board_sight.rs"]
mod sight;

/// The place that is being changed, by board.
const PLACE: &str = "@engine.boards.place";
/// The region whose places are being pressed, by board.
const PAINT: &str = "@engine.boards.region";
/// Wider and higher boards are not drawn here yet.
const WIDEST: i64 = 30;

const DIAGONALS: &[(&str, &str)] = &[
    ("no", "Only straight"),
    ("free", "Diagonals too"),
    ("one_clear", "Diagonals, unless both corners are blocked"),
    ("both_clear", "Diagonals, unless a corner is blocked"),
];
const BLOCKS: &[(&str, &str)] = &[
    ("stopping", "Others may pass it, not share its place"),
    ("nothing", "Others may share its place"),
    ("passing", "Others may share its place, not pass it"),
    (
        "everything",
        "Others can neither pass it nor share its place",
    ),
];
/// Every cell around one, straight ones first.
const AROUND: [(i64, i64); 8] = [
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
];

/// A press that keeps its own width instead of filling the card.
fn act(k: &Kit, words: &str, key: String, on_press: impl Fn(&mut Studio) + 'static) -> El {
    row().w_full().child(press(k, words, key, false, on_press))
}

/// Save one part of the boards. What was being typed in the others stays.
fn put(s: &mut Studio, path: &str, value: Value) {
    let empty = value.is_null() || value == json!("") || value == json!({}) || value == json!([]);
    write(s, path, (!empty).then_some(value));
}

fn all(s: &Studio) -> Vec<Value> {
    let rows = read(s, "boards");
    rows.as_array().cloned().unwrap_or_default()
}

fn keep(s: &mut Studio, rows: Vec<Value>) {
    rewrite(s, "boards", (!rows.is_empty()).then(|| json!(rows)));
}

fn add(s: &mut Studio) {
    let mut rows = all(s);
    let id = fresh(&rows, "board");
    let name = match rows.len() {
        0 => "Board".to_string(),
        n => format!("Board {}", n + 1),
    };
    rows.push(json!({
        "id": id, "name": name,
        "layouts": [{"id": "floor", "step": {play::MOVE: 1},
            "shape": {"kind": "squares", "columns": 5, "rows": 5}}],
        "pieces": [{"id": "piece", "name": "Piece", "start": ["floor/1,1"]}],
    }));
    keep(s, rows);
}

fn key_for(path: &str) -> String {
    key_of(path)
}

/// Movement, then every number a character could pay with.
fn kinds(doc: &Value) -> Vec<(String, String)> {
    let mut kinds = vec![(play::MOVE.to_string(), "Movement".to_string())];
    let own = rows_of(&doc["resources"]).filter(|row| row["each"] != true);
    kinds.extend(named(&json!(own.collect::<Vec<_>>())));
    kinds
}

/// One number for each thing a price may be in.
fn price(s: &Studio, k: &Kit, doc: &Value, path: &str, held: &Value, words: &str) -> El {
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (kind, name) in kinds(doc) {
        let (to, kind_key) = (path.to_string(), kind.clone());
        let held = held.clone();
        line = line.child(pickers::number_opt(
            k,
            s,
            &format!("{}-{kind}", key_for(path)),
            &name,
            held[&kind].as_i64(),
            0..=999,
            true,
            move |s, value| {
                let mut next = held.as_object().cloned().unwrap_or_default();
                match value.filter(|n| *n > 0) {
                    Some(n) => next.insert(kind_key.clone(), json!(n)),
                    None => next.remove(&kind_key),
                };
                // A crossing with an empty price of its own is free.
                write(s, &to, Some(Value::Object(next)));
            },
        ));
    }
    col()
        .w_full()
        .gap(4.0)
        .child(paper::label(k, words))
        .child(line)
}

/// A row of a list found by its id, or where a new one goes.
fn place_of_row(rows: &Value, id: &str) -> usize {
    let rows = rows.as_array().map(Vec::as_slice).unwrap_or_default();
    rows.iter()
        .position(|row| row["id"] == id)
        .unwrap_or(rows.len())
}

/// The crossing an author changed between two places, whichever way it was written.
fn edge_between(board: &Value, a: &str, b: &str) -> Option<usize> {
    let rows = board["edges"].as_array()?;
    rows.iter().position(|row| {
        (row["from"] == a && row["to"] == b) || (row["from"] == b && row["to"] == a)
    })
}

fn neighbours(layout: &Value, cell: (i64, i64)) -> Vec<(i64, i64)> {
    let most = |key: &str| layout["shape"][key].as_i64().unwrap_or(0);
    let (columns, down) = (most("columns"), most("rows"));
    let corners = layout["shape"]["diagonals"].as_str().unwrap_or("no") != "no";
    let squares = AROUND[..if corners { 8 } else { 4 }].iter();
    let near = match layout["shape"]["kind"] == "squares" {
        true => squares.map(|(x, y)| (cell.0 + x, cell.1 + y)).collect(),
        false => shapes::around(layout, cell),
    };
    near.into_iter()
        .filter(|(x, y)| (1..=columns).contains(x) && (1..=down).contains(y))
        .collect()
}

/// One crossing out of the chosen place.
#[allow(clippy::too_many_arguments)]
fn crossing(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    board: &Value,
    path: &str,
    from: &str,
    to: &str,
    name: &str,
) -> El {
    let held = edge_between(board, from, to);
    let key = format!("{}-edge-{}", key_for(path), to.replace('/', "-"));
    let Some(at) = held else {
        let (list, ends) = (format!("{path}/edges"), [from.to_string(), to.to_string()]);
        return act(
            k,
            &format!("Change the crossing to {name}…"),
            key,
            move |s| {
                let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                let id = fresh(&rows, "crossing");
                rows.push(json!({"id": id, "name": "", "from": ends[0], "to": ends[1],
                    "open": false}));
                rewrite(s, &list, Some(json!(rows)));
            },
        );
    };
    let (row, at_edge) = (&board["edges"][at], format!("{path}/edges/{at}"));
    let open = row["open"] != false;
    let (flag, list) = (format!("{at_edge}/open"), format!("{path}/edges"));
    let id = row["id"].as_str().unwrap_or("").to_string();
    let mut body = pickers::card(k, &format!("The crossing to {name}"), &key)
        .child(typed(
            s,
            k,
            &format!("{at_edge}/name"),
            "Name",
            row["name"].as_str().unwrap_or(""),
        ))
        .child(pickers::switch(
            k,
            "Open when the game starts",
            &key_for(&flag),
            open,
            move |s| write(s, &flag, Some(json!(!open))),
        ));
    if row["price"].is_object() {
        body = body.child(price(
            s,
            k,
            doc,
            &format!("{at_edge}/price"),
            &row["price"],
            "It costs, instead of the usual",
        ));
    } else {
        let to = format!("{at_edge}/price");
        body = body.child(act(k, "Give it its own price", key_for(&to), move |s| {
            write(s, &to, Some(json!({play::MOVE: 1})))
        }));
    }
    body.child(sight::crossing(s, k, row, &at_edge)).child(act(
        k,
        "Make it an ordinary crossing again",
        format!("{key}-remove"),
        move |s| {
            let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
            rows.retain(|row| row["id"] != id.as_str());
            put(s, &list, json!(rows));
            s.drafts.retain(|key, _| !key.starts_with("@play-text:"));
        },
    ))
}

/// A line of text about the chosen place, which may have no row of its own yet.
fn words(
    s: &Studio,
    k: &Kit,
    place: &str,
    field: &str,
    label: &str,
    saved: &str,
    keep: impl Fn(&mut Studio, String) + 'static,
) -> El {
    let draft = format!("@play-text:{place}:{field}");
    let saved = saved.to_string();
    let start = TextEdit::new(&saved);
    let edit = s.drafts.get(&draft).unwrap_or(&start);
    let (edit_key, commit_key) = (draft.clone(), draft);
    rune_kit::Field::new()
        .label(label)
        .control(
            rune_kit::TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    if !s.drafts.contains_key(&edit_key) {
                        s.drafts.insert(edit_key.clone(), TextEdit::new(&saved));
                    }
                    s.draft_mut(&edit_key)
                })
                .on_change(move |s: &mut Studio, _| {
                    let said = focus(s, &commit_key);
                    keep(s, said);
                })
                .build(k)
                .key(format!("play-board-place-{field}")),
        )
        .build(k)
}

/// Words with commas between them, as a list.
fn listed(said: &str) -> Value {
    let words = said
        .split(',')
        .map(str::trim)
        .filter(|word| !word.is_empty());
    json!(words.collect::<Vec<_>>())
}

fn joined(rows: &Value) -> String {
    let words: Vec<&str> = rows_of(rows).filter_map(Value::as_str).collect();
    words.join(", ")
}

/// Which pieces begin on this place.
fn begins_here(k: &Kit, board: &Value, path: &str, place: &str) -> El {
    let starts: Vec<(String, String)> = named(&board["pieces"]);
    let begins: Vec<String> = rows_of(&board["pieces"])
        .filter(|row| rows_of(&row["start"]).any(|start| start == place))
        .filter_map(|row| row["id"].as_str().map(str::to_string))
        .collect();
    let (pieces, spot_id) = (format!("{path}/pieces"), place.to_string());
    chips(
        k,
        "board/place/starts",
        "Begins here",
        &starts,
        &begins,
        "No pieces yet. Add one below.",
        move |s, id| {
            let rows = read(s, &pieces);
            let to = format!("{pieces}/{}/start", place_of_row(&rows, id));
            let mut held: Vec<Value> = read(s, &to).as_array().cloned().unwrap_or_default();
            let before = held.len();
            held.retain(|row| *row != spot_id.as_str());
            if held.len() == before {
                held.push(json!(spot_id));
            }
            put(s, &to, json!(held));
        },
    )
}

/// Everything about the place that was pressed on the drawing.
fn chosen(s: &Studio, k: &Kit, doc: &Value, board: &Value, path: &str, place: &str) -> El {
    let (layout_id, spot) = place.split_once('/').unwrap_or(("", place));
    let layout_at = place_of_row(&board["layouts"], layout_id);
    let layout = &board["layouts"][layout_at];
    if let Some(cell) = cell_of(spot).filter(|_| layout["shape"]["kind"] == "tiles") {
        return shapes::starting(k, board, path, layout_id, cell);
    }
    let on_tile = layout["shape"]["kind"] == "tiles";
    let model = model(board);
    let called = |place: &str| match &model {
        Some(board) => play::place_name(board, place),
        None => place.to_string(),
    };
    let spots = format!("{path}/layouts/{layout_at}/spots");
    let at = place_of_row(&layout["spots"], spot);
    let held = &layout["spots"][at];
    let exists = held.is_object();
    let here = format!("{spots}/{at}");
    // A place the author said nothing about has no row until something changes.
    let set = {
        let (here, id) = (here.clone(), spot.to_string());
        move |s: &mut Studio, field: &str, value: Value| {
            if read(s, &here).is_null() {
                write(s, &here, Some(json!({"id": id})));
            }
            put(s, &format!("{here}/{field}"), value);
        }
    };
    let gone = held["gone"] == true;
    let mut body = pickers::card(k, &called(place), "play-board-place");
    if on_tile {
        // Everything else about it belongs to its kind of tile.
        return body
            .child(begins_here(k, board, path, place))
            .child(shapes::ways(s, k, doc, board, path, place, &called));
    }
    let rename = set.clone();
    let saved = held["name"].as_str().unwrap_or("");
    body = body.child(words(s, k, place, "name", "Name", saved, move |s, said| {
        rename(s, "name", json!(said))
    }));
    let flag = set.clone();
    body = body.child(pickers::switch(
        k,
        "Leave this place out of the board",
        "play-board-place-gone",
        gone,
        move |s| flag(s, "gone", if gone { Value::Null } else { json!(true) }),
    ));
    if gone {
        return body;
    }
    if exists {
        body = body.child(price(
            s,
            k,
            doc,
            &format!("{here}/price"),
            &held["price"],
            "Going in costs more",
        ));
    } else {
        let more = set.clone();
        body = body.child(act(
            k,
            "Make it cost more to go in",
            "play-board-place-price".into(),
            move |s| more(s, "price", json!({play::MOVE: 1})),
        ));
    }
    if layout["shape"]["kind"] == "points" {
        body = body.child(shapes::drawn(s, k, held, set.clone()));
    }
    let stop = held["stop"] != false;
    let halt = set.clone();
    body = body.child(pickers::switch(
        k,
        "A move may end here",
        "play-board-place-stop",
        stop,
        move |s| halt(s, "stop", if stop { json!(false) } else { Value::Null }),
    ));
    let tag = set.clone();
    let saved = joined(&held["tags"]);
    let label = "Marked as, such as mud or shop";
    body = body.child(words(s, k, place, "tags", label, &saved, move |s, said| {
        tag(s, "tags", listed(&said))
    }));
    body = body.child(sight::place(s, k, held, set.clone()));
    body = body.child(begins_here(k, board, path, place));
    let next: Vec<String> = match cell_of(spot) {
        Some(cell) => {
            let cells = neighbours(layout, cell).into_iter();
            cells.map(|(x, y)| format!("{x},{y}")).collect()
        }
        None => shapes::along(layout, spot),
    };
    if !next.is_empty() {
        body = body.child(paper::label(k, "Crossings"));
    }
    for other in next {
        let to = format!("{layout_id}/{other}");
        let name = called(&to);
        body = body.child(crossing(s, k, doc, board, path, place, &to, &name));
    }
    body = body.child(shapes::ways(s, k, doc, board, path, place, &called));
    if shapes::celled(layout) {
        return body;
    }
    body.child(shapes::remove_place(k, path, layout_at, place))
}

fn cell_of(spot: &str) -> Option<(i64, i64)> {
    let (x, y) = spot.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

fn model(board: &Value) -> Option<boards::Board> {
    serde_json::from_value(board.clone()).ok()
}

/// The place that was pressed on this board, and on no other.
fn pressed(s: &Studio, board: &Value) -> String {
    let now = focus(s, PLACE);
    let id = board["id"].as_str().unwrap_or("");
    let place = now.strip_prefix(id).and_then(|now| now.strip_prefix('|'));
    place.unwrap_or("").to_string()
}

/// The region of this board whose places are being pressed.
fn painted(s: &Studio, board: &Value) -> Option<usize> {
    let now = focus(s, PAINT);
    let id = board["id"].as_str().unwrap_or("");
    let region = now.strip_prefix(id).and_then(|now| now.strip_prefix('|'))?;
    rows_of(&board["regions"]).position(|row| row["id"] == region)
}

/// One region: its name, what it counts for, and the places in it.
fn region(s: &Studio, k: &Kit, board: &Value, path: &str, at: usize) -> El {
    let (held, here) = (&board["regions"][at], format!("{path}/regions/{at}"));
    let name = held["name"].as_str().unwrap_or("");
    let on = painted(s, board) == Some(at);
    let text = |key: &str| board[key].as_str().unwrap_or("");
    let pick = format!("{}|{}", text("id"), held["id"].as_str().unwrap_or(""));
    let (worth, list) = (format!("{here}/worth"), format!("{path}/regions"));
    let count = rows_of(&held["places"]).count();
    let places = match count {
        1 => "1 place".to_string(),
        n => format!("{n} places"),
    };
    pickers::card(k, &format!("{name}, {places}"), &key_for(&here))
        .child(typed(s, k, &format!("{here}/name"), "Name", name))
        .child(pickers::number(
            k,
            s,
            &key_for(&worth),
            "Worth, when a rule adds up regions",
            held["worth"].as_i64().unwrap_or(0),
            0..=999,
            move |s, n| put(s, &worth, if n == 0 { Value::Null } else { json!(n) }),
        ))
        .child(pickers::switch(
            k,
            "Press places on the board to add or remove them",
            &format!("{}-paint", key_for(&here)),
            on,
            move |s| remember(s, PAINT, if on { "" } else { &pick }),
        ))
        .child(act(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_for(&here)),
            move |s| {
                let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                if at < rows.len() {
                    rows.remove(at);
                    rewrite(s, &list, (!rows.is_empty()).then(|| json!(rows)));
                }
            },
        ))
}

/// The board as the table would show it before anyone has moved.
fn picture(s: &Studio, k: &Kit, board: &Value, at: &str) -> El {
    let doc = json!({"boards": [board]});
    let people = ["1", "2"].map(str::to_string);
    let shown = json!({"boards": [board], "on_boards": play::deal(&doc, &Value::Null, &people)});
    // A board with a fault is still drawn, so that it can be put right.
    let mut drawn = play::shown(&shown)
        .and_then(|rows| rows.get(0).cloned())
        .unwrap_or_else(|| json!({"layouts": board["layouts"]}));
    // Everyone's pieces begin alike, so one of each is enough here.
    if let Some(pieces) = drawn["pieces"].as_array_mut() {
        pieces.clear();
        for stock in rows_of(&board["pieces"]) {
            for start in rows_of(&stock["start"]) {
                let side = (stock["faces"] == true).then(|| stock["facing"].as_u64().unwrap_or(0));
                pieces.push(json!({"name": stock["name"], "at": start, "facing": side}));
            }
        }
    }
    let now = pressed(s, board);
    let model = model(board);
    let region = painted(s, board);
    let paint = region.map(|n| format!("boards/{at}/regions/{n}/places"));
    let none = vec![];
    let inside = region.and_then(|n| board["regions"][n]["places"].as_array());
    let inside = inside.unwrap_or(&none);
    let mut spots = BTreeMap::new();
    let mut places = shapes::places(board, &drawn);
    for layout in rows_of(&board["layouts"]).filter(|row| shapes::celled(row)) {
        let id = layout["id"].as_str().unwrap_or("");
        let size = |key: &str| layout["shape"][key].as_i64().unwrap_or(0).clamp(0, WIDEST);
        for y in 1..=size("rows") {
            places.extend((1..=size("columns")).map(|x| format!("{id}/{x},{y}")));
        }
    }
    for place in places {
        let says = model
            .as_ref()
            .map_or_else(|| place.clone(), |board| play::place_name(board, &place));
        let board_id = board["id"].as_str().unwrap_or("");
        let (chosen, pick) = (now == place, format!("{board_id}|{place}"));
        let offered = inside.iter().any(|row| *row == place.as_str());
        let (paint, on) = (paint.clone(), place.clone());
        let (whole, owner) = (format!("boards/{at}"), board_id.to_string());
        let press = Rc::new(move |s: &mut Studio| {
            if let Some(list) = &paint {
                let mut held = read(s, list).as_array().cloned().unwrap_or_default();
                let before = held.len();
                held.retain(|row| *row != on.as_str());
                if held.len() == before {
                    held.push(json!(on));
                }
                // A region keeps its list, even an empty one.
                return write(s, list, Some(json!(held)));
            }
            if shapes::joins(s, &whole, &owner, &on) {
                return;
            }
            s.drafts.retain(|key, _| !key.starts_with("@play-text:"));
            remember(s, PLACE, &pick);
        });
        spots.insert(
            place,
            Spot {
                says,
                press,
                offered,
                chosen,
            },
        );
    }
    table_board::draw(
        k,
        &Drawn {
            key: &format!("board-{at}"),
            board: &drawn,
            width: 480.0,
            spots,
        },
    )
}

fn piece(s: &Studio, k: &Kit, board: &Value, rows: &Value, path: &str, at: usize) -> El {
    let (held, here) = (&rows[at], format!("{path}/{at}"));
    let name = held["name"].as_str().unwrap_or("");
    let table = held["owner"] == "table";
    let owner = format!("{here}/owner");
    let mut whose = row().w_full().gap(6.0).flex_wrap();
    for (id, words) in [
        ("player", "Each player has their own"),
        ("table", "Everyone shares it"),
    ] {
        let to = owner.clone();
        whose = whose.child(press(
            k,
            words,
            format!("{}-{id}", key_for(&owner)),
            (id == "table") == table,
            move |s| write(s, &to, Some(json!(id))),
        ));
    }
    let blocks = format!("{here}/blocks");
    let now = held["blocks"].as_str().unwrap_or("stopping").to_string();
    let mut acts = row().w_full().gap(6.0).flex_wrap();
    for (id, words) in BLOCKS {
        let to = blocks.clone();
        acts = acts.child(press(
            k,
            words,
            format!("{}-{id}", key_for(&blocks)),
            *id == now,
            move |s| write(s, &to, Some(json!(id))),
        ));
    }
    let (stacks, piles) = (format!("{here}/stacks"), held["stacks"] == true);
    let (each, list) = (format!("{here}/each"), path.to_string());
    pickers::card(k, name, &key_for(&here))
        .child(typed(s, k, &format!("{here}/name"), "Name", name))
        .child(whose)
        .child(pickers::number(
            k,
            s,
            &key_for(&each),
            "How many",
            held["each"].as_i64().unwrap_or(1),
            1..=100,
            move |s, n| write(s, &each, Some(json!(n))),
        ))
        .child(paper::label(k, "What it does to the others"))
        .child(acts)
        .child(pickers::switch(
            k,
            "It stands on top of what is there, and only the top one can go",
            &key_for(&stacks),
            piles,
            move |s| put(s, &stacks, if piles { Value::Null } else { json!(true) }),
        ))
        .child(sight::piece(s, k, board, held, &here))
        .child(act(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_for(&here)),
            move |s| {
                let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                if at < rows.len() {
                    rows.remove(at);
                    rewrite(s, &list, Some(json!(rows)));
                }
            },
        ))
}

const WHEN: &[(&str, &str)] = &[
    ("enters", "enters"),
    ("stops", "stops on"),
    ("leaves", "leaves"),
    ("crosses", "crosses"),
];

/// Every mark that a place of this board has.
fn marks(board: &Value) -> Vec<String> {
    let layouts = rows_of(&board["layouts"]);
    let spots = layouts.flat_map(|layout| rows_of(&layout["spots"]));
    let found = spots.flat_map(|spot| rows_of(&spot["tags"]));
    let found: std::collections::BTreeSet<&str> = found.filter_map(Value::as_str).collect();
    found.into_iter().map(str::to_string).collect()
}

/// One rule that a moving piece sets off, read as a sentence from top to bottom.
fn happening(s: &Studio, k: &Kit, doc: &Value, board: &Value, path: &str, at: usize) -> El {
    let (held, here) = (&board["happens"][at], format!("{path}/happens/{at}"));
    let when = held["when"].as_str().unwrap_or("enters").to_string();
    let text = |key: &str| held[key].as_str().unwrap_or("").to_string();
    let pairs = |rows: &[(&str, &str)]| -> Vec<(String, String)> {
        let rows = rows.iter();
        rows.map(|(id, words)| (id.to_string(), words.to_string()))
            .collect()
    };
    let model = model(board);
    let called = |place: &str| match &model {
        Some(board) => play::place_name(board, place),
        None => place.to_string(),
    };
    let mut pieces = pairs(&[("", "any piece")]);
    pieces.extend(named(&board["pieces"]));
    // Where: everywhere, each mark, and one place or crossing.
    let mut places = Vec::new();
    if when == "crosses" {
        places.push((String::new(), "any crossing".to_string()));
        for link in rows_of(&board["edges"]).chain(rows_of(&board["links"])) {
            let id = link["id"].as_str().unwrap_or("");
            let step = json!({"board": board["id"], "crossing": id});
            places.push((format!("at:{id}"), play::part_name(doc, &step, "crossing")));
        }
    } else {
        places.push((String::new(), "any place".to_string()));
        places.extend(
            marks(board)
                .into_iter()
                .map(|tag| (format!("tag:{tag}"), format!("a place marked {tag}"))),
        );
        let now = pressed(s, board);
        for place in [text("at"), now] {
            let id = format!("at:{place}");
            if !place.is_empty() && !places.iter().any(|(have, _)| *have == id) {
                places.push((id, called(&place)));
            }
        }
    }
    let chosen = match (text("at"), text("tag")) {
        (at, _) if !at.is_empty() => format!("at:{at}"),
        (_, tag) if !tag.is_empty() => format!("tag:{tag}"),
        _ => String::new(),
    };
    let (on_piece, on_when, on_where, on_rule, list) = (
        format!("{here}/piece"),
        here.clone(),
        here.clone(),
        format!("{here}/procedure"),
        format!("{path}/happens"),
    );
    let rule = text("procedure");
    pickers::card(k, "When a piece moves", &key_for(&here))
        .child(chips(
            k,
            &format!("{here}/piece"),
            "When",
            &pieces,
            &[text("piece")],
            "",
            move |s, id| put(s, &on_piece, json!(id)),
        ))
        .child(chips(
            k,
            &format!("{here}/when"),
            "it",
            &pairs(WHEN),
            &[when],
            "",
            move |s, id| {
                let mut row = read(s, &on_when);
                let apart = (row["when"] == "crosses") != (id == "crosses");
                row["when"] = json!(id);
                // A place is no crossing, so what was chosen has to be chosen again.
                if let Some(row) = row.as_object_mut().filter(|_| apart) {
                    row.remove("at");
                    row.remove("tag");
                }
                write(s, &on_when, Some(row));
            },
        ))
        .child(chips(
            k,
            &format!("{here}/where"),
            "this",
            &places,
            &[chosen],
            "",
            move |s, id| {
                let mut row = read(s, &on_where);
                if let Some(row) = row.as_object_mut() {
                    row.remove("at");
                    row.remove("tag");
                    if let Some((key, id)) = id.split_once(':') {
                        row.insert(key.to_string(), json!(id));
                    }
                }
                write(s, &on_where, Some(row));
            },
        ))
        .child(chips(
            k,
            &format!("{here}/procedure"),
            "run this action",
            &named(&doc["procedures"]),
            &[rule],
            "No actions yet. Make one on the Engine page.",
            move |s, id| write(s, &on_rule, Some(json!(id))),
        ))
        .child(act(
            k,
            "Remove this rule",
            format!("{}-remove", key_for(&here)),
            move |s| {
                let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                if at < rows.len() {
                    rows.remove(at);
                    rewrite(s, &list, (!rows.is_empty()).then(|| json!(rows)));
                }
            },
        ))
}

fn card(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    let (board, path) = (&rows[at], format!("boards/{at}"));
    let name = board["name"].as_str().unwrap_or("");
    let mut body = pickers::card(k, name, &key_for(&path)).child(typed(
        s,
        k,
        &format!("{path}/name"),
        "Name",
        name,
    ));
    for (n, layout) in rows_of(&board["layouts"]).enumerate() {
        let here = format!("{path}/layouts/{n}");
        let shape = &layout["shape"];
        body = body.child(shapes::made_of(s, k, &path, board, n));
        if shape["kind"] == "squares" {
            let to = format!("{here}/shape/diagonals");
            let now = shape["diagonals"].as_str().unwrap_or("no").to_string();
            let mut ways = row().w_full().gap(6.0).flex_wrap();
            for (id, words) in DIAGONALS {
                let to = to.clone();
                ways = ways.child(press(
                    k,
                    words,
                    format!("{}-{id}", key_for(&to)),
                    *id == now,
                    move |s| write(s, &to, Some(json!(id))),
                ));
            }
            body = body
                .child(paper::label(k, "How pieces go from place to place"))
                .child(ways);
        }
        body = body.child(price(
            s,
            k,
            doc,
            &format!("{here}/step"),
            &layout["step"],
            "Each step costs",
        ));
    }
    body = body.child(shapes::add_part(k, &path));
    let (to, own) = (format!("{path}/each"), board["each"] == true);
    body = body.child(pickers::switch(
        k,
        "Every player has one of their own, such as a score sheet",
        &key_for(&to),
        own,
        move |s| put(s, &to, if own { Value::Null } else { json!(true) }),
    ));
    body = body.child(sight::board(s, k, board, &path));
    body = body.child(picture(s, k, board, &at.to_string()));
    let place = pressed(s, board);
    let on_board = model(board)
        .and_then(|board| boards::Map::new(&board, &board.start()).ok())
        .is_none_or(|map| map.neighbours(&place).is_ok());
    let left_out = rows_of(&board["layouts"]).any(|layout| {
        rows_of(&layout["spots"]).any(|spot| {
            let id = layout["id"].as_str().zip(spot["id"].as_str());
            id.is_some_and(|(layout, spot)| format!("{layout}/{spot}") == place)
        })
    });
    let cell = place.split_once('/').is_some_and(|(layout, spot)| {
        let on = rows_of(&board["layouts"]).find(|row| row["id"] == layout);
        on.is_some_and(|row| row["shape"]["kind"] == "tiles") && cell_of(spot).is_some()
    });
    body = if place.is_empty() || !(on_board || left_out || cell) {
        body.child(paper::support(
            k,
            "Press a place to name it, price it, close a crossing or start a piece there.",
        ))
    } else {
        body.child(chosen(s, k, doc, board, &path, &place))
    };
    if let Some(tiles) = shapes::tiles(s, k, board, &path) {
        body = body.child(tiles);
    }
    let (list, pieces) = (format!("{path}/pieces"), &board["pieces"]);
    body = body.child(paper::label(k, "Pieces"));
    for n in 0..rows_of(pieces).count() {
        body = body.child(piece(s, k, board, pieces, &list, n));
    }
    body = body.child(paper::label(k, "Regions"));
    for n in 0..rows_of(&board["regions"]).count() {
        body = body.child(region(s, k, board, &path, n));
    }
    let (regions, owner) = (format!("{path}/regions"), board["id"].clone());
    body = body.child(act(
        k,
        "Add a region",
        format!("{}-add", key_for(&regions)),
        move |s| {
            let mut rows = read(s, &regions).as_array().cloned().unwrap_or_default();
            let id = fresh(&rows, "region");
            // The next presses on the board fill it.
            remember(s, PAINT, &format!("{}|{id}", owner.as_str().unwrap_or("")));
            rows.push(
                json!({"id": id, "name": format!("Region {}", rows.len() + 1),
                "places": []}),
            );
            rewrite(s, &regions, Some(json!(rows)));
        },
    ));
    body = body.child(paper::label(k, "What moving sets off"));
    for n in 0..rows_of(&board["happens"]).count() {
        body = body.child(happening(s, k, doc, board, &path, n));
    }
    let happens = format!("{path}/happens");
    let first = doc["procedures"][0]["id"].clone();
    body = body.child(act(
        k,
        "Add a rule for moving",
        format!("{}-add", key_for(&happens)),
        move |s| {
            let mut rows = read(s, &happens).as_array().cloned().unwrap_or_default();
            let id = fresh(&rows, "rule");
            let run = first.as_str().unwrap_or("");
            rows.push(json!({"id": id, "when": "enters", "procedure": run}));
            rewrite(s, &happens, Some(json!(rows)));
        },
    ));
    let buttons = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(press(
            k,
            "Add a kind of piece",
            format!("{}-add", key_for(&list)),
            false,
            move |s| {
                let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                let id = fresh(&rows, "piece");
                let name = format!("Piece {}", rows.len() + 1);
                rows.push(json!({"id": id, "name": name}));
                rewrite(s, &list, Some(json!(rows)));
            },
        ))
        .child(press(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_for(&path)),
            false,
            move |s| {
                let mut rows = all(s);
                if at < rows.len() {
                    rows.remove(at);
                    keep(s, rows);
                }
            },
        ));
    body.child(buttons)
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows = all(s);
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(paper::support(
        k,
        if rows.is_empty() {
            "A board has places, ways between them and pieces that move. Add one, then let an action move a piece on it with the step \u{201c}Do something on a board\u{201d}."
        } else {
            "Movement is what one move has so much of. Any other price is paid from the character who moves."
        },
    ));
    for at in 0..rows.len() {
        body = body.child(card(s, k, doc, &rows, at));
    }
    body.child(press(k, "Add a board", "play-boards-add", true, add))
}
