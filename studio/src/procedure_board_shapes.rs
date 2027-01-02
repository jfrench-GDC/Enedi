//! What a board is made of: squares, hexes, places joined by ways, or tiles that
//! are laid in play. And the ways that join one place to any other.
use super::*;

/// The place from which a new way is being drawn, by board.
const LINK: &str = "@engine.boards.link";

const KINDS: &[(&str, &str)] = &[
    ("squares", "Squares"),
    ("hexes", "Hexes"),
    ("points", "Places joined by ways"),
    ("tiles", "Tiles on squares"),
    ("hex-tiles", "Tiles on hexes"),
];
pub(super) const SIDES: &[&str] = &["Top", "Right", "Bottom", "Left"];
pub(super) const HEX_SIDES: &[&str] = &[
    "Upper left",
    "Upper right",
    "Right",
    "Lower right",
    "Lower left",
    "Left",
];

fn kind(layout: &Value) -> &'static str {
    let shape = &layout["shape"];
    let id = match shape["kind"].as_str().unwrap_or("") {
        "tiles" if shape["grid"] == "hexes" => "hex-tiles",
        kind => kind,
    };
    let found = KINDS.iter().find(|(have, _)| *have == id);
    found.map_or("", |(id, _)| id)
}

/// Whether a layout's places are the cells of a grid.
pub(super) fn celled(layout: &Value) -> bool {
    !matches!(kind(layout), "points" | "")
}

/// The cells around one, as columns and rows.
pub(super) fn around(layout: &Value, (x, y): (i64, i64)) -> Vec<(i64, i64)> {
    if kind(layout) != "hexes" {
        return vec![];
    }
    // Every second row, or column, is pushed half a cell along.
    let steps: [(i64, i64); 6] = match layout["shape"]["stagger"] == "columns" {
        true if x % 2 == 0 => [(0, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)],
        true => [(0, -1), (1, -1), (1, 0), (0, 1), (-1, 0), (-1, -1)],
        false if y % 2 == 0 => [(0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 0)],
        false => [(-1, -1), (0, -1), (1, 0), (0, 1), (-1, 1), (-1, 0)],
    };
    steps.iter().map(|(a, b)| (x + a, y + b)).collect()
}

/// A new layout of this kind. Nothing that stood on the old one fits it.
fn remake(s: &mut Studio, path: &str, at: usize, to: &str) {
    let mut board = read(s, path);
    let old = board["layouts"][at].clone();
    let size = |key: &str| old["shape"][key].as_i64().unwrap_or(5);
    let (columns, down) = (size("columns"), size("rows"));
    let mut layout = json!({"id": old["id"], "step": old["step"]});
    if old["name"].is_string() {
        layout["name"] = old["name"].clone();
    }
    layout["shape"] = match to {
        "points" => json!({"kind": "points", "lanes": []}),
        "tiles" | "hex-tiles" => {
            let grid = if to == "tiles" { "squares" } else { "hexes" };
            json!({"kind": "tiles", "columns": columns, "rows": down, "grid": grid,
                "sides": "match"})
        }
        to => json!({"kind": to, "columns": columns, "rows": down}),
    };
    if to == "points" {
        layout["spots"] = json!([{"id": "place", "name": "Place 1"}]);
    }
    let prefix = format!("{}/", old["id"].as_str().unwrap_or(""));
    let here = |place: &Value| {
        place
            .as_str()
            .is_some_and(|place| place.starts_with(&prefix))
    };
    board["layouts"][at] = layout;
    for list in ["edges", "links"] {
        if let Some(rows) = board.get_mut(list).and_then(Value::as_array_mut) {
            rows.retain(|row| !here(&row["from"]) && !here(&row["to"]));
        }
    }
    for (list, key) in [("regions", "places"), ("pieces", "start")] {
        for row in board
            .get_mut(list)
            .and_then(Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(places) = row.get_mut(key).and_then(Value::as_array_mut) {
                places.retain(|place| !here(place));
            }
        }
    }
    if let Some(rows) = board.get_mut("laid").and_then(Value::as_array_mut) {
        rows.retain(|row| row["layout"] != old["id"]);
    }
    if let Some(rows) = board.get_mut("tiles").and_then(Value::as_array_mut) {
        let grid = if to == "hex-tiles" {
            "hexes"
        } else {
            "squares"
        };
        rows.retain(|row| row["grid"] == grid);
    }
    remember(s, PLACE, "");
    rewrite(s, path, Some(board));
}

/// What one layout is made of, and how large it is.
pub(super) fn made_of(s: &Studio, k: &Kit, path: &str, board: &Value, at: usize) -> El {
    let (layout, here) = (&board["layouts"][at], format!("{path}/layouts/{at}"));
    let now = kind(layout);
    let to = path.to_string();
    let kinds: Vec<(String, String)> = (KINDS.iter())
        .map(|(id, words)| (id.to_string(), words.to_string()))
        .collect();
    let mut body = col().w_full().gap(8.0);
    if rows_of(&board["layouts"]).count() > 1 {
        let name = layout["name"].as_str().unwrap_or("");
        body = body.child(typed(
            s,
            k,
            &format!("{here}/name"),
            "This part is called",
            name,
        ));
    }
    body = body.child(chips(
        k,
        &format!("{here}/kind"),
        "Made of",
        &kinds,
        &[now.to_string()],
        "",
        move |s, id| {
            if id != now {
                remake(s, &to, at, id);
            }
        },
    ));
    if celled(layout) {
        let mut size = row().w_full().gap(8.0).flex_wrap();
        for (key, words) in [("columns", "Across"), ("rows", "Down")] {
            let to = format!("{here}/shape/{key}");
            size = size.child(pickers::number(
                k,
                s,
                &key_for(&to),
                words,
                layout["shape"][key].as_i64().unwrap_or(1),
                1..=WIDEST,
                move |s, n| write(s, &to, Some(json!(n))),
            ));
        }
        body = body.child(size);
    }
    match now {
        "hexes" => {
            let to = format!("{here}/shape/stagger");
            let columns = layout["shape"]["stagger"] == "columns";
            body = body.child(pickers::switch(
                k,
                "Flat sides on top, with every second column pushed down",
                &key_for(&to),
                columns,
                move |s| {
                    write(
                        s,
                        &to,
                        Some(json!(if columns { "rows" } else { "columns" })),
                    )
                },
            ));
        }
        "points" => {
            let (to, layout_id) = (format!("{here}/spots"), layout["id"].clone());
            let owner = board["id"].clone();
            body = body.child(act(
                k,
                "Add a place",
                format!("{}-add", key_for(&to)),
                move |s| {
                    let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
                    let id = fresh(&rows, "place");
                    rows.push(json!({"id": id, "name": format!("Place {}", rows.len() + 1)}));
                    rewrite(s, &to, Some(json!(rows)));
                    let text = |node: &Value| node.as_str().unwrap_or("").to_string();
                    let place = format!("{}|{}/{id}", text(&owner), text(&layout_id));
                    remember(s, PLACE, &place);
                },
            ));
        }
        "tiles" | "hex-tiles" => {
            let to = format!("{here}/shape/sides");
            let matching = layout["shape"]["sides"] == "match";
            body = body.child(pickers::switch(
                k,
                "Sides that touch have to match",
                &key_for(&to),
                matching,
                move |s| write(s, &to, Some(json!(if matching { "any" } else { "match" }))),
            ));
        }
        _ => {}
    }
    body
}

/// Another part of the same board, such as a cellar under a house.
pub(super) fn add_part(k: &Kit, path: &str) -> El {
    let to = format!("{path}/layouts");
    act(
        k,
        "Add another part to this board",
        format!("{}-add", key_for(&to)),
        move |s| {
            let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
            // One part needs no name, and two do.
            if let Some(first) = rows.first_mut().filter(|row| !row["name"].is_string()) {
                first["name"] = json!("Part 1");
            }
            let id = fresh(&rows, "floor");
            rows.push(json!({"id": id, "name": format!("Part {}", rows.len() + 1),
                "step": {play::MOVE: 1},
                "shape": {"kind": "squares", "columns": 5, "rows": 5}}));
            rewrite(s, &to, Some(json!(rows)));
        },
    )
}

/// The places that an author can press beside the cells of a grid.
pub(super) fn places(board: &Value, drawn: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for layout in rows_of(&board["layouts"]).filter(|row| !celled(row)) {
        let id = layout["id"].as_str().unwrap_or("");
        for spot in rows_of(&layout["spots"]) {
            found.push(format!("{id}/{}", spot["id"].as_str().unwrap_or("")));
        }
    }
    for tile in rows_of(&drawn["tiles"]) {
        let spots = rows_of(&tile["spots"]);
        found.extend(spots.filter_map(|row| row["place"].as_str().map(str::to_string)));
    }
    found
}

/// Whether a press ends a way that is being drawn. It joins the two places.
pub(super) fn joins(s: &mut Studio, path: &str, board: &str, place: &str) -> bool {
    let now = focus(s, LINK);
    let Some(from) = now
        .strip_prefix(board)
        .and_then(|now| now.strip_prefix('|'))
    else {
        return false;
    };
    let from = from.to_string();
    remember(s, LINK, "");
    if from == place {
        return true;
    }
    // Two places of one part are joined by a way of that part.
    let layouts = read(s, &format!("{path}/layouts"));
    let (a, b) = (from.split_once('/'), place.split_once('/'));
    let mut lanes = None;
    for (at, layout) in rows_of(&layouts).enumerate() {
        let (Some((of, one)), Some((to, other))) = (a, b) else {
            continue;
        };
        if layout["id"] == of && of == to && kind(layout) == "points" {
            lanes = Some((format!("{path}/layouts/{at}/shape/lanes"), one, other));
        }
    }
    let (list, row) = match lanes {
        Some((list, one, other)) => (list, json!({"spots": [one, other], "both_ways": true})),
        None => {
            let list = format!("{path}/links");
            let id = fresh(
                rows_of(&read(s, &list))
                    .cloned()
                    .collect::<Vec<_>>()
                    .as_slice(),
                "way",
            );
            (
                list,
                json!({"id": id, "name": "", "from": from, "to": place}),
            )
        }
    };
    let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
    let known = row["spots"].is_array()
        && rows.iter().any(|have| {
            let held = have["spots"].as_array().cloned().unwrap_or_default();
            held == [row["spots"][0].clone(), row["spots"][1].clone()]
                || held == [row["spots"][1].clone(), row["spots"][0].clone()]
        });
    if !known {
        rows.push(row);
        rewrite(s, &list, Some(json!(rows)));
    }
    true
}

/// The other ends of the ways of a layout of points.
pub(super) fn along(layout: &Value, spot: &str) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    for lane in rows_of(&layout["shape"]["lanes"]) {
        let spots: Vec<&str> = rows_of(&lane["spots"]).filter_map(Value::as_str).collect();
        for pair in spots.windows(2) {
            let other = match pair {
                [one, other] if *one == spot => other,
                [other, one] if *one == spot => other,
                _ => continue,
            };
            if !found.iter().any(|have| have == other) {
                found.push(other.to_string());
            }
        }
    }
    found
}

/// The ways from this place that no grid makes, and the start of a new one.
pub(super) fn ways(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    board: &Value,
    path: &str,
    place: &str,
    called: &dyn Fn(&str) -> String,
) -> El {
    let mut body = col().w_full().gap(6.0);
    for (at, link) in rows_of(&board["links"]).enumerate() {
        let ends = [&link["from"], &link["to"]];
        let Some(other) = ends.iter().position(|end| **end == *place) else {
            continue;
        };
        let here = format!("{path}/links/{at}");
        let (one, list) = (link["one_way"] == true, format!("{path}/links"));
        let (flag, id) = (format!("{here}/one_way"), link["id"].clone());
        let name = called(ends[1 - other].as_str().unwrap_or(""));
        let open = link["open"] != false;
        let shut = format!("{here}/open");
        let title = match (one, other) {
            (true, 1) => format!("A way here from {name}"),
            _ => format!("A way to {name}"),
        };
        body = body.child(
            pickers::card(k, &title, &key_for(&here))
                .child(typed(
                    s,
                    k,
                    &format!("{here}/name"),
                    "Name",
                    link["name"].as_str().unwrap_or(""),
                ))
                .child(pickers::switch(
                    k,
                    "Open when the game starts",
                    &key_for(&shut),
                    open,
                    move |s| write(s, &shut, Some(json!(!open))),
                ))
                .child(pickers::switch(
                    k,
                    "Only one way",
                    &key_for(&flag),
                    one,
                    move |s| put(s, &flag, if one { Value::Null } else { json!(true) }),
                ))
                .child(price(
                    s,
                    k,
                    doc,
                    &format!("{here}/price"),
                    &link["price"],
                    "It costs, instead of the usual",
                ))
                .child(act(
                    k,
                    "Remove this way",
                    format!("{}-remove", key_for(&here)),
                    move |s| {
                        let mut rows = read(s, &list).as_array().cloned().unwrap_or_default();
                        rows.retain(|row| row["id"] != id);
                        rewrite(s, &list, Some(json!(rows)));
                    },
                )),
        );
    }
    let now = format!("{}|{place}", board["id"].as_str().unwrap_or(""));
    let on = focus(s, LINK) == now;
    body.child(pickers::switch(
        k,
        "Press another place to draw a way to it",
        "play-board-place-way",
        on,
        move |s| remember(s, LINK, if on { "" } else { &now }),
    ))
}

/// Take a place of its own away, with the ways to it.
pub(super) fn remove_place(k: &Kit, path: &str, layout_at: usize, place: &str) -> El {
    let (path, place) = (path.to_string(), place.to_string());
    act(
        k,
        "Remove this place",
        "play-board-place-remove".into(),
        move |s| {
            let mut board = read(s, &path);
            let spot = place.split_once('/').map_or("", |(_, spot)| spot);
            let layout = &mut board["layouts"][layout_at];
            if let Some(rows) = layout.get_mut("spots").and_then(Value::as_array_mut) {
                rows.retain(|row| row["id"] != spot);
            }
            if let Some(rows) = layout["shape"]
                .get_mut("lanes")
                .and_then(Value::as_array_mut)
            {
                rows.retain(|row| !rows_of(&row["spots"]).any(|one| one == spot));
            }
            for list in ["edges", "links"] {
                if let Some(rows) = board.get_mut(list).and_then(Value::as_array_mut) {
                    rows.retain(|row| row["from"] != place.as_str() && row["to"] != place.as_str());
                }
            }
            for (list, key) in [("regions", "places"), ("pieces", "start")] {
                for row in board
                    .get_mut(list)
                    .and_then(Value::as_array_mut)
                    .into_iter()
                    .flatten()
                {
                    if let Some(places) = row.get_mut(key).and_then(Value::as_array_mut) {
                        places.retain(|one| *one != place.as_str());
                    }
                }
            }
            remember(s, PLACE, "");
            rewrite(s, &path, Some(board));
        },
    )
}

fn side_names(grid: &Value) -> &'static [&'static str] {
    if grid == "hexes" { HEX_SIDES } else { SIDES }
}

/// The tile that lies on this cell when the game starts.
pub(super) fn starting(k: &Kit, board: &Value, path: &str, layout: &str, cell: (i64, i64)) -> El {
    let list = format!("{path}/laid");
    let same = move |row: &Value, layout: &str| {
        row["layout"] == layout && row["column"] == cell.0 && row["row"] == cell.1
    };
    let at = rows_of(&board["laid"]).position(|row| same(row, layout));
    let held = at.map_or(&Value::Null, |at| &board["laid"][at]);
    let tile = held["tile"].as_str().unwrap_or("").to_string();
    let mut kinds = vec![(String::new(), "Nothing".to_string())];
    kinds.extend(named(&board["tiles"]));
    let (to, layout) = (list.clone(), layout.to_string());
    let mut body = pickers::card(k, "When the game starts", "play-board-place").child(chips(
        k,
        "board/place/tile",
        "Here lies",
        &kinds,
        &[tile],
        "",
        move |s, id| {
            let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
            let now = rows.iter().position(|row| same(row, &layout));
            match (now, id) {
                (Some(at), "") => drop(rows.remove(at)),
                (Some(at), id) => rows[at]["tile"] = json!(id),
                (None, "") => {}
                (None, id) => rows.push(json!({"id": fresh(&rows, "start"), "tile": id,
                    "layout": layout, "column": cell.0, "row": cell.1})),
            }
            put(s, &to, json!(rows));
        },
    ));
    if let Some(at) = at {
        let round = match board["tiles"].as_array().and_then(|rows| {
            let kind = rows.iter().find(|row| row["id"] == held["tile"])?;
            Some(side_names(&kind["grid"]).len())
        }) {
            Some(round) => round as i64,
            None => 4,
        };
        let (turn, down) = (format!("{list}/{at}/turn"), format!("{list}/{at}/revealed"));
        let now = held["turn"].as_i64().unwrap_or(0);
        let hidden = held["revealed"] == false;
        body = body
            .child(act(
                k,
                "Turn it",
                "play-board-place-turn".into(),
                move |s| {
                    let next = (now + 1) % round;
                    put(s, &turn, if next == 0 { Value::Null } else { json!(next) });
                },
            ))
            .child(pickers::switch(
                k,
                "It lies face down",
                "play-board-place-down",
                hidden,
                move |s| put(s, &down, if hidden { Value::Null } else { json!(false) }),
            ));
    }
    body
}

fn tile(s: &Studio, k: &Kit, board: &Value, path: &str, at: usize) -> El {
    let (held, here) = (&board["tiles"][at], format!("{path}/tiles/{at}"));
    let name = held["name"].as_str().unwrap_or("");
    let mut body = pickers::card(k, name, &key_for(&here)).child(typed(
        s,
        k,
        &format!("{here}/name"),
        "Name",
        name,
    ));
    let spots = named(&held["spots"]);
    body = body.child(paper::label(k, "Places on it"));
    for n in 0..spots.len() {
        let (spot, row_at) = (&held["spots"][n], format!("{here}/spots/{n}"));
        let (tags, list) = (format!("{row_at}/tags"), here.clone());
        let id = spot["id"].clone();
        let saved = joined(&spot["tags"]);
        let mut line = row().w_full().gap(8.0).flex_wrap().child(typed(
            s,
            k,
            &format!("{row_at}/name"),
            "Name",
            spot["name"].as_str().unwrap_or(""),
        ));
        line = line.child(marks_of(s, k, &tags, &saved));
        body = body.child(line);
        if spots.len() > 1 {
            body = body.child(act(
                k,
                &format!("Remove {}", spots[n].1),
                format!("{}-remove", key_for(&row_at)),
                move |s| {
                    let mut tile = read(s, &list);
                    if let Some(rows) = tile.get_mut("spots").and_then(Value::as_array_mut) {
                        rows.retain(|row| row["id"] != id);
                    }
                    for port in tile
                        .get_mut("ports")
                        .and_then(Value::as_array_mut)
                        .into_iter()
                        .flatten()
                    {
                        if port["spot"] == id {
                            port.as_object_mut().map(|port| port.remove("spot"));
                        }
                    }
                    rewrite(s, &list, Some(tile));
                },
            ));
        }
    }
    let to = format!("{here}/spots");
    body = body.child(act(
        k,
        "Add a place to it",
        format!("{}-add", key_for(&to)),
        move |s| {
            let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
            let id = fresh(&rows, "spot");
            rows.push(json!({"id": id, "name": format!("Place {}", rows.len() + 1)}));
            rewrite(s, &to, Some(json!(rows)));
        },
    ));
    body = body.child(paper::label(
        k,
        "What runs off each side, such as road. Leave a plain side empty.",
    ));
    for (side, words) in side_names(&held["grid"]).iter().enumerate() {
        let port = rows_of(&held["ports"])
            .find(|port| port["side"] == side)
            .cloned();
        let port = port.unwrap_or_default();
        let to = format!("{here}/ports");
        let first = spots.first().map(|(id, _)| id.clone());
        let keep = move |s: &mut Studio, field: &str, value: Value| {
            let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
            let at = rows.iter().position(|port| port["side"] == side);
            match (at, field) {
                (Some(at), "kind") if value == "" => drop(rows.remove(at)),
                (Some(at), field) => rows[at][field] = value,
                (None, _) if value == "" => {}
                (None, _) => rows.push(json!({"cell": {"across": 0, "down": 0}, "side": side,
                    "kind": value, "spot": first})),
            }
            put(s, &to, json!(rows));
        };
        let (saved, set) = (port["kind"].as_str().unwrap_or(""), keep.clone());
        let field = format!("{}-side-{side}", key_for(&here));
        body = body.child(words_for(s, k, &field, words, saved, move |s, said| {
            set(s, "kind", json!(said.trim()))
        }));
        if port.is_object() && spots.len() > 1 {
            body = body.child(chips(
                k,
                &format!("board/{field}/spot"),
                &format!("{words}: it leads to"),
                &spots,
                &[port["spot"].as_str().unwrap_or("").to_string()],
                "",
                move |s, id| keep(s, "spot", json!(id)),
            ));
        }
    }
    let list = format!("{path}/tiles");
    body.child(act(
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

fn marks_of(s: &Studio, k: &Kit, path: &str, saved: &str) -> El {
    let to = path.to_string();
    let label = "Marked as, such as road or shop";
    words_for(s, k, &key_for(path), label, saved, move |s, said| {
        put(s, &to, listed(&said))
    })
}

fn words_for(
    s: &Studio,
    k: &Kit,
    field: &str,
    label: &str,
    saved: &str,
    keep: impl Fn(&mut Studio, String) + 'static,
) -> El {
    words(
        s,
        k,
        s.book.as_deref().unwrap_or(""),
        field,
        label,
        saved,
        keep,
    )
}

/// The kinds of tile this board has, when a part of it is made of tiles.
pub(super) fn tiles(s: &Studio, k: &Kit, board: &Value, path: &str) -> Option<El> {
    let mut layouts = rows_of(&board["layouts"]).map(kind);
    let made = layouts.find(|kind| kind.ends_with("tiles"))?;
    let grid = if made == "tiles" { "squares" } else { "hexes" };
    let mut body = col().w_full().gap(8.0).child(paper::label(k, "Tiles"));
    for n in 0..rows_of(&board["tiles"]).count() {
        body = body.child(tile(s, k, board, path, n));
    }
    let to = format!("{path}/tiles");
    Some(body.child(act(
        k,
        "Add a kind of tile",
        format!("{}-add", key_for(&to)),
        move |s| {
            let mut rows = read(s, &to).as_array().cloned().unwrap_or_default();
            let id = fresh(&rows, "tile");
            rows.push(json!({"id": id, "name": format!("Tile {}", rows.len() + 1),
                "grid": grid, "cells": [{"across": 0, "down": 0}],
                "spots": [{"id": "spot", "name": "Place"}]}));
            rewrite(s, &to, Some(json!(rows)));
        },
    )))
}

/// Where a place is drawn on a board of places joined by ways. Rules never read it.
pub(super) fn drawn(
    s: &Studio,
    k: &Kit,
    held: &Value,
    set: impl Fn(&mut Studio, &str, Value) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(10.0).flex_wrap();
    for (n, key, label) in [
        (0, "across", "Drawn this far across"),
        (1, "down", "and this far down"),
    ] {
        let (set, now) = (set.clone(), held["drawn"].clone());
        line = line.child(pickers::number(
            k,
            s,
            &format!("play-board-place-{key}"),
            label,
            held["drawn"][n].as_i64().unwrap_or(0),
            0..=40,
            move |s, to| {
                let part = |at: usize| match at == n {
                    true => to,
                    false => now[at].as_i64().unwrap_or(1),
                };
                let at = match to {
                    0 => Value::Null,
                    _ => json!([part(0), part(1)]),
                };
                set(s, "drawn", at);
            },
        ));
    }
    line
}
