//! The controls for a test of skill on a board, and for the board itself.
//!
//! An author makes a board right where a step first needs it. Its picture changes
//! with every number, and the same board can be used by any other step.
use super::*;
use enedi_core::skill_tests as skill;
use fields::{Entry, Input};

const DOES: &[(&str, &str)] = &[
    ("push", "The player pushes a piece"),
    ("count", "Count what the pieces score"),
    ("clear", "Take every piece off"),
];
const WHOSE: &[(&str, &str)] = &[
    ("own", "The acting player\u{2019}s"),
    ("others", "Everybody else\u{2019}s"),
    ("all", "All of them"),
];
const NONE: &[(&str, &str)] = &[
    ("refuse", "Refuse the action"),
    ("skip", "Go on without a push"),
];
const EDGES: &[(&str, &str)] = &[
    ("off", "A piece that crosses it is out"),
    ("bounce", "A piece bounces back"),
];
const SHAPES: &[(&str, &str)] = &[("strip", "A strip or a box"), ("ring", "A circle")];

pub(super) fn entries() -> &'static [Entry] {
    const fn row(key: &'static str, label: &'static str, input: Input) -> Entry {
        Entry { key, label, input }
    }
    const ENTRIES: &[Entry] = &[
        row("do", "What happens", Input::First(DOES)),
        row("surface", "Which board", Input::Special),
        row("prompt", "Question", Input::Words),
        row(
            "wobble",
            "How far it can go astray, in %",
            Input::Maybe(0, skill::MOST_WOBBLE),
        ),
        row("whose", "Whose pieces count", Input::First(WHOSE)),
        row(
            "none",
            "If there is no room for a piece",
            Input::First(NONE),
        ),
        row("as", "Name of the score", Input::Name),
    ];
    ENTRIES
}

pub(super) fn matters(step: &Value, key: &str) -> bool {
    let does = step["do"].as_str().unwrap_or("push");
    match key {
        "prompt" | "wobble" | "none" => does == "push",
        "whose" => does == "count",
        "as" => does != "clear",
        _ => true,
    }
}

pub(super) fn fresh(name: &str, surface: &str) -> Value {
    json!({"op": "launch", "surface": surface, "as": name, "prompt": "Push a piece"})
}

pub(super) fn bind(step: &Value, known: &mut Bindings) {
    let name = through(step, "as");
    if step["do"] != "clear" && !name.is_empty() {
        let label = step["label"].as_str().map(str::to_owned);
        known.insert(
            name.into(),
            Binding {
                label: label.unwrap_or_else(|| pretty(name)),
                kind: "number",
                capture: None,
            },
        );
    }
}

/// What the step does, in a line of the outline.
pub(crate) fn sentence(step: &Value) -> String {
    let board = pretty(through(step, "surface"));
    match step["do"].as_str().unwrap_or("push") {
        "count" => format!("Count what the pieces on {board} score"),
        "clear" => format!("Take every piece off {board}"),
        _ => match through(step, "prompt") {
            "" => format!("Push a piece along {board}"),
            words => words.into(),
        },
    }
}

/// A board that can be played as it is.
fn new_board(id: &str) -> Value {
    json!({"id": id, "label": pretty(id), "width": 200, "length": 400, "size": 20, "slide": 500,
        "zones": [
            {"id": "place-1", "label": "Centre", "points": 3, "ring": 40, "across": 100, "from": 300},
            {"id": "place-2", "label": "Far end", "points": 1, "from": 200, "to": 400}]})
}

pub(super) fn new_id(rows: &[Value], stem: &str) -> String {
    (1..)
        .map(|n| format!("{stem}-{n}"))
        .find(|id| rows.iter().all(|row| row["id"] != id.as_str()))
        .unwrap_or_default()
}

/// Change one row of a part of the book.
pub(super) fn edit_row(s: &mut Studio, section: &str, id: &str, change: impl FnOnce(&mut Value)) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    let rows = doc.get_mut(section).and_then(Value::as_array_mut);
    let Some(row) = rows.and_then(|rows| rows.iter_mut().find(|row| row["id"] == id)) else {
        return;
    };
    change(row);
    snapshot(s);
    save_document(s, doc);
}

/// Add a row to a part of the book, and give back what it is called.
pub(super) fn add_row(
    s: &mut Studio,
    section: &str,
    stem: &str,
    make: fn(&str) -> Value,
) -> Option<String> {
    if !s.book_editable() {
        return None;
    }
    let mut doc = document_map(s);
    let rows = doc.get(section).and_then(Value::as_array).cloned();
    let mut rows = rows.unwrap_or_default();
    let id = new_id(&rows, stem);
    rows.push(make(&id));
    doc.insert(section.into(), json!(rows));
    snapshot(s);
    save_document(s, doc);
    Some(id)
}

fn edit_board(s: &mut Studio, id: &str, change: impl FnOnce(&mut Value)) {
    edit_row(s, "surfaces", id, change);
}

/// The same place in its other shape.
fn reshape(zone: &mut Value, ring: bool, board: &Value) {
    let Some(map) = zone.as_object_mut() else {
        return;
    };
    for key in ["from", "to", "left", "right", "across", "ring"] {
        map.remove(key);
    }
    let long = skill::length(board);
    if ring {
        let radius = (skill::width(board) / 5).max(1);
        map.insert("ring".into(), json!(radius));
        map.insert("across".into(), json!(skill::width(board) / 2));
        map.insert("from".into(), json!(long / 2));
    } else {
        map.insert("from".into(), json!(long / 2));
        map.insert("to".into(), json!(long));
    }
}

impl Editor<'_> {
    /// Which board a step is about, and everything there is to set on it.
    pub(super) fn which_board(&self, site: &Site, step: &Value, label: &str) -> El {
        let boards: Vec<(String, String)> = self
            .definitions("surfaces")
            .map(|row| (pid(row), label_of(row)))
            .collect();
        let now = through(step, "surface").to_owned();
        let place = site.clone();
        let mut panel = column().child(chooser(
            self.s,
            self.k,
            &site.key("surface"),
            label,
            &boards,
            &now,
            move |s, id| place.put(s, "surface", json!(id)),
        ));
        let board = self.definitions("surfaces").find(|row| row["id"] == *now);
        if let Some(board) = board {
            panel = panel.child(self.board(&site.child("surface"), board));
        }
        let place = site.clone();
        panel.child(press(
            self.k,
            "Make a new board",
            site.key("surface-new"),
            false,
            move |s| {
                if let Some(id) = add_row(s, "surfaces", "board", new_board) {
                    place.put(s, "surface", json!(id));
                }
            },
        ))
    }

    fn board(&self, site: &Site, board: &Value) -> El {
        let id = pid(board);
        let longest = skill::MOST_LONG;
        let number = |key: &'static str, label: &str, now: i64, most: i64| {
            let id = id.clone();
            pickers::number(
                self.k,
                self.s,
                &site.key(key),
                label,
                now,
                1..=most,
                move |s, n| edit_board(s, &id, |row| row[key] = json!(n)),
            )
        };
        let slide = board["slide"].as_i64();
        let mut panel = column()
            .child({
                let id = id.clone();
                self.words(
                    &site.key("label"),
                    "Name of this board",
                    through(board, "label"),
                    move |s, words| edit_board(s, &id, |row| row["label"] = json!(words)),
                )
            })
            .child(crate::pushing::picture(self.k, board))
            .child(shell::prose(
                self.k,
                "Seen from above. A player pushes from the bottom edge.",
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .flex_wrap()
                    .child(number("width", "How wide", skill::width(board), longest))
                    .child(number("length", "How long", skill::length(board), longest))
                    .child(number(
                        "size",
                        "Width of a piece",
                        skill::size(board),
                        longest,
                    ))
                    .child(number(
                        "slide",
                        "Reach of a full push",
                        slide.unwrap_or(skill::length(board) * 5 / 4),
                        longest * 3,
                    )),
            );
        let (place, edge) = (id.clone(), board["edge"].as_str().unwrap_or("off"));
        panel = panel.child(chooser(
            self.s,
            self.k,
            &site.key("edge"),
            "At the edge",
            &choices(EDGES),
            edge,
            move |s, to| edit_board(s, &place, |row| row["edge"] = json!(to)),
        ));
        let place = id.clone();
        panel = panel.child(pickers::number_opt(
            self.k,
            self.s,
            &site.key("short"),
            "A push has to get past",
            board["short"].as_i64(),
            1..=longest,
            true,
            move |s, n| {
                edit_board(s, &place, |row| match (n, row.as_object_mut()) {
                    (Some(n), _) => row["short"] = json!(n),
                    (None, Some(row)) => {
                        row.remove("short");
                    }
                    _ => {}
                })
            },
        ));
        let zones = board["zones"].as_array().cloned().unwrap_or_default();
        panel = panel
            .child(shell::kicker(self.k, "Places that score"))
            .child(shell::prose(
                self.k,
                "Where two overlap, the one higher in this list counts.",
            ));
        for (at, zone) in zones.iter().enumerate() {
            panel = panel.child(self.scoring_place(&site.child(at), &id, board, at, zone));
        }
        let name = new_id(&zones, "place");
        panel.child(press(
            self.k,
            "Add a place",
            site.key("place-new"),
            false,
            move |s| {
                edit_board(s, &id, |row| {
                    let mut zone = json!({"id": name, "label": pretty(&name), "points": 1});
                    reshape(&mut zone, false, row);
                    match row["zones"].as_array_mut() {
                        Some(rows) => rows.push(zone),
                        None => row["zones"] = json!([zone]),
                    }
                })
            },
        ))
    }

    fn scoring_place(&self, site: &Site, id: &str, board: &Value, at: usize, zone: &Value) -> El {
        let number = |key: &'static str, label: &str, otherwise: i64, least: i64, most: i64| {
            let id = id.to_owned();
            let now = zone[key].as_i64().unwrap_or(otherwise);
            let key_at = site.key(key);
            pickers::number(
                self.k,
                self.s,
                &key_at,
                label,
                now,
                least..=most,
                move |s, n| edit_board(s, &id, |row| row["zones"][at][key] = json!(n)),
            )
        };
        let (wide, long) = (skill::width(board), skill::length(board));
        let ring = !zone["ring"].is_null();
        let (named, shaped, gone) = (id.to_owned(), id.to_owned(), id.to_owned());
        let sizes = row().w_full().gap(8.0).flex_wrap();
        let sizes = sizes.child(number("points", "Points", 0, -999, 999));
        let sizes = match ring {
            true => sizes
                .child(number("across", "Middle, from the left", wide / 2, 0, wide))
                .child(number("from", "Middle, along", long / 2, 0, long))
                .child(number("ring", "From middle to rim", 1, 1, long)),
            false => sizes
                .child(number("from", "Starts at, along", 0, 0, long))
                .child(number("to", "Ends at, along", long, 0, long))
                .child(number("left", "From the left", 0, 0, wide))
                .child(number("right", "To, from the left", wide, 0, wide)),
        };
        column()
            .child(self.words(
                &site.key("label"),
                "Name of this place",
                through(zone, "label"),
                move |s, words| {
                    edit_board(s, &named, |row| row["zones"][at]["label"] = json!(words))
                },
            ))
            .child(chooser(
                self.s,
                self.k,
                &site.key("shape"),
                "Shape",
                &choices(SHAPES),
                if ring { "ring" } else { "strip" },
                move |s, shape| {
                    edit_board(s, &shaped, |row| {
                        let board = row.clone();
                        reshape(&mut row["zones"][at], shape == "ring", &board);
                    })
                },
            ))
            .child(sizes)
            .child(press(
                self.k,
                "Remove this place",
                site.key("remove"),
                false,
                move |s| {
                    edit_board(s, &gone, |row| {
                        if let Some(rows) = row["zones"].as_array_mut() {
                            if at < rows.len() {
                                rows.remove(at);
                            }
                        }
                    })
                },
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_board_can_be_played_in_either_shape() {
        let mut board = new_board("board-1");
        for ring in [false, true, false] {
            let whole = board.clone();
            reshape(&mut board["zones"][0], ring, &whole);
            let faults = skill::surface_faults(&json!({"surfaces": [board]}));
            assert!(faults.is_empty(), "{faults:?}");
        }
    }
}
